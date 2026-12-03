//! The per-replica limiter used while DragonflyDB is unreachable (Go's `ratelimit_local.go`). It enforces the
//! same limit per key on each replica (N replicas admit up to N times the shared budget), which is far better
//! than no limit and needs no network.
//!
//! Written here rather than taken from a crate (Library-First exception, documented on the server-rust page):
//! it must make exactly the decision of the shared GCRA script (burst = limit, one unit back every
//! `period / limit`), for a different limit per key, with Go's memory bound; a keyed limiter crate fixes one
//! quota per limiter and would decide differently from the script it stands in for. It is the GCRA arithmetic
//! of `ratelimit::GCRA_LUA` on a local clock, a dozen lines.

use std::collections::HashMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Bounds the memory of the fallback (Go's `localMaxKeys`). Idle keys are swept first; past the cap a new key
/// is let through (the in-flight load shedding still bounds the total).
const MAX_KEYS: usize = 200_000;

struct Entry {
    /// Theoretical arrival time, seconds since `epoch`.
    tat: f64,
    limit: u32,
    period: Duration,
}

/// GCRA per key on the local clock.
pub(super) struct LocalLimiter {
    epoch: Instant,
    max_keys: usize,
    entries: Mutex<HashMap<String, Entry>>,
}

impl LocalLimiter {
    pub(super) fn new() -> Self {
        Self::with_max_keys(MAX_KEYS)
    }

    pub(super) fn with_max_keys(max_keys: usize) -> Self {
        Self { epoch: Instant::now(), max_keys, entries: Mutex::new(HashMap::new()) }
    }

    /// Spends `cost` units of `key`'s budget (`cost` 0 only peeks) and reports whether they were there: with
    /// `cost` 0, whether at least one unit is left.
    pub(super) fn allow(&self, key: &str, limit: u32, period: Duration, cost: u32) -> bool {
        if limit == 0 || period.is_zero() {
            return true;
        }
        let now = self.epoch.elapsed().as_secs_f64();
        let emission = period.as_secs_f64() / f64::from(limit);
        let burst_offset = emission * f64::from(limit);
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let known = entries.get(key).is_some_and(|e| e.limit == limit && e.period == period);
        if !known {
            if !entries.contains_key(key) && entries.len() >= self.max_keys {
                // Forget keys whose bucket is full again: they lose nothing.
                entries.retain(|_, e| e.tat > now);
                if entries.len() >= self.max_keys {
                    return true;
                }
            }
            entries.insert(key.to_owned(), Entry { tat: now, limit, period });
        }
        let Some(entry) = entries.get_mut(key) else {
            return true;
        };
        let tat = entry.tat.max(now);
        if cost == 0 {
            return now - (tat - burst_offset) >= emission;
        }
        let new_tat = tat + emission * f64::from(cost);
        if new_tat - burst_offset > now {
            return false;
        }
        entry.tat = new_tat;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_the_burst_then_refuses_and_peeking_spends_nothing() {
        let limiter = LocalLimiter::new();
        let minute = Duration::from_secs(60);
        assert!(limiter.allow("k", 2, minute, 0), "a fresh key has capacity");
        assert!(limiter.allow("k", 2, minute, 1));
        assert!(limiter.allow("k", 2, minute, 0), "peeking did not spend");
        assert!(limiter.allow("k", 2, minute, 1));
        assert!(!limiter.allow("k", 2, minute, 1), "the budget of 2 is spent");
        assert!(!limiter.allow("k", 2, minute, 0), "and a peek says exhausted");
        assert!(limiter.allow("other", 2, minute, 1), "keys are independent");
    }

    #[test]
    fn the_budget_refills_evenly() {
        let limiter = LocalLimiter::new();
        let period = Duration::from_millis(100);
        assert!(limiter.allow("k", 2, period, 1));
        assert!(limiter.allow("k", 2, period, 1));
        assert!(!limiter.allow("k", 2, period, 1));
        std::thread::sleep(Duration::from_millis(60)); // one unit is back after 50 ms
        assert!(limiter.allow("k", 2, period, 1));
    }

    #[test]
    fn memory_is_bounded_and_a_new_key_past_the_cap_is_let_through() {
        let limiter = LocalLimiter::with_max_keys(2);
        let minute = Duration::from_secs(60);
        assert!(limiter.allow("a", 1, minute, 1));
        assert!(limiter.allow("b", 1, minute, 1));
        assert!(limiter.allow("c", 1, minute, 1), "past the cap: let through, not remembered");
        assert!(limiter.allow("c", 1, minute, 1));
        assert!(!limiter.allow("a", 1, minute, 1), "known keys keep their budget");
    }
}
