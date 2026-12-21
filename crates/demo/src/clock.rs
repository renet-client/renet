//! The time sources of `base/time.h` the demo code reads.

use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Instant;

/// `time_freq()`: [`Clock::time_get`] ticks per second (nanoseconds).
pub const TIME_FREQ: i64 = 1_000_000_000;

/// `time_get()`, `set_new_tick()` and `str_timestamp()`, injectable so
/// recording and playback can be driven deterministically.
pub trait Clock: Send + Sync {
    /// `time_get()`.
    fn time_get(&self) -> i64;
    /// `set_new_tick()`: called by `CDemoPlayer::Play` right before it reads
    /// the time. Clocks that do not cache per tick ignore it.
    fn set_new_tick(&self) {}
    /// `str_timestamp()`: local time as `%Y-%m-%d_%H-%M-%S`, written into the
    /// demo header.
    fn str_timestamp(&self) -> String {
        chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string()
    }
}

static EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);

/// The real clock: monotonic nanoseconds and the local wall-clock timestamp.
/// The client should pass its own clock if it caches `time_get` per frame.
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn time_get(&self) -> i64 {
        EPOCH.elapsed().as_nanos() as i64
    }
}

/// A clock that moves only when told to, with a fixed timestamp.
#[derive(Debug)]
pub struct ManualClock {
    now: AtomicI64,
    timestamp: String,
}

impl ManualClock {
    pub fn new(now: i64, timestamp: &str) -> Self {
        ManualClock {
            now: AtomicI64::new(now),
            timestamp: timestamp.to_owned(),
        }
    }
    pub fn set(&self, now: i64) {
        self.now.store(now, Ordering::Relaxed);
    }
    pub fn advance(&self, by: i64) {
        self.now.fetch_add(by, Ordering::Relaxed);
    }
}

impl Clock for ManualClock {
    fn time_get(&self) -> i64 {
        self.now.load(Ordering::Relaxed)
    }
    fn str_timestamp(&self) -> String {
        self.timestamp.clone()
    }
}

impl<C: Clock + ?Sized> Clock for Arc<C> {
    fn time_get(&self) -> i64 {
        (**self).time_get()
    }
    fn set_new_tick(&self) {
        (**self).set_new_tick()
    }
    fn str_timestamp(&self) -> String {
        (**self).str_timestamp()
    }
}
