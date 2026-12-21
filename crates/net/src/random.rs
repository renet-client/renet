//! `secure_random_fill`, injectable for deterministic tests.

use std::sync::Arc;

/// Source of the random bytes used for tokens and STUN transaction ids.
pub trait RandomSource: Send + Sync {
    /// `secure_random_fill`.
    fn fill(&self, buf: &mut [u8]);
}

/// The OS CSPRNG (`secure_random_fill` upstream).
#[derive(Clone, Copy, Debug, Default)]
pub struct SecureRandom;

impl RandomSource for SecureRandom {
    /// # Panics
    /// When the OS has no randomness, like the `dbg_assert` upstream.
    fn fill(&self, buf: &mut [u8]) {
        getrandom::fill(buf).expect("secure_random_fill failed");
    }
}

impl<R: RandomSource + ?Sized> RandomSource for Arc<R> {
    fn fill(&self, buf: &mut [u8]) {
        (**self).fill(buf)
    }
}

/// The clock and random source shared by one set of networking objects.
#[derive(Clone)]
pub struct NetEnv {
    pub clock: Arc<dyn crate::time::Clock>,
    pub random: Arc<dyn RandomSource>,
}

impl Default for NetEnv {
    fn default() -> Self {
        NetEnv {
            clock: Arc::new(crate::time::SystemClock),
            random: Arc::new(SecureRandom),
        }
    }
}

impl NetEnv {
    pub fn time_get(&self) -> i64 {
        self.clock.time_get()
    }
    pub(crate) fn random_u32(&self) -> u32 {
        let mut b = [0u8; 4];
        self.random.fill(&mut b);
        u32::from_ne_bytes(b)
    }
}

impl std::fmt::Debug for NetEnv {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("NetEnv")
    }
}
