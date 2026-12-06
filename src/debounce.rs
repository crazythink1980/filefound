//! 通用去抖：标记脏后经过 `delay` 才执行一次落盘/重算。

use std::time::{Duration, Instant};

#[derive(Default)]
pub(crate) struct Debounce {
    pub(crate) dirty: bool,
    at: Option<Instant>,
    delay: Duration,
}

impl Debounce {
    pub(crate) fn new(delay_ms: u64) -> Self {
        Self {
            dirty: false,
            at: None,
            delay: Duration::from_millis(delay_ms),
        }
    }
    pub(crate) fn mark(&mut self) {
        self.dirty = true;
        self.at = Some(Instant::now());
    }
    pub(crate) fn ready(&self) -> bool {
        self.dirty && self.at.map(|t| t.elapsed() >= self.delay).unwrap_or(true)
    }
    pub(crate) fn clear(&mut self) {
        self.dirty = false;
        self.at = None;
    }
}
