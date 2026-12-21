//! Port of `engine/shared/protocol.h`: system message ids and engine constants.

/*
    Connection diagram - How the initialization works.

    Client -> INFO -> Server
        Contains version info, name, and some other info.

    Client <- MAP <- Server
        Contains current map.

    Client -> READY -> Server
        The client has loaded the map and is ready to go,
        but the mod needs to send it's information as well.
        modc_connected is called on the client and
        mods_connected is called on the server.
        The client should call client_entergame when the
        mod has done it's initialization.

    Client -> ENTERGAME -> Server
        Tells the server to start sending snapshots.
        client_entergame and server_client_enter is called.
*/

pub const NETMSG_EX: i32 = 0;
/// The first thing sent by the client; contains the version info for the client.
pub const NETMSG_INFO: i32 = 1;
// sent by server
/// Sent when client should switch map.
pub const NETMSG_MAP_CHANGE: i32 = 2;
/// Map transfer, contains a chunk of the map file.
pub const NETMSG_MAP_DATA: i32 = 3;
/// Connection is ready, client should send start info.
pub const NETMSG_CON_READY: i32 = 4;
/// Normal snapshot, multiple parts.
pub const NETMSG_SNAP: i32 = 5;
/// Empty snapshot.
pub const NETMSG_SNAPEMPTY: i32 = 6;
pub const NETMSG_SNAPSINGLE: i32 = 7;
pub const NETMSG_SNAPSMALL: i32 = 8;
/// Reports how off the input was.
pub const NETMSG_INPUTTIMING: i32 = 9;
/// Result of the authentication.
pub const NETMSG_RCON_AUTH_STATUS: i32 = 10;
/// Line that should be printed to the remote console.
pub const NETMSG_RCON_LINE: i32 = 11;
pub const NETMSG_UNUSED1: i32 = 12;
pub const NETMSG_UNUSED2: i32 = 13;
// sent by client
pub const NETMSG_READY: i32 = 14;
pub const NETMSG_ENTERGAME: i32 = 15;
/// Contains the inputdata from the client.
pub const NETMSG_INPUT: i32 = 16;
pub const NETMSG_RCON_CMD: i32 = 17;
pub const NETMSG_RCON_AUTH: i32 = 18;
pub const NETMSG_REQUEST_MAP_DATA: i32 = 19;
pub const NETMSG_UNUSED3: i32 = 20;
pub const NETMSG_UNUSED4: i32 = 21;
// sent by both
pub const NETMSG_PING: i32 = 22;
pub const NETMSG_PING_REPLY: i32 = 23;
pub const NETMSG_UNUSED5: i32 = 24;
// sent by server (todo: move it up)
pub const NETMSG_RCON_CMD_ADD: i32 = 25;
pub const NETMSG_RCON_CMD_REM: i32 = 26;
pub const NUM_NETMSGS: i32 = 27;

pub const SERVER_TICK_SPEED: i32 = 50;
pub const SERVER_FLAG_PASSWORD: i32 = 1 << 0;
pub const SERVER_FLAG_TIMESCORE: i32 = 1 << 1;
pub const SERVERINFO_LEVEL_MIN: i32 = 0;
pub const SERVERINFO_LEVEL_MAX: i32 = 2;

pub const MAX_SERVER_ADDRESSES: i32 = 16;
pub const SERVERINFO_MAX_CLIENTS: i32 = 128;
pub const MAX_CLIENTS: i32 = 128;
pub const VANILLA_MAX_CLIENTS: i32 = 16;
pub const SERVER_MAX_CLIENTS: i32 = 128;
pub const LEGACY_MAX_CLIENTS: i32 = 64;
pub const MAX_CHECKPOINTS: i32 = 25;
pub const MIN_TICK: i32 = 0;
pub const MAX_TICK: i32 = 0x6FFFFFFF;

