//! The OIDC resource-server verifier, the counterpart of `internal/platform/auth/oidc.go` (ADR-0027
//! section 5). Same order of checks as Go: opaque token refused, then the JOSE header (algorithm allow-list
//! before any key lookup, `typ` allow-list), then signature, issuer, audience, required `exp` and clock skew,
//! then "is this really an access token", then subject and tenant.
//!
//! Keys: discovery (`<issuer>/.well-known/openid-configuration`) or `AEDST_OIDC_JWKS_URL`. Discovery is lazy,
//! so the server boots while the IdP is down and answers `unavailable` until it is back. How the key set is
//! kept is built so that an identity-provider outage costs requests nothing it does not have to:
//!
//! - **Parsed once.** The set is turned into `DecodingKey`s when it is fetched, not per token.
//! - **Stale while revalidate.** After [`Timing::key_ttl`] the previous keys keep serving and one background
//!   task refreshes them; no request waits for the network. Keys older than [`Timing::max_stale`] are no
//!   longer trusted (a revoked key must not live forever): the request then waits for a refresh and fails
//!   closed with `unavailable`.
//! - **Negative cache with backoff.** A failed fetch (any cause, including an empty key set) is not retried
//!   before an exponentially growing, jittered delay ([`Timing::backoff_min`] to [`Timing::backoff_max`]),
//!   so a dead IdP is asked a few times a minute, not once per request, and requests that need the network
//!   fail at once instead of queueing behind a 5 s timeout.
//! - **Single flight.** One fetch at a time; concurrent callers share its result.
//! - **Rotation.** An unknown key id forces one refresh at most every [`Timing::forced_refresh_interval`].
//!
//! What the provider says is checked, not trusted: the discovery document must name exactly the configured
//! issuer (a mix-up or a hijacked discovery URL cannot hand over another issuer's keys); in staging and
//! production every URL (discovery, redirects, `jwks_uri`) must be https; only keys of the families the
//! configured algorithms use are kept, and a token's `kid` must point at a key of its algorithm's family.

use std::collections::HashMap;
use std::hash::{BuildHasher as _, RandomState};
use std::str::FromStr as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, PoisonError, RwLock};
use std::time::{Duration, Instant};

use jsonwebtoken::jwk::JwkSet;
use jsonwebtoken::{Algorithm, Validation};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};
use thiserror::Error;
use tokio::sync::Mutex;

use super::Identity;
use super::claims;
use crate::platform::config::OidcSettings;
use crate::shared::ids;

mod keys;

use keys::{Family, KeyEntry, KeyIndex, Snapshot, backoff, family_of_algorithm};
pub use keys::{FORCED_REFRESH_INTERVAL, KEY_TTL, MAX_STALE, Timing};

const HTTP_TIMEOUT: Duration = Duration::from_secs(5);
const HTTP_CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// A key set or discovery document larger than this is refused (a hostile or broken endpoint).
const MAX_RESPONSE_BYTES: usize = 1 << 20;
const USER_AGENT: &str = "aedst-server-rust";

/// Why a token was refused. Only [`VerifyError::Unavailable`] is our fault; everything else is answered
/// with the same `invalid or expired token`, and the reason stays in the server log.
#[derive(Debug, Error)]
pub enum VerifyError {
    /// Not a JWT (an IdP issuing reference tokens must be switched to JWT access tokens).
    #[error("bearer token is not a JWT (opaque access token?)")]
    Opaque,
    /// The header or a claim could not be read, or the token failed signature or claim validation.
    #[error("invalid token: {0}")]
    Invalid(String),
    /// The header names an algorithm outside the allow-list.
    #[error("token algorithm {0:?} not allowed")]
    Algorithm(String),
    /// The header `typ` is not an access-token type.
    #[error("token type {0:?} not allowed (not an access token)")]
    TokenType(String),
    /// A valid signature on something that is not an access token.
    #[error("{0}")]
    NotAccessToken(String),
    /// The token names a key the provider does not publish.
    #[error("unknown signing key")]
    UnknownKey,
    /// The tenant claim is required and missing.
    #[error("token has no tenant claim")]
    MissingTenant,
    /// Discovery or the key set could not be loaded: fail closed, answer `unavailable`.
    #[error("oidc provider unavailable: {0}")]
    Unavailable(String),
}

