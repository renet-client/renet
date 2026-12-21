//! `engine/shared/network.{h,cpp}`: constants, chunk headers, packet
//! construction and parsing (`CNetBase`), security tokens and
//! `CPacketChunkUnpacker`.

use std::fs::File;
use std::io::Write;
use std::sync::{LazyLock, Mutex};

use renet_protocol::system7;
use renet_shared::huffman::Huffman;

use crate::addr::NetAddr;
use crate::conn::NetConnection;
use crate::log::dbg_msg;
use crate::socket::NetSocket;

pub const NETSENDFLAG_VITAL: i32 = 1 << 0;
pub const NETSENDFLAG_CONNLESS: i32 = 1 << 1;
pub const NETSENDFLAG_FLUSH: i32 = 1 << 2;
pub const NETSENDFLAG_EXTENDED: i32 = 1 << 3;

pub const NETSTATE_OFFLINE: i32 = 0;
pub const NETSTATE_CONNECTING: i32 = 1;
pub const NETSTATE_ONLINE: i32 = 2;

pub const NET_MAX_PACKETSIZE: usize = 1400;
pub const NET_MAX_CONNLESS_PAYLOAD: usize = NET_MAX_PACKETSIZE - 6;
/// The size is packed into 10 bits in the chunk header.
pub const NET_MAX_CHUNK_SIZE: usize = 1023;
pub const NET_MAX_CHUNKHEADERSIZE: usize = 3;
pub const NET_PACKETHEADERSIZE: usize = 3;
pub const NET_CONNLESS_EXTRA_SIZE: usize = 4;
pub const NET_MAX_CLIENTS: usize = 128;
pub const NET_MAX_CONSOLE_CLIENTS: usize = 4;
pub const NET_MAX_SEQUENCE: i32 = 1 << 10;
pub const NET_MAX_PACKET_CHUNKS: i32 = 0xFF;

pub const NET_PACKETFLAG_UNUSED: i32 = 1 << 0;
pub const NET_PACKETFLAG_TOKEN: i32 = 1 << 1;
pub const NET_PACKETFLAG_CONTROL: i32 = 1 << 2;
pub const NET_PACKETFLAG_CONNLESS: i32 = 1 << 3;
pub const NET_PACKETFLAG_RESEND: i32 = 1 << 4;
pub const NET_PACKETFLAG_COMPRESSION: i32 = 1 << 5;
/// Not sent via the network directly.
pub const NET_PACKETFLAG_EXTENDED: i32 = 1 << 6;

pub const NET_CHUNKFLAG_VITAL: i32 = 1;
pub const NET_CHUNKFLAG_RESEND: i32 = 2;

pub const NET_CTRLMSG_KEEPALIVE: i32 = 0;
pub const NET_CTRLMSG_CONNECT: i32 = 1;
pub const NET_CTRLMSG_CONNECTACCEPT: i32 = 2;
pub const NET_CTRLMSG_ACCEPT: i32 = 3;
pub const NET_CTRLMSG_CLOSE: i32 = 4;

pub const NET_CONN_BUFFERSIZE: usize = 1024 * 32;
pub const NET_CONNLIMIT_IPS: usize = 256;
pub const NET_TOKENCACHE_ADDRESSEXPIRY: i64 = 64;
pub const NET_TOKENCACHE_PACKETEXPIRY: i64 = 5;

pub const NET_TOKEN_MAX: u32 = 0xffff_ffff;
pub const NET_TOKEN_NONE: u32 = NET_TOKEN_MAX;
pub const NET_TOKEN_MASK: u32 = NET_TOKEN_MAX;
pub const NET_TOKENREQUEST_DATASIZE: usize = 512;

/// 0.7 packet flags (`protocol7::NET_PACKETFLAG_*` in `protocolglue.cpp`).
pub mod flags7 {
    pub const NET_PACKETFLAG_CONTROL: i32 = 1 << 0;
    pub const NET_PACKETFLAG_RESEND: i32 = 1 << 1;
    pub const NET_PACKETFLAG_COMPRESSION: i32 = 1 << 2;
}

/// `SECURITY_TOKEN` (DDNet 0.6 security token, also the 0.7 token).
pub type SecurityToken = i32;
/// `TOKEN` (0.7).
pub type Token = u32;

