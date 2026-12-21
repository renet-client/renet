//! The C string helpers from `src/base/str.cpp` that the console relies on,
//! with the exact libc semantics of the upstream build (glibc, LP64 `long`).
//!
//! Everything works on byte slices and stops at the first NUL or at the end
//! of the slice, whichever comes first.

pub use renet_shared::str::{
    c_bytes, comp_nocase, copy_trunc, copy_trunc_str, find_nocase, strtol10, utf8_fix_truncation,
};

/// `str_isspace`: only space, `\n`, `\r` and `\t`.
pub fn is_space(c: u8) -> bool {
    c == b' ' || c == b'\n' || c == b'\r' || c == b'\t'
}

/// C `isspace` in the "C" locale (used by `strtol`/`strtod`).
fn c_isspace(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

/// `str_skip_whitespaces`: index of the first byte that is not `str_isspace`.
pub fn skip_whitespaces(s: &[u8], mut i: usize) -> usize {
    while i < s.len() && s[i] != 0 && is_space(s[i]) {
        i += 1;
    }
    i
}

/// `str_skip_to_whitespace`: index of the first `str_isspace` byte or the end.
pub fn skip_to_whitespace(s: &[u8], mut i: usize) -> usize {
    while i < s.len() && s[i] != 0 && !is_space(s[i]) {
        i += 1;
    }
    i
}

/// `str_isallnum` (true for the empty string).
pub fn is_all_num(s: &[u8]) -> bool {
    c_bytes(s).iter().all(|c| c.is_ascii_digit())
}

/// `str_isallnum_hex` (true for the empty string).
pub fn is_all_num_hex(s: &[u8]) -> bool {
    c_bytes(s).iter().all(|c| c.is_ascii_hexdigit())
}

/// `str_comp` (`strcmp`) as an ordering.
pub fn comp(a: &[u8], b: &[u8]) -> std::cmp::Ordering {
    c_bytes(a).cmp(c_bytes(b))
}

/// glibc `strtoul(str, nullptr, base)` for base 10 or 16 with LP64 `unsigned long`.
pub fn strtoul(s: &[u8], base: u32) -> u64 {
    let s = c_bytes(s);
    let mut i = 0;
    while i < s.len() && c_isspace(s[i]) {
        i += 1;
    }
    let mut neg = false;
    if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
        neg = s[i] == b'-';
        i += 1;
    }
    if base == 16
        && i + 1 < s.len()
        && s[i] == b'0'
        && (s[i + 1] | 0x20) == b'x'
        && s.get(i + 2).is_some_and(|c| c.is_ascii_hexdigit())
    {
        i += 2;
    }
    let mut acc: u64 = 0;
    let mut overflow = false;
    while i < s.len() {
        let d = match (s[i] as char).to_digit(base) {
            Some(d) => d as u64,
            None => break,
        };
        match acc.checked_mul(base as u64).and_then(|v| v.checked_add(d)) {
            Some(v) => acc = v,
            None => overflow = true,
        }
        i += 1;
    }
    // `unsigned long` is 32-bit on Windows
    let ulmax = if cfg!(windows) {
        u32::MAX as u64
    } else {
        u64::MAX
    };
    if overflow || acc > ulmax {
        return ulmax;
    }
    let v = if neg { acc.wrapping_neg() } else { acc };
    v & ulmax
}

/// `str_toint(str, &out)`: the whole string must be consumed (an empty
/// string is 0). The `long` result is truncated to `int` like the C++ does.
pub fn str_toint(s: &[u8]) -> Option<i32> {
    let s = c_bytes(s);
    let (v, end) = strtol10(s);
    if end != s.len() {
        return None;
    }
    Some(v as i32)
}

/// `str_toint(str)` / `str_toint_base(str, 10)` without the end check.
pub fn str_toint_loose(s: &[u8]) -> i32 {
    strtol10(s).0 as i32
}

/// `str_tofloat(str, &out)`: `(float)strtod(...)`, whole string consumed.
pub fn str_tofloat(s: &[u8]) -> Option<f32> {
    let s = c_bytes(s);
    let (v, end) = strtod(s);
    if end != s.len() {
        return None;
    }
    Some(v as f32)
}

