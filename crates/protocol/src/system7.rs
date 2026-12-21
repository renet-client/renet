//! Port of `engine/shared/protocol7.h` (`namespace protocol7`): 0.7 system
//! message ids, control messages and string limits.

/// `UTF8_BYTE_LENGTH` from `base/types.h`.
const UTF8_BYTE_LENGTH: i32 = 4;

pub const NETMSG_NULL: i32 = 0;
/// The first thing sent by the client; contains the version info for the client.
pub const NETMSG_INFO: i32 = 1;
// sent by server
/// Sent when client should switch map.
pub const NETMSG_MAP_CHANGE: i32 = 2;
/// Map transfer, contains a chunk of the map file.
pub const NETMSG_MAP_DATA: i32 = 3;
pub const NETMSG_SERVERINFO: i32 = 4;
/// Connection is ready, client should send start info.
pub const NETMSG_CON_READY: i32 = 5;
/// Normal snapshot, multiple parts.
pub const NETMSG_SNAP: i32 = 6;
/// Empty snapshot.
pub const NETMSG_SNAPEMPTY: i32 = 7;
pub const NETMSG_SNAPSINGLE: i32 = 8;
pub const NETMSG_SNAPSMALL: i32 = 9;
/// Reports how off the input was.
pub const NETMSG_INPUTTIMING: i32 = 10;
/// Rcon authentication enabled.
pub const NETMSG_RCON_AUTH_ON: i32 = 11;
/// Rcon authentication disabled.
pub const NETMSG_RCON_AUTH_OFF: i32 = 12;
/// Line that should be printed to the remote console.
pub const NETMSG_RCON_LINE: i32 = 13;
pub const NETMSG_RCON_CMD_ADD: i32 = 14;
pub const NETMSG_RCON_CMD_REM: i32 = 15;
pub const NETMSG_UNUSED1: i32 = 16;
pub const NETMSG_UNUSED2: i32 = 17;
// sent by client
pub const NETMSG_READY: i32 = 18;
pub const NETMSG_ENTERGAME: i32 = 19;
/// Contains the inputdata from the client.
pub const NETMSG_INPUT: i32 = 20;
pub const NETMSG_RCON_CMD: i32 = 21;
pub const NETMSG_RCON_AUTH: i32 = 22;
pub const NETMSG_REQUEST_MAP_DATA: i32 = 23;
pub const NETMSG_UNUSED3: i32 = 24;
pub const NETMSG_UNUSED4: i32 = 25;
// sent by both
pub const NETMSG_PING: i32 = 26;
pub const NETMSG_PING_REPLY: i32 = 27;
pub const NETMSG_UNUSED5: i32 = 28;
/// todo 0.8: move up
pub const NETMSG_MAPLIST_ENTRY_ADD: i32 = 29;
pub const NETMSG_MAPLIST_ENTRY_REM: i32 = 30;

pub const NET_CTRLMSG_KEEPALIVE: i32 = 0;
pub const NET_CTRLMSG_CONNECT: i32 = 1;
pub const NET_CTRLMSG_ACCEPT: i32 = 2;
pub const NET_CTRLMSG_UNUSED: i32 = 3;
pub const NET_CTRLMSG_CLOSE: i32 = 4;
pub const NET_CTRLMSG_TOKEN: i32 = 5;

pub const MAX_NAME_LENGTH: i32 = 16;
pub const MAX_NAME_ARRAY_SIZE: i32 = MAX_NAME_LENGTH * UTF8_BYTE_LENGTH + 1;
pub const MAX_CLAN_LENGTH: i32 = 12;
pub const MAX_CLAN_ARRAY_SIZE: i32 = MAX_CLAN_LENGTH * UTF8_BYTE_LENGTH + 1;
pub const MAX_SKIN_LENGTH: i32 = 24;
pub const MAX_SKIN_ARRAY_SIZE: i32 = MAX_SKIN_LENGTH * UTF8_BYTE_LENGTH + 1;

/// `protocol7::FinishTime`.
pub mod finish_time {
    pub const NOT_FINISHED: i32 = -1;
}

