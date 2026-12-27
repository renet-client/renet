//! Port of the DDNet game client (`game/client/gameclient.{h,cpp}`,
//! `component.{h,cpp}` and the non-visual components).
//!
//! [`GameClient`] implements the engine's [`renet_client::GameClient`]
//! (`IGameClient`). The components live in [`component::Components`];
//! visual components are installed into their slots by the crates that
//! port them (see `docs/porting/gameclient.md`).

// The port keeps the original's control flow and literal constants (team
// colours like 0.318 that clippy mistakes for 1/pi, index loops over
// parallel arrays, long argument lists of the original functions).
#![allow(
    clippy::approx_constant,
    clippy::too_many_arguments,
    clippy::needless_range_loop,
    clippy::type_complexity,
    clippy::collapsible_if,
    clippy::collapsible_else_if,
    clippy::manual_range_contains,
    clippy::field_reassign_with_default,
    clippy::drop_non_drop,
    clippy::if_same_then_else,
    clippy::explicit_counter_loop,
    clippy::collapsible_match
)]

pub mod assets;
pub mod component;
pub mod components;
pub mod gameclient;
pub mod graph_canvas;
pub mod headless;
pub mod init;
pub mod localization;
pub mod prediction;
pub mod race;
pub mod rand;
pub mod runner;
pub mod sixup;
pub mod sixup_snapshot;
pub mod skins_glue;
mod yaml;
pub mod snapshot;
pub mod state;
pub mod stdsort;
pub mod text_storage;
pub mod ui_glue;
pub mod ui_sounds;
pub mod util;

pub use component::{Component, ComponentId, Components, Ctx, Media};
pub use gameclient::GameClient;
pub use renet_console;
pub use state::GameState;

#[cfg(target_os = "android")]
static ANDROID_STARTED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "C" fn SDL_main(
    argc: std::os::raw::c_int,
    argv: *mut *mut std::os::raw::c_char,
) -> std::os::raw::c_int {
    // Android may keep librenet.so loaded across activity restarts, leaving globals dirty.
    if ANDROID_STARTED.swap(true, std::sync::atomic::Ordering::SeqCst) {
        renet_sdl::show_error_message_box(
            "Android Error",
            "The app was started, but not closed properly, this causes bugs. Please restart or manually close this task.",
        );
        std::process::exit(0);
    }
    let mut args = Vec::new();
    if !argv.is_null() {
        for i in 0..argc.max(0) as usize {
            // SAFETY: SDL provides argc pointers in argv.
            let ptr = unsafe { *argv.add(i) };
            if !ptr.is_null() {
                // SAFETY: each argv entry is a NUL-terminated C string.
                let s = unsafe { std::ffi::CStr::from_ptr(ptr) }
                    .to_string_lossy()
                    .into_owned();
                args.push(s);
            }
        }
    }
    if args.is_empty() {
        args.push("renet".to_owned());
    }
    let _code = runner::run_client(&args);
    // Forcefully terminate the process so static state is reset cleanly on next launch.
    std::process::exit(0);
}
