//! Protection of the RPC path against slow, large, too many and crashing requests, the counterpart of the
//! Go chain's `loadShedding`, request timeout and body cap (`AEDST_MAX_IN_FLIGHT`, `AEDST_REQUEST_TIMEOUT_SECONDS`,
//! `AEDST_MAX_REQUEST_BYTES`). Outermost first:
//!
//! 1. [`super::observe`]: request id, span, RED metrics (sees what every layer below answers);
//! 2. panic isolation: a panicking handler answers `internal` and costs one request, not the process;
//! 3. load shedding: beyond `max_in_flight` concurrent requests the answer is `resource_exhausted` with
//!    `Retry-After`, at once, instead of queueing until the whole instance drowns;
//! 4. the request timeout: a request that runs longer answers `deadline_exceeded`;
//! 5. the body cap: a declared `Content-Length` over the limit is refused before a byte is read, and a body
//!    that streams past the limit (chunked, or a lying length) is cut off by [`RequestBodyLimitLayer`];
//! 6. the access guard and the Connect router.
//!
//! Slow *headers* (slowloris) are handled below this layer, by the connection builder in [`super::server`]:
//! no middleware runs before the headers have arrived. The probes (`/livez`, `/readyz`) are outside this
//! stack: a saturated instance must still answer them.

use std::any::Any;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::header::{CONTENT_LENGTH, CONTENT_TYPE};
use axum::middleware::{Next, from_fn_with_state};
use axum::response::Response;
use connectrpc::{ConnectError, ErrorCode};
use tokio::sync::Semaphore;
use tower_http::catch_panic::{CatchPanicLayer, ResponseForPanic};
use tower_http::limit::RequestBodyLimitLayer;

use super::errors::error_response;
use super::observe;

const SHED_RETRY_AFTER_SECONDS: u32 = 1;

/// The limits of the RPC path (`AEDST_REQUEST_TIMEOUT_SECONDS`, `AEDST_MAX_REQUEST_BYTES`,
/// `AEDST_MAX_IN_FLIGHT`).
#[derive(Debug, Clone)]
pub struct Protection {
    /// The longest a request may be processed.
    pub request_timeout: Duration,
    /// The largest request body accepted.
    pub max_request_bytes: usize,
    /// The most requests processed at once; `0` turns load shedding off.
    pub max_in_flight: usize,
    /// Every procedure this process serves: the only values a metrics label may take (an attacker's random
    /// path must not mint a new time series).
    pub procedures: Vec<String>,
}

struct Shared {
    request_timeout: Duration,
    max_request_bytes: u64,
    permits: Option<Arc<Semaphore>>,
}

/// Wraps `rpc` (the access guard and the Connect router) in the protective layers.
pub fn protect(rpc: axum::Router, protection: &Protection) -> axum::Router {
    let shared = Arc::new(Shared {
        request_timeout: protection.request_timeout,
        max_request_bytes: u64::try_from(protection.max_request_bytes).unwrap_or(u64::MAX),
        permits: (protection.max_in_flight > 0)
            .then(|| Arc::new(Semaphore::new(protection.max_in_flight.min(Semaphore::MAX_PERMITS)))),
    });
    let observed = Arc::new(observe::Observe::new(&protection.procedures));
    rpc.layer(RequestBodyLimitLayer::new(protection.max_request_bytes))
        .layer(from_fn_with_state(Arc::clone(&shared), declared_length))
        .layer(from_fn_with_state(Arc::clone(&shared), timeout))
        .layer(from_fn_with_state(shared, shed))
        .layer(CatchPanicLayer::custom(PanicResponse))
        .layer(from_fn_with_state(observed, observe::middleware))
}

/// Refuses a body whose declared length is over the cap without reading it.
async fn declared_length(State(shared): State<Arc<Shared>>, request: Request, next: Next) -> Response {
    let declared = request
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    if declared.is_some_and(|length| length > shared.max_request_bytes) {
        let error = ConnectError::new(ErrorCode::ResourceExhausted, "request body is larger than the limit");
        return error_response(request.headers().get(CONTENT_TYPE), &error, None);
    }
    next.run(request).await
}

/// Ends a request that runs longer than the request timeout.
async fn timeout(State(shared): State<Arc<Shared>>, request: Request, next: Next) -> Response {
    let content_type = request.headers().get(CONTENT_TYPE).cloned();
    if let Ok(response) = tokio::time::timeout(shared.request_timeout, next.run(request)).await {
        return response;
    }
    tracing::warn!(timeout = ?shared.request_timeout, "request timed out");
    let error = ConnectError::new(ErrorCode::DeadlineExceeded, "request timed out");
    error_response(content_type.as_ref(), &error, None)
}

/// Sheds the request when `max_in_flight` are already being processed.
async fn shed(State(shared): State<Arc<Shared>>, request: Request, next: Next) -> Response {
    let Some(permits) = &shared.permits else {
        return next.run(request).await;
    };
    let Ok(_permit) = Arc::clone(permits).try_acquire_owned() else {
        let error = ConnectError::new(ErrorCode::ResourceExhausted, "server is busy, retry shortly");
        return error_response(request.headers().get(CONTENT_TYPE), &error, Some(SHED_RETRY_AFTER_SECONDS));
    };
    next.run(request).await
}

/// Answers a panicking request with `internal` and logs the panic message.
#[derive(Clone, Copy, Debug)]
pub struct PanicResponse;

