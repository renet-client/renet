//! `engine/shared/network_conn.cpp`: `CNetConnection`.

use std::sync::Arc;

use renet_shared::str::{
    copy_trunc as str_copy, copy_trunc_str as str_copy_string, sanitize_cc, utf8_check,
};
use renet_protocol::system7;

use crate::addr::NetAddr;
use crate::log::{Level, dbg_msg, log};
use crate::network::*;
use crate::random::NetEnv;
use crate::ringbuffer::RingBuffer;
use crate::socket::NetSocket;
use crate::time::time_freq;

/// The `g_Config` variables the connection reads (upstream reads them live
/// from the global config; here the owner keeps them up to date).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetConfig {
    /// `conn_timeout` (seconds).
    pub conn_timeout: i32,
    /// `conn_timeout_protection` (seconds).
    pub conn_timeout_protection: i32,
    /// `conn_resend_requests_per_second` (0 for no limit).
    pub conn_resend_requests_per_second: i32,
    /// `debug`.
    pub debug: i32,
}

impl Default for NetConfig {
    /// The defaults of `config_variables.h`.
    fn default() -> Self {
        NetConfig {
            conn_timeout: 100,
            conn_timeout_protection: 1000,
            conn_resend_requests_per_second: 10,
            debug: 0,
        }
    }
}

/// `CNetConnection::EState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ConnState {
    Offline,
    WantToken,
    Connect,
    Pending,
    Online,
    Error,
}

/// Size of `m_aErrorString`.
const ERROR_STRING_SIZE: usize = 256;

/// `CNetConnection`.
pub struct NetConnection {
    pub security_token: SecurityToken,
    pub(crate) sequence: u16,
    pub(crate) ack: u16,
    peer_ack: u16,
    state: ConnState,
    remote_closed: bool,
    block_close_msg: bool,
    pub(crate) unknown_seq: bool,

    buffer: RingBuffer<NetChunkResend>,

    last_update_time: i64,
    last_recv_time: i64,
    last_send_time: i64,
    last_resend_time: i64,
    resend_requested: bool,

    error_string: String,

    construct: PacketConstruct,

    connect_addrs: Vec<NetAddr>,
    peer_addr: NetAddr,
    socket: Option<Arc<dyn NetSocket>>,

    peer_addr_str: String,
    peer_addr_str_no_port: String,

    pub timeout_protected: bool,
    pub timeout_situation: bool,

    pub sixup: bool,
    pub token: SecurityToken,

    pub config: NetConfig,
    env: NetEnv,
}

impl std::fmt::Debug for NetConnection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NetConnection")
            .field("state", &self.state)
            .field("sequence", &self.sequence)
            .field("ack", &self.ack)
            .field("peer_ack", &self.peer_ack)
            .field("peer_addr", &self.peer_addr)
            .field("error", &self.error_string)
            .finish_non_exhaustive()
    }
}

/// Maximum number of addresses a connection can be initiated to.
pub const MAX_CONNECT_ADDRS: usize = 16;

impl NetConnection {
    /// A connection in its zero state; call [`init`](Self::init) before use.
    pub fn new(env: NetEnv) -> Self {
        let mut c = NetConnection {
            security_token: NET_SECURITY_TOKEN_UNKNOWN,
            sequence: 0,
            ack: 0,
            peer_ack: 0,
            state: ConnState::Offline,
            remote_closed: false,
            block_close_msg: false,
            unknown_seq: false,
            buffer: RingBuffer::new(NET_CONN_BUFFERSIZE),
            last_update_time: 0,
            last_recv_time: 0,
            last_send_time: 0,
            last_resend_time: 0,
            resend_requested: false,
            error_string: String::new(),
            construct: PacketConstruct::default(),
            connect_addrs: Vec::new(),
            peer_addr: NetAddr::default(),
            socket: None,
            peer_addr_str: String::new(),
            peer_addr_str_no_port: String::new(),
            timeout_protected: false,
            timeout_situation: false,
            sixup: false,
            token: -1,
            config: NetConfig::default(),
            env,
        };
        c.reset();
        c
    }

    fn now(&self) -> i64 {
        self.env.time_get()
    }

    fn socket(&self) -> &dyn NetSocket {
        self.socket
            .as_deref()
            .expect("CNetConnection used before Init")
    }

