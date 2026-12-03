//! An in-memory stand-in for DragonflyDB, so single flight, the breaker and the deadline are tested without a
//! server.

use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::time::Duration;

use redis::RedisResult;

#[derive(Default)]
pub struct Memory {
    entries: Mutex<HashMap<String, Vec<u8>>>,
    pub failing: AtomicBool,
    pub delay_ms: AtomicU64,
    pub commands: AtomicUsize,
}

impl Memory {
    async fn enter(&self) -> RedisResult<()> {
        self.commands.fetch_add(1, Ordering::SeqCst);
        let delay = self.delay_ms.load(Ordering::SeqCst);
        if delay > 0 {
            tokio::time::sleep(Duration::from_millis(delay)).await;
        }
        if self.failing.load(Ordering::SeqCst) {
            return Err(std::io::Error::other("simulated cache failure").into());
        }
        Ok(())
    }

    pub fn put(&self, key: &str, value: &[u8]) {
        self.entries.lock().unwrap().insert(key.to_owned(), value.to_vec());
    }

    pub fn peek(&self, key: &str) -> Option<Vec<u8>> {
        self.entries.lock().unwrap().get(key).cloned()
    }

    pub async fn get(&self, key: &str) -> RedisResult<Option<Vec<u8>>> {
        self.enter().await?;
        Ok(self.peek(key))
    }

    pub async fn set_if_absent(&self, key: &str, value: Vec<u8>) -> RedisResult<bool> {
        self.enter().await?;
        let mut entries = self.entries.lock().unwrap();
        if entries.contains_key(key) {
            return Ok(false);
        }
        entries.insert(key.to_owned(), value);
        Ok(true)
    }

    /// Scripts are not emulated: the rate limiter must fall back to its local decision.
    pub async fn unsupported(&self) -> RedisResult<(i64, i64)> {
        self.enter().await?;
        Err(std::io::Error::other("scripts are not emulated").into())
    }

    pub async fn delete(&self, keys: &[String]) -> RedisResult<()> {
        self.enter().await?;
        let mut entries = self.entries.lock().unwrap();
        for key in keys {
            entries.remove(key);
        }
        Ok(())
    }
}