pub const NET_SECURITY_TOKEN_UNKNOWN: SecurityToken = -1;
pub const NET_SECURITY_TOKEN_UNSUPPORTED: SecurityToken = 0;

/// `SECURITY_TOKEN_MAGIC`.
pub const SECURITY_TOKEN_MAGIC: [u8; 4] = *b"TKEN";
const NET_HEADER_EXTENDED: [u8; 2] = *b"xe";

/// Size of the chunk data of a [`PacketConstruct`].
pub const NET_CHUNKDATA_SIZE: usize = NET_MAX_PACKETSIZE - NET_PACKETHEADERSIZE;

/// `ToSecurityToken`: big-endian.
pub fn to_security_token(data: &[u8]) -> SecurityToken {
    i32::from_be_bytes([data[0], data[1], data[2], data[3]])
}

/// `WriteSecurityToken`: big-endian.
pub fn write_security_token(data: &mut [u8], token: SecurityToken) {
    data[..4].copy_from_slice(&token.to_be_bytes());
}

/// `PacketFlags_SixToSeven`.
pub fn packet_flags_six_to_seven(flags: i32) -> i32 {
    let mut seven = 0;
    if flags & NET_PACKETFLAG_CONTROL != 0 {
        seven |= flags7::NET_PACKETFLAG_CONTROL;
    }
    if flags & NET_PACKETFLAG_RESEND != 0 {
        seven |= flags7::NET_PACKETFLAG_RESEND;
    }
    if flags & NET_PACKETFLAG_COMPRESSION != 0 {
        seven |= flags7::NET_PACKETFLAG_COMPRESSION;
    }
    seven
}

/// `PacketFlags_SevenToSix`.
pub fn packet_flags_seven_to_six(flags: i32) -> i32 {
    let mut six = 0;
    if flags & flags7::NET_PACKETFLAG_CONTROL != 0 {
        six |= NET_PACKETFLAG_CONTROL;
    }
    if flags & flags7::NET_PACKETFLAG_RESEND != 0 {
        six |= NET_PACKETFLAG_RESEND;
    }
    if flags & flags7::NET_PACKETFLAG_COMPRESSION != 0 {
        six |= NET_PACKETFLAG_COMPRESSION;
    }
    six
}

/// `CNetChunk`: one message received or to send. `client_id` is `-1` for a
/// connectionless packet, `0` (the server) otherwise on the client.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetChunk {
    pub client_id: i32,
    /// Only meaningful for connectionless packets.
    pub address: NetAddr,
    /// `NETSENDFLAG_*` when sending; chunk flags (`NET_CHUNKFLAG_*`) when a
    /// connection chunk was received, `NETSENDFLAG_CONNLESS[|EXTENDED]` for
    /// connectionless ones.
    pub flags: i32,
    pub data: Vec<u8>,
    /// Only used with `NETSENDFLAG_EXTENDED | NETSENDFLAG_CONNLESS`.
    pub extra_data: [u8; NET_CONNLESS_EXTRA_SIZE],
}

impl NetChunk {
    /// `CNetChunk::AssertSizeSanity`.
    ///
    /// # Panics
    /// When the payload is too large for its kind of packet.
    pub fn assert_size_sanity(&self) {
        if self.flags & NETSENDFLAG_CONNLESS != 0 {
            assert!(
                self.data.len() <= NET_MAX_CONNLESS_PAYLOAD,
                "connless packet too large, size={}",
                self.data.len()
            );
        } else {
            assert!(
                self.data.len() <= NET_MAX_CHUNK_SIZE,
                "chunk too large, size={}",
                self.data.len()
            );
        }
    }
}

/// `CNetChunkHeader`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NetChunkHeader {
    pub flags: i32,
    pub size: i32,
    pub sequence: i32,
}

impl NetChunkHeader {
    /// `Pack`: writes 2 bytes, 3 for vital chunks, and returns the count.
    /// `split` is 4 for 0.6 and 6 for 0.7.
    ///
    /// # Panics
    /// When the size does not fit, like the `dbg_assert` upstream.
    pub fn pack(&self, data: &mut [u8], split: u32) -> usize {
        assert!(
            self.size >= 0 && self.size < 1 << (split + 6),
            "Invalid network chunk size: {}",
            self.size
        );
        data[0] = ((((self.flags & 3) << 6) | ((self.size >> split) & 0x3f)) & 0xff) as u8;
        data[1] = (self.size & ((1 << split) - 1)) as u8;
        if self.flags & NET_CHUNKFLAG_VITAL != 0 {
            data[1] |= ((self.sequence >> 2) & !((1 << split) - 1)) as u8;
            data[2] = (self.sequence & 0xff) as u8;
            return 3;
        }
        2
    }

