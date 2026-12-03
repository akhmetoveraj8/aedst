//! The HTTP server, the counterpart of `internal/platform/httpserver`: probes, then every other path goes
//! through the protective layers and the access guard into the Connect router (Connect, gRPC and gRPC-Web,
//! binary or JSON, over HTTP/1.1 and HTTP/2).
//!
//! | Module | Job |
//! |---|---|
//! | [`access`] | authentication and the deny-by-default access policy |
//! | [`limits`] | per-address, failed-authentication, per-user and per-procedure rate limits |
//! | [`protect`] | load shedding, request timeout, body cap, panic isolation |
//! | [`observe`] | request id, span, RED metrics |
//! | [`server`] | the accept loop: header timeout, connection cap, HTTP/2, graceful shutdown |
//! | [`health`] | `/livez` and `/readyz` |
//! | [`errors`] | domain error to Connect error |

pub mod access;
pub mod errors;
pub mod health;
pub mod limits;
pub mod observe;
pub mod protect;
pub mod server;

use std::sync::Arc;

use axum::routing::get;

use access::Guard;
use health::Health;
use protect::Protection;

/// Builds the application: `/livez` and `/readyz` unauthenticated and unprotected (a saturated instance must
/// still answer its probes), everything else guarded and protected.
#[must_use]
pub fn app(connect: connectrpc::Router, guard: Arc<Guard>, probes: Arc<Health>, protection: &Protection) -> axum::Router {
    let rpc = axum::Router::new()
        .fallback_service(connect.into_axum_service())
        .layer(axum::middleware::from_fn_with_state(guard, access::guard));
    axum::Router::new()
        .route("/livez", get(health::livez))
        .route("/readyz", get(health::readyz))
        .with_state(probes)
        .merge(protect::protect(rpc, protection))
}
