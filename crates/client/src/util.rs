//! Small pure helpers of `client.cpp` and the `base` functions it calls that
//! no other ReNet crate exposes.

use md5::{Digest, Md5};
use renet_shared::str::{utf8_decode, utf8_isspace};
use renet_net::addr::NetAddr;
use renet_protocol::ex::{
    SERVERCAPFLAG_ALLOWDUMMY, SERVERCAPFLAG_ANYPLAYERFLAG, SERVERCAPFLAG_CHATTIMEOUTCODE,
    SERVERCAPFLAG_DDNET, SERVERCAPFLAG_PINGEX, SERVERCAPFLAG_SYNCWEAPONINPUT,
};

/// `CServerCapabilities`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ServerCapabilities {
    pub chat_timeout_code: bool,
    pub any_player_flag: bool,
    pub ping_ex: bool,
    pub allow_dummy: bool,
    pub sync_weapon_input: bool,
}

/// `GetServerCapabilities(Version, Flags, Sixup)`.
pub fn get_server_capabilities(version: i32, flags: i32, sixup: bool) -> ServerCapabilities {
    let mut ddnet = false;
    if version >= 1 {
        ddnet = flags & SERVERCAPFLAG_DDNET != 0;
    }
    let mut r = ServerCapabilities {
        chat_timeout_code: ddnet,
        any_player_flag: !sixup,
        ping_ex: false,
        allow_dummy: true,
        sync_weapon_input: false,
    };
    if version >= 1 {
        r.chat_timeout_code = flags & SERVERCAPFLAG_CHATTIMEOUTCODE != 0;
    }
    if version >= 2 {
        r.any_player_flag = flags & SERVERCAPFLAG_ANYPLAYERFLAG != 0;
    }
    if version >= 3 {
        r.ping_ex = flags & SERVERCAPFLAG_PINGEX != 0;
    }
    if version >= 4 {
        r.allow_dummy = flags & SERVERCAPFLAG_ALLOWDUMMY != 0;
    }
    if version >= 5 {
        r.sync_weapon_input = flags & SERVERCAPFLAG_SYNCWEAPONINPUT != 0;
    }
    r
}

/// The 24 bytes of a `NETADDR` (type, ip, port, 2 zero padding bytes) as
/// `md5_update(&pAddrs[i], sizeof(pAddrs[i]))` hashes them.
pub fn netaddr_bytes(addr: &NetAddr) -> [u8; 24] {
    let mut b = [0u8; 24];
    b[0..4].copy_from_slice(&addr.type_.to_ne_bytes());
    b[4..20].copy_from_slice(&addr.ip);
    b[20..22].copy_from_slice(&addr.port.to_ne_bytes());
    b
}

/// `generate_password(buffer, length, random, random_length)`.
pub fn generate_password(random: &[u16]) -> String {
    const VALUES: &[u8] = b"ABCDEFGHKLMNPRSTUVWXYZabcdefghjkmnopqt23456789";
    let n = VALUES.len() as u16;
    let mut out = String::with_capacity(random.len() * 2);
    for &r in random {
        let r = r % 2048;
        out.push(VALUES[(r / n) as usize] as char);
        out.push(VALUES[(r % n) as usize] as char);
    }
    out
}

/// `secure_random_password(buffer, length, pw_length)` with the random
/// bytes given (`pw_length` bytes are read).
pub fn random_password_from(bytes: &[u8]) -> String {
    let shorts: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_ne_bytes([c[0], c[1]]))
        .collect();
    generate_password(&shorts)
}

/// `secure_random_password(g_Config.m_ClTimeoutSeed, ..., 16)`.
pub fn secure_random_password(pw_length: usize) -> String {
    assert!(pw_length >= 6, "too small password length");
    assert!(pw_length.is_multiple_of(2), "need an even password length");
    assert!(pw_length <= 128, "too large password length");
    let mut bytes = vec![0u8; pw_length];
    getrandom::fill(&mut bytes).expect("secure_random_fill failed");
    random_password_from(&bytes)
}

