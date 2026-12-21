//! The pieces of `base/math.h`, `base/vmath.h`, `base/str.cpp` and
//! `base/time.cpp` the UI needs, with the original's evaluation order.
//!
//! Strings handled here are C strings in byte buffers: everything from the
//! first NUL on is ignored, and reading past the end of a slice reads a NUL.

use renet_shared::str::utf8_decode;
use renet_graphics::Vec2;

/// `round_truncate`: NaN and floats outside the `int` range give `INT_MIN`.
pub(crate) fn round_truncate(f: f32) -> i32 {
    const IMIN: f32 = i32::MIN as f32;
    if (IMIN..-IMIN).contains(&f) {
        f as i32
    } else {
        i32::MIN
    }
}

/// `round_to_int`: rounds half away from zero.
pub fn round_to_int(f: f32) -> i32 {
    if f > 0.0 {
        round_truncate(f + 0.5)
    } else {
        round_truncate(f - 0.5)
    }
}

/// `absolute` for floats (`a < 0 ? -a : a`, so `-0.0` stays `-0.0`).
pub(crate) fn absolute(a: f32) -> f32 {
    if a < 0.0 { -a } else { a }
}

/// `std::clamp` on floats (`v < lo ? lo : hi < v ? hi : v`).
pub(crate) fn clampf(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if hi < v {
        hi
    } else {
        v
    }
}

/// `std::max` on floats (`a < b ? b : a`).
pub(crate) fn maxf(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}

/// `std::min` on floats (`b < a ? b : a`).
pub(crate) fn minf(a: f32, b: f32) -> f32 {
    if b < a { b } else { a }
}

/// `vec2 * vec2` (component-wise).
pub(crate) fn vmul(a: Vec2, b: Vec2) -> Vec2 {
    Vec2::new(a.x * b.x, a.y * b.y)
}

/// `dot`.
pub(crate) fn dot(a: Vec2, b: Vec2) -> f32 {
    a.x * b.x + a.y * b.y
}

/// `normalize`.
pub(crate) fn normalize(v: Vec2) -> Vec2 {
    let divisor = v.length();
    if divisor == 0.0 {
        return Vec2::new(0.0, 0.0);
    }
    let l = 1.0 / divisor;
    Vec2::new(v.x * l, v.y * l)
}

/// `direction`.
pub(crate) fn direction(angle: f32) -> Vec2 {
    Vec2::new(angle.cos(), angle.sin())
}

// ---- C strings in byte buffers ----

/// The byte at `i`, or NUL past the end.
fn at(s: &[u8], i: usize) -> u8 {
    s.get(i).copied().unwrap_or(0)
}

/// `str_length`.
pub(crate) fn c_len(s: &[u8]) -> usize {
    renet_shared::str::c_len(s)
}

/// The C string in `s` as `&str` (UTF-8 is expected; an invalid tail is cut
/// at its first invalid byte, which only happens for buffers edited from
/// outside with broken UTF-8).
pub(crate) fn c_str(s: &[u8]) -> &str {
    let s = &s[..c_len(s)];
    match std::str::from_utf8(s) {
        Ok(v) => v,
        Err(e) => std::str::from_utf8(&s[..e.valid_up_to()]).unwrap_or_default(),
    }
}

/// `str_utf8_isstart`.
fn utf8_isstart(c: u8) -> bool {
    (c & 0xC0) != 0x80
}

/// `str_utf8_rewind`.
pub fn utf8_rewind(s: &[u8], mut cursor: usize) -> usize {
    while cursor > 0 {
        cursor -= 1;
        if utf8_isstart(at(s, cursor)) {
            break;
        }
    }
    cursor
}

/// `str_utf8_forward`.
pub fn utf8_forward(s: &[u8], cursor: usize) -> usize {
    let mut pos = cursor;
    if utf8_decode(s, &mut pos) == 0 {
        return cursor;
    }
    pos
}

/// `str_utf8_stats`: `(size, count)` of the longest prefix of at most
/// `max_size - 1` bytes and `max_count` code points.
pub fn utf8_stats(s: &[u8], max_size: usize, max_count: usize) -> (usize, usize) {
    let mut cursor = 0;
    let mut size = 0;
    let mut count = 0;
    while size < max_size && count < max_count {
        if utf8_decode(s, &mut cursor) == 0 {
            break;
        }
        if cursor >= max_size {
            break;
        }
        size = cursor;
        count += 1;
    }
    (size, count)
}

