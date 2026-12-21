//! Version and driver checks: `ParseVersionString` (`backend_opengl.cpp`),
//! `ParseBlocklistDriverVersions` (`engine/client/blocklist_driver.cpp`) and,
//! from `backend_sdl.cpp`, the GLEW version detection of `BackendInitGlew`
//! and `IsVersionSupportedGlew`.

/// `EBackendType` as far as the OpenGL backends use it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackendType {
    OpenGl,
    OpenGlEs,
}

/// `strtol(str, nullptr, 10)` converted to `int`: leading C whitespace, an
/// optional sign and the digits that follow; 0 if there are none. Overflow
/// saturates at the 64-bit `long` range before the `int` truncation.
fn str_toint(s: &[u8]) -> i32 {
    let mut i = 0;
    while i < s.len() && matches!(s[i], b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r') {
        i += 1;
    }
    let negative = match s.get(i) {
        Some(b'-') => {
            i += 1;
            true
        }
        Some(b'+') => {
            i += 1;
            false
        }
        _ => false,
    };
    let mut value: i64 = 0;
    while let Some(&c) = s.get(i).filter(|c| c.is_ascii_digit()) {
        let digit = i64::from(c - b'0');
        value = if negative {
            value.saturating_mul(10).saturating_sub(digit)
        } else {
            value.saturating_mul(10).saturating_add(digit)
        };
        i += 1;
    }
    value as i32
}

/// `ParseVersionString`: the context version from `GL_VERSION`; 3.3 (3.0 on
/// GLES) if it cannot be parsed.
pub fn parse_version_string(backend: BackendType, version: &str) -> (i32, i32, i32) {
    let mut s = version.as_bytes();
    if backend == BackendType::OpenGlEs
        && let Some(rest) = s
            .strip_prefix(b"OpenGL ES ")
            .or_else(|| s.strip_prefix(b"OpenGL ES-CM "))
    {
        s = rest;
    }

    // `aCurNumberStr[10]`: at most 9 digits per number
    let mut cur: Vec<u8> = Vec::with_capacity(9);
    let mut numbers = [0i32; 3];
    let mut passed = 0usize;
    let mut last_was_number = false;
    let mut error = false;
    let mut i = 0;
    loop {
        // the C string ends with a NUL
        let c = s.get(i).copied().unwrap_or(0);
        if c.is_ascii_digit() {
            if cur.len() >= 9 {
                error = true;
                break;
            }
            cur.push(c);
            last_was_number = true;
        } else if last_was_number && (c == b'.' || c == b' ' || c == 0) {
            numbers[passed] = str_toint(&cur);
            cur.clear();
            passed += 1;
            last_was_number = false;
            if passed == numbers.len() || c != b'.' {
                break;
            }
        } else {
            break;
        }
        i += 1;
    }

    if error || passed == 0 {
        // assume a future driver that supports everything we use
        (
            3,
            if backend == BackendType::OpenGlEs {
                0
            } else {
                3
            },
            0,
        )
    } else {
        (numbers[0], numbers[1], numbers[2])
    }
}

/// `str_find_nocase`: the byte offset of `needle` in `haystack`, ASCII
/// case-insensitive.
fn find_nocase(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    (0..haystack.len()).find(|&start| {
        let rest = &haystack[start..];
        rest.len() >= needle.len()
            && rest
                .iter()
                .zip(needle)
                .all(|(a, b)| a.eq_ignore_ascii_case(b))
    })
}

/// `str_next_token` with a 512-byte buffer: the next token after `s` and the
/// rest of the string. Like the original, only one of several leading
/// delimiters is skipped.
fn next_token<'a>(s: &'a [u8], delim: &[u8]) -> Option<(&'a [u8], &'a [u8])> {
    let leading = s.iter().take_while(|c| delim.contains(c)).count();
    let s = if leading > 1 { &s[1..] } else { &s[leading..] };
    if s.is_empty() {
        return None;
    }
    let len = s.iter().take_while(|c| !delim.contains(c)).count();
    let len = len.min(511);
    Some((&s[..len], &s[len..]))
}

/// `CONF_FAMILY_STRING`.
const FAMILY: &str = if cfg!(windows) { "windows" } else { "unix" };

/// A blocked driver: the GL version it is known to work with and the reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockedDriver {
    pub allowed_version: (i32, i32, i32),
    pub reason: &'static str,
    /// Whether the reason should be shown to the user.
    pub requires_warning: bool,
}