/// `GenerateTimeoutCode(pBuffer, Size, pSeed, pAddrs, NumAddrs, Dummy)`.
pub fn generate_timeout_code(seed: &str, addrs: &[NetAddr], dummy: bool) -> String {
    let mut md5 = Md5::new();
    let d: &[u8] = if dummy { b"dummy\0" } else { b"normal\0" };
    md5.update(d);
    md5.update(seed.as_bytes());
    md5.update([0u8]);
    for a in addrs {
        md5.update(netaddr_bytes(a));
    }
    let digest: [u8; 16] = md5.finalize().into();
    random_password_from(&digest)
}

/// `ToVersion` (`strtok` on `.`, at most three all-numeric parts); the
/// invalid version is `(-1, -1, -1)`.
pub fn to_version(s: &str) -> (i32, i32, i32) {
    const INVALID: (i32, i32, i32) = (-1, -1, -1);
    let mut parts = s.split('.').filter(|p| !p.is_empty());
    let mut v = [0i32; 3];
    let mut p = parts.next();
    for slot in &mut v {
        let Some(part) = p else { break };
        if !part.bytes().all(|b| b.is_ascii_digit()) {
            return INVALID;
        }
        *slot = renet_engine::strutil::str_toint(part.as_bytes());
        p = parts.next();
    }
    if p.is_some() {
        return INVALID;
    }
    (v[0], v[1], v[2])
}

/// `str_valid_filename`.
pub fn str_valid_filename(s: &str) -> bool {
    let bytes = s.as_bytes();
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
        if bytes.len() < r.len() || !bytes[..r.len()].eq_ignore_ascii_case(r) {
            return false;
        }
        let rest = &bytes[r.len()..];
        rest.is_empty() || rest[0] == b'.' || (rest[0] == b' ' && rest.get(1) == Some(&b'.'))
    })
}

/// `str_find_nocase` (ASCII case folding, like `tolower`).
pub fn str_find_nocase(haystack: &str, needle: &str) -> bool {
    renet_console::cstr::find_nocase(haystack.as_bytes(), needle.as_bytes()).is_some()
}

/// `FormatMapDownloadFilename(pName, Sha256, Crc, Temp, ...)`.
pub fn format_map_download_filename(
    name: &str,
    sha256: Option<&[u8; 32]>,
    crc: i32,
    temp: bool,
) -> String {
    let suffix = if temp {
        renet_engine::storage::Storage::format_tmp_path("")
    } else {
        ".map".to_owned()
    };
    let s = match sha256 {
        Some(sha) => format!("downloadedmaps/{name}_{}{suffix}", sha256_str(sha)),
        None => format!("downloadedmaps/{name}_{crc:08x}{suffix}"),
    };
    renet_console::cstr::copy_trunc_str(&s, 256)
}

/// `sha256_str`.
pub fn sha256_str(digest: &[u8; 32]) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// `str_timestamp` (`%Y-%m-%d_%H-%M-%S`, local time).
pub fn str_timestamp() -> String {
    chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string()
}

/// `fs_filename`.
pub fn fs_filename(path: &str) -> &str {
    match path.rfind(['/', '\\']) {
        Some(i) => &path[i + 1..],
        None => path,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert_eq!(to_version("20.4"), (20, 4, 0));
        assert_eq!(to_version("20.4.1"), (20, 4, 1));
        assert_eq!(to_version("20..4"), (20, 4, 0));
        assert_eq!(to_version("1.2.3.4"), (-1, -1, -1));
        assert_eq!(to_version("1a"), (-1, -1, -1));
        assert!(to_version("20.5") > to_version("20.4"));
    }

    #[test]
    fn caps() {
        let c = get_server_capabilities(0, 0, false);
        assert!(!c.chat_timeout_code && c.any_player_flag && c.allow_dummy);
        let c = get_server_capabilities(5, 0x3f, false);
        assert!(c.chat_timeout_code && c.ping_ex && c.sync_weapon_input);
    }
}