    fn is_peer_address(&self, addr: &NetAddr) -> bool {
        // While connecting, any of the addresses the connection was initiated to is accepted.
        if self.state != ConnState::Connect {
            return self.peer_addr == *addr;
        }
        self.connect_addrs.contains(addr)
    }

    fn set_peer_addr(&mut self, addr: &NetAddr) {
        self.peer_addr = *addr;
        self.peer_addr_str = addr.to_string_port(true);
        self.peer_addr_str_no_port = addr.to_string_port(false);
    }

    fn clear_peer_addr(&mut self) {
        self.peer_addr = NetAddr::default();
        self.peer_addr_str.clear();
        self.peer_addr_str_no_port.clear();
    }

    fn reset_stats(&mut self) {
        self.clear_peer_addr();
        self.last_update_time = 0;
    }

    /// `Reset`.
    pub fn reset(&mut self) {
        self.sequence = 0;
        self.ack = 0;
        self.peer_ack = 0;
        self.remote_closed = false;
        self.timeout_protected = false;
        self.timeout_situation = false;
        self.state = ConnState::Offline;
        self.token = -1;
        self.security_token = NET_SECURITY_TOKEN_UNKNOWN;
        self.sixup = false;
        self.last_send_time = 0;
        self.last_recv_time = 0;
        self.last_resend_time = 0;
        self.resend_requested = false;
        self.connect_addrs.clear();
        self.unknown_seq = false;
        self.buffer.clear();
        self.construct = PacketConstruct::default();
    }

    fn set_error(&mut self, s: &str) {
        self.error_string = str_copy_string(s, ERROR_STRING_SIZE);
    }

    /// `Init`.
    pub fn init(&mut self, socket: Arc<dyn NetSocket>, block_close_msg: bool) {
        self.reset();
        self.reset_stats();
        self.socket = Some(socket);
        self.block_close_msg = block_close_msg;
        self.error_string.clear();
    }

    fn ack_chunks(&mut self, ack: i32) {
        while let Some(first) = self.buffer.first() {
            if is_seq_in_backroom(self.buffer.get(first).sequence, ack) {
                self.buffer.pop_first();
            } else {
                break;
            }
        }
    }

    /// `SignalResend`.
    pub fn signal_resend(&mut self) {
        self.construct.flags |= NET_PACKETFLAG_RESEND;
    }

    /// `Flush`: sends the pending chunks (or a pending resend request).
    /// Returns the number of chunks sent.
    pub fn flush(&mut self) -> i32 {
        let num_chunks = self.construct.num_chunks;
        if num_chunks == 0 && self.construct.flags & NET_PACKETFLAG_RESEND == 0 {
            return 0;
        }
        self.construct.ack = self.ack as i32;
        let socket = self
            .socket
            .clone()
            .expect("CNetConnection used before Init");
        send_packet(
            &*socket,
            &self.peer_addr,
            &mut self.construct,
            self.security_token,
            self.sixup,
        );
        self.last_send_time = self.now();
        self.construct = PacketConstruct::default();
        num_chunks
    }

    fn queue_chunk_ex(&mut self, flags: i32, data: &[u8], sequence: i32) -> i32 {
        if self.state == ConnState::Offline || self.state == ConnState::Error {
            return -1;
        }
        // flush if there is no space for it
        if self.construct.data_size + data.len() as i32 + NET_MAX_CHUNKHEADERSIZE as i32
            > NET_CHUNKDATA_SIZE as i32 - 4
            || self.construct.num_chunks == NET_MAX_PACKET_CHUNKS
        {
            self.flush();
        }
        let header = NetChunkHeader {
            flags,
            size: data.len() as i32,
            sequence,
        };
        let mut at = self.construct.data_size as usize;
        at += header.pack(
            &mut self.construct.chunk_data[at..],
            if self.sixup { 6 } else { 4 },
        );
        self.construct.chunk_data[at..at + data.len()].copy_from_slice(data);
        at += data.len();
        self.construct.num_chunks += 1;
        self.construct.data_size = at as i32;

        if flags & NET_CHUNKFLAG_VITAL != 0 && flags & NET_CHUNKFLAG_RESEND == 0 {
            // save the chunk in case we need to resend it
            let now = self.now();
            let resend = NetChunkResend {
                flags,
                data: data.to_vec(),
                sequence,
                last_send_time: now,
                first_send_time: now,
            };
            if self
                .buffer
                .allocate(NET_CHUNKRESEND_SIZE + data.len(), resend)
                .is_none()
            {
                // out of buffer, don't save the packet and hope nobody will ask for resend
                return -1;
            }
        }
        0
    }

