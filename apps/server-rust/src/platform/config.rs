//! Configuration from the environment. The same `AEDST_*` names, defaults and validation as
//! `apps/server/internal/platform/config` (ADR-0027 section 2); a Go variable this server does not support
//! yet is listed in the README, never reinterpreted.

use std::collections::BTreeMap;
use std::time::Duration;

use thiserror::Error;

/// A value that must never reach a log or an error message (a password, a database URL with credentials).
/// `Debug` prints a fixed placeholder, so a stray `{:?}` of the whole [`Config`] leaks nothing; the value is
/// read only through [`Secret::expose`], at the one place that needs it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    /// Wraps `value`.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// The secret itself. Never log the result.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Whether nothing was configured.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_empty() { "Secret(<empty>)" } else { "Secret(<redacted>)" })
    }
}

mod addr;
mod limits;

pub use addr::{DEFAULT_CACHE_PORT, listen_addr, split_host_port};
pub use limits::LimitSettings;

/// A configuration that cannot run. Every problem is reported at once, like Go's `bad(...)` list.
#[derive(Debug, Error)]
#[error("invalid configuration:\n  - {}", .0.join("\n  - "))]
pub struct ConfigError(pub Vec<String>);

/// Deployment environment (`AEDST_ENV`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Env {
    /// Local development (default).
    Development,
    /// Automated tests.
    Test,
    /// Staging: deployed, so the strict rules apply.
    Staging,
    /// Production: deployed, so the strict rules apply.
    Production,
}

impl Env {
    /// Staging and production get the strict checks (https issuer, cache TLS).
    #[must_use]
    pub fn is_deployed(self) -> bool {
        matches!(self, Self::Staging | Self::Production)
    }
}

/// OIDC resource-server settings (`AEDST_OIDC_*`).
#[derive(Debug, Clone)]
pub struct OidcSettings {
    /// `AEDST_OIDC_ISSUER`, required.
    pub issuer: String,
    /// `AEDST_OIDC_AUDIENCE`, required.
    pub audience: String,
    /// `AEDST_OIDC_JWKS_URL`, optional override of discovery's `jwks_uri`.
    pub jwks_url: Option<String>,
    /// `AEDST_OIDC_ALGORITHMS`, default `RS256,ES256,EdDSA`; asymmetric only.
    pub algorithms: Vec<String>,
    /// `AEDST_OIDC_TOKEN_TYPES`, default `at+jwt,JWT`.
    pub token_types: Vec<String>,
    /// `AEDST_OIDC_ROLES_CLAIM`, default `roles`.
    pub roles_claim: String,
    /// `AEDST_OIDC_ROLES_ORG`, default empty (any organisation).
    pub roles_org: String,
    /// `AEDST_OIDC_TENANT_CLAIM`, default empty (single tenant).
    pub tenant_claim: String,
    /// `AEDST_OIDC_TENANT_REQUIRED`, default false.
    pub tenant_required: bool,
    /// `AEDST_OIDC_CLOCK_SKEW_SECONDS`, default 30.
    pub clock_skew: Duration,
    /// Staging and production: discovery, the key set and every redirect on the way must be https.
    pub require_https: bool,
}

/// DragonflyDB settings (`AEDST_CACHE_*`).
#[derive(Debug, Clone)]
pub struct CacheSettings {
    /// `AEDST_CACHE_ADDR`, default `localhost:6379`.
    pub addr: String,
    /// `AEDST_CACHE_PASSWORD`, default empty. Redacted in `Debug`.
    pub password: Secret,
    /// `AEDST_CACHE_DB`, default 0.
    pub db: i64,
    /// `AEDST_CACHE_TLS`, default false. Not supported by this server yet: the cache stays off.
    pub tls: bool,
    /// `AEDST_CACHE_ALLOW_PLAINTEXT`, default false.
    pub allow_plaintext: bool,
}

