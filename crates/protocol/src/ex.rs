//! Port of `engine/shared/protocol_ex.{h,cpp}` + `protocol_ex_msgs.h`,
//! `engine/shared/teehistorian_ex.{h,cpp}` + `teehistorian_ex_chunks.h` and
//! `game/mapitems_ex.{h,cpp}` + `mapitems_ex_types.h`: the UUID-identified
//! extension ids and their registration.

use renet_shared::packer::Unpacker;

use crate::message::MsgPacker;
use crate::uuid::{OFFSET_UUID, UUID_INVALID, UUID_UNKNOWN, UuidManager, global_uuid_manager};

/// Declares consecutive ids after `$helper` and the (id, name) registration
/// table, like the `UUID(id, name)` X-macro files.
macro_rules! uuid_list {
    ($table:ident, $helper:expr, $end:ident; $($id:ident = $name:literal,)*) => {
    	uuid_list!(@ids $helper; $($id,)*);
    	pub const $end: i32 = $helper + 1 + uuid_list!(@count $($id)*);
    	/// (id, name) in registration order.
    	pub const $table: &[(i32, &str)] = &[$(($id, $name),)*];
    };
    (@ids $prev:expr; $first:ident, $($rest:ident,)*) => {
    	pub const $first: i32 = $prev + 1;
    	uuid_list!(@ids $first; $($rest,)*);
    };
    (@ids $prev:expr;) => {};
    (@count $($id:ident)*) => { 0 $(+ { let _ = stringify!($id); 1 })* };
}

pub const NETMSG_EX_INVALID: i32 = UUID_INVALID;
pub const NETMSG_EX_UNKNOWN: i32 = UUID_UNKNOWN;
pub const OFFSET_NETMSG_UUID: i32 = OFFSET_UUID;
pub const __NETMSG_UUID_HELPER: i32 = OFFSET_NETMSG_UUID - 1;

uuid_list! { PROTOCOL_EX_MSGS, __NETMSG_UUID_HELPER, OFFSET_TEEHISTORIAN_UUID;
    NETMSG_WHATIS = "what-is@ddnet.tw",
    NETMSG_ITIS = "it-is@ddnet.tw",
    NETMSG_IDONTKNOW = "i-dont-know@ddnet.tw",
    NETMSG_RCONTYPE = "rcon-type@ddnet.tw",
    NETMSG_MAP_DETAILS = "map-details@ddnet.tw",
    NETMSG_CAPABILITIES = "capabilities@ddnet.tw",
    NETMSG_CLIENTVER = "clientver@ddnet.tw",
    NETMSG_PINGEX = "ping@ddnet.tw",
    NETMSG_PONGEX = "pong@ddnet.tw",
    NETMSG_CHECKSUM_REQUEST = "checksum-request@ddnet.tw",
    NETMSG_CHECKSUM_RESPONSE = "checksum-response@ddnet.tw",
    NETMSG_CHECKSUM_ERROR = "checksum-error@ddnet.tw",
    NETMSG_REDIRECT = "redirect@ddnet.org",
    NETMSG_RCON_CMD_GROUP_START = "rcon-cmd-group-start@ddnet.org",
    NETMSG_RCON_CMD_GROUP_END = "rcon-cmd-group-end@ddnet.org",
    NETMSG_MAP_RELOAD = "map-reload@ddnet.org",
    NETMSG_RECONNECT = "reconnect@ddnet.org",
    NETMSG_MAPLIST_ADD = "sv-maplist-add@ddnet.org",
    NETMSG_MAPLIST_GROUP_START = "sv-maplist-start@ddnet.org",
    NETMSG_MAPLIST_GROUP_END = "sv-maplist-end@ddnet.org",
}

pub const __TEEHISTORIAN_UUID_HELPER: i32 = OFFSET_TEEHISTORIAN_UUID - 1;

