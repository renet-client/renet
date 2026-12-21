//! ReNet engine client: the port of DDNet's `engine/client/client.{h,cpp}`
//! (`CClient`), `smooth_time.cpp`, `graph.cpp`,
//! `sixup_translate_system.cpp`, the platform-independent part of
//! `input.cpp` and `engine/shared/fifo.cpp`, plus the `IGameClient`
//! interface of `engine/client.h` as the [`GameClient`] trait.
//!
//! The client runs headless (like DDNet's `HEADLESS_CLIENT` build) with
//! [`HeadlessGraphics`], [`NullSound`] and [`HeadlessInput`]; a real
//! backend plugs in through [`EngineGraphics`], [`EngineSound`] and
//! [`EngineInput`]. See `docs/porting/client.md`.

pub mod checksum;
pub mod client;
pub mod commands;
pub mod demo_glue;
pub mod fifo;
pub mod graph;
pub mod headless;
pub mod input;
pub mod interfaces;
pub mod logger;
pub mod map;
pub mod mapload;
pub mod net_packets;
pub mod run;
pub mod sixup;
pub mod smooth_time;
pub mod timing;
pub mod util;

pub use client::{
    CONN_CONTACT, CONN_DUMMY, CONN_MAIN, Client, ClientState, InfoState, LoadingStateDetail,
    NUM_CONNS, NUM_DUMMIES, RECORDER_AUTO, RECORDER_MANUAL, RECORDER_MAX, RECORDER_RACE,
    RECORDER_REPLAYS, SNAP_CURRENT, SNAP_PREV, SnapItem, UdpConnectivity, Warning,
};
pub use graph::{Graph, GraphCanvas};
pub use input::{
    CursorType, EngineInput, HeadlessInput, InputState, JoystickInfo, TouchFinger,
    TouchFingerState, UiStandInInput,
};
pub use interfaces::{EngineGraphics, EngineSound, GameClient, HeadlessGraphics, NullSound};
pub use smooth_time::{AdjustDirection, SmoothTime};

/// `CGraph::Add`'s default colour.
pub(crate) fn graph_default_color() -> renet_console::ColorRGBA {
    renet_console::ColorRGBA::new(1.0, 1.0, 1.0, 0.75)
}
