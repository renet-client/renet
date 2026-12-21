//! ReNet networking: the client side of DDNet's UDP protocol.
//!
//! | Upstream | Module |
//! |---|---|
//! | `base/net.{h,cpp}` (addresses, UDP sockets, host lookup) | [`addr`], [`socket`] |
//! | `base/time.h` (`time_get`, `time_freq`) | [`time`] |
//! | `engine/shared/network.{h,cpp}` (`CNetBase`, chunk headers, tokens, `CPacketChunkUnpacker`) | [`network`] |
//! | `engine/shared/network.cpp` (`CNetTokenCache`) | [`token_cache`] |
//! | `engine/shared/network_conn.cpp` (`CNetConnection`) | [`conn`] |
//! | `engine/shared/network_client.cpp` (`CNetClient`) | [`client`] |
//! | `engine/shared/stun.cpp`, `network_stun.cpp` (`CStun`) | [`stun`] |
//! | `engine/shared/host_lookup.cpp` (`CHostLookup`) | [`host_lookup`] |
//! | `engine/shared/ringbuffer.{h,cpp}` (resend buffer) | [`ringbuffer`] |
//!
//! Time and randomness are injectable through [`NetEnv`] (a [`time::Clock`]
//! and a [`random::RandomSource`]), sockets through [`socket::NetSocket`].

pub mod addr;
pub mod client;
pub mod conn;
pub mod host_lookup;
pub mod log;
pub mod network;
pub mod random;
pub mod ringbuffer;
pub mod socket;
pub mod stun;
pub mod time;
pub mod token_cache;

pub use addr::NetAddr;
pub use client::NetClient;
pub use conn::{ConnState, NetConfig, NetConnection};
pub use network::NetChunk;
pub use random::NetEnv;
pub use stun::Connectivity;