uuid_list! { TEEHISTORIAN_EX_CHUNKS, __TEEHISTORIAN_UUID_HELPER, OFFSET_GAME_UUID;
    TEEHISTORIAN_TEST = "teehistorian-test@ddnet.tw",
    TEEHISTORIAN_DDNETVER_OLD = "teehistorian-ddnetver-old@ddnet.tw",
    TEEHISTORIAN_DDNETVER = "teehistorian-ddnetver@ddnet.tw",
    TEEHISTORIAN_AUTH_INIT_ROLE = "teehistorian-auth-init-role@ddnet.org",
    TEEHISTORIAN_AUTH_LOGIN_ROLE = "teehistorian-auth-login-role@ddnet.org",
    TEEHISTORIAN_AUTH_LOGOUT = "teehistorian-auth-logout@ddnet.tw",
    TEEHISTORIAN_JOINVER6 = "teehistorian-joinver6@ddnet.tw",
    TEEHISTORIAN_JOINVER7 = "teehistorian-joinver7@ddnet.tw",
    TEEHISTORIAN_PLAYER_SWITCH = "teehistorian-player-swap@ddnet.tw",
    TEEHISTORIAN_SAVE_SUCCESS = "teehistorian-save-success@ddnet.tw",
    TEEHISTORIAN_SAVE_FAILURE = "teehistorian-save-failure@ddnet.tw",
    TEEHISTORIAN_LOAD_SUCCESS = "teehistorian-load-success@ddnet.tw",
    TEEHISTORIAN_LOAD_FAILURE = "teehistorian-load-failure@ddnet.tw",
    TEEHISTORIAN_PLAYER_TEAM = "teehistorian-player-team@ddnet.tw",
    TEEHISTORIAN_TEAM_PRACTICE = "teehistorian-team-practice@ddnet.tw",
    TEEHISTORIAN_PLAYER_READY = "teehistorian-player-ready@ddnet.tw",
    TEEHISTORIAN_PLAYER_REJOIN = "teehistorian-rejoinver6@ddnet.org",
    TEEHISTORIAN_ANTIBOT = "teehistorian-antibot@ddnet.org",
    TEEHISTORIAN_PLAYER_NAME = "teehistorian-player-name@ddnet.org",
    TEEHISTORIAN_PLAYER_FINISH = "teehistorian-player-finish@ddnet.org",
    TEEHISTORIAN_TEAM_FINISH = "teehistorian-team-finish@ddnet.org",
}

pub const __MAPITEMTYPE_UUID_HELPER: i32 = crate::game::OFFSET_MAPITEMTYPE_UUID - 1;

uuid_list! { MAPITEMS_EX_TYPES, __MAPITEMTYPE_UUID_HELPER, END_MAPITEMTYPES_UUID;
    MAPITEMTYPE_TEST = "mapitemtype-test@ddnet.tw",
    MAPITEMTYPE_AUTOMAPPER_CONFIG = "mapitemtype-automapper-config@ddnet.tw",
    MAPITEMTYPE_ENVPOINTS_BEZIER = "mapitemtype-envpoints-bezier@ddnet.tw",
}

pub const UNPACKMESSAGE_ERROR: i32 = 0;
pub const UNPACKMESSAGE_OK: i32 = 1;
pub const UNPACKMESSAGE_ANSWER: i32 = 2;

pub const SERVERCAP_CURVERSION: i32 = 5;
pub const SERVERCAPFLAG_DDNET: i32 = 1 << 0;
pub const SERVERCAPFLAG_CHATTIMEOUTCODE: i32 = 1 << 1;
pub const SERVERCAPFLAG_ANYPLAYERFLAG: i32 = 1 << 2;
pub const SERVERCAPFLAG_PINGEX: i32 = 1 << 3;
pub const SERVERCAPFLAG_ALLOWDUMMY: i32 = 1 << 4;
pub const SERVERCAPFLAG_SYNCWEAPONINPUT: i32 = 1 << 5;