/// `ParseBlocklistDriverVersions`.
pub fn parse_blocklist_driver_versions(vendor: &str, version: &str) -> Option<BlockedDriver> {
    struct Entry {
        by_vendor: bool,
        version_min: [i32; 4],
        version_max: [i32; 4],
        vendor_name: &'static str,
        allowed: (i32, i32, i32),
        reason: &'static str,
        display_reason: bool,
        os_name: &'static str,
    }
    const BLOCK_LIST: [Entry; 1] = [Entry {
        by_vendor: true,
        version_min: [26, 20, 100, 7800],
        version_max: [27, 20, 100, 8853],
        vendor_name: "Intel",
        allowed: (2, 0, 0),
        reason: "This Intel driver version can cause crashes, please update it to a newer version.",
        display_reason: false,
        os_name: "windows",
    }];

    let vendor = vendor.as_bytes();
    find_nocase(vendor, b"Intel")?;
    let start = find_nocase(version.as_bytes(), b"Build ")?;
    let mut rest = &version.as_bytes()[start + b"Build ".len()..];
    let mut parts = [0i32; 4];
    for part in &mut parts {
        let (token, after) = next_token(rest, b".")?;
        *part = str_toint(token);
        rest = after;
    }

    for item in &BLOCK_LIST {
        if item.os_name != FAMILY {
            continue;
        }
        let blocked = if item.by_vendor {
            find_nocase(vendor, item.vendor_name.as_bytes()).is_some()
        } else {
            // `SVersion::operator<=`: lexicographic
            item.version_min <= parts && parts <= item.version_max
        };
        if blocked {
            return Some(BlockedDriver {
                allowed_version: item.allowed,
                reason: item.reason,
                requires_warning: item.display_reason,
            });
        }
    }
    None
}

/// `BackendInitGlew`'s version detection from `GL_VERSION`, as GLEW's
/// `glewContextInit` computes its `GLEW_VERSION_*` flags (the digits around
/// the first `.`; `GLEW_VERSION_4_5` reads the not yet updated 4.4 flag, as
/// on a first initialization) followed by the highest flag that is set
/// (`CONF_FAMILY_WINDOWS` skips 4.4 to 3.3). `None` where GLEW fails.
pub fn glew_version(backend: BackendType, gl_version: &str) -> Option<(i32, i32, i32)> {
    if backend == BackendType::OpenGlEs {
        return Some((3, 0, 0));
    }
    let s = gl_version.as_bytes();
    let at = |i: usize| i32::from(s.get(i).copied().unwrap_or(0));
    let dot = s.iter().position(|&c| c == b'.').unwrap_or(s.len());
    if dot == 0 {
        return None;
    }
    let major = at(dot - 1) - i32::from(b'0');
    let mut minor = at(dot + 1) - i32::from(b'0');
    if !(0..=9).contains(&minor) {
        minor = 0;
    }
    if !(0..=9).contains(&major) || (major == 1 && minor == 0) {
        return None;
    }

    let v4_6 = major > 4 || (major == 4 && minor >= 6);
    let v4_5 = major == 4 && minor >= 5;
    let v4_4 = v4_5 || (major == 4 && minor >= 4);
    let v4_3 = v4_4 || (major == 4 && minor >= 3);
    let v4_2 = v4_3 || (major == 4 && minor >= 2);
    let v4_1 = v4_2 || (major == 4 && minor >= 1);
    let v4_0 = v4_1 || major == 4;
    let v3_3 = v4_0 || (major == 3 && minor >= 3);
    let v3_2 = v3_3 || (major == 3 && minor >= 2);
    let v3_1 = v3_2 || (major == 3 && minor >= 1);
    let v3_0 = v3_1 || major == 3;
    let v2_1 = v3_0 || (major == 2 && minor >= 1);
    let v2_0 = v2_1 || major == 2;
    let v1_5 = v2_0 || (major == 1 && minor >= 5);
    let v1_4 = v1_5 || (major == 1 && minor >= 4);
    let v1_3 = v1_4 || (major == 1 && minor >= 3);
    let v1_2_1 = v1_3;
    let v1_2 = v1_2_1 || (major == 1 && minor >= 2);
    let v1_1 = v1_2 || (major == 1 && minor >= 1);

    let not_windows = !cfg!(windows);
    let order = [
        (v4_6, (4, 6, 0)),
        (v4_5, (4, 5, 0)),
        (not_windows && v4_4, (4, 4, 0)),
        (not_windows && v4_3, (4, 3, 0)),
        (not_windows && v4_2, (4, 2, 0)),
        (not_windows && v4_1, (4, 1, 0)),
        (not_windows && v4_0, (4, 0, 0)),
        (not_windows && v3_3, (3, 3, 0)),
        (v3_0, (3, 0, 0)),
        (v2_1, (2, 1, 0)),
        (v2_0, (2, 0, 0)),
        (v1_5, (1, 5, 0)),
        (v1_4, (1, 4, 0)),
        (v1_3, (1, 3, 0)),
        (v1_2_1, (1, 2, 1)),
        (v1_2, (1, 2, 0)),
        (v1_1, (1, 1, 0)),
    ];
    order.iter().find(|(set, _)| *set).map(|&(_, v)| v)
}