    /// `QueueChunk`: queues one chunk (`NET_CHUNKFLAG_*`), numbering vital ones.
    /// Returns `-1` when offline/errored or when the resend buffer is full.
    pub fn queue_chunk(&mut self, flags: i32, data: &[u8]) -> i32 {
        if flags & NET_CHUNKFLAG_VITAL != 0 {
            self.sequence = ((self.sequence as i32 + 1) % NET_MAX_SEQUENCE) as u16;
        }
        self.queue_chunk_ex(flags, data, self.sequence as i32)
    }

    fn send_connect(&mut self) {
        self.last_send_time = self.now();
        let socket = self
            .socket
            .clone()
            .expect("CNetConnection used before Init");
        for addr in &self.connect_addrs {
            send_control_msg(
                &*socket,
                addr,
                self.ack as i32,
                NET_CTRLMSG_CONNECT,
                &SECURITY_TOKEN_MAGIC,
                self.security_token,
                self.sixup,
            );
        }
    }

    fn send_control(&mut self, control_msg: i32, extra: &[u8]) {
        self.last_send_time = self.now();
        send_control_msg(
            self.socket(),
            &self.peer_addr,
            self.ack as i32,
            control_msg,
            extra,
            self.security_token,
            self.sixup,
        );
    }

    fn resend_chunk(&mut self, id: usize) {
        let (flags, data, seq) = {
            let r = self.buffer.get(id);
            (r.flags, r.data.clone(), r.sequence)
        };
        self.queue_chunk_ex(flags | NET_CHUNKFLAG_RESEND, &data, seq);
        let now = self.now();
        self.buffer.get_mut(id).last_send_time = now;
    }

    fn resend(&mut self) {
        let mut cur = self.buffer.first();
        while let Some(id) = cur {
            self.resend_chunk(id);
            cur = self.buffer.next(id);
        }
    }

    fn answer_resend_request(&mut self, now: i64) {
        // requests that arrive within the interval are answered together by the next one
        if !self.resend_requested {
            return;
        }
        let per_second = self.config.conn_resend_requests_per_second;
        if per_second != 0 && now - self.last_resend_time < time_freq() / per_second as i64 {
            return;
        }
        self.resend_requested = false;
        self.last_resend_time = now;
        self.resend();
    }

    /// `Connect` (0.6): sends `NET_CTRLMSG_CONNECT` to all `addrs`.
    /// Returns `-1` if not offline.
    ///
    /// # Panics
    /// With more than [`MAX_CONNECT_ADDRS`] addresses.
    pub fn connect(&mut self, addrs: &[NetAddr]) -> i32 {
        if self.state != ConnState::Offline {
            return -1;
        }
        assert!(
            addrs.len() <= MAX_CONNECT_ADDRS,
            "too many connect addresses"
        );
        self.reset();
        self.clear_peer_addr();
        self.connect_addrs = addrs.to_vec();
        self.error_string.clear();
        self.state = ConnState::Connect;
        self.send_connect();
        0
    }

    fn send_control_with_token7(&mut self, control_msg: i32, response_token: SecurityToken) {
        self.last_send_time = self.now();
        send_control_msg_with_token7(
            self.socket(),
            &self.peer_addr,
            response_token as Token,
            0,
            control_msg,
            self.token as Token,
            true,
        );
    }

    /// `Connect7` (0.7): requests a token from the first address.
    /// Returns `-1` if not offline.
    ///
    /// # Panics
    /// With no address or more than [`MAX_CONNECT_ADDRS`].
    pub fn connect7(&mut self, addrs: &[NetAddr]) -> i32 {
        if self.state != ConnState::Offline {
            return -1;
        }
        assert!(
            !addrs.is_empty() && addrs.len() <= MAX_CONNECT_ADDRS,
            "invalid number of connect addresses"
        );
        self.reset();
        self.connect_addrs = addrs.to_vec();
        self.last_recv_time = self.now();
        self.set_peer_addr(&addrs[0]);
        let token = self.generate_token7();
        self.set_token7(token);
        self.error_string.clear();
        self.state = ConnState::WantToken;
        self.send_control_with_token7(system7::NET_CTRLMSG_TOKEN, NET_TOKEN_NONE as SecurityToken);
        self.sixup = true;
        0
    }