/// HTTP server limits (`AEDST_HTTP_*`, `AEDST_REQUEST_TIMEOUT_SECONDS`, `AEDST_MAX_*`): the protection a
/// process needs against slow, large and too many requests. Names and defaults are Go's.
#[derive(Debug, Clone)]
pub struct HttpSettings {
    /// `AEDST_HTTP_READ_HEADER_TIMEOUT_SECONDS`, default 5: a client must send its request headers within
    /// this time (slowloris).
    pub read_header_timeout: Duration,
    /// `AEDST_HTTP_IDLE_TIMEOUT_SECONDS`, default 120 (Go's): a connection (HTTP/1.1 keep-alive or HTTP/2)
    /// with no request in progress for this long is closed gracefully, so idle peers cannot hold connection
    /// slots forever.
    pub idle_timeout: Duration,
    /// `AEDST_REQUEST_TIMEOUT_SECONDS`, default 30: the longest a request may be processed.
    pub request_timeout: Duration,
    /// `AEDST_MAX_REQUEST_BYTES`, default 1 MiB.
    pub max_request_bytes: usize,
    /// `AEDST_HTTP_MAX_HEADER_BYTES`, default 64 KiB.
    pub max_header_bytes: usize,
    /// `AEDST_MAX_IN_FLIGHT`, default 1024: more concurrent requests are shed with `resource_exhausted` and
    /// `Retry-After` (0 = off).
    pub max_in_flight: usize,
    /// `AEDST_HTTP_MAX_CONNECTIONS`, default 10000 (Rust only; Go leaves it to the OS): no more connections
    /// are accepted beyond this, they wait in the kernel backlog (0 = off).
    pub max_connections: usize,
    /// `AEDST_SHUTDOWN_DRAIN_SECONDS`, default 0: how long `/readyz` reports not-ready before the listener
    /// stops accepting, so a load balancer can drain the instance. Set it to the balancer's health-check
    /// interval times its failure threshold.
    pub shutdown_drain: Duration,
}

/// The whole configuration.
#[derive(Debug, Clone)]
pub struct Config {
    /// `AEDST_ENV`, default `development`.
    pub env: Env,
    /// `AEDST_HTTP_ADDR`, default `:8080` (all interfaces); a host name is resolved when the listener binds.
    pub http_addr: String,
    /// `AEDST_SHUTDOWN_TIMEOUT_SECONDS`, default 15: how long in-flight requests get after the listener stops.
    pub shutdown_timeout: Duration,
    /// HTTP limits.
    pub http: HttpSettings,
    /// `AEDST_DATABASE_URL`, required. Redacted in `Debug`.
    pub database_url: Secret,
    /// `AEDST_DATABASE_READ_URL`, optional: a replica for lag-tolerant reads. Redacted in `Debug`.
    pub database_read_url: Option<Secret>,
    /// `AEDST_DATABASE_MAX_CONNS`, default 20.
    pub database_max_conns: u32,
    /// `AEDST_DATABASE_STATEMENT_TIMEOUT_MS`, default 15000 (0 = none): PostgreSQL aborts a longer statement.
    pub database_statement_timeout: Duration,
    /// `AEDST_DATABASE_MAX_CONCURRENCY` (Rust only), default twice `AEDST_DATABASE_MAX_CONNS`: database work
    /// admitted at once per pool. Beyond it a request is refused at once with `resource_exhausted` instead of
    /// queueing for a connection until its deadline (0 = off).
    pub database_max_concurrency: usize,
    /// Rate limits.
    pub limits: LimitSettings,
    /// OIDC settings.
    pub oidc: OidcSettings,
    /// `AEDST_ROLE_POLICY`: `procedure=role|role2,...` overrides; validated against the mounted services.
    pub role_policy: BTreeMap<String, Vec<String>>,
    /// Cache settings.
    pub cache: CacheSettings,
}

impl Config {
    /// Reads and validates the process environment.
    ///
    /// # Errors
    /// [`ConfigError`] with every problem found.
    pub fn from_env() -> Result<Self, ConfigError> {
        Self::from_lookup(|key| std::env::var(key).ok())
    }

    /// Reads and validates configuration from `lookup` (tests pass a map).
    ///
    /// # Errors
    /// [`ConfigError`] with every problem found.
    pub fn from_lookup(lookup: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let mut bad = Vec::new();
        let get = |key: &str, default: &str| {
            lookup(key)
                .map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty())
                .unwrap_or_else(|| default.to_owned())
        };
        let list = |key: &str, default: &str| -> Vec<String> {
            get(key, default)
                .split(',')
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect()
        };
        let mut number = |key: &str, default: u64| -> u64 {
            let raw = get(key, &default.to_string());
            raw.parse().unwrap_or_else(|_| {
                bad.push(format!("{key} {raw:?} is not a non-negative integer"));
                default
            })
        };
        let flag = |key: &str| matches!(get(key, "false").to_ascii_lowercase().as_str(), "true" | "1");

