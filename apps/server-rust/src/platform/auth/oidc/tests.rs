//! Tests of the key cache against a stand-in identity provider that counts how often it is asked.

use std::sync::atomic::AtomicUsize;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;

use super::*;
use super::keys::{Family, KeyIndex, backoff, family_of_algorithm};

const JWKS: &str = r#"{"keys":[{"kty":"RSA","kid":"k1","use":"sig","alg":"RS256","n":"AQAB","e":"AQAB"}]}"#;

/// A stand-in identity provider that counts how often it is asked.
struct TestIdp {
    url: String,
    hits: Arc<AtomicUsize>,
    healthy: Arc<AtomicBool>,
}

impl TestIdp {
    fn hits(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }

    fn set_healthy(&self, healthy: bool) {
        self.healthy.store(healthy, Ordering::SeqCst);
    }
}

async fn spawn_idp(healthy: bool) -> TestIdp {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/jwks", listener.local_addr().unwrap());
    let hits = Arc::new(AtomicUsize::new(0));
    let flag = Arc::new(AtomicBool::new(healthy));
    let (served, up) = (Arc::clone(&hits), Arc::clone(&flag));
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            served.fetch_add(1, Ordering::SeqCst);
            let ok = up.load(Ordering::SeqCst);
            tokio::spawn(async move {
                let mut request = [0_u8; 2048];
                let _ = stream.read(&mut request).await;
                let (status, body) = if ok { ("200 OK", JWKS) } else { ("500 Internal Server Error", "{}") };
                let reply = format!(
                    "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    TestIdp { url, hits, healthy: flag }
}

fn settings(jwks_url: &str) -> OidcSettings {
    OidcSettings {
        issuer: "https://idp.test".into(),
        audience: "aedst".into(),
        jwks_url: Some(jwks_url.into()),
        algorithms: vec!["RS256".into()],
        token_types: vec!["JWT".into()],
        roles_claim: "roles".into(),
        roles_org: String::new(),
        tenant_claim: String::new(),
        tenant_required: false,
        clock_skew: Duration::from_secs(30),
        require_https: false,
    }
}

fn fast() -> Timing {
    Timing {
        key_ttl: Duration::from_millis(60),
        max_stale: Duration::from_secs(60),
        forced_refresh_interval: Duration::from_millis(300),
        backoff_min: Duration::from_millis(250),
        backoff_max: Duration::from_secs(2),
    }
}

async fn wait_for_hits(idp: &TestIdp, hits: usize) {
    for _ in 0..200 {
        if idp.hits() >= hits {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the identity provider was asked {} times, expected {hits}", idp.hits());
}

#[tokio::test]
async fn a_dead_idp_is_asked_once_per_backoff_not_once_per_request() {
    let idp = spawn_idp(false).await;
    let verifier = OidcVerifier::with_timing(settings(&idp.url), fast()).unwrap();
    for _ in 0..10 {
        let result = verifier.inner.key_for(Some("k1"), Algorithm::RS256).await;
        assert!(matches!(result, Err(VerifyError::Unavailable(_))));
    }
    assert_eq!(idp.hits(), 1, "the negative cache answers without the network");
}

#[tokio::test]
async fn stale_keys_keep_serving_while_the_idp_is_down() {
    let idp = spawn_idp(true).await;
    let verifier = OidcVerifier::with_timing(settings(&idp.url), fast()).unwrap();
    assert!(verifier.inner.key_for(Some("k1"), Algorithm::RS256).await.is_ok());
    assert_eq!(idp.hits(), 1);

    tokio::time::sleep(Duration::from_millis(100)).await; // past key_ttl
    idp.set_healthy(false);
    let started = Instant::now();
    assert!(verifier.inner.key_for(Some("k1"), Algorithm::RS256).await.is_ok(), "stale keys serve");
    assert!(started.elapsed() < Duration::from_millis(50), "no request waits for the network");

    wait_for_hits(&idp, 2).await; // one background refresh, which fails
    for _ in 0..20 {
        assert!(verifier.inner.key_for(Some("k1"), Algorithm::RS256).await.is_ok());
    }
    assert_eq!(idp.hits(), 2, "the backoff holds further refreshes back");
}

#[tokio::test]
async fn keys_that_are_too_old_are_not_trusted() {
    let idp = spawn_idp(true).await;
    let timing = Timing { max_stale: Duration::from_millis(120), ..fast() };
    let verifier = OidcVerifier::with_timing(settings(&idp.url), timing).unwrap();
    assert!(verifier.inner.key_for(Some("k1"), Algorithm::RS256).await.is_ok());
    idp.set_healthy(false);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let result = verifier.inner.key_for(Some("k1"), Algorithm::RS256).await;
    assert!(matches!(result, Err(VerifyError::Unavailable(_))), "fail closed");
}

#[tokio::test]
async fn an_unknown_key_id_forces_at_most_one_refresh_per_interval() {
    let idp = spawn_idp(true).await;
    let timing = Timing { key_ttl: Duration::from_secs(60), ..fast() };
    let verifier = OidcVerifier::with_timing(settings(&idp.url), timing).unwrap();
    assert!(verifier.inner.key_for(Some("k1"), Algorithm::RS256).await.is_ok());
    assert_eq!(idp.hits(), 1);
    for _ in 0..5 {
        let result = verifier.inner.key_for(Some("rotated"), Algorithm::RS256).await;
        assert!(matches!(result, Err(VerifyError::UnknownKey)));
    }
    assert_eq!(idp.hits(), 2, "one forced refresh, then the interval holds");
    tokio::time::sleep(Duration::from_millis(350)).await;
    assert!(verifier.inner.key_for(Some("rotated"), Algorithm::RS256).await.is_err());
    assert_eq!(idp.hits(), 3);
}

#[tokio::test]
async fn concurrent_first_requests_share_one_fetch() {
    let idp = spawn_idp(true).await;
    let verifier = OidcVerifier::with_timing(settings(&idp.url), fast()).unwrap();
    let tasks: Vec<_> = (0..20)
        .map(|_| {
            let inner = Arc::clone(&verifier.inner);
            tokio::spawn(async move { inner.key_for(Some("k1"), Algorithm::RS256).await.is_ok() })
        })
        .collect();
    for task in tasks {
        assert!(task.await.unwrap());
    }
    assert_eq!(idp.hits(), 1);
}

#[test]
fn backoff_grows_is_capped_and_is_jittered_within_twenty_percent() {
    let timing = Timing::default();
    let at = |failures, entropy| backoff(&timing, failures, entropy);
    assert!(at(1, 0) >= Duration::from_millis(800) && at(1, 400) <= Duration::from_millis(1200));
    assert!(at(3, 200) > at(2, 200) && at(2, 200) > at(1, 200));
    assert!(at(50, 400) <= timing.backoff_max.mul_f64(1.2));
    assert!(at(u32::MAX, 0) >= timing.backoff_max.mul_f64(0.8));
}

#[test]
fn a_key_is_found_by_id_or_as_the_only_one_of_its_family() {
    let set: JwkSet = serde_json::from_str(
        r#"{"keys":[
            {"kty":"RSA","kid":"a","n":"AQAB","e":"AQAB"},
            {"kty":"RSA","kid":"b","n":"AQAB","e":"AQAB"},
            {"kty":"oct","kid":"c","k":"c2VjcmV0"}]}"#,
    )
    .unwrap();
    let index = KeyIndex::from_set(&set, &[Family::Rsa, Family::Oct]);
    assert!(index.find(Some("a"), Family::Rsa).is_some());
    assert!(index.find(Some("c"), Family::Rsa).is_none(), "a kid of another family is not a match");
    assert!(index.find(Some("missing"), Family::Rsa).is_none());
    assert!(index.find(None, Family::Rsa).is_none(), "two RSA keys: a token without kid is ambiguous");
    assert!(index.find(None, Family::Oct).is_some(), "exactly one oct key");
    assert!(index.find(None, Family::Ec).is_none());
}

#[test]
fn algorithms_map_to_their_key_family() {
    assert_eq!(family_of_algorithm(Algorithm::RS256), Some(Family::Rsa));
    assert_eq!(family_of_algorithm(Algorithm::ES256), Some(Family::Ec));
    assert_eq!(family_of_algorithm(Algorithm::EdDSA), Some(Family::Okp));
}

#[test]
fn keys_of_families_no_configured_algorithm_uses_are_dropped() {
    let set: JwkSet = serde_json::from_str(
        r#"{"keys":[{"kty":"RSA","kid":"a","n":"AQAB","e":"AQAB"},{"kty":"oct","kid":"c","k":"c2VjcmV0"}]}"#,
    )
    .unwrap();
    let index = KeyIndex::from_set(&set, &[Family::Rsa]);
    assert_eq!(index.all.len(), 1, "the oct key is never parsed for an RS256-only server");
    assert!(index.find(Some("c"), Family::Oct).is_none());
}

/// Serves one discovery document naming `issuer` and `jwks_uri`.
async fn spawn_discovery(issuer: Option<&str>, jwks_uri: &str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let body = serde_json::json!({ "issuer": issuer.unwrap_or(&base), "jwks_uri": jwks_uri }).to_string();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let body = body.clone();
            tokio::spawn(async move {
                let mut request = [0_u8; 2048];
                let _ = stream.read(&mut request).await;
                let reply = format!(
                    "HTTP/1.1 200 OK
content-type: application/json
content-length: {}
connection: close

{body}",
                    body.len()
                );
                let _ = stream.write_all(reply.as_bytes()).await;
                let _ = stream.shutdown().await;
            });
        }
    });
    base
}

