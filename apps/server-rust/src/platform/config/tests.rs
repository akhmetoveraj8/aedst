//! Tests of the environment parsing: defaults, refusals, redaction and the cache address.

use super::*;
use std::collections::HashMap;

fn config(pairs: &[(&str, &str)]) -> Result<Config, ConfigError> {
    let map: HashMap<String, String> = pairs.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
    Config::from_lookup(|key| map.get(key).cloned())
}

const MINIMAL: &[(&str, &str)] = &[
    ("AEDST_DATABASE_URL", "postgres://localhost/aedst"),
    ("AEDST_OIDC_ISSUER", "https://idp.example.com"),
    ("AEDST_OIDC_AUDIENCE", "aedst-api"),
];

#[test]
fn defaults_match_go() {
    let cfg = config(MINIMAL).unwrap();
    assert_eq!(cfg.http_addr, "0.0.0.0:8080");
    assert_eq!(cfg.database_max_conns, 20);
    assert_eq!(cfg.oidc.algorithms, ["RS256", "ES256", "EdDSA"]);
    assert_eq!(cfg.oidc.token_types, ["at+jwt", "JWT"]);
    assert_eq!(cfg.oidc.clock_skew, Duration::from_secs(30));
    assert_eq!(cfg.cache.addr, "localhost:6379");
}

#[test]
fn refuses_symmetric_algorithms_and_http_issuer_in_production() {
    let mut pairs = MINIMAL.to_vec();
    pairs.push(("AEDST_ENV", "production"));
    pairs.push(("AEDST_OIDC_ISSUER", "http://idp.example.com"));
    pairs.push(("AEDST_OIDC_ALGORITHMS", "RS256,HS256"));
    let error = config(&pairs).unwrap_err();
    assert_eq!(error.0.len(), 2, "{error}");
}

#[test]
fn http_limits_default_to_gos_values() {
    let cfg = config(MINIMAL).unwrap();
    assert_eq!(cfg.http.read_header_timeout, Duration::from_secs(5));
    assert_eq!(cfg.http.request_timeout, Duration::from_secs(30));
    assert_eq!(cfg.http.max_request_bytes, 1 << 20);
    assert_eq!(cfg.http.max_in_flight, 1024);
    assert_eq!(cfg.http.shutdown_drain, Duration::ZERO);
    assert_eq!(cfg.database_statement_timeout, Duration::from_millis(15_000));
    assert!(cfg.database_read_url.is_none());
}

#[test]
fn rejects_values_that_disable_a_protection() {
    let mut pairs = MINIMAL.to_vec();
    pairs.push(("AEDST_HTTP_READ_HEADER_TIMEOUT_SECONDS", "0"));
    pairs.push(("AEDST_REQUEST_TIMEOUT_SECONDS", "0"));
    pairs.push(("AEDST_MAX_REQUEST_BYTES", "0"));
    pairs.push(("AEDST_DATABASE_MAX_CONNS", "0"));
    pairs.push(("AEDST_DATABASE_READ_URL", "postgres://localhost/aedst"));
    let error = config(&pairs).unwrap_err();
    assert_eq!(error.0.len(), 5, "{error}");
}

#[test]
fn secrets_never_appear_in_debug_output() {
    let mut pairs = MINIMAL.to_vec();
    pairs.push(("AEDST_DATABASE_URL", "postgres://aedst:hunter2@db/aedst"));
    pairs.push(("AEDST_DATABASE_READ_URL", "postgres://aedst:hunter3@replica/aedst"));
    pairs.push(("AEDST_CACHE_PASSWORD", "s3cr3t-cache"));
    let cfg = config(&pairs).unwrap();
    let printed = format!("{cfg:?} {:?}", cfg.cache);
    for leaked in ["hunter2", "hunter3", "s3cr3t-cache"] {
        assert!(!printed.contains(leaked), "{leaked} leaked into {printed}");
    }
    assert_eq!(cfg.database_url.expose(), "postgres://aedst:hunter2@db/aedst");
}

#[test]
fn cache_addresses_are_parsed_strictly() {
    assert_eq!(split_host_port("localhost:6379"), Ok(("localhost".into(), 6379)));
    assert_eq!(split_host_port("dragonfly"), Ok(("dragonfly".into(), 6379)));
    assert_eq!(split_host_port(":7000"), Ok(("localhost".into(), 7000)));
    assert_eq!(split_host_port("[::1]:7000"), Ok(("::1".into(), 7000)));
    assert_eq!(split_host_port("[::1]"), Ok(("::1".into(), 6379)));
    for bad in ["", "host:abc", "host:0", "host:70000", "::1:6379", "[::1", "[::1]x"] {
        assert!(split_host_port(bad).is_err(), "{bad:?} must be refused");
    }
    let mut pairs = MINIMAL.to_vec();
    pairs.push(("AEDST_CACHE_ADDR", "dragonfly:notaport"));
    assert!(config(&pairs).is_err(), "a bad port fails startup instead of defaulting to 6379");
}

#[test]
fn parses_the_role_policy_like_go() {
    let mut pairs = MINIMAL.to_vec();
    pairs.push(("AEDST_ROLE_POLICY", "/aedst.tasks.v1.TasksService/DeleteTask=admin|support"));
    let cfg = config(&pairs).unwrap();
    assert_eq!(
        cfg.role_policy.get("/aedst.tasks.v1.TasksService/DeleteTask"),
        Some(&vec!["admin".to_owned(), "support".to_owned()])
    );
}

#[test]
fn rate_limits_idle_timeout_and_database_concurrency_default_to_go() {
    let cfg = config(MINIMAL).unwrap();
    assert_eq!(cfg.http.idle_timeout, Duration::from_secs(120));
    assert_eq!(cfg.database_max_concurrency, 40, "twice AEDST_DATABASE_MAX_CONNS");
    assert_eq!(cfg.limits.trusted_proxy_hops, 0);
    assert_eq!(cfg.limits.auth_per_minute, 30);
    assert_eq!(cfg.limits.auth_fail_per_minute, 60);
    assert_eq!(cfg.limits.api_per_minute, 1200);
    assert!(cfg.limits.procedures.is_empty());
    assert!(!cfg.oidc.require_https, "development allows http");
}

#[test]
fn a_host_name_listen_address_is_accepted_and_a_portless_one_refused() {
    let mut pairs = MINIMAL.to_vec();
    pairs.push(("AEDST_HTTP_ADDR", "localhost:9090"));
    assert_eq!(config(&pairs).unwrap().http_addr, "localhost:9090");
    pairs.push(("AEDST_HTTP_ADDR", "localhost"));
    assert!(config(&pairs).is_err());
}

#[test]
fn deployed_environments_require_an_https_key_set_and_a_positive_idle_timeout() {
    let mut pairs = MINIMAL.to_vec();
    pairs.push(("AEDST_ENV", "staging"));
    pairs.push(("AEDST_OIDC_JWKS_URL", "http://idp.example.com/jwks"));
    pairs.push(("AEDST_HTTP_IDLE_TIMEOUT_SECONDS", "0"));
    let error = config(&pairs).unwrap_err();
    assert_eq!(error.0.len(), 2, "{error}");
    let mut ok = MINIMAL.to_vec();
    ok.push(("AEDST_ENV", "staging"));
    assert!(config(&ok).unwrap().oidc.require_https);
}