    /// `Unpack`: returns the header and its length (2 or 3). Bytes past the
    /// end of `data` read as zero.
    pub fn unpack(data: &[u8], split: u32) -> (NetChunkHeader, usize) {
        let b = |i: usize| data.get(i).copied().unwrap_or(0) as i32;
        let flags = (b(0) >> 6) & 3;
        let size = ((b(0) & 0x3f) << split) | (b(1) & ((1 << split) - 1));
        if flags & NET_CHUNKFLAG_VITAL != 0 {
            let sequence = ((b(1) & !((1 << split) - 1)) << 2) | b(2);
            return (
                NetChunkHeader {
                    flags,
                    size,
                    sequence,
                },
                3,
            );
        }
        (
            NetChunkHeader {
                flags,
                size,
                sequence: -1,
            },
            2,
        )
    }
}

/// `CNetChunkResend`: a vital chunk kept until it is acked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NetChunkResend {
    pub flags: i32,
    pub data: Vec<u8>,
    pub sequence: i32,
    pub last_send_time: i64,
    pub first_send_time: i64,
}

/// `sizeof(CNetChunkResend)` on LP64, which counts against the resend buffer.
pub const NET_CHUNKRESEND_SIZE: usize = 40;

/// `CNetPacketConstruct`.
#[derive(Clone, PartialEq, Eq)]
pub struct PacketConstruct {
    pub flags: i32,
    pub ack: i32,
    pub num_chunks: i32,
    pub data_size: i32,
    pub chunk_data: [u8; NET_CHUNKDATA_SIZE],
    pub extra_data: [u8; NET_CONNLESS_EXTRA_SIZE],
}

impl Default for PacketConstruct {
    fn default() -> Self {
        PacketConstruct {
            flags: 0,
            ack: 0,
            num_chunks: 0,
            data_size: 0,
            chunk_data: [0; NET_CHUNKDATA_SIZE],
            extra_data: [0; NET_CONNLESS_EXTRA_SIZE],
        }
    }
}

impl std::fmt::Debug for PacketConstruct {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PacketConstruct")
            .field("flags", &self.flags)
            .field("ack", &self.ack)
            .field("num_chunks", &self.num_chunks)
            .field("data", &self.data())
            .finish()
    }
}

impl PacketConstruct {
    /// The valid part of `chunk_data`.
    pub fn data(&self) -> &[u8] {
        &self.chunk_data[..(self.data_size.max(0) as usize).min(NET_CHUNKDATA_SIZE)]
    }
}

/// `UnpackPacket` failed (`-1` upstream).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidPacket;

/// Outputs of [`unpack_packet`] besides the packet itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UnpackInfo {
    /// `*pSecurityToken` (0.7 token of the packet), if it was written.
    pub security_token: Option<SecurityToken>,
    /// `*pResponseToken`.
    pub response_token: SecurityToken,
    /// `*pDecompressed`: decompression was attempted.
    pub decompressed: bool,
}

struct DataLogs {
    sent: Option<File>,
    recv: Option<File>,
}

static DATA_LOGS: Mutex<DataLogs> = Mutex::new(DataLogs {
    sent: None,
    recv: None,
});
static HUFFMAN: LazyLock<Huffman> = LazyLock::new(Huffman::new);

fn data_log(sent: bool, ty: i32, data: &[u8]) {
    let mut logs = DATA_LOGS.lock().unwrap_or_else(|e| e.into_inner());
    let file = if sent { &mut logs.sent } else { &mut logs.recv };
    if let Some(f) = file {
        // The log is best effort, as `io_write` upstream.
        let _ = f.write_all(&ty.to_ne_bytes());
        let _ = f.write_all(&(data.len() as i32).to_ne_bytes());
        let _ = f.write_all(data);
        let _ = f.flush();
    }
}

