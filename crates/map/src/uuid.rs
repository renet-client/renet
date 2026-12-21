//! The parts of `engine/shared/uuid_manager.{h,cpp}` the datafile reader needs
//! to translate extended (UUID) item types, plus the global registry built by
//! `global_uuid_manager.cpp`.
//!
//! Follow-up: the protocol crate needs the same manager for extended net
//! messages; once it has one this module should be replaced by it.

use md5::{Digest, Md5};
use std::sync::LazyLock;

/// `UUID_INVALID`.
pub const UUID_INVALID: i32 = -2;
/// `UUID_UNKNOWN`.
pub const UUID_UNKNOWN: i32 = -1;
/// `UUID_INT_SIZE`.
pub const UUID_INT_SIZE: usize = 4;
/// `OFFSET_UUID`.
pub const OFFSET_UUID: i32 = 1 << 16;

/// `CUuid`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Uuid(pub [u8; 16]);

/// `UUID_ZEROED`.
pub const UUID_ZEROED: Uuid = Uuid([0; 16]);

// "e05ddaaa-c4e6-4cfb-b642-5d48e80c0029"
const TEEWORLDS_NAMESPACE: [u8; 16] = [
    0xe0, 0x5d, 0xda, 0xaa, 0xc4, 0xe6, 0x4c, 0xfb, 0xb6, 0x42, 0x5d, 0x48, 0xe8, 0x0c, 0x00, 0x29,
];

/// `CalculateUuid`: version 3 UUID of `name` in the Teeworlds namespace.
pub fn calculate_uuid(name: &str) -> Uuid {
    let mut md5 = Md5::new();
    md5.update(TEEWORLDS_NAMESPACE);
    md5.update(name.as_bytes());
    let mut data: [u8; 16] = md5.finalize().into();
    data[6] &= 0x0f;
    data[6] |= 0x30;
    data[8] &= 0x3f;
    data[8] |= 0x80;
    Uuid(data)
}

/// `UuidToInts`: big-endian 32-bit ints.
pub fn uuid_to_ints(uuid: &Uuid) -> [i32; UUID_INT_SIZE] {
    std::array::from_fn(|i| i32::from_be_bytes(uuid.0[i * 4..i * 4 + 4].try_into().unwrap()))
}

