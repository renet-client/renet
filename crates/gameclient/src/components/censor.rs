//! `CCensor` (`components/censor.{h,cpp}`).
//!
//! In this DDNet version the censor component itself is compiled out (its
//! whole body is commented out upstream); only the empty component and
//! the free function `CensorReplaceWords` remain.

use renet_shared::str::utf8_isspace;
use renet_engine::strutil::utf8_find_nocase;

use crate::component::Component;

/// `CCensor` (empty upstream).
#[derive(Default)]
pub struct Censor;

impl Component for Censor {
    crate::component_any!();
}

/// `str_utf8_find_nocase(pStart, pWord, &pEnd)`: `(start, end)` offsets.
fn find_nocase_end(haystack: &[u8], needle: &[u8]) -> Option<(usize, usize)> {
    let start = utf8_find_nocase(haystack, needle)?;
    // the end of the match: walk the needle's code points again
    let mut a = start;
    let mut b = 0;
    let mut a_next = a;
    let mut b_next = b;
    while a < haystack.len() && b < needle.len() {
        let ca = renet_engine::strutil::utf8_tolower_codepoint(renet_shared::str::utf8_decode(
            haystack,
            &mut a_next,
        ));
        let cb = renet_engine::strutil::utf8_tolower_codepoint(renet_shared::str::utf8_decode(
            needle,
            &mut b_next,
        ));
        if ca != cb {
            break;
        }
        a = a_next;
        b = b_next;
    }
    Some((start, a))
}

/// `str_utf8_isspace(char)`: the original passes a (signed) `char`, so
/// every byte from 0x80 counts as whitespace.
fn char_isspace(c: u8) -> bool {
    utf8_isspace(c as i8 as i32)
}

/// `CensorReplaceWords(pBuffer, vWords, Replacement)`: replaces every whole
/// word match (case-insensitive) by `replacement`.
pub fn censor_replace_words(buffer: &mut [u8], words: &[&[u8]], replacement: u8) {
    let len = renet_shared::str::c_len(buffer);
    for &word in words {
        if word.is_empty() {
            // the original would loop forever on an empty word
            continue;
        }
        let mut start = Some(0usize);
        while let Some(s) = start {
            let Some((ms, me)) = find_nocase_end(&buffer[s..len], word) else {
                start = None;
                continue;
            };
            let (ms, me) = (s + ms, s + me);
            let before_ok = ms == 0 || char_isspace(buffer[ms - 1]);
            let after_ok = char_isspace(if me < len { buffer[me] } else { 0 });
            if before_ok && after_ok {
                for b in &mut buffer[ms..me] {
                    *b = replacement;
                }
            }
            start = Some(me);
        }
    }
}
