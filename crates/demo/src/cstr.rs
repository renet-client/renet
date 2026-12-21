//! The few `base/str` and `base/fs` helpers the demo code uses on its
//! fixed-size, NUL-terminated header fields.

use renet_shared::str::{c_len, copy_trunc_into, utf8_decode, utf8_isspace};

/// `str_copy(dst, src, sizeof(dst))` into a zeroed field: at most `N - 1`
/// bytes, a cut UTF-8 sequence at the end removed (`str_utf8_fix_truncation`).
pub(crate) fn copy_into<const N: usize>(dst: &mut [u8; N], src: &[u8]) {
    copy_trunc_into(dst, src);
}

/// The string in a NUL-terminated field (lossy for invalid UTF-8, which the
/// validated header fields never contain).
pub(crate) fn field_str(field: &[u8]) -> String {
    String::from_utf8_lossy(&field[..c_len(field)]).into_owned()
}

/// `mem_has_null`
pub(crate) fn has_null(field: &[u8]) -> bool {
    field.contains(&0)
}

/// `fs_filename`
pub(crate) fn fs_filename(path: &str) -> &str {
    match path.rfind(['/', '\\']) {
        Some(i) => &path[i + 1..],
        None => path,
    }
}

/// `fs_split_file_extension(filename, name, ...)`: the name part.
pub(crate) fn split_file_extension_name(filename: &str) -> &str {
    match filename.rfind('.') {
        None | Some(0) => filename,
        Some(i) => &filename[..i],
    }
}

/// `str_valid_filename`
pub(crate) fn valid_filename(s: &str) -> bool {
    let bytes = &s.as_bytes()[..c_len(s.as_bytes())];
    if bytes.is_empty() {
        return false;
    }
    let mut prev_space = false;
    let mut prev_period = false;
    let mut first_space_checked = false;
    let mut pos = 0;
    while pos < bytes.len() {
        let code = utf8_decode(bytes, &mut pos);
        let disallowed = b"\\/|:*?<>\"";
        // disallowed characters, mostly for Windows; only regular spaces
        if code <= 0x1F
            || code == 0x7F
            || (code < 0x80 && disallowed.contains(&(code as u8)))
            || (utf8_isspace(code) && code != b' ' as i32)
        {
            return false;
        }
        if code == b' ' as i32 {
            if !first_space_checked || prev_space {
                return false;
            }
            prev_space = true;
            prev_period = false;
        } else {
            prev_space = false;
            prev_period = code == b'.' as i32;
            first_space_checked = true;
        }
    }
    if prev_space || prev_period {
        return false;
    }
    const RESERVED: [&str; 32] = [
        "CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "COM0", "COM1", "COM2", "COM3", "COM4",
        "COM5", "COM6", "COM7", "COM8", "COM9", "COM¹", "COM²", "COM³", "LPT0", "LPT1", "LPT2",
        "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9", "LPT¹", "LPT²", "LPT³",
    ];
    !RESERVED.iter().any(|reserved| {
        let r = reserved.as_bytes();
        // str_startswith_nocase: strncasecmp, ASCII case folding only
        if bytes.len() < r.len() || !bytes[..r.len()].eq_ignore_ascii_case(r) {
            return false;
        }
        let rest = &bytes[r.len()..];
        rest.is_empty() || rest[0] == b'.' || (rest[0] == b' ' && rest.get(1) == Some(&b'.'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_truncates_utf8() {
        let mut f = [0u8; 4];
        copy_into(&mut f, "aä".as_bytes());
        assert_eq!(&f, b"a\xc3\xa4\0");
        copy_into(&mut f, "abä".as_bytes());
        assert_eq!(&f, b"ab\0\0");
    }

    #[test]
    fn filenames() {
        assert!(valid_filename("demo.demo"));
        assert!(!valid_filename("con.demo"));
        assert!(!valid_filename(" a"));
        assert!(!valid_filename("a."));
        assert!(!valid_filename("a:b"));
        assert_eq!(fs_filename("a/b\\c.demo"), "c.demo");
        assert_eq!(split_file_extension_name(".x"), ".x");
        assert_eq!(split_file_extension_name("a.b.c"), "a.b");
    }
}
