//! `base/time.h` as the networking code uses it: `time_get()` in
//! nanoseconds (`time_freq()` per second), cached per tick once
//! `set_new_tick()` has been called, plus an injectable [`Clock`].

use std::sync::atomic::{AtomicI32, AtomicI64, Ordering};
use std::sync::{Arc, LazyLock};
use std::time::Instant;

/// `time_freq()`: ticks of [`time_get`] per second (nanoseconds).
pub const fn time_freq() -> i64 {
    1_000_000_000
}

/// Offset added to the process-relative monotonic clock so that
/// `time_get()` starts far from zero, like `steady_clock` (time since boot)
/// does upstream: the networking code compares against timestamps that are
/// zero-initialised.
const MONOTONIC_EPOCH_OFFSET: i64 = 3600 * time_freq();

static EPOCH: LazyLock<Instant> = LazyLock::new(Instant::now);
static NEW_TICK: AtomicI32 = AtomicI32::new(-1);
static LAST: AtomicI64 = AtomicI64::new(0);

/// `time_get_impl()`: the current monotonic time.
pub fn time_get_impl() -> i64 {
    EPOCH.elapsed().as_nanos() as i64 + MONOTONIC_EPOCH_OFFSET
}

/// `set_new_tick()`: from now on [`time_get`] only advances once per tick.
pub fn set_new_tick() {
    NEW_TICK.store(1, Ordering::Relaxed);
}

/// `time_get()`.
pub fn time_get() -> i64 {
    let tick = NEW_TICK.load(Ordering::Relaxed);
    if tick == 0 {
        return LAST.load(Ordering::Relaxed);
    }
    if tick != -1 {
        NEW_TICK.store(0, Ordering::Relaxed);
    }
    let now = time_get_impl();
    LAST.store(now, Ordering::Relaxed);
    now
}

/// Source of `time_get()` for the networking objects, so tests can drive
/// them deterministically.
pub trait Clock: Send + Sync {
    fn time_get(&self) -> i64;
}

/// The real clock: the global [`time_get`].
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn time_get(&self) -> i64 {
        time_get()
    }
}

/// A clock that only moves when told to.
#[derive(Debug, Default)]
pub struct ManualClock(AtomicI64);

impl ManualClock {
    pub fn new(now: i64) -> Self {
        ManualClock(AtomicI64::new(now))
    }
    pub fn set(&self, now: i64) {
        self.0.store(now, Ordering::Relaxed);
    }
    pub fn advance(&self, by: i64) {
        self.0.fetch_add(by, Ordering::Relaxed);
    }
}

impl Clock for ManualClock {
    fn time_get(&self) -> i64 {
        self.0.load(Ordering::Relaxed)
    }
}

impl<C: Clock + ?Sized> Clock for Arc<C> {
    fn time_get(&self) -> i64 {
        (**self).time_get()
    }
}
