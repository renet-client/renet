//! The interfaces the engine client is wired to: the game client
//! (`IGameClient` from `engine/client.h`), graphics (`IEngineGraphics`) and
//! sound (`IEngineSound`). Input is [`crate::input::EngineInput`].
//!
//! Every game client callback receives the engine [`Client`] (the C++
//! `IClient *` it keeps), so it can call back into it. Engine functions that
//! may call the game client themselves (`connect`, `disconnect`,
//! `enter_game`, ...) take the game client as a parameter; from inside a
//! callback pass `self`.

use renet_shared::packer::Unpacker;
use renet_snapshot::Snapshot;

use crate::client::{Client, ClientState};
use crate::graph::GraphCanvas;

/// `IGameClient`. Methods without a default must be implemented; the
/// defaults are what a game client that does not care would do.
pub trait GameClient {
    /// `OnConsoleInit`: register commands and chains on `client.console`.
    fn on_console_init(&mut self, _client: &mut Client) {}
    /// `OnRconType`.
    fn on_rcon_type(&mut self, _client: &mut Client, _username_req: bool) {}
    /// `OnRconLine`.
    fn on_rcon_line(&mut self, _client: &mut Client, _line: &str) {}
    /// `OnInit`.
    fn on_init(&mut self, _client: &mut Client) {}
    /// `InvalidateSnapshot`.
    fn invalidate_snapshot(&mut self, _client: &mut Client) {}
    /// `OnNewSnapshot(DummySwapped)`.
    fn on_new_snapshot(&mut self, _client: &mut Client, _dummy_swapped: bool) {}
    /// `OnEnterGame`.
    fn on_enter_game(&mut self, _client: &mut Client) {}
    /// `OnShutdown`.
    fn on_shutdown(&mut self, _client: &mut Client) {}
    /// `OnRender`.
    fn on_render(&mut self, _client: &mut Client) {}
    /// `OnUpdate`.
    fn on_update(&mut self, _client: &mut Client) {}
    /// `OnStateChange(NewState, OldState)`.
    fn on_state_change(&mut self, _client: &mut Client, _new: ClientState, _old: ClientState) {}
    /// `OnConnected`: the map is loaded (or the demo is ready).
    fn on_connected(&mut self, _client: &mut Client) {}
    /// `OnMessage(MsgId, pUnpacker, Conn, Dummy)`: a game message.
    fn on_message(
        &mut self,
        client: &mut Client,
        msg_id: i32,
        unpacker: &mut Unpacker<'_>,
        conn: usize,
        dummy: bool,
    );
    /// `OnPredict`.
    fn on_predict(&mut self, _client: &mut Client) {}
    /// `OnActivateEditor`.
    fn on_activate_editor(&mut self, _client: &mut Client) {}

    /// `IEditor::OnUpdate` (the editor is owned by the game client).
    fn editor_on_update(&mut self, _client: &mut Client) {}

    /// `IEditor::OnRender`.
    fn editor_on_render(&mut self, _client: &mut Client) {}

    /// `IEditor::OnActivate`.
    fn editor_on_activate(&mut self, _client: &mut Client) {}

    /// `IEditor::OnClose`.
    fn editor_on_close(&mut self, _client: &mut Client) {}

    /// `IEditor::OnWindowResize`.
    fn editor_on_window_resize(&mut self, _client: &mut Client) {}

