//! `engine/shared/network_client.cpp`: `CNetClient`.

use std::sync::Arc;

use renet_protocol::system7;

use crate::addr::{NETTYPE_TW7, NetAddr};
use crate::conn::{ConnState, NetConfig, NetConnection};
use crate::network::*;
use crate::random::NetEnv;
use crate::socket::{NetSocket, RECV_PACKETSIZE, net_udp_create};
use crate::stun::{Connectivity, Stun};
use crate::token_cache::NetTokenCache;

/// `CNetClient`: the client's single connection to a server plus
/// connectionless traffic (server browser, 0.7 tokens, STUN).
pub struct NetClient {
    connection: NetConnection,
    packet_chunk_unpacker: PacketChunkUnpacker,
    recv_buffer: Box<PacketConstruct>,
    token_cache: NetTokenCache,
    stun: Option<Stun>,
    socket: Option<Arc<dyn NetSocket>>,
    env: NetEnv,
}

impl std::fmt::Debug for NetClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NetClient")
            .field("connection", &self.connection)
            .finish_non_exhaustive()
    }
}

impl Default for NetClient {
    fn default() -> Self {
        Self::new(NetEnv::default())
    }
}

impl NetClient {
    /// A closed client using `env` for time and randomness.
    pub fn new(env: NetEnv) -> Self {
        NetClient {
            connection: NetConnection::new(env.clone()),
            packet_chunk_unpacker: PacketChunkUnpacker::default(),
            recv_buffer: Box::default(),
            token_cache: NetTokenCache::new(env.clone()),
            stun: None,
            socket: None,
            env,
        }
    }

    /// `Open`: creates a UDP socket bound to `bind_addr`.
    pub fn open(&mut self, bind_addr: NetAddr) -> bool {
        let Some(socket) = net_udp_create(bind_addr) else {
            return false;
        };
        self.open_with_socket(Arc::new(socket));
        true
    }

    /// `Open` with an already created socket (also used by tests).
    pub fn open_with_socket(&mut self, socket: Arc<dyn NetSocket>) {
        self.close();
        let config = self.connection.config;
        *self = NetClient::new(self.env.clone());
        self.connection.config = config;
        self.stun = Some(Stun::new(socket.clone(), self.env.clone()));
        self.connection.init(socket.clone(), false);
        self.token_cache.init(socket.clone());
        self.socket = Some(socket);
    }

    /// `Close`.
    pub fn close(&mut self) {
        if self.socket.is_none() {
            return;
        }
        self.stun = None;
        self.socket = None;
    }

    /// `Disconnect`.
    pub fn disconnect(&mut self, reason: Option<&str>) {
        self.connection.disconnect(reason);
    }

    fn stun_mut(&mut self) -> &mut Stun {
        self.stun.as_mut().expect("CNetClient used before Open")
    }

    /// `Update`.
    pub fn update(&mut self) {
        self.connection.update();
        if self.connection.state() == ConnState::Error {
            let reason = self.connection.error_string().to_owned();
            self.disconnect(Some(&reason));
        }
        self.stun_mut().update();
        self.token_cache.update();
    }

    /// `Connect` (0.6).
    pub fn connect(&mut self, addrs: &[NetAddr]) {
        self.connection.connect(addrs);
    }

    /// `Connect7` (0.7).
    pub fn connect7(&mut self, addrs: &[NetAddr]) {
        self.connection.connect7(addrs);
    }

    /// `ResetErrorString`.
    pub fn reset_error_string(&mut self) {
        self.connection.reset_error_string();
    }

    /// `Recv`: the next chunk from the server or the next connectionless
    /// packet, or `None` when no more packets are pending. `response_token`
    /// receives the response token of the last unpacked packet; `sixup` is
    /// whether the client talks 0.7 (it is switched on for the rest of this
    /// call by any 0.7 packet, as upstream).
    pub fn recv(
        &mut self,
        response_token: &mut SecurityToken,
        mut sixup: bool,
    ) -> Option<NetChunk> {
        let socket = self.socket.clone().expect("CNetClient used before Open");
        let mut buf = [0u8; RECV_PACKETSIZE];
        loop {
            // Unpack the next chunk from the stored packet if available.
            if let Some(chunk) = self
                .packet_chunk_unpacker
                .unpack_next_chunk(&mut self.connection)
            {
                // Only return it if the peer is still there: the caller might
                // have dropped it in response to the previous chunk.
                if self.connection.state() != ConnState::Offline {
                    return Some(chunk);
                }
                self.packet_chunk_unpacker.reset();
            }

            let (bytes, mut addr) = socket.recv(&mut buf)?;
            let data = &buf[..bytes];

            if self.stun_mut().on_packet(&addr, data) {
                continue;
            }

            let Ok(info) = unpack_packet(data, &mut self.recv_buffer, &mut sixup, true, true)
            else {
                *response_token = NET_SECURITY_TOKEN_UNKNOWN;
                continue;
            };
            *response_token = info.response_token;
            if sixup {
                addr.type_ |= NETTYPE_TW7;
            }
            if self.recv_buffer.flags & NET_PACKETFLAG_CONNLESS != 0 {
                let mut chunk = NetChunk {
                    client_id: -1,
                    address: addr,
                    flags: NETSENDFLAG_CONNLESS,
                    data: self.recv_buffer.data().to_vec(),
                    extra_data: [0; NET_CONNLESS_EXTRA_SIZE],
                };
                if self.recv_buffer.flags & NET_PACKETFLAG_EXTENDED != 0 {
                    chunk.flags |= NETSENDFLAG_EXTENDED;
                    chunk.extra_data = self.recv_buffer.extra_data;
                }
                return Some(chunk);
            }

            let control = self.recv_buffer.flags & NET_PACKETFLAG_CONTROL != 0;
            if sixup
                && control
                && self.recv_buffer.data_size > 4
                && self.recv_buffer.chunk_data[0] as i32 == system7::NET_CTRLMSG_TOKEN
            {
                self.token_cache.add_token(&addr, *response_token as Token);
            }
            // Upstream passes an uninitialised token for 0.6 packets; it is only read for 0.7 connections.
            let token = info.security_token.unwrap_or(NET_SECURITY_TOKEN_UNKNOWN);
            if self.connection.state() != ConnState::Offline
                && self.connection.state() != ConnState::Error
                && self
                    .connection
                    .feed(&mut self.recv_buffer, &addr, token, *response_token)
                && !control
                && self.recv_buffer.data_size > 0
                && self.recv_buffer.num_chunks > 0
            {
                self.packet_chunk_unpacker
                    .feed_packet(&addr, &self.recv_buffer, 0);
            }
        }
    }

