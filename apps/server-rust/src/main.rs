//! Process entry, the counterpart of `apps/server/cmd/server`: configuration, telemetry, databases, cache,
//! verifier, the modules from the registry, the access policy, the protected HTTP server and graceful
//! shutdown. It names no module.
//!
//! Shutdown (SIGTERM or Ctrl-C), in order:
//!
//! 1. `/readyz` starts answering 503 `draining`: the load balancer notices and stops routing here;
//! 2. the process keeps serving for `AEDST_SHUTDOWN_DRAIN_SECONDS` (default 0, Go's default): requests the
//!    balancer still sends in this window are answered normally instead of meeting a closed port;
//! 3. the listener closes and open requests get `AEDST_SHUTDOWN_TIMEOUT_SECONDS` to finish;
//! 4. the pools are closed, the runtime is dropped, then telemetry is flushed (its exporters run on threads of
//!    their own with a blocking HTTP client, so they are started before and stopped after the runtime).

use std::process::ExitCode;
use std::sync::Arc;

use aedst_server_rust::modules;
use aedst_server_rust::platform::auth::OidcVerifier;
use aedst_server_rust::platform::cache::{Cache, RateLimiter};
use aedst_server_rust::platform::config::Config;
use aedst_server_rust::platform::database::{self, Database};
use aedst_server_rust::platform::httpserver::protect::Protection;
use aedst_server_rust::platform::httpserver::server::{self, ServeOptions};
use aedst_server_rust::platform::httpserver::limits::Limits;
use aedst_server_rust::platform::httpserver::{self, access::AccessPolicy, access::Guard, health::Health};
use aedst_server_rust::platform::modulekit::Env;
use aedst_server_rust::platform::observability::Telemetry;
use tokio::sync::watch;

fn main() -> ExitCode {
    let telemetry = Telemetry::init();
    let runtime = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            tracing::error!(%error, "could not start the async runtime");
            telemetry.shutdown();
            return ExitCode::FAILURE;
        }
    };
    let code = match runtime.block_on(run()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "server stopped");
            ExitCode::FAILURE
        }
    };
    drop(runtime);
    telemetry.shutdown();
    code
}

async fn run() -> Result<(), String> {
    let cfg = Config::from_env().map_err(|e| e.to_string())?;
    let timeout = cfg.database_statement_timeout;
    let pool = database::connect_lazy(cfg.database_url.expose(), cfg.database_max_conns, timeout).map_err(|e| e.to_string())?;
    let read_pool = match &cfg.database_read_url {
        Some(url) => database::connect_lazy(url.expose(), cfg.database_max_conns, timeout).map_err(|e| e.to_string())?,
        None => pool.clone(),
    };
    // Readiness pings through a connection of its own, never one of the API pool's.
    let probe_pool = database::connect_probe(cfg.database_url.expose()).map_err(|e| e.to_string())?;
    let cache = Cache::connect(&cfg.cache, cfg.env).await;
    let verifier = Arc::new(OidcVerifier::new(cfg.oidc.clone())?);
    let db = Database::new(pool.clone(), "api", cfg.database_max_concurrency);
    // A replica gets its own gate; without one the reads share the API pool's gate.
    let read_db = if cfg.database_read_url.is_some() {
        Database::new(read_pool.clone(), "read", cfg.database_max_concurrency)
    } else {
        db.clone()
    };
    let limiter = RateLimiter::new(cache.clone());
    let env = Env { db, read_db, cache };

    let mut router = connectrpc::Router::new();
    let (mut procedures, mut public, mut roles, mut rate_limits) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for module in modules::all() {
        procedures.extend(module.procedures());
        public.extend(module.public());
        roles.extend(module.roles());
        rate_limits.extend(module.rate_limits());
        router = module.mount(&env, router);
        tracing::info!(module = module.name(), "module mounted");
    }
    let policy = AccessPolicy::build(&roles, &cfg.role_policy, &public, &procedures)?;
    let limits = Limits::build(limiter, &cfg.limits, &rate_limits, &public, &procedures)?;
    let guard = Arc::new(Guard { policy, verifier, limits });
    let health = Arc::new(Health::new());
    let protection = Protection {
        request_timeout: cfg.http.request_timeout,
        max_request_bytes: cfg.http.max_request_bytes,
        max_in_flight: cfg.http.max_in_flight,
        procedures: procedures.iter().chain(public.iter()).cloned().collect(),
    };
    let app = httpserver::app(router, guard, Arc::clone(&health), &protection);

    let listener = tokio::net::TcpListener::bind(cfg.http_addr.as_str())
        .await
        .map_err(|e| format!("bind {}: {e}", cfg.http_addr))?;
    tracing::info!(addr = %cfg.http_addr, "server listening");
    if cfg.env.is_deployed() && cfg.http.shutdown_drain.is_zero() {
        tracing::warn!(
            "AEDST_SHUTDOWN_DRAIN_SECONDS is 0: on shutdown the listener closes at once, so a load balancer that \
             has not yet seen /readyz fail sends requests to a closed port; set it to the balancer's health-check \
             interval times its failure threshold"
        );
    }

    // A watch channel, not Notify: a stop that arrives before anyone waits is still seen.
    let (stop_tx, stop_rx) = watch::channel(false);
    let checker = tokio::spawn(Arc::clone(&health).run_checker(probe_pool, stop_rx.clone()));
    let drain = cfg.http.shutdown_drain;
    let draining = Arc::clone(&health);
    tokio::spawn(async move {
        wait_for_signal().await;
        draining.start_draining();
        tracing::info!(drain = ?drain, "shutdown signal: readiness fails, still serving while the balancer drains");
        if !drain.is_zero() {
            tokio::time::sleep(drain).await;
        }
        let _ = stop_tx.send(true);
    });

    let options = ServeOptions {
        read_header_timeout: cfg.http.read_header_timeout,
        max_header_bytes: cfg.http.max_header_bytes,
        max_connections: cfg.http.max_connections,
        idle_timeout: cfg.http.idle_timeout,
        grace: cfg.shutdown_timeout,
    };
    let served = server::serve(listener, app, options, stop_rx).await.map_err(|e| e.to_string());
    let _ = checker.await;
    pool.close().await;
    read_pool.close().await;
    served
}

async fn wait_for_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = term.recv() => {}
                _ = tokio::signal::ctrl_c() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}
