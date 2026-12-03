//! DragonflyDB cache-aside, the counterpart of `internal/platform/cache`. Same rules as Go: optional,
//! fail-open (a cache error is a miss and the loader answers), a TTL on every entry, never correctness.
//! The server speaks only to DragonflyDB; the `redis` crate is just its RESP wire client (the Go side uses
//! go-redis for the same reason), and nothing here relies on a Redis-only feature.
//!
//! Entries are byte-compatible with Go's (ADR-0027 section 3) so that in the `hybrid` profile both backends
//! share one cache and an invalidation by either is seen by both: key `aedst:c:<name>:<key>`, value
//! `j` + JSON (Go's `markJSON`), at most 1 MiB. A value in a format this server cannot read (Go's Protobuf
//! `p` entries, `n` "not found" entries of caches that use `WithNegative`) is a miss.
//!
//! What keeps a slow or dead cache from costing more than no cache:
//!
//! - **A deadline on every command** ([`OP_TIMEOUT`], Go's 150 ms): a hung DragonflyDB is a miss after
//!   150 ms, not a stalled request.
//! - **A circuit breaker.** After [`BREAKER_THRESHOLD`] consecutive failures the cache is skipped entirely for
//!   [`BREAKER_COOLDOWN`] (no 150 ms per request while it is down); then exactly one request probes it while
//!   the others keep skipping it, and the probe's result closes or reopens the breaker.
//! - **Reconnection.** The connection manager is lazy: a DragonflyDB that is down at startup (or restarts
//!   later) is reconnected on use, so the instance does not run without a cache until its next restart.
//! - **Single flight.** Concurrent misses for one key share one load per process, so an expired hot key costs
//!   one query, not one per request (Go: `singleflight`). A waiter that waits longer than [`LOAD_WAIT`] loads
//!   for itself rather than queue behind a slow loader.
//! - **TTL jitter** (±10 %): entries written together do not all expire together.
//! - **`SET ... NX`.** An entry is written only when the key is absent, so a value this server cannot read
//!   (Go's Protobuf `p`, a `n` "not found" marker) is never overwritten by a different representation, and
//!   two loaders cannot ping-pong an entry. A lost invalidation is still bounded by the TTL.
//! - **Go's metrics**: `aedst_cache_requests{cache,result}` and `aedst_cache_fail_open{cache,op}`.
//!
//! The same connection carries the cluster-wide rate limiter ([`RateLimiter`]).

use std::future::Future;
use std::sync::{Arc, LazyLock};
use std::time::Duration;

use opentelemetry::KeyValue;
use opentelemetry::metrics::Counter;
use redis::aio::{ConnectionManager, ConnectionManagerConfig};
use redis::{AsyncCommands as _, IntoConnectionInfo as _, RedisResult};

use crate::platform::config::{CacheSettings, Env, split_host_port};

mod aside;
mod breaker;
mod ratelimit;
mod ratelimit_local;

pub use aside::Aside;
pub use ratelimit::{Decision, RateLimiter};

use breaker::Breaker;

const KEY_PREFIX: &str = "aedst:c:";
const MARK_JSON: u8 = b'j';
const MAX_ENTRY_BYTES: usize = 1 << 20;
/// One connection attempt may take this long; the manager retries [`RECONNECT_RETRIES`] times per attempt
/// and starts a new attempt on the next command after that.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(1);
const RECONNECT_RETRIES: usize = 2;
/// One DragonflyDB round trip may take this long (Go's `defaultOpTimeout`): a slow cache must cost less
/// than the load it is meant to save.
pub const OP_TIMEOUT: Duration = Duration::from_millis(150);
/// Consecutive failed commands that open the breaker.
pub const BREAKER_THRESHOLD: u32 = 5;
/// How long an open breaker skips the cache before one request probes it again.
pub const BREAKER_COOLDOWN: Duration = Duration::from_secs(10);
/// How long a request waits for the loader of the same key before loading for itself.
pub const LOAD_WAIT: Duration = Duration::from_millis(250);
/// Entry lifetimes vary by up to this share, in each direction.
const TTL_JITTER_PERCENT: u64 = 10;
const METER: &str = "aedst-server-rust";

/// Go's `redis_rate` v10 GCRA script, verbatim in behaviour (key `rate:<key>`, arguments burst, rate,
/// period seconds, cost), so a budget is shared with the Go server in the `hybrid` profile.
static GCRA: LazyLock<redis::Script> = LazyLock::new(|| redis::Script::new(ratelimit::GCRA_LUA));