/// `str_utf8_offset_bytes_to_chars`.
pub fn utf8_offset_bytes_to_chars(s: &[u8], byte_offset: usize) -> usize {
    let mut char_offset = 0;
    let mut current = 0;
    while current < byte_offset {
        let prev = current;
        current = utf8_forward(s, current);
        if current == prev {
            break;
        }
        char_offset += 1;
    }
    char_offset
}

/// `str_utf8_offset_chars_to_bytes`.
pub fn utf8_offset_chars_to_bytes(s: &[u8], char_offset: usize) -> usize {
    let mut byte_offset = 0;
    for _ in 0..char_offset {
        let prev = byte_offset;
        byte_offset = utf8_forward(s, byte_offset);
        if byte_offset == prev {
            break;
        }
    }
    byte_offset
}

/// `strtoll(s, nullptr, base)` for base 10 or 16 (glibc: leading
/// whitespace, sign, `0x` prefix for base 16, saturation on overflow).
pub(crate) fn strtoll(s: &[u8], base: u32) -> i64 {
    let mut i = 0;
    while matches!(at(s, i), b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C) {
        i += 1;
    }
    let mut negative = false;
    match at(s, i) {
        b'-' => {
            negative = true;
            i += 1;
        }
        b'+' => i += 1,
        _ => {}
    }
    if base == 16
        && at(s, i) == b'0'
        && matches!(at(s, i + 1), b'x' | b'X')
        && (at(s, i + 2) as char).is_ascii_hexdigit()
    {
        i += 2;
    }
    let mut value: u64 = 0;
    let mut overflow = false;
    while let Some(d) = (at(s, i) as char).to_digit(base) {
        match value
            .checked_mul(base as u64)
            .and_then(|v| v.checked_add(d as u64))
        {
            Some(v) => value = v,
            None => overflow = true,
        }
        i += 1;
    }
    if negative {
        if overflow || value > i64::MIN.unsigned_abs() {
            i64::MIN
        } else {
            (value as i64).wrapping_neg()
        }
    } else if overflow || value > i64::MAX as u64 {
        i64::MAX
    } else {
        value as i64
    }
}

/// `strtod(s, nullptr)` for decimal input (sign, digits, fraction, exponent,
/// `inf`/`infinity`/`nan`); hexadecimal floats are not recognized.
pub(crate) fn strtod(s: &[u8]) -> f64 {
    let s = &s[..c_len(s)];
    let mut i = 0;
    while i < s.len() && matches!(s[i], b' ' | b'\t' | b'\n' | b'\r' | 0x0B | 0x0C) {
        i += 1;
    }
    let start = i;
    if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
        i += 1;
    }
    let rest = s[i..].to_ascii_lowercase();
    if rest.starts_with(b"infinity") || rest.starts_with(b"inf") {
        return if s[start] == b'-' {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    if rest.starts_with(b"nan") {
        return f64::NAN;
    }
    if rest.starts_with(b"0x")
        && rest.get(2).is_some_and(|c| {
            c.is_ascii_hexdigit() || (*c == b'.' && rest.get(3).is_some_and(u8::is_ascii_hexdigit))
        })
    {
        let v = hex_float(&rest[2..]);
        return if s[start] == b'-' { -v } else { v };
    }
    let digits_start = i;
    while i < s.len() && s[i].is_ascii_digit() {
        i += 1;
    }
    let mut mantissa_digits = i - digits_start;
    if i < s.len() && s[i] == b'.' {
        let frac = i + 1;
        let mut j = frac;
        while j < s.len() && s[j].is_ascii_digit() {
            j += 1;
        }
        mantissa_digits += j - frac;
        i = j;
    }
    if mantissa_digits == 0 {
        return 0.0;
    }
    if i < s.len() && (s[i] == b'e' || s[i] == b'E') {
        let mut j = i + 1;
        if j < s.len() && (s[j] == b'+' || s[j] == b'-') {
            j += 1;
        }
        let exp = j;
        while j < s.len() && s[j].is_ascii_digit() {
            j += 1;
        }
        if j > exp {
            i = j;
        }
    }
    std::str::from_utf8(&s[start..i])
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.0)
}