fn register(m: &mut UuidManager, table: &[(i32, &'static str)]) {
    for &(id, name) in table {
        m.register_name(id, name);
    }
}

/// `RegisterUuids` (protocol_ex_msgs.h).
pub fn register_uuids(m: &mut UuidManager) {
    register(m, PROTOCOL_EX_MSGS);
}

/// `RegisterTeehistorianUuids` (teehistorian_ex_chunks.h).
pub fn register_teehistorian_uuids(m: &mut UuidManager) {
    register(m, TEEHISTORIAN_EX_CHUNKS);
}

/// `RegisterMapItemTypeUuids` (mapitems_ex_types.h).
pub fn register_map_item_type_uuids(m: &mut UuidManager) {
    register(m, MAPITEMS_EX_TYPES);
}

/// `RegisterGameUuids` (generated from network.py; includes the map item types).
pub fn register_game_uuids(m: &mut UuidManager) {
    register(m, crate::game::GAME_UUIDS);
    register_map_item_type_uuids(m);
}

/// Result of [`unpack_message_id`] (`UNPACKMESSAGE_*` plus the out-parameters).
#[derive(Clone, Debug)]
pub enum UnpackMessageId {
    /// `UNPACKMESSAGE_ERROR`
    Error,
    /// `UNPACKMESSAGE_OK`: `id` is the message id (a `NETMSG_*`/`NETMSGTYPE_*`
    /// below [`OFFSET_UUID`], or a UUID id), `sys` whether it is a system message.
    Ok { id: i32, sys: bool },
    /// `UNPACKMESSAGE_ANSWER`: a `NETMSG_WHATIS` that must be answered with `packer`.
    Answer {
        id: i32,
        sys: bool,
        packer: MsgPacker,
    },
}

impl UnpackMessageId {
    /// The C++ return value.
    pub fn code(&self) -> i32 {
        match self {
            UnpackMessageId::Error => UNPACKMESSAGE_ERROR,
            UnpackMessageId::Ok { .. } => UNPACKMESSAGE_OK,
            UnpackMessageId::Answer { .. } => UNPACKMESSAGE_ANSWER,
        }
    }
}

/// `UnpackMessageId` with the global UUID manager.
///
/// The C++ logs `NETMSG_IDONTKNOW`/`NETMSG_ITIS` contents when `debug` is set;
/// those reads only feed the log line, which is not ported (see notes).
pub fn unpack_message_id(u: &mut Unpacker) -> UnpackMessageId {
    let msg_id = u.get_int();
    if u.error() {
        return UnpackMessageId::Error;
    }

    let mut id = msg_id >> 1;
    let sys = msg_id & 1 != 0;

    if !(0..OFFSET_UUID).contains(&id) {
        return UnpackMessageId::Error;
    }

    if id != 0 {
        // NETMSG_EX, NETMSGTYPE_EX
        return UnpackMessageId::Ok { id, sys };
    }

    let manager = global_uuid_manager();
    id = manager.unpack_uuid(u).0;

    if id == UUID_INVALID || id == UUID_UNKNOWN {
        return UnpackMessageId::Error;
    }

    if sys && id == NETMSG_WHATIS {
        let (id2, uuid2) = manager.unpack_uuid(u);
        if let Some(uuid2) = uuid2 {
            let packer = if id2 == UUID_UNKNOWN {
                let mut p = MsgPacker::new(NETMSG_IDONTKNOW, true, false);
                p.add_raw(&uuid2.0);
                p
            } else {
                let mut p = MsgPacker::new(NETMSG_ITIS, true, false);
                p.add_raw(&uuid2.0);
                p.add_string_ex(manager.get_name(id2).as_bytes(), 0, true);
                p
            };
            return UnpackMessageId::Answer { id, sys, packer };
        }
    }
    UnpackMessageId::Ok { id, sys }
}

/// Every constant of this module except the per-UUID ids (those are in
/// [`PROTOCOL_EX_MSGS`], [`TEEHISTORIAN_EX_CHUNKS`] and [`MAPITEMS_EX_TYPES`])
/// with its value (used by the parity tests).
#[doc(hidden)]
pub const CONSTANTS: &[(&str, i32)] = &[
    ("NETMSG_EX_INVALID", NETMSG_EX_INVALID),
    ("NETMSG_EX_UNKNOWN", NETMSG_EX_UNKNOWN),
    ("OFFSET_NETMSG_UUID", OFFSET_NETMSG_UUID),
    ("__NETMSG_UUID_HELPER", __NETMSG_UUID_HELPER),
    ("OFFSET_TEEHISTORIAN_UUID", OFFSET_TEEHISTORIAN_UUID),
    ("__TEEHISTORIAN_UUID_HELPER", __TEEHISTORIAN_UUID_HELPER),
    ("OFFSET_GAME_UUID", OFFSET_GAME_UUID),
    ("__MAPITEMTYPE_UUID_HELPER", __MAPITEMTYPE_UUID_HELPER),
    ("END_MAPITEMTYPES_UUID", END_MAPITEMTYPES_UUID),
    ("UNPACKMESSAGE_ERROR", UNPACKMESSAGE_ERROR),
    ("UNPACKMESSAGE_OK", UNPACKMESSAGE_OK),
    ("UNPACKMESSAGE_ANSWER", UNPACKMESSAGE_ANSWER),
    ("SERVERCAP_CURVERSION", SERVERCAP_CURVERSION),
    ("SERVERCAPFLAG_DDNET", SERVERCAPFLAG_DDNET),
    (
        "SERVERCAPFLAG_CHATTIMEOUTCODE",
        SERVERCAPFLAG_CHATTIMEOUTCODE,
    ),
    ("SERVERCAPFLAG_ANYPLAYERFLAG", SERVERCAPFLAG_ANYPLAYERFLAG),
    ("SERVERCAPFLAG_PINGEX", SERVERCAPFLAG_PINGEX),
    ("SERVERCAPFLAG_ALLOWDUMMY", SERVERCAPFLAG_ALLOWDUMMY),
    (
        "SERVERCAPFLAG_SYNCWEAPONINPUT",
        SERVERCAPFLAG_SYNCWEAPONINPUT,
    ),
];
