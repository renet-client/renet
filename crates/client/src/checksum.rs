//! `engine/client/checksum.h` (`CChecksumData`/`CChecksum`) and
//! `CClient::InitChecksum`/`HandleChecksum`: the answer to a server's
//! `NETMSG_CHECKSUM_REQUEST`, a salted SHA256 over a byte range of
//! "client fingerprint" data followed by the client executable.
//!
//! The byte layout of `CChecksumData` (LP64) is rebuilt here field by
//! field, with `CConfig` laid out from the config variable table in
//! declaration order. The values are this client's own (its version
//! string, `sizeof` of its own structures, its executable), so the digests
//! naturally differ from the C++ client's; the request/response protocol
//! and the error codes are the same.

use sha2::{Digest, Sha256};

use renet_console::config::{VARIABLES, VarKind};
use renet_console::{CFGFLAG_CLIENT, CFGFLAG_INSENSITIVE, Config};
use renet_protocol::ex::NETMSG_CHECKSUM_RESPONSE;
use renet_protocol::message::MsgPacker;
use renet_protocol::system::MSGFLAG_VITAL;
use renet_protocol::uuid::Uuid;
use renet_shared::packer::Unpacker;

use crate::client::Client;
use crate::interfaces::GameClient;

/// `DDNET_CHECKSUM_SALT` (`salt@checksum.ddnet.tw`).
const CHECKSUM_SALT: [u8; 16] = [
    0xdb, 0x87, 0x7f, 0x2b, 0x2d, 0xdb, 0x3b, 0xa6, 0x9f, 0x67, 0xa6, 0xd1, 0x69, 0xec, 0x67, 0x1d,
];

/// Offsets of `CConfig` members: `(variable index, offset, size)`.
fn config_layout() -> (Vec<(usize, usize, usize)>, usize) {
    let mut out = Vec::with_capacity(VARIABLES.len());
    let mut off = 0usize;
    for (i, v) in VARIABLES.iter().enumerate() {
        let (align, size) = match v.kind {
            VarKind::Int { .. } | VarKind::Color { .. } => (4, 4),
            VarKind::Str { len, .. } => (1, len),
        };
        off = off.div_ceil(align) * align;
        out.push((i, off, size));
        off += size;
    }
    (out, off.div_ceil(4) * 4)
}

/// `CChecksum`: the raw bytes of `CChecksumData`.
#[derive(Clone, Debug, Default)]
pub struct Checksum {
    pub bytes: Vec<u8>,
    config_offset: usize,
    own_executable: Option<Vec<u8>>,
    own_executable_size: i64,
}

struct Writer<'a>(&'a mut Vec<u8>);

impl Writer<'_> {
    fn align(&mut self, a: usize) {
        while !self.0.len().is_multiple_of(a) {
            self.0.push(0);
        }
    }
    fn i32(&mut self, v: i32) {
        self.align(4);
        self.0.extend_from_slice(&v.to_ne_bytes());
    }
    fn i64(&mut self, v: i64) {
        self.align(8);
        self.0.extend_from_slice(&v.to_ne_bytes());
    }
    fn chars(&mut self, s: &str, len: usize) {
        let mut b = renet_console::cstr::copy_trunc(s.as_bytes(), len);
        b.resize(len, 0);
        self.0.extend_from_slice(&b);
    }
}

fn record(flags: i32) -> bool {
    // CHECKSUM_RECORD(Flags)
    (flags & CFGFLAG_CLIENT) == 0 || (flags & CFGFLAG_INSENSITIVE) != 0
}

impl Checksum {
    fn write_config(&mut self, config: &Config) {
        let (layout, size) = config_layout();
        let base = self.config_offset;
        self.bytes[base..base + size].fill(0);
        for (i, off, len) in layout {
            let v = &VARIABLES[i];
            if !record(v.flags) {
                continue;
            }
            let dst = &mut self.bytes[base + off..base + off + len];
            match v.kind {
                VarKind::Int { get, .. } => dst.copy_from_slice(&get(config).to_ne_bytes()),
                VarKind::Color { get, .. } => dst.copy_from_slice(&get(config).to_ne_bytes()),
                VarKind::Str { get, .. } => {
                    let b = renet_console::cstr::copy_trunc(get(config).as_bytes(), len);
                    dst[..b.len()].copy_from_slice(&b);
                }
            }
        }
    }
}