#[derive(Deserialize)]
struct Discovery {
    issuer: String,
    jwks_uri: String,
}

struct Inner {
    settings: OidcSettings,
    timing: Timing,
    validations: HashMap<Algorithm, Validation>,
    /// Key types the configured algorithms can use; other published keys are dropped.
    families: Vec<Family>,
    http: reqwest::Client,
    state: RwLock<Snapshot>,
    /// Single flight: held for the whole of one fetch.
    fetching: Mutex<()>,
    /// A background refresh is running or queued.
    background: AtomicBool,
}

/// Verifies access tokens of one issuer. Cheap to clone; share it behind an `Arc` or clone it.
#[derive(Clone)]
pub struct OidcVerifier {
    inner: Arc<Inner>,
}

impl OidcVerifier {
    /// Builds the verifier; no network call happens until the first token.
    ///
    /// # Errors
    /// An algorithm name is unknown, or the HTTP client cannot be built.
    pub fn new(settings: OidcSettings) -> Result<Self, String> {
        Self::with_timing(settings, Timing::default())
    }

    /// [`OidcVerifier::new`] with another key-cache clock (tests).
    ///
    /// # Errors
    /// An algorithm name is unknown, or the HTTP client cannot be built.
    pub fn with_timing(settings: OidcSettings, timing: Timing) -> Result<Self, String> {
        let mut validations = HashMap::new();
        for name in &settings.algorithms {
            let alg = Algorithm::from_str(name).map_err(|_| format!("unknown algorithm {name:?}"))?;
            let mut validation = Validation::new(alg);
            validation.set_issuer(&[settings.issuer.as_str()]);
            validation.set_audience(&[settings.audience.as_str()]);
            validation.set_required_spec_claims(&["exp", "iss", "aud"]);
            validation.leeway = settings.clock_skew.as_secs();
            validation.validate_nbf = true;
            validations.insert(alg, validation);
        }
        let mut families: Vec<Family> = validations.keys().filter_map(|alg| family_of_algorithm(*alg)).collect();
        families.sort_unstable();
        families.dedup();
        let http = reqwest::Client::builder()
            .https_only(settings.require_https)
            .timeout(HTTP_TIMEOUT)
            .connect_timeout(HTTP_CONNECT_TIMEOUT)
            .redirect(reqwest::redirect::Policy::limited(3))
            .user_agent(USER_AGENT)
            .build()
            .map_err(|e| e.to_string())?;
        Ok(Self {
            inner: Arc::new(Inner {
                settings,
                timing,
                validations,
                families,
                http,
                state: RwLock::new(Snapshot::default()),
                fetching: Mutex::new(()),
                background: AtomicBool::new(false),
            }),
        })
    }

    /// Verifies `raw` and maps it to the caller's [`Identity`].
    ///
    /// # Errors
    /// [`VerifyError`]; see its variants for which are the caller's fault.
    pub async fn verify(&self, raw: &str) -> Result<Identity, VerifyError> {
        let inner = &self.inner;
        if claims::looks_opaque(raw) {
            return Err(VerifyError::Opaque);
        }
        let header = jsonwebtoken::decode_header(raw).map_err(|e| VerifyError::Invalid(e.to_string()))?;
        let Some(validation) = inner.validations.get(&header.alg) else {
            return Err(VerifyError::Algorithm(format!("{:?}", header.alg)));
        };
        let typ = header.typ.as_deref().unwrap_or_default();
        if !inner.settings.token_types.iter().any(|allowed| claims::same_token_type(allowed, typ)) {
            return Err(VerifyError::TokenType(typ.to_owned()));
        }

        let entry = inner.key_for(header.kid.as_deref(), header.alg).await?;
        let data = jsonwebtoken::decode::<Map<String, Value>>(raw, &entry.key, validation)
            .map_err(|e| VerifyError::Invalid(e.to_string()))?;
        inner.identity(&data.claims)
    }
}

