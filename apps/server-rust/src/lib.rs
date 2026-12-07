//! AEDST backend in Rust (ADR-0027). It serves the same Connect API as `apps/server`, on the same database,
//! with the same configuration and the same observable behaviour, and mirrors its layout:
//!
//! - [`platform`]: cross-cutting infrastructure (configuration, telemetry, database, cache, authentication,
//!   the HTTP server, the module kit). It never imports [`modules`].
//! - [`shared`]: small vocabulary every layer may use (errors, ids, pagination, LIKE escaping).
//! - [`modules`]: vertical slices, each `domain` → `application` → `infrastructure`, `transport` → `application`,
//!   reached from another module only through its `api`.
//!
//! Go stays the reference: a feature lands in `apps/server` first (Core first) and here afterwards.

pub mod modules;
pub mod platform;
pub mod shared;

/// Messages and service traits generated at build time from `apps/server/api/proto` (see `build.rs`).
/// Generated code is third-party output and not under our lints.
#[allow(
    missing_docs,
    clippy::all,
    clippy::pedantic,
    clippy::nursery,
    clippy::restriction,
    missing_debug_implementations,
    unreachable_pub,
    unused_qualifications,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::print_stdout,
    clippy::print_stderr
)]
pub mod proto {
    connectrpc::include_generated!();
}