    /// `SetToken7`: only while offline.
    pub fn set_token7(&mut self, token: Token) {
        if self.state != ConnState::Offline {
            return;
        }
        self.token = token as SecurityToken;
    }

    fn generate_token7(&self) -> Token {
        self.env.random_u32()
    }

    /// `Disconnect`: sends `NET_CTRLMSG_CLOSE` with the reason (unless the
    /// peer closed or the connection timed out) and resets.
    pub fn disconnect(&mut self, reason: Option<&str>) {
        if self.state == ConnState::Offline {
            return;
        }
        if !self.remote_closed {
            if !self.timeout_situation {
                match reason {
                    Some(r) => {
                        let mut extra = r.as_bytes().to_vec();
                        extra.push(0);
                        self.send_control(NET_CTRLMSG_CLOSE, &extra);
                    }
                    None => self.send_control(NET_CTRLMSG_CLOSE, &[]),
                }
            }
            // Upstream skips this when passed its own error string; copying
            // it onto itself is the same.
            self.error_string.clear();
            if let Some(r) = reason {
                self.set_error(r);
            }
        }
        self.reset();
    }

    /// `DirectInit` (server side, anti spoof).
    pub fn direct_init(
        &mut self,
        addr: &NetAddr,
        security_token: SecurityToken,
        token: SecurityToken,
        sixup: bool,
    ) {
        self.reset();
        self.state = ConnState::Online;
        self.set_peer_addr(addr);
        self.error_string.clear();
        let now = self.now();
        self.last_send_time = now;
        self.last_recv_time = now;
        self.last_update_time = now;
        self.security_token = security_token;
        self.token = token;
        self.sixup = sixup;
    }

