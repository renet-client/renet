//! A UDP proxy that logs every message a DDNet 0.6 client sends to the
//! server (used to compare ReNet with the original C++ client, see
//! `scripts/compare_client_sysmsgs.sh`).
//!
//! `sysmsg_proxy <listen port> <server port>`: one line per chunk on stdout,
//! `<ms since start> <kind> <name> <payload hex>`; resent chunks are skipped.

use std::net::{SocketAddr, UdpSocket};
use std::time::Instant;

use renet_net::network::{
    NET_CHUNKFLAG_RESEND, NET_PACKETFLAG_CONNLESS, NET_PACKETFLAG_CONTROL, NetChunkHeader,
    PacketConstruct, unpack_packet,
};
use renet_protocol::ex::{UnpackMessageId, unpack_message_id};
use renet_protocol::game::NetObjHandler;
use renet_protocol::uuid::{OFFSET_UUID, global_uuid_manager};
use renet_shared::packer::Unpacker;

fn sys_name(id: i32) -> String {
    if id >= OFFSET_UUID {
        return global_uuid_manager().get_name(id).to_owned();
    }
    renet_protocol::system::CONSTANTS
        .iter()
        .find(|(n, v)| *v == id && n.starts_with("NETMSG_") && *n != "NETMSG_EX")
        .map(|(n, _)| (*n).to_owned())
        .unwrap_or_else(|| format!("sys{id}"))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn log_packet(t0: Instant, buf: &[u8]) {
    let ms = t0.elapsed().as_millis();
    let mut p = PacketConstruct::default();
    let mut sixup = false;
    let Ok(_) = unpack_packet(buf, &mut p, &mut sixup, true, true) else {
        println!("{ms} bad - {}", hex(buf));
        return;
    };
    let data = &p.chunk_data[..p.data_size as usize];
    if p.flags & NET_PACKETFLAG_CONNLESS != 0 {
        println!("{ms} connless - {}", hex(&data[..data.len().min(16)]));
        return;
    }
    if p.flags & NET_PACKETFLAG_CONTROL != 0 {
        println!(
            "{ms} ctrl {} {}",
            data.first().copied().unwrap_or(255),
            hex(&data[1.min(data.len())..])
        );
        return;
    }
    let mut off = 0;
    for _ in 0..p.num_chunks {
        let (h, hl) = NetChunkHeader::unpack(&data[off..], 4);
        off += hl;
        let end = (off + h.size as usize).min(data.len());
        let chunk = &data[off..end];
        off = end;
        if h.flags & NET_CHUNKFLAG_RESEND != 0 {
            continue;
        }
        let mut u = Unpacker::new(chunk);
        match unpack_message_id(&mut u) {
            UnpackMessageId::Ok { id, sys } => {
                let rest = u.remaining();
                if sys {
                    println!("{ms} sys {} {}", sys_name(id), hex(rest));
                } else {
                    println!(
                        "{ms} game {} {}",
                        NetObjHandler::get_msg_name(id),
                        hex(rest)
                    );
                }
            }
            _ => println!("{ms} chunk ? {}", hex(chunk)),
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let listen: u16 = args[1].parse().expect("listen port");
    let server: SocketAddr = format!("127.0.0.1:{}", args[2])
        .parse()
        .expect("server port");
    let front = UdpSocket::bind(("127.0.0.1", listen)).expect("bind");
    let back = UdpSocket::bind("127.0.0.1:0").expect("bind");
    back.set_nonblocking(true).unwrap();
    front.set_nonblocking(true).unwrap();
    let t0 = Instant::now();
    let mut client: Option<SocketAddr> = None;
    let mut buf = [0u8; 2048];
    loop {
        let mut idle = true;
        if let Ok((n, from)) = front.recv_from(&mut buf) {
            idle = false;
            client = Some(from);
            log_packet(t0, &buf[..n]);
            let _ = back.send_to(&buf[..n], server);
        }
        if let Ok((n, _)) = back.recv_from(&mut buf) {
            idle = false;
            if let Some(c) = client {
                let _ = front.send_to(&buf[..n], c);
            }
        }
        if idle {
            std::thread::sleep(std::time::Duration::from_micros(200));
        }
    }
}
