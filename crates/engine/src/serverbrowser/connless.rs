//! The connectionless server info packets (`SERVERBROWSE_INFO`,
//! `SERVERBROWSE_INFO_EXTENDED`, `SERVERBROWSE_INFO_EXTENDED_MORE`) as
//! `CClient::ProcessConnlessPacket` / `ProcessServerInfo` and
//! `CClient::PreprocessConnlessPacket7` (`game/client/sixup_translate_connless.cpp`)
//! handle them.
//!
//! The client-specific tail of `ProcessServerInfo` (current server info,
//! pong handling) stays with the client: [`ServerBrowser::process_server_info`]
//! returns the parsed info and token for it.

use renet_net::addr::{NetAddr, net_addr_str};
use renet_shared::packer::{Packer, SANITIZE_CC, SKIP_START_WHITESPACES, Unpacker};

use super::{BrowserHost, ServerBrowser};
use crate::serverinfo::*;
use crate::strutil::{clean_whitespaces, copy_trunc_str, str_toint};

/// What [`ServerBrowser::process_server_info`] parsed.
#[derive(Clone, Debug, PartialEq)]
pub struct ProcessedServerInfo {
    /// The packet's `SERVERINFO_*` type (`RawType`).
    pub raw_type: i32,
    /// `SERVERINFO_EXTENDED` for `EXTENDED_MORE`, else `raw_type`.
    pub saved_type: i32,
    pub token: i32,
    pub info: ServerInfo,
    /// The info was a duplicate extended packet, so the browser did not
    /// take it.
    pub duplicated_packet: bool,
}

/// The `SERVERINFO_*` type of a connectionless packet and its payload after
/// the 8-byte header (`ProcessConnlessPacket`).
pub fn connless_server_info_type(data: &[u8]) -> Option<(i32, &[u8])> {
    if data.len() < SERVERBROWSE_SIZE {
        return None;
    }
    let header = &data[..SERVERBROWSE_SIZE];
    let ty = if header == SERVERBROWSE_INFO {
        SERVERINFO_VANILLA
    } else if header == SERVERBROWSE_INFO_EXTENDED {
        SERVERINFO_EXTENDED
    } else if header == SERVERBROWSE_INFO_EXTENDED_MORE {
        SERVERINFO_EXTENDED_MORE
    } else {
        return None;
    };
    Some((ty, &data[SERVERBROWSE_SIZE..]))
}

/// `SavedServerInfoType`.
pub fn saved_server_info_type(ty: i32) -> i32 {
    if ty == SERVERINFO_EXTENDED_MORE {
        SERVERINFO_EXTENDED
    } else {
        ty
    }
}

fn get_string(up: &mut Unpacker<'_>, size: usize) -> String {
    copy_trunc_str(
        &up.get_string_ex(SANITIZE_CC | SKIP_START_WHITESPACES),
        size,
    )
}

fn get_int(up: &mut Unpacker<'_>) -> i32 {
    str_toint(up.get_string().as_bytes())
}

