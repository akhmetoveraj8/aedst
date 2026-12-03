//! The key set of the OIDC verifier as data: its clock ([`Timing`]), the parsed keys ([`KeyIndex`]), the cache
//! state ([`Snapshot`]) and the backoff arithmetic. No I/O here; `super` does the fetching.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use jsonwebtoken::jwk::{AlgorithmParameters, Jwk, JwkSet};
use jsonwebtoken::{Algorithm, DecodingKey};

/// How long a fetched key set is trusted without a background refresh.
pub const KEY_TTL: Duration = Duration::from_secs(15 * 60);
/// The least time between two refreshes forced by an unknown key id.
pub const FORCED_REFRESH_INTERVAL: Duration = Duration::from_secs(60);
/// The longest a key set may be served after its refresh time while the IdP stays unreachable.
pub const MAX_STALE: Duration = Duration::from_secs(6 * 60 * 60);
const BACKOFF_MIN: Duration = Duration::from_secs(1);
const BACKOFF_MAX: Duration = Duration::from_secs(60);

/// The clock of the key cache. [`Timing::default`] is what production runs; tests shorten it.
#[derive(Debug, Clone, Copy)]
pub struct Timing {
    /// After this a key set is refreshed in the background while the old one keeps serving.
    pub key_ttl: Duration,
    /// After this (counted from the same moment) the old key set is no longer served.
    pub max_stale: Duration,
    /// The least time between two refreshes forced by an unknown key id.
    pub forced_refresh_interval: Duration,
    /// The wait after the first failed fetch; doubled by every further failure.
    pub backoff_min: Duration,
    /// The ceiling of that wait.
    pub backoff_max: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            key_ttl: KEY_TTL,
            max_stale: MAX_STALE,
            forced_refresh_interval: FORCED_REFRESH_INTERVAL,
            backoff_min: BACKOFF_MIN,
            backoff_max: BACKOFF_MAX,
        }
    }
}

/// The wait after the `failures`-th consecutive failed fetch: `backoff_min * 2^(failures-1)` capped at
/// `backoff_max`, spread by ±20 % with `entropy` so that replicas do not retry in step.
pub(super) fn backoff(timing: &Timing, failures: u32, entropy: u64) -> Duration {
    let doublings = failures.saturating_sub(1).min(20);
    let base = timing.backoff_min.saturating_mul(1_u32 << doublings).min(timing.backoff_max);
    let permille = u32::try_from(800 + entropy % 401).unwrap_or(1000);
    base.mul_f64(f64::from(permille) / 1000.0)
}

/// The key types a signature algorithm can use.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Family {
    Rsa,
    Ec,
    Okp,
    Oct,
}

pub(super) fn family_of_algorithm(alg: Algorithm) -> Option<Family> {
    match alg {
        Algorithm::RS256 | Algorithm::RS384 | Algorithm::RS512 | Algorithm::PS256 | Algorithm::PS384 | Algorithm::PS512 => {
            Some(Family::Rsa)
        }
        Algorithm::ES256 | Algorithm::ES384 => Some(Family::Ec),
        Algorithm::EdDSA => Some(Family::Okp),
        Algorithm::HS256 | Algorithm::HS384 | Algorithm::HS512 => Some(Family::Oct),
        #[allow(unreachable_patterns)]
        _ => None,
    }
}

/// The key type of a published key; `None` for one this server cannot verify with (`AlgorithmParameters::Other`).
fn family_of_key(jwk: &Jwk) -> Option<Family> {
    match &jwk.algorithm {
        AlgorithmParameters::RSA(_) => Some(Family::Rsa),
        AlgorithmParameters::EllipticCurve(_) => Some(Family::Ec),
        AlgorithmParameters::OctetKeyPair(_) => Some(Family::Okp),
        AlgorithmParameters::OctetKey(_) => Some(Family::Oct),
        AlgorithmParameters::Other(_) => None,
    }
}

/// One parsed verification key.
pub(super) struct KeyEntry {
    pub(super) family: Family,
    pub(super) key: DecodingKey,
}

/// A fetched key set, parsed once.
pub(super) struct KeyIndex {
    by_kid: HashMap<String, Arc<KeyEntry>>,
    pub(super) all: Vec<Arc<KeyEntry>>,
}

impl KeyIndex {
    /// Parses the keys of the `families` the configured algorithms can use. Every other key is dropped
    /// before it is parsed: a symmetric (`oct`) key published by a provider must never become a verification
    /// key of a server configured for asymmetric algorithms only.
    pub(super) fn from_set(set: &JwkSet, families: &[Family]) -> Self {
        let mut by_kid = HashMap::new();
        let mut all = Vec::new();
        for jwk in &set.keys {
            let Some(family) = family_of_key(jwk) else {
                tracing::warn!(kid = ?jwk.common.key_id, "skipping a jwk of a type this server does not verify with");
                continue;
            };
            if !families.contains(&family) {
                tracing::debug!(kid = ?jwk.common.key_id, ?family, "skipping a jwk no configured algorithm uses");
                continue;
            }
            let key = match DecodingKey::from_jwk(jwk) {
                Ok(key) => key,
                Err(error) => {
                    tracing::warn!(%error, kid = ?jwk.common.key_id, "skipping an unusable jwk");
                    continue;
                }
            };
            let entry = Arc::new(KeyEntry { family, key });
            if let Some(kid) = &jwk.common.key_id {
                by_kid.insert(kid.clone(), Arc::clone(&entry));
            }
            all.push(entry);
        }
        Self { by_kid, all }
    }

    /// The key for `kid` if it is of `family` (the token's algorithm decides the family, never the key);
    /// without a kid, the only key usable with `family`.
    pub(super) fn find(&self, kid: Option<&str>, family: Family) -> Option<Arc<KeyEntry>> {
        match kid {
            Some(kid) => self.by_kid.get(kid).filter(|entry| entry.family == family).cloned(),
            None => {
                let mut usable = self.all.iter().filter(|entry| entry.family == family);
                match (usable.next(), usable.next()) {
                    (Some(only), None) => Some(Arc::clone(only)),
                    _ => None,
                }
            }
        }
    }
}

/// What the verifier knows about the key set right now. Cloned out of the lock; every field is cheap to clone.
#[derive(Clone, Default)]
pub(super) struct Snapshot {
    pub(super) keys: Option<Arc<KeyIndex>>,
    pub(super) fetched_at: Option<Instant>,
    pub(super) last_forced: Option<Instant>,
    /// No fetch before this moment (negative cache).
    pub(super) retry_at: Option<Instant>,
    pub(super) failures: u32,
    pub(super) last_error: Option<Arc<str>>,
    pub(super) jwks_url: Option<Arc<str>>,
}
