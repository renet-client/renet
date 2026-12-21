//! STUN (RFC 5389) binding requests: `engine/shared/stun.{h,cpp}`
//! (`StunMessagePrepare`, `StunMessageParse`) and `network_stun.cpp` (`CStun`).

use std::sync::Arc;

use crate::addr::{NETTYPE_IPV4, NETTYPE_IPV6, NetAddr, net_addr_comp, net_addr_str};
use crate::log::{Level, log};
use crate::random::{NetEnv, RandomSource};
use crate::socket::NetSocket;
use crate::time::time_freq;

/// `CStunData`: the transaction id of the last request.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StunData {
    pub secret: [u8; 12],
}

/// `StunMessagePrepare`: a new random transaction id and the 20-byte
/// binding request for it.
pub fn stun_message_prepare(random: &dyn RandomSource, data: &mut StunData) -> [u8; 20] {
    random.fill(&mut data.secret);
    let mut buf = [0u8; 20];
    // STUN Request Message Type 1: Binding, length 0, magic cookie 0x2112A442
    buf[..8].copy_from_slice(&[0x00, 0x01, 0x00, 0x00, 0x21, 0x12, 0xA4, 0x42]);
    buf[8..].copy_from_slice(&data.secret);
    buf
}

/// Result of [`stun_message_parse`] for a response to our request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StunResponse {
    /// Success response (else error response).
    pub success: bool,
    /// The XOR-MAPPED-ADDRESS (zeroed for error responses).
    pub addr: NetAddr,
}

/// `StunMessageParse`: `None` if the message is not a valid response to the
/// request of `data` (upstream returns `true`), including success responses
/// without an address.
pub fn stun_message_parse(msg: &[u8], data: &StunData) -> Option<StunResponse> {
    let mut addr = NetAddr::default();
    if msg.len() < 20 {
        return None;
    }
    let message_length = u16::from_be_bytes([msg[2], msg[3]]) as usize;
    // STUN Success/Error Response Type 1: Binding
    let parsed = msg[0] == 0x01
        && (msg[1] == 0x01 || msg[1] == 0x11)
        && msg.len() >= 20 + message_length
        && message_length.is_multiple_of(4)
        && msg[4..8] == [0x21, 0x12, 0xA4, 0x42]
        && msg[8..20] == data.secret;
    if !parsed {
        return None;
    }
    let success = msg[1] == 0x01;
    let size = 20 + message_length;
    let mut offset = 20;
    let mut found_addr = false;
    loop {
        if size == offset {
            break;
        } else if size < offset + 4 {
            return None;
        }
        let ty = u16::from_be_bytes([msg[offset], msg[offset + 1]]);
        let length = u16::from_be_bytes([msg[offset + 2], msg[offset + 3]]) as usize;
        if size < offset + 4 + length {
            return None;
        }
        if success && ty == 0x0020 {
            // XOR-MAPPED-ADDRESS
            if length < 4 {
                return None;
            }
            let family = msg[offset + 4 + 1];
            let port = u16::from_be_bytes([msg[offset + 4 + 2], msg[offset + 4 + 3]]) ^ 0x2112;
            let value = &msg[offset + 8..];
            if family == 0x01 {
                if length != 8 {
                    return None;
                }
                if !found_addr {
                    addr.type_ = NETTYPE_IPV4;
                    addr.ip[..4].copy_from_slice(&value[..4]);
                    xor_cookie(&mut addr.ip);
                    addr.port = port;
                    found_addr = true;
                }
            } else if family == 0x02 {
                if length != 20 {
                    return None;
                }
                if !found_addr {
                    addr.type_ = NETTYPE_IPV6;
                    addr.ip.copy_from_slice(&value[..16]);
                    xor_cookie(&mut addr.ip);
                    for (b, s) in addr.ip[4..].iter_mut().zip(data.secret) {
                        *b ^= s;
                    }
                    addr.port = port;
                    found_addr = true;
                }
            }
        } else if ty <= 0x7fff {
            // comprehension-required
            return None;
        }
        offset += 4 + length;
    }
    if success && !found_addr {
        return None;
    }
    Some(StunResponse { success, addr })
}

fn xor_cookie(ip: &mut [u8; 16]) {
    ip[0] ^= 0x21;
    ip[1] ^= 0x12;
    ip[2] ^= 0xA4;
    ip[3] ^= 0x42;
}

/// `CONNECTIVITY`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Connectivity {
    Unknown,
    Checking,
    Unreachable,
    Reachable,
    AddressKnown,
}

fn retry_wait_seconds(num_unsuccessful_tries: i32) -> i64 {
    1 << num_unsuccessful_tries.clamp(0, 9)
}

/// `CStun::CProtocol`.
struct StunProtocol {
    system: &'static str,
    stun: StunData,
    stun_server: Option<NetAddr>,
    addr: Option<NetAddr>,
    last_response: i64,
    next_try: i64,
    num_unsuccessful_tries: i32,
}