/// The minimum size of inputs (in `int32_t`s) accepted by the server.
///
/// Currently `10` because this has always been the minimum size of
/// `CNetObj_PlayerInput` in all supported protocols.
pub const MIN_INPUT_SIZE: i32 = 10;
/// The maximum size of inputs (in `int32_t`s) accepted by the server.
pub const MAX_INPUT_SIZE: i32 = 128;
pub const MAX_SNAPSHOT_PACKSIZE: i32 = 900;

pub const MAX_NAME_LENGTH: i32 = 16;
pub const MAX_CLAN_LENGTH: i32 = 12;
pub const MAX_SKIN_LENGTH: i32 = 24;
pub const MAX_CHAT_LENGTH: i32 = 256;

// message packing
/// Guaranteed to be delivered, resent on packet loss.
pub const MSGFLAG_VITAL: i32 = 1 << 0;
/// Makes the message be sent immediately. Without this flag the message will be
/// delayed until the next flush.
pub const MSGFLAG_FLUSH: i32 = 1 << 1;
/// Don't write message to demo recorders. Server-side only.
pub const MSGFLAG_NORECORD: i32 = 1 << 2;
/// Write message to demo recorders. Client-side only.
pub const MSGFLAG_RECORD: i32 = 1 << 3;
/// Don't send the message to client/server (useful with [`MSGFLAG_RECORD`]).
pub const MSGFLAG_NOSEND: i32 = 1 << 4;
/// For 0.7 player mapping fake disconnect/connects.
pub const MSGFLAG_NOTRANSLATE: i32 = 1 << 5;

pub const VERSION_NONE: i32 = -1;
pub const VERSION_VANILLA: i32 = 0;
pub const VERSION_DDRACE: i32 = 1;
pub const VERSION_DDNET_OLD: i32 = 2;
pub const VERSION_DDNET_WHISPER: i32 = 217;
pub const VERSION_DDNET_ANTIPING_PROJECTILE: i32 = 604;
pub const VERSION_DDNET_UPDATER_FIXED: i32 = 707;
pub const VERSION_DDNET_GAMETICK: i32 = 10042;
pub const VERSION_DDNET_EARLY_VERSION: i32 = 13020;
pub const VERSION_DDNET_MSG_LEGACY: i32 = 15040;
pub const VERSION_DDNET_INDEPENDENT_SPECTATORS_TEAM: i32 = 16000;
pub const VERSION_DDNET_WEAPON_SHIELDS: i32 = 16010;
pub const VERSION_DDNET_NEW_HUD: i32 = 16020;
pub const VERSION_DDNET_MULTI_LASER: i32 = 16040;
pub const VERSION_DDNET_ENTITY_NETOBJS: i32 = 16200;
pub const VERSION_DDNET_REDIRECT: i32 = 17020;
pub const VERSION_DDNET_PLAYERFLAG_SPEC_CAM: i32 = 18090;
pub const VERSION_DDNET_RECONNECT: i32 = 18090;
pub const VERSION_DDNET_128_PLAYERS: i32 = 19000;
pub const VERSION_DDNET_PREINPUT: i32 = 19040;
pub const VERSION_DDNET_SAVE_CODE: i32 = 19060;
pub const VERSION_DDNET_IMPORTANT_ALERT: i32 = 19060;
pub const VERSION_DDNET_MAP_BESTTIME: i32 = 19070;
pub const VERSION_DDNET_128_TEAMS: i32 = 20000;
pub const VERSION_DDNET_PICKUP_FREEZE: i32 = 20010;
pub const VERSION_DDNET_IMPORTANT_ALERT_DUMMY_FIXED: i32 = 20030;

/// Country codes in ISO 3166-1 numeric (`namespace CountryCode`).
pub mod country_code {
    pub const DEFAULT: i32 = -1;
    pub const MINIMUM: i32 = -1;
    pub const MAXIMUM: i32 = 999;
}

