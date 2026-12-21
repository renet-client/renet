//! Key codes (`src/engine/keys.h`) and key names (`keynames.cpp`), plus
//! `KeyName` and `CInput::FindKeyByName`.

include!("generated/keys.rs");

/// `KeyName`.
pub fn key_name(key: i32) -> &'static str {
    assert!((KEY_FIRST..KEY_LAST).contains(&key), "Key invalid: {key}");
    KEY_NAMES[key as usize]
}

/// `CInput::FindKeyByName`: `&<number>` or a key name (ASCII
/// case-insensitive); `KEY_UNKNOWN` if none matches.
pub fn find_key_by_name(name: &[u8]) -> i32 {
    let name = crate::cstr::c_bytes(name);
    if name.first() == Some(&b'&') {
        let key = crate::cstr::str_toint_loose(&name[1..]);
        if key > KEY_FIRST && key < KEY_LAST {
            return key;
        }
    }
    for key in KEY_FIRST..KEY_LAST {
        if crate::cstr::comp_nocase(name, KEY_NAMES[key as usize].as_bytes()).is_eq() {
            return key;
        }
    }
    KEY_UNKNOWN
}
