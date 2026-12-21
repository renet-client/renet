//! ReNet console: the DDNet local console interpreter as a standalone
//! component, like a shell. The client owns one [`Console`], registers its
//! commands on it and feeds it lines; the console knows nothing about the
//! client.
//!
//! Ported from `src/engine/console.h`, `src/engine/shared/console.{h,cpp}`,
//! `src/engine/shared/config.{h,cpp}`, `config_variables.h` (generated) and
//! `src/engine/shared/linereader.cpp`, plus the bind-string parsing of
//! `src/game/client/components/binds.cpp`.

pub mod binds;
pub mod color;
pub mod completion;
pub mod config;
pub mod console;
pub mod cstr;
pub mod flags;
pub mod keys;
pub mod linereader;
pub mod ringbuffer;

pub use color::{ColorHSLA, ColorRGBA};
pub use config::{Config, ConfigManager, VARIABLES, VarDef, VarKind};
pub use console::*;
pub use flags::*;
pub use linereader::LineReader;