/// `IsVersionSupportedGlew`: 0 if the requested version is supported by the
/// detected GLEW version, -1 otherwise.
pub fn is_version_supported_glew(
    backend: BackendType,
    version: (i32, i32, i32),
    glew: (i32, i32, i32),
) -> i32 {
    let (major, minor, patch) = version;
    let (glew_major, glew_minor, glew_patch) = glew;
    if backend != BackendType::OpenGl {
        return 0;
    }
    let unsupported = if major >= 4 && glew_major < 4 || major >= 3 && glew_major < 3 {
        true
    } else if major == 3 && glew_major == 3 {
        minor >= 3 && glew_minor < 3
            || minor >= 2 && glew_minor < 2
            || minor >= 1 && glew_minor < 1
            || minor >= 0 && glew_minor < 0
    } else if major >= 2 && glew_major < 2 {
        true
    } else if major == 2 && glew_major == 2 {
        minor >= 1 && glew_minor < 1 || minor >= 0 && glew_minor < 0
    } else if major >= 1 && glew_major < 1 {
        true
    } else if major == 1 && glew_major == 1 {
        let mut bad = minor >= 5 && glew_minor < 5
            || minor >= 4 && glew_minor < 4
            || minor >= 3 && glew_minor < 3;
        if !bad {
            if minor >= 2 && glew_minor < 2 {
                bad = true;
            } else if minor == 2 && glew_minor == 2 {
                bad = patch >= 1 && glew_patch < 1 || patch >= 0 && glew_patch < 0;
            }
        }
        bad || minor >= 1 && glew_minor < 1 || minor >= 0 && glew_minor < 0
    } else {
        false
    };
    if unsupported { -1 } else { 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_strings() {
        let gl = BackendType::OpenGl;
        assert_eq!(
            parse_version_string(gl, "4.5 (Core Profile) Mesa 25.2.8"),
            (4, 5, 0)
        );
        assert_eq!(parse_version_string(gl, "3.3.0 NVIDIA 535.1"), (3, 3, 0));
        assert_eq!(parse_version_string(gl, "4.6.0.1.2"), (4, 6, 0));
        assert_eq!(parse_version_string(gl, "x4.5"), (3, 3, 0));
        assert_eq!(parse_version_string(gl, "1234567890.1"), (3, 3, 0));
        assert_eq!(parse_version_string(gl, "4"), (4, 0, 0));
        assert_eq!(parse_version_string(gl, "4.x"), (4, 0, 0));
        let es = BackendType::OpenGlEs;
        assert_eq!(parse_version_string(es, "OpenGL ES 3.2 Mesa"), (3, 2, 0));
        assert_eq!(parse_version_string(es, "OpenGL ES-CM 1.1"), (1, 1, 0));
        assert_eq!(parse_version_string(es, "garbage"), (3, 0, 0));
    }

    #[test]
    fn blocklist_only_on_windows() {
        let r = parse_blocklist_driver_versions("Intel", "4.6.0 - Build 26.20.100.7900");
        assert_eq!(r.is_some(), cfg!(windows));
        assert_eq!(
            parse_blocklist_driver_versions("AMD", "4.6.0 - Build 26.20.100.7900"),
            None
        );
        assert_eq!(
            next_token(b"..a.b", b"."),
            Some((b"".as_slice(), b".a.b".as_slice()))
        );
        assert_eq!(
            next_token(b".a.b", b"."),
            Some((b"a".as_slice(), b".b".as_slice()))
        );
    }

    #[test]
    fn glew_versions() {
        let gl = BackendType::OpenGl;
        assert_eq!(glew_version(gl, "4.5 (Core Profile) Mesa"), Some((4, 5, 0)));
        assert_eq!(glew_version(gl, "3.2.0"), Some((3, 0, 0)));
        assert_eq!(glew_version(gl, "1.2 x"), Some((1, 2, 0)));
        assert_eq!(glew_version(gl, "1.0"), None);
        assert_eq!(glew_version(gl, "nodot"), None);
        assert_eq!(is_version_supported_glew(gl, (3, 3, 0), (4, 5, 0)), 0);
        assert_eq!(is_version_supported_glew(gl, (3, 3, 0), (3, 0, 0)), -1);
        assert_eq!(is_version_supported_glew(gl, (4, 0, 0), (3, 3, 0)), -1);
        assert_eq!(is_version_supported_glew(gl, (1, 2, 1), (1, 2, 0)), -1);
    }
}
