//! Network addresses: `NETADDR` and the address helpers of `base/net.cpp`
//! (`net_addr_comp`, `net_addr_str`, `net_addr_from_str`, `net_addr_from_url`,
//! `net_addr_url_str`, `net_addr_is_local`, `net_host_lookup`).

use std::cmp::Ordering;
use std::fmt;
use std::net::{IpAddr, Ipv6Addr, ToSocketAddrs};

use renet_shared::str::{str_truncate, strtol10};

pub const NETTYPE_INVALID: u32 = 0;
pub const NETTYPE_IPV4: u32 = 1 << 0;
pub const NETTYPE_IPV6: u32 = 1 << 1;
pub const NETTYPE_WEBSOCKET_IPV4: u32 = 1 << 2;
pub const NETTYPE_WEBSOCKET_IPV6: u32 = 1 << 3;
pub const NETTYPE_LINK_BROADCAST: u32 = 1 << 4;
/// 0.7 address flag.
pub const NETTYPE_TW7: u32 = 1 << 5;
/// TLS-secured websocket address flag (`wss`).
pub const NETTYPE_WEBSOCKET_TLS: u32 = 1 << 6;
pub const NETTYPE_ALL: u32 =
    NETTYPE_IPV4 | NETTYPE_IPV6 | NETTYPE_WEBSOCKET_IPV4 | NETTYPE_WEBSOCKET_IPV6;
pub const NETTYPE_MASK: u32 =
    NETTYPE_ALL | NETTYPE_LINK_BROADCAST | NETTYPE_TW7 | NETTYPE_WEBSOCKET_TLS;

/// `NETADDR_MAXSTRSIZE`: `[XXXX:XXXX:XXXX:XXXX:XXXX:XXXX:XXXX:XXXX]:XXXXX` plus NUL.
pub const NETADDR_MAXSTRSIZE: usize = 1 + (8 * 4 + 7) + 1 + 1 + 5 + 1;
/// `NETADDR_URL_MAXSTRSIZE`: the longest scheme is `ddnet-20+wss://`.
pub const NETADDR_URL_MAXSTRSIZE: usize = NETADDR_MAXSTRSIZE + 15;

const LOOPBACKADDR_IPV4: [u8; 16] = [127, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const LOOPBACKADDR_IPV6: [u8; 16] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1];

/// `NETADDR`. `type_` is a bitset of the `NETTYPE_*` flags; for IPv4 only the
/// first four bytes of `ip` are used. The all-zero value is `NETADDR_ZEROED`.
#[derive(Clone, Copy, Default, PartialEq, Eq, Hash, Debug)]
pub struct NetAddr {
    pub type_: u32,
    pub ip: [u8; 16],
    pub port: u16,
}

/// `NETADDR_ZEROED`.
pub const NETADDR_ZEROED: NetAddr = NetAddr {
    type_: NETTYPE_INVALID,
    ip: [0; 16],
    port: 0,
};

/// `net_addr_comp`: `< 0`, `0` or `> 0` like the C++ (type, then ip bytes,
/// then port). Only the sign is meaningful.
pub fn net_addr_comp(a: &NetAddr, b: &NetAddr) -> i32 {
    let diff = a.type_.wrapping_sub(b.type_) as i32;
    if diff != 0 {
        return diff;
    }
    let diff = net_addr_comp_ip(a, b);
    if diff != 0 {
        return diff;
    }
    a.port as i32 - b.port as i32
}

fn net_addr_comp_ip(a: &NetAddr, b: &NetAddr) -> i32 {
    match a.ip.cmp(&b.ip) {
        Ordering::Less => -1,
        Ordering::Equal => 0,
        Ordering::Greater => 1,
    }
}

/// `net_addr_comp_noport`.
pub fn net_addr_comp_noport(a: &NetAddr, b: &NetAddr) -> i32 {
    let diff = a.type_.wrapping_sub(b.type_) as i32;
    if diff != 0 {
        return diff;
    }
    net_addr_comp_ip(a, b)
}

