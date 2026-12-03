//! Domain error to Connect error, the counterpart of `httpserver.ToConnectError`: the same codes and the
//! same client messages (ADR-0027 section 3). An unclassified error is a generic `internal`; its real cause
//! is logged here, never sent.

use axum::body::Body;
use axum::http::{HeaderMap, HeaderValue, Response, StatusCode, header};
use connectrpc::{ConnectError, ErrorCode};

use crate::shared::errors::{Error, Kind};

const INTERNAL_MESSAGE: &str = "internal error";
const UNCLASSIFIED_MESSAGE: &str = "request failed";

/// `Retry-After` of a domain-level `resource_exhausted` (Go's `rateLimitRetrySeconds`).
const RATE_LIMIT_RETRY_SECONDS: u32 = 1;
/// `Retry-After` of `unavailable` (Go's `retryAfterSeconds`): long enough for a restart or a failover.
const UNAVAILABLE_RETRY_SECONDS: u32 = 5;

/// Maps a domain error and logs what the client does not see. `resource_exhausted` and `unavailable` carry
/// `Retry-After` like Go's (1 s and 5 s).
#[must_use]
pub fn to_connect_error(error: &Error) -> ConnectError {
    let message = if error.message.is_empty() {
        UNCLASSIFIED_MESSAGE
    } else {
        error.message.as_str()
    };
    let code = match error.kind {
        Kind::NotFound => ErrorCode::NotFound,
        Kind::AlreadyExists => ErrorCode::AlreadyExists,
        Kind::Conflict => ErrorCode::Aborted,
        Kind::Validation => ErrorCode::InvalidArgument,
        Kind::Unauthorized => ErrorCode::Unauthenticated,
        Kind::RateLimited => ErrorCode::ResourceExhausted,
        Kind::Forbidden => ErrorCode::PermissionDenied,
        Kind::FailedPrecondition => ErrorCode::FailedPrecondition,
        Kind::Unavailable => ErrorCode::Unavailable,
        Kind::Timeout => ErrorCode::DeadlineExceeded,
        Kind::Unknown => {
            tracing::error!(error = %error, "request failed");
            return ConnectError::new(ErrorCode::Internal, INTERNAL_MESSAGE);
        }
    };
    if matches!(error.kind, Kind::Unavailable | Kind::Timeout) {
        tracing::warn!(error = %error, "request failed");
    }
    let retry_after = match error.kind {
        Kind::RateLimited => Some(RATE_LIMIT_RETRY_SECONDS),
        Kind::Unavailable => Some(UNAVAILABLE_RETRY_SECONDS),
        _ => None,
    };
    let connect = ConnectError::new(code, message);
    match retry_after {
        Some(seconds) => {
            let mut headers = HeaderMap::new();
            headers.insert(header::RETRY_AFTER, HeaderValue::from(seconds));
            connect.with_headers(headers)
        }
        None => connect,
    }
}

/// The gRPC status number of a code (the same numbering Connect uses).
fn grpc_status(code: ErrorCode) -> u16 {
    match code {
        ErrorCode::Canceled => 1,
        ErrorCode::InvalidArgument => 3,
        ErrorCode::DeadlineExceeded => 4,
        ErrorCode::NotFound => 5,
        ErrorCode::AlreadyExists => 6,
        ErrorCode::PermissionDenied => 7,
        ErrorCode::ResourceExhausted => 8,
        ErrorCode::FailedPrecondition => 9,
        ErrorCode::Aborted => 10,
        ErrorCode::OutOfRange => 11,
        ErrorCode::Unimplemented => 12,
        ErrorCode::Internal => 13,
        ErrorCode::Unavailable => 14,
        ErrorCode::DataLoss => 15,
        ErrorCode::Unauthenticated => 16,
        // `ErrorCode` is #[non_exhaustive]; `Unknown` and any future code are gRPC UNKNOWN.
        _ => 2,
    }
}

