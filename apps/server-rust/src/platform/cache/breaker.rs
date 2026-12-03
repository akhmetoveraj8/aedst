//! The circuit breaker of the cache: after a run of failed commands the cache is skipped for a cooldown, so a
//! dead DragonflyDB costs nothing per request instead of one deadline per request.
//!
//! States: **closed** (`open_until == 0`), **open** (now < `open_until`: every call skips the cache) and
//! **half-open** (the cooldown is over): exactly one call is let through as the probe while every other call
//! keeps skipping; the probe's success closes the breaker, its failure opens it for another cooldown. A probe
//! that never reports (its request was cancelled mid-command) is replaced after [`PROBE_TIMEOUT`].

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Longer than any command's deadline (`OP_TIMEOUT`), so a live probe always reports before it is replaced.
const PROBE_TIMEOUT: Duration = Duration::from_secs(1);

/// Skips the cache while it keeps failing.
pub(super) struct Breaker {
    threshold: u32,
    cooldown: Duration,
    epoch: Instant,
    failures: AtomicU32,
    /// Milliseconds since `epoch` until which the breaker is open; 0 = closed.
    open_until_ms: AtomicU64,
    /// Milliseconds since `epoch` at which the current half-open probe started; 0 = no probe.
    probe_started_ms: AtomicU64,
}

impl Breaker {
    pub(super) fn new(threshold: u32, cooldown: Duration) -> Self {
        Self {
            threshold,
            cooldown,
            epoch: Instant::now(),
            failures: AtomicU32::new(0),
            open_until_ms: AtomicU64::new(0),
            probe_started_ms: AtomicU64::new(0),
        }
    }

    /// Milliseconds since `epoch`, never 0 (0 means "unset" in the atomics).
    fn now_ms(&self) -> u64 {
        u64::try_from(self.epoch.elapsed().as_millis()).unwrap_or(u64::MAX).max(1)
    }

    /// Whether this call must skip the cache. In the half-open state the first caller becomes the probe and is
    /// told `false`; everyone else is told `true` until the probe reports or times out.
    pub(super) fn is_open(&self) -> bool {
        let until = self.open_until_ms.load(Ordering::Acquire);
        if until == 0 {
            return false;
        }
        let now = self.now_ms();
        if now < until {
            return true;
        }
        let started = self.probe_started_ms.load(Ordering::Acquire);
        let probe_timeout = u64::try_from(PROBE_TIMEOUT.as_millis()).unwrap_or(u64::MAX);
        if started != 0 && now.saturating_sub(started) < probe_timeout {
            return true; // another call is probing
        }
        // Become the probe, unless another caller won the same race.
        self.probe_started_ms
            .compare_exchange(started, now, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
    }

    pub(super) fn record_success(&self) {
        self.failures.store(0, Ordering::Release);
        self.open_until_ms.store(0, Ordering::Release);
        self.probe_started_ms.store(0, Ordering::Release);
    }

    pub(super) fn record_failure(&self) {
        if self.failures.fetch_add(1, Ordering::AcqRel).saturating_add(1) >= self.threshold {
            let cooldown = u64::try_from(self.cooldown.as_millis()).unwrap_or(u64::MAX);
            self.open_until_ms.store(self.now_ms().saturating_add(cooldown), Ordering::Release);
            self.probe_started_ms.store(0, Ordering::Release);
            // Half-open: after the cooldown a single failure (the probe's) opens the breaker again at once.
            self.failures.store(self.threshold.saturating_sub(1), Ordering::Release);
        }
    }
}
