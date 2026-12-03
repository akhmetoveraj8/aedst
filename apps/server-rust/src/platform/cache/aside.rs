//! Cache-aside for one kind of value ([`Aside`]): the read path on top of [`Cache`]. See the parent module for
//! the rules (fail open, TTL on every entry, Go-compatible entries).

use std::collections::HashMap;
use std::future::Future;
use std::hash::{BuildHasher as _, RandomState};
use std::marker::PhantomData;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use serde::Serialize;
use serde::de::DeserializeOwned;
use tokio::sync::{Mutex as AsyncMutex, OwnedMutexGuard};

use super::{Cache, KEY_PREFIX, LOAD_WAIT, MARK_JSON, MAX_ENTRY_BYTES, TTL_JITTER_PERCENT};

/// The per-key lock of loads in flight: concurrent misses queue on it, the first loads.
pub(super) type Gates = Mutex<HashMap<String, Arc<AsyncMutex<()>>>>;

/// Holds a key's gate and removes it from the map when the last interested request leaves, also when the
/// request is cancelled halfway (a dropped future must not leak a map entry).
struct Flight<'a> {
    gates: &'a Gates,
    key: String,
    gate: Option<Arc<AsyncMutex<()>>>,
    /// `Some` when this request is the one that loads.
    lead: Option<OwnedMutexGuard<()>>,
}

impl Drop for Flight<'_> {
    fn drop(&mut self) {
        drop(self.lead.take());
        let Some(gate) = self.gate.take() else { return };
        let mut gates = self.gates.lock().unwrap_or_else(PoisonError::into_inner);
        // Every request releases its reference under the map lock, so the last one out sees only the map's
        // own reference and removes the entry; a waiter that still needs it keeps it alive.
        drop(gate);
        if gates.get(&self.key).is_some_and(|gate| Arc::strong_count(gate) == 1) {
            gates.remove(&self.key);
        }
    }
}

/// Cache-aside for one kind of value, named `<module>.<what>` (Go's `cache.NewAside`).
pub struct Aside<T> {
    cache: Option<Cache>,
    name: &'static str,
    ttl: Duration,
    pub(super) gates: Gates,
    _value: PhantomData<fn() -> T>,
}

impl<T: Serialize + DeserializeOwned> Aside<T> {
    /// `cache` may be `None` (not configured or unreachable): every call then just loads.
    #[must_use]
    pub fn new(cache: Option<Cache>, name: &'static str, ttl: Duration) -> Self {
        Self {
            cache,
            name,
            ttl,
            gates: Mutex::new(HashMap::new()),
            _value: PhantomData,
        }
    }

    pub(super) fn full_key(&self, key: &str) -> String {
        format!("{KEY_PREFIX}{}:{key}", self.name)
    }

    /// Returns the cached value or loads, stores and returns it. A cache error is a miss; a load error is
    /// returned and never cached.
    ///
    /// # Errors
    /// Whatever `load` returns.
    pub async fn get<E, F, Fut>(&self, key: &str, load: F) -> Result<T, E>
    where
        F: FnOnce() -> Fut,
        Fut: Future<Output = Result<T, E>>,
    {
        let Some(cache) = &self.cache else {
            return load().await;
        };
        let full = self.full_key(key);
        if let Some(value) = self.lookup(cache, &full, true).await {
            return Ok(value);
        }

        // Single flight: the first miss loads, the others wait for it and then read what it stored.
        let mut flight = self.enter(&full);
        if let Some(gate) = flight.gate.clone() {
            flight.lead = tokio::time::timeout(LOAD_WAIT, gate.lock_owned()).await.ok();
        }
        if flight.lead.is_some()
            && let Some(value) = self.lookup(cache, &full, false).await
        {
            return Ok(value);
        }
        let value = load().await?;
        if let Some(raw) = encode(&value) {
            let ttl = jittered_ttl_secs(self.ttl, RandomState::new().hash_one(&full));
            cache.set_if_absent(self.name, &full, raw, ttl).await;
        }
        Ok(value)
    }

    /// Reads and decodes an entry. `count` records the lookup in the request metrics.
    async fn lookup(&self, cache: &Cache, full: &str, count: bool) -> Option<T> {
        let outcome = match cache.get_raw(self.name, full).await {
            Some(Some(raw)) => decode(&raw).map(|value| ("hit", value)).ok_or("miss"),
            Some(None) => Err("miss"),
            None => Err("error"),
        };
        match outcome {
            Ok((result, value)) => {
                if count {
                    cache.metrics.request(self.name, result);
                }
                Some(value)
            }
            Err(result) => {
                if count {
                    cache.metrics.request(self.name, result);
                }
                None
            }
        }
    }

    fn enter(&self, full: &str) -> Flight<'_> {
        let gate = {
            let mut gates = self.gates.lock().unwrap_or_else(PoisonError::into_inner);
            Arc::clone(gates.entry(full.to_owned()).or_default())
        };
        Flight {
            gates: &self.gates,
            key: full.to_owned(),
            gate: Some(gate),
            lead: None,
        }
    }

    /// Drops entries after a write. Errors are logged: the TTL bounds the staleness of a lost invalidation.
    pub async fn invalidate(&self, keys: &[&str]) {
        let Some(cache) = &self.cache else { return };
        let full: Vec<String> = keys.iter().map(|k| self.full_key(k)).collect();
        if full.is_empty() {
            return;
        }
        if cache.delete(self.name, full).await.is_none() {
            tracing::warn!(cache = self.name, "cache invalidation failed; the entry expires by its TTL");
        }
    }
}

/// The entry lifetime in whole seconds, at least 1, spread by ±[`TTL_JITTER_PERCENT`] with `entropy`.
pub(super) fn jittered_ttl_secs(ttl: Duration, entropy: u64) -> u64 {
    let base = ttl.as_secs().max(1);
    let spread = base * TTL_JITTER_PERCENT / 100;
    if spread == 0 {
        return base;
    }
    (base - spread + entropy % (2 * spread + 1)).max(1)
}

pub(super) fn encode<T: Serialize>(value: &T) -> Option<Vec<u8>> {
    let mut raw = vec![MARK_JSON];
    serde_json::to_writer(&mut raw, value).ok()?;
    (raw.len() <= MAX_ENTRY_BYTES).then_some(raw)
}

pub(super) fn decode<T: DeserializeOwned>(raw: &[u8]) -> Option<T> {
    match raw.split_first() {
        Some((&MARK_JSON, body)) => serde_json::from_slice(body).ok(),
        _ => None,
    }
}