impl Client {
    /// `InitChecksum()` + `IConsole::InitChecksum`.
    pub(crate) fn init_checksum(&mut self, gc: &dyn GameClient) {
        let (_, config_size) = config_layout();
        let mut bytes = Vec::new();
        let mut w = Writer(&mut bytes);
        w.i32(0); // m_SizeofData, patched below
        w.chars(
            &format!(
                "{} {} ({}; {})",
                renet_protocol::version::GAME_NAME,
                renet_protocol::version::GAME_RELEASE_VERSION,
                renet_engine::http::CONF_PLATFORM_STRING,
                renet_engine::http::CONF_ARCH_STRING
            ),
            128,
        );
        w.i32(gc.ddnet_version());
        w.chars(&os_version(), 256);
        w.i64(renet_net::time::time_get());
        let mut random = [0u8; 4];
        getrandom::fill(&mut random).expect("secure_random_fill failed");
        w.i32(i32::from_ne_bytes(random));
        w.i32(std::mem::size_of::<Client>() as i32); // m_SizeofClient
        w.i32(0); // m_SizeofGameClient
        w.i32(0); // m_Zoom (float 0.0)
        w.i32(config_size as i32); // m_SizeofConfig
        w.align(4);
        let config_offset = w.0.len();
        w.0.resize(config_offset + config_size, 0);
        let (num, cmds) = self.console.checksum_commands(1024);
        w.i32(num);
        for i in 0..1024 {
            w.i32(cmds.get(i).copied().unwrap_or(0));
        }
        w.i32(0); // m_NumComponents
        for _ in 0..64 {
            w.i32(0);
        }
        w.i32(0); // m_NumFiles
        w.i32(0); // m_NumExtra
        for _ in 0..1024 {
            w.i32(0);
        }
        w.align(8);
        let total = bytes.len() as i32;
        bytes[0..4].copy_from_slice(&total.to_ne_bytes());
        self.checksum = Checksum {
            bytes,
            config_offset,
            own_executable: None,
            own_executable_size: 0,
        };
    }

    /// `HandleChecksum(Conn, Uuid, pUnpacker)`: 0 if answered, else the
    /// error code sent back.
    pub(crate) fn handle_checksum(
        &mut self,
        conn: usize,
        uuid: Uuid,
        unpacker: &mut Unpacker<'_>,
    ) -> i32 {
        let start = unpacker.get_int();
        let length = unpacker.get_int();
        if unpacker.error() {
            return 1;
        }
        if start < 0 || length < 0 || start > i32::MAX - length {
            return 2;
        }
        let len_bytes = self.checksum.bytes.len() as i32;
        let end = start + length;
        let checksum_bytes_end = end.min(len_bytes);
        let file_start = start.max(len_bytes);
        if start <= len_bytes {
            let config = self.console.config.clone();
            self.checksum.write_config(&config);
        }
        if end > len_bytes {
            if self.checksum.own_executable_size == 0 {
                match std::env::current_exe().and_then(std::fs::read) {
                    Ok(b) => {
                        self.checksum.own_executable_size = b.len() as i64;
                        self.checksum.own_executable = Some(b);
                    }
                    Err(_) => self.checksum.own_executable_size = -1,
                }
            }
            // Own executable not available.
            if self.checksum.own_executable_size < 0 {
                return 3;
            }
            if (end - len_bytes) as i64 > self.checksum.own_executable_size {
                return 4;
            }
        }

        let mut sha = Sha256::new();
        sha.update(CHECKSUM_SALT);
        sha.update(uuid.0);
        sha.update((start as u32).to_be_bytes());
        sha.update((end as u32).to_be_bytes());
        if start < len_bytes {
            sha.update(&self.checksum.bytes[start as usize..checksum_bytes_end as usize]);
        }
        if end > len_bytes {
            let exe = self.checksum.own_executable.as_deref().unwrap_or(&[]);
            let from = (file_start - len_bytes) as usize;
            let to = (end - len_bytes) as usize;
            sha.update(&exe[from.min(exe.len())..to.min(exe.len())]);
        }
        let digest: [u8; 32] = sha.finalize().into();

        let mut msg = MsgPacker::new(NETMSG_CHECKSUM_RESPONSE, true, false);
        msg.add_raw(&uuid.0);
        msg.add_raw(&digest);
        self.send_msg(conn, &msg, MSGFLAG_VITAL);
        0
    }
}

/// `os_version_str`.
fn os_version() -> String {
    #[cfg(target_os = "linux")]
    {
        let read = |p: &str| std::fs::read_to_string(p).ok().map(|s| s.trim().to_owned());
        match (
            read("/proc/sys/kernel/ostype"),
            read("/proc/sys/kernel/osrelease"),
        ) {
            (Some(t), Some(r)) => format!("{t} {r}"),
            _ => "unknown".to_owned(),
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        std::env::consts::OS.to_owned()
    }
}