    /// `IEditor::HandleMapDrop`.
    fn editor_handle_map_drop(
        &mut self,
        _client: &mut Client,
        _filename: &str,
        _storage_type: i32,
    ) -> bool {
        false
    }
    /// `OnWindowResize`.
    fn on_window_resize(&mut self, _client: &mut Client) {}
    /// `OnSnapInput(pData, Dummy, Force)`: fill `data` with the input for
    /// the next prediction tick and return its size in bytes, or 0 to send
    /// nothing.
    fn on_snap_input(
        &mut self,
        client: &mut Client,
        data: &mut [i32],
        dummy: bool,
        force: bool,
    ) -> i32;
    /// `OnDummySwap`.
    fn on_dummy_swap(&mut self, _client: &mut Client) {}
    /// `SendDummyInfo(Start)`.
    fn send_dummy_info(&mut self, _client: &mut Client, _start: bool) {}
    /// `GetItemName(Type)` (debug overlay).
    fn get_item_name(&self, ty: i32) -> String {
        renet_protocol::game::NetObjHandler::get_obj_name(ty).to_owned()
    }
    /// `Version()`.
    fn version(&self) -> &str {
        renet_protocol::version::GAME_VERSION
    }
    /// `NetVersion()`.
    fn net_version(&self) -> &str {
        renet_protocol::version::GAME_NETVERSION
    }
    /// `NetVersion7()`.
    fn net_version7(&self) -> &str {
        renet_protocol::version::GAME_NETVERSION7
    }
    /// `DDNetVersion()`.
    fn ddnet_version(&self) -> i32 {
        renet_protocol::version::DDNET_VERSION_NUMBER
    }
    /// `DDNetVersionStr()` (`"DDNet 20.4 (6d8a3f2a…)"` style string).
    fn ddnet_version_str(&self) -> String;
    /// `OnDummyDisconnect`.
    fn on_dummy_disconnect(&mut self, _client: &mut Client) {}
    /// `DummyResetInput`.
    fn dummy_reset_input(&mut self, _client: &mut Client) {}
    /// `Echo`: show a line in chat.
    fn echo(&mut self, _client: &mut Client, _line: &str) {}
    /// `CanDisplayWarning`.
    fn can_display_warning(&self) -> bool {
        true
    }
    /// `RenderShutdownMessage`.
    fn render_shutdown_message(&mut self, _client: &mut Client) {}
    /// `ClientVersion7()`.
    fn client_version7(&self) -> i32 {
        renet_protocol::version::CLIENT_VERSION7
    }
    /// `OnDemoRecSnap7(pFrom, pTo, Conn)`: the 0.7 snapshot to record for a
    /// 0.6 one; `Err` carries the C++ negative error code.
    fn on_demo_rec_snap7(
        &mut self,
        _client: &mut Client,
        _from: &Snapshot,
        _conn: usize,
    ) -> Result<Snapshot, i32> {
        Err(-1)
    }
    /// `TranslateSnap(pSnapDstSix, pSnapSrcSeven, Conn, Dummy)`.
    fn translate_snap(
        &mut self,
        _client: &mut Client,
        _src7: &mut Snapshot,
        _conn: usize,
        _dummy: bool,
    ) -> Result<Snapshot, i32> {
        Err(-1)
    }
    /// `ProcessDemoSnapshot(pSnap)` (may change the snapshot that is then
    /// recorded and stored).
    fn process_demo_snapshot(&mut self, _client: &mut Client, _snap: &mut Snapshot) {}
    /// `InitializeLanguage`.
    fn initialize_language(&mut self, _client: &mut Client) {}
    /// `ForceUpdateConsoleRemoteCompletionSuggestions`.
    fn force_update_console_remote_completion_suggestions(&mut self, _client: &mut Client) {}
}

