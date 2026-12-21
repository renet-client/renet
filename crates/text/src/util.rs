//! Small helpers with the exact semantics of the C/C++ constructs the
//! original uses (`std::max`/`std::clamp` on floats, `round_to_int`,
//! float-to-integer casts as x86-64 performs them, `str_*` truncation).

/// `std::max(a, b)`: `a < b ? b : a` (keeps `a` when unordered).
pub(crate) fn std_max(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}

/// `std::clamp(v, lo, hi)`: `v < lo ? lo : hi < v ? hi : v`.
pub(crate) fn std_clamp(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if hi < v {
        hi
    } else {
        v
    }
}

/// `round_truncate`: `INT_MIN` for NaN and values outside the `int` range.
pub(crate) fn round_truncate(f: f32) -> i32 {
    const IMIN: f32 = i32::MIN as f32;
    if (IMIN..-IMIN).contains(&f) {
        f as i32
    } else {
        i32::MIN
    }
}

/// `round_to_int`: rounds half away from zero.
pub(crate) fn round_to_int(f: f32) -> i32 {
    if f > 0.0 {
        round_truncate(f + 0.5)
    } else {
        round_truncate(f - 0.5)
    }
}

/// `(int)f` as x86-64 evaluates it (`cvttss2si`): truncation, and
/// `INT_MIN` for NaN and values outside the `int` range (UB in C++).
pub(crate) fn float_to_int_c(f: f32) -> i32 {
    round_truncate(f)
}

/// `(unsigned char)f` as x86-64 evaluates it: through a 32-bit integer
/// conversion, keeping the low byte (out-of-range values are UB in C++).
pub(crate) fn float_to_u8_c(f: f32) -> u8 {
    float_to_int_c(f) as u8
}

/// The C string in `s`: the bytes before the first NUL.
pub(crate) fn c_str(s: &[u8]) -> &[u8] {
    &s[..renet_shared::str::c_len(s)]
}

/// `str_utf8_isstart`.
fn utf8_is_start(c: u8) -> bool {
    (c & 0xC0) != 0x80
}

/// `str_utf8_rewind`: the offset of the character before `cursor`.
pub(crate) fn utf8_rewind(s: &[u8], mut cursor: i32) -> i32 {
    while cursor > 0 {
        cursor -= 1;
        if utf8_is_start(s.get(cursor as usize).copied().unwrap_or(0)) {
            break;
        }
    }
    cursor
}

/// `str_utf8_fix_truncation` on a byte prefix of valid UTF-8: drops an
/// incomplete last character.
fn fix_truncation(s: &[u8]) -> usize {
    let len = s.len();
    if len == 0 {
        return 0;
    }
    let last = utf8_rewind(s, len as i32) as usize;
    let mut pos = last;
    if renet_shared::str::utf8_decode(s, &mut pos) == -1 {
        last
    } else {
        len
    }
}

/// `str_copy`/`str_format` into a `char[size]`: at most `size - 1` bytes,
/// without a truncated last character.
pub(crate) fn c_truncate(s: String, size: usize) -> String {
    let bytes = s.as_bytes();
    if bytes.len() < size {
        return s;
    }
    let cut = fix_truncation(&bytes[..size - 1]);
    String::from_utf8_lossy(&bytes[..cut]).into_owned()
}

/// `str_append` into a `char[size]` holding `dst` (byte strings).
pub(crate) fn c_append(dst: &mut Vec<u8>, src: &[u8], size: usize) {
    let src = c_str(src);
    let room = (size - 1).saturating_sub(dst.len());
    dst.extend_from_slice(&src[..src.len().min(room)]);
    let keep = fix_truncation(dst);
    dst.truncate(keep);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn casts_like_x86() {
        assert_eq!(float_to_u8_c(300.0), 44);
        assert_eq!(float_to_u8_c(-1.5), 255);
        assert_eq!(float_to_u8_c(f32::NAN), 0);
        assert_eq!(float_to_int_c(f32::INFINITY), i32::MIN);
        assert_eq!(round_to_int(-2.5), -3);
        assert_eq!(round_to_int(2.5), 3);
    }

    #[test]
    fn truncation_keeps_whole_characters() {
        assert_eq!(c_truncate("abcd".into(), 4), "abc");
        assert_eq!(c_truncate("ab\u{e4}".into(), 4), "ab");
        assert_eq!(c_truncate("ab\u{e4}".into(), 5), "ab\u{e4}");
        assert_eq!(c_truncate("abc\u{e4}".into(), 5), "abc");
        let mut v = b"ab".to_vec();
        c_append(&mut v, "\u{e4}\u{e4}".as_bytes(), 5);
        assert_eq!(v, "ab\u{e4}".as_bytes());
        assert_eq!(utf8_rewind("a\u{e4}".as_bytes(), 3), 1);
    }
}
