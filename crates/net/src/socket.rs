//! UDP sockets of `base/net.cpp`: `net_udp_create`, `net_udp_send`,
//! `net_udp_recv`, `net_udp_is_broken`, `net_socket_type`, `net_stats`.
//!
//! A `NETSOCKET` owns up to one IPv4 and one IPv6 socket (the IPv6 one is
//! IPv6-only, so both can use the same port). Websocket sockets are not
//! ported (`CONF_WEBSOCKETS` is a server/emscripten build option).

use std::io;
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV4, SocketAddrV6, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use socket2::{Domain, Protocol, SockRef, Socket, Type};

use crate::addr::{
    NETTYPE_INVALID, NETTYPE_IPV4, NETTYPE_IPV6, NETTYPE_LINK_BROADCAST, NetAddr, net_addr_str,
};
use crate::log::{Level, log};

/// `PACKETSIZE` of `net_udp_recv`: longer datagrams are truncated.
pub const RECV_PACKETSIZE: usize = 1400;

/// `NETSTATS`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NetStats {
    pub sent_packets: u64,
    pub sent_bytes: u64,
    pub recv_packets: u64,
    pub recv_bytes: u64,
}

static SENT_PACKETS: AtomicU64 = AtomicU64::new(0);
static SENT_BYTES: AtomicU64 = AtomicU64::new(0);
static RECV_PACKETS: AtomicU64 = AtomicU64::new(0);
static RECV_BYTES: AtomicU64 = AtomicU64::new(0);

/// `net_stats`: totals over all sockets of the process.
pub fn net_stats() -> NetStats {
    NetStats {
        sent_packets: SENT_PACKETS.load(Ordering::Relaxed),
        sent_bytes: SENT_BYTES.load(Ordering::Relaxed),
        recv_packets: RECV_PACKETS.load(Ordering::Relaxed),
        recv_bytes: RECV_BYTES.load(Ordering::Relaxed),
    }
}

/// What the networking objects need from a `NETSOCKET`. [`UdpNetSocket`] is
/// the real one; tests substitute a fake to capture what is sent.
pub trait NetSocket: Send + Sync {
    /// `net_socket_type`.
    fn socket_type(&self) -> u32;
    /// `net_udp_send`: bytes sent, `-1` on error.
    fn send(&self, addr: &NetAddr, data: &[u8]) -> i32;
    /// `net_udp_recv`: the next datagram (truncated to [`RECV_PACKETSIZE`])
    /// into `buf`, or `None` when there is none or on error.
    fn recv(&self, buf: &mut [u8; RECV_PACKETSIZE]) -> Option<(usize, NetAddr)>;
    /// `net_udp_is_broken`.
    fn is_broken(&self) -> bool {
        false
    }
}

/// A `NETSOCKET` created by [`net_udp_create`].
#[derive(Debug)]
pub struct UdpNetSocket {
    type_: u32,
    ipv4: Option<UdpSocket>,
    ipv6: Option<UdpSocket>,
    broken: AtomicBool,
}

fn priv_net_create_socket(
    domain: Domain,
    bindaddr: SocketAddr,
    address_in_use: &mut bool,
) -> Option<Socket> {
    let sock = match Socket::new(domain, Type::DGRAM, Some(Protocol::UDP)) {
        Ok(s) => s,
        Err(e) => {
            log(
                Level::Error,
                "net",
                &format!("Failed to create socket with domain {domain:?} and type DGRAM ({e})"),
            );
            return None;
        }
    };
    if domain == Domain::IPV6
        && let Err(e) = sock.set_only_v6(true)
    {
        log(
            Level::Error,
            "net",
            &format!("Setting IPV6_V6ONLY failed with domain {domain:?} and type DGRAM ({e})"),
        );
    }
    if let Err(e) = sock.bind(&bindaddr.into()) {
        if e.kind() == io::ErrorKind::AddrInUse {
            *address_in_use = true;
        }
        log(
            Level::Error,
            "net",
            &format!("Failed to bind socket with domain {domain:?} and type DGRAM ({e})"),
        );
        return None;
    }
    Some(sock)
}

