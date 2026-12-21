//! `engine/client/sixup_translate_system.cpp` (`CClient::TranslateSysMsg`)
//! and the 0.6 → 0.7 parts of `RepackMsg` / `PlayerFlags_SixToSeven`
//! (`engine/shared/protocolglue.cpp`) the client sends with.

use renet_console::cstr::copy_trunc_str;
use renet_engine::serverinfo::ServerInfo;
use renet_engine::strutil::clean_whitespaces;
use renet_net::addr::{NetAddr, net_addr_str};
use renet_protocol::ex::{NETMSG_RCON_CMD_GROUP_END, NETMSG_WHATIS};
use renet_protocol::message::MsgPacker;
use renet_protocol::uuid::{OFFSET_UUID, global_uuid_manager};
use renet_protocol::{system as sys6, system7 as sys7};
use renet_shared::packer::{Packer, SANITIZE_CC, SKIP_START_WHITESPACES, Unpacker};

/// `NETADDR_MAXSTRSIZE`.
pub const NETADDR_MAXSTRSIZE: usize = 1 + (8 * 4 + 7) + 1 + 1 + 5 + 1;

/// The fields of `CTranslationContext` the engine client uses (the rest
/// belongs to the game client's snapshot translation).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TranslationContext {
    pub map_download_total_size: i32,
    pub map_download_chunk_size: i32,
    pub map_download_chunks_per_request: i32,
}

/// `PlayerFlags_SixToSeven`.
pub fn player_flags_six_to_seven(flags: i32) -> i32 {
    use renet_protocol::{game, game7};
    let mut seven = 0;
    if flags & game::PLAYERFLAG_CHATTING != 0 {
        seven |= game7::PLAYERFLAG_CHATTING;
    }
    if flags & game::PLAYERFLAG_SCOREBOARD != 0 {
        seven |= game7::PLAYERFLAG_SCOREBOARD;
    }
    if flags & game::PLAYERFLAG_AIM != 0 {
        seven |= game7::PLAYERFLAG_AIM;
    }
    seven
}

/// The result of `TranslateSysMsg`: its return value (0 = translated into
/// the packer, -1 = not translated) and `*pIsExMsg`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Translated {
    pub result: i32,
    pub is_ex_msg: bool,
}