/// glibc `strtod` in the "C" locale: value and end index (0 = no conversion).
pub fn strtod(s: &[u8]) -> (f64, usize) {
    let s = c_bytes(s);
    let mut i = 0;
    while i < s.len() && c_isspace(s[i]) {
        i += 1;
    }
    let mut neg = false;
    if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
        neg = s[i] == b'-';
        i += 1;
    }
    let sign = |v: f64| if neg { -v } else { v };
    let rest = &s[i..];
    let lower_starts = |w: &[u8]| rest.len() >= w.len() && rest[..w.len()].eq_ignore_ascii_case(w);
    if lower_starts(b"inf") {
        let n = if lower_starts(b"infinity") { 8 } else { 3 };
        return (sign(f64::INFINITY), i + n);
    }
    if lower_starts(b"nan") {
        let mut end = i + 3;
        if s.get(end) == Some(&b'(') {
            let mut j = end + 1;
            while j < s.len() && (s[j].is_ascii_alphanumeric() || s[j] == b'_') {
                j += 1;
            }
            if s.get(j) == Some(&b')') {
                end = j + 1;
            }
        }
        return (sign(f64::NAN), end);
    }
    if rest.len() >= 2 && rest[0] == b'0' && (rest[1] | 0x20) == b'x' {
        if let Some((v, n)) = parse_hex_float(&rest[2..]) {
            return (sign(v), i + 2 + n);
        }
        // "0x" without hex digits parses as "0"
        return (sign(0.0), i + 1);
    }
    // decimal
    let mut j = 0;
    let mut digits = 0;
    while j < rest.len() && rest[j].is_ascii_digit() {
        j += 1;
        digits += 1;
    }
    if j < rest.len() && rest[j] == b'.' {
        j += 1;
        while j < rest.len() && rest[j].is_ascii_digit() {
            j += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return (0.0, 0);
    }
    if j < rest.len() && (rest[j] | 0x20) == b'e' {
        let mut k = j + 1;
        if k < rest.len() && (rest[k] == b'+' || rest[k] == b'-') {
            k += 1;
        }
        if k < rest.len() && rest[k].is_ascii_digit() {
            while k < rest.len() && rest[k].is_ascii_digit() {
                k += 1;
            }
            j = k;
        }
    }
    // Rust's parser is correctly rounded like glibc's; it rejects a lone "."
    // but that case has no digits and was handled above. Huge exponents may
    // not fit Rust's grammar limits, so clamp them textually first.
    let text = std::str::from_utf8(&rest[..j]).unwrap();
    let v = parse_decimal(text);
    (sign(v), i + j)
}

fn parse_decimal(text: &str) -> f64 {
    let (mant, exp) = match text.find(['e', 'E']) {
        Some(p) => (&text[..p], &text[p + 1..]),
        None => (text, ""),
    };
    let exp: i64 = if exp.is_empty() {
        0
    } else {
        let (neg, digits) = match exp.as_bytes()[0] {
            b'-' => (true, &exp[1..]),
            b'+' => (false, &exp[1..]),
            _ => (false, exp),
        };
        let mut e: i64 = 0;
        for c in digits.bytes() {
            e = (e * 10 + (c - b'0') as i64).min(1_000_000_000);
        }
        if neg { -e } else { e }
    };
    // `mant` is non-empty with at least one digit; normalise "5." / ".5".
    let mant = mant.strip_suffix('.').unwrap_or(mant);
    let mant = if mant.starts_with('.') {
        format!("0{mant}")
    } else {
        mant.to_string()
    };
    let e = exp.clamp(-100_000, 100_000);
    format!("{mant}e{e}").parse::<f64>().unwrap_or(0.0)
}

