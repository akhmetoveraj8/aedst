//! Request telemetry, the outermost layer of the RPC path: a request id, a span per request and the RED
//! metrics (rate, errors, duration) plus the number in flight. With `OTEL_EXPORTER_OTLP_ENDPOINT` set the
//! spans reach the trace backend through `tracing-opentelemetry` and the instruments through the global meter
//! provider ([`crate::platform::observability`]); without it the meters are no-ops and the logs still carry
//! the request id.
//!
//! - Trace context: the caller's W3C `traceparent`/`tracestate` is the parent of the request's span, so the
//!   trace of the ingress or the Go server (`hybrid`) continues here instead of starting over. The span is an
//!   OpenTelemetry server span named after the procedure.
//! - `x-request-id`: a caller's id is kept when it is short and made of `[A-Za-z0-9._:-]` (it goes into logs
//!   and a response header, so nothing else is trusted), otherwise a UUID v7 is minted. It is echoed in the
//!   response and stored in the request extensions as [`RequestId`].
//! - `aedst_rpc_requests{procedure,status_class}`, `aedst_rpc_duration_seconds{procedure,status_class}`,
//!   `aedst_rpc_in_flight`. The `procedure` label takes only the values of procedures this process serves
//!   (anything else is `unknown`): a client choosing its own path must not mint time series.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue};
use axum::middleware::Next;
use axum::response::Response;
use opentelemetry::KeyValue;
use opentelemetry::metrics::{Counter, Histogram, UpDownCounter};
use opentelemetry_http::HeaderExtractor;
use tracing::Instrument as _;
use tracing_opentelemetry::{OpenTelemetrySpanExt as _, SetParentError};
use uuid::Uuid;

const REQUEST_ID_HEADER: &str = "x-request-id";
const MAX_REQUEST_ID_LEN: usize = 64;
const METER: &str = "aedst-server-rust";

/// The id of the current request, in the request extensions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RequestId(pub String);

/// The instruments and the label table. Built once.
pub struct Observe {
    /// `procedure` label values, built once so a request clones a reference count instead of formatting.
    procedures: HashMap<String, KeyValue>,
    unknown: KeyValue,
    requests: Counter<u64>,
    duration: Histogram<f64>,
    in_flight: UpDownCounter<i64>,
}

impl Observe {
    /// Instruments for the procedures `procedures`.
    #[must_use]
    pub fn new(procedures: &[String]) -> Self {
        let meter = opentelemetry::global::meter(METER);
        Self {
            procedures: procedures
                .iter()
                .map(|procedure| (procedure.clone(), KeyValue::new("procedure", procedure.clone())))
                .collect(),
            unknown: KeyValue::new("procedure", "unknown"),
            requests: meter
                .u64_counter("aedst_rpc_requests")
                .with_description("RPC requests by procedure and HTTP status class.")
                .build(),
            duration: meter
                .f64_histogram("aedst_rpc_duration_seconds")
                .with_description("Time to answer an RPC, by procedure and HTTP status class.")
                .with_unit("s")
                .build(),
            in_flight: meter
                .i64_up_down_counter("aedst_rpc_in_flight")
                .with_description("RPC requests being processed right now.")
                .build(),
        }
    }
}

/// Counts a request as in flight until it ends, however it ends: an abandoned request (the client went away
/// and the future was dropped) must not leave the gauge too high.
struct InFlight<'a>(&'a UpDownCounter<i64>);

impl<'a> InFlight<'a> {
    fn enter(counter: &'a UpDownCounter<i64>) -> Self {
        counter.add(1, &[]);
        Self(counter)
    }
}

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        self.0.add(-1, &[]);
    }
}

fn status_class(status: u16) -> &'static str {
    match status {
        100..=199 => "1xx",
        200..=299 => "2xx",
        300..=399 => "3xx",
        400..=499 => "4xx",
        _ => "5xx",
    }
}

fn valid_request_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_REQUEST_ID_LEN
        && value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b':'))
}

fn request_id(headers: &HeaderMap) -> String {
    headers
        .get(REQUEST_ID_HEADER)
        .and_then(|value| value.to_str().ok())
        .filter(|value| valid_request_id(value))
        .map_or_else(|| Uuid::now_v7().to_string(), str::to_owned)
}