        let shutdown_secs = number("AEDST_SHUTDOWN_TIMEOUT_SECONDS", 15);
        let drain_secs = number("AEDST_SHUTDOWN_DRAIN_SECONDS", 0);
        let max_conns = number("AEDST_DATABASE_MAX_CONNS", 20);
        let statement_timeout_ms = number("AEDST_DATABASE_STATEMENT_TIMEOUT_MS", 15_000);
        let skew_secs = number("AEDST_OIDC_CLOCK_SKEW_SECONDS", 30);
        let cache_db = number("AEDST_CACHE_DB", 0);
        let read_header_secs = number("AEDST_HTTP_READ_HEADER_TIMEOUT_SECONDS", 5);
        let idle_secs = number("AEDST_HTTP_IDLE_TIMEOUT_SECONDS", 120);
        let db_concurrency = number("AEDST_DATABASE_MAX_CONCURRENCY", max_conns.saturating_mul(2));
        let proxy_hops = number("AEDST_TRUSTED_PROXY_HOPS", 0);
        let auth_per_minute = number("AEDST_AUTH_RATE_LIMIT_PER_MINUTE", 30);
        let auth_fail_per_minute = number("AEDST_AUTH_FAIL_RATE_LIMIT_PER_MINUTE", 60);
        let api_per_minute = number("AEDST_API_RATE_LIMIT_PER_MINUTE", 1200);
        let request_secs = number("AEDST_REQUEST_TIMEOUT_SECONDS", 30);
        let max_request_bytes = number("AEDST_MAX_REQUEST_BYTES", 1 << 20);
        let max_header_bytes = number("AEDST_HTTP_MAX_HEADER_BYTES", 64 << 10);
        let max_in_flight = number("AEDST_MAX_IN_FLIGHT", 1024);
        let max_connections = number("AEDST_HTTP_MAX_CONNECTIONS", 10_000);
        if read_header_secs == 0 {
            bad.push("AEDST_HTTP_READ_HEADER_TIMEOUT_SECONDS must be positive (0 would disable slowloris protection)".into());
        }
        if idle_secs == 0 {
            bad.push("AEDST_HTTP_IDLE_TIMEOUT_SECONDS must be positive (0 would let idle connections live forever)".into());
        }
        if request_secs == 0 {
            bad.push("AEDST_REQUEST_TIMEOUT_SECONDS must be positive".into());
        }
        if max_request_bytes == 0 {
            bad.push("AEDST_MAX_REQUEST_BYTES must be positive".into());
        }
        if max_header_bytes < 8192 {
            bad.push("AEDST_HTTP_MAX_HEADER_BYTES must be at least 8192".into());
        }
        if max_conns == 0 {
            bad.push("AEDST_DATABASE_MAX_CONNS must be positive".into());
        }

        let env = match get("AEDST_ENV", "development").as_str() {
            "development" => Env::Development,
            "test" => Env::Test,
            "staging" => Env::Staging,
            "production" => Env::Production,
            other => {
                bad.push(format!("AEDST_ENV {other:?} is not development, test, staging or production"));
                Env::Development
            }
        };
        let addr_raw = get("AEDST_HTTP_ADDR", ":8080");
        let http_addr = listen_addr(&addr_raw).unwrap_or_else(|problem| {
            bad.push(format!("AEDST_HTTP_ADDR {addr_raw:?} {problem}"));
            addr_raw.clone()
        });

        let database_url = get("AEDST_DATABASE_URL", "");
        if database_url.is_empty() {
            bad.push("AEDST_DATABASE_URL is required".into());
        }
        let database_read_url = Some(get("AEDST_DATABASE_READ_URL", "")).filter(|v| !v.is_empty());
        if database_read_url.as_deref() == Some(database_url.as_str()) {
            bad.push("AEDST_DATABASE_READ_URL equals AEDST_DATABASE_URL: leave it unset to read from the primary".into());
        }

        let oidc = OidcSettings {
            issuer: get("AEDST_OIDC_ISSUER", ""),
            audience: get("AEDST_OIDC_AUDIENCE", ""),
            jwks_url: Some(get("AEDST_OIDC_JWKS_URL", "")).filter(|v| !v.is_empty()),
            algorithms: list("AEDST_OIDC_ALGORITHMS", "RS256,ES256,EdDSA"),
            token_types: list("AEDST_OIDC_TOKEN_TYPES", "at+jwt,JWT"),
            roles_claim: get("AEDST_OIDC_ROLES_CLAIM", "roles"),
            roles_org: get("AEDST_OIDC_ROLES_ORG", ""),
            tenant_claim: get("AEDST_OIDC_TENANT_CLAIM", ""),
            tenant_required: flag("AEDST_OIDC_TENANT_REQUIRED"),
            clock_skew: Duration::from_secs(skew_secs),
            require_https: env.is_deployed(),
        };
        validate_oidc(&oidc, env, &mut bad);