/// Hex mantissa after "0x": `h*[.h*][p[+-]d+]`, at least one hex digit.
/// Returns the correctly rounded value and the number of bytes consumed.
fn parse_hex_float(s: &[u8]) -> Option<(f64, usize)> {
    let mut i = 0;
    let mut mant: u64 = 0;
    let mut sticky = false;
    let mut exp2: i64 = 0;
    let mut any = false;
    let push = |d: u64, frac: bool, mant: &mut u64, sticky: &mut bool, exp2: &mut i64| {
        if *mant >> 60 == 0 {
            *mant = (*mant << 4) | d;
            if frac {
                *exp2 -= 4;
            }
        } else {
            if d != 0 {
                *sticky = true;
            }
            if !frac {
                *exp2 += 4;
            }
        }
    };
    while i < s.len() && s[i].is_ascii_hexdigit() {
        push(
            (s[i] as char).to_digit(16).unwrap() as u64,
            false,
            &mut mant,
            &mut sticky,
            &mut exp2,
        );
        i += 1;
        any = true;
    }
    if i < s.len() && s[i] == b'.' {
        let mut j = i + 1;
        let mut frac_any = false;
        while j < s.len() && s[j].is_ascii_hexdigit() {
            push(
                (s[j] as char).to_digit(16).unwrap() as u64,
                true,
                &mut mant,
                &mut sticky,
                &mut exp2,
            );
            j += 1;
            frac_any = true;
        }
        if any || frac_any {
            i = j;
            any = true;
        }
    }
    if !any {
        return None;
    }
    if i < s.len() && (s[i] | 0x20) == b'p' {
        let mut k = i + 1;
        let mut neg = false;
        if k < s.len() && (s[k] == b'+' || s[k] == b'-') {
            neg = s[k] == b'-';
            k += 1;
        }
        if k < s.len() && s[k].is_ascii_digit() {
            let mut e: i64 = 0;
            while k < s.len() && s[k].is_ascii_digit() {
                e = (e * 10 + (s[k] - b'0') as i64).min(1_000_000_000);
                k += 1;
            }
            exp2 += if neg { -e } else { e };
            i = k;
        }
    }
    Some((compose_binary(mant, sticky, exp2), i))
}

/// `mant * 2^exp2` (plus a sticky "something below") rounded to nearest-even.
fn compose_binary(mant: u64, sticky: bool, exp2: i64) -> f64 {
    if mant == 0 {
        return 0.0;
    }
    let lz = mant.leading_zeros() as i64;
    let m = mant << lz; // top bit at 63
    let e = exp2 - lz + 63; // value = 1.xxx * 2^e
    if e > 1023 {
        return f64::INFINITY;
    }
    // number of mantissa bits we keep (incl. hidden bit)
    let keep: i64 = if e >= -1022 { 53 } else { 53 - (-1022 - e) };
    if keep <= 0 {
        // below half the smallest subnormal, or exactly around it
        if keep == 0 {
            // value in [2^-1075, 2^-1074): rounds to min subnormal if > half
            let above_half = (m << 1) != 0 || sticky;
            return if above_half { f64::from_bits(1) } else { 0.0 };
        }
        return 0.0;
    }
    let shift = 64 - keep;
    let mut q = m >> shift;
    let rem = m & ((1u64 << shift) - 1);
    let half = 1u64 << (shift - 1);
    if rem > half || (rem == half && (sticky || q & 1 == 1)) || (rem == half && sticky) {
        q += 1;
    }
    // q has `keep` bits, maybe overflowed to keep+1
    let mut e = e;
    if q >> keep != 0 {
        q >>= 1;
        e += 1;
        if e > 1023 {
            return f64::INFINITY;
        }
    }
    if e >= -1022 {
        let frac = q & ((1u64 << 52) - 1);
        f64::from_bits((((e + 1023) as u64) << 52) | frac)
    } else {
        // subnormal: q may have become 2^52 (normal min) after rounding
        f64::from_bits(q)
    }
}

/// `str_escape`: escapes `"` and `\` into a buffer of `size` bytes
/// (including the NUL), never splitting an escape.
pub fn escape(src: &[u8], size: usize) -> Vec<u8> {
    let mut out = Vec::new();
    for &c in c_bytes(src) {
        if out.len() + 1 >= size {
            break;
        }
        if c == b'"' || c == b'\\' {
            if out.len() + 2 < size {
                out.push(b'\\');
            } else {
                break;
            }
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toint() {
        assert_eq!(str_toint(b""), Some(0));
        assert_eq!(str_toint(b" 12"), Some(12));
        assert_eq!(str_toint(b"12 "), None);
        assert_eq!(str_toint(b"99999999999"), Some(99999999999i64 as i32));
        assert_eq!(str_toint(b"99999999999999999999"), Some(-1));
    }

    #[test]
    fn tofloat() {
        assert_eq!(str_tofloat(b"1.5"), Some(1.5));
        assert_eq!(str_tofloat(b"0x1p4"), Some(16.0));
        assert_eq!(str_tofloat(b"0x.8"), Some(0.5));
        assert_eq!(str_tofloat(b"5."), Some(5.0));
        assert_eq!(str_tofloat(b"1e"), None);
        assert!(str_tofloat(b"nan").unwrap().is_nan());
    }
}