impl PartialOrd for NetAddr {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for NetAddr {
    /// `NETADDR::operator<` (via `net_addr_comp`).
    fn cmp(&self, other: &Self) -> Ordering {
        net_addr_comp(self, other).cmp(&0)
    }
}

impl NetAddr {
    /// `net_addr_str(addr, ..., add_port)`.
    ///
    /// # Panics
    /// On an address without any IPv4/IPv6 type, like the `dbg_assert` upstream.
    pub fn to_string_port(&self, add_port: bool) -> String {
        net_addr_str(self, add_port)
    }

    /// `net_addr_url_str`.
    pub fn to_url_string(&self, add_port: bool) -> String {
        net_addr_url_str(self, add_port)
    }

    /// `net_addr_is_local`.
    pub fn is_local(&self) -> bool {
        net_addr_is_local(self)
    }
}

impl fmt::Display for NetAddr {
    /// `net_addr_str` with the port.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&net_addr_str(self, true))
    }
}

/// Error of [`net_addr_from_str`]: the string is not an IPv4 or bracketed IPv6 address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AddrParseError;

impl fmt::Display for AddrParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("invalid network address")
    }
}

impl std::error::Error for AddrParseError {}

impl std::str::FromStr for NetAddr {
    type Err = AddrParseError;
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        net_addr_from_str(s)
    }
}

fn net_addr_str_v6(ip: [u16; 8], port: Option<u16>) -> String {
    let mut longest_seq_len = 0i32;
    let mut longest_seq_start = -1i32;
    {
        let mut seq_len = 0;
        let mut seq_start = -1;
        // Determine the longest sequence of zeros (first one wins on ties).
        for i in 0..9i32 {
            if seq_start != -1 {
                if i == 8 || ip[i as usize] != 0 {
                    if longest_seq_len < seq_len {
                        longest_seq_len = seq_len;
                        longest_seq_start = seq_start;
                    }
                    seq_len = 0;
                    seq_start = -1;
                } else {
                    seq_len += 1;
                }
            } else if i != 8 && ip[i as usize] == 0 {
                seq_start = i;
                seq_len = 1;
            }
        }
    }
    if longest_seq_len <= 1 {
        longest_seq_len = 0;
        longest_seq_start = -1;
    }
    let mut out = String::with_capacity(NETADDR_MAXSTRSIZE);
    out.push('[');
    for i in 0..8i32 {
        if longest_seq_start <= i && i < longest_seq_start + longest_seq_len {
            if i == longest_seq_start {
                out.push_str("::");
            }
        } else {
            if !(i == 0 || i == longest_seq_start + longest_seq_len) {
                out.push(':');
            }
            out.push_str(&format!("{:x}", ip[i as usize]));
        }
    }
    out.push(']');
    if let Some(port) = port {
        out.push_str(&format!(":{port}"));
    }
    out
}

/// `net_addr_str`.
///
/// # Panics
/// On an address without any IPv4/IPv6 type, like the `dbg_assert` upstream.
pub fn net_addr_str(addr: &NetAddr, add_port: bool) -> String {
    if addr.type_ & (NETTYPE_IPV4 | NETTYPE_WEBSOCKET_IPV4) != 0 {
        let [a, b, c, d] = [addr.ip[0], addr.ip[1], addr.ip[2], addr.ip[3]];
        if add_port {
            format!("{a}.{b}.{c}.{d}:{}", addr.port)
        } else {
            format!("{a}.{b}.{c}.{d}")
        }
    } else if addr.type_ & (NETTYPE_IPV6 | NETTYPE_WEBSOCKET_IPV6) != 0 {
        let mut ip = [0u16; 8];
        for (i, w) in ip.iter_mut().enumerate() {
            *w = ((addr.ip[i * 2] as u16) << 8) | addr.ip[i * 2 + 1] as u16;
        }
        net_addr_str_v6(ip, add_port.then_some(addr.port))
    } else {
        panic!("unknown NETADDR type {}", addr.type_);
    }
}

