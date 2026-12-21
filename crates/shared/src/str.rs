//! Port of `src/base/str.cpp` (C-string, UTF-8, sanitising, and truncation helpers).

/// Length up to the first NUL byte, like `str_length`.
pub fn c_len(s: &[u8]) -> usize {
    s.iter().position(|&b| b == 0).unwrap_or(s.len())
}

/// The bytes up to the first NUL.
pub fn c_bytes(s: &[u8]) -> &[u8] {
    &s[..c_len(s)]
}

/// C `isspace` in the "C" locale (used by `strtol`/`strtod`).
pub fn c_isspace(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r')
}

/// `str_utf8_decode`: WHATWG UTF-8 decoder. Advances `pos` and returns the
/// code point, `0` at the end of the string, or `-1` on an invalid sequence.
/// Reading past the end of `s` behaves as reading a NUL terminator.
pub fn utf8_decode(s: &[u8], pos: &mut usize) -> i32 {
    let mut lower: u8 = 0x80;
    let mut upper: u8 = 0xBF;
    let mut code_point: i32 = 0;
    let mut seen = 0;
    let mut needed = 0;
    loop {
        let byte = s.get(*pos).copied().unwrap_or(0);
        *pos += 1;
        if needed == 0 {
            match byte {
                0x00..=0x7F => return byte as i32,
                0xC2..=0xDF => {
                    needed = 1;
                    code_point = byte as i32 - 0xC0;
                }
                0xE0..=0xEF => {
                    if byte == 0xE0 {
                        lower = 0xA0;
                    }
                    if byte == 0xED {
                        upper = 0x9F;
                    }
                    needed = 2;
                    code_point = byte as i32 - 0xE0;
                }
                0xF0..=0xF4 => {
                    if byte == 0xF0 {
                        lower = 0x90;
                    }
                    if byte == 0xF4 {
                        upper = 0x8F;
                    }
                    needed = 3;
                    code_point = byte as i32 - 0xF0;
                }
                _ => return -1,
            }
            code_point <<= 6 * needed;
            continue;
        }
        if !(lower <= byte && byte <= upper) {
            *pos -= 1;
            return -1;
        }
        lower = 0x80;
        upper = 0xBF;
        seen += 1;
        code_point += ((byte as i32) - 0x80) << (6 * (needed - seen));
        if seen != needed {
            continue;
        }
        return code_point;
    }
}

/// `str_utf8_encode`: writes the encoding of `chr` into `out` and returns
/// the number of bytes (0 when `chr` is above U+10FFFF).
pub fn utf8_encode(out: &mut [u8; 4], chr: i32) -> usize {
    if chr <= 0x7F {
        out[0] = chr as u8;
        1
    } else if chr <= 0x7FF {
        out[0] = 0xC0 | ((chr >> 6) & 0x1F) as u8;
        out[1] = 0x80 | (chr & 0x3F) as u8;
        2
    } else if chr <= 0xFFFF {
        out[0] = 0xE0 | ((chr >> 12) & 0x0F) as u8;
        out[1] = 0x80 | ((chr >> 6) & 0x3F) as u8;
        out[2] = 0x80 | (chr & 0x3F) as u8;
        3
    } else if chr <= 0x10FFFF {
        out[0] = 0xF0 | ((chr >> 18) & 0x07) as u8;
        out[1] = 0x80 | ((chr >> 12) & 0x3F) as u8;
        out[2] = 0x80 | ((chr >> 6) & 0x3F) as u8;
        out[3] = 0x80 | (chr & 0x3F) as u8;
        4
    } else {
        0
    }
}

/// `str_utf8_check`.
pub fn utf8_check(s: &[u8]) -> bool {
    let mut pos = 0;
    loop {
        match utf8_decode(s, &mut pos) {
            0 => return true,
            -1 => return false,
            _ => {}
        }
    }
}

/// `str_sanitize_cc`: control characters become spaces.
pub fn sanitize_cc(s: &mut [u8]) {
    for b in s.iter_mut().take_while(|b| **b != 0) {
        if *b < 32 {
            *b = b' ';
        }
    }
}

/// `str_sanitize`: control characters except `\r`, `\n`, `\t` become spaces.
pub fn sanitize(s: &mut [u8]) {
    for b in s.iter_mut().take_while(|b| **b != 0) {
        if *b < 32 && *b != b'\r' && *b != b'\n' && *b != b'\t' {
            *b = b' ';
        }
    }
}

/// `str_utf8_isspace`.
pub fn utf8_isspace(code: i32) -> bool {
    code <= 0x0020
        || code == 0x0085
        || code == 0x00A0
        || code == 0x034F
        || code == 0x115F
        || code == 0x1160
        || code == 0x1680
        || code == 0x180E
        || (0x2000..=0x200F).contains(&code)
        || (0x2028..=0x202F).contains(&code)
        || (0x205F..=0x2064).contains(&code)
        || (0x206A..=0x206F).contains(&code)
        || code == 0x2800
        || code == 0x3000
        || code == 0x3164
        || (0xFE00..=0xFE0F).contains(&code)
        || code == 0xFEFF
        || code == 0xFFA0
        || (0xFFF9..=0xFFFC).contains(&code)
}

/// `str_utf8_skip_whitespaces`: returns the byte offset of the first
/// non-whitespace code point.
pub fn utf8_skip_whitespaces(s: &[u8]) -> usize {
    let mut pos = 0;
    while pos < s.len() && s[pos] != 0 {
        let old = pos;
        let code = utf8_decode(s, &mut pos);
        if !utf8_isspace(code) {
            return old;
        }
    }
    pos
}