    /// `Feed`: processes one unpacked connection packet from `addr`.
    /// Returns `true` if the packet was accepted (its chunks should then be
    /// unpacked). `security_token` is the packet's 0.7 token,
    /// `response_token` the one [`unpack_packet`] reported.
    ///
    /// # Panics
    /// On an offline connection.
    pub fn feed(
        &mut self,
        packet: &mut PacketConstruct,
        addr: &NetAddr,
        security_token: SecurityToken,
        response_token: SecurityToken,
    ) -> bool {
        assert!(
            self.state != ConnState::Offline,
            "can't feed packets to offline connection"
        );
        // Disregard packets from the wrong address.
        if !self.is_peer_address(addr) {
            return false;
        }

        if !self.sixup
            && self.security_token != NET_SECURITY_TOKEN_UNKNOWN
            && self.security_token != NET_SECURITY_TOKEN_UNSUPPORTED
        {
            // supposed to have a valid token in this packet, check it
            if packet.data_size < 4 {
                return false;
            }
            packet.data_size -= 4;
            let got = to_security_token(&packet.chunk_data[packet.data_size as usize..]);
            if self.security_token != got {
                if self.config.debug != 0 {
                    dbg_msg(
                        "security",
                        &format!(
                            "token mismatch, expected {} got {}",
                            self.security_token, got
                        ),
                    );
                }
                return false;
            }
        }

        if self.sixup && security_token != self.token {
            return false;
        }

        // check if actual ack value is valid (own sequence..latest peer ack)
        let (seq, peer_ack, ack) = (self.sequence as i32, self.peer_ack as i32, packet.ack);
        if seq >= peer_ack {
            if ack < peer_ack || ack > seq {
                return false;
            }
        } else if ack < peer_ack && ack > seq {
            return false;
        }
        self.peer_ack = packet.ack as u16;

        let now = self.now();

        if packet.flags & NET_PACKETFLAG_RESEND != 0 {
            self.resend_requested = true;
        }
        self.answer_resend_request(now);

        if packet.flags & NET_PACKETFLAG_CONTROL != 0 {
            let ctrl_msg = packet.chunk_data[0] as i32;
            if ctrl_msg == NET_CTRLMSG_CLOSE {
                self.state = ConnState::Error;
                self.remote_closed = true;

                let mut reason = String::new();
                if packet.data_size > 1 {
                    // make sure to sanitize the error string from the other party
                    let n = (packet.data_size as usize).min(ERROR_STRING_SIZE);
                    let mut s = str_copy(&packet.chunk_data[1..], n);
                    sanitize_cc(&mut s);
                    reason = if utf8_check(&s) {
                        String::from_utf8(s).unwrap_or_default()
                    } else {
                        "(Invalid error message)".to_owned()
                    };
                }
                if !self.block_close_msg {
                    self.set_error(&reason);
                }
                if self.config.debug != 0 {
                    dbg_msg("conn", &format!("closed reason='{reason}'"));
                }
                return false;
            } else if self.sixup && ctrl_msg == system7::NET_CTRLMSG_TOKEN {
                if self.state == ConnState::WantToken {
                    self.last_recv_time = now;
                    self.state = ConnState::Connect;
                    self.security_token = response_token;
                    self.send_control_with_token7(NET_CTRLMSG_CONNECT, self.security_token);
                    if self.config.debug != 0 {
                        log(
                            Level::Debug,
                            "connection",
                            &format!(
                                "got token, replying, token={:x} mytoken={:x}",
                                self.security_token, self.token
                            ),
                        );
                    }
                } else if self.config.debug != 0 {
                    log(
                        Level::Debug,
                        "connection",
                        &format!("got token, token={response_token:x}"),
                    );
                }
            } else if self.state == ConnState::Connect && ctrl_msg == NET_CTRLMSG_CONNECTACCEPT {
                // connection made
                self.set_peer_addr(addr);
                if self.security_token == NET_SECURITY_TOKEN_UNKNOWN
                    && packet.data_size >= (1 + SECURITY_TOKEN_MAGIC.len() + 4) as i32
                    && packet.chunk_data[1..5] == SECURITY_TOKEN_MAGIC
                {
                    self.security_token = to_security_token(&packet.chunk_data[5..]);
                    if self.config.debug != 0 {
                        dbg_msg("security", &format!("got token {}", self.security_token));
                    }
                } else if !self.sixup {
                    self.security_token = NET_SECURITY_TOKEN_UNSUPPORTED;
                    if self.config.debug != 0 {
                        dbg_msg("security", "token not supported by server");
                    }
                }
                if !self.sixup {
                    self.send_control(NET_CTRLMSG_ACCEPT, &[]);
                }
                self.last_recv_time = now;
                self.state = ConnState::Online;
                if self.config.debug != 0 {
                    dbg_msg(
                        "connection",
                        "got connect+accept, sending accept. connection online",
                    );
                }
            }
        } else if self.state == ConnState::Pending {
            self.last_recv_time = now;
            self.state = ConnState::Online;
            if self.config.debug != 0 {
                dbg_msg("connection", "connecting online");
            }
        }

        if self.state == ConnState::Online {
            self.last_recv_time = now;
            self.ack_chunks(packet.ack);
        }
        true
    }

    /// `Update`: timeouts, resends, keep-alives and connect retries.
    pub fn update(&mut self) -> i32 {
        let now = self.now();
        let freq = time_freq();

        if self.state == ConnState::Error
            && self.timeout_situation
            && now - self.last_recv_time > freq * self.config.conn_timeout_protection as i64
        {
            self.timeout_situation = false;
            self.set_error("Timeout Protection over");
        }

        if self.state == ConnState::Offline || self.state == ConnState::Error {
            return 0;
        }

        self.timeout_situation = false;

        self.answer_resend_request(now);

        // check for timeout
        if self.state != ConnState::Connect
            && now - self.last_recv_time > freq * self.config.conn_timeout as i64
        {
            self.state = ConnState::Error;
            self.set_error("Timeout");
            self.timeout_situation = true;
        }

        // fix resends
        if let Some(first) = self.buffer.first() {
            let (first_send, last_send) = {
                let r = self.buffer.get(first);
                (r.first_send_time, r.last_send_time)
            };
            // abort if some really old stuff is still not acked
            if now - first_send > freq * self.config.conn_timeout as i64 {
                self.state = ConnState::Error;
                let msg = format!(
                    "Too weak connection (not acked for {} seconds)",
                    self.config.conn_timeout
                );
                self.set_error(&str_copy_string(&msg, 128));
                self.timeout_situation = true;
            } else if now - last_send > freq {
                // resend the chunk if it wasn't acked within 1 second
                self.resend_chunk(first);
            }
        }

        match self.state {
            ConnState::Online => {
                // flush the connection after 500ms if needed
                if self.now() - self.last_send_time > freq / 2 {
                    let flushed = self.flush();
                    if flushed != 0 && self.config.debug != 0 {
                        dbg_msg(
                            "connection",
                            &format!("flushed connection due to timeout. {flushed} chunks."),
                        );
                    }
                }
                // send keep alives if nothing has happened for 1s
                if self.now() - self.last_send_time > freq {
                    self.send_control(NET_CTRLMSG_KEEPALIVE, &[]);
                }
            }
            // send a new connect every 500ms
            ConnState::Connect if self.now() - self.last_send_time > freq / 2 => {
                self.send_connect()
            }
            // send a new connect/accept every 500ms
            ConnState::Pending if self.now() - self.last_send_time > freq / 2 => {
                self.send_control(NET_CTRLMSG_CONNECTACCEPT, &SECURITY_TOKEN_MAGIC);
            }
            _ => {}
        }
        0
    }