/// `parse_uint<T>`: decimal without sign, no leading zeros, at most `max`.
fn parse_uint(s: &[u8], pos: &mut usize, max: i32) -> Option<i32> {
    let at = |p: usize| s.get(p).copied().unwrap_or(0);
    if !at(*pos).is_ascii_digit() {
        return None;
    }
    // A leading zero means octal to inet_aton and friends.
    if at(*pos) == b'0' && at(*pos + 1).is_ascii_digit() {
        return None;
    }
    let mut i = 0i32;
    while at(*pos).is_ascii_digit() {
        i = i * 10 + (at(*pos) - b'0') as i32;
        if i > max {
            return None;
        }
        *pos += 1;
    }
    Some(i)
}

/// `net_addr_from_str`: `a.b.c.d[:port]` or `[ipv6][:port]`.
///
/// Quirk kept: for IPv6, anything after `]` other than `:port` is ignored,
/// and so is anything after the port.
pub fn net_addr_from_str(string: &str) -> Result<NetAddr, AddrParseError> {
    match parse_addr(string) {
        (addr, true) => Ok(addr),
        (_, false) => Err(AddrParseError),
    }
}

/// `net_addr_from_str` including what it leaves in the address on failure
/// (the parts parsed so far; `net_addr_from_url` reports that type).
/// Upstream leaves an uninitialised port when an IPv6 address lacks `]`;
/// here it is 0.
fn parse_addr(string: &str) -> (NetAddr, bool) {
    let s = string.as_bytes();
    let at = |p: usize| s.get(p).copied().unwrap_or(0);
    let mut addr = NETADDR_ZEROED;
    if at(0) == b'[' {
        let mut pos = 1;
        let mut len = 0;
        while len < 127 && at(pos + len) != 0 && at(pos + len) != b']' {
            len += 1;
        }
        let buf = &s[pos..pos + len];
        pos += len;
        let Some(ip) = std::str::from_utf8(buf)
            .ok()
            .and_then(|b| b.parse::<Ipv6Addr>().ok())
        else {
            return (addr, false);
        };
        addr.type_ = NETTYPE_IPV6;
        addr.ip = ip.octets();
        if at(pos) != b']' {
            return (addr, false);
        }
        pos += 1;
        if at(pos) == b':' {
            pos += 1;
            match parse_uint(s, &mut pos, u16::MAX as i32) {
                Some(port) => addr.port = port as u16,
                None => return (addr, false),
            }
        }
        (addr, true)
    } else {
        let mut pos = 0;
        for i in 0..4 {
            if i != 0 {
                if at(pos) != b'.' {
                    return (addr, false);
                }
                pos += 1;
            }
            match parse_uint(s, &mut pos, u8::MAX as i32) {
                Some(v) => addr.ip[i] = v as u8,
                None => return (addr, false),
            }
        }
        if at(pos) == b':' {
            pos += 1;
            match parse_uint(s, &mut pos, u16::MAX as i32) {
                Some(port) => addr.port = port as u16,
                None => return (addr, false),
            }
        }
        if at(pos) != 0 {
            return (addr, false);
        }
        addr.type_ = NETTYPE_IPV4;
        (addr, true)
    }
}

/// Applies the network types of a URL scheme to an address.
fn net_addr_apply_url_types(addr: &mut NetAddr, url_types: u32) {
    if url_types & (NETTYPE_WEBSOCKET_IPV4 | NETTYPE_WEBSOCKET_IPV6) != 0 {
        if addr.type_ & NETTYPE_IPV4 != 0 {
            addr.type_ = (addr.type_ & !NETTYPE_IPV4) | NETTYPE_WEBSOCKET_IPV4;
        } else if addr.type_ & NETTYPE_IPV6 != 0 {
            addr.type_ = (addr.type_ & !NETTYPE_IPV6) | NETTYPE_WEBSOCKET_IPV6;
        } else {
            addr.type_ |= NETTYPE_WEBSOCKET_IPV4 | NETTYPE_WEBSOCKET_IPV6;
        }
    }
    addr.type_ |= url_types & (NETTYPE_TW7 | NETTYPE_WEBSOCKET_TLS);
}

/// The address and host part of a DDNet URL.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UrlAddr {
    pub addr: NetAddr,
    /// The host part (with the port if the URL has one), at most 127 bytes.
    pub host: String,
}

