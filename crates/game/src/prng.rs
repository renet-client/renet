//! `CPrng` (`game/prng.{h,cpp}`): PCG-XSH-RR with 64-bit state and 32-bit output.

const NAME: &str = "pcg-xsh-rr";

/// `CPrng`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Prng {
    description: String,
    seeded: bool,
    state: u64,
    increment: u64,
}

impl Prng {
    /// `CPrng()`: an unseeded instance.
    pub fn new() -> Prng {
        Prng::default()
    }

    /// `Description()`: the generator name including the current seed.
    pub fn description(&self) -> &str {
        if !self.seeded {
            return "pcg-xsh-rr:unseeded";
        }
        &self.description
    }

    /// `Seed(uint64_t aSeed[2])`.
    pub fn seed(&mut self, seed: [u64; 2]) {
        self.seeded = true;
        self.description = format!(
            "{}:{:08x}{:08x}:{:08x}{:08x}",
            NAME,
            (seed[0] >> 32) as u32,
            seed[0] as u32,
            (seed[1] >> 32) as u32,
            seed[1] as u32
        );
        self.increment = (seed[1] << 1) | 1;
        self.state = seed[0].wrapping_add(self.increment);
        self.random_bits();
    }

    /// `RandomBits()`: 32 random bits. Panics when unseeded (`dbg_assert`).
    pub fn random_bits(&mut self) -> u32 {
        assert!(
            self.seeded,
            "prng needs to be seeded before it can generate random numbers"
        );
        let mut x = self.state;
        let count = (x >> 59) as u32;
        const MULTIPLIER: u64 = 6364136223846793005;
        self.state = x.wrapping_mul(MULTIPLIER).wrapping_add(self.increment);
        x ^= x >> 18;
        ((x >> 27) as u32).rotate_right(count)
    }
}
