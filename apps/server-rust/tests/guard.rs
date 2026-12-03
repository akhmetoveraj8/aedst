//! The access guard through the real HTTP stack: the accept loop, the protective layers, the guard, an
//! identity provider that serves a key set, and signed tokens. Every answer the guard gives (and the order
//! it gives them in) is asserted; the behaviour is Go's `AuthInterceptor` + `RoleInterceptor` (ADR-0027
//! sections 3 and 5).
//!
//! The tokens are signed with a symmetric test key because the test needs a signer and a verifier that share a
//! key without a private-key literal in the repository. The verifier object here is built directly (the
//! configuration validator that forbids `HS*` in a real deployment is not involved) and nothing outside this
//! file uses symmetric algorithms.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use aedst_server_rust::platform::auth::OidcVerifier;
use aedst_server_rust::platform::cache::RateLimiter;
use aedst_server_rust::platform::config::{LimitSettings, OidcSettings};
use aedst_server_rust::platform::httpserver::access::{AccessPolicy, Guard};
use aedst_server_rust::platform::httpserver::limits::Limits;
use aedst_server_rust::platform::httpserver::health::Health;
use aedst_server_rust::platform::httpserver::protect::Protection;
use aedst_server_rust::platform::httpserver::server::{self, ServeOptions};
use aedst_server_rust::platform::httpserver;
use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use jsonwebtoken::{Algorithm, EncodingKey, Header};
use reqwest::StatusCode;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio::sync::watch;

const ISSUER: &str = "https://idp.test";
const AUDIENCE: &str = "aedst-api";
const KEY_MATERIAL: &[u8] = b"guard-test-only-key-material-0123456789";
const OTHER_KEY_MATERIAL: &[u8] = b"another-test-only-key-material-9876543";
const GET: &str = "/aedst.tasks.v1.TasksService/GetTask";
const DELETE: &str = "/aedst.tasks.v1.TasksService/DeleteTask";
const PING: &str = "/aedst.public.v1.PublicService/Ping";
const UNKNOWN: &str = "/aedst.other.v1.OtherService/Anything";