fn apply_iptos(s: &Socket, iptos: u32) {
    if let Err(e) = s.set_tos(iptos) {
        log(
            Level::Error,
            "net",
            &format!("Setting IP_TOS on IPv4 failed ({e})"),
        );
    }
}

fn apply_tclass(s: &Socket, tclass: u32) {
    #[cfg(not(windows))]
    if let Err(e) = s.set_tclass_v6(tclass) {
        log(
            Level::Error,
            "net",
            &format!("Setting IPV6_TCLASS failed ({e})"),
        );
    }
    #[cfg(windows)]
    let _ = (s, tclass);
}

/// `net_udp_create`: binds an IPv4 and/or IPv6 socket (per `bindaddr.type_`)
/// to the port of `bindaddr`, non-blocking, with `SO_BROADCAST` and best-effort TOS/TCLASS (0).
/// Fails if no family could be bound or if the port is in use on any family.
pub fn net_udp_create(bindaddr: NetAddr) -> Option<UdpNetSocket> {
    net_udp_create_with_qos(bindaddr, 0, 0)
}

/// Like [`net_udp_create`], applying the given decimal `iptos` (`IP_TOS`) and
/// `tclass` (`IPV6_TCLASS`) values to the created sockets.
pub fn net_udp_create_with_qos(
    bindaddr: NetAddr,
    iptos: u32,
    tclass: u32,
) -> Option<UdpNetSocket> {
    let mut address_in_use = false;
    let mut sock = UdpNetSocket {
        type_: NETTYPE_INVALID,
        ipv4: None,
        ipv6: None,
        broken: AtomicBool::new(false),
    };
    if bindaddr.type_ & NETTYPE_IPV4 != 0 {
        let ip = Ipv4Addr::new(
            bindaddr.ip[0],
            bindaddr.ip[1],
            bindaddr.ip[2],
            bindaddr.ip[3],
        );
        let sa = SocketAddr::V4(SocketAddrV4::new(ip, bindaddr.port));
        if let Some(s) = priv_net_create_socket(Domain::IPV4, sa, &mut address_in_use) {
            if let Err(e) = s.set_broadcast(true) {
                log(
                    Level::Error,
                    "net",
                    &format!("Setting SO_BROADCAST on IPv4 failed ({e})"),
                );
            }
            apply_iptos(&s, iptos);
            sock.type_ |= NETTYPE_IPV4;
            sock.ipv4 = Some(s.into());
        }
    }
    if bindaddr.type_ & NETTYPE_IPV6 != 0 {
        let sa = SocketAddr::V6(SocketAddrV6::new(
            Ipv6Addr::from(bindaddr.ip),
            bindaddr.port,
            0,
            0,
        ));
        if let Some(s) = priv_net_create_socket(Domain::IPV6, sa, &mut address_in_use) {
            if let Err(e) = s.set_broadcast(true) {
                log(
                    Level::Error,
                    "net",
                    &format!("Setting SO_BROADCAST on IPv6 failed ({e})"),
                );
            }
            apply_tclass(&s, tclass);
            sock.type_ |= NETTYPE_IPV6;
            sock.ipv6 = Some(s.into());
        }
    }
    if sock.type_ == NETTYPE_INVALID || address_in_use {
        return None;
    }
    for (s, name) in [(&sock.ipv4, "IPv4"), (&sock.ipv6, "IPv6")] {
        if let Some(s) = s
            && let Err(e) = s.set_nonblocking(true)
        {
            log(
                Level::Error,
                "net",
                &format!("Setting non-blocking mode for {name} socket failed ({e})"),
            );
        }
    }
    Some(sock)
}

