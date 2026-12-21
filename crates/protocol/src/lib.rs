//! DDNet network protocol: the game protocol generated from `datasrc/`
//! (0.6/DDNet and 0.7), the engine's system message ids, UUID-identified
//! extensions and the game content tables (`g_pData`).
//!
//! The `generated/*.rs` files are produced by `scripts/gen_protocol.py` from
//! the upstream `datasrc/*.py` definitions and checked in.

pub mod ex;
pub mod message;
pub mod system;
pub mod system7;
pub mod uuid;
pub mod version;

/// `generated/protocol.h`/`.cpp`: the 0.6/DDNet game protocol.
#[path = "generated/game.rs"]
pub mod game;

/// `generated/protocol7.h`/`.cpp` (`namespace protocol7`): the 0.7 game protocol.
#[path = "generated/game7.rs"]
pub mod game7;

/// `generated/data_types.h`: the content table types.
#[path = "generated/data_types.rs"]
pub mod data_types;

/// `generated/client_data.h`/`.cpp`: `g_pData`.
#[path = "generated/data.rs"]
pub mod data;

/// `generated/client_data7.h`/`.cpp` (`namespace client_data7`).
#[path = "generated/data7.rs"]
pub mod data7;

/// `generated/protocolglue.h`/`protocolglue_generated.cpp`.
#[path = "generated/glue.rs"]
pub mod glue;

use renet_shared::packer::Packer;

/// A snapshot object/event struct (`CNetObj_*`, `CNetEvent_*`): plain `int`s
/// laid out exactly like the C++ struct.
pub trait NetObject: bytemuck::Pod {
    /// `ms_MsgId`: the `NETOBJTYPE_*`/`NETEVENTTYPE_*` of the type.
    const MSG_ID: i32;
    /// `is_sixup<T>::value`: whether the type belongs to the 0.7 protocol.
    const SIXUP: bool;
}

/// A game message (`CNetMsg_*`).
pub trait NetMessage {
    /// `ms_MsgId`: the `NETMSGTYPE_*` of the type.
    const MSG_ID: i32;
    /// `is_sixup<T>::value`: whether the type belongs to the 0.7 protocol.
    const SIXUP: bool;
    /// `Pack(CMsgPacker *)`: appends the fields; returns `true` if the packer
    /// is in the error state afterwards (the C++ `pPacker->Error() != 0`).
    fn pack(&self, p: &mut Packer) -> bool;
}