/// The graphics calls the engine client makes (`IEngineGraphics`), plus
/// the drawing calls of its debug overlay and graphs ([`GraphCanvas`]).
pub trait EngineGraphics: GraphCanvas {
    /// `Init`: 0 on success.
    fn init(&mut self) -> i32;
    fn shutdown(&mut self) {}
    fn clear(&mut self, _r: f32, _g: f32, _b: f32) {}
    fn swap(&mut self) {}
    fn window_open(&self) -> bool;
    fn window_active(&self) -> bool;
    /// `IsIdle` (async renderer has finished the last frame).
    fn is_idle(&self) -> bool {
        true
    }
    fn is_backend_initialized(&self) -> bool {
        true
    }
    /// `WaitForIdle`.
    fn wait_for_idle(&mut self) {}
    fn minimize(&mut self) {}
    fn take_screenshot(&mut self, _filename: Option<&str>) {}
    fn set_window_params(&mut self, _fullscreen: i32, _borderless: bool) {}
    fn switch_window_screen(&mut self, _index: i32, _move_to_center: bool) {}
    fn set_vsync(&mut self, _state: bool) {}
    fn resize_to_screen(&mut self) {}
    fn notify_window(&mut self) {}
    fn warn_pnglite_incompatible_images(&mut self, _warn: bool) {}
    /// Merges the `gfx_*` variables between `g_Config` and the frontend's
    /// copy. Upstream both read and write the one `g_Config`; here the
    /// frontend keeps its own copy, so the values it changed itself (window
    /// size after a resize, V-Sync, ...) are copied into `config` and the
    /// values changed through the console or the menus into the frontend.
    fn sync_config(&mut self, _config: &mut renet_console::Config) {}
    fn screen_width(&self) -> i32 {
        0
    }
    fn screen_height(&self) -> i32 {
        0
    }
    fn map_screen_to_size(&mut self, _w: f32, _h: f32) {}
    /// `TextureSet(m_DebugFont)` of the debug overlay.
    fn texture_set_debug_font(&mut self) {}
    /// `QuadsText` of the debug overlay.
    fn quads_text(&mut self, _x: f32, _y: f32, _size: f32, _text: &str) {}
    fn texture_memory_usage(&self) -> u64 {
        0
    }
    fn buffer_memory_usage(&self) -> u64 {
        0
    }
    fn streamed_memory_usage(&self) -> u64 {
        0
    }
    fn staging_memory_usage(&self) -> u64 {
        0
    }
    /// `GetGpuInfoString`.
    fn gpu_info(&self) -> String {
        "Configured graphics backend: headless".to_owned()
    }
}

/// The sound calls the engine client makes (`IEngineSound`).
pub trait EngineSound {
    /// `Init`: 0 on success. `config` is `g_Config` and `window_active`
    /// `IGraphics::WindowActive()`, which the original reads itself.
    fn init(&mut self, config: &renet_console::Config, window_active: bool) -> i32;
    fn update(&mut self, _config: &renet_console::Config, _window_active: bool) {}
    fn shutdown(&mut self) {}
    /// `IsSoundEnabled`.
    fn is_sound_enabled(&self) -> bool {
        false
    }
    /// `MixingRate`.
    fn mixing_rate(&self) -> i32 {
        0
    }
    fn pause_audio_device(&mut self) {}
    fn unpause_audio_device(&mut self) {}
    /// `Mix(pFinalOut, Frames)` for the video recorder.
    fn mix(&mut self, out: &mut [i16], _frames: u32) {
        out.fill(0);
    }
    /// Whether `IVideo::Current() && cl_video_sound_enable` (the device
    /// then outputs silence, the recorder takes the sound).
    fn set_video_capture(&mut self, _active: bool) {}
}

/// `HEADLESS_CLIENT` graphics: no window. As in the C++ headless build
/// (`m_pWindow == nullptr`), the window is neither open nor active, so the
/// main loop runs at `cl_refresh_rate_inactive` and renders only because
/// `gfx_backgroundrender` defaults to 1.
#[derive(Debug, Default)]
pub struct HeadlessGraphics;

impl GraphCanvas for HeadlessGraphics {}

impl EngineGraphics for HeadlessGraphics {
    fn init(&mut self) -> i32 {
        0
    }
    fn window_open(&self) -> bool {
        false
    }
    fn window_active(&self) -> bool {
        false
    }
}

/// Sound for `HEADLESS_CLIENT` (and `snd_enable 0`).
#[derive(Debug, Default)]
pub struct NullSound;

impl EngineSound for NullSound {
    fn init(&mut self, _config: &renet_console::Config, _window_active: bool) -> i32 {
        0
    }
}