/// An identity provider that publishes the test key set.
async fn spawn_idp() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/jwks", listener.local_addr().unwrap());
    let body = format!(
        r#"{{"keys":[{{"kty":"oct","kid":"k1","alg":"HS256","k":"{}"}}]}}"#,
        URL_SAFE_NO_PAD.encode(KEY_MATERIAL)
    );
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let body = body.clone();
            tokio::spawn(async move {
                let mut request = [0_u8; 2048];
                let _ = stream.read(&mut request).await;
                let reply = format!(
                    "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    url
}

struct TestServer {
    base: String,
    client: reqwest::Client,
    health: Arc<Health>,
    _stop: watch::Sender<bool>,
}

/// Go's default budgets.
fn go_limits() -> LimitSettings {
    LimitSettings {
        trusted_proxy_hops: 0,
        auth_per_minute: 30,
        auth_fail_per_minute: 60,
        api_per_minute: 1200,
        procedures: BTreeMap::new(),
    }
}

async fn start(jwks_url: &str) -> TestServer {
    start_with(jwks_url, &go_limits()).await
}

async fn start_with(jwks_url: &str, limits: &LimitSettings) -> TestServer {
    let settings = OidcSettings {
        issuer: ISSUER.into(),
        audience: AUDIENCE.into(),
        jwks_url: Some(jwks_url.into()),
        algorithms: vec!["HS256".into()],
        token_types: vec!["JWT".into()],
        roles_claim: "roles".into(),
        roles_org: String::new(),
        tenant_claim: String::new(),
        tenant_required: false,
        clock_skew: Duration::from_secs(30),
        require_https: false,
    };
    let verifier = Arc::new(OidcVerifier::new(settings).unwrap());
    let builtin = vec![("/aedst.tasks.v1.TasksService/*".to_owned(), vec!["authenticated".to_owned()])];
    let overrides = BTreeMap::from([(DELETE.to_owned(), vec!["admin".to_owned()])]);
    let procedures = vec![GET.to_owned(), DELETE.to_owned(), PING.to_owned()];
    let public = vec![PING.to_owned()];
    let policy = AccessPolicy::build(&builtin, &overrides, &public, &procedures).unwrap();
    let limits = Limits::build(RateLimiter::new(None), limits, &[], &public, &procedures).unwrap();
    let guard = Arc::new(Guard { policy, verifier, limits });
    let health = Arc::new(Health::new());
    let protection = Protection {
        request_timeout: Duration::from_secs(10),
        max_request_bytes: 1 << 20,
        max_in_flight: 100,
        procedures,
    };
    let app = httpserver::app(connectrpc::Router::new(), guard, Arc::clone(&health), &protection);
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (stop_tx, stop_rx) = watch::channel(false);
    let options = ServeOptions {
        read_header_timeout: Duration::from_secs(5),
        max_header_bytes: 64 << 10,
        max_connections: 0,
        idle_timeout: Duration::from_secs(60),
        grace: Duration::from_secs(1),
    };
    tokio::spawn(server::serve(listener, app, options, stop_rx));
    TestServer { base, client: reqwest::Client::new(), health, _stop: stop_tx }
}

fn token(roles: &[&str], expires_in: i64, key: &[u8]) -> String {
    let now = time::OffsetDateTime::now_utc().unix_timestamp();
    let claims = serde_json::json!({
        "iss": ISSUER, "aud": AUDIENCE, "sub": "user-1", "exp": now + expires_in, "roles": roles,
    });
    let mut header = Header::new(Algorithm::HS256);
    header.kid = Some("k1".into());
    jsonwebtoken::encode(&header, &claims, &EncodingKey::from_secret(key)).unwrap()
}

impl TestServer {
    fn call(&self, procedure: &str, bearer: Option<&str>) -> reqwest::RequestBuilder {
        let request = self
            .client
            .post(format!("{}{procedure}", self.base))
            .header("content-type", "application/json")
            .header("connect-protocol-version", "1")
            .body("{}");
        match bearer {
            Some(token) => request.header("authorization", format!("Bearer {token}")),
            None => request,
        }
    }
}

async fn denied(response: reqwest::Response, status: StatusCode, message: &str) {
    assert_eq!(response.status(), status);
    let body = response.text().await.unwrap();
    assert!(body.contains(message), "{body:?} should contain {message:?}");
}

#[tokio::test]
async fn the_guard_answers_in_go_s_order() {
    let server = start(&spawn_idp().await).await;
    let user = token(&[], 3600, KEY_MATERIAL);
    let admin = token(&["admin"], 3600, KEY_MATERIAL);

    // 2. no bearer, then a refused one: unauthenticated
    denied(server.call(GET, None).send().await.unwrap(), StatusCode::UNAUTHORIZED, "missing bearer token").await;
    let basic = server.call(GET, None).header("authorization", "Basic abc").send().await.unwrap();
    denied(basic, StatusCode::UNAUTHORIZED, "missing bearer token").await;
    denied(server.call(GET, Some("garbage")).send().await.unwrap(), StatusCode::UNAUTHORIZED, "invalid or expired token").await;
    let expired = token(&[], -3600, KEY_MATERIAL);
    denied(server.call(GET, Some(&expired)).send().await.unwrap(), StatusCode::UNAUTHORIZED, "invalid or expired token").await;
    let forged = token(&["admin"], 3600, OTHER_KEY_MATERIAL);
    denied(server.call(DELETE, Some(&forged)).send().await.unwrap(), StatusCode::UNAUTHORIZED, "invalid or expired token").await;

    // 3. a valid token on a procedure nobody wrote a policy for: deny by default
    denied(server.call(UNKNOWN, Some(&user)).send().await.unwrap(), StatusCode::FORBIDDEN, "procedure has no access policy").await;

    // 4. roles: any signed-in user may read, only an admin may delete
    let allowed = server.call(GET, Some(&user)).send().await.unwrap();
    assert!(
        allowed.status() != StatusCode::UNAUTHORIZED && allowed.status() != StatusCode::FORBIDDEN,
        "the guard let the caller through (the empty router then answers {})",
        allowed.status()
    );
    denied(server.call(DELETE, Some(&user)).send().await.unwrap(), StatusCode::FORBIDDEN, "insufficient role").await;
    let admin_delete = server.call(DELETE, Some(&admin)).send().await.unwrap();
    assert!(admin_delete.status() != StatusCode::FORBIDDEN && admin_delete.status() != StatusCode::UNAUTHORIZED);

    // 1. a public procedure needs no token at all
    let public = server.call(PING, None).send().await.unwrap();
    assert!(public.status() != StatusCode::UNAUTHORIZED && public.status() != StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn an_unreachable_identity_provider_is_unavailable_with_retry_after_not_unauthenticated() {
    let server = start("http://127.0.0.1:1/jwks").await;
    let user = token(&[], 3600, KEY_MATERIAL);
    let response = server.call(GET, Some(&user)).send().await.unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response.headers()["retry-after"], "5");
    let body = response.text().await.unwrap();
    assert!(body.contains("authentication temporarily unavailable"), "{body}");
    // A second request is answered from the negative cache, at once.
    let started = std::time::Instant::now();
    let again = server.call(GET, Some(&user)).send().await.unwrap();
    assert_eq!(again.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert!(started.elapsed() < Duration::from_secs(1));
}

#[tokio::test]
async fn a_grpc_client_gets_a_grpc_status_not_a_json_body() {
    let server = start(&spawn_idp().await).await;
    let response = server
        .client
        .post(format!("{}{GET}", server.base))
        .header("content-type", "application/grpc+proto")
        .body(vec![0_u8; 5])
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK, "gRPC carries errors in grpc-status");
    assert_eq!(response.headers()["grpc-status"], "16", "unauthenticated");
    assert_eq!(response.headers()["grpc-message"], "missing bearer token");
}

#[tokio::test]
async fn probes_bypass_the_guard_and_every_answer_carries_a_request_id() {
    let server = start(&spawn_idp().await).await;
    assert_eq!(server.client.get(format!("{}/livez", server.base)).send().await.unwrap().status(), StatusCode::OK);
    let not_ready = server.client.get(format!("{}/readyz", server.base)).send().await.unwrap();
    assert_eq!(not_ready.status(), StatusCode::SERVICE_UNAVAILABLE, "not ready before the first successful check");
    server.health.set_ready(true);
    assert_eq!(server.client.get(format!("{}/readyz", server.base)).send().await.unwrap().status(), StatusCode::OK);
    server.health.start_draining();
    let draining = server.client.get(format!("{}/readyz", server.base)).send().await.unwrap();
    assert_eq!(draining.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(draining.text().await.unwrap(), "draining");

    let id = "client-supplied-id-1";
    let echoed = server.call(GET, None).header("x-request-id", id).send().await.unwrap();
    assert_eq!(echoed.headers()["x-request-id"], id);
    let replaced = server.call(GET, None).header("x-request-id", "not valid!").send().await.unwrap();
    assert_ne!(replaced.headers()["x-request-id"], "not valid!");
}

#[tokio::test]
async fn http_2_prior_knowledge_reaches_the_guard_too() {
    let server = start(&spawn_idp().await).await;
    let h2 = reqwest::Client::builder().http2_prior_knowledge().build().unwrap();
    let response = h2
        .post(format!("{}{GET}", server.base))
        .header("content-type", "application/grpc+proto")
        .body(vec![0_u8; 5])
        .send()
        .await
        .unwrap();
    assert_eq!(response.version(), reqwest::Version::HTTP_2);
    assert_eq!(response.headers()["grpc-status"], "16");
}

#[tokio::test]
async fn an_address_that_spent_its_failure_budget_is_refused_before_its_token_is_read() {
    let limits = LimitSettings { auth_fail_per_minute: 2, ..go_limits() };
    let server = start_with(&spawn_idp().await, &limits).await;
    let user = token(&[], 3600, KEY_MATERIAL);
    denied(server.call(GET, None).send().await.unwrap(), StatusCode::UNAUTHORIZED, "missing bearer token").await;
    denied(server.call(GET, Some("garbage")).send().await.unwrap(), StatusCode::UNAUTHORIZED, "invalid or expired token").await;
    let refused = server.call(GET, Some(&user)).send().await.unwrap();
    assert_eq!(refused.headers()["retry-after"], "60");
    denied(refused, StatusCode::TOO_MANY_REQUESTS, "too many failed authentication attempts").await;
}

#[tokio::test]
async fn public_procedures_are_limited_per_address_and_callers_per_user() {
    let limits = LimitSettings { auth_per_minute: 1, api_per_minute: 1, ..go_limits() };
    let server = start_with(&spawn_idp().await, &limits).await;
    let first = server.call(PING, None).send().await.unwrap();
    assert_ne!(first.status(), StatusCode::TOO_MANY_REQUESTS);
    let second = server.call(PING, None).send().await.unwrap();
    assert_eq!(second.headers()["retry-after"], "1");
    denied(second, StatusCode::TOO_MANY_REQUESTS, "rate limit exceeded").await;

    let user = token(&[], 3600, KEY_MATERIAL);
    assert_ne!(server.call(GET, Some(&user)).send().await.unwrap().status(), StatusCode::TOO_MANY_REQUESTS);
    denied(server.call(GET, Some(&user)).send().await.unwrap(), StatusCode::TOO_MANY_REQUESTS, "rate limit exceeded").await;
}