impl Inner {
    /// Maps verified claims to the identity, like the tail of Go's `VerifyAccessToken`.
    fn identity(&self, token: &Map<String, Value>) -> Result<Identity, VerifyError> {
        if let Some(reason) = claims::non_access_reason(token) {
            return Err(VerifyError::NotAccessToken(reason));
        }
        let subject = claims::string_claim(token, "sub");
        if subject.is_empty() {
            return Err(VerifyError::Invalid("token has no subject".into()));
        }
        let tenant_id = if self.settings.tenant_claim.is_empty() {
            String::new()
        } else {
            claims::string_claim(token, &self.settings.tenant_claim).to_owned()
        };
        if tenant_id.is_empty() && self.settings.tenant_required {
            return Err(VerifyError::MissingTenant);
        }
        let expires_at = token
            .get("exp")
            .and_then(Value::as_u64)
            .ok_or_else(|| VerifyError::Invalid("token has no expiry".into()))?;
        Ok(Identity {
            user_id: ids::from_external(&self.settings.issuer, subject),
            session_id: ids::parse(claims::string_claim(token, "sid")).ok(),
            roles: claims::roles(token, &self.settings.roles_claim, &self.settings.roles_org),
            scopes: claims::scopes(token),
            issuer: self.settings.issuer.clone(),
            subject: subject.to_owned(),
            tenant_id,
            expires_at,
        })
    }

