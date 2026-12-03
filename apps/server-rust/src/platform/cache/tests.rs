//! Tests of the cache-aside logic against an in-memory backend.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use serde::Serialize;

use super::aside::{decode, encode, jittered_ttl_secs};
use super::*;

#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Stats {
    total: i64,
    in_progress: i64,
}

const STATS: Stats = Stats { total: 3, in_progress: 1 };

fn aside(memory: &Arc<memory::Memory>, breaker: Breaker) -> Aside<Stats> {
    let cache = Cache {
        backend: Backend::Memory(Arc::clone(memory)),
        breaker: Arc::new(breaker),
        metrics: Arc::new(Metrics::new()),
    };
    Aside::new(Some(cache), "tasks.stats", Duration::from_secs(30))
}

fn default_breaker() -> Breaker {
    Breaker::new(BREAKER_THRESHOLD, BREAKER_COOLDOWN)
}

async fn load_counted(calls: &AtomicUsize, delay: Duration) -> Result<Stats, String> {
    calls.fetch_add(1, Ordering::SeqCst);
    tokio::time::sleep(delay).await;
    Ok(STATS)
}

#[test]
fn entries_use_go_markers() {
    let raw = encode(&STATS).unwrap();
    assert_eq!(raw, br#"j{"Total":3,"InProgress":1}"#);
    assert_eq!(decode::<Stats>(&raw), Some(STATS));
    assert_eq!(decode::<Stats>(b"p\x08\x03"), None, "a Protobuf entry is a miss");
    assert_eq!(decode::<Stats>(b"n"), None, "a not-found marker is a miss");
}

#[test]
fn keys_match_go() {
    let aside: Aside<Stats> = Aside::new(None, "tasks.stats", Duration::from_secs(30));
    assert_eq!(aside.full_key("abc"), "aedst:c:tasks.stats:abc");
}

#[test]
fn ttl_is_jittered_within_ten_percent_and_never_zero() {
    let ttl = Duration::from_secs(30);
    for entropy in 0..200 {
        let secs = jittered_ttl_secs(ttl, entropy);
        assert!((27..=33).contains(&secs), "{secs}");
    }
    assert_eq!(jittered_ttl_secs(Duration::from_secs(5), 99), 5, "too short to spread");
    assert_eq!(jittered_ttl_secs(Duration::ZERO, 0), 1);
}

#[test]
fn the_breaker_opens_after_the_threshold_and_half_opens_after_the_cooldown() {
    let breaker = Breaker::new(3, Duration::from_millis(60));
    breaker.record_failure();
    breaker.record_failure();
    assert!(!breaker.is_open());
    breaker.record_failure();
    assert!(breaker.is_open());
    std::thread::sleep(Duration::from_millis(90));
    assert!(!breaker.is_open(), "the cooldown is over: this call is the probe");
    breaker.record_failure();
    assert!(breaker.is_open(), "one failure after the cooldown opens it again");
    std::thread::sleep(Duration::from_millis(90));
    breaker.record_success();
    breaker.record_failure();
    assert!(!breaker.is_open(), "a success closes it for good");
}

#[test]
fn only_one_call_probes_a_half_open_breaker() {
    let breaker = Breaker::new(1, Duration::from_millis(40));
    breaker.record_failure();
    assert!(breaker.is_open());
    std::thread::sleep(Duration::from_millis(60));
    assert!(!breaker.is_open(), "the first call after the cooldown probes");
    for _ in 0..10 {
        assert!(breaker.is_open(), "every other call keeps skipping while the probe runs");
    }
    breaker.record_success();
    assert!(!breaker.is_open(), "the probe's success closes it for everyone");
    assert!(!breaker.is_open());
}

#[test]
fn a_probe_that_never_reports_is_replaced() {
    let breaker = Breaker::new(1, Duration::from_millis(10));
    breaker.record_failure();
    std::thread::sleep(Duration::from_millis(20));
    assert!(!breaker.is_open(), "probe one (cancelled, never reports)");
    assert!(breaker.is_open());
    std::thread::sleep(Duration::from_millis(1_100));
    assert!(!breaker.is_open(), "after the probe timeout another call probes");
}

#[tokio::test]
async fn a_miss_loads_stores_and_the_next_call_hits() {
    let memory = Arc::new(memory::Memory::default());
    let aside = aside(&memory, default_breaker());
    let calls = AtomicUsize::new(0);
    for _ in 0..3 {
        let value = aside.get("u1", || load_counted(&calls, Duration::ZERO)).await.unwrap();
        assert_eq!(value, STATS);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert_eq!(memory.peek("aedst:c:tasks.stats:u1").unwrap(), br#"j{"Total":3,"InProgress":1}"#);
}

#[tokio::test]
async fn concurrent_misses_share_one_load() {
    let memory = Arc::new(memory::Memory::default());
    let aside = Arc::new(aside(&memory, default_breaker()));
    let calls = Arc::new(AtomicUsize::new(0));
    let tasks: Vec<_> = (0..25)
        .map(|_| {
            let (aside, calls) = (Arc::clone(&aside), Arc::clone(&calls));
            tokio::spawn(async move { aside.get("hot", || load_counted(&calls, Duration::from_millis(50))).await })
        })
        .collect();
    for task in tasks {
        assert_eq!(task.await.unwrap().unwrap(), STATS);
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1, "an expired hot key costs one query, not one per request");
    assert!(aside.gates.lock().unwrap().is_empty(), "no gate is left behind");
}

#[tokio::test]
async fn a_failed_load_is_returned_and_not_cached() {
    let memory = Arc::new(memory::Memory::default());
    let aside = aside(&memory, default_breaker());
    let failed: Result<Stats, String> = aside.get("u2", || async { Err("database down".to_owned()) }).await;
    assert_eq!(failed, Err("database down".to_owned()));
    assert!(memory.peek("aedst:c:tasks.stats:u2").is_none());
}

#[tokio::test]
async fn an_entry_in_a_foreign_format_is_never_overwritten() {
    let memory = Arc::new(memory::Memory::default());
    memory.put("aedst:c:tasks.stats:go-proto", b"p\x08\x03");
    memory.put("aedst:c:tasks.stats:go-negative", b"n");
    let aside = aside(&memory, default_breaker());
    let calls = AtomicUsize::new(0);
    for key in ["go-proto", "go-negative"] {
        let value = aside.get(key, || load_counted(&calls, Duration::ZERO)).await.unwrap();
        assert_eq!(value, STATS, "the loader answers");
    }
    assert_eq!(memory.peek("aedst:c:tasks.stats:go-proto").unwrap(), b"p\x08\x03");
    assert_eq!(memory.peek("aedst:c:tasks.stats:go-negative").unwrap(), b"n", "SET NX leaves Go's entries alone");
}

#[tokio::test]
async fn a_hung_cache_costs_the_deadline_not_the_request() {
    let memory = Arc::new(memory::Memory::default());
    memory.delay_ms.store(2_000, Ordering::SeqCst);
    let aside = aside(&memory, default_breaker());
    let calls = AtomicUsize::new(0);
    let started = Instant::now();
    let value = aside.get("slow", || load_counted(&calls, Duration::ZERO)).await.unwrap();
    assert_eq!(value, STATS);
    assert!(started.elapsed() < Duration::from_millis(900), "two 150 ms deadlines, not 2 s");
}

#[tokio::test]
async fn a_dead_cache_is_skipped_once_the_breaker_opens() {
    let memory = Arc::new(memory::Memory::default());
    memory.failing.store(true, Ordering::SeqCst);
    let aside = aside(&memory, Breaker::new(3, Duration::from_millis(200)));
    let calls = AtomicUsize::new(0);
    for i in 0..6 {
        let key = format!("k{i}");
        assert_eq!(aside.get(&key, || load_counted(&calls, Duration::ZERO)).await.unwrap(), STATS, "fail open");
    }
    let commands_when_open = memory.commands.load(Ordering::SeqCst);
    assert!(commands_when_open <= 4, "the breaker stopped the traffic after 3 failures: {commands_when_open}");
    aside.get("later", || load_counted(&calls, Duration::ZERO)).await.unwrap();
    assert_eq!(memory.commands.load(Ordering::SeqCst), commands_when_open, "no command while open");

    tokio::time::sleep(Duration::from_millis(250)).await;
    memory.failing.store(false, Ordering::SeqCst);
    aside.get("recovered", || load_counted(&calls, Duration::ZERO)).await.unwrap();
    assert!(memory.commands.load(Ordering::SeqCst) > commands_when_open, "the cache is probed again after the cooldown");
    assert!(memory.peek("aedst:c:tasks.stats:recovered").is_some(), "and used again");
}

#[tokio::test]
async fn invalidate_drops_the_entry() {
    let memory = Arc::new(memory::Memory::default());
    let aside = aside(&memory, default_breaker());
    let calls = AtomicUsize::new(0);
    aside.get("u3", || load_counted(&calls, Duration::ZERO)).await.unwrap();
    aside.invalidate(&["u3"]).await;
    assert!(memory.peek("aedst:c:tasks.stats:u3").is_none());
    aside.get("u3", || load_counted(&calls, Duration::ZERO)).await.unwrap();
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}
