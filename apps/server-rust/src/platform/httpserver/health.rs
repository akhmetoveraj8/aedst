//! Probes with the Go server's paths and meaning (`internal/platform/httpserver/readiness.go`): `/livez` says
//! the process runs, `/readyz` says it should get traffic (database reachable, not shutting down). The cache
//! is optional and never part of readiness.
//!
//! `/readyz` does no I/O. A background task pings PostgreSQL every [`CHECK_INTERVAL`] through a pool of its
//! own (`database::connect_probe`) and publishes the verdict in an atomic; the handler only reads it. Two
//! properties follow:
//!
//! - **Saturation does not fail readiness.** A probe that took a connection from the API pool would queue
//!   behind real traffic exactly when the pool is full, report "not ready", and the load balancer would pull
//!   the instance and push its load onto the others: a cascade. The probe pool is separate.
//! - **No flapping.** The instance turns not-ready only after [`FAILURES_BEFORE_UNREADY`] consecutive failed
//!   pings, and ready again on the first success; a single dropped packet does not end up in the balancer.
//!
//! Until the first successful ping the instance is not ready (it has not proven it can serve).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use sqlx::PgPool;
use tokio::sync::watch;
use tokio::time::{MissedTickBehavior, interval};

use crate::platform::database;

/// How often the database is pinged.
pub const CHECK_INTERVAL: Duration = Duration::from_secs(2);
/// Consecutive failed pings before readiness is withdrawn.
pub const FAILURES_BEFORE_UNREADY: u32 = 3;

/// Readiness state shared by the probe handler, the checker and the shutdown sequence.
#[derive(Debug, Default)]
pub struct Health {
    ready: AtomicBool,
    draining: AtomicBool,
}

/// The pure part of the checker: from a stream of ping results to the readiness verdict.
#[derive(Debug, Default)]
struct Debounce {
    ready: bool,
    failures: u32,
}

impl Debounce {
    fn observe(&mut self, ping_ok: bool) -> bool {
        if ping_ok {
            self.failures = 0;
            self.ready = true;
        } else {
            self.failures = self.failures.saturating_add(1);
            if self.failures >= FAILURES_BEFORE_UNREADY {
                self.ready = false;
            }
        }
        self.ready
    }
}

impl Health {
    /// A not-yet-ready state; [`Health::run_checker`] makes it ready.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Sets readiness directly (tests, or a process without a database check).
    pub fn set_ready(&self, ready: bool) {
        self.ready.store(ready, Ordering::Release);
    }

    /// Fails readiness from now on, so the load balancer stops sending new requests before shutdown.
    pub fn start_draining(&self) {
        self.draining.store(true, Ordering::Release);
    }

    /// Whether the instance is shutting down.
    #[must_use]
    pub fn is_draining(&self) -> bool {
        self.draining.load(Ordering::Acquire)
    }

    /// Whether the instance should get traffic.
    #[must_use]
    pub fn is_ready(&self) -> bool {
        self.ready.load(Ordering::Acquire) && !self.is_draining()
    }

    /// Pings `pool` every [`CHECK_INTERVAL`] and publishes the verdict, until `stop` turns `true`.
    pub async fn run_checker(self: Arc<Self>, pool: PgPool, mut stop: watch::Receiver<bool>) {
        let mut debounce = Debounce::default();
        let mut ticker = interval(CHECK_INTERVAL);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = ticker.tick() => {}
                _ = stop.changed() => break,
            }
            let ok = database::ping(&pool).await;
            let ready = debounce.observe(ok);
            if self.ready.swap(ready, Ordering::AcqRel) != ready {
                if ready {
                    tracing::info!("readiness: database reachable, ready for traffic");
                } else {
                    tracing::warn!(failures = FAILURES_BEFORE_UNREADY, "readiness: database unreachable, not ready");
                }
            }
        }
    }
}

/// `GET /livez`.
pub async fn livez() -> (StatusCode, &'static str) {
    (StatusCode::OK, "ok")
}

/// `GET /readyz`.
pub async fn readyz(State(health): State<Arc<Health>>) -> (StatusCode, &'static str) {
    if health.is_draining() {
        (StatusCode::SERVICE_UNAVAILABLE, "draining")
    } else if health.is_ready() {
        (StatusCode::OK, "ok")
    } else {
        (StatusCode::SERVICE_UNAVAILABLE, "database unavailable")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn not_ready_until_the_first_success() {
        let mut debounce = Debounce::default();
        assert!(!debounce.observe(false));
        assert!(!debounce.observe(false));
        assert!(debounce.observe(true));
    }

    #[test]
    fn a_single_failure_does_not_withdraw_readiness_but_three_do() {
        let mut debounce = Debounce::default();
        assert!(debounce.observe(true));
        assert!(debounce.observe(false), "one failed ping");
        assert!(debounce.observe(false), "two");
        assert!(!debounce.observe(false), "three consecutive");
        assert!(debounce.observe(true), "recovers on the first success");
    }

    #[test]
    fn a_success_resets_the_failure_count() {
        let mut debounce = Debounce::default();
        debounce.observe(true);
        debounce.observe(false);
        debounce.observe(false);
        debounce.observe(true);
        assert!(debounce.observe(false));
        assert!(debounce.observe(false), "the earlier failures no longer count");
    }

    #[tokio::test]
    async fn readyz_reports_starting_ready_and_draining() {
        let health = Arc::new(Health::new());
        assert_eq!(readyz(State(Arc::clone(&health))).await.0, StatusCode::SERVICE_UNAVAILABLE);
        health.set_ready(true);
        assert_eq!(readyz(State(Arc::clone(&health))).await, (StatusCode::OK, "ok"));
        health.start_draining();
        assert_eq!(readyz(State(Arc::clone(&health))).await, (StatusCode::SERVICE_UNAVAILABLE, "draining"));
        assert_eq!(livez().await.0, StatusCode::OK, "liveness is unaffected by draining");
    }

    #[tokio::test]
    async fn the_checker_reports_an_unreachable_database_as_not_ready() {
        let pool = database::connect_probe("postgres://aedst@127.0.0.1:1/aedst").unwrap();
        let health = Arc::new(Health::new());
        health.set_ready(true);
        let (stop_tx, stop_rx) = watch::channel(false);
        let checker = tokio::spawn(Arc::clone(&health).run_checker(pool, stop_rx));
        // Three failed pings (the first is immediate, then every interval) withdraw readiness.
        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        while health.is_ready() && tokio::time::Instant::now() < deadline {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        assert!(!health.is_ready());
        stop_tx.send(true).unwrap();
        checker.await.unwrap();
    }
}
