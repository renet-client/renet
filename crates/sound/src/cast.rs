//! Float to integer conversions with the results the original produces on
//! x86-64 (`cvttss2si`/`cvttsd2si`): out-of-range values and NaN become the
//! "integer indefinite" value instead of saturating like Rust's `as`.
#![allow(clippy::manual_range_contains)] // the explicit comparisons are the point

/// `(int)f` for an `f32`.
#[inline]
pub(crate) fn f32_to_i32(f: f32) -> i32 {
    if f >= -2_147_483_648.0 && f < 2_147_483_648.0 {
        f as i32
    } else {
        i32::MIN
    }
}

/// `(int)d` for an `f64`.
#[inline]
pub(crate) fn f64_to_i32(d: f64) -> i32 {
    if d > -2_147_483_649.0 && d < 2_147_483_648.0 {
        d as i32
    } else {
        i32::MIN
    }
}

#[inline]
fn f32_to_i64(f: f32) -> i64 {
    if f >= -9_223_372_036_854_775_808.0 && f < 9_223_372_036_854_775_808.0 {
        f as i64
    } else {
        i64::MIN
    }
}

/// `(uint64_t)f` for an `f32`, as GCC and Clang lower it on x86-64
/// (negative values wrap around instead of becoming 0).
#[inline]
pub(crate) fn f32_to_u64(f: f32) -> u64 {
    const TWO63: f32 = 9_223_372_036_854_775_808.0;
    if f >= TWO63 {
        (f32_to_i64(f - TWO63) as u64) ^ (1 << 63)
    } else {
        f32_to_i64(f) as u64
    }
}

/// `round_truncate` from base/math.h.
#[inline]
pub(crate) fn round_truncate(f: f32) -> i32 {
    const IMIN: f32 = i32::MIN as f32;
    if f >= IMIN && f < -IMIN {
        f as i32
    } else {
        i32::MIN
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indefinite() {
        assert_eq!(f32_to_i32(f32::NAN), i32::MIN);
        assert_eq!(f32_to_i32(3e9), i32::MIN);
        assert_eq!(f32_to_i32(-3.9), -3);
        assert_eq!(f32_to_u64(-5.0), (-5i64) as u64);
        assert_eq!(f32_to_u64(1e19), 1e19f32 as u64);
        assert_eq!(f64_to_i32(-2_147_483_648.9), i32::MIN);
    }
}