impl ResponseForPanic for PanicResponse {
    type ResponseBody = Body;

    fn response_for_panic(&mut self, _panic: Box<dyn Any + Send + 'static>) -> Response<Body> {
        // The panic hook (`observability::install_panic_hook`) has already logged the message and location.
        tracing::error!("a request handler panicked; answering internal");
        error_response(None, &ConnectError::new(ErrorCode::Internal, "internal error"), None)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use axum::http::StatusCode;
    use axum::routing::post;
    use tokio::net::TcpListener;
    use tokio::sync::watch;

    use super::*;
    use crate::platform::httpserver::server::{self, ServeOptions};

    fn protection(max_in_flight: usize) -> Protection {
        Protection {
            request_timeout: Duration::from_millis(300),
            max_request_bytes: 1024,
            max_in_flight,
            procedures: vec!["/slow".into(), "/fast".into(), "/panic".into()],
        }
    }

    async fn slow() -> &'static str {
        tokio::time::sleep(Duration::from_secs(5)).await;
        "late"
    }

    async fn fast() -> &'static str {
        "ok"
    }

    async fn gated(State(gate): State<Arc<tokio::sync::Notify>>) -> &'static str {
        gate.notified().await;
        "released"
    }

    async fn boom() -> &'static str {
        panic!("the handler under test panics on purpose")
    }

    /// Serves `router` behind `protect` on an ephemeral port.
    async fn serve(router: axum::Router, protection: &Protection) -> (String, watch::Sender<bool>) {
        let app = protect(router, protection);
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let (stop_tx, stop_rx) = watch::channel(false);
        let options = ServeOptions {
            read_header_timeout: Duration::from_secs(5),
            max_header_bytes: 64 << 10,
            max_connections: 0,
            idle_timeout: Duration::from_secs(60),
            grace: Duration::from_secs(1),
        };
        tokio::spawn(server::serve(listener, app, options, stop_rx));
        (url, stop_tx)
    }

    #[tokio::test]
    async fn a_slow_request_ends_at_the_request_timeout() {
        let router = axum::Router::new().route("/slow", post(slow)).route("/fast", post(fast));
        let (url, _stop) = serve(router, &protection(0)).await;
        let client = reqwest::Client::new();
        let started = std::time::Instant::now();
        let slow = client.post(format!("{url}/slow")).header("content-type", "application/json").body("{}").send().await.unwrap();
        assert_eq!(slow.status(), StatusCode::GATEWAY_TIMEOUT);
        assert!(started.elapsed() < Duration::from_secs(3));
        let fast = client.post(format!("{url}/fast")).send().await.unwrap();
        assert_eq!(fast.status(), StatusCode::OK);
        assert!(fast.headers().contains_key("x-request-id"), "every answer carries a request id");
    }

    #[tokio::test]
    async fn a_declared_or_streamed_body_over_the_limit_is_refused() {
        let router = axum::Router::new().route("/fast", post(fast));
        let (url, _stop) = serve(router, &protection(0)).await;
        let client = reqwest::Client::new();
        let declared = client.post(format!("{url}/fast")).body(vec![0_u8; 4096]).send().await.unwrap();
        assert_eq!(declared.status(), StatusCode::TOO_MANY_REQUESTS, "resource_exhausted, as Go answers");
        let small = client.post(format!("{url}/fast")).body(vec![0_u8; 100]).send().await.unwrap();
        assert_eq!(small.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn requests_beyond_max_in_flight_are_shed_with_retry_after() {
        let gate = Arc::new(tokio::sync::Notify::new());
        let router = axum::Router::new()
            .route("/slow", post(gated))
            .route("/fast", post(fast))
            .with_state(Arc::clone(&gate));
        let mut limits = protection(1);
        limits.request_timeout = Duration::from_secs(10);
        let (url, _stop) = serve(router, &limits).await;
        let client = reqwest::Client::new();
        let occupied = {
            let (client, url) = (client.clone(), url.clone());
            tokio::spawn(async move { client.post(format!("{url}/slow")).send().await.unwrap().status() })
        };
        tokio::time::sleep(Duration::from_millis(150)).await;
        let shed = client.post(format!("{url}/fast")).send().await.unwrap();
        assert_eq!(shed.status(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(shed.headers()["retry-after"], "1");
        gate.notify_one();
        assert_eq!(occupied.await.unwrap(), StatusCode::OK);
        assert_eq!(client.post(format!("{url}/fast")).send().await.unwrap().status(), StatusCode::OK, "the slot is free again");
    }

    #[tokio::test]
    async fn a_panicking_handler_costs_one_request_not_the_server() {
        let calls = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&calls);
        let router = axum::Router::new().route("/panic", post(boom)).route(
            "/fast",
            post(move || {
                let counted = Arc::clone(&counted);
                async move {
                    counted.fetch_add(1, Ordering::SeqCst);
                    "ok"
                }
            }),
        );
        let (url, _stop) = serve(router, &protection(0)).await;
        let client = reqwest::Client::new();
        let crashed = client.post(format!("{url}/panic")).send().await.unwrap();
        assert_eq!(crashed.status(), StatusCode::INTERNAL_SERVER_ERROR);
        assert_eq!(client.post(format!("{url}/fast")).send().await.unwrap().status(), StatusCode::OK);
        assert_eq!(calls.load(Ordering::SeqCst), 1, "the process and its other requests survived");
    }
}