/// `CNetBase::OpenLog`.
pub fn open_log(sent: Option<File>, recv: Option<File>) {
    let mut logs = DATA_LOGS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(f) = sent {
        logs.sent = Some(f);
        dbg_msg("network", "logging sent packages");
    } else {
        dbg_msg("network", "failed to start logging sent packages");
    }
    if let Some(f) = recv {
        logs.recv = Some(f);
        dbg_msg("network", "logging recv packages");
    } else {
        dbg_msg("network", "failed to start logging recv packages");
    }
}

/// `CNetBase::CloseLog`.
pub fn close_log() {
    let mut logs = DATA_LOGS.lock().unwrap_or_else(|e| e.into_inner());
    if logs.sent.take().is_some() {
        dbg_msg("network", "stopped logging sent packages");
    }
    if logs.recv.take().is_some() {
        dbg_msg("network", "stopped logging recv packages");
    }
}

/// `CNetBase::Init` (the Huffman table is built lazily).
pub fn init() {
    LazyLock::force(&HUFFMAN);
}

/// `CNetBase::Compress`: `-1` on failure.
pub fn compress(data: &[u8], output: &mut [u8]) -> i32 {
    HUFFMAN.compress(data, output).map_or(-1, |n| n as i32)
}

/// `CNetBase::Decompress`: `-1` on failure.
pub fn decompress(data: &[u8], output: &mut [u8]) -> i32 {
    HUFFMAN.decompress(data, output).map_or(-1, |n| n as i32)
}

/// `CNetBase::IsValidConnectionOrientedPacket`.
pub fn is_valid_connection_oriented_packet(packet: &PacketConstruct) -> bool {
    if packet.flags & !(NET_PACKETFLAG_CONTROL | NET_PACKETFLAG_RESEND | NET_PACKETFLAG_COMPRESSION)
        != 0
    {
        return false;
    }
    if packet.flags & NET_PACKETFLAG_CONTROL != 0 {
        // Control packets carry the control message byte, no chunks, and are never compressed.
        return packet.num_chunks == 0
            && packet.data_size > 0
            && packet.flags & NET_PACKETFLAG_COMPRESSION == 0;
    }
    // Packets may be empty only to request a resend.
    let min_chunks = if packet.flags & NET_PACKETFLAG_RESEND != 0 {
        0
    } else {
        1
    };
    packet.num_chunks >= min_chunks && packet.num_chunks <= NET_MAX_PACKET_CHUNKS
}

/// `CNetBase::SendPacketConnless`.
///
/// # Panics
/// When `data` is longer than [`NET_MAX_CONNLESS_PAYLOAD`].
pub fn send_packet_connless(
    socket: &dyn NetSocket,
    addr: &NetAddr,
    data: &[u8],
    extended: bool,
    extra: &[u8; NET_CONNLESS_EXTRA_SIZE],
) {
    const DATA_OFFSET: usize = NET_HEADER_EXTENDED.len() + NET_CONNLESS_EXTRA_SIZE;
    assert!(
        data.len() <= NET_MAX_PACKETSIZE - DATA_OFFSET,
        "Invalid DataSize for CNetBase::SendPacketConnless: {} > {}",
        data.len(),
        NET_MAX_PACKETSIZE - DATA_OFFSET
    );
    let mut buffer = [0u8; NET_MAX_PACKETSIZE];
    if extended {
        buffer[..2].copy_from_slice(&NET_HEADER_EXTENDED);
        buffer[2..DATA_OFFSET].copy_from_slice(extra);
    } else {
        buffer[..DATA_OFFSET].fill(0xFF);
    }
    buffer[DATA_OFFSET..DATA_OFFSET + data.len()].copy_from_slice(data);
    socket.send(addr, &buffer[..DATA_OFFSET + data.len()]);
}