/// The server info parsing of `ProcessServerInfo`: `None` when the packet
/// is dropped (invalid counts, unknown type, a broken player entry); also
/// returns whether the packet duplicated an extended part already seen.
pub fn parse_server_info(
    raw_type: i32,
    from: &NetAddr,
    data: &[u8],
    previous: Option<&ServerInfo>,
) -> Option<(ServerInfo, i32, bool)> {
    let saved_type = saved_server_info_type(raw_type);
    let mut info = match previous {
        Some(p) if saved_type == SERVERINFO_EXTENDED && saved_type == p.type_ => p.clone(),
        _ => {
            let mut i = ServerInfo {
                num_addresses: 1,
                ..Default::default()
            };
            i.addresses[0] = *from;
            i
        }
    };
    info.type_ = saved_type;
    info.address = copy_trunc_str(&net_addr_str(from, true), SERVERINFO_ADDRESS_SIZE);

    let mut up = Unpacker::new(data);
    let token = get_int(&mut up);
    let mut packet_no = 0;
    if raw_type != SERVERINFO_EXTENDED_MORE {
        info.version = get_string(&mut up, 32);
        info.name = get_string(&mut up, 64);
        info.map = get_string(&mut up, MAX_MAP_LENGTH);
        if saved_type == SERVERINFO_EXTENDED {
            info.map_crc = get_int(&mut up);
            info.map_size = get_int(&mut up);
        }
        info.game_type = get_string(&mut up, 16);
        info.flags = get_int(&mut up);
        info.num_players = get_int(&mut up);
        info.max_players = get_int(&mut up);
        info.num_clients = get_int(&mut up);
        info.max_clients = get_int(&mut up);
        if info.num_clients < 0
            || info.max_clients < 0
            || info.num_players < 0
            || info.max_players < 0
            || info.num_players > info.num_clients
            || info.max_players > info.max_clients
        {
            return None;
        }
        match saved_type {
            SERVERINFO_VANILLA => {
                if info.max_players > VANILLA_MAX_CLIENTS || info.max_clients > VANILLA_MAX_CLIENTS
                {
                    return None;
                }
            }
            SERVERINFO_64_LEGACY => {
                if info.max_players > MAX_CLIENTS as i32 || info.max_clients > MAX_CLIENTS as i32 {
                    return None;
                }
            }
            SERVERINFO_EXTENDED => {
                if info.num_players > info.num_clients {
                    return None;
                }
            }
            _ => panic!("unknown serverinfo type"),
        }
    } else {
        packet_no = get_int(&mut up);
        // 0 is reserved for the main packet.
        if packet_no <= 0 || packet_no >= 64 {
            return None;
        }
    }

    let mut duplicated = false;
    if saved_type == SERVERINFO_EXTENDED {
        up.get_string(); // extra info, reserved
        let flag = 1u64 << packet_no;
        duplicated = info.received_packets & flag != 0;
        info.received_packets |= flag;
    }

    let mut ignore_error = false;
    let mut i = 0;
    while i < MAX_CLIENTS && info.clients.len() < MAX_CLIENTS && !up.error() {
        let mut client = ServerInfoClient {
            name: get_string(&mut up, MAX_NAME_LENGTH),
            ..Default::default()
        };
        if up.error() {
            // Packet end, no problem unless it happens during one player info.
            ignore_error = true;
            break;
        }
        client.clan = get_string(&mut up, MAX_CLAN_LENGTH);
        client.country = get_int(&mut up);
        if !(country_code::MINIMUM..=country_code::MAXIMUM).contains(&client.country) {
            client.country = country_code::DEFAULT;
        }
        client.score = get_int(&mut up);
        client.player = get_int(&mut up) != 0;
        if saved_type == SERVERINFO_EXTENDED {
            up.get_string(); // extra info, reserved
        }
        if !up.error() {
            if saved_type == SERVERINFO_64_LEGACY {
                let flag = 1u64.wrapping_shl(i as u32);
                if info.received_packets & flag == 0 {
                    info.received_packets |= flag;
                    info.clients.push(client);
                }
            } else {
                info.clients.push(client);
            }
        }
        i += 1;
    }
    info.name = clean_whitespaces(&info.name);
    if !up.error() || ignore_error {
        Some((info, token, duplicated))
    } else {
        None
    }
}

impl ServerBrowser {
    /// `CClient::ProcessServerInfo` up to the server browser update: parses
    /// the packet, fills in community and rank and hands it to
    /// `OnServerInfoUpdate` unless it is a duplicate or older than what the
    /// entry has. `None` when the packet was dropped.
    pub fn process_server_info(
        &mut self,
        raw_type: i32,
        from: &NetAddr,
        data: &[u8],
        host: &mut dyn BrowserHost,
    ) -> Option<ProcessedServerInfo> {
        let entry = self.find(from);
        let saved_type = saved_server_info_type(raw_type);
        let previous = entry
            .filter(|&e| self.entry(e).got_info)
            .map(|e| self.entry(e).info.clone());
        let (mut info, token, duplicated) =
            parse_server_info(raw_type, from, data, previous.as_ref())?;
        if raw_type != SERVERINFO_EXTENDED_MORE {
            // The C++ does this between the counts check and the type check;
            // neither depends on it.
            self.update_server_community(&mut info);
            self.update_server_rank(&mut info);
        }
        let entry_ok = match entry {
            None => true,
            Some(e) => !self.entry(e).got_info || saved_type >= self.entry(e).info.type_,
        };
        if !duplicated && entry_ok {
            self.on_server_info_update(from, token, &info, host);
        }
        Some(ProcessedServerInfo {
            raw_type,
            saved_type,
            token,
            info,
            duplicated_packet: duplicated,
        })
    }
}