/// Every constant of this module with its value (used by the parity tests).
#[doc(hidden)]
pub const CONSTANTS: &[(&str, i32)] = &[
    ("NETMSG_NULL", NETMSG_NULL),
    ("NETMSG_INFO", NETMSG_INFO),
    ("NETMSG_MAP_CHANGE", NETMSG_MAP_CHANGE),
    ("NETMSG_MAP_DATA", NETMSG_MAP_DATA),
    ("NETMSG_SERVERINFO", NETMSG_SERVERINFO),
    ("NETMSG_CON_READY", NETMSG_CON_READY),
    ("NETMSG_SNAP", NETMSG_SNAP),
    ("NETMSG_SNAPEMPTY", NETMSG_SNAPEMPTY),
    ("NETMSG_SNAPSINGLE", NETMSG_SNAPSINGLE),
    ("NETMSG_SNAPSMALL", NETMSG_SNAPSMALL),
    ("NETMSG_INPUTTIMING", NETMSG_INPUTTIMING),
    ("NETMSG_RCON_AUTH_ON", NETMSG_RCON_AUTH_ON),
    ("NETMSG_RCON_AUTH_OFF", NETMSG_RCON_AUTH_OFF),
    ("NETMSG_RCON_LINE", NETMSG_RCON_LINE),
    ("NETMSG_RCON_CMD_ADD", NETMSG_RCON_CMD_ADD),
    ("NETMSG_RCON_CMD_REM", NETMSG_RCON_CMD_REM),
    ("NETMSG_UNUSED1", NETMSG_UNUSED1),
    ("NETMSG_UNUSED2", NETMSG_UNUSED2),
    ("NETMSG_READY", NETMSG_READY),
    ("NETMSG_ENTERGAME", NETMSG_ENTERGAME),
    ("NETMSG_INPUT", NETMSG_INPUT),
    ("NETMSG_RCON_CMD", NETMSG_RCON_CMD),
    ("NETMSG_RCON_AUTH", NETMSG_RCON_AUTH),
    ("NETMSG_REQUEST_MAP_DATA", NETMSG_REQUEST_MAP_DATA),
    ("NETMSG_UNUSED3", NETMSG_UNUSED3),
    ("NETMSG_UNUSED4", NETMSG_UNUSED4),
    ("NETMSG_PING", NETMSG_PING),
    ("NETMSG_PING_REPLY", NETMSG_PING_REPLY),
    ("NETMSG_UNUSED5", NETMSG_UNUSED5),
    ("NETMSG_MAPLIST_ENTRY_ADD", NETMSG_MAPLIST_ENTRY_ADD),
    ("NETMSG_MAPLIST_ENTRY_REM", NETMSG_MAPLIST_ENTRY_REM),
    ("NET_CTRLMSG_KEEPALIVE", NET_CTRLMSG_KEEPALIVE),
    ("NET_CTRLMSG_CONNECT", NET_CTRLMSG_CONNECT),
    ("NET_CTRLMSG_ACCEPT", NET_CTRLMSG_ACCEPT),
    ("NET_CTRLMSG_UNUSED", NET_CTRLMSG_UNUSED),
    ("NET_CTRLMSG_CLOSE", NET_CTRLMSG_CLOSE),
    ("NET_CTRLMSG_TOKEN", NET_CTRLMSG_TOKEN),
    ("MAX_NAME_LENGTH", MAX_NAME_LENGTH),
    ("MAX_NAME_ARRAY_SIZE", MAX_NAME_ARRAY_SIZE),
    ("MAX_CLAN_LENGTH", MAX_CLAN_LENGTH),
    ("MAX_CLAN_ARRAY_SIZE", MAX_CLAN_ARRAY_SIZE),
    ("MAX_SKIN_LENGTH", MAX_SKIN_LENGTH),
    ("MAX_SKIN_ARRAY_SIZE", MAX_SKIN_ARRAY_SIZE),
    ("FinishTime::NOT_FINISHED", finish_time::NOT_FINISHED),
];