/// `namespace TuneZone`.
pub mod tune_zone {
    pub const OVERRIDE_NONE: i32 = -1;
    pub const NUM: i32 = 256;
}

/// `namespace FinishTime`.
pub mod finish_time {
    pub const NOT_FINISHED_TIMESCORE: i32 = -9999;
    pub const NOT_FINISHED_MILLIS: i32 = -1;
    pub const UNSET: i32 = -2;
}

/// Every constant of this module with its value (used by the parity tests).
#[doc(hidden)]
pub const CONSTANTS: &[(&str, i32)] = &[
    ("NETMSG_EX", NETMSG_EX),
    ("NETMSG_INFO", NETMSG_INFO),
    ("NETMSG_MAP_CHANGE", NETMSG_MAP_CHANGE),
    ("NETMSG_MAP_DATA", NETMSG_MAP_DATA),
    ("NETMSG_CON_READY", NETMSG_CON_READY),
    ("NETMSG_SNAP", NETMSG_SNAP),
    ("NETMSG_SNAPEMPTY", NETMSG_SNAPEMPTY),
    ("NETMSG_SNAPSINGLE", NETMSG_SNAPSINGLE),
    ("NETMSG_SNAPSMALL", NETMSG_SNAPSMALL),
    ("NETMSG_INPUTTIMING", NETMSG_INPUTTIMING),
    ("NETMSG_RCON_AUTH_STATUS", NETMSG_RCON_AUTH_STATUS),
    ("NETMSG_RCON_LINE", NETMSG_RCON_LINE),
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
    ("NETMSG_RCON_CMD_ADD", NETMSG_RCON_CMD_ADD),
    ("NETMSG_RCON_CMD_REM", NETMSG_RCON_CMD_REM),
    ("NUM_NETMSGS", NUM_NETMSGS),
    ("SERVER_TICK_SPEED", SERVER_TICK_SPEED),
    ("SERVER_FLAG_PASSWORD", SERVER_FLAG_PASSWORD),
    ("SERVER_FLAG_TIMESCORE", SERVER_FLAG_TIMESCORE),
    ("SERVERINFO_LEVEL_MIN", SERVERINFO_LEVEL_MIN),
    ("SERVERINFO_LEVEL_MAX", SERVERINFO_LEVEL_MAX),
    ("MAX_SERVER_ADDRESSES", MAX_SERVER_ADDRESSES),
    ("SERVERINFO_MAX_CLIENTS", SERVERINFO_MAX_CLIENTS),
    ("MAX_CLIENTS", MAX_CLIENTS),
    ("VANILLA_MAX_CLIENTS", VANILLA_MAX_CLIENTS),
    ("SERVER_MAX_CLIENTS", SERVER_MAX_CLIENTS),
    ("LEGACY_MAX_CLIENTS", LEGACY_MAX_CLIENTS),
    ("MAX_CHECKPOINTS", MAX_CHECKPOINTS),
    ("MIN_TICK", MIN_TICK),
    ("MAX_TICK", MAX_TICK),
    ("MIN_INPUT_SIZE", MIN_INPUT_SIZE),
    ("MAX_INPUT_SIZE", MAX_INPUT_SIZE),
    ("MAX_SNAPSHOT_PACKSIZE", MAX_SNAPSHOT_PACKSIZE),
    ("MAX_NAME_LENGTH", MAX_NAME_LENGTH),
    ("MAX_CLAN_LENGTH", MAX_CLAN_LENGTH),
    ("MAX_SKIN_LENGTH", MAX_SKIN_LENGTH),
    ("MAX_CHAT_LENGTH", MAX_CHAT_LENGTH),
    ("MSGFLAG_VITAL", MSGFLAG_VITAL),
    ("MSGFLAG_FLUSH", MSGFLAG_FLUSH),
    ("MSGFLAG_NORECORD", MSGFLAG_NORECORD),
    ("MSGFLAG_RECORD", MSGFLAG_RECORD),
    ("MSGFLAG_NOSEND", MSGFLAG_NOSEND),
    ("MSGFLAG_NOTRANSLATE", MSGFLAG_NOTRANSLATE),
    ("VERSION_NONE", VERSION_NONE),
    ("VERSION_VANILLA", VERSION_VANILLA),
    ("VERSION_DDRACE", VERSION_DDRACE),
    ("VERSION_DDNET_OLD", VERSION_DDNET_OLD),
    ("VERSION_DDNET_WHISPER", VERSION_DDNET_WHISPER),
    (
        "VERSION_DDNET_ANTIPING_PROJECTILE",
        VERSION_DDNET_ANTIPING_PROJECTILE,
    ),
    ("VERSION_DDNET_UPDATER_FIXED", VERSION_DDNET_UPDATER_FIXED),
    ("VERSION_DDNET_GAMETICK", VERSION_DDNET_GAMETICK),
    ("VERSION_DDNET_EARLY_VERSION", VERSION_DDNET_EARLY_VERSION),
    ("VERSION_DDNET_MSG_LEGACY", VERSION_DDNET_MSG_LEGACY),
    (
        "VERSION_DDNET_INDEPENDENT_SPECTATORS_TEAM",
        VERSION_DDNET_INDEPENDENT_SPECTATORS_TEAM,
    ),
    ("VERSION_DDNET_WEAPON_SHIELDS", VERSION_DDNET_WEAPON_SHIELDS),
    ("VERSION_DDNET_NEW_HUD", VERSION_DDNET_NEW_HUD),
    ("VERSION_DDNET_MULTI_LASER", VERSION_DDNET_MULTI_LASER),
    ("VERSION_DDNET_ENTITY_NETOBJS", VERSION_DDNET_ENTITY_NETOBJS),
    ("VERSION_DDNET_REDIRECT", VERSION_DDNET_REDIRECT),
    (
        "VERSION_DDNET_PLAYERFLAG_SPEC_CAM",
        VERSION_DDNET_PLAYERFLAG_SPEC_CAM,
    ),
    ("VERSION_DDNET_RECONNECT", VERSION_DDNET_RECONNECT),
    ("VERSION_DDNET_128_PLAYERS", VERSION_DDNET_128_PLAYERS),
    ("VERSION_DDNET_PREINPUT", VERSION_DDNET_PREINPUT),
    ("VERSION_DDNET_SAVE_CODE", VERSION_DDNET_SAVE_CODE),
    (
        "VERSION_DDNET_IMPORTANT_ALERT",
        VERSION_DDNET_IMPORTANT_ALERT,
    ),
    ("VERSION_DDNET_MAP_BESTTIME", VERSION_DDNET_MAP_BESTTIME),
    ("VERSION_DDNET_128_TEAMS", VERSION_DDNET_128_TEAMS),
    ("VERSION_DDNET_PICKUP_FREEZE", VERSION_DDNET_PICKUP_FREEZE),
    (
        "VERSION_DDNET_IMPORTANT_ALERT_DUMMY_FIXED",
        VERSION_DDNET_IMPORTANT_ALERT_DUMMY_FIXED,
    ),
    ("CountryCode::DEFAULT", country_code::DEFAULT),
    ("CountryCode::MINIMUM", country_code::MINIMUM),
    ("CountryCode::MAXIMUM", country_code::MAXIMUM),
    ("TuneZone::OVERRIDE_NONE", tune_zone::OVERRIDE_NONE),
    ("TuneZone::NUM", tune_zone::NUM),
    (
        "FinishTime::NOT_FINISHED_TIMESCORE",
        finish_time::NOT_FINISHED_TIMESCORE,
    ),
    (
        "FinishTime::NOT_FINISHED_MILLIS",
        finish_time::NOT_FINISHED_MILLIS,
    ),
    ("FinishTime::UNSET", finish_time::UNSET),
];