/// `CClient::TranslateSysMsg`: turns a 0.7 system message id (and for some
/// messages its payload, written to `packer`) into the 0.6 one. `msg_id` is
/// set to -1 for messages that are only handled here.
pub fn translate_sys_msg(
    msg_id: &mut i32,
    system: bool,
    unpacker: &mut Unpacker<'_>,
    packer: &mut Packer,
    packet_address: &NetAddr,
    ctx: &mut TranslationContext,
    current_server_info: &mut ServerInfo,
) -> Translated {
    let done = |result, is_ex_msg| Translated { result, is_ex_msg };
    if !system {
        return done(-1, false);
    }

    // ddnet ex
    if *msg_id > NETMSG_WHATIS && *msg_id < NETMSG_RCON_CMD_GROUP_END {
        return done(0, true);
    }

    packer.reset();

    if *msg_id == sys7::NETMSG_MAP_CHANGE {
        *msg_id = sys6::NETMSG_MAP_CHANGE;
        let map_name = unpacker.get_string_ex(SANITIZE_CC | SKIP_START_WHITESPACES);
        let map_crc = unpacker.get_int();
        let size = unpacker.get_int();
        ctx.map_download_chunks_per_request = unpacker.get_int();
        let chunk_size = unpacker.get_int();
        packer.add_string_ex(map_name.as_bytes(), 0, true);
        packer.add_int(map_crc);
        packer.add_int(size);
        ctx.map_download_total_size = size;
        ctx.map_download_chunk_size = chunk_size;
        return done(0, false);
    } else if *msg_id == sys7::NETMSG_SERVERINFO {
        // side effect only: this is a 0.7 only message and not handled in 0.6 code
        *msg_id = -1;
        let info = current_server_info;
        info.address = copy_trunc_str(&net_addr_str(packet_address, true), NETADDR_MAXSTRSIZE);
        let gs = |u: &mut Unpacker<'_>| u.get_string_ex(SANITIZE_CC | SKIP_START_WHITESPACES);
        info.version = copy_trunc_str(&gs(unpacker), 32);
        info.name = copy_trunc_str(&gs(unpacker), 64);
        info.name = clean_whitespaces(&info.name);
        gs(unpacker); // Hostname
        gs(unpacker); // Map, determined based on filename
        info.game_type = copy_trunc_str(&gs(unpacker), 16);
        let flags = unpacker.get_int();
        if flags & sys6::SERVER_FLAG_PASSWORD != 0 {
            info.flags |= sys6::SERVER_FLAG_PASSWORD;
        }
        unpacker.get_int(); // Server level
        info.num_players = unpacker.get_int();
        info.max_players = unpacker.get_int();
        info.num_clients = unpacker.get_int();
        info.max_clients = unpacker.get_int();
        return done(0, false);
    } else if *msg_id == sys7::NETMSG_RCON_AUTH_ON {
        *msg_id = sys6::NETMSG_RCON_AUTH_STATUS;
        packer.add_int(1); // authed
        packer.add_int(1); // cmdlist
        return done(0, false);
    } else if *msg_id == sys7::NETMSG_RCON_AUTH_OFF {
        *msg_id = sys6::NETMSG_RCON_AUTH_STATUS;
        packer.add_int(0); // authed
        packer.add_int(0); // cmdlist
        return done(0, false);
    } else if *msg_id == sys7::NETMSG_MAP_DATA {
        // not binary compatible but translation happens on unpack
        *msg_id = sys6::NETMSG_MAP_DATA;
    } else if *msg_id >= sys7::NETMSG_CON_READY && *msg_id <= sys7::NETMSG_INPUTTIMING {
        *msg_id -= 1;
    } else if *msg_id == sys7::NETMSG_RCON_LINE {
        *msg_id = sys6::NETMSG_RCON_LINE;
    } else if *msg_id == sys7::NETMSG_RCON_CMD_ADD {
        *msg_id = sys6::NETMSG_RCON_CMD_ADD;
    } else if *msg_id == sys7::NETMSG_RCON_CMD_REM {
        *msg_id = sys6::NETMSG_RCON_CMD_REM;
    } else if *msg_id == sys7::NETMSG_PING_REPLY {
        *msg_id = sys6::NETMSG_PING_REPLY;
    } else if *msg_id == sys7::NETMSG_MAPLIST_ENTRY_ADD || *msg_id == sys7::NETMSG_MAPLIST_ENTRY_REM
    {
        // This is just a nice to have so silently dropping that is fine
        return done(-1, false);
    } else if *msg_id >= sys6::NETMSG_INFO && *msg_id <= sys6::NETMSG_MAP_DATA {
        return done(-1, false); // same in 0.6 and 0.7
    } else if *msg_id < OFFSET_UUID {
        log::debug_msg("sixup", &format!("drop unknown sys msg={}", *msg_id));
        return done(-1, false);
    }

    done(-1, false)
}

/// `RepackMsg`: the bytes of `msg` as they go on the wire, translated to
/// 0.7 ids for `sixup` connections. `None` where the C++ returns false
/// (message not sendable over 0.7).
pub fn repack_msg(msg: &MsgPacker, sixup: bool) -> Option<Packer> {
    let mut msg_id = msg.msg_id;
    let mut packer = Packer::new();

    if sixup && !msg.no_translate {
        if msg.system {
            if msg_id >= OFFSET_UUID
                || msg_id == sys6::NETMSG_INFO
                || msg_id == sys6::NETMSG_REQUEST_MAP_DATA
            {
            } else if msg_id == sys6::NETMSG_READY {
                msg_id = sys7::NETMSG_READY;
            } else if msg_id == sys6::NETMSG_RCON_CMD {
                msg_id = sys7::NETMSG_RCON_CMD;
            } else if msg_id == sys6::NETMSG_ENTERGAME {
                msg_id = sys7::NETMSG_ENTERGAME;
            } else if msg_id == sys6::NETMSG_INPUT {
                msg_id = sys7::NETMSG_INPUT;
            } else if msg_id == sys6::NETMSG_RCON_AUTH {
                msg_id = sys7::NETMSG_RCON_AUTH;
            } else if msg_id == sys6::NETMSG_PING {
                msg_id = sys7::NETMSG_PING;
            } else {
                log::error("net", &format!("0.7 DROP send sys {msg_id}"));
                return None;
            }
        } else {
            if (0..OFFSET_UUID).contains(&msg_id) {
                msg_id = renet_protocol::glue::msg_six_to_seven(msg_id);
            }
            if msg_id < 0 {
                return None;
            }
        }
    }

    if msg.msg_id < OFFSET_UUID {
        packer.add_int((msg_id << 1) | i32::from(msg.system));
    } else {
        packer.add_int(i32::from(msg.system)); // NETMSG_EX, NETMSGTYPE_EX
        global_uuid_manager().pack_uuid(msg.msg_id, &mut packer);
    }
    packer.add_raw(msg.data());
    Some(packer)
}

use crate::logger as log;