/// `CNetBase::SendPacketConnlessWithToken7`.
///
/// # Panics
/// When `data` does not fit in a packet.
pub fn send_packet_connless_with_token7(
    socket: &dyn NetSocket,
    addr: &NetAddr,
    data: &[u8],
    token: SecurityToken,
    response_token: SecurityToken,
) {
    const DATA_OFFSET: usize = 1 + 2 * 4;
    assert!(
        data.len() <= NET_MAX_PACKETSIZE - DATA_OFFSET,
        "Invalid DataSize for CNetBase::SendPacketConnlessWithToken7: {} > {}",
        data.len(),
        NET_MAX_PACKETSIZE - DATA_OFFSET
    );
    let mut buffer = [0u8; NET_MAX_PACKETSIZE];
    buffer[0] = ((NET_PACKETFLAG_CONNLESS << 2) | 1) as u8;
    write_security_token(&mut buffer[1..], token);
    write_security_token(&mut buffer[5..], response_token);
    buffer[DATA_OFFSET..DATA_OFFSET + data.len()].copy_from_slice(data);
    socket.send(addr, &buffer[..DATA_OFFSET + data.len()]);
}

/// `CNetBase::SendPacket`. Like upstream it changes `packet`: the 0.6
/// security token is appended to its data and the compression flag (and for
/// 0.7 the flag translation) is applied to its flags.
///
/// # Panics
/// On an invalid packet or one with the compression flag already set.
pub fn send_packet(
    socket: &dyn NetSocket,
    addr: &NetAddr,
    packet: &mut PacketConstruct,
    security_token: SecurityToken,
    sixup: bool,
) {
    assert!(
        is_valid_connection_oriented_packet(packet),
        "Invalid packet to send. Flags={} Ack={} NumChunks={} Size={}",
        packet.flags,
        packet.ack,
        packet.num_chunks,
        packet.data_size
    );
    assert!(
        packet.flags & NET_PACKETFLAG_COMPRESSION == 0,
        "Do not set NET_PACKETFLAG_COMPRESSION, it will be set automatically when appropriate"
    );

    let mut buffer = [0u8; NET_MAX_PACKETSIZE];
    data_log(true, 1, packet.data());

    let mut header_size = NET_PACKETHEADERSIZE;
    if sixup {
        header_size += 4;
        write_security_token(&mut buffer[3..], security_token);
    } else if security_token != NET_SECURITY_TOKEN_UNSUPPORTED {
        // Even NET_SECURITY_TOKEN_UNKNOWN is appended, hoping to negotiate it.
        let at = packet.data_size as usize;
        write_security_token(&mut packet.chunk_data[at..], security_token);
        packet.data_size += 4;
    }

    // only compress non-control packets
    let mut compressed_size = -1;
    if packet.flags & NET_PACKETFLAG_CONTROL == 0 {
        compressed_size = compress(packet.data(), &mut buffer[header_size..]);
    }

    let mut final_size;
    if compressed_size > 0 && compressed_size < packet.data_size {
        final_size = compressed_size as usize;
        packet.flags |= NET_PACKETFLAG_COMPRESSION;
    } else {
        final_size = packet.data_size as usize;
        buffer[header_size..header_size + final_size]
            .copy_from_slice(&packet.chunk_data[..final_size]);
    }

    if sixup {
        packet.flags = packet_flags_six_to_seven(packet.flags);
    }

    final_size += header_size;
    buffer[0] = ((((packet.flags << 2) & 0xfc) | ((packet.ack >> 8) & 0x3)) & 0xff) as u8;
    buffer[1] = (packet.ack & 0xff) as u8;
    buffer[2] = (packet.num_chunks & 0xff) as u8;
    socket.send(addr, &buffer[..final_size]);
    data_log(true, 0, &buffer[..final_size]);
}

/// `CNetBase::UnpackPacketFlags`.
pub fn unpack_packet_flags(buffer: &[u8]) -> Option<i32> {
    if buffer.len() < NET_PACKETHEADERSIZE || buffer.len() > NET_MAX_PACKETSIZE {
        return None;
    }
    Some((buffer[0] >> 2) as i32)
}

