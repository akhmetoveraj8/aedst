//! PostgreSQL access, the counterpart of `internal/platform/database`: the API pool sized by
//! `AEDST_DATABASE_MAX_CONNS`, an optional read pool (`AEDST_DATABASE_READ_URL`) and a one-connection probe pool
//! that only `/readyz` uses. The schema belongs to the Goose migrations of `apps/server`; this server never
//! migrates (ADR-0027 section 2). Queries are parameterised SQL constants, never built from strings.
//!
//! Every connection carries a server-side `statement_timeout` (`AEDST_DATABASE_STATEMENT_TIMEOUT_MS`, Go's
//! default 15 s), so a runaway query is aborted by PostgreSQL itself and its connection returns to the pool;
//! SQLSTATE 57014 is answered as `deadline_exceeded` ([`wrap`]).
//!
//! Code reaches a pool only through [`Database::acquire`], which adds what a bare pool lacks (see [`gate`]):
//! a bound on database work in flight with an immediate refusal beyond it, one connection per operation (no
//! operation ever waits for a second connection while holding one), and the pool's metrics.

mod gate;

use std::time::Duration;

use sqlx::PgPool;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};

pub use gate::{Database, Lease};

use crate::shared::errors::{self, Kind};

/// How long a request waits for a free connection before failing with `Timeout`.
const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(5);
/// Connections idle longer than this are closed, so a quiet replica does not hold server slots.
const IDLE_TIMEOUT: Duration = Duration::from_secs(10 * 60);
/// Connections are recycled after this, so a failover or a DNS change is picked up and memory in long-lived
/// backends stays bounded.
const MAX_LIFETIME: Duration = Duration::from_secs(30 * 60);
/// The probe pool answers or fails within this; it must never wait on the API pool.
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
const APPLICATION_NAME: &str = "aedst-server-rust";

fn options(url: &str, statement_timeout: Duration) -> Result<PgConnectOptions, sqlx::Error> {
    let mut options: PgConnectOptions = url.parse()?;
    options = options.application_name(APPLICATION_NAME);
    if !statement_timeout.is_zero() {
        options = options.options([("statement_timeout", statement_timeout.as_millis().to_string())]);
    }
    Ok(options)
}

/// Opens a pool lazily: the server starts while PostgreSQL is still coming up, and readiness (`/readyz`)
/// reports whether it can be reached, like the Go server.
///
/// # Errors
/// The URL cannot be parsed.
pub fn connect_lazy(url: &str, max_conns: u32, statement_timeout: Duration) -> Result<PgPool, sqlx::Error> {
    Ok(PgPoolOptions::new()
        .max_connections(max_conns.max(1))
        .acquire_timeout(ACQUIRE_TIMEOUT)
        .idle_timeout(Some(IDLE_TIMEOUT))
        .max_lifetime(Some(MAX_LIFETIME))
        .connect_lazy_with(options(url, statement_timeout)?))
}

/// The pool `/readyz` pings: one connection of its own, so readiness neither waits for nor takes a slot from
/// the API pool. Under saturation the API pool is the thing that is full; a probe that queued behind it would
/// report "not ready", the instance would leave the load balancer and the rest would be hit harder.
///
/// # Errors
/// The URL cannot be parsed.
pub fn connect_probe(url: &str) -> Result<PgPool, sqlx::Error> {
    Ok(PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(PROBE_TIMEOUT)
        .idle_timeout(None)
        .max_lifetime(Some(MAX_LIFETIME))
        .connect_lazy_with(options(url, PROBE_TIMEOUT)?))
}

/// Pings the database: `true` when `SELECT 1` answers within [`PROBE_TIMEOUT`].
pub async fn ping(pool: &PgPool) -> bool {
    matches!(
        tokio::time::timeout(PROBE_TIMEOUT, sqlx::query("SELECT 1").execute(pool)).await,
        Ok(Ok(_))
    )
}

/// The span of one database operation (an OpenTelemetry client span named after the operation), so traces
/// show where a request spends its time in PostgreSQL. Wrap the whole operation, connection wait included.
#[must_use]
pub fn span(op: &'static str) -> tracing::Span {
    tracing::info_span!(
        "db",
        otel.name = op,
        otel.kind = "client",
        db.system.name = "postgresql",
        db.operation.name = op,
    )
}

/// Wraps a database error into a domain error, classified like Go's `sharederrors.Wrap`: connection
/// failures are `Unavailable`, timeouts (pool wait, `statement_timeout`) `Timeout`, anything else `Unknown`
/// (answered as internal).
#[must_use]
pub fn wrap(op: &'static str, source: sqlx::Error) -> errors::Error {
    let kind = classify(&source);
    errors::Error::wrap(kind, op, source)
}

fn classify(error: &sqlx::Error) -> Kind {
    match error {
        sqlx::Error::PoolTimedOut => Kind::Timeout,
        sqlx::Error::Io(_) | sqlx::Error::Tls(_) | sqlx::Error::PoolClosed | sqlx::Error::WorkerCrashed => {
            Kind::Unavailable
        }
        sqlx::Error::Database(db) => db
            .code()
            .map_or(Kind::Unknown, |code| errors::classify_sql_state(&code)),
        _ => Kind::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_statement_timeout_is_a_startup_parameter() {
        let with = options("postgres://u@localhost/db", Duration::from_millis(15_000)).unwrap();
        assert!(format!("{with:?}").contains("statement_timeout"), "{with:?}");
        let without = options("postgres://u@localhost/db", Duration::ZERO).unwrap();
        assert!(!format!("{without:?}").contains("statement_timeout"));
    }

    #[test]
    fn a_bad_url_is_refused_without_connecting() {
        assert!(connect_lazy("not a url", 5, Duration::ZERO).is_err());
        assert!(connect_probe("not a url").is_err());
    }

    #[test]
    fn pool_failures_are_classified() {
        assert_eq!(classify(&sqlx::Error::PoolTimedOut), Kind::Timeout);
        assert_eq!(classify(&sqlx::Error::PoolClosed), Kind::Unavailable);
        assert_eq!(classify(&sqlx::Error::RowNotFound), Kind::Unknown);
    }
}