/// The Connect protocol's name of a code (`connectrpc.com` "Error codes").
fn connect_code_name(code: ErrorCode) -> &'static str {
    match code {
        ErrorCode::Canceled => "canceled",
        ErrorCode::InvalidArgument => "invalid_argument",
        ErrorCode::DeadlineExceeded => "deadline_exceeded",
        ErrorCode::NotFound => "not_found",
        ErrorCode::AlreadyExists => "already_exists",
        ErrorCode::PermissionDenied => "permission_denied",
        ErrorCode::ResourceExhausted => "resource_exhausted",
        ErrorCode::FailedPrecondition => "failed_precondition",
        ErrorCode::Aborted => "aborted",
        ErrorCode::OutOfRange => "out_of_range",
        ErrorCode::Unimplemented => "unimplemented",
        ErrorCode::Internal => "internal",
        ErrorCode::Unavailable => "unavailable",
        ErrorCode::DataLoss => "data_loss",
        ErrorCode::Unauthenticated => "unauthenticated",
        _ => "unknown",
    }
}

/// The protocol a request spoke, from its `Content-Type`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Protocol {
    /// gRPC or gRPC-Web: a trailers-only answer (status in the headers, HTTP 200).
    Grpc,
    /// Connect streaming (`application/connect+*`): HTTP 200 and one end-of-stream envelope with the error.
    ConnectStream,
    /// Connect unary (or anything unknown): the JSON error body with the matching HTTP status.
    ConnectUnary,
}

fn protocol_of(content_type: &str) -> Protocol {
    if content_type.starts_with("application/grpc") {
        Protocol::Grpc // also application/grpc-web, application/grpc-web-text
    } else if content_type.starts_with("application/connect+") {
        Protocol::ConnectStream
    } else {
        Protocol::ConnectUnary
    }
}

/// The end-of-stream envelope of the Connect streaming protocol: flag `0x02`, a big-endian length, then
/// `{"error":{"code":...,"message":...}}`.
fn end_stream_envelope(error: &ConnectError) -> Vec<u8> {
    let mut body = serde_json::Map::new();
    body.insert("code".into(), connect_code_name(error.code).into());
    if let Some(message) = &error.message {
        body.insert("message".into(), message.as_str().into());
    }
    let json = serde_json::json!({ "error": body }).to_string().into_bytes();
    let mut frame = Vec::with_capacity(5 + json.len());
    frame.push(0x02);
    frame.extend_from_slice(&u32::try_from(json.len()).unwrap_or(u32::MAX).to_be_bytes());
    frame.extend_from_slice(&json);
    frame
}

/// An error response written before the Connect dispatcher runs (the access guard, the request timeout, load
/// shedding), in the protocol the client spoke:
///
/// - gRPC and gRPC-Web: "trailers-only" (`grpc-status`/`grpc-message` headers, HTTP 200) with the request's own
///   content type echoed, so a gRPC-Web client sees `application/grpc-web*`, never `application/grpc`;
/// - Connect streaming: HTTP 200 and an end-of-stream envelope carrying the error;
/// - Connect unary: the JSON error body and its HTTP status.
///
/// `retry_after` sets `Retry-After` in seconds.
#[must_use]
pub fn error_response(content_type: Option<&HeaderValue>, error: &ConnectError, retry_after: Option<u32>) -> Response<Body> {
    let text = content_type.and_then(|v| v.to_str().ok()).unwrap_or_default();
    let echoed = || content_type.cloned().unwrap_or_else(|| HeaderValue::from_static("application/grpc"));
    let mut response = match protocol_of(text) {
        Protocol::Grpc => {
            let mut response = Response::new(Body::empty());
            let headers = response.headers_mut();
            headers.insert(header::CONTENT_TYPE, echoed());
            headers.insert("grpc-status", HeaderValue::from(grpc_status(error.code)));
            // Our messages are fixed ASCII phrases, so they need no percent-encoding.
            if let Some(message) = error.message.as_deref().and_then(|m| HeaderValue::from_str(m).ok()) {
                headers.insert("grpc-message", message);
            }
            response
        }
        Protocol::ConnectStream => {
            let mut response = Response::new(Body::from(end_stream_envelope(error)));
            response.headers_mut().insert(header::CONTENT_TYPE, echoed());
            response
        }
        Protocol::ConnectUnary => {
            let mut response = Response::new(Body::from(error.to_json()));
            *response.status_mut() = error.http_status();
            response
                .headers_mut()
                .insert(header::CONTENT_TYPE, HeaderValue::from_static("application/json"));
            return with_retry_after(response, retry_after);
        }
    };
    *response.status_mut() = StatusCode::OK;
    with_retry_after(response, retry_after)
}