impl UdpNetSocket {
    /// Updates `IP_TOS` on the IPv4 socket, if open.
    pub fn set_iptos(&self, iptos: u32) {
        if let Some(s) = &self.ipv4 {
            apply_iptos(&SockRef::from(s), iptos);
        }
    }

    /// Updates `IPV6_TCLASS` on the IPv6 socket, if open (no-op on Windows).
    pub fn set_tclass(&self, tclass: u32) {
        if let Some(s) = &self.ipv6 {
            apply_tclass(&SockRef::from(s), tclass);
        }
    }

    /// Reads `IP_TOS` from the IPv4 socket, if open.
    pub fn iptos(&self) -> Option<u32> {
        self.ipv4.as_ref().and_then(|s| SockRef::from(s).tos().ok())
    }

    /// Reads `IPV6_TCLASS` from the IPv6 socket, if open.
    #[cfg(not(windows))]
    pub fn tclass(&self) -> Option<u32> {
        self.ipv6
            .as_ref()
            .and_then(|s| SockRef::from(s).tclass_v6().ok())
    }
    /// The local address of the IPv4 / IPv6 socket.
    pub fn local_addr(&self, nettype: u32) -> Option<SocketAddr> {
        let s = if nettype == NETTYPE_IPV4 {
            self.ipv4.as_ref()
        } else {
            self.ipv6.as_ref()
        };
        s.and_then(|s| s.local_addr().ok())
    }

    fn send_v4(&self, s: &UdpSocket, addr: &NetAddr, ip: Ipv4Addr, data: &[u8]) -> i32 {
        match s.send_to(data, SocketAddrV4::new(ip, addr.port)) {
            Ok(n) => n as i32,
            Err(e) => {
                self.send_failed(addr, &e);
                -1
            }
        }
    }

    fn send_v6(&self, s: &UdpSocket, addr: &NetAddr, ip: Ipv6Addr, data: &[u8]) -> i32 {
        match s.send_to(data, SocketAddrV6::new(ip, addr.port, 0, 0)) {
            Ok(n) => n as i32,
            Err(e) => {
                self.send_failed(addr, &e);
                -1
            }
        }
    }

    fn send_failed(&self, addr: &NetAddr, err: &io::Error) {
        // iOS closes the sockets of suspended apps; sending then fails with EPIPE.
        if self.broken.load(Ordering::Relaxed) || err.kind() != io::ErrorKind::BrokenPipe {
            return;
        }
        self.broken.store(true, Ordering::Relaxed);
        log(
            Level::Error,
            "net",
            &format!(
                "Socket was closed by the operating system, sending to {} failed ({err})",
                net_addr_str(addr, true)
            ),
        );
    }
}

fn sockaddr_to_netaddr(sa: SocketAddr) -> NetAddr {
    let mut addr = NetAddr::default();
    match sa {
        SocketAddr::V4(v4) => {
            addr.type_ = NETTYPE_IPV4;
            addr.port = v4.port();
            addr.ip[..4].copy_from_slice(&v4.ip().octets());
        }
        SocketAddr::V6(v6) => {
            addr.type_ = NETTYPE_IPV6;
            addr.port = v6.port();
            addr.ip = v6.ip().octets();
        }
    }
    addr
}

impl NetSocket for UdpNetSocket {
    fn socket_type(&self) -> u32 {
        self.type_
    }