struct Metrics {
    requests: Counter<u64>,
    fail_open: Counter<u64>,
}

impl Metrics {
    fn new() -> Self {
        let meter = opentelemetry::global::meter(METER);
        Self {
            requests: meter
                .u64_counter("aedst_cache_requests")
                .with_description("Cache-aside lookups by cache name and result (hit, miss, error).")
                .build(),
            fail_open: meter
                .u64_counter("aedst_cache_fail_open")
                .with_description("Cache operations skipped because DragonflyDB failed, timed out or was skipped by the breaker, by cache name and operation.")
                .build(),
        }
    }

    fn request(&self, cache: &'static str, result: &'static str) {
        self.requests.add(1, &[KeyValue::new("cache", cache), KeyValue::new("result", result)]);
    }

    fn fail_open(&self, cache: &'static str, op: &'static str) {
        self.fail_open.add(1, &[KeyValue::new("cache", cache), KeyValue::new("op", op)]);
    }
}

/// Where the bytes live: DragonflyDB, or (in tests) a map.
#[derive(Clone)]
enum Backend {
    Resp(ConnectionManager),
    #[cfg(test)]
    Memory(Arc<memory::Memory>),
}

/// A connection to DragonflyDB. Cheap to clone; (re)connects on its own.
#[derive(Clone)]
pub struct Cache {
    backend: Backend,
    breaker: Arc<Breaker>,
    metrics: Arc<Metrics>,
}

impl Cache {
    /// Builds the connection, or returns `None` and logs why when the configuration rules the cache out. An
    /// unreachable DragonflyDB is not such a reason: the cache is returned, skipped while it fails, and
    /// reconnected on use, so a cache that comes back later is used again without a restart.
    ///
    /// TLS (`AEDST_CACHE_TLS`) is not supported by this server yet; a deployed environment without TLS and
    /// without `AEDST_CACHE_ALLOW_PLAINTEXT` runs without a cache rather than send the password in clear.
    pub async fn connect(settings: &CacheSettings, env: Env) -> Option<Self> {
        if settings.tls {
            tracing::warn!("AEDST_CACHE_TLS is not supported by the Rust server yet; running without a cache");
            return None;
        }
        if env.is_deployed() && !settings.allow_plaintext {
            tracing::warn!("plaintext DragonflyDB in a deployed environment needs AEDST_CACHE_ALLOW_PLAINTEXT; running without a cache");
            return None;
        }
        // Config has validated the address; a failure here means a caller skipped it.
        let (host, port) = match split_host_port(&settings.addr) {
            Ok(parts) => parts,
            Err(problem) => {
                tracing::warn!(addr = %settings.addr, %problem, "cache disabled: invalid AEDST_CACHE_ADDR");
                return None;
            }
        };
        let mut handshake = redis::RedisConnectionInfo::default().set_db(settings.db);
        if !settings.password.is_empty() {
            handshake = handshake.set_password(settings.password.expose());
        }
        let manager = (host, port)
            .into_connection_info()
            .map(|info| info.set_redis_settings(handshake))
            .and_then(redis::Client::open)
            .and_then(|client| {
                let config = ConnectionManagerConfig::new()
                    .set_connection_timeout(Some(CONNECT_TIMEOUT))
                    .set_response_timeout(Some(CONNECT_TIMEOUT))
                    .set_number_of_retries(RECONNECT_RETRIES);
                ConnectionManager::new_lazy_with_config(client, config)
            });
        let manager = match manager {
            Ok(manager) => manager,
            Err(error) => {
                tracing::warn!(%error, "cache disabled: invalid AEDST_CACHE_ADDR");
                return None;
            }
        };
        let cache = Self {
            backend: Backend::Resp(manager),
            breaker: Arc::new(Breaker::new(BREAKER_THRESHOLD, BREAKER_COOLDOWN)),
            metrics: Arc::new(Metrics::new()),
        };
        if cache.ping().await {
            tracing::info!("cache: DragonflyDB reachable");
        } else {
            tracing::warn!("cache: DragonflyDB unreachable at startup; skipped while it fails and reconnected on use");
        }
        Some(cache)
    }

