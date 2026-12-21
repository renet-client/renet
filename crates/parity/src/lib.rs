//! FFI declarations for the original C++ (see `cpp/shim.cpp`) and a small
//! deterministic RNG for generating differential-test corpora.

use std::os::raw::{c_char, c_int, c_void};

// Shim declarations for `cpp/shared_codec.cpp`. Other modules declare their
// own shims inside their test files to keep this file conflict-free.
unsafe extern "C" {
    pub fn cpp_huffman_compress(i: *const c_void, is: c_int, o: *mut c_void, os: c_int) -> c_int;
    pub fn cpp_huffman_decompress(i: *const c_void, is: c_int, o: *mut c_void, os: c_int) -> c_int;
    pub fn cpp_varint_pack(dst: *mut u8, v: c_int, size: c_int) -> c_int;
    pub fn cpp_varint_unpack(src: *const u8, size: c_int, out: *mut c_int) -> c_int;
    pub fn cpp_pack_mixed(
        ints: *const c_int,
        n: c_int,
        s: *const c_char,
        limit: c_int,
        trunc: c_int,
        out: *mut u8,
    ) -> c_int;
    pub fn cpp_unpack_int_string(
        d: *const u8,
        size: c_int,
        sanitize: c_int,
        oi: *mut c_int,
        os: *mut c_char,
        oss: c_int,
    ) -> c_int;
}

/// xorshift64*, deterministic so failures reproduce.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E3779B97F4A7C15) | 1)
    }
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545F4914F6CDD1D)
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next_u64() % n
    }
    pub fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| self.next_u64() as u8).collect()
    }
}