/// The hexadecimal float after `0x` (`strtod`): digits, fraction, `p`
/// binary exponent. The mantissa is accumulated exactly up to 64 bits.
fn hex_float(s: &[u8]) -> f64 {
    let mut i = 0;
    let mut mantissa: u64 = 0;
    let mut exp: i64 = 0;
    let digit = |d: u64, frac: bool, mantissa: &mut u64, exp: &mut i64| {
        if *mantissa >> 60 == 0 {
            *mantissa = *mantissa * 16 + d;
            if frac {
                *exp -= 4;
            }
        } else if !frac {
            *exp += 4;
        }
    };
    while i < s.len() && s[i].is_ascii_hexdigit() {
        digit(
            (s[i] as char).to_digit(16).unwrap_or(0) as u64,
            false,
            &mut mantissa,
            &mut exp,
        );
        i += 1;
    }
    if i < s.len() && s[i] == b'.' {
        i += 1;
        while i < s.len() && s[i].is_ascii_hexdigit() {
            digit(
                (s[i] as char).to_digit(16).unwrap_or(0) as u64,
                true,
                &mut mantissa,
                &mut exp,
            );
            i += 1;
        }
    }
    if i < s.len() && s[i] == b'p' {
        let mut j = i + 1;
        let mut negative = false;
        if j < s.len() && (s[j] == b'+' || s[j] == b'-') {
            negative = s[j] == b'-';
            j += 1;
        }
        let start = j;
        let mut e: i64 = 0;
        while j < s.len() && s[j].is_ascii_digit() {
            e = (e * 10 + (s[j] - b'0') as i64).min(100_000);
            j += 1;
        }
        if j > start {
            exp += if negative { -e } else { e };
        }
    }
    mantissa as f64 * 2f64.powi(exp.clamp(-2000, 2000) as i32)
}

/// `str_time(Centisecs, ETimeFormat::HOURS, ...)`.
pub(crate) fn str_time_hours(mut centisecs: i64) -> String {
    const SEC: i64 = 100;
    const MIN: i64 = 60 * SEC;
    const HOUR: i64 = 60 * MIN;
    if centisecs < 0 {
        centisecs = 0;
    }
    if centisecs >= HOUR {
        format!(
            "{:02}:{:02}:{:02}",
            centisecs / HOUR,
            (centisecs % HOUR) / MIN,
            (centisecs % MIN) / SEC
        )
    } else {
        format!("{:02}:{:02}", centisecs / MIN, (centisecs % MIN) / SEC)
    }
}

/// `str_copy` / `str_format` into a buffer of `size` bytes: at most
/// `size - 1` bytes, cut back to a whole UTF-8 sequence.
pub fn truncate_c(s: &str, size: usize) -> &str {
    if s.len() < size {
        return s;
    }
    let mut end = size.saturating_sub(1);
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strtoll_like_glibc() {
        assert_eq!(strtoll(b"  -12x", 10), -12);
        assert_eq!(strtoll(b"0x1F", 16), 31);
        assert_eq!(strtoll(b"0xg", 16), 0);
        assert_eq!(strtoll(b"99999999999999999999", 10), i64::MAX);
        assert_eq!(strtoll(b"-99999999999999999999", 10), i64::MIN);
        assert_eq!(strtoll(b"", 10), 0);
    }

    #[test]
    fn utf8_helpers() {
        let s = "aä€😀".as_bytes();
        assert_eq!(utf8_forward(s, 1), 3);
        assert_eq!(utf8_rewind(s, 3), 1);
        assert_eq!(utf8_stats(s, 64, 64), (10, 4));
        assert_eq!(utf8_stats(s, 4, 64), (3, 2));
        assert_eq!(utf8_offset_bytes_to_chars(s, 6), 3);
        assert_eq!(utf8_offset_chars_to_bytes(s, 3), 6);
        assert_eq!(str_time_hours(366_000), "01:01:00");
        assert_eq!(strtod(b" 1.5e2x"), 150.0);
    }
}