impl StunProtocol {
    fn new(index: usize, env: &NetEnv) -> Self {
        let mut stun = StunData::default();
        // Initialize the transaction id with random data.
        stun_message_prepare(&*env.random, &mut stun);
        StunProtocol {
            system: if index == 0 { "stun/6" } else { "stun/4" },
            stun,
            stun_server: None,
            addr: None,
            last_response: -1,
            next_try: -1,
            num_unsuccessful_tries: -1,
        }
    }

    fn feed_stun_server(&mut self, server: NetAddr, env: &NetEnv) {
        if let Some(cur) = self.stun_server
            && net_addr_comp(&cur, &server) == 0
        {
            return;
        }
        self.stun_server = Some(server);
        self.num_unsuccessful_tries = 0;
        self.refresh(env);
    }

    fn refresh(&mut self, env: &NetEnv) {
        self.next_try = env.time_get();
    }

    fn update(&mut self, socket: &dyn NetSocket, env: &NetEnv) {
        let now = env.time_get();
        let Some(server) = self.stun_server else {
            return;
        };
        if self.next_try == -1 || now < self.next_try {
            return;
        }
        self.next_try = now + retry_wait_seconds(self.num_unsuccessful_tries) * time_freq();
        self.num_unsuccessful_tries += 1;
        let buf = stun_message_prepare(&*env.random, &mut self.stun);
        if socket.send(&server, &buf) == -1 {
            log(Level::Debug, self.system, "couldn't send stun request");
        }
    }

    fn on_packet(&mut self, data: &[u8], env: &NetEnv) -> bool {
        if self.next_try < 0 || self.stun_server.is_none() {
            return false;
        }
        let Some(resp) = stun_message_parse(data, &self.stun) else {
            return false;
        };
        self.last_response = env.time_get();
        if !resp.success {
            self.addr = None;
            log(Level::Debug, self.system, "got error response");
            return true;
        }
        self.next_try = -1;
        self.num_unsuccessful_tries = -1;
        self.addr = Some(resp.addr);
        log(
            Level::Debug,
            self.system,
            &format!("got address: {}", net_addr_str(&resp.addr, true)),
        );
        true
    }

    fn connectivity(&self, env: &NetEnv) -> (Connectivity, Option<NetAddr>) {
        if self.stun_server.is_none() {
            return (Connectivity::Unknown, None);
        }
        let now = env.time_get();
        let have_tried_a_little = self.num_unsuccessful_tries >= 5
            && (self.last_response == -1 || now - self.last_response >= 30 * time_freq());
        if self.last_response == -1 && !have_tried_a_little {
            (Connectivity::Checking, None)
        } else if have_tried_a_little {
            (Connectivity::Unreachable, None)
        } else if let Some(addr) = self.addr {
            (Connectivity::AddressKnown, Some(addr))
        } else {
            (Connectivity::Reachable, None)
        }
    }
}

fn index_from_net_type(net_type: u32) -> Option<usize> {
    match net_type {
        NETTYPE_IPV6 => Some(0),
        NETTYPE_IPV4 => Some(1),
        _ => None,
    }
}

/// `CStun`: discovers the public address of the socket, per address family.
pub struct Stun {
    socket: Arc<dyn NetSocket>,
    protocols: [StunProtocol; 2],
    env: NetEnv,
}

impl std::fmt::Debug for Stun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Stun")
    }
}

impl Stun {
    pub fn new(socket: Arc<dyn NetSocket>, env: NetEnv) -> Self {
        let protocols = [StunProtocol::new(0, &env), StunProtocol::new(1, &env)];
        Stun {
            socket,
            protocols,
            env,
        }
    }

    /// `FeedStunServer`: ignored for other types than exactly IPv4/IPv6.
    pub fn feed_stun_server(&mut self, server: NetAddr) {
        if let Some(i) = index_from_net_type(server.type_) {
            self.protocols[i].feed_stun_server(server, &self.env);
        }
    }

    /// `Refresh`.
    pub fn refresh(&mut self) {
        for p in &mut self.protocols {
            p.refresh(&self.env);
        }
    }

    /// `Update`.
    pub fn update(&mut self) {
        for p in &mut self.protocols {
            p.update(&*self.socket, &self.env);
        }
    }

    /// `OnPacket`: `true` if the packet was a STUN response and is consumed.
    pub fn on_packet(&mut self, addr: &NetAddr, data: &[u8]) -> bool {
        match index_from_net_type(addr.type_) {
            Some(i) => self.protocols[i].on_packet(data, &self.env),
            None => false,
        }
    }

    /// `GetConnectivity`: the state and, for `AddressKnown`, the address.
    ///
    /// # Panics
    /// If `net_type` is not exactly `NETTYPE_IPV4` or `NETTYPE_IPV6`.
    pub fn get_connectivity(&self, net_type: u32) -> (Connectivity, Option<NetAddr>) {
        let i = index_from_net_type(net_type).expect("invalid nettype");
        self.protocols[i].connectivity(&self.env)
    }
}