/// `CNetBase::UnpackPacket`.
///
/// `sixup` is in/out as upstream: a connection packet with the 0.7 control
/// bit, or a 0.7 connless header, switches it on (a 0.6 connless header
/// switches it off). `want_tokens` corresponds to passing non-null
/// `pSecurityToken`/`pResponseToken`; without them 0.7 packets are rejected.
/// `allow_decompression == false` rejects compressed packets.
///
/// On failure `packet` may be partially overwritten, like upstream.
pub fn unpack_packet(
    buffer: &[u8],
    packet: &mut PacketConstruct,
    sixup: &mut bool,
    allow_decompression: bool,
    want_tokens: bool,
) -> Result<UnpackInfo, InvalidPacket> {
    let mut info = UnpackInfo {
        security_token: None,
        response_token: NET_SECURITY_TOKEN_UNKNOWN,
        decompressed: false,
    };
    let flags = unpack_packet_flags(buffer).ok_or(InvalidPacket)?;
    let size = buffer.len();

    data_log(false, 0, buffer);

    packet.flags = flags;
    if packet.flags & NET_PACKETFLAG_CONNLESS != 0 {
        *sixup = buffer[0] & 0x3 == 1;
        if *sixup && !want_tokens {
            return Err(InvalidPacket);
        }
        let offset = if *sixup { 9 } else { 6 };
        if size < offset {
            return Err(InvalidPacket);
        }
        if *sixup {
            info.security_token = Some(to_security_token(&buffer[1..]));
            info.response_token = to_security_token(&buffer[5..]);
        }
        packet.flags = NET_PACKETFLAG_CONNLESS;
        packet.ack = 0;
        packet.num_chunks = 0;
        packet.data_size = (size - offset) as i32;
        packet.chunk_data[..size - offset].copy_from_slice(&buffer[offset..]);
        if !*sixup && buffer[..2] == NET_HEADER_EXTENDED {
            packet.flags |= NET_PACKETFLAG_EXTENDED;
            packet.extra_data.copy_from_slice(&buffer[2..6]);
        }
    } else {
        if packet.flags & NET_PACKETFLAG_UNUSED != 0 {
            *sixup = true;
        }
        if *sixup && !want_tokens {
            return Err(InvalidPacket);
        }
        let data_start = if *sixup { 7 } else { NET_PACKETHEADERSIZE };
        if size < data_start {
            return Err(InvalidPacket);
        }
        packet.ack = (((buffer[0] & 0x3) as i32) << 8) | buffer[1] as i32;
        packet.num_chunks = buffer[2] as i32;
        packet.data_size = (size - data_start) as i32;
        if *sixup {
            packet.flags = packet_flags_seven_to_six(packet.flags);
            info.security_token = Some(to_security_token(&buffer[3..]));
        }
        if !is_valid_connection_oriented_packet(packet) {
            return Err(InvalidPacket);
        }
        if packet.flags & NET_PACKETFLAG_COMPRESSION != 0 {
            if !allow_decompression {
                return Err(InvalidPacket);
            }
            info.decompressed = true;
            packet.data_size = decompress(&buffer[data_start..], &mut packet.chunk_data);
            if packet.data_size < 0 {
                return Err(InvalidPacket);
            }
        } else {
            packet.chunk_data[..size - data_start].copy_from_slice(&buffer[data_start..]);
        }
    }

    // the response token (a bit hacky: this function shouldn't know about control packets)
    if packet.flags & NET_PACKETFLAG_CONTROL != 0
        && packet.data_size > 4 // control byte + token
        && (packet.chunk_data[0] as i32 == NET_CTRLMSG_CONNECT || (*sixup && packet.chunk_data[0] as i32 == system7::NET_CTRLMSG_TOKEN))
    {
        info.response_token = to_security_token(&packet.chunk_data[1..]);
    }

    data_log(false, 1, packet.data());
    Ok(info)
}

/// `CNetBase::SendControlMsg`.
#[allow(clippy::too_many_arguments)]
pub fn send_control_msg(
    socket: &dyn NetSocket,
    addr: &NetAddr,
    ack: i32,
    control_msg: i32,
    extra: &[u8],
    security_token: SecurityToken,
    sixup: bool,
) {
    let mut construct = PacketConstruct {
        flags: NET_PACKETFLAG_CONTROL,
        ack,
        num_chunks: 0,
        ..Default::default()
    };
    construct.data_size = 1 + extra.len() as i32;
    construct.chunk_data[0] = control_msg as u8;
    construct.chunk_data[1..1 + extra.len()].copy_from_slice(extra);
    send_packet(socket, addr, &mut construct, security_token, sixup);
}