fn with_retry_after(mut response: Response<Body>, retry_after: Option<u32>) -> Response<Body> {
    if let Some(seconds) = retry_after {
        response.headers_mut().insert(header::RETRY_AFTER, HeaderValue::from(seconds));
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_and_messages_match_go() {
        let not_found = to_connect_error(&Error::not_found("tasks.Get", "task not found"));
        assert_eq!(not_found.code, ErrorCode::NotFound);
        assert_eq!(not_found.message.as_deref(), Some("task not found"));

        let conflict = to_connect_error(&Error::conflict("tasks.Update", "stale"));
        assert_eq!(conflict.code, ErrorCode::Aborted);

        let unknown = to_connect_error(&Error::wrap(Kind::Unknown, "tasks.List", "boom"));
        assert_eq!(unknown.code, ErrorCode::Internal);
        assert_eq!(unknown.message.as_deref(), Some("internal error"));
    }

    #[test]
    fn answers_in_the_client_protocol() {
        let error = ConnectError::new(ErrorCode::Unauthenticated, "missing bearer token");
        let connect = error_response(None, &error, None);
        assert_eq!(connect.status(), StatusCode::UNAUTHORIZED);

        let grpc_type = HeaderValue::from_static("application/grpc+proto");
        let grpc = error_response(Some(&grpc_type), &error, Some(5));
        assert_eq!(grpc.status(), StatusCode::OK);
        assert_eq!(grpc.headers()["grpc-status"], "16");
        assert_eq!(grpc.headers()[header::RETRY_AFTER], "5");
        assert_eq!(grpc.headers()[header::CONTENT_TYPE], "application/grpc+proto");
    }

    #[test]
    fn a_grpc_web_client_gets_its_own_content_type_back() {
        let error = ConnectError::new(ErrorCode::ResourceExhausted, "server is busy");
        let web_type = HeaderValue::from_static("application/grpc-web+proto");
        let web = error_response(Some(&web_type), &error, Some(1));
        assert_eq!(web.status(), StatusCode::OK);
        assert_eq!(web.headers()[header::CONTENT_TYPE], "application/grpc-web+proto");
        assert_eq!(web.headers()["grpc-status"], "8");
    }

    #[test]
    fn a_connect_stream_gets_an_end_of_stream_envelope() {
        let error = ConnectError::new(ErrorCode::Unauthenticated, "missing bearer token");
        let frame = end_stream_envelope(&error);
        assert_eq!(frame[0], 0x02, "end-of-stream flag");
        let length = u32::from_be_bytes([frame[1], frame[2], frame[3], frame[4]]) as usize;
        assert_eq!(length, frame.len() - 5);
        let json: serde_json::Value = serde_json::from_slice(&frame[5..]).unwrap();
        assert_eq!(json["error"]["code"], "unauthenticated");
        assert_eq!(json["error"]["message"], "missing bearer token");

        let stream_type = HeaderValue::from_static("application/connect+json");
        let response = error_response(Some(&stream_type), &error, None);
        assert_eq!(response.status(), StatusCode::OK, "streams carry errors in the envelope");
        assert_eq!(response.headers()[header::CONTENT_TYPE], "application/connect+json");
    }

    #[test]
    fn rate_limited_and_unavailable_carry_retry_after_like_go() {
        let busy = to_connect_error(&Error::rate_limited("db", "database is busy, retry shortly"));
        assert_eq!(busy.code, ErrorCode::ResourceExhausted);
        assert_eq!(busy.response_headers()[header::RETRY_AFTER], "1");
        let down = to_connect_error(&Error::wrap(Kind::Unavailable, "db", "down"));
        assert_eq!(down.response_headers()[header::RETRY_AFTER], "5");
        assert!(to_connect_error(&Error::not_found("x", "y")).response_headers().is_empty());
    }
}
