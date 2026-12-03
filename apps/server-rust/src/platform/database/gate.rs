//! [`Database`]: a pool plus the admission control a bare pool lacks.
//!
//! - **Bounded, fail-fast admission.** At most `AEDST_DATABASE_MAX_CONCURRENCY` operations (default twice the
//!   pool size) hold or wait for a connection. One more is refused at once with `resource_exhausted` +
//!   `Retry-After`, instead of queueing for the pool's 5 s acquire timeout while `AEDST_MAX_IN_FLIGHT` (1024)
//!   lets far more requests in than 20 connections can serve: under overload latency stays flat and the
//!   excess is told to retry, rather than every request waiting 5 s and then failing.
//! - **One connection per operation.** [`Database::acquire`] hands out one [`Lease`]; an operation that runs
//!   two statements runs them on it, one after the other. Two concurrent acquires per operation let N
//!   operations each hold one connection and wait for a second (hold-and-wait): with N ≥ the pool size they all
//!   time out together.
//! - **Metrics.** `aedst_db_pool_connections{pool,state}` (open, idle, max), `aedst_db_acquire_duration_seconds`
//!   (time to get a connection) and `aedst_db_shed{pool}` (operations refused at the gate).

use std::sync::Arc;
use std::time::Instant;

use opentelemetry::KeyValue;
use opentelemetry::metrics::{AsyncInstrument, Counter, Histogram, ObservableGauge};
use sqlx::pool::PoolConnection;
use sqlx::{PgConnection, PgPool, Postgres};
use tokio::sync::{OwnedSemaphorePermit, Semaphore};

use crate::shared::errors::Error;

const METER: &str = "aedst-server-rust";
const BUSY_MESSAGE: &str = "database is busy, retry shortly";

struct Inner {
    pool: PgPool,
    name: &'static str,
    gate: Option<Arc<Semaphore>>,
    acquire_seconds: Histogram<f64>,
    shed: Counter<u64>,
    /// Kept so the callback lives as long as the pool.
    _connections: ObservableGauge<u64>,
}

/// A pool behind the admission gate. Cheap to clone.
#[derive(Clone)]
pub struct Database {
    inner: Arc<Inner>,
}

/// One connection for one operation, and its admission permit. Dropping it returns both.
pub struct Lease {
    conn: PoolConnection<Postgres>,
    _permit: Option<OwnedSemaphorePermit>,
}

impl Lease {
    /// The connection, as an executor: `query.fetch_all(lease.conn())`.
    pub fn conn(&mut self) -> &mut PgConnection {
        &mut self.conn
    }
}

impl Database {
    /// Wraps `pool` (named `api` or `read` in the metrics); `max_concurrency` 0 switches admission control off.
    #[must_use]
    pub fn new(pool: PgPool, name: &'static str, max_concurrency: usize) -> Self {
        let meter = opentelemetry::global::meter(METER);
        let observed = pool.clone();
        let connections = meter
            .u64_observable_gauge("aedst_db_pool_connections")
            .with_description("Connections of a database pool by state: open, idle, max.")
            .with_callback(move |observer: &dyn AsyncInstrument<u64>| {
                let open = u64::from(observed.size());
                let idle = u64::try_from(observed.num_idle()).unwrap_or(u64::MAX);
                let max = u64::from(observed.options().get_max_connections());
                for (state, value) in [("open", open), ("idle", idle), ("max", max)] {
                    observer.observe(value, &[KeyValue::new("pool", name), KeyValue::new("state", state)]);
                }
            })
            .build();
        Self {
            inner: Arc::new(Inner {
                pool,
                name,
                gate: (max_concurrency > 0)
                    .then(|| Arc::new(Semaphore::new(max_concurrency.min(Semaphore::MAX_PERMITS)))),
                acquire_seconds: meter
                    .f64_histogram("aedst_db_acquire_duration_seconds")
                    .with_description("Time an operation waited for a database connection.")
                    .with_unit("s")
                    .build(),
                shed: meter
                    .u64_counter("aedst_db_shed")
                    .with_description("Database operations refused at once because the pool was saturated.")
                    .build(),
                _connections: connections,
            }),
        }
    }

    /// The pool itself, for what needs no admission control (closing it on shutdown).
    #[must_use]
    pub fn pool(&self) -> &PgPool {
        &self.inner.pool
    }

    /// Admits one operation and gives it one connection.
    ///
    /// # Errors
    /// `RateLimited` (answered `resource_exhausted` + `Retry-After`) when the gate is full; the pool's own
    /// errors, classified by [`super::wrap`], when no connection comes within the acquire timeout.
    pub async fn acquire(&self, op: &'static str) -> Result<Lease, Error> {
        let inner = &self.inner;
        let permit = match &inner.gate {
            None => None,
            Some(gate) => match Arc::clone(gate).try_acquire_owned() {
                Ok(permit) => Some(permit),
                Err(_) => {
                    inner.shed.add(1, &[KeyValue::new("pool", inner.name)]);
                    return Err(Error::rate_limited(op, BUSY_MESSAGE));
                }
            },
        };
        let started = Instant::now();
        let conn = inner.pool.acquire().await;
        inner
            .acquire_seconds
            .record(started.elapsed().as_secs_f64(), &[KeyValue::new("pool", inner.name)]);
        Ok(Lease { conn: conn.map_err(|e| super::wrap(op, e))?, _permit: permit })
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::shared::errors::Kind;

    #[tokio::test]
    async fn the_gate_refuses_at_once_when_full() {
        let pool = super::super::connect_lazy("postgres://aedst@127.0.0.1:1/aedst", 1, Duration::ZERO).unwrap();
        let db = Database::new(pool, "api", 1);
        let gate = db.inner.gate.clone().unwrap();
        let held = gate.try_acquire_owned().unwrap(); // one operation is in flight
        let started = Instant::now();
        let refused = db.acquire("test.second").await.err().map(|e| e.kind);
        assert_eq!(refused, Some(Kind::RateLimited));
        assert!(started.elapsed() < Duration::from_millis(100), "refused without waiting for a connection");
        drop(held);
    }

    #[tokio::test]
    async fn zero_switches_the_gate_off() {
        let pool = super::super::connect_lazy("postgres://aedst@127.0.0.1:1/aedst", 1, Duration::ZERO).unwrap();
        assert!(Database::new(pool, "api", 0).inner.gate.is_none());
    }
}