    fn snapshot(&self) -> Snapshot {
        self.state.read().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The verification key for `kid` and `alg`.
    async fn key_for(self: &Arc<Self>, kid: Option<&str>, alg: Algorithm) -> Result<Arc<KeyEntry>, VerifyError> {
        let family = family_of_algorithm(alg).ok_or_else(|| VerifyError::Algorithm(format!("{alg:?}")))?;
        let index = self.usable_index().await?;
        if let Some(entry) = index.find(kid, family) {
            return Ok(entry);
        }
        // An unknown key id: the IdP may have rotated. One forced refresh per interval, never one per request.
        if self.refresh(true).await? {
            let refreshed = self.snapshot().keys;
            if let Some(entry) = refreshed.and_then(|index| index.find(kid, family)) {
                return Ok(entry);
            }
        }
        Err(VerifyError::UnknownKey)
    }

    /// A key set that may be used now: the fresh one, the stale one (refreshing in the background), or, when
    /// there is none or it is too old, the result of a refresh the caller waits for.
    async fn usable_index(self: &Arc<Self>) -> Result<Arc<KeyIndex>, VerifyError> {
        {
            let state = self.state.read().unwrap_or_else(PoisonError::into_inner);
            if let (Some(keys), Some(at)) = (&state.keys, state.fetched_at) {
                let age = at.elapsed();
                if age < self.timing.key_ttl {
                    return Ok(Arc::clone(keys));
                }
                if age < self.timing.max_stale {
                    let backing_off = state.retry_at.is_some_and(|retry_at| Instant::now() < retry_at);
                    let keys = Arc::clone(keys);
                    drop(state);
                    if !backing_off {
                        self.refresh_in_background();
                    }
                    return Ok(keys);
                }
            }
        }
        self.refresh(false).await?;
        self.snapshot()
            .keys
            .ok_or_else(|| VerifyError::Unavailable("no key set".into()))
    }

    fn refresh_in_background(self: &Arc<Self>) {
        if self.background.swap(true, Ordering::AcqRel) {
            return;
        }
        let this = Arc::clone(self);
        tokio::spawn(async move {
            let _reset = ResetFlag(Arc::clone(&this));
            if let Err(error) = this.refresh(false).await {
                tracing::debug!(%error, "background jwks refresh failed");
            }
        });
    }

    /// Fetches the key set unless it is fresh, the forced-refresh interval has not passed, or the negative
    /// cache says the IdP was asked too recently. `Ok(true)` means the key set was replaced.
    async fn refresh(&self, force: bool) -> Result<bool, VerifyError> {
        let _one_fetch = self.fetching.lock().await;
        let now = Instant::now();
        let snap = self.snapshot();
        if !force {
            let fresh = snap.keys.is_some() && snap.fetched_at.is_some_and(|at| now.saturating_duration_since(at) < self.timing.key_ttl);
            if fresh {
                return Ok(false); // another request refreshed while this one waited for the lock
            }
        } else if snap
            .last_forced
            .is_some_and(|at| now.saturating_duration_since(at) < self.timing.forced_refresh_interval)
        {
            return Ok(false);
        }
        if snap.retry_at.is_some_and(|retry_at| now < retry_at) {
            let reason = snap.last_error.as_deref().unwrap_or("identity provider unavailable");
            return Err(VerifyError::Unavailable(format!("{reason} (retrying after a backoff)")));
        }

        let fetched = self.fetch_index().await;
        let mut state = self.state.write().unwrap_or_else(PoisonError::into_inner);
        if force {
            state.last_forced = Some(Instant::now());
        }
        match fetched {
            Ok((index, jwks_url)) => {
                state.keys = Some(Arc::new(index));
                state.fetched_at = Some(Instant::now());
                state.failures = 0;
                state.retry_at = None;
                state.last_error = None;
                state.jwks_url = Some(jwks_url);
                Ok(true)
            }
            Err(error) => {
                state.failures = state.failures.saturating_add(1);
                let delay = backoff(&self.timing, state.failures, RandomState::new().hash_one(state.failures));
                state.retry_at = Some(Instant::now() + delay);
                let reason = match &error {
                    VerifyError::Unavailable(reason) => reason.clone(),
                    other => other.to_string(),
                };
                state.last_error = Some(Arc::from(reason.as_str()));
                if self.settings.jwks_url.is_none() {
                    state.jwks_url = None; // discover again: the provider may have moved its key set
                }
                let failures = state.failures;
                drop(state);
                tracing::warn!(
                    %error,
                    failures,
                    retry_in_ms = u64::try_from(delay.as_millis()).unwrap_or(u64::MAX),
                    "jwks refresh failed; keeping the previous key set until it is too old"
                );
                Err(error)
            }
        }
    }

    async fn fetch_index(&self) -> Result<(KeyIndex, Arc<str>), VerifyError> {
        let url = self.jwks_url().await?;
        let set: JwkSet = self.fetch_json(&url).await?;
        let index = KeyIndex::from_set(&set, &self.families);
        if index.all.is_empty() {
            return Err(VerifyError::Unavailable(format!("GET {url}: the key set has no usable signing key")));
        }
        Ok((index, url))
    }

    async fn jwks_url(&self) -> Result<Arc<str>, VerifyError> {
        if let Some(url) = &self.settings.jwks_url {
            return Ok(Arc::from(url.as_str()));
        }
        if let Some(url) = self.snapshot().jwks_url {
            return Ok(url);
        }
        let discovery_url = format!(
            "{}/.well-known/openid-configuration",
            self.settings.issuer.trim_end_matches('/')
        );
        let discovery: Discovery = self.fetch_json(&discovery_url).await?;
        if discovery.issuer != self.settings.issuer {
            return Err(VerifyError::Unavailable(format!(
                "GET {discovery_url}: the document names issuer {:?}, expected {:?}",
                discovery.issuer, self.settings.issuer
            )));
        }
        if self.settings.require_https && !discovery.jwks_uri.starts_with("https://") {
            return Err(VerifyError::Unavailable(format!("GET {discovery_url}: jwks_uri is not https")));
        }
        let url: Arc<str> = Arc::from(discovery.jwks_uri.as_str());
        self.state.write().unwrap_or_else(PoisonError::into_inner).jwks_url = Some(Arc::clone(&url));
        Ok(url)
    }

    async fn fetch_json<T: DeserializeOwned>(&self, url: &str) -> Result<T, VerifyError> {
        let unavailable = |reason: &dyn std::fmt::Display| VerifyError::Unavailable(format!("GET {url}: {reason}"));
        let mut response = self
            .http
            .get(url)
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|e| unavailable(&e))?;
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| unavailable(&e))? {
            if body.len() + chunk.len() > MAX_RESPONSE_BYTES {
                return Err(unavailable(&"the response is larger than 1 MiB"));
            }
            body.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&body).map_err(|e| unavailable(&e))
    }
}

/// Clears the "background refresh running" flag however the task ends (even by a panic).
struct ResetFlag(Arc<Inner>);

impl Drop for ResetFlag {
    fn drop(&mut self) {
        self.0.background.store(false, Ordering::Release);
    }
}

#[cfg(test)]
mod tests;
