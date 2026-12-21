//! Differential tests: `renet-net` against the original C++ networking
//! (base/net.cpp, engine/shared/network*.cpp, stun.cpp) compiled from
//! vendor/ddnet with the hooks of `cpp/net.cpp`.

use std::collections::VecDeque;
use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::sync::{Arc, Mutex, MutexGuard};

use renet_net::addr::*;
use renet_net::network::*;
use renet_net::random::{NetEnv, RandomSource};
use renet_net::ringbuffer::RingBuffer;
use renet_net::socket::{NetSocket, RECV_PACKETSIZE};
use renet_net::stun::{StunData, stun_message_parse};
use renet_net::time::ManualClock;
use renet_net::{ConnState, NetClient};
use renet_parity::Rng;

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
struct CAddr {
    type_: c_uint,
    ip: [u8; 16],
    port: u16,
}

impl From<NetAddr> for CAddr {
    fn from(a: NetAddr) -> Self {
        CAddr {
            type_: a.type_,
            ip: a.ip,
            port: a.port,
        }
    }
}
impl From<CAddr> for NetAddr {
    fn from(a: CAddr) -> Self {
        NetAddr {
            type_: a.type_,
            ip: a.ip,
            port: a.port,
        }
    }
}

unsafe extern "C" {
    fn cpp_net_fake(on: c_int, seed: u64);
    fn cpp_net_set_time(now: i64);
    fn cpp_net_set_config(timeout: c_int, protection: c_int, resend_per_sec: c_int);
    fn cpp_net_push_recv(addr: *const CAddr, data: *const u8, size: c_int);
    fn cpp_net_take_sent(out: *mut u8, cap: c_int) -> c_int;

    fn cpp_net_addr_from_str(s: *const c_char, out: *mut CAddr) -> c_int;
    fn cpp_net_addr_str(a: *const CAddr, add_port: c_int, out: *mut c_char, size: c_int);
    fn cpp_net_addr_url_str(a: *const CAddr, add_port: c_int, out: *mut c_char, size: c_int);
    fn cpp_net_addr_from_url(
        s: *const c_char,
        out: *mut CAddr,
        host: *mut c_char,
        host_size: c_int,
    ) -> c_int;
    fn cpp_net_addr_comp(a: *const CAddr, b: *const CAddr) -> c_int;
    fn cpp_net_addr_comp_noport(a: *const CAddr, b: *const CAddr) -> c_int;
    fn cpp_net_addr_is_local(a: *const CAddr) -> c_int;
    fn cpp_net_host_lookup(s: *const c_char, out: *mut CAddr, types: c_int) -> c_int;
    fn cpp_net_addr_from_url_lookup(s: *const c_char, out: *mut CAddr, types: c_int) -> c_int;

    fn cpp_net_chunk_header_pack(
        flags: c_int,
        size: c_int,
        seq: c_int,
        split: c_int,
        out: *mut u8,
    ) -> c_int;
    fn cpp_net_chunk_header_unpack(data: *mut u8, split: c_int, out: *mut c_int) -> c_int;
    fn cpp_net_is_seq_in_backroom(seq: c_int, ack: c_int) -> c_int;
    fn cpp_net_unpack_packet(
        buf: *mut u8,
        size: c_int,
        allow_decomp: c_int,
        want_tokens: c_int,
        info: *mut c_int,
        data: *mut u8,
        extra: *mut u8,
    ) -> c_int;
    fn cpp_net_send_packet(
        addr: *const CAddr,
        flags: c_int,
        ack: c_int,
        num_chunks: c_int,
        data: *const u8,
        size: c_int,
        token: c_int,
        sixup: c_int,
    );
    fn cpp_net_send_control_msg(
        addr: *const CAddr,
        ack: c_int,
        ctrl: c_int,
        extra: *const u8,
        extra_size: c_int,
        token: c_int,
        sixup: c_int,
    );
    fn cpp_net_send_control_msg_token7(
        addr: *const CAddr,
        token: c_uint,
        ack: c_int,
        ctrl: c_int,
        my_token: c_uint,
        extended: c_int,
    );
    fn cpp_net_send_connless(
        addr: *const CAddr,
        data: *const u8,
        size: c_int,
        extended: c_int,
        extra: *const u8,
    );
    fn cpp_net_send_connless_token7(
        addr: *const CAddr,
        data: *const u8,
        size: c_int,
        token: c_int,
        resp: c_int,
    );

    fn cpp_net_stun_parse(
        msg: *const u8,
        size: c_int,
        secret: *const u8,
        success: *mut c_int,
        addr: *mut CAddr,
    ) -> c_int;

    fn cpp_net_rb_new() -> *mut c_void;
    fn cpp_net_rb_free(p: *mut c_void);
    fn cpp_net_rb_alloc(p: *mut c_void, size: c_int, tag: c_int) -> c_int;
    fn cpp_net_rb_pop(p: *mut c_void) -> c_int;
    fn cpp_net_rb_tags(p: *mut c_void, out: *mut c_int) -> c_int;

    fn cpp_net_client_new() -> *mut c_void;
    fn cpp_net_client_free(p: *mut c_void);
    fn cpp_net_client_open(p: *mut c_void, bind: *const CAddr) -> c_int;
    fn cpp_net_client_connect(p: *mut c_void, addrs: *const CAddr, num: c_int);
    fn cpp_net_client_connect7(p: *mut c_void, addrs: *const CAddr, num: c_int);
    fn cpp_net_client_disconnect(p: *mut c_void, reason: *const c_char);
    fn cpp_net_client_update(p: *mut c_void);
    fn cpp_net_client_flush(p: *mut c_void) -> c_int;
    fn cpp_net_client_state(p: *mut c_void) -> c_int;
    fn cpp_net_client_conn_state(p: *mut c_void) -> c_int;
    fn cpp_net_client_error(p: *mut c_void, out: *mut c_char, size: c_int);
    fn cpp_net_client_conn_info(p: *mut c_void, out: *mut c_int);
    fn cpp_net_client_got_problems(p: *mut c_void, max_latency: i64) -> c_int;
    fn cpp_net_client_send(
        p: *mut c_void,
        flags: c_int,
        data: *const u8,
        size: c_int,
        addr: *const CAddr,
        extra: *const u8,
    );
    fn cpp_net_client_recv(
        p: *mut c_void,
        sixup: c_int,
        info: *mut c_int,
        addr: *mut CAddr,
        data: *mut u8,
        extra: *mut u8,
    ) -> c_int;
    fn cpp_net_client_feed_stun(p: *mut c_void, addr: *const CAddr);
    fn cpp_net_client_connectivity(p: *mut c_void, net_type: c_int, out: *mut CAddr) -> c_int;
}

/// The C++ side has global state (hooks, fake clock), so the tests take turns.
static LOCK: Mutex<()> = Mutex::new(());
fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn cstr(buf: &[c_char]) -> String {
    unsafe { CStr::from_ptr(buf.as_ptr()) }
        .to_string_lossy()
        .into_owned()
}

/// Captured packets: (addr, data).
type Sent = Vec<(NetAddr, Vec<u8>)>;

fn cpp_take_sent() -> Sent {
    let mut buf = vec![0u8; 1 << 22];
    let n = unsafe { cpp_net_take_sent(buf.as_mut_ptr(), buf.len() as c_int) };
    assert!(n >= 0);
    let mut out = Vec::new();
    let mut p = 0usize;
    while p < n as usize {
        let mut a = CAddr::default();
        unsafe {
            std::ptr::copy_nonoverlapping(buf[p..].as_ptr(), &mut a as *mut CAddr as *mut u8, 24)
        };
        p += 24;
        let len = u32::from_le_bytes(buf[p..p + 4].try_into().unwrap()) as usize;
        p += 4;
        out.push((a.into(), buf[p..p + len].to_vec()));
        p += len;
    }
    out
}

/// The same deterministic byte stream as `cpp_net_random_fill_hook`.
struct LcgRandom(Mutex<u64>);
impl RandomSource for LcgRandom {
    fn fill(&self, buf: &mut [u8]) {
        let mut s = self.0.lock().unwrap();
        for b in buf {
            *s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            *b = (*s >> 56) as u8;
        }
    }
}

/// A socket that records what is sent and returns queued datagrams.
#[derive(Default)]
struct FakeSocket {
    sent: Mutex<Sent>,
    incoming: Mutex<VecDeque<(NetAddr, Vec<u8>)>>,
}
impl NetSocket for FakeSocket {
    fn socket_type(&self) -> u32 {
        NETTYPE_IPV4
    }
    fn send(&self, addr: &NetAddr, data: &[u8]) -> i32 {
        self.sent.lock().unwrap().push((*addr, data.to_vec()));
        data.len() as i32
    }
    fn recv(&self, buf: &mut [u8; RECV_PACKETSIZE]) -> Option<(usize, NetAddr)> {
        let mut q = self.incoming.lock().unwrap();
        let (a, d) = loop {
            let (a, d) = q.pop_front()?;
            // net_udp_recv skips empty datagrams
            if !d.is_empty() {
                break (a, d);
            }
        };
        let n = d.len().min(RECV_PACKETSIZE);
        buf[..n].copy_from_slice(&d[..n]);
        Some((n, a))
    }
}
impl FakeSocket {
    fn take(&self) -> Sent {
        std::mem::take(&mut *self.sent.lock().unwrap())
    }
}

