//! Command and config variable flags (`CFGFLAG_*` / `CMDFLAG_*` from
//! `src/engine/shared/config.h`). The values are recorded in Teehistorian
//! files upstream and must not change.

pub const CFGFLAG_SAVE: i32 = 1 << 0;
pub const CFGFLAG_CLIENT: i32 = 1 << 1;
pub const CFGFLAG_SERVER: i32 = 1 << 2;
pub const CFGFLAG_STORE: i32 = 1 << 3;
pub const CFGFLAG_ECON: i32 = 1 << 5;
pub const CMDFLAG_TEST: i32 = 1 << 6;
pub const CFGFLAG_CHAT: i32 = 1 << 7;
pub const CFGFLAG_GAME: i32 = 1 << 8;
pub const CFGFLAG_NONTEEHISTORIC: i32 = 1 << 9;
pub const CFGFLAG_COLLIGHT: i32 = 1 << 10;
pub const CFGFLAG_COLLIGHT7: i32 = 1 << 11;
pub const CFGFLAG_COLALPHA: i32 = 1 << 12;
pub const CFGFLAG_INSENSITIVE: i32 = 1 << 13;
pub const CMDFLAG_PRACTICE: i32 = 1 << 14;
