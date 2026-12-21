//! Characterisation tests of renet-net that need no C++ (the differential
//! tests against the original live in crates/parity/tests/net.rs).

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use renet_net::addr::*;
use renet_net::network::*;
use renet_net::random::{NetEnv, RandomSource};
use renet_net::ringbuffer::RingBuffer;
use renet_net::socket::{NetSocket, RECV_PACKETSIZE, net_udp_create, net_udp_create_with_qos};
use renet_net::time::{ManualClock, time_freq};
use renet_net::{ConnState, NetClient};

#[test]
fn addresses() {
    let a: NetAddr = "[::1]:8303".parse().unwrap();
    assert_eq!(a.type_, NETTYPE_IPV6);
    assert_eq!(a.port, 8303);
    assert_eq!(a.to_string(), "[::1]:8303");
    assert_eq!(a.to_string_port(false), "[::1]");
    let b: NetAddr = "[1:0:0:2:0:0:0:3]".parse().unwrap();
    assert_eq!(b.to_string(), "[1:0:0:2::3]:0");
    assert!("01.2.3.4".parse::<NetAddr>().is_err());
    assert!("1.2.3.4:65536".parse::<NetAddr>().is_err());
    let c: NetAddr = "127.0.0.1:8303".parse().unwrap();
    assert!(c.is_local());
    let u = net_addr_from_url("tw-0.7+udp://1.2.3.4:8303").unwrap();
    assert_eq!(u.addr.type_, NETTYPE_IPV4 | NETTYPE_TW7);
    assert_eq!(u.addr.to_url_string(true), "tw-0.7+udp://1.2.3.4:8303");
    assert_eq!(net_addr_from_url("ws://1.2.3.4"), Err(UrlError::NotUrl));
}

#[test]
fn chunk_header_roundtrip() {
    for split in [4, 6] {
        let h = NetChunkHeader {
            flags: NET_CHUNKFLAG_VITAL,
            size: 1000,
            sequence: 1023,
        };
        let mut b = [0u8; 3];
        assert_eq!(h.pack(&mut b, split), 3);
        assert_eq!(NetChunkHeader::unpack(&b, split), (h, 3));
    }
}

#[test]
fn resend_buffer_capacity() {
    let mut rb = RingBuffer::new(NET_CONN_BUFFERSIZE);
    let n = (0..)
        .take_while(|&i| rb.allocate(NET_CHUNKRESEND_SIZE + 1023, i).is_some())
        .count();
    assert_eq!(n, 29);
    assert!(rb.pop_first());
    assert_eq!(rb.iter().next(), Some(&1));
}

#[derive(Default)]
struct Sock {
    sent: Mutex<Vec<(NetAddr, Vec<u8>)>>,
    incoming: Mutex<VecDeque<(NetAddr, Vec<u8>)>>,
}
impl NetSocket for Sock {
    fn socket_type(&self) -> u32 {
        NETTYPE_IPV4
    }
    fn send(&self, addr: &NetAddr, data: &[u8]) -> i32 {
        self.sent.lock().unwrap().push((*addr, data.to_vec()));
        data.len() as i32
    }
    fn recv(&self, buf: &mut [u8; RECV_PACKETSIZE]) -> Option<(usize, NetAddr)> {
        let (a, d) = self.incoming.lock().unwrap().pop_front()?;
        buf[..d.len()].copy_from_slice(&d);
        Some((d.len(), a))
    }
}

struct Zero;
impl RandomSource for Zero {
    fn fill(&self, buf: &mut [u8]) {
        buf.fill(0);
    }
}

#[test]
fn connect_accept_and_timeout() {
    let clock = Arc::new(ManualClock::new(1000 * time_freq()));
    let mut c = NetClient::new(NetEnv {
        clock: clock.clone(),
        random: Arc::new(Zero),
    });
    let sock = Arc::new(Sock::default());
    c.open_with_socket(sock.clone());
    let server: NetAddr = "10.0.0.1:8303".parse().unwrap();
    c.connect(&[server]);
    // NET_CTRLMSG_CONNECT with the token magic and the "unknown" token
    let sent = std::mem::take(&mut *sock.sent.lock().unwrap());
    assert_eq!(
        sent,
        vec![(
            server,
            vec![
                0x10, 0, 0, 1, b'T', b'K', b'E', b'N', 0xff, 0xff, 0xff, 0xff
            ]
        )]
    );
    // the server accepts and hands out a token
    let accept = vec![0x10, 0, 0, 2, b'T', b'K', b'E', b'N', 1, 2, 3, 4];
    sock.incoming.lock().unwrap().push_back((server, accept));
    let mut t = 0;
    assert!(c.recv(&mut t, false).is_none());
    assert_eq!(c.state(), NETSTATE_ONLINE);
    assert_eq!(c.connection().security_token(), 0x01020304);
    // nothing received for conn_timeout seconds
    clock.advance(101 * time_freq());
    c.update();
    assert_eq!(c.connection().state(), ConnState::Offline);
    assert_eq!(c.error_string(), "Timeout");
}

#[test]
fn socket_qos_defaults_and_updates() {
    let bind: NetAddr = "127.0.0.1:0".parse().unwrap();
    let sock = net_udp_create(bind).expect("bind 127.0.0.1:0");
    assert_eq!(sock.iptos(), Some(0));

    sock.set_iptos(184);
    assert_eq!(sock.iptos(), Some(184));

    let sock2 = net_udp_create_with_qos(bind, 40, 0).expect("bind with qos");
    assert_eq!(sock2.iptos(), Some(40));

    let bind6: NetAddr = "[::1]:0".parse().unwrap();
    if let Some(s6) = net_udp_create_with_qos(bind6, 0, 184) {
        #[cfg(not(windows))]
        {
            assert_eq!(s6.tclass(), Some(184));
            s6.set_tclass(0);
            assert_eq!(s6.tclass(), Some(0));
        }
    }
}
