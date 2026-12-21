//! `CNetTokenCache` (engine/shared/network.cpp): 0.7 tokens for
//! connectionless packets, and packets waiting for a token.

use std::sync::Arc;

use renet_protocol::system7;

use crate::addr::{
    NETADDR_ZEROED, NETTYPE_IPV4, NETTYPE_IPV6, NETTYPE_LINK_BROADCAST, NETTYPE_WEBSOCKET_IPV4,
    NETTYPE_WEBSOCKET_IPV6, NetAddr,
};
use crate::network::*;
use crate::random::NetEnv;
use crate::socket::NetSocket;
use crate::time::time_freq;

#[derive(Clone, Debug)]
struct ConnlessPacketInfo {
    addr: NetAddr,
    data: Vec<u8>,
    expiry: i64,
}

#[derive(Clone, Copy, Debug)]
struct AddressInfo {
    addr: NetAddr,
    token: Token,
    expiry: i64,
}

/// `CNetTokenCache`.
pub struct NetTokenCache {
    socket: Option<Arc<dyn NetSocket>>,
    token_cache: Vec<AddressInfo>,
    connless_packets: Vec<ConnlessPacketInfo>,
    env: NetEnv,
}

impl std::fmt::Debug for NetTokenCache {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NetTokenCache")
            .field("token_cache", &self.token_cache)
            .field("connless_packets", &self.connless_packets)
            .finish_non_exhaustive()
    }
}

impl NetTokenCache {
    pub fn new(env: NetEnv) -> Self {
        NetTokenCache {
            socket: None,
            token_cache: Vec::new(),
            connless_packets: Vec::new(),
            env,
        }
    }

    /// `Init`.
    pub fn init(&mut self, socket: Arc<dyn NetSocket>) {
        self.socket = Some(socket);
    }

    fn socket(&self) -> &dyn NetSocket {
        self.socket
            .as_deref()
            .expect("CNetTokenCache used before Init")
    }

    /// `SendPacketConnless`: sends with the cached token, or requests one and
    /// keeps the packet (one copy per address family of `chunk.address`).
    pub fn send_packet_connless(&mut self, chunk: &NetChunk) {
        let token = self.get_token(&chunk.address);
        if token != NET_TOKEN_NONE {
            let response = self.generate_token();
            send_packet_connless_with_token7(
                self.socket(),
                &chunk.address,
                &chunk.data,
                token as SecurityToken,
                response as SecurityToken,
            );
        } else {
            self.fetch_token(&chunk.address);
            let mut addr = chunk.address;
            addr.type_ = chunk.address.type_ & !(NETTYPE_IPV4 | NETTYPE_IPV6);
            let expiry = self.env.time_get() + time_freq() * NET_TOKENCACHE_PACKETEXPIRY;
            for t in [NETTYPE_IPV4, NETTYPE_IPV6] {
                if chunk.address.type_ & t != 0 {
                    let mut a = addr;
                    a.type_ |= t;
                    self.connless_packets.push(ConnlessPacketInfo {
                        addr: a,
                        data: chunk.data.clone(),
                        expiry,
                    });
                }
            }
        }
    }

    /// `FetchToken`: sends a 0.7 token request.
    pub fn fetch_token(&mut self, addr: &NetAddr) {
        let my_token = self.generate_token();
        send_control_msg_with_token7(
            self.socket(),
            addr,
            NET_TOKEN_NONE,
            0,
            system7::NET_CTRLMSG_TOKEN,
            my_token,
            true,
        );
    }

    /// `AddToken`. Quirk kept: waiting packets are only sent if their address
    /// equals the zero address with the token's port and `NETTYPE_LINK_BROADCAST`,
    /// i.e. only broadcasts are ever flushed here.
    pub fn add_token(&mut self, addr: &NetAddr, token: Token) {
        if token == NET_TOKEN_NONE {
            return;
        }
        let mut null_addr = NETADDR_ZEROED;
        null_addr.port = addr.port;
        null_addr.type_ = (addr.type_ & !(NETTYPE_WEBSOCKET_IPV4 | NETTYPE_WEBSOCKET_IPV6))
            | NETTYPE_LINK_BROADCAST;

        let mut i = 0;
        while i < self.connless_packets.len() {
            if self.connless_packets[i].addr == null_addr {
                let p = self.connless_packets.remove(i);
                let response = self.generate_token();
                send_packet_connless_with_token7(
                    self.socket(),
                    &p.addr,
                    &p.data,
                    token as SecurityToken,
                    response as SecurityToken,
                );
            } else {
                i += 1;
            }
        }
        let expiry = self.env.time_get() + time_freq() * NET_TOKENCACHE_ADDRESSEXPIRY;
        self.token_cache.push(AddressInfo {
            addr: *addr,
            token,
            expiry,
        });
    }

    /// `GetToken`: the first cached token for `addr`, or `NET_TOKEN_NONE`.
    pub fn get_token(&self, addr: &NetAddr) -> Token {
        self.token_cache
            .iter()
            .find(|i| i.addr == *addr)
            .map_or(NET_TOKEN_NONE, |i| i.token)
    }

    /// `GenerateToken`.
    pub fn generate_token(&self) -> Token {
        self.env.random_u32()
    }

    /// `Update`: drops expired tokens and packets.
    pub fn update(&mut self) {
        let now = self.env.time_get();
        self.token_cache.retain(|i| i.expiry > now);
        self.connless_packets.retain(|p| p.expiry > now);
    }
}