/// `UuidFromInts`.
pub fn uuid_from_ints(ints: &[i32]) -> Uuid {
    let mut data = [0u8; 16];
    for (i, v) in ints.iter().take(UUID_INT_SIZE).enumerate() {
        data[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    Uuid(data)
}

/// `CUuidManager`: maps registered names to consecutive ids from `OFFSET_UUID`.
#[derive(Clone, Debug, Default)]
pub struct UuidManager {
    names: Vec<(Uuid, &'static str)>,
    sorted: Vec<(Uuid, i32)>,
}

impl UuidManager {
    /// `RegisterName`. Ids must be registered in increasing order.
    pub fn register_name(&mut self, id: i32, name: &'static str) {
        assert_eq!(
            id - OFFSET_UUID,
            self.names.len() as i32,
            "names must be registered with increasing ID"
        );
        let uuid = calculate_uuid(name);
        assert_eq!(
            self.lookup_uuid(uuid),
            UUID_UNKNOWN,
            "duplicate uuid {name}"
        );
        self.names.push((uuid, name));
        let pos = self.sorted.partition_point(|(u, _)| *u < uuid);
        self.sorted.insert(pos, (uuid, id - OFFSET_UUID));
    }

    /// `GetUuid`. Panics on an unregistered id, where the original indexes out of bounds.
    pub fn get_uuid(&self, id: i32) -> Uuid {
        self.names[(id - OFFSET_UUID) as usize].0
    }

    /// `GetName`.
    pub fn get_name(&self, id: i32) -> &'static str {
        self.names[(id - OFFSET_UUID) as usize].1
    }

    /// `LookupUuid`: the id of a registered UUID or `UUID_UNKNOWN`.
    pub fn lookup_uuid(&self, uuid: Uuid) -> i32 {
        match self.sorted.binary_search_by(|(u, _)| u.cmp(&uuid)) {
            Ok(i) => self.sorted[i].1 + OFFSET_UUID,
            Err(_) => UUID_UNKNOWN,
        }
    }

    /// `NumUuids`.
    pub fn num_uuids(&self) -> usize {
        self.names.len()
    }
}

/// Every name `CreateGlobalUuidManager` registers, in id order:
/// `protocol_ex_msgs.h`, `teehistorian_ex_chunks.h`, the generated
/// `RegisterGameUuids` (extended net objects, events and messages) and finally
/// `mapitems_ex_types.h`.
const GLOBAL_NAMES: &[&str] = &[
    // protocol_ex_msgs.h
    "what-is@ddnet.tw",
    "it-is@ddnet.tw",
    "i-dont-know@ddnet.tw",
    "rcon-type@ddnet.tw",
    "map-details@ddnet.tw",
    "capabilities@ddnet.tw",
    "clientver@ddnet.tw",
    "ping@ddnet.tw",
    "pong@ddnet.tw",
    "checksum-request@ddnet.tw",
    "checksum-response@ddnet.tw",
    "checksum-error@ddnet.tw",
    "redirect@ddnet.org",
    "rcon-cmd-group-start@ddnet.org",
    "rcon-cmd-group-end@ddnet.org",
    "map-reload@ddnet.org",
    "reconnect@ddnet.org",
    "sv-maplist-add@ddnet.org",
    "sv-maplist-start@ddnet.org",
    "sv-maplist-end@ddnet.org",
    // teehistorian_ex_chunks.h
    "teehistorian-test@ddnet.tw",
    "teehistorian-ddnetver-old@ddnet.tw",
    "teehistorian-ddnetver@ddnet.tw",
    "teehistorian-auth-init-role@ddnet.org",
    "teehistorian-auth-login-role@ddnet.org",
    "teehistorian-auth-logout@ddnet.tw",
    "teehistorian-joinver6@ddnet.tw",
    "teehistorian-joinver7@ddnet.tw",
    "teehistorian-player-swap@ddnet.tw",
    "teehistorian-save-success@ddnet.tw",
    "teehistorian-save-failure@ddnet.tw",
    "teehistorian-load-success@ddnet.tw",
    "teehistorian-load-failure@ddnet.tw",
    "teehistorian-player-team@ddnet.tw",
    "teehistorian-team-practice@ddnet.tw",
    "teehistorian-player-ready@ddnet.tw",
    "teehistorian-rejoinver6@ddnet.org",
    "teehistorian-antibot@ddnet.org",
    "teehistorian-player-name@ddnet.org",
    "teehistorian-player-finish@ddnet.org",
    "teehistorian-team-finish@ddnet.org",
    // generated RegisterGameUuids (datasrc/network.py)
    "my-own-object@heinrich5991.de",
    "character@netobj.ddnet.tw",
    "player@netobj.ddnet.tw",
    "gameinfo@netobj.ddnet.tw",
    "projectile@netobj.ddnet.tw",
    "laser@netobj.ddnet.tw",
    "ddnet-projectile@netobj.ddnet.tw",
    "pickup@netobj.ddnet.tw",
    "spectator-info@netobj.ddnet.org",
    "spectator-count@netobj.ddnet.org",
    "birthday@netevent.ddnet.org",
    "finish@netevent.ddnet.org",
    "my-own-event@heinrich5991.de",
    "spec-char@netobj.ddnet.tw",
    "switch-state@netobj.ddnet.tw",
    "entity-ex@netobj.ddnet.tw",
    "map-best-time@netobj.ddnet.org",
    "map-sound-world@netevent.ddnet.org",
    "my-own-message@heinrich5991.de",
    "show-distance@netmsg.ddnet.tw",
    "showothers@netmsg.ddnet.tw",
    "camera-info@netmsg.ddnet.org",
    "practice-teleport@netmsg.ddnet.org",
    "teamsstate@netmsg.ddnet.tw",
    "ddrace-time@netmsg.ddnet.tw",
    "record@netmsg.ddnet.tw",
    "killmsgteam@netmsg.ddnet.tw",
    "yourvote@netmsg.ddnet.org",
    "racefinish@netmsg.ddnet.org",
    "commandinfo@netmsg.ddnet.org",
    "commandinfo-remove@netmsg.ddnet.org",
    "sv-vote-option-group-start@netmsg.ddnet.org",
    "sv-vote-option-group-end@netmsg.ddnet.org",
    "sv-commandinfo-group-start@netmsg.ddnet.org",
    "sv-commandinfo-group-end@netmsg.ddnet.org",
    "change-info-cooldown@netmsg.ddnet.org",
    "map-sound-global@netmsg.ddnet.org",
    "preinput@netmsg.ddnet.org",
    "save-code@netmsg.ddnet.org",
    "server-alert@netmsg.ddnet.org",
    "moderator-alert@netmsg.ddnet.org",
    "enable-spectator-count@netmsg.ddnet.org",
    "map-info@netmsg.ddnet.org",
];

/// Names in `mapitems_ex_types.h`, registered last.
pub const MAPITEM_TYPE_NAMES: [&str; 3] = [
    "mapitemtype-test@ddnet.tw",
    "mapitemtype-automapper-config@ddnet.tw",
    "mapitemtype-envpoints-bezier@ddnet.tw",
];

/// `g_UuidManager`.
pub static GLOBAL_UUID_MANAGER: LazyLock<UuidManager> = LazyLock::new(|| {
    let mut manager = UuidManager::default();
    for (id, name) in (OFFSET_UUID..).zip(GLOBAL_NAMES.iter().chain(MAPITEM_TYPE_NAMES.iter())) {
        manager.register_name(id, name);
    }
    manager
});
