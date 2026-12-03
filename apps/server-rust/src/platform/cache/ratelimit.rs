//! The cluster-wide rate limiter, the counterpart of Go's `cache.RateLimiter`: GCRA in DragonflyDB through
//! the very script Go's `redis_rate` v10 runs, on the same `rate:<key>` keys, so in the `hybrid` profile a
//! caller has one budget across both backends. While DragonflyDB fails (or the breaker skips it) the decision
//! comes from the per-replica [`LocalLimiter`] with the same limits: an outage never removes rate limiting
//! and never takes the API down. Metric: `aedst_ratelimit_fail_open` (Go's name).

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use opentelemetry::metrics::Counter;

use super::Cache;
use super::ratelimit_local::LocalLimiter;

/// The `allowN` script of `github.com/go-redis/redis_rate` v10 (BSD-2-Clause, Copyright (c) 2013 The
/// github.com/go-redis/redis_rate Authors; the GCRA script itself after Pavel Pravosud's 2017 original),
/// unchanged so that Go and Rust decide identically on shared keys. KEYS[1] = `rate:<key>`; ARGV = burst,
/// rate, period (seconds), cost. Returns `{allowed, remaining, retry_after, reset_after}`.
pub const GCRA_LUA: &str = r#"
redis.replicate_commands()

local rate_limit_key = KEYS[1]
local burst = ARGV[1]
local rate = ARGV[2]
local period = ARGV[3]
local cost = tonumber(ARGV[4])

local emission_interval = period / rate
local increment = emission_interval * cost
local burst_offset = emission_interval * burst

local jan_1_2017 = 1483228800
local now = redis.call("TIME")
now = (now[1] - jan_1_2017) + (now[2] / 1000000)

local tat = redis.call("GET", rate_limit_key)

if not tat then
  tat = now
else
  tat = tonumber(tat)
end

tat = math.max(tat, now)

local new_tat = tat + increment
local allow_at = new_tat - burst_offset

local diff = now - allow_at
local remaining = diff / emission_interval

if remaining < 0 then
  local reset_after = tat - now
  local retry_after = diff * -1
  return {
    0,
    0,
    tostring(retry_after),
    tostring(reset_after),
  }
end

local reset_after = new_tat - now
if reset_after > 0 then
  redis.call("SET", rate_limit_key, new_tat, "EX", math.ceil(reset_after))
end
local retry_after = -1
return {cost, remaining, tostring(retry_after), tostring(reset_after)}
"#;

/// A limiter outage is logged at most this often (Go's `failOpenWarnEvery`).
const WARN_EVERY: Duration = Duration::from_secs(30);

/// One decision. `degraded` = it came from the per-replica fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Decision {
    /// The request may go ahead (for [`RateLimiter::has_capacity`]: at least one unit is left).
    pub allowed: bool,
    /// The decision came from the per-replica fallback because DragonflyDB failed or is not configured.
    pub degraded: bool,
}

struct Inner {
    cache: Option<Cache>,
    local: LocalLimiter,
    fail_open: Counter<u64>,
    epoch: Instant,
    /// Seconds since `epoch` of the last outage warning, plus one (0 = never).
    warned_at: AtomicU64,
}

/// Shared GCRA with a local fallback. Cheap to clone.
#[derive(Clone)]
pub struct RateLimiter {
    inner: Arc<Inner>,
}

impl RateLimiter {
    /// `cache` `None` (no DragonflyDB configured) limits per replica only.
    #[must_use]
    pub fn new(cache: Option<Cache>) -> Self {
        let fail_open = opentelemetry::global::meter(super::METER)
            .u64_counter("aedst_ratelimit_fail_open")
            .with_description("Rate-limit decisions taken by the in-process fallback because Dragonfly returned an error.")
            .build();
        Self {
            inner: Arc::new(Inner {
                cache,
                local: LocalLimiter::new(),
                fail_open,
                epoch: Instant::now(),
                warned_at: AtomicU64::new(0),
            }),
        }
    }

    /// Spends one unit of `key`'s budget of `limit` per `period` (Go's `Allow`).
    pub async fn allow(&self, key: &str, limit: u32, period: Duration) -> Decision {
        match self.remote(key, limit, period, 1).await {
            Some((allowed, _)) => Decision { allowed: allowed > 0, degraded: false },
            None => Decision { allowed: self.inner.local.allow(key, limit, period, 1), degraded: true },
        }
    }

    /// Whether `key` has no unit left, without spending one (Go's `Exhausted`). `allowed` is `false` when
    /// exhausted.
    pub async fn has_capacity(&self, key: &str, limit: u32, period: Duration) -> Decision {
        match self.remote(key, limit, period, 0).await {
            Some((_, remaining)) => Decision { allowed: remaining > 0, degraded: false },
            None => Decision { allowed: self.inner.local.allow(key, limit, period, 0), degraded: true },
        }
    }

    async fn remote(&self, key: &str, limit: u32, period: Duration, cost: u32) -> Option<(i64, i64)> {
        if limit == 0 || period.is_zero() {
            return Some((1, 1));
        }
        let cache = self.inner.cache.as_ref()?;
        let answer = cache.gcra(key, limit, period.as_secs().max(1), cost).await;
        if answer.is_none() {
            self.inner.fail_open.add(1, &[]);
            self.warn_outage();
        }
        answer
    }

    /// Logs "the limiter is down" at most once per [`WARN_EVERY`]: during an outage every request is here.
    fn warn_outage(&self) {
        let now = self.inner.epoch.elapsed().as_secs().saturating_add(1);
        let last = self.inner.warned_at.load(Ordering::Relaxed);
        if last != 0 && now.saturating_sub(last) < WARN_EVERY.as_secs() {
            return;
        }
        if self.inner.warned_at.compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
            tracing::warn!("rate limiter unavailable, deciding per replica (logged at most once per 30s)");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn without_a_cache_the_local_limiter_decides_and_says_so() {
        let limiter = RateLimiter::new(None);
        let minute = Duration::from_secs(60);
        let first = limiter.allow("rl:user:u", 1, minute).await;
        assert_eq!(first, Decision { allowed: true, degraded: true });
        assert!(!limiter.allow("rl:user:u", 1, minute).await.allowed);
        assert!(!limiter.has_capacity("rl:user:u", 1, minute).await.allowed);
        assert!(limiter.has_capacity("rl:user:v", 1, minute).await.allowed);
    }

    #[tokio::test]
    async fn a_zero_limit_means_no_limit() {
        let limiter = RateLimiter::new(None);
        for _ in 0..3 {
            assert!(limiter.allow("k", 0, Duration::from_secs(60)).await.allowed);
        }
    }

    #[test]
    fn the_script_is_redis_rate_v10_allow_n() {
        assert!(GCRA_LUA.contains("local jan_1_2017 = 1483228800"));
        assert!(GCRA_LUA.contains(r#"redis.call("SET", rate_limit_key, new_tat, "EX", math.ceil(reset_after))"#));
    }
}