    /// One `PING` with the connect deadline (startup log only; the result changes nothing).
    async fn ping(&self) -> bool {
        match &self.backend {
            Backend::Resp(conn) => {
                let mut conn = conn.clone();
                let pong = redis::cmd("PING").query_async::<String>(&mut conn);
                matches!(tokio::time::timeout(CONNECT_TIMEOUT, pong).await, Ok(Ok(_)))
            }
            #[cfg(test)]
            Backend::Memory(_) => true,
        }
    }

    /// Runs one command with the deadline and the breaker. `None` is a failure or a skip; `Some` the answer.
    async fn exec<T>(&self, command: impl Future<Output = RedisResult<T>>) -> Option<T> {
        if self.breaker.is_open() {
            return None;
        }
        match tokio::time::timeout(OP_TIMEOUT, command).await {
            Ok(Ok(value)) => {
                self.breaker.record_success();
                Some(value)
            }
            Ok(Err(error)) => {
                tracing::debug!(%error, "cache command failed");
                self.breaker.record_failure();
                None
            }
            Err(_) => {
                tracing::debug!("cache command timed out");
                self.breaker.record_failure();
                None
            }
        }
    }

    /// [`Cache::exec`] counted in Go's cache metrics: a failure is `aedst_cache_fail_open{cache,op}`.
    async fn run<T>(&self, cache: &'static str, op: &'static str, command: impl Future<Output = RedisResult<T>>) -> Option<T> {
        let answer = self.exec(command).await;
        if answer.is_none() {
            self.metrics.fail_open(cache, op);
        }
        answer
    }

    /// `GET`. `Some(None)` is a miss, `None` a failure.
    async fn get_raw(&self, cache: &'static str, key: &str) -> Option<Option<Vec<u8>>> {
        match &self.backend {
            Backend::Resp(conn) => {
                let mut conn = conn.clone();
                self.run(cache, "get", conn.get::<_, Option<Vec<u8>>>(key)).await
            }
            #[cfg(test)]
            Backend::Memory(memory) => self.run(cache, "get", memory.get(key)).await,
        }
    }

    /// `SET key value NX EX ttl`: writes only when the key is absent. `Some(true)` when written.
    async fn set_if_absent(&self, cache: &'static str, key: &str, value: Vec<u8>, ttl_secs: u64) -> Option<bool> {
        match &self.backend {
            Backend::Resp(conn) => {
                let mut conn = conn.clone();
                let command = async {
                    let answer: RedisResult<Option<String>> = redis::cmd("SET")
                        .arg(key)
                        .arg(value.as_slice())
                        .arg("NX")
                        .arg("EX")
                        .arg(ttl_secs)
                        .query_async(&mut conn)
                        .await;
                    answer.map(|reply| reply.is_some())
                };
                self.run(cache, "set", command).await
            }
            #[cfg(test)]
            Backend::Memory(memory) => self.run(cache, "set", memory.set_if_absent(key, value)).await,
        }
    }

    /// `DEL`.
    async fn delete(&self, cache: &'static str, keys: Vec<String>) -> Option<()> {
        match &self.backend {
            Backend::Resp(conn) => {
                let mut conn = conn.clone();
                self.run(cache, "invalidate", conn.del::<_, ()>(keys)).await
            }
            #[cfg(test)]
            Backend::Memory(memory) => self.run(cache, "invalidate", memory.delete(&keys)).await,
        }
    }

    /// Go's GCRA script for `rate:<key>`: `Some((allowed, remaining))`, or `None` when DragonflyDB failed, timed
    /// out or is skipped by the breaker (the caller then decides locally).
    async fn gcra(&self, key: &str, limit: u32, period_secs: u64, cost: u32) -> Option<(i64, i64)> {
        match &self.backend {
            Backend::Resp(conn) => {
                let mut conn = conn.clone();
                let command = async {
                    let mut invocation = GCRA.prepare_invoke();
                    invocation.key(format!("rate:{key}")).arg(limit).arg(limit).arg(period_secs).arg(cost);
                    let answer: RedisResult<(i64, i64, String, String)> = invocation.invoke_async(&mut conn).await;
                    answer.map(|(allowed, remaining, _, _)| (allowed, remaining))
                };
                self.exec(command).await
            }
            #[cfg(test)]
            Backend::Memory(memory) => self.exec(memory.unsupported()).await,
        }
    }
}

#[cfg(test)]
mod memory;
#[cfg(test)]
mod tests;