/// Error of [`net_addr_from_url`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UrlError {
    /// `> 0` upstream: not a DDNet URL (unknown scheme or two `@`).
    NotUrl,
    /// `< 0` upstream: a DDNet URL whose host is no IP address. The address
    /// carries the scheme's types (both websocket families for `ddnet-20+ws`).
    InvalidHost(UrlAddr),
}

const SCHEMES: [(&str, u32); 4] = [
    ("tw-0.6+udp://", 0),
    ("tw-0.7+udp://", NETTYPE_TW7),
    (
        "ddnet-20+ws://",
        NETTYPE_WEBSOCKET_IPV4 | NETTYPE_WEBSOCKET_IPV6,
    ),
    (
        "ddnet-20+wss://",
        NETTYPE_WEBSOCKET_IPV4 | NETTYPE_WEBSOCKET_IPV6 | NETTYPE_WEBSOCKET_TLS,
    ),
];

/// `net_addr_from_url`: `{scheme}://[user@]{ipaddr}[:{port}][/...]`.
pub fn net_addr_from_url(string: &str) -> Result<UrlAddr, UrlError> {
    let (rest, url_types) = SCHEMES
        .iter()
        .find_map(|&(scheme, types)| string.strip_prefix(scheme).map(|r| (r, types)))
        .ok_or(UrlError::NotUrl)?;
    let s = rest.as_bytes();
    let mut start = 0;
    let mut end = s.len();
    for (i, &c) in s.iter().enumerate() {
        if c == b'@' {
            if start != 0 {
                // Two at signs.
                return Err(UrlError::NotUrl);
            }
            start = i + 1;
        } else if c == b'/' || c == b'?' || c == b'#' {
            end = i;
            break;
        }
    }
    let host = str_truncate(&s[start..], 128, end - start);
    let host = String::from_utf8(host).unwrap_or_default();
    let (mut addr, ok) = parse_addr(&host);
    let failed = !ok;
    net_addr_apply_url_types(&mut addr, url_types);
    let res = UrlAddr { addr, host };
    if failed {
        Err(UrlError::InvalidHost(res))
    } else {
        Ok(res)
    }
}

/// `net_addr_from_url_lookup`: a URL or plain address, resolving hostnames.
pub fn net_addr_from_url_lookup(string: &str, types: u32) -> Option<NetAddr> {
    let (host, url_types) = match net_addr_from_url(string) {
        Ok(url) => return Some(url.addr),
        Err(UrlError::NotUrl) => {
            // A string with an unsupported scheme is not a hostname either.
            if string.contains("://") {
                return None;
            }
            (
                String::from_utf8(str_truncate(string.as_bytes(), 128, usize::MAX))
                    .unwrap_or_default(),
                0,
            )
        }
        Err(UrlError::InvalidHost(url)) => (url.host, url.addr.type_),
    };
    let mut addr = net_host_lookup(&host, types).ok()?;
    net_addr_apply_url_types(&mut addr, url_types);
    Some(addr)
}

/// `net_addr_url_str`.
pub fn net_addr_url_str(addr: &NetAddr, add_port: bool) -> String {
    let scheme = if addr.type_ & NETTYPE_TW7 != 0 {
        "tw-0.7+udp://"
    } else if addr.type_ & NETTYPE_WEBSOCKET_TLS != 0 {
        "ddnet-20+wss://"
    } else if addr.type_ & (NETTYPE_WEBSOCKET_IPV4 | NETTYPE_WEBSOCKET_IPV6) != 0 {
        "ddnet-20+ws://"
    } else {
        ""
    };
    format!("{scheme}{}", net_addr_str(addr, add_port))
}