/// The middleware: id, span, metrics.
pub async fn middleware(State(observe): State<Arc<Observe>>, mut request: Request, next: Next) -> Response {
    let started = Instant::now();
    let procedure = observe.procedures.get(request.uri().path()).unwrap_or(&observe.unknown).clone();
    let id = request_id(request.headers());
    request.extensions_mut().insert(RequestId(id.clone()));
    let name = procedure.value.as_str();
    let span = tracing::info_span!(
        "rpc",
        otel.name = %name,
        otel.kind = "server",
        rpc.method = %name,
        procedure = %name,
        request_id = %id,
        http.response.status_code = tracing::field::Empty,
    );
    let parent = opentelemetry::global::get_text_map_propagator(|propagator| {
        propagator.extract(&HeaderExtractor(request.headers()))
    });
    // Without an exporter there is no OpenTelemetry layer and nothing to attach to: not worth a log line.
    if let Err(error) = span.set_parent(parent)
        && !matches!(error, SetParentError::LayerNotFound)
    {
        tracing::debug!(%error, "could not attach the caller's trace context");
    }

    let _in_flight = InFlight::enter(&observe.in_flight);
    let mut response = next.run(request).instrument(span.clone()).await;

    let status = response.status().as_u16();
    span.record("http.response.status_code", status);
    let labels = [procedure, KeyValue::new("status_class", status_class(status))];
    observe.requests.add(1, &labels);
    observe.duration.record(started.elapsed().as_secs_f64(), &labels);
    if status >= 500 {
        span.in_scope(|| tracing::warn!(status, elapsed = ?started.elapsed(), "request failed"));
    } else {
        span.in_scope(|| tracing::debug!(status, elapsed = ?started.elapsed(), "request done"));
    }
    if let Ok(value) = HeaderValue::from_str(&id) {
        response.headers_mut().insert(REQUEST_ID_HEADER, value);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_short_plain_request_ids_are_kept() {
        assert!(valid_request_id("0190f5c8-7a1b-7c3d-8e4f-1234567890ab"));
        assert!(valid_request_id("trace:abc_1.2"));
        assert!(!valid_request_id(""));
        assert!(!valid_request_id(&"a".repeat(65)));
        assert!(!valid_request_id("a b"), "a space");
        assert!(!valid_request_id("a\nb"), "a newline would split a log line");
        assert!(!valid_request_id("é"), "non-ASCII");
    }

    #[test]
    fn a_missing_or_bad_id_is_replaced_by_a_uuid() {
        let mut headers = HeaderMap::new();
        let minted = request_id(&headers);
        assert!(Uuid::parse_str(&minted).is_ok());
        headers.insert(REQUEST_ID_HEADER, HeaderValue::from_static("client-id-7"));
        assert_eq!(request_id(&headers), "client-id-7");
        headers.insert(REQUEST_ID_HEADER, HeaderValue::from_static("bad id"));
        assert!(Uuid::parse_str(&request_id(&headers)).is_ok());
    }

    #[test]
    fn a_w3c_traceparent_becomes_the_parent_context() {
        use opentelemetry::propagation::TextMapPropagator as _;
        use opentelemetry::trace::TraceContextExt as _;
        let mut headers = HeaderMap::new();
        headers.insert(
            "traceparent",
            HeaderValue::from_static("00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01"),
        );
        let propagator = opentelemetry_sdk::propagation::TraceContextPropagator::new();
        let cx = propagator.extract(&HeaderExtractor(&headers));
        let parent = cx.span().span_context().clone();
        assert!(parent.is_valid() && parent.is_remote());
        assert_eq!(parent.trace_id().to_string(), "4bf92f3577b34da6a3ce929d0e0e4736");
    }

    #[test]
    fn status_classes() {
        assert_eq!(status_class(200), "2xx");
        assert_eq!(status_class(404), "4xx");
        assert_eq!(status_class(503), "5xx");
    }

    #[test]
    fn an_unknown_path_gets_the_unknown_label_not_its_own() {
        let observe = Observe::new(&["/a.v1.A/Get".to_owned()]);
        assert!(observe.procedures.contains_key("/a.v1.A/Get"));
        assert!(!observe.procedures.contains_key("/anything/else"));
    }
}