/// `CNetBase::SendControlMsgWithToken7`.
pub fn send_control_msg_with_token7(
    socket: &dyn NetSocket,
    addr: &NetAddr,
    token: Token,
    ack: i32,
    control_msg: i32,
    my_token: Token,
    extended: bool,
) {
    let mut request = [0u8; NET_TOKENREQUEST_DATASIZE];
    request[..4].copy_from_slice(&my_token.to_be_bytes());
    let size = if extended {
        NET_TOKENREQUEST_DATASIZE
    } else {
        4
    };
    send_control_msg(
        socket,
        addr,
        ack,
        control_msg,
        &request[..size],
        token as SecurityToken,
        true,
    );
}

/// `CNetBase::IsSeqInBackroom`: the backroom is `ack - NET_MAX_SEQUENCE/2 ..= ack`.
pub fn is_seq_in_backroom(seq: i32, ack: i32) -> bool {
    let bottom = ack - NET_MAX_SEQUENCE / 2;
    if bottom < 0 {
        seq <= ack || seq >= bottom + NET_MAX_SEQUENCE
    } else {
        seq <= ack && seq >= bottom
    }
}

/// `CPacketChunkUnpacker`: yields the chunks of one connection packet,
/// updating the connection's ack and requesting resends.
#[derive(Clone, Debug, Default)]
pub struct PacketChunkUnpacker {
    valid: bool,
    addr: NetAddr,
    current_chunk: i32,
    current_offset: i32,
    client_id: i32,
    data: PacketConstruct,
}

impl PacketChunkUnpacker {
    /// `FeedPacket`.
    ///
    /// # Panics
    /// When still unpacking, or on a control/connless/empty packet.
    pub fn feed_packet(&mut self, addr: &NetAddr, packet: &PacketConstruct, client_id: i32) {
        assert!(!self.valid, "Chunk unpacker is already unpacking");
        self.valid = true;
        self.addr = *addr;
        self.client_id = client_id;
        self.current_chunk = 0;
        self.current_offset = 0;
        self.data.clone_from(packet);
        assert!(
            self.data.flags & (NET_PACKETFLAG_CONNLESS | NET_PACKETFLAG_CONTROL) == 0
                && self.data.data_size > 0
                && self.data.num_chunks > 0,
            "Invalid packet for chunk unpacker: flags={} size={} chunks={}",
            self.data.flags,
            self.data.data_size,
            self.data.num_chunks
        );
    }

    /// `UnpackNextChunk`. `conn` is the connection the packet was fed for.
    pub fn unpack_next_chunk(&mut self, conn: &mut NetConnection) -> Option<NetChunk> {
        if !self.valid {
            return None;
        }
        let end = self.data.data_size;
        loop {
            if self.current_chunk >= self.data.num_chunks {
                self.valid = false;
                return None;
            }
            // the chunk header is two bytes, three for vital chunks
            if self.current_offset + 2 > self.data.data_size {
                self.valid = false;
                return None;
            }
            let split = if conn.sixup { 6 } else { 4 };
            let (header, header_len) = NetChunkHeader::unpack(
                &self.data.chunk_data[self.current_offset as usize..],
                split,
            );
            self.current_chunk += 1;
            let start = self.current_offset + header_len as i32;
            if start + header.size > end {
                self.valid = false;
                return None;
            }
            self.current_offset = start + header.size;

            if header.flags & NET_CHUNKFLAG_VITAL != 0 {
                // anti spoof: ignore unknown sequence
                let ack = conn.ack as i32;
                if header.sequence == (ack + 1) % NET_MAX_SEQUENCE || conn.unknown_seq {
                    conn.unknown_seq = false;
                    // in sequence
                    conn.ack = header.sequence as u16;
                } else {
                    // old packet that we already got
                    if is_seq_in_backroom(header.sequence, ack) {
                        continue;
                    }
                    // out of sequence, request resend
                    if conn.config.debug != 0 {
                        dbg_msg(
                            "conn",
                            &format!(
                                "asking for resend {} {}",
                                header.sequence,
                                (ack + 1) % NET_MAX_SEQUENCE
                            ),
                        );
                    }
                    conn.signal_resend();
                    continue;
                }
            }

            return Some(NetChunk {
                client_id: self.client_id,
                address: self.addr,
                flags: header.flags,
                data: self.data.chunk_data[start as usize..(start + header.size) as usize].to_vec(),
                extra_data: [0; NET_CONNLESS_EXTRA_SIZE],
            });
        }
    }

    /// `Reset`.
    pub fn reset(&mut self) {
        self.valid = false;
    }
}