fn utf8_truncation_len(buf: &[u8]) -> usize {
    let len = buf.len();
    if len > 0 {
        let mut cursor = len;
        while cursor > 0 {
            cursor -= 1;
            if buf[cursor] & 0xC0 != 0x80 {
                break;
            }
        }
        let mut pos = cursor;
        if utf8_decode(buf, &mut pos) == -1 {
            return cursor;
        }
    }
    len
}

/// `str_utf8_fix_truncation`: drops a trailing incomplete UTF-8 sequence and
/// returns the new length.
pub fn utf8_fix_truncation(buf: &mut Vec<u8>) -> usize {
    let new_len = utf8_truncation_len(buf);
    buf.truncate(new_len);
    new_len
}

/// `str_copy(dst, src, dst_size)`: at most `dst_size - 1` bytes, then the
/// truncation fix. Returns the copied bytes (without NUL).
pub fn copy_trunc(src: &[u8], dst_size: usize) -> Vec<u8> {
    let src = c_bytes(src);
    let mut out = src[..src.len().min(dst_size.saturating_sub(1))].to_vec();
    utf8_fix_truncation(&mut out);
    out
}

/// Same as [`copy_trunc`] for `&str` input/output. The result stays valid
/// UTF-8 because the truncation fix removes any cut sequence.
pub fn copy_trunc_str(src: &str, dst_size: usize) -> String {
    String::from_utf8_lossy(&copy_trunc(src.as_bytes(), dst_size)).into_owned()
}

/// `str_copy(dst, src, sizeof(dst))` into a fixed zeroed buffer: at most
/// `N - 1` bytes, with any truncated trailing UTF-8 sequence zeroed out.
pub fn copy_trunc_into<const N: usize>(dst: &mut [u8; N], src: &[u8]) {
    let src = c_bytes(src);
    let raw_len = src.len().min(N.saturating_sub(1));
    *dst = [0; N];
    dst[..raw_len].copy_from_slice(&src[..raw_len]);
    let len = utf8_truncation_len(&dst[..raw_len]);
    dst[len..].fill(0);
}

/// `str_truncate(dst, dst_size, src, truncation_len)`.
pub fn str_truncate(src: &[u8], dst_size: usize, truncation_len: usize) -> Vec<u8> {
    let size = if truncation_len < dst_size {
        truncation_len + 1
    } else {
        dst_size
    };
    copy_trunc(src, size)
}

/// `str_comp_nocase` (`strcasecmp`, ASCII folding to lower case).
pub fn comp_nocase(a: &[u8], b: &[u8]) -> std::cmp::Ordering {
    let a = c_bytes(a);
    let b = c_bytes(b);
    let mut i = 0;
    loop {
        let ca = a.get(i).copied().unwrap_or(0).to_ascii_lowercase();
        let cb = b.get(i).copied().unwrap_or(0).to_ascii_lowercase();
        if ca != cb || ca == 0 {
            return ca.cmp(&cb);
        }
        i += 1;
    }
}

/// `str_find_nocase`: byte offset of `needle` in `haystack` (ASCII case
/// folding), `None` if absent.
pub fn find_nocase(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    let h = c_bytes(haystack);
    let n = c_bytes(needle);
    (0..h.len()).find(|&start| {
        let mut a = start;
        let mut b = 0;
        while a < h.len() && b < n.len() && h[a].eq_ignore_ascii_case(&n[b]) {
            a += 1;
            b += 1;
        }
        b == n.len()
    })
}

/// glibc `strtol(str, &end, 10)` with LP64 `long`: returns the saturated
/// value and the end index (0 when no digits were found).
pub fn strtol10(s: &[u8]) -> (i64, usize) {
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
    let start = i;
    let mut acc: u64 = 0;
    let mut overflow = false;
    while i < s.len() && s[i].is_ascii_digit() {
        let d = (s[i] - b'0') as u64;
        match acc.checked_mul(10).and_then(|v| v.checked_add(d)) {
            Some(v) => acc = v,
            None => overflow = true,
        }
        i += 1;
    }
    if i == start {
        return (0, 0);
    }
    let limit = if neg {
        (i64::MAX as u64) + 1
    } else {
        i64::MAX as u64
    };
    if overflow || acc > limit {
        return (if neg { i64::MIN } else { i64::MAX }, i);
    }
    let v = if neg {
        (acc as i64).wrapping_neg()
    } else {
        acc as i64
    };
    (v, i)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_matches_std_validity() {
        let cases: &[&[u8]] = &[
            b"abc",
            "привет".as_bytes(),
            b"\xff",
            b"\xed\xa0\x80",
            b"\xf4\x90\x80\x80",
            b"\xc0\x80",
        ];
        for c in cases {
            assert_eq!(utf8_check(c), std::str::from_utf8(c).is_ok(), "{c:?}");
        }
    }

    #[test]
    fn copy_trunc_handles_utf8() {
        let mut f = [0u8; 4];
        copy_trunc_into(&mut f, "aä".as_bytes());
        assert_eq!(&f, b"a\xc3\xa4\0");
        copy_trunc_into(&mut f, "abä".as_bytes());
        assert_eq!(&f, b"ab\0\0");
        assert_eq!(copy_trunc_str("abä", 4), "ab");
    }
}