    /// `ResumeConnection` (server side): takes over another connection's
    /// sequence numbers and unacked chunks.
    pub fn resume_connection(
        &mut self,
        addr: &NetAddr,
        sequence: i32,
        ack: i32,
        security_token: SecurityToken,
        resend_buffer: &mut RingBuffer<NetChunkResend>,
        sixup: bool,
    ) {
        let now = self.now();
        self.sequence = sequence as u16;
        self.ack = ack as u16;
        self.remote_closed = false;
        self.state = ConnState::Online;
        self.set_peer_addr(addr);
        self.error_string.clear();
        self.last_send_time = now;
        self.last_recv_time = now;
        self.last_update_time = now;
        self.security_token = security_token;
        self.sixup = sixup;

        self.buffer.clear();
        while let Some(first) = resend_buffer.first() {
            let r = resend_buffer.get(first).clone();
            let size = NET_CHUNKRESEND_SIZE + r.data.len();
            // Upstream does not check this allocation either.
            self.buffer
                .allocate(size, r)
                .expect("resume connection resend buffer");
            resend_buffer.pop_first();
        }
    }

    /// `ErrorString`.
    pub fn error_string(&self) -> &str {
        &self.error_string
    }

    /// `ResetErrorString`.
    pub fn reset_error_string(&mut self) {
        self.error_string.clear();
    }

    /// `State`.
    pub fn state(&self) -> ConnState {
        self.state
    }

    /// `PeerAddress`.
    pub fn peer_address(&self) -> &NetAddr {
        &self.peer_addr
    }

    /// `PeerAddressString`.
    pub fn peer_address_string(&self, include_port: bool) -> &str {
        if include_port {
            &self.peer_addr_str
        } else {
            &self.peer_addr_str_no_port
        }
    }

    /// `ConnectAddresses`.
    pub fn connect_addresses(&self) -> &[NetAddr] {
        &self.connect_addrs
    }

    /// `LastRecvTime`.
    pub fn last_recv_time(&self) -> i64 {
        self.last_recv_time
    }

    /// `ConnectTime`.
    pub fn connect_time(&self) -> i64 {
        self.last_update_time
    }

    /// `AckSequence`.
    pub fn ack_sequence(&self) -> i32 {
        self.ack as i32
    }

    /// `SeqSequence`.
    pub fn seq_sequence(&self) -> i32 {
        self.sequence as i32
    }

    /// `m_PeerAck`: the latest ack the peer sent.
    pub fn peer_ack_sequence(&self) -> i32 {
        self.peer_ack as i32
    }

    /// Number of unacked vital chunks kept for resending.
    pub fn resend_buffer_len(&self) -> usize {
        self.buffer.iter().count()
    }

    /// `SecurityToken`.
    pub fn security_token(&self) -> SecurityToken {
        self.security_token
    }

    /// `ResendBuffer`.
    pub fn resend_buffer(&mut self) -> &mut RingBuffer<NetChunkResend> {
        &mut self.buffer
    }

    /// `SetUnknownSeq`.
    pub fn set_unknown_seq(&mut self) {
        self.unknown_seq = true;
    }

    /// `SetSequence`.
    pub fn set_sequence(&mut self, sequence: i32) {
        self.sequence = sequence as u16;
    }

    /// The environment (clock, random source) of this connection.
    pub fn env(&self) -> &NetEnv {
        &self.env
    }
}
