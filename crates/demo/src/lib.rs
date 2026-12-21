//! Demo files (`.demo`) and ghost files (`.gho`): port of `engine/demo.h`,
//! `engine/shared/demo.{h,cpp}`, `engine/client/demoedit.{h,cpp}`,
//! `engine/ghost.h` and `engine/client/ghost.{h,cpp}` (DDNet 81a2cb13).
//!
//! The file formats, the chunk compression (varint + Huffman), the
//! snapshot deltas, seeking and the playback clock behave exactly like the
//! original; `docs/porting/demo.md` lists the correspondences.
//!
//! Host services the C++ takes from globals are parameters here:
//! file access is a [`DemoStorage`], time is a [`Clock`] (inject a
//! [`ManualClock`] for deterministic playback), the client's snapshot and
//! message callbacks are a [`DemoPlayerListener`].

mod chunk;
mod clock;
mod cstr;
pub mod editor;
pub mod ghost;
pub mod header;
pub mod player;
pub mod recorder;
mod storage;

pub use clock::{Clock, ManualClock, SystemClock};
pub use editor::{DemoEdit, DemoEditor};
pub use ghost::{GhostHeader, GhostInfo, GhostLoader, GhostRecorder};
pub use header::{DemoHeader, MapInfo, TimelineMarkers};
pub use player::{
    DemoFileInfo, DemoInfo, DemoPlayer, DemoPlayerListener, PlaybackInfo, TickOffset, VideoControl,
};
pub use recorder::{DemoRecorder, MapSource, MessageFilter, RecordError, StartParams, StopMode};
pub use storage::{DemoFile, DemoStorage, DirStorage};

use std::sync::{Arc, Mutex};

/// The client shares one `CSnapshotDelta` between the network code, the
/// recorders and the player (the player updates its statistics).
pub type SharedSnapshotDelta = Arc<Mutex<renet_snapshot::SnapshotDelta>>;

/// `MAX_TIMELINE_MARKERS`
pub const MAX_TIMELINE_MARKERS: usize = 64;

/// `gs_aHeaderMarker` of `engine/demo.h`.
pub const HEADER_MARKER: [u8; 7] = *b"TWDEMO\0";

/// `DEMO_SPEEDS`
pub const DEMO_SPEEDS: [f64; 22] = [
    0.1, 0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0, 20.0, 24.0, 28.0,
    32.0, 40.0, 48.0, 56.0, 64.0,
];
/// `DEMO_SPEED_INDEX_DEFAULT`
pub const DEMO_SPEED_INDEX_DEFAULT: usize = 4;

/// `SHA256_EXTENSION` ("demoitem-sha256@ddnet.tw").
pub const SHA256_EXTENSION: [u8; 16] = [
    0x6b, 0xe6, 0xda, 0x4a, 0xce, 0xbd, 0x38, 0x0c, 0x9b, 0x5b, 0x12, 0x89, 0xc8, 0x42, 0xd7, 0x80,
];

/// `gs_CurVersion`: version written by the recorder.
pub const DEMO_VERSION_CURRENT: u8 = 6;
/// `gs_OldVersion`: oldest readable version (no timeline markers).
pub const DEMO_VERSION_OLD: u8 = 3;
/// `gs_Sha256Version`: first version with the map SHA256 extension.
pub const DEMO_VERSION_SHA256: u8 = 6;
/// `gs_VersionTickCompression`: first version with `CHUNKTICKFLAG_TICK_COMPRESSED`.
pub const DEMO_VERSION_TICK_COMPRESSION: u8 = 5;

/// `SERVER_TICK_SPEED`
pub const SERVER_TICK_SPEED: i32 = 50;
/// `MIN_TICK`
pub const MIN_TICK: i32 = 0;
/// `MAX_TICK`
pub const MAX_TICK: i32 = 0x6FFF_FFFF;

/// `IStorage::TYPE_*` values the demo code passes through.
pub mod storage_type {
    pub const SAVE: i32 = 0;
    pub const ALL: i32 = -1;
    pub const ABSOLUTE: i32 = -2;
    pub const SAVE_OR_ABSOLUTE: i32 = -3;
    pub const ALL_OR_ABSOLUTE: i32 = -4;
}

/// `SHA256_DIGEST`
pub type Sha256Digest = [u8; 32];

/// `sha256_str`: lower-case hex.
pub fn sha256_str(digest: &Sha256Digest) -> String {
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// `sha256(data, size)`.
pub fn sha256(data: &[u8]) -> Sha256Digest {
    use sha2::Digest;
    sha2::Sha256::digest(data).into()
}