fn v4(a: u8, b: u8, c: u8, d: u8, port: u16) -> NetAddr {
    let mut ip = [0u8; 16];
    ip[..4].copy_from_slice(&[a, b, c, d]);
    NetAddr {
        type_: NETTYPE_IPV4,
        ip,
        port,
    }
}

// ---------------------------------------------------------------- addresses

fn addr_strings(rng: &mut Rng) -> Vec<String> {
    let mut v: Vec<String> = [
        "",
        "1",
        "1.2.3",
        "1.2.3.4",
        "1.2.3.4:",
        "1.2.3.4:0",
        "1.2.3.4:8303",
        "1.2.3.4:65535",
        "1.2.3.4:65536",
        "1.2.3.4:080",
        "01.2.3.4",
        "0.0.0.0",
        "255.255.255.255",
        "256.1.1.1",
        "1.2.3.4 ",
        " 1.2.3.4",
        "1.2.3.4:8303x",
        "1.2.3.4.5",
        "1..3.4",
        "-1.2.3.4",
        "1.2.3.4:-1",
        "127.0.0.1:8303",
        "00.1.1.1",
        "1.2.3.00",
        "[::]",
        "[::1]",
        "[::1]:8303",
        "[::1]:",
        "[::1]x",
        "[::1]:8303x",
        "[::1",
        "[]",
        "[1:2:3:4:5:6:7:8]",
        "[1:2:3:4:5:6:7:8:9]",
        "[1::2::3]",
        "[::ffff:1.2.3.4]",
        "[::ffff:1.2.3.04]",
        "[fe80::1%eth0]",
        "[2001:db8::1]:65535",
        "[2001:db8::1]:65536",
        "[2001:DB8:0:0:1:0:0:1]",
        "[00001::]",
        "[0001::]",
        "[:1::]",
        "[1::2:]",
        "[::1]:01",
        "localhost",
        "localhost:8303",
        "[g::]",
        "[ ::1]",
        "[1:2:3:4:5:6:1.2.3.4]",
        "1.2.3.4:8303:1",
        "[::1]::8303",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    v.push(format!("[{}]", "1".repeat(130)));
    v.push(format!("[::{}]", "0".repeat(126)));
    for _ in 0..300 {
        let mut s = String::new();
        if rng.below(2) == 0 {
            for i in 0..4 {
                if i > 0 {
                    s.push('.');
                }
                s.push_str(&match rng.below(6) {
                    0 => "0".to_string(),
                    1 => format!("0{}", rng.below(10)),
                    2 => rng.below(300).to_string(),
                    _ => rng.below(256).to_string(),
                });
            }
        } else {
            s.push('[');
            let groups = 1 + rng.below(9);
            for i in 0..groups {
                if i > 0 {
                    s.push(':');
                }
                match rng.below(5) {
                    0 => {}
                    1 => s.push('0'),
                    _ => s.push_str(&format!("{:x}", rng.below(0x10000))),
                }
            }
            s.push(']');
        }
        match rng.below(4) {
            0 => {}
            1 => s.push_str(&format!(":{}", rng.below(70000))),
            2 => s.push(':'),
            _ => s.push(['x', ' ', '/'][rng.below(3) as usize]),
        }
        v.push(s);
    }
    v
}

fn random_addr(rng: &mut Rng) -> NetAddr {
    let mut a = NetAddr {
        type_: [
            NETTYPE_IPV4,
            NETTYPE_IPV6,
            NETTYPE_WEBSOCKET_IPV4,
            NETTYPE_WEBSOCKET_IPV6,
            NETTYPE_IPV4 | NETTYPE_TW7,
            NETTYPE_IPV6 | NETTYPE_TW7,
            NETTYPE_WEBSOCKET_IPV4 | NETTYPE_WEBSOCKET_TLS,
        ][rng.below(7) as usize],
        ..Default::default()
    };
    for b in a.ip.iter_mut() {
        *b = match rng.below(4) {
            0 | 1 => 0,
            2 => rng.below(256) as u8,
            _ => [127, 10, 192, 168, 172, 16, 0xfe, 0x80, 0xfc, 0xfd, 1][rng.below(11) as usize],
        };
    }
    if rng.below(3) == 0 {
        for i in 0..8 {
            if rng.below(2) == 0 {
                a.ip[i * 2] = 0;
                a.ip[i * 2 + 1] = 0;
            }
        }
    }
    a.port = rng.below(65536) as u16;
    a
}

#[test]
fn addr_from_str_and_str() {
    let _g = lock();
    let mut rng = Rng::new(1);
    let strings = addr_strings(&mut rng);
    let (mut n, mut diff) = (0, 0);
    for s in &strings {
        let cs = CString::new(s.as_str()).unwrap();
        let mut ca = CAddr::default();
        let cr = unsafe { cpp_net_addr_from_str(cs.as_ptr(), &mut ca) };
        let r = net_addr_from_str(s);
        n += 1;
        let same = match &r {
            Ok(a) => cr == 0 && NetAddr::from(ca) == *a,
            Err(_) => cr != 0,
        };
        if !same {
            diff += 1;
            eprintln!(
                "from_str {s:?}: rust {r:?} cpp {cr} {:?}",
                NetAddr::from(ca)
            );
        }
    }
    // formatting, comparison, locality on random addresses
    let mut prev = random_addr(&mut rng);
    for _ in 0..2000 {
        let a = random_addr(&mut rng);
        for add_port in [false, true] {
            let mut buf = [0 as c_char; 128];
            unsafe { cpp_net_addr_str(&a.into(), add_port as c_int, buf.as_mut_ptr(), 128) };
            n += 1;
            if cstr(&buf) != net_addr_str(&a, add_port) {
                diff += 1;
                eprintln!(
                    "addr_str {a:?}: {} vs {}",
                    cstr(&buf),
                    net_addr_str(&a, add_port)
                );
            }
            unsafe { cpp_net_addr_url_str(&a.into(), add_port as c_int, buf.as_mut_ptr(), 128) };
            n += 1;
            if cstr(&buf) != net_addr_url_str(&a, add_port) {
                diff += 1;
            }
        }
        let b = if rng.below(3) == 0 {
            a
        } else if rng.below(2) == 0 {
            NetAddr {
                port: a.port.wrapping_add(1),
                ..a
            }
        } else {
            prev
        };
        let c = unsafe { cpp_net_addr_comp(&a.into(), &b.into()) };
        let cn = unsafe { cpp_net_addr_comp_noport(&a.into(), &b.into()) };
        n += 3;
        if c.signum() != net_addr_comp(&a, &b).signum() {
            diff += 1;
        }
        if cn.signum() != net_addr_comp_noport(&a, &b).signum() {
            diff += 1;
        }
        if (unsafe { cpp_net_addr_is_local(&a.into()) } != 0) != net_addr_is_local(&a) {
            diff += 1;
        }
        // round trip through the string form
        if a.type_ & (NETTYPE_IPV4 | NETTYPE_IPV6) != 0 {
            let s = net_addr_str(
                &NetAddr {
                    type_: a.type_ & (NETTYPE_IPV4 | NETTYPE_IPV6),
                    ..a
                },
                true,
            );
            let cs = CString::new(s.as_str()).unwrap();
            let mut ca = CAddr::default();
            let cr = unsafe { cpp_net_addr_from_str(cs.as_ptr(), &mut ca) };
            n += 1;
            match net_addr_from_str(&s) {
                Ok(r) if cr == 0 && NetAddr::from(ca) == r => {}
                r => {
                    diff += 1;
                    eprintln!("roundtrip {s}: {r:?} vs {cr}");
                }
            }
        }
        prev = a;
    }
    eprintln!("net addr from_str/str/comp/is_local: {n} comparisons, {diff} differences");
    assert_eq!(diff, 0);
}

#[test]
fn addr_from_url() {
    let _g = lock();
    let mut rng = Rng::new(2);
    let mut urls: Vec<String> = [
        "tw-0.6+udp://1.2.3.4",
        "tw-0.6+udp://1.2.3.4:8303",
        "tw-0.7+udp://1.2.3.4:8303",
        "ddnet-20+ws://1.2.3.4:8303",
        "ddnet-20+wss://[::1]:8303",
        "ddnet-20+ws://example.com:8303",
        "ddnet-20+wss://example.com",
        "tw-0.6+udp://example.com",
        "tw-0.7+udp://user@1.2.3.4:8303",
        "tw-0.6+udp://a@b@1.2.3.4",
        "tw-0.6+udp://@1.2.3.4",
        "tw-0.6+udp://@@1.2.3.4",
        "tw-0.6+udp://1.2.3.4/path",
        "tw-0.6+udp://1.2.3.4:8303?x",
        "tw-0.6+udp://1.2.3.4#frag",
        "tw-0.6+udp://",
        "ws://1.2.3.4",
        "1.2.3.4",
        "tw-0.6+udp:/1.2.3.4",
        "TW-0.6+UDP://1.2.3.4",
        "tw-0.6+udp://[::1]",
        "tw-0.6+udp://[::1]:1/x@y",
        "tw-0.6+udp://x/@1.2.3.4",
        "ddnet-20+ws://[fe80::1]:65535",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    urls.push(format!("tw-0.6+udp://{}", "a".repeat(200)));
    urls.push(format!("tw-0.6+udp://{}é", "a".repeat(126)));
    let strings = addr_strings(&mut rng);
    for _ in 0..200 {
        let scheme = [
            "tw-0.6+udp://",
            "tw-0.7+udp://",
            "ddnet-20+ws://",
            "ddnet-20+wss://",
            "x://",
        ][rng.below(5) as usize];
        let s = &strings[rng.below(strings.len() as u64) as usize];
        urls.push(format!("{scheme}{s}"));
    }
    let (mut n, mut diff) = (0, 0);
    for u in &urls {
        let cs = CString::new(u.as_str()).unwrap();
        let mut ca = CAddr::default();
        let mut host = [0 as c_char; 128];
        let cr = unsafe { cpp_net_addr_from_url(cs.as_ptr(), &mut ca, host.as_mut_ptr(), 128) };
        let r = net_addr_from_url(u);
        n += 1;
        let same = match &r {
            Ok(ua) => cr == 0 && NetAddr::from(ca) == ua.addr && cstr(&host) == ua.host,
            Err(UrlError::NotUrl) => cr > 0,
            Err(UrlError::InvalidHost(ua)) => {
                cr < 0
                    && NetAddr::from(ca).type_ == ua.addr.type_
                    && NetAddr::from(ca).ip == ua.addr.ip
                    && cstr(&host) == ua.host
            }
        };
        if !same {
            diff += 1;
            eprintln!(
                "url {u:?}: rust {r:?} cpp {cr} {:?} {:?}",
                NetAddr::from(ca),
                cstr(&host)
            );
        }
    }
    // lookups that need no DNS: numeric hosts, localhost, bad schemes
    for s in [
        "1.2.3.4",
        "1.2.3.4:8303",
        "[::1]:8303",
        "localhost",
        "localhost:8303",
        "tw-0.7+udp://localhost:8303",
        "ddnet-20+ws://localhost:80",
        "ws://1.2.3.4",
        "[::1",
        "127.1",
    ] {
        for types in [NETTYPE_IPV4, NETTYPE_IPV6, NETTYPE_ALL] {
            let cs = CString::new(s).unwrap();
            let mut ca = CAddr::default();
            let cr = unsafe { cpp_net_host_lookup(cs.as_ptr(), &mut ca, types as c_int) };
            let r = net_host_lookup(s, types);
            n += 1;
            let same = match r {
                Ok(a) => cr == 0 && NetAddr::from(ca) == a,
                Err(_) => cr != 0,
            };
            if !same {
                diff += 1;
                eprintln!(
                    "lookup {s:?} {types}: {r:?} vs {cr} {:?}",
                    NetAddr::from(ca)
                );
            }
            let mut ca = CAddr::default();
            let cr = unsafe { cpp_net_addr_from_url_lookup(cs.as_ptr(), &mut ca, types as c_int) };
            let r = net_addr_from_url_lookup(s, types);
            n += 1;
            let same = match r {
                Some(a) => cr != 0 && NetAddr::from(ca) == a,
                None => cr == 0,
            };
            if !same {
                diff += 1;
                eprintln!(
                    "url lookup {s:?} {types}: {r:?} vs {cr} {:?}",
                    NetAddr::from(ca)
                );
            }
        }
    }
    eprintln!("net addr url/lookup: {n} comparisons, {diff} differences");
    assert_eq!(diff, 0);
}

// ------------------------------------------------------- headers and packets

#[test]
fn chunk_headers() {
    let _g = lock();
    let mut rng = Rng::new(3);
    let (mut n, mut diff) = (0, 0);
    for split in [4u32, 6] {
        for _ in 0..5000 {
            let h = NetChunkHeader {
                flags: rng.below(4) as i32,
                size: rng.below(1 << (split + 6)) as i32,
                sequence: rng.below(1024) as i32,
            };
            let mut a = [0u8; 3];
            let mut b = [0u8; 3];
            let la = h.pack(&mut a, split);
            let lb = unsafe {
                cpp_net_chunk_header_pack(
                    h.flags,
                    h.size,
                    h.sequence,
                    split as c_int,
                    b.as_mut_ptr(),
                )
            };
            n += 1;
            if la as c_int != lb || a[..la] != b[..la] {
                diff += 1;
            }
            let mut raw = [
                rng.below(256) as u8,
                rng.below(256) as u8,
                rng.below(256) as u8,
            ];
            let (uh, ul) = NetChunkHeader::unpack(&raw, split);
            let mut out = [0 as c_int; 3];
            let cl = unsafe {
                cpp_net_chunk_header_unpack(raw.as_mut_ptr(), split as c_int, out.as_mut_ptr())
            };
            n += 1;
            if ul as c_int != cl || [uh.flags, uh.size, uh.sequence] != out {
                diff += 1;
            }
        }
    }
    for seq in 0..1024 {
        for ack in (0..1024).step_by(7) {
            n += 1;
            if is_seq_in_backroom(seq, ack)
                != (unsafe { cpp_net_is_seq_in_backroom(seq, ack) } != 0)
            {
                diff += 1;
            }
        }
    }
    eprintln!("net chunk headers/backroom: {n} comparisons, {diff} differences");
    assert_eq!(diff, 0);
}

/// Random connection-packet payloads: chunk streams, compressible text, noise.
fn random_payload(rng: &mut Rng, max: usize) -> Vec<u8> {
    let len = rng.below(max as u64 + 1) as usize;
    match rng.below(3) {
        0 => rng.bytes(len),
        1 => (0..len)
            .map(|i| b"aaaabbbccd\0\0\0\0"[(i + rng.below(2) as usize) % 14])
            .collect(),
        _ => {
            let mut v = Vec::new();
            while v.len() + 8 < len {
                let size = rng.below(6) as i32;
                let h = NetChunkHeader {
                    flags: rng.below(4) as i32,
                    size,
                    sequence: rng.below(1024) as i32,
                };
                let mut hb = [0u8; 3];
                let l = h.pack(&mut hb, 4);
                v.extend_from_slice(&hb[..l]);
                v.extend((0..size).map(|_| rng.below(4) as u8));
            }
            v
        }
    }
}

#[test]
fn packets_send_and_unpack() {
    let _g = lock();
    unsafe { cpp_net_fake(1, 0) };
    let mut rng = Rng::new(4);
    let sock = FakeSocket::default();
    let addr = v4(10, 0, 0, 1, 8303);
    let (mut n, mut diff) = (0, 0);
    let mut wire: Vec<Vec<u8>> = Vec::new();
    for _ in 0..3000 {
        let sixup = rng.below(2) == 0;
        let control = rng.below(4) == 0;
        let mut flags = if control { NET_PACKETFLAG_CONTROL } else { 0 };
        if rng.below(3) == 0 {
            flags |= NET_PACKETFLAG_RESEND;
        }
        let num_chunks = if control { 0 } else { rng.below(256) as i32 };
        if !control && num_chunks == 0 && flags & NET_PACKETFLAG_RESEND == 0 {
            flags |= NET_PACKETFLAG_RESEND;
        }
        let data = if control {
            let mut d = vec![rng.below(6) as u8];
            d.extend(random_payload(&mut rng, 40));
            d
        } else {
            random_payload(&mut rng, NET_CHUNKDATA_SIZE - 4)
        };
        let token = [
            NET_SECURITY_TOKEN_UNKNOWN,
            NET_SECURITY_TOKEN_UNSUPPORTED,
            rng.next_u64() as i32,
        ][rng.below(3) as usize];
        let ack = rng.below(1024) as i32;
        let mut p = PacketConstruct {
            flags,
            ack,
            num_chunks,
            data_size: data.len() as i32,
            ..Default::default()
        };
        p.chunk_data[..data.len()].copy_from_slice(&data);
        send_packet(&sock, &addr, &mut p, token, sixup);
        unsafe {
            cpp_net_send_packet(
                &addr.into(),
                flags,
                ack,
                num_chunks,
                data.as_ptr(),
                data.len() as c_int,
                token,
                sixup as c_int,
            )
        };
        n += 1;
        let (r, c) = (sock.take(), cpp_take_sent());
        if r != c {
            diff += 1;
        } else {
            wire.push(r[0].1.clone());
        }
    }
    // control messages and connless packets
    for _ in 0..500 {
        let extra = {
            let n = rng.below(30) as usize;
            rng.bytes(n)
        };
        let (ack, ctrl, token, sixup) = (
            rng.below(1024) as i32,
            rng.below(6) as i32,
            rng.next_u64() as i32,
            rng.below(2) == 0,
        );
        send_control_msg(&sock, &addr, ack, ctrl, &extra, token, sixup);
        unsafe {
            cpp_net_send_control_msg(
                &addr.into(),
                ack,
                ctrl,
                extra.as_ptr(),
                extra.len() as c_int,
                token,
                sixup as c_int,
            )
        };
        let (t1, t2, ext) = (
            rng.next_u64() as u32,
            rng.next_u64() as u32,
            rng.below(2) == 0,
        );
        send_control_msg_with_token7(&sock, &addr, t1, ack, ctrl, t2, ext);
        unsafe { cpp_net_send_control_msg_token7(&addr.into(), t1, ack, ctrl, t2, ext as c_int) };
        let data = {
            let n = rng.below(NET_MAX_CONNLESS_PAYLOAD as u64 + 1) as usize;
            rng.bytes(n)
        };
        let ex: [u8; 4] = rng.bytes(4).try_into().unwrap();
        send_packet_connless(&sock, &addr, &data, ext, &ex);
        unsafe {
            cpp_net_send_connless(
                &addr.into(),
                data.as_ptr(),
                data.len() as c_int,
                ext as c_int,
                ex.as_ptr(),
            )
        };
        let data = &data[..data.len().min(NET_MAX_PACKETSIZE - 9)];
        send_packet_connless_with_token7(&sock, &addr, data, t1 as i32, t2 as i32);
        unsafe {
            cpp_net_send_connless_token7(
                &addr.into(),
                data.as_ptr(),
                data.len() as c_int,
                t1 as i32,
                t2 as i32,
            )
        };
        let (r, c) = (sock.take(), cpp_take_sent());
        n += 4;
        if r != c {
            diff += 1;
        }
        wire.extend(r.into_iter().map(|p| p.1));
    }
    eprintln!("net packet send: {n} comparisons, {diff} differences");
    let send_diff = diff;

    // unpack: valid packets, corruptions of them, and noise
    let mut corpus = wire.clone();
    for w in &wire {
        let mut m = w.clone();
        match rng.below(5) {
            0 => {
                let i = rng.below(m.len() as u64) as usize;
                m[i] ^= 1 << rng.below(8);
            }
            1 => m.truncate(rng.below(m.len() as u64) as usize),
            2 => m[0] = rng.below(256) as u8,
            3 => m[2] = rng.below(256) as u8,
            _ => m.extend({
                let n = rng.below(8) as usize;
                rng.bytes(n)
            }),
        }
        m.truncate(1400);
        corpus.push(m);
    }
    for _ in 0..2000 {
        let len = rng.below(1402) as usize;
        corpus.push(rng.bytes(len));
    }
    for _ in 0..300 {
        let mut m = {
            let n = rng.below(40) as usize + 3;
            rng.bytes(n)
        };
        m[0] = (NET_PACKETFLAG_CONTROL << 2) as u8 | (rng.below(4) as u8);
        m[2] = 0;
        if m.len() > 3 {
            m[3] = rng.below(6) as u8;
        }
        corpus.push(m);
    }
    let (mut un, mut udiff) = (0, 0);
    for buf in &corpus {
        for sixup_in in [false, true] {
            for (allow, want) in [(true, true), (false, true), (true, false)] {
                let mut packet = PacketConstruct::default();
                let mut sixup = sixup_in;
                let r = unpack_packet(buf, &mut packet, &mut sixup, allow, want);
                let mut info = [sixup_in as c_int, 0, 0, 0, 0, 0, 0, 0];
                let mut data = [0u8; 1400];
                let mut extra = [0u8; 4];
                let mut b = buf.clone();
                let cr = unsafe {
                    cpp_net_unpack_packet(
                        b.as_mut_ptr(),
                        b.len() as c_int,
                        allow as c_int,
                        want as c_int,
                        info.as_mut_ptr(),
                        data.as_mut_ptr(),
                        extra.as_mut_ptr(),
                    )
                };
                un += 1;
                let same = match r {
                    Err(_) => {
                        cr != 0
                            && info[0] == sixup as c_int
                            && info[6] == NET_SECURITY_TOKEN_UNKNOWN
                    }
                    Ok(i) => {
                        cr == 0
                            && info[0] == sixup as c_int
                            && info[1] == packet.flags
                            && info[2] == packet.ack
                            && info[3] == packet.num_chunks
                            && info[4] == packet.data_size
                            && data[..packet.data_size as usize] == *packet.data()
                            && i.response_token == info[6]
                            && i.security_token.is_none_or(|t| t == info[5])
                            && info[7] == i.decompressed as c_int
                            && (packet.flags & NET_PACKETFLAG_EXTENDED == 0
                                || extra == packet.extra_data)
                    }
                };
                if !same {
                    udiff += 1;
                    if udiff < 10 {
                        eprintln!(
                            "unpack {:?}: rust {r:?} {packet:?} cpp {cr} {info:?}",
                            &buf[..buf.len().min(16)]
                        );
                    }
                }
            }
        }
    }
    eprintln!(
        "net packet unpack: {un} comparisons ({} inputs), {udiff} differences",
        corpus.len()
    );
    unsafe { cpp_net_fake(0, 0) };
    assert_eq!(send_diff + udiff, 0);
}

#[test]
fn stun_parse() {
    let _g = lock();
    let mut rng = Rng::new(5);
    let secret: [u8; 12] = rng.bytes(12).try_into().unwrap();
    let data = StunData { secret };
    let (mut n, mut diff) = (0, 0);
    for _ in 0..5000 {
        let mut m = vec![
            0x01,
            if rng.below(4) == 0 { 0x11 } else { 0x01 },
            0,
            0,
            0x21,
            0x12,
            0xA4,
            0x42,
        ];
        m.extend_from_slice(&secret);
        let nattr = rng.below(4);
        for _ in 0..nattr {
            let (ty, val): (u16, Vec<u8>) = match rng.below(5) {
                0 => (0x0020, {
                    let mut v = vec![0, 1];
                    v.extend(rng.bytes(6));
                    v
                }),
                1 => (0x0020, {
                    let mut v = vec![0, 2];
                    v.extend(rng.bytes(18));
                    v
                }),
                2 => (0x8022, {
                    let n = rng.below(12) as usize * 4;
                    rng.bytes(n)
                }),
                3 => (0x0009, rng.bytes(8)),
                _ => (rng.below(0x10000) as u16, {
                    let n = rng.below(24) as usize;
                    rng.bytes(n)
                }),
            };
            m.extend_from_slice(&ty.to_be_bytes());
            m.extend_from_slice(&(val.len() as u16).to_be_bytes());
            m.extend_from_slice(&val);
        }
        let len = (m.len() - 20) as u16;
        m[2..4].copy_from_slice(&len.to_be_bytes());
        match rng.below(8) {
            0 => {
                let i = rng.below(m.len() as u64) as usize;
                m[i] = rng.below(256) as u8;
            }
            1 => m.truncate(rng.below(m.len() as u64 + 1) as usize),
            2 => m.extend({
                let n = rng.below(5) as usize;
                rng.bytes(n)
            }),
            _ => {}
        }
        let mut ok = 0;
        let mut ca = CAddr::default();
        let cr = unsafe {
            cpp_net_stun_parse(
                m.as_ptr(),
                m.len() as c_int,
                secret.as_ptr(),
                &mut ok,
                &mut ca,
            )
        };
        let r = stun_message_parse(&m, &data);
        n += 1;
        let same = match r {
            None => cr != 0,
            Some(resp) => cr == 0 && (ok != 0) == resp.success && NetAddr::from(ca) == resp.addr,
        };
        if !same {
            diff += 1;
        }
    }
    eprintln!("net stun parse: {n} comparisons, {diff} differences");
    assert_eq!(diff, 0);
}

#[test]
fn resend_ring_buffer() {
    let _g = lock();
    let mut rng = Rng::new(6);
    let (mut n, mut diff) = (0, 0);
    for round in 0..20 {
        let c = unsafe { cpp_net_rb_new() };
        let mut r: RingBuffer<i32> = RingBuffer::new(NET_CONN_BUFFERSIZE);
        for tag in 0..3000 {
            if rng.below(3) != 0 {
                let size = match round % 3 {
                    0 => rng.below(1024),
                    1 => rng.below(64),
                    _ => [0, 1, 23, 24, 25, 1023][rng.below(6) as usize],
                } as usize;
                let a = r.allocate(NET_CHUNKRESEND_SIZE + size, tag).is_some();
                let b = unsafe { cpp_net_rb_alloc(c, size as c_int, tag) } >= 0;
                n += 1;
                if a != b {
                    diff += 1;
                }
            } else {
                let a = r.pop_first();
                let b = unsafe { cpp_net_rb_pop(c) } != 0;
                n += 1;
                if a != b {
                    diff += 1;
                }
            }
            let mut tags = [0 as c_int; 2000];
            let k = unsafe { cpp_net_rb_tags(c, tags.as_mut_ptr()) } as usize;
            n += 1;
            if r.iter().copied().collect::<Vec<_>>() != tags[..k] {
                diff += 1;
            }
        }
        unsafe { cpp_net_rb_free(c) };
    }
    eprintln!("net resend ring buffer: {n} comparisons, {diff} differences");
    assert_eq!(diff, 0);
}

// ------------------------------------------------- CNetClient state machine

const FREQ: i64 = 1_000_000_000;

fn conn_state_index(s: ConnState) -> c_int {
    match s {
        ConnState::Offline => 0,
        ConnState::WantToken => 1,
        ConnState::Connect => 2,
        ConnState::Pending => 3,
        ConnState::Online => 4,
        ConnState::Error => 5,
    }
}

/// The C++ and the Rust `CNetClient`, fed the same packets and clock.
struct Pair {
    cpp: *mut c_void,
    rust: NetClient,
    sock: Arc<FakeSocket>,
    clock: Arc<ManualClock>,
    now: i64,
    sixup: bool,
    n: usize,
    diff: usize,
    sent_packets: usize,
    chunks: usize,
    /// Every packet the clients sent (Rust side), for the server model.
    last_sent: Sent,
    trace: Vec<String>,
    /// (state, sixup, error prefix) combinations reached, for coverage.
    seen: std::collections::BTreeSet<String>,
}

impl Pair {
    fn new(seed: u64, timeout: i32, resend_per_sec: i32) -> Pair {
        unsafe {
            cpp_net_fake(1, seed);
            cpp_net_set_config(timeout, 1000, resend_per_sec);
        }
        let now = 5000 * FREQ;
        unsafe { cpp_net_set_time(now) };
        let clock = Arc::new(ManualClock::new(now));
        let env = NetEnv {
            clock: clock.clone(),
            random: Arc::new(LcgRandom(Mutex::new(seed))),
        };
        let cpp = unsafe { cpp_net_client_new() };
        let bind = v4(127, 0, 0, 1, 0);
        assert_eq!(unsafe { cpp_net_client_open(cpp, &bind.into()) }, 1);
        let sock = Arc::new(FakeSocket::default());
        let mut rust = NetClient::new(env);
        rust.config_mut().conn_timeout = timeout;
        rust.config_mut().conn_timeout_protection = 1000;
        rust.config_mut().conn_resend_requests_per_second = resend_per_sec;
        rust.open_with_socket(sock.clone());
        let mut p = Pair {
            cpp,
            rust,
            sock,
            clock,
            now,
            sixup: false,
            n: 0,
            diff: 0,
            sent_packets: 0,
            chunks: 0,
            last_sent: Vec::new(),
            trace: Vec::new(),
            seen: Default::default(),
        };
        p.compare("open");
        p
    }

    fn mismatch(&mut self, what: &str, detail: String) {
        self.diff += 1;
        if self.diff <= 5 {
            eprintln!(
                "MISMATCH at {what}: {detail}\n  trace: {:?}",
                &self.trace[self.trace.len().saturating_sub(12)..]
            );
        }
    }

    fn compare(&mut self, what: &str) {
        self.trace.push(what.to_string());
        let (r, c) = (self.sock.take(), cpp_take_sent());
        self.n += 1;
        self.sent_packets += r.len();
        if r != c {
            self.mismatch(what, format!("sent rust {r:?}\n cpp {c:?}"));
        }
        self.last_sent = r;
        let mut info = [0 as c_int; 7];
        unsafe { cpp_net_client_conn_info(self.cpp, info.as_mut_ptr()) };
        let conn = self.rust.connection();
        let rinfo = [
            conn.seq_sequence(),
            conn.ack_sequence(),
            conn.peer_ack_sequence(),
            conn.security_token,
            conn.token,
            conn.sixup as c_int,
            conn.resend_buffer_len() as c_int,
        ];
        let mut err = [0 as c_char; 256];
        unsafe { cpp_net_client_error(self.cpp, err.as_mut_ptr(), 256) };
        let cstate = (
            unsafe { cpp_net_client_state(self.cpp) },
            unsafe { cpp_net_client_conn_state(self.cpp) },
            cstr(&err),
        );
        let rstate = (
            self.rust.state(),
            conn_state_index(conn.state()),
            self.rust.error_string().to_string(),
        );
        let err_kind: String = rstate.2.chars().take(12).collect();
        self.seen.insert(format!(
            "{:?}/{}/{}",
            conn.state(),
            if conn.sixup { "0.7" } else { "0.6" },
            if !err_kind.is_empty()
                && !["Timeout", "Too weak con", "Kicked by ad"].contains(&err_kind.as_str())
            {
                "<other>"
            } else {
                &err_kind
            }
        ));
        if rinfo[6] > 0 {
            self.seen.insert(format!(
                "resend buffer used/{}",
                if conn.sixup { "0.7" } else { "0.6" }
            ));
        }
        let cp =
            [FREQ / 2, 3 * FREQ].map(|l| unsafe { cpp_net_client_got_problems(self.cpp, l) } != 0);
        let rp = [FREQ / 2, 3 * FREQ].map(|l| self.rust.got_problems(l));
        self.n += 3;
        if info != rinfo {
            self.mismatch(what, format!("conn info rust {rinfo:?} cpp {info:?}"));
        }
        if cstate != rstate {
            self.mismatch(what, format!("state rust {rstate:?} cpp {cstate:?}"));
        }
        if cp != rp {
            self.mismatch(what, format!("got_problems rust {rp:?} cpp {cp:?}"));
        }
    }

    fn advance(&mut self, dt: i64) {
        self.now += dt;
        self.clock.set(self.now);
        unsafe { cpp_net_set_time(self.now) };
    }

    fn push(&mut self, from: NetAddr, data: &[u8]) {
        unsafe { cpp_net_push_recv(&from.into(), data.as_ptr(), data.len() as c_int) };
        self.sock
            .incoming
            .lock()
            .unwrap()
            .push_back((from, data.to_vec()));
    }

    /// Receives until both report no more data, comparing every chunk.
    fn recv_all(&mut self) -> Vec<NetChunk> {
        let mut got = Vec::new();
        loop {
            let mut info = [0 as c_int; 4];
            let mut ca = CAddr::default();
            let mut data = [0u8; 1400];
            let mut extra = [0u8; 4];
            let cr = unsafe {
                cpp_net_client_recv(
                    self.cpp,
                    self.sixup as c_int,
                    info.as_mut_ptr(),
                    &mut ca,
                    data.as_mut_ptr(),
                    extra.as_mut_ptr(),
                )
            };
            let mut resp = 0x7E7E7E;
            let rr = self.rust.recv(&mut resp, self.sixup);
            self.n += 1;
            match (&rr, cr) {
                (None, 0) => {
                    if resp != info[3] {
                        self.mismatch(
                            "recv end",
                            format!("response token rust {resp} cpp {}", info[3]),
                        );
                    }
                    break;
                }
                (Some(ch), 1) => {
                    self.chunks += 1;
                    let cchunk = NetChunk {
                        client_id: info[0],
                        address: ca.into(),
                        flags: info[1],
                        data: data[..info[2] as usize].to_vec(),
                        extra_data: extra,
                    };
                    let mut rch = ch.clone();
                    if rch.flags & NETSENDFLAG_EXTENDED == 0 {
                        rch.extra_data = cchunk.extra_data;
                    }
                    if rch.client_id != -1 {
                        // the C++ fills the address of connection chunks too
                        rch.address = cchunk.address;
                    }
                    if rch != cchunk || resp != info[3] {
                        self.mismatch(
                            "recv",
                            format!("rust {ch:?} {resp}\n cpp {cchunk:?} {}", info[3]),
                        );
                    }
                    got.push(ch.clone());
                }
                _ => {
                    self.mismatch("recv", format!("rust {rr:?} cpp {cr}"));
                    break;
                }
            }
            if got.len() > 2000 {
                break;
            }
        }
        self.compare("recv");
        got
    }

    fn update(&mut self) {
        unsafe { cpp_net_client_update(self.cpp) };
        self.rust.update();
        self.compare("update");
    }

    fn flush(&mut self) {
        let c = unsafe { cpp_net_client_flush(self.cpp) };
        let r = self.rust.flush();
        self.n += 1;
        if c != r {
            self.mismatch("flush", format!("rust {r} cpp {c}"));
        }
        self.compare("flush");
    }

    fn send(&mut self, flags: i32, data: &[u8], addr: NetAddr, extra: [u8; 4]) {
        unsafe {
            cpp_net_client_send(
                self.cpp,
                flags,
                data.as_ptr(),
                data.len() as c_int,
                &addr.into(),
                extra.as_ptr(),
            )
        };
        let chunk = NetChunk {
            client_id: if flags & NETSENDFLAG_CONNLESS != 0 {
                -1
            } else {
                0
            },
            address: addr,
            flags,
            data: data.to_vec(),
            extra_data: extra,
        };
        self.rust.send(&chunk);
        self.compare(&format!("send {flags} {}", data.len()));
    }

    fn connect(&mut self, addrs: &[NetAddr], sixup: bool) {
        let ca: Vec<CAddr> = addrs.iter().map(|&a| a.into()).collect();
        self.sixup = sixup;
        if sixup {
            unsafe { cpp_net_client_connect7(self.cpp, ca.as_ptr(), ca.len() as c_int) };
            self.rust.connect7(addrs);
        } else {
            unsafe { cpp_net_client_connect(self.cpp, ca.as_ptr(), ca.len() as c_int) };
            self.rust.connect(addrs);
        }
        self.compare(if sixup { "connect7" } else { "connect" });
    }

    fn disconnect(&mut self, reason: Option<&str>) {
        let cs = reason.map(|r| CString::new(r).unwrap());
        unsafe {
            cpp_net_client_disconnect(
                self.cpp,
                cs.as_ref().map_or(std::ptr::null(), |c| c.as_ptr()),
            )
        };
        self.rust.disconnect(reason);
        self.compare("disconnect");
    }

    fn feed_stun(&mut self, addr: NetAddr) {
        unsafe { cpp_net_client_feed_stun(self.cpp, &addr.into()) };
        self.rust.feed_stun_server(addr);
        self.compare("feed stun");
    }

    fn connectivity(&mut self) {
        for t in [NETTYPE_IPV4, NETTYPE_IPV6] {
            let mut ca = CAddr::default();
            let c = unsafe { cpp_net_client_connectivity(self.cpp, t as c_int, &mut ca) };
            let (r, ra) = self.rust.get_connectivity(t);
            let ri = r as c_int;
            self.n += 1;
            if c != ri || (ra.is_some() && ra != Some(ca.into())) {
                self.mismatch(
                    "connectivity",
                    format!("rust {r:?} {ra:?} cpp {c} {:?}", NetAddr::from(ca)),
                );
            }
        }
    }
}

impl Drop for Pair {
    fn drop(&mut self) {
        unsafe { cpp_net_client_free(self.cpp) };
    }
}

/// What a server would send, built with the packet functions (the server
/// uses the same `CNetBase::SendPacket`).
struct ServerModel {
    addr: NetAddr,
    sixup: bool,
    /// 0.6: the token the server hands out, `None` for an old server.
    token06: Option<i32>,
    /// 0.7: the client's token (from its token request), the server's token.
    client_token7: i32,
    server_token7: i32,
    seq: i32,
    sent_vital: Vec<(i32, Vec<u8>)>,
}

impl ServerModel {
    fn build(
        &self,
        flags: i32,
        ack: i32,
        chunks: &[(i32, i32, Vec<u8>)],
        wrong_token: bool,
    ) -> Vec<u8> {
        let sock = FakeSocket::default();
        let split = if self.sixup { 6 } else { 4 };
        let mut p = PacketConstruct {
            flags,
            ack,
            num_chunks: chunks.len() as i32,
            ..Default::default()
        };
        let mut at = 0usize;
        for (f, seq, data) in chunks {
            let h = NetChunkHeader {
                flags: *f,
                size: data.len() as i32,
                sequence: *seq,
            };
            at += h.pack(&mut p.chunk_data[at..], split);
            p.chunk_data[at..at + data.len()].copy_from_slice(data);
            at += data.len();
        }
        p.data_size = at as i32;
        let token = if self.sixup {
            self.client_token7 ^ wrong_token as i32
        } else {
            match self.token06 {
                Some(t) => t ^ wrong_token as i32,
                None => NET_SECURITY_TOKEN_UNSUPPORTED,
            }
        };
        send_packet(&sock, &self.addr, &mut p, token, self.sixup);
        sock.take().remove(0).1
    }

    fn control(&self, ctrl: i32, extra: &[u8], ack: i32) -> Vec<u8> {
        let sock = FakeSocket::default();
        let token = if self.sixup {
            self.client_token7
        } else {
            self.token06.unwrap_or(NET_SECURITY_TOKEN_UNSUPPORTED)
        };
        send_control_msg(&sock, &self.addr, ack, ctrl, extra, token, self.sixup);
        sock.take().remove(0).1
    }
}

fn random_reason(rng: &mut Rng) -> Vec<u8> {
    match rng.below(5) {
        0 => Vec::new(),
        1 => b"Kicked by admin\0".to_vec(),
        2 => {
            let mut v = {
                let n = rng.below(300) as usize;
                rng.bytes(n)
            };
            v.push(0);
            v
        }
        3 => "Ошибка: сервер полон\u{1}\u{7f}\0".as_bytes().to_vec(),
        _ => (0..rng.below(400))
            .map(|_| b"abc \t\n\xc3\xa9"[rng.below(8) as usize])
            .collect(),
    }
}

/// One random session: connect (0.6 with/without token or 0.7), exchange
/// chunks with losses, duplicates, reordering, resend requests, wrong
/// tokens/addresses, connless traffic, STUN, time jumps, close/timeout.
fn run_scenario(
    seed: u64,
    seen: &mut std::collections::BTreeSet<String>,
) -> (usize, usize, usize, usize) {
    let mut rng = Rng::new(seed);
    let timeout = [5, 10, 100][rng.below(3) as usize];
    let resend = [0, 10, 1000][rng.below(3) as usize];
    let mut p = Pair::new(seed, timeout, resend);
    let server_addr = v4(10, 0, 0, 1, 8303);
    let alt_addr = v4(10, 0, 0, 2, 8303);
    let stun_addr = v4(9, 9, 9, 9, 3478);
    let mut server = ServerModel {
        addr: server_addr,
        sixup: false,
        token06: None,
        client_token7: 0,
        server_token7: rng.next_u64() as i32,
        seq: 0,
        sent_vital: Vec::new(),
    };
    let mut stun_secret: Option<[u8; 12]> = None;
    let mut connected_once = false;

    if rng.below(3) == 0 {
        p.feed_stun(stun_addr);
    }
    let steps = 150 + rng.below(250);
    for _ in 0..steps {
        // learn from what the client sent
        for (to, data) in p.last_sent.clone() {
            if to == stun_addr && data.len() == 20 {
                stun_secret = Some(data[8..20].try_into().unwrap());
            }
            if server.sixup
                && to.ip == server_addr.ip
                && to.port == server_addr.port
                && data.len() >= 7 + 5
                && data[0] >> 2 & 1 == 1
                && data[7] == 5
            {
                // 0.7 token request: the client's token follows the control byte
                server.client_token7 = to_security_token(&data[8..]);
            }
        }
        let conn_state = p.rust.connection().state();
        let client_seq = p.rust.connection().seq_sequence();
        let good_ack = (client_seq - rng.below(4) as i32).rem_euclid(NET_MAX_SEQUENCE);
        let ack = match rng.below(10) {
            0 => rng.below(1024) as i32,
            1 => client_seq,
            _ => good_ack,
        };
        match rng.below(100) {
            0..=14 => {
                let dt = match rng.below(10) {
                    0 => rng.below(20 * FREQ as u64) as i64,
                    1 if rng.below(4) == 0 => (timeout as i64 + 1) * FREQ,
                    _ => rng.below(FREQ as u64 * 7 / 10) as i64,
                };
                p.advance(dt);
                p.update();
            }
            15..=19 => {
                if conn_state == ConnState::Offline {
                    let sixup = rng.below(3) == 0;
                    server.sixup = sixup;
                    server.token06 = if rng.below(3) == 0 {
                        None
                    } else {
                        Some(rng.next_u64() as i32)
                    };
                    server.seq = 0;
                    server.sent_vital.clear();
                    let addrs: Vec<NetAddr> = match rng.below(3) {
                        0 => vec![server_addr],
                        1 => vec![alt_addr, server_addr],
                        _ => vec![server_addr, v4(10, 0, 0, 3, 1)],
                    };
                    let addrs: Vec<NetAddr> = if sixup {
                        addrs
                            .iter()
                            .map(|a| NetAddr {
                                type_: a.type_ | NETTYPE_TW7,
                                ..*a
                            })
                            .collect()
                    } else {
                        addrs
                    };
                    if sixup {
                        server.addr = NetAddr {
                            type_: NETTYPE_IPV4 | NETTYPE_TW7,
                            ..server_addr
                        };
                    } else {
                        server.addr = server_addr;
                    }
                    p.connect(&addrs, sixup);
                    connected_once = true;
                }
            }
            20..=27 => {
                // handshake answers
                let raw_from = server_addr;
                if server.sixup {
                    if rng.below(2) == 0 {
                        let sock = FakeSocket::default();
                        send_control_msg_with_token7(
                            &sock,
                            &server.addr,
                            server.client_token7 as u32,
                            0,
                            5,
                            server.server_token7 as u32,
                            rng.below(2) == 0,
                        );
                        let d = sock.take().remove(0).1;
                        p.push(raw_from, &d);
                    } else {
                        let d = server.control(NET_CTRLMSG_CONNECTACCEPT, &[], 0);
                        p.push(raw_from, &d);
                    }
                } else {
                    let mut extra = Vec::new();
                    if let Some(t) = server.token06 {
                        extra.extend_from_slice(&SECURITY_TOKEN_MAGIC);
                        extra.extend_from_slice(&t.to_be_bytes());
                    }
                    if rng.below(5) == 0 {
                        extra.truncate(rng.below(extra.len() as u64 + 1) as usize);
                    }
                    // the accept is sent before the token is known: no token appended
                    let sock = FakeSocket::default();
                    send_control_msg(
                        &sock,
                        &server.addr,
                        0,
                        NET_CTRLMSG_CONNECTACCEPT,
                        &extra,
                        NET_SECURITY_TOKEN_UNSUPPORTED,
                        false,
                    );
                    let d = sock.take().remove(0).1;
                    let from = if rng.below(6) == 0 {
                        alt_addr
                    } else {
                        raw_from
                    };
                    p.push(from, &d);
                }
                p.recv_all();
            }
            28..=55 => {
                // a data packet from the server
                let mut chunks = Vec::new();
                let mut total = 0;
                for _ in 0..1 + rng.below(4) {
                    let vital = rng.below(3) != 0;
                    let size = if rng.below(10) == 0 {
                        rng.below(600)
                    } else {
                        rng.below(40)
                    } as usize;
                    total += size + 3;
                    if total > NET_CHUNKDATA_SIZE - 8 {
                        break;
                    }
                    let data = rng.bytes(size);
                    if vital {
                        let seq = match rng.below(12) {
                            0 => (server.seq + 2) % NET_MAX_SEQUENCE,
                            1 if !server.sent_vital.is_empty() => {
                                let i = rng.below(server.sent_vital.len() as u64) as usize;
                                server.sent_vital[i].0
                            }
                            _ => {
                                server.seq = (server.seq + 1) % NET_MAX_SEQUENCE;
                                server.seq
                            }
                        };
                        server.sent_vital.push((seq, data.clone()));
                        chunks.push((NET_CHUNKFLAG_VITAL, seq, data));
                    } else {
                        chunks.push((0, 0, data));
                    }
                }
                let flags = if rng.below(8) == 0 {
                    NET_PACKETFLAG_RESEND
                } else {
                    0
                };
                let d = server.build(flags, ack, &chunks, rng.below(15) == 0);
                let from = if rng.below(15) == 0 {
                    alt_addr
                } else {
                    server_addr
                };
                if rng.below(6) == 0 {
                    // reorder: deliver after another packet
                    let d2 = server.build(0, ack, &[(0, 0, rng.bytes(5))], false);
                    p.push(from, &d2);
                }
                p.push(from, &d);
                if rng.below(10) == 0 {
                    p.push(from, &d); // duplicate
                }
                p.recv_all();
            }
            56..=57 => {
                // a burst of resend requests that do not ack anything new
                if p.rust.connection().state() == ConnState::Online {
                    for _ in 0..rng.below(3) {
                        p.send(NETSENDFLAG_VITAL, &rng.bytes(8), NetAddr::default(), [0; 4]);
                    }
                }
                for _ in 0..2 + rng.below(5) {
                    p.advance(rng.below(FREQ as u64 / 4) as i64);
                    let old_ack = p.rust.connection().peer_ack_sequence();
                    let d = server.build(NET_PACKETFLAG_RESEND, old_ack, &[], false);
                    p.push(server_addr, &d);
                    p.recv_all();
                    if rng.below(2) == 0 {
                        p.update();
                    }
                }
            }
            58..=59 => {
                // resend request or keepalive
                let d = if rng.below(2) == 0 {
                    server.build(NET_PACKETFLAG_RESEND, ack, &[], false)
                } else {
                    server.control(NET_CTRLMSG_KEEPALIVE, &[], ack)
                };
                p.push(server_addr, &d);
                p.recv_all();
            }
            60..=74 => {
                // the client sends
                let vital = rng.below(3) != 0;
                let size = if rng.below(8) == 0 {
                    rng.below(1024)
                } else {
                    rng.below(60)
                } as usize;
                let mut flags = if vital { NETSENDFLAG_VITAL } else { 0 };
                if rng.below(3) == 0 {
                    flags |= NETSENDFLAG_FLUSH;
                }
                p.send(flags, &rng.bytes(size), NetAddr::default(), [0; 4]);
            }
            75..=78 => p.flush(),
            79..=82 => {
                // connectionless traffic in both directions
                match rng.below(5) {
                    0 => {
                        let mut d = vec![0xff; 6];
                        d.extend({
                            let n = rng.below(50) as usize;
                            rng.bytes(n)
                        });
                        p.push(alt_addr, &d);
                    }
                    1 => {
                        let mut d = b"xe".to_vec();
                        d.extend({
                            let n = 4 + rng.below(50) as usize;
                            rng.bytes(n)
                        });
                        p.push(alt_addr, &d);
                    }
                    2 => {
                        let sock = FakeSocket::default();
                        if rng.below(2) == 0 {
                            send_packet_connless_with_token7(
                                &sock,
                                &alt_addr,
                                &{
                                    let n = rng.below(40) as usize;
                                    rng.bytes(n)
                                },
                                rng.next_u64() as i32,
                                rng.next_u64() as i32,
                            );
                        } else {
                            send_control_msg_with_token7(
                                &sock,
                                &alt_addr,
                                rng.next_u64() as u32,
                                0,
                                5,
                                rng.next_u64() as u32,
                                false,
                            );
                        }
                        let d = sock.take().remove(0).1;
                        p.push(alt_addr, &d);
                    }
                    3 => {
                        let extended = rng.below(2) == 0;
                        p.send(
                            NETSENDFLAG_CONNLESS | if extended { NETSENDFLAG_EXTENDED } else { 0 },
                            &{
                                let n = rng.below(80) as usize;
                                rng.bytes(n)
                            },
                            alt_addr,
                            [1, 2, 3, 4],
                        );
                    }
                    _ => {
                        let mut to = NetAddr {
                            type_: NETTYPE_IPV4 | NETTYPE_TW7,
                            ..alt_addr
                        };
                        if rng.below(3) == 0 {
                            to = NetAddr {
                                type_: NETTYPE_IPV4 | NETTYPE_TW7 | NETTYPE_LINK_BROADCAST,
                                ip: [0; 16],
                                port: 8303,
                            };
                        }
                        p.send(
                            NETSENDFLAG_CONNLESS,
                            &{
                                let n = rng.below(80) as usize;
                                rng.bytes(n)
                            },
                            to,
                            [0; 4],
                        );
                    }
                }
                p.recv_all();
            }
            83..=85 => {
                // noise and corrupted packets
                let mut d = if rng.below(2) == 0 {
                    server.build(
                        0,
                        ack,
                        &[(NET_CHUNKFLAG_VITAL, server.seq, rng.bytes(10))],
                        false,
                    )
                } else {
                    {
                        let n = rng.below(30) as usize;
                        rng.bytes(n)
                    }
                };
                if !d.is_empty() {
                    let i = rng.below(d.len() as u64) as usize;
                    d[i] ^= 1 << rng.below(8);
                }
                p.push(server_addr, &d);
                p.recv_all();
            }
            86..=88 => {
                // STUN responses
                if let Some(secret) = stun_secret {
                    let mut m = vec![
                        0x01,
                        if rng.below(4) == 0 { 0x11 } else { 0x01 },
                        0,
                        12,
                        0x21,
                        0x12,
                        0xA4,
                        0x42,
                    ];
                    m.extend_from_slice(&secret);
                    m.extend_from_slice(&[0x00, 0x20, 0, 8, 0, 1]);
                    m.extend(rng.bytes(6));
                    p.push(stun_addr, &m);
                    p.recv_all();
                }
                p.connectivity();
            }
            89..=91 => {
                if rng.below(4) == 0 || conn_state != ConnState::Online {
                    let reason =
                        String::from_utf8_lossy(&random_reason(&mut rng)).replace('\0', "");
                    p.disconnect(if rng.below(4) == 0 {
                        None
                    } else {
                        Some(&reason)
                    });
                }
            }
            92..=94 => {
                // the server closes the connection
                if rng.below(3) == 0 {
                    let d = server.control(NET_CTRLMSG_CLOSE, &random_reason(&mut rng), ack);
                    p.push(server_addr, &d);
                    p.recv_all();
                }
            }
            _ => {
                p.advance(rng.below(FREQ as u64 * 2) as i64);
                p.update();
                p.recv_all();
            }
        }
    }
    let _ = connected_once;
    seen.append(&mut p.seen);
    (p.n, p.diff, p.sent_packets, p.chunks)
}

#[test]
fn client_state_machine_replay() {
    let _g = lock();
    let (mut n, mut diff, mut sent, mut chunks) = (0, 0, 0, 0);
    let scenarios = 120;
    let mut seen = std::collections::BTreeSet::new();
    for seed in 0..scenarios {
        let (a, b, c, d) = run_scenario(1000 + seed, &mut seen);
        if b != 0 {
            eprintln!("scenario {seed}: {b} differences");
        }
        n += a;
        diff += b;
        sent += c;
        chunks += d;
    }
    unsafe { cpp_net_fake(0, 0) };
    eprintln!("net CNetClient replay states reached: {seen:?}");
    eprintln!(
        "net CNetClient replay: {scenarios} scenarios, {n} comparisons ({sent} packets sent, {chunks} chunks received), {diff} differences"
    );
    assert_eq!(diff, 0);
}

// ------------------------------------------- live test against DDNet-Server

trait LiveClient {
    fn update(&mut self);
    fn recv(&mut self, sixup: bool) -> Option<NetChunk>;
    fn send(&mut self, chunk: &NetChunk);
    fn state(&self) -> i32;
}

impl LiveClient for NetClient {
    fn update(&mut self) {
        NetClient::update(self)
    }
    fn recv(&mut self, sixup: bool) -> Option<NetChunk> {
        let mut t = 0;
        NetClient::recv(self, &mut t, sixup)
    }
    fn send(&mut self, chunk: &NetChunk) {
        NetClient::send(self, chunk);
    }
    fn state(&self) -> i32 {
        NetClient::state(self)
    }
}

struct CppClient(*mut c_void);
impl LiveClient for CppClient {
    fn update(&mut self) {
        unsafe { cpp_net_client_update(self.0) }
    }
    fn recv(&mut self, sixup: bool) -> Option<NetChunk> {
        let mut info = [0 as c_int; 4];
        let mut ca = CAddr::default();
        let mut data = [0u8; 1400];
        let mut extra = [0u8; 4];
        let r = unsafe {
            cpp_net_client_recv(
                self.0,
                sixup as c_int,
                info.as_mut_ptr(),
                &mut ca,
                data.as_mut_ptr(),
                extra.as_mut_ptr(),
            )
        };
        (r != 0).then(|| NetChunk {
            client_id: info[0],
            address: ca.into(),
            flags: info[1],
            data: data[..info[2] as usize].to_vec(),
            extra_data: extra,
        })
    }
    fn send(&mut self, chunk: &NetChunk) {
        unsafe {
            cpp_net_client_send(
                self.0,
                chunk.flags,
                chunk.data.as_ptr(),
                chunk.data.len() as c_int,
                &chunk.address.into(),
                chunk.extra_data.as_ptr(),
            )
        }
    }
    fn state(&self) -> i32 {
        unsafe { cpp_net_client_state(self.0) }
    }
}
impl Drop for CppClient {
    fn drop(&mut self) {
        unsafe { cpp_net_client_free(self.0) }
    }
}

fn server_binary() -> Option<std::path::PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(t) = std::env::var("CARGO_TARGET_DIR") {
        dirs.push(std::path::PathBuf::from(t).join("debug"));
    }
    if let Ok(exe) = std::env::current_exe() {
        // <target>/debug/deps/<test>
        if let Some(d) = exe.parent().and_then(|d| d.parent()) {
            dirs.push(d.to_path_buf());
        }
    }
    dirs.into_iter()
        .map(|d| d.join("renet-server/DDNet-Server"))
        .find(|p| p.exists())
}

struct Server(std::process::Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn start_server(bin: &std::path::Path) -> (Server, u16) {
    let port = std::net::UdpSocket::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let dir = bin.parent().unwrap();
    let child = std::process::Command::new(bin)
        .current_dir(dir)
        .arg(format!(
            "sv_port {port}; sv_register 0; bindaddr 127.0.0.1; sv_sixup 1; sv_max_clients_per_ip 4"
        ))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .expect("start DDNet-Server");
    // Wait until the server has bound its port: a 0.7 token request is sent
    // only once (CNetConnection does not repeat it), so it must not be lost.
    let start = std::time::Instant::now();
    while std::net::UdpSocket::bind(("127.0.0.1", port)).is_ok()
        && start.elapsed() < std::time::Duration::from_secs(20)
    {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    std::thread::sleep(std::time::Duration::from_millis(200));
    (Server(child), port)
}

/// `CClient::SendInfo` for one connection: NETMSG_CLIENTVER then NETMSG_INFO.
fn info_chunks(sixup: bool) -> Vec<NetChunk> {
    use renet_protocol::{ex, system, uuid, version};
    use renet_shared::packer::Packer;
    let mut out = Vec::new();
    // CMsgPacker MsgVer(NETMSG_CLIENTVER, true): AddInt(1) + uuid, then the payload
    let mut p = Packer::new();
    p.add_int(1);
    uuid::global_uuid_manager().pack_uuid(ex::NETMSG_CLIENTVER, &mut p);
    p.add_raw(&[0x42; 16]); // m_ConnectionId
    p.add_int(version::DDNET_VERSION_NUMBER);
    p.add_string(&format!(
        "{} {} ({})",
        version::GAME_NAME,
        version::GAME_RELEASE_VERSION,
        version::GIT_SHORTREV_HASH.unwrap()
    ));
    out.push(NetChunk {
        client_id: 0,
        flags: NETSENDFLAG_VITAL,
        data: p.data().to_vec(),
        ..Default::default()
    });
    let mut p = Packer::new();
    p.add_int((system::NETMSG_INFO << 1) | 1);
    if sixup {
        p.add_string_ex(version::GAME_NETVERSION7.as_bytes(), 128, true);
        p.add_string("");
        p.add_int(version::CLIENT_VERSION7);
    } else {
        p.add_string(version::GAME_NETVERSION);
        p.add_string("");
    }
    out.push(NetChunk {
        client_id: 0,
        flags: NETSENDFLAG_VITAL | NETSENDFLAG_FLUSH,
        data: p.data().to_vec(),
        ..Default::default()
    });
    out
}

/// Connects, sends the info and returns the (msg id, system, data) of
/// everything the server sends until it has been quiet for 500 ms after the
/// map change.
fn live_session(
    client: &mut dyn LiveClient,
    sixup: bool,
    map_change_id: i32,
) -> Result<Vec<(i32, bool, Vec<u8>)>, String> {
    let start = std::time::Instant::now();
    while client.state() != NETSTATE_ONLINE {
        if start.elapsed() > std::time::Duration::from_secs(15) {
            return Err(format!("not online after 15 s (state {})", client.state()));
        }
        client.update();
        while client.recv(sixup).is_some() {}
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    for c in info_chunks(sixup) {
        client.send(&c);
    }
    let mut msgs = Vec::new();
    let mut map_changed_at: Option<std::time::Instant> = None;
    let mut last_msg = std::time::Instant::now();
    loop {
        client.update();
        while let Some(chunk) = client.recv(sixup) {
            if chunk.client_id != 0 {
                continue;
            }
            let mut u = renet_shared::packer::Unpacker::new(&chunk.data);
            let msg = u.get_int();
            let (id, sys) = (msg >> 1, msg & 1 != 0);
            if sys && id == map_change_id {
                map_changed_at = Some(std::time::Instant::now());
            }
            msgs.push((id, sys, chunk.data.clone()));
            last_msg = std::time::Instant::now();
        }
        if map_changed_at.is_some() && last_msg.elapsed() > std::time::Duration::from_millis(500) {
            return Ok(msgs);
        }
        if start.elapsed() > std::time::Duration::from_secs(20) {
            return Err(format!(
                "no map change after 20 s, got {:?}",
                msgs.iter().map(|m| (m.0, m.1)).collect::<Vec<_>>()
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

#[test]
fn live_server_connect_and_info() {
    let _g = lock();
    let Some(bin) = server_binary() else {
        eprintln!("net live test SKIPPED: DDNet-Server not built (cargo build -p renet-server)");
        return;
    };
    unsafe {
        cpp_net_fake(0, 0);
        // the config defaults (g_Config is zero-initialised in the shim)
        cpp_net_set_config(100, 1000, 10);
    }
    let (mut n, mut diff) = (0, 0);
    for sixup in [false, true] {
        let (_server, port) = start_server(&bin);
        let mut addr = v4(127, 0, 0, 1, port);
        if sixup {
            addr.type_ |= NETTYPE_TW7;
        }
        let map_change = if sixup {
            renet_protocol::system7::NETMSG_MAP_CHANGE
        } else {
            renet_protocol::system::NETMSG_MAP_CHANGE
        };

        let mut cpp = CppClient(unsafe { cpp_net_client_new() });
        assert_eq!(
            unsafe { cpp_net_client_open(cpp.0, &v4(127, 0, 0, 1, 0).into()) },
            1
        );
        let ca = [CAddr::from(addr)];
        unsafe {
            if sixup {
                cpp_net_client_connect7(cpp.0, ca.as_ptr(), 1)
            } else {
                cpp_net_client_connect(cpp.0, ca.as_ptr(), 1)
            }
        }
        let c = live_session(&mut cpp, sixup, map_change);
        unsafe { cpp_net_client_disconnect(cpp.0, c"bye".as_ptr()) };

        let mut rust = NetClient::default();
        assert!(rust.open(v4(127, 0, 0, 1, 0)));
        if sixup {
            rust.connect7(&[addr])
        } else {
            rust.connect(&[addr])
        }
        let r = live_session(&mut rust, sixup, map_change);
        if r.is_err() {
            eprintln!("rust conn: {:?}", rust.connection());
        }
        rust.disconnect(Some("bye"));

        let r = r
            .unwrap_or_else(|e| panic!("rust client ({}): {e}", if sixup { "0.7" } else { "0.6" }));
        let c =
            c.unwrap_or_else(|e| panic!("C++ client ({}): {e}", if sixup { "0.7" } else { "0.6" }));
        let ids = |v: &Vec<(i32, bool, Vec<u8>)>| v.iter().map(|m| (m.0, m.1)).collect::<Vec<_>>();
        eprintln!(
            "net live {}: rust got {:?}, C++ got {:?}",
            if sixup { "0.7" } else { "0.6" },
            ids(&r),
            ids(&c)
        );
        assert!(
            r.iter().any(|m| m.1 && m.0 == map_change),
            "no NETMSG_MAP_CHANGE"
        );
        n += r.len().max(c.len());
        if r != c {
            diff += 1;
        }
    }
    eprintln!(
        "net live server sessions: 2 (0.6, 0.7), {n} messages compared, {diff} differing sessions"
    );
    assert_eq!(diff, 0);
}