#[tokio::test]
async fn discovery_must_name_the_configured_issuer() {
    let idp = spawn_idp(true).await;
    let base = spawn_discovery(Some("https://evil.test"), &idp.url).await;
    let verifier = OidcVerifier::with_timing(OidcSettings { issuer: base, jwks_url: None, ..settings("") }, fast()).unwrap();
    let result = verifier.inner.key_for(Some("k1"), Algorithm::RS256).await;
    assert!(matches!(result, Err(VerifyError::Unavailable(ref r)) if r.contains("expected")));
    assert_eq!(idp.hits(), 0, "no key set is fetched from a mismatched document");

    let honest = spawn_discovery(None, &idp.url).await;
    let verifier = OidcVerifier::with_timing(OidcSettings { issuer: honest, jwks_url: None, ..settings("") }, fast()).unwrap();
    assert!(verifier.inner.key_for(Some("k1"), Algorithm::RS256).await.is_ok());
}

#[tokio::test]
async fn deployed_settings_refuse_plain_http() {
    let idp = spawn_idp(true).await;
    let verifier = OidcVerifier::with_timing(OidcSettings { require_https: true, ..settings(&idp.url) }, fast()).unwrap();
    let result = verifier.inner.key_for(Some("k1"), Algorithm::RS256).await;
    assert!(matches!(result, Err(VerifyError::Unavailable(_))));
    assert_eq!(idp.hits(), 0, "the client refuses an http URL before connecting");
}