    /// `Send`: a connectionless packet (`NETSENDFLAG_CONNLESS`, to
    /// `chunk.address`) or a chunk for the server.
    ///
    /// # Panics
    /// On an oversized chunk or a connection chunk with `client_id != 0`.
    pub fn send(&mut self, chunk: &NetChunk) -> i32 {
        chunk.assert_size_sanity();
        if chunk.flags & NETSENDFLAG_CONNLESS != 0 {
            if chunk.address.type_ & NETTYPE_TW7 != 0 {
                self.token_cache.send_packet_connless(chunk);
            } else {
                let socket = self.socket.clone().expect("CNetClient used before Open");
                send_packet_connless(
                    &*socket,
                    &chunk.address,
                    &chunk.data,
                    chunk.flags & NETSENDFLAG_EXTENDED != 0,
                    &chunk.extra_data,
                );
            }
        } else {
            assert!(chunk.client_id == 0, "erroneous client id");
            let flags = if chunk.flags & NETSENDFLAG_VITAL != 0 {
                NET_CHUNKFLAG_VITAL
            } else {
                0
            };
            self.connection.queue_chunk(flags, &chunk.data);
            if chunk.flags & NETSENDFLAG_FLUSH != 0 {
                self.connection.flush();
            }
        }
        0
    }

    /// `State`: `NETSTATE_OFFLINE`, `NETSTATE_CONNECTING` or `NETSTATE_ONLINE`.
    pub fn state(&self) -> i32 {
        match self.connection.state() {
            ConnState::Online => NETSTATE_ONLINE,
            ConnState::Offline => NETSTATE_OFFLINE,
            _ => NETSTATE_CONNECTING,
        }
    }

    /// `Flush`.
    pub fn flush(&mut self) -> i32 {
        self.connection.flush()
    }

    /// `GotProblems`: nothing received for longer than `max_latency` ticks.
    pub fn got_problems(&self, max_latency: i64) -> bool {
        self.env.time_get() - self.connection.last_recv_time() > max_latency
    }

    /// `ErrorString`.
    pub fn error_string(&self) -> &str {
        self.connection.error_string()
    }

    /// `NetType`.
    ///
    /// # Panics
    /// Before `open`.
    pub fn net_type(&self) -> u32 {
        self.socket
            .as_ref()
            .expect("CNetClient used before Open")
            .socket_type()
    }

    /// `SocketIsBroken`.
    pub fn socket_is_broken(&self) -> bool {
        self.socket.as_ref().is_some_and(|s| s.is_broken())
    }

    /// `ServerAddress`.
    pub fn server_address(&self) -> &NetAddr {
        self.connection.peer_address()
    }

    /// `ConnectAddresses`.
    pub fn connect_addresses(&self) -> &[NetAddr] {
        self.connection.connect_addresses()
    }

    /// `FeedStunServer`.
    pub fn feed_stun_server(&mut self, server: NetAddr) {
        self.stun_mut().feed_stun_server(server);
    }

    /// `RefreshStun`.
    pub fn refresh_stun(&mut self) {
        self.stun_mut().refresh();
    }

    /// `GetConnectivity`.
    pub fn get_connectivity(&self, net_type: u32) -> (Connectivity, Option<NetAddr>) {
        self.stun
            .as_ref()
            .expect("CNetClient used before Open")
            .get_connectivity(net_type)
    }

    /// The `g_Config` values the connection reads.
    pub fn config_mut(&mut self) -> &mut NetConfig {
        &mut self.connection.config
    }

    /// The connection (for its statistics and sequence numbers).
    pub fn connection(&self) -> &NetConnection {
        &self.connection
    }

    /// The socket, once opened.
    pub fn socket(&self) -> Option<&Arc<dyn NetSocket>> {
        self.socket.as_ref()
    }
}