/// `CClient::PreprocessConnlessPacket7`: rewrites a 0.7 `SERVERBROWSE_INFO`
/// packet into the 0.6 (vanilla or extended) format in place. Returns false
/// if the packet should be dropped. Other packets are left alone.
pub fn preprocess_connless_packet7(data: &mut Vec<u8>) -> bool {
    if data.len() < SERVERBROWSE_SIZE || data[..SERVERBROWSE_SIZE] != SERVERBROWSE_INFO {
        return true;
    }
    let mut up = Unpacker::new(&data[SERVERBROWSE_SIZE..]);
    let gs = |up: &mut Unpacker<'_>, size: usize| {
        copy_trunc_str(
            &up.get_string_ex(SANITIZE_CC | SKIP_START_WHITESPACES),
            size,
        )
    };
    let mut token = up.get_int();
    let version = gs(&mut up, 32);
    let name = clean_whitespaces(&gs(&mut up, 64));
    up.get_string_ex(SANITIZE_CC | SKIP_START_WHITESPACES); // Hostname
    let map = gs(&mut up, MAX_MAP_LENGTH);
    let game_type = gs(&mut up, 16);
    let flags = up.get_int();
    up.get_int(); // Server level
    let num_players = up.get_int();
    let max_players = up.get_int();
    let num_clients = up.get_int();
    let max_clients = up.get_int();
    let n = num_clients.clamp(0, SERVERINFO_MAX_CLIENTS as i32) as usize;
    let mut clients = Vec::with_capacity(n);
    for _ in 0..n {
        let cname = gs(&mut up, MAX_NAME_LENGTH);
        let clan = gs(&mut up, MAX_CLAN_LENGTH);
        let mut country = up.get_int();
        if !(country_code::MINIMUM..=country_code::MAXIMUM).contains(&country) {
            country = country_code::DEFAULT;
        }
        let score = up.get_int();
        let player = up.get_int() & 1 == 0;
        clients.push((cname, clan, country, score, player));
    }

    let not_vanilla = max_players > VANILLA_MAX_CLIENTS || max_clients > VANILLA_MAX_CLIENTS;
    let mut p = Packer::new();
    let put_int = |p: &mut Packer, v: i32| p.add_string(&v.to_string());
    if !not_vanilla {
        token &= 0xff;
    }
    put_int(&mut p, token);
    p.add_string(&version);
    p.add_string(&name);
    p.add_string(&map);
    if not_vanilla {
        put_int(&mut p, 0); // map crc
        put_int(&mut p, 0); // map size
    }
    p.add_string(&game_type);
    put_int(&mut p, flags);
    put_int(&mut p, num_players);
    put_int(&mut p, max_players);
    put_int(&mut p, num_clients);
    put_int(&mut p, max_clients);
    if not_vanilla {
        p.add_string(""); // extra info, reserved
    }
    for (cname, clan, country, score, player) in &clients {
        p.add_string(cname);
        p.add_string(clan);
        put_int(&mut p, *country);
        put_int(&mut p, *score);
        put_int(&mut p, *player as i32);
        if not_vanilla {
            p.add_string(""); // extra info, reserved
        }
    }
    if p.error() || SERVERBROWSE_SIZE + p.size() > renet_net::network::NET_MAX_CONNLESS_PAYLOAD {
        return false;
    }
    if not_vanilla {
        data[..SERVERBROWSE_SIZE].copy_from_slice(&SERVERBROWSE_INFO_EXTENDED);
    }
    data.truncate(SERVERBROWSE_SIZE);
    data.extend_from_slice(p.data());
    true
}
