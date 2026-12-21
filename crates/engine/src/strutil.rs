//! The `base/str.cpp` helpers the engine services need and that the other
//! crates do not export yet. They work on NUL-terminated byte semantics: the
//! first NUL (or the end of the slice) ends the string.

pub use renet_shared::str::{
    c_len, comp_nocase, copy_trunc, copy_trunc_str, find_nocase, utf8_check, utf8_decode,
    utf8_encode, utf8_isspace,
};

use crate::tolower_data::UPPER_TO_LOWER;

/// The bytes before the first NUL.
pub fn cstr(s: &[u8]) -> &[u8] {
    &s[..c_len(s)]
}

/// `str_utf8_tolower_codepoint`.
pub fn utf8_tolower_codepoint(code: i32) -> i32 {
    match UPPER_TO_LOWER.binary_search_by_key(&code, |&(upper, _)| upper) {
        Ok(i) => UPPER_TO_LOWER[i].1,
        Err(_) => code,
    }
}

/// `str_utf8_find_nocase`: byte offset of the match in `haystack`.
pub fn utf8_find_nocase(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    let haystack = cstr(haystack);
    let needle = cstr(needle);
    let mut start = 0;
    while start < haystack.len() {
        let mut a = start;
        let mut b = 0;
        let mut a_next = a;
        let mut b_next = b;
        while a < haystack.len()
            && b < needle.len()
            && utf8_tolower_codepoint(utf8_decode(haystack, &mut a_next))
                == utf8_tolower_codepoint(utf8_decode(needle, &mut b_next))
        {
            a = a_next;
            b = b_next;
        }
        if b >= needle.len() {
            return Some(start);
        }
        utf8_decode(haystack, &mut start);
    }
    None
}

/// `str_utf8_trim_right`: the length without trailing Unicode whitespace.
pub fn utf8_trim_right(s: &[u8]) -> usize {
    let s = cstr(s);
    let mut pos = 0;
    let mut end = None;
    while pos < s.len() {
        let old = pos;
        let code = utf8_decode(s, &mut pos);
        if !utf8_isspace(code) {
            end = None;
        } else if end.is_none() {
            end = Some(old);
        }
    }
    end.unwrap_or(s.len()).min(s.len())
}

/// `str_utf8_skip_whitespaces`: offset of the first non-whitespace code point.
pub fn utf8_skip_whitespaces(s: &[u8]) -> usize {
    renet_shared::str::utf8_skip_whitespaces(cstr(s)).min(c_len(s))
}

/// `str_clean_whitespaces`: strips leading/trailing spaces and collapses runs
/// of spaces (only `' '`) into one.
pub fn clean_whitespaces(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut read = 0;
    while read < bytes.len() && bytes[read] == b' ' {
        read += 1;
    }
    loop {
        let mut found = false;
        while read < bytes.len() && bytes[read] == b' ' {
            read += 1;
            found = true;
        }
        if read < bytes.len() && bytes[read] != 0 {
            if found {
                out.push(b' ');
            }
            out.push(bytes[read]);
            read += 1;
        } else {
            break;
        }
    }
    // Only ASCII spaces were removed, so the result is still UTF-8.
    String::from_utf8(out).unwrap_or_default()
}

/// `str_quickhash` (djb2 over `char`, which is signed on the platforms DDNet
/// ships for x86; bytes >= 0x80 are added as negative values).
pub fn quickhash(s: &[u8]) -> u32 {
    let mut hash: u32 = 5381;
    for &b in cstr(s) {
        let c = if cfg!(any(target_arch = "aarch64", target_arch = "arm"))
            && !cfg!(target_vendor = "apple")
        {
            b as u32
        } else {
            b as i8 as i32 as u32
        };
        hash = (hash << 5).wrapping_add(hash).wrapping_add(c);
    }
    hash
}

/// `str_has_cc`.
pub fn has_cc(s: &[u8]) -> bool {
    cstr(s).iter().any(|&b| b < 32)
}

/// `str_comp_nocase_num` (ASCII, `strncasecmp`).
pub fn comp_nocase_num(a: &[u8], b: &[u8], num: usize) -> i32 {
    for i in 0..num {
        let ca = a.get(i).copied().unwrap_or(0).to_ascii_lowercase();
        let cb = b.get(i).copied().unwrap_or(0).to_ascii_lowercase();
        if ca != cb || ca == 0 {
            return ca as i32 - cb as i32;
        }
    }
    0
}

/// `str_startswith_nocase`: the rest after the prefix.
pub fn startswith_nocase<'a>(s: &'a [u8], prefix: &[u8]) -> Option<&'a [u8]> {
    let prefix = cstr(prefix);
    if comp_nocase_num(s, prefix, prefix.len()) == 0 {
        Some(&s[prefix.len().min(s.len())..])
    } else {
        None
    }
}

/// `str_comp` as an `i32` sign (byte-wise, like `strcmp`).
pub fn str_comp(a: &[u8], b: &[u8]) -> i32 {
    match cstr(a).cmp(cstr(b)) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

/// `str_comp_nocase` as an `i32` sign (`strcasecmp`, ASCII folding).
pub fn str_comp_nocase(a: &[u8], b: &[u8]) -> i32 {
    match comp_nocase(a, b) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        std::cmp::Ordering::Greater => 1,
    }
}

/// `str_toint`: `strtol(s, nullptr, 10)` truncated to `int` (no error
/// reporting, like `str_toint(const char *)`).
pub fn str_toint(s: &[u8]) -> i32 {
    renet_console::cstr::str_toint_loose(s)
}

/// `str_next_token(str, delim, buffer, buffer_size)`: the token and the
/// position after it, or `None` when no token is left.
pub fn next_token(
    s: &[u8],
    start: usize,
    delim: u8,
    buffer_size: usize,
) -> Option<(Vec<u8>, usize)> {
    match renet_console::binds::str_next_token(s, start, delim, buffer_size) {
        (tok, Some(next)) => Some((tok, next)),
        (_, None) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn helpers() {
        assert_eq!(
            utf8_find_nocase("Hello ÄBC".as_bytes(), "äb".as_bytes()),
            Some(6)
        );
        assert_eq!(utf8_find_nocase(b"abc", b""), Some(0));
        assert_eq!(utf8_find_nocase(b"", b""), None);
        assert_eq!(clean_whitespaces("  a   b  "), "a b");
        assert_eq!(utf8_trim_right(b"ab  "), 2);
        assert_eq!(quickhash(b"a"), 5381 * 33 + 97);
    }
}