    fn send(&self, addr: &NetAddr, data: &[u8]) -> i32 {
        let mut d = -1;
        let is_broadcast = addr.type_ & NETTYPE_LINK_BROADCAST != 0;
        if addr.type_ & NETTYPE_IPV4 != 0 {
            if let Some(s) = &self.ipv4 {
                if is_broadcast {
                    d = self.send_v4(s, addr, Ipv4Addr::BROADCAST, data);
                    // Send to loopback too so LAN discovery works on hosts where
                    // 255.255.255.255 does not loop back (hotspots, offline, AP isolation).
                    let lo = self.send_v4(s, addr, Ipv4Addr::LOCALHOST, data);
                    if lo >= 0 {
                        d = lo;
                    }
                } else {
                    let ip = Ipv4Addr::new(addr.ip[0], addr.ip[1], addr.ip[2], addr.ip[3]);
                    d = self.send_v4(s, addr, ip, data);
                }
            } else {
                log(
                    Level::Error,
                    "net",
                    "Cannot send IPv4 traffic to this socket",
                );
            }
        }
        if addr.type_ & NETTYPE_IPV6 != 0 {
            if let Some(s) = &self.ipv6 {
                if is_broadcast {
                    let mcast = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 1);
                    d = self.send_v6(s, addr, mcast, data);
                    let lo = self.send_v6(s, addr, Ipv6Addr::LOCALHOST, data);
                    if lo >= 0 {
                        d = lo;
                    }
                } else {
                    d = self.send_v6(s, addr, Ipv6Addr::from(addr.ip), data);
                }
            } else {
                log(
                    Level::Error,
                    "net",
                    "Cannot send IPv6 traffic to this socket",
                );
            }
        }
        SENT_BYTES.fetch_add(data.len() as u64, Ordering::Relaxed);
        SENT_PACKETS.fetch_add(1, Ordering::Relaxed);
        d
    }

    fn recv(&self, buf: &mut [u8; RECV_PACKETSIZE]) -> Option<(usize, NetAddr)> {
        // The IPv4 socket is drained before the IPv6 one; empty datagrams are skipped.
        for s in [&self.ipv4, &self.ipv6].into_iter().flatten() {
            loop {
                match s.recv_from(buf) {
                    Ok((0, _)) => continue,
                    Ok((n, from)) => {
                        RECV_BYTES.fetch_add(n as u64, Ordering::Relaxed);
                        RECV_PACKETS.fetch_add(1, Ordering::Relaxed);
                        return Some((n, sockaddr_to_netaddr(from)));
                    }
                    Err(_) => break,
                }
            }
        }
        None
    }

    fn is_broken(&self) -> bool {
        self.broken.load(Ordering::Relaxed)
    }
}

/// `net_socket_read_wait`: waits up to `timeout` for data on the socket.
/// Returns `true` if data is available.
pub fn net_socket_read_wait(sock: &UdpNetSocket, timeout: std::time::Duration) -> bool {
    // Poll both sockets; std has no select, so wait in small steps.
    let deadline = std::time::Instant::now() + timeout;
    let mut buf = [0u8; 1];
    loop {
        for s in [&sock.ipv4, &sock.ipv6].into_iter().flatten() {
            if s.peek_from(&mut buf).is_ok() {
                return true;
            }
        }
        let now = std::time::Instant::now();
        if now >= deadline {
            return false;
        }
        std::thread::sleep((deadline - now).min(std::time::Duration::from_millis(1)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::addr::NETADDR_ZEROED;

    #[test]
    fn link_broadcast_reaches_local_loopback_listener() {
        let listener = UdpSocket::bind("127.0.0.1:0").expect("bind loopback listener");
        let port = listener.local_addr().expect("listener addr").port();
        listener
            .set_read_timeout(Some(std::time::Duration::from_millis(500)))
            .expect("set timeout");

        let client = net_udp_create(NetAddr {
            type_: NETTYPE_IPV4,
            ..NETADDR_ZEROED
        })
        .expect("create udp socket");

        let probe = b"lan_probe";
        let sent = client.send(
            &NetAddr {
                type_: NETTYPE_IPV4 | NETTYPE_LINK_BROADCAST,
                port,
                ..NETADDR_ZEROED
            },
            probe,
        );
        assert_eq!(sent, probe.len() as i32);

        let mut buf = [0u8; 64];
        let (n, from) = listener.recv_from(&mut buf).expect("recv loopback broadcast");
        assert_eq!(&buf[..n], probe);
        assert!(from.ip().is_loopback());
    }
}