        let role_policy = parse_role_policy(&get("AEDST_ROLE_POLICY", ""), &mut bad);
        let mut per_minute = |key: &str, value: u64| {
            u32::try_from(value).unwrap_or_else(|_| {
                bad.push(format!("{key} {value} is too large"));
                0
            })
        };
        let limits = LimitSettings {
            trusted_proxy_hops: usize::try_from(proxy_hops).unwrap_or(usize::MAX),
            auth_per_minute: per_minute("AEDST_AUTH_RATE_LIMIT_PER_MINUTE", auth_per_minute),
            auth_fail_per_minute: per_minute("AEDST_AUTH_FAIL_RATE_LIMIT_PER_MINUTE", auth_fail_per_minute),
            api_per_minute: per_minute("AEDST_API_RATE_LIMIT_PER_MINUTE", api_per_minute),
            procedures: limits::parse_procedure_limits(&get("AEDST_PROCEDURE_RATE_LIMITS", ""), &mut bad),
        };
        let cache = CacheSettings {
            addr: get("AEDST_CACHE_ADDR", "localhost:6379"),
            password: Secret::new(get("AEDST_CACHE_PASSWORD", "")),
            db: i64::try_from(cache_db).unwrap_or(0),
            tls: flag("AEDST_CACHE_TLS"),
            allow_plaintext: flag("AEDST_CACHE_ALLOW_PLAINTEXT"),
        };
        // A malformed address is a deploy error, not a silent fall back to port 6379.
        if let Err(problem) = split_host_port(&cache.addr) {
            bad.push(format!("AEDST_CACHE_ADDR {:?} {problem}", cache.addr));
        }

        if !bad.is_empty() {
            return Err(ConfigError(bad));
        }
        let size = |n: u64| usize::try_from(n).unwrap_or(usize::MAX);
        Ok(Self {
            env,
            http_addr,
            shutdown_timeout: Duration::from_secs(shutdown_secs),
            http: HttpSettings {
                read_header_timeout: Duration::from_secs(read_header_secs),
                idle_timeout: Duration::from_secs(idle_secs),
                request_timeout: Duration::from_secs(request_secs),
                max_request_bytes: size(max_request_bytes),
                max_header_bytes: size(max_header_bytes),
                max_in_flight: size(max_in_flight),
                max_connections: size(max_connections),
                shutdown_drain: Duration::from_secs(drain_secs),
            },
            database_url: Secret::new(database_url),
            database_read_url: database_read_url.map(Secret::new),
            database_max_conns: u32::try_from(max_conns).unwrap_or(u32::MAX),
            database_statement_timeout: Duration::from_millis(statement_timeout_ms),
            database_max_concurrency: size(db_concurrency),
            limits,
            oidc,
            role_policy,
            cache,
        })
    }
}

/// The same rules as Go's `Validate` for `AEDST_OIDC_*`.
fn validate_oidc(oidc: &OidcSettings, env: Env, bad: &mut Vec<String>) {
    if oidc.issuer.is_empty() {
        bad.push("AEDST_OIDC_ISSUER is required: the server is an OIDC resource server and has no other authentication (ADR-0019)".into());
        return;
    }
    let https = oidc.issuer.starts_with("https://");
    let http = oidc.issuer.starts_with("http://");
    let host = oidc.issuer.split("://").nth(1).unwrap_or("").split('/').next().unwrap_or("");
    if host.is_empty() || !(https || http) {
        bad.push(format!("AEDST_OIDC_ISSUER {:?} is not a valid URL", oidc.issuer));
    } else if !https && env.is_deployed() {
        bad.push("AEDST_OIDC_ISSUER must use https (http is allowed only outside staging/production)".into());
    }
    if oidc.audience.is_empty() {
        bad.push("AEDST_OIDC_AUDIENCE is required when AEDST_OIDC_ISSUER is set (audience validation must not be skipped)".into());
    }
    if let Some(jwks) = &oidc.jwks_url
        && env.is_deployed()
        && !jwks.starts_with("https://")
    {
        bad.push("AEDST_OIDC_JWKS_URL must use https (http is allowed only outside staging/production)".into());
    }
    if oidc.tenant_required && oidc.tenant_claim.is_empty() {
        bad.push("AEDST_OIDC_TENANT_REQUIRED needs AEDST_OIDC_TENANT_CLAIM (the claim that carries the tenant id)".into());
    }
    for alg in &oidc.algorithms {
        if alg.to_ascii_uppercase().starts_with("HS") || alg.eq_ignore_ascii_case("none") {
            bad.push(format!("AEDST_OIDC_ALGORITHMS must not include {alg:?} (asymmetric algorithms only)"));
        }
    }
}

/// Parses `AEDST_ROLE_POLICY` exactly as Go's `env` tags do: entries separated by `,`, key and value by `=`,
/// alternatives by `|` (`/aedst.tasks.v1.TasksService/DeleteTask=admin|support`).
fn parse_role_policy(raw: &str, bad: &mut Vec<String>) -> BTreeMap<String, Vec<String>> {
    let mut policy = BTreeMap::new();
    for entry in raw.split(',').map(str::trim).filter(|e| !e.is_empty()) {
        let Some((procedure, roles)) = entry.split_once('=') else {
            bad.push(format!("AEDST_ROLE_POLICY entry {entry:?} has no '='"));
            continue;
        };
        let alternatives: Vec<String> = roles.split('|').map(|r| r.trim().to_owned()).collect();
        policy.insert(procedure.trim().to_owned(), alternatives);
    }
    policy
}

#[cfg(test)]
mod tests;