/// `net_addr_is_local`.
///
/// # Panics
/// On an address without any IPv4/IPv6 type, like the `dbg_assert` upstream.
pub fn net_addr_is_local(addr: &NetAddr) -> bool {
    let ip = &addr.ip;
    if addr.type_ & (NETTYPE_IPV4 | NETTYPE_WEBSOCKET_IPV4) != 0 {
        return ip[0] == 127
            || ip[0] == 10
            || (ip[0] == 192 && ip[1] == 168)
            || (ip[0] == 172 && (16..=31).contains(&ip[1]));
    }
    if addr.type_ & (NETTYPE_IPV6 | NETTYPE_WEBSOCKET_IPV6) != 0 {
        return (ip[0] == 0xfe && (0x80..=0xbf).contains(&ip[1]))
            || (0xfc..=0xfd).contains(&ip[0])
            || *ip == LOOPBACKADDR_IPV6;
    }
    panic!("unknown NETADDR type {}", addr.type_);
}

/// Error of [`net_host_lookup`] (`!= 0` upstream).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostLookupError;

impl fmt::Display for HostLookupError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("host lookup failed")
    }
}

impl std::error::Error for HostLookupError {}

/// `priv_net_extract`: splits `host[:port]` / `[ipv6][:port]`.
fn priv_net_extract(hostname: &[u8], max_host: usize) -> Option<(Vec<u8>, i32)> {
    let at = |p: usize| hostname.get(p).copied().unwrap_or(0);
    let mut port = 0;
    if at(0) == b'[' {
        let mut i = 1;
        while i < max_host && at(i) != 0 && at(i) != b']' {
            i += 1;
        }
        let host = hostname[1..i].to_vec();
        if at(i) != b']' {
            return None;
        }
        i += 1;
        if at(i) == b':' {
            port = strtol10(&hostname[(i + 1).min(hostname.len())..]).0 as i32;
        }
        Some((host, port))
    } else {
        let mut i = 0;
        while i < max_host - 1 && at(i) != 0 && at(i) != b':' {
            i += 1;
        }
        let host = hostname[..i].to_vec();
        if at(i) == b':' {
            port = strtol10(&hostname[(i + 1).min(hostname.len())..]).0 as i32;
        }
        Some((host, port))
    }
}

fn net_host_lookup_fallback(
    host: &[u8],
    types: u32,
    port: i32,
) -> Result<NetAddr, HostLookupError> {
    if host.eq_ignore_ascii_case(b"localhost") {
        let (type_, ip) = if types == NETTYPE_IPV6 {
            (NETTYPE_IPV6, LOOPBACKADDR_IPV6)
        } else {
            // TODO upstream: return both IPv4 and IPv6 address
            (NETTYPE_IPV4, LOOPBACKADDR_IPV4)
        };
        return Ok(NetAddr {
            type_,
            ip,
            port: port as u16,
        });
    }
    Err(HostLookupError)
}

/// `net_host_lookup`: resolves `host[:port]` with the system resolver and
/// returns the first address of the requested family (`types` is
/// `NETTYPE_IPV4`, `NETTYPE_IPV6` or anything else for both; the websocket
/// bits are ignored). The port is taken from the string, not resolved.
pub fn net_host_lookup(hostname: &str, types: u32) -> Result<NetAddr, HostLookupError> {
    let types = types & !(NETTYPE_WEBSOCKET_IPV4 | NETTYPE_WEBSOCKET_IPV6);
    let (host, port) = priv_net_extract(hostname.as_bytes(), 256).ok_or(HostLookupError)?;
    let Ok(host_str) = std::str::from_utf8(&host) else {
        return net_host_lookup_fallback(&host, types, port);
    };
    let first = (host_str, 0u16).to_socket_addrs().ok().and_then(|mut it| {
        it.find(|sa| match sa.ip() {
            IpAddr::V4(_) => types != NETTYPE_IPV6,
            IpAddr::V6(_) => types != NETTYPE_IPV4,
        })
    });
    let Some(sa) = first else {
        return net_host_lookup_fallback(&host, types, port);
    };
    let mut addr = NETADDR_ZEROED;
    match sa.ip() {
        IpAddr::V4(ip) => {
            addr.type_ = NETTYPE_IPV4;
            addr.ip[..4].copy_from_slice(&ip.octets());
        }
        IpAddr::V6(ip) => {
            addr.type_ = NETTYPE_IPV6;
            addr.ip = ip.octets();
        }
    }
    addr.port = port as u16;
    Ok(addr)
}
