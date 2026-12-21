//! Port of `editor.{h,cpp}`: `CEditor`, its frame (`OnUpdate`, `OnRender`,
//! `Render`) and the editor-wide state.
//!
//! The C++ editor reaches the engine through interface pointers it requests
//! in `Init` (`Input()`, `Client()`, `Graphics()`, ...). Here the graphics,
//! text and sound are shared handles, and the client (input, config, global
//! time) is lent by the caller for each call (`with_client`): the editor
//! keeps a pointer to it for the duration of the call, like the C++
//! `m_pClient`.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use renet_client::Client;
use renet_client::input::{EngineInput, HeadlessInput};
use renet_console::Config;
use renet_console::keys::*;
use renet_graphics::{ColorRgba, Graphics, TextureHandle, Vec2};
use renet_render::RenderConfig;
use renet_render::render_map::{RenderMap, TuneColorMapper};
use renet_sound::Sound;
use renet_text::TextRender;
use renet_ui::input::{CursorType, InputEvent};
use renet_ui::{LineInput, ScrollRegion, Ui, UiCtx, UiId, UiRect};

use crate::env::EditorEnv;
use crate::input::{EditorUiClient, EditorUiInput};
use crate::layers_list::RenderLayersState;
use crate::mapitems::layer::{Layer, LayerRef};
use crate::mapitems::layer_group::{GroupRef, LayerGroup};
use crate::mapitems::map::EditorMap;
use crate::mapitems::map_io::DataFileWriterFinishJob;
use crate::quick_actions::QuickActionIds;

pub const MODE_LAYERS: i32 = 0;
pub const MODE_IMAGES: i32 = 1;
pub const MODE_SOUNDS: i32 = 2;
pub const NUM_MODES: i32 = 3;

pub const DIALOG_NONE: i32 = 0;
pub const DIALOG_FILE: i32 = 1;
pub const DIALOG_MAPSETTINGS_ERROR: i32 = 2;
pub const DIALOG_QUICK_PROMPT: i32 = 3;
/// The font typer component sets `m_Dialog` while it is active to make sure
/// no other component interprets the key presses.
pub const DIALOG_PSEUDO_FONT_TYPER: i32 = 4;

pub const POPEVENT_EXIT: i32 = 0;
pub const POPEVENT_CLOSE_MAP: i32 = 1;
pub const POPEVENT_LARGELAYER: i32 = 2;
pub const POPEVENT_PREVENTUNUSEDTILES: i32 = 3;
pub const POPEVENT_IMAGEDIV16: i32 = 4;
pub const POPEVENT_IMAGE_MAX: i32 = 5;
pub const POPEVENT_SOUND_MAX: i32 = 6;
pub const POPEVENT_PLACE_BORDER_TILES: i32 = 7;
pub const POPEVENT_TILE_ART_BIG_IMAGE: i32 = 8;
pub const POPEVENT_TILE_ART_MANY_COLORS: i32 = 9;
pub const POPEVENT_TILE_ART_TOO_MANY_COLORS: i32 = 10;
pub const POPEVENT_QUAD_ART_BIG_IMAGE: i32 = 11;
pub const POPEVENT_REMOVE_USED_IMAGE: i32 = 12;
pub const POPEVENT_REMOVE_USED_SOUND: i32 = 13;
pub const POPEVENT_RESTART_SERVER: i32 = 14;
pub const POPEVENT_RESTARTING_SERVER: i32 = 15;

/// `CEditor::EUnusedEntities`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UnusedEntities {
    AllowedImplicit = -1,
    NotAllowed = 0,
    AllowedExplicit = 1,
}

/// `CEditor::EShowTile`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShowTile {
    Off,
    Decimal,
    Hexadecimal,
}

/// `CEditor::EExtraEditor`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtraEditor {
    None = -1,
    Envelopes = 0,
    ServerSettings = 1,
    History = 2,
}

/// `CEditor::EEnvelopePreview`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvelopePreview {
    None,
    Selected,
    All,
}

/// `CEditor::EQuadEnvelopePointOperation`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuadEnvelopePointOperation {
    None,
    Move,
    Rotate,
}

/// `CEditor::ECursorType`.
pub const CURSOR_NORMAL: usize = 0;
pub const CURSOR_RESIZE_V: usize = 1;
pub const CURSOR_RESIZE_H: usize = 2;
pub const NUM_CURSORS: usize = 3;

/// `CEditor::EAxisLock`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxisLock {
    Start,
    None,
    Horizontal,
    Vertical,
}

/// `CEditor::EDragSide`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragSide {
    Bottom,
    Left,
    Top,
    Right,
}

/// The state of `CEditor::DoEditorDragBar` (its statics).
#[derive(Clone, Copy, Debug, Default)]
pub struct DragBarState {
    pub operation: i32,
    pub initial_mouse_y: f32,
    pub initial_mouse_offset_y: f32,
    pub initial_mouse_x: f32,
    pub initial_mouse_offset_x: f32,
}

/// The statics of `CEditor::UiDoValueSelector`.
pub struct ValueSelectorStatics {
    pub did_scroll: bool,
    pub scroll_value: f32,
    pub number_input: renet_ui::LineInputNumber,
    pub button_used: i32,
    pub last_text_id: Option<UiId>,
    pub editing: Option<UiId>,
}

/// The ids of the editor's `static int s_...Button` and other id-only
/// statics.
pub struct EditorIds {
    pub file_button: UiId,
    pub tools_button: UiId,
    pub settings_button: UiId,
    pub popup_menu_file: UiId,
    pub popup_menu_tools: UiId,
    pub popup_menu_settings: UiId,
    pub help_button: UiId,
    pub close_button: UiId,
    pub layers_button: UiId,
    pub images_button: UiId,
    pub sounds_button: UiId,
    pub hq_button: UiId,
    pub jump_start_button: UiId,
    pub animate_button: UiId,
    pub animate_settings_button: UiId,
    pub popup_animate_settings: UiId,
    pub proof_mode_button: UiId,
    pub popup_proof_mode: UiId,
    pub zoom_button: UiId,
    pub grid_button: UiId,
    pub grid_settings_button: UiId,
    pub zoom_out_button: UiId,
    pub zoom_normal_button: UiId,
    pub zoom_in_button: UiId,
    pub undo_button: UiId,
    pub redo_button: UiId,
    pub flip_x_button: UiId,
    pub flip_y_button: UiId,
    pub ccw_button: UiId,
    pub cw_button: UiId,
    pub rotation_amount: UiId,
    pub pipette_button: UiId,
    pub modifier_button: UiId,
    pub popup_modifier: UiId,
    pub brush_draw_mode_button: UiId,
    pub pipette_screen_button: UiId,
    pub popup_event: UiId,
    pub null_ui_target: UiId,
    pub map_view: UiId,
    pub popup_map_tab: UiId,
    pub add_sound_button: UiId,
    pub audio_play_pause_button: UiId,
    pub audio_stop_button: UiId,
    pub audio_seek_bar: UiId,
    pub saved_colors: [UiId; 8],
}

impl EditorIds {
    fn new() -> Self {
        let u = UiId::new_unique;
        EditorIds {
            file_button: u(),
            tools_button: u(),
            settings_button: u(),
            popup_menu_file: u(),
            popup_menu_tools: u(),
            popup_menu_settings: u(),
            help_button: u(),
            close_button: u(),
            layers_button: u(),
            images_button: u(),
            sounds_button: u(),
            hq_button: u(),
            jump_start_button: u(),
            animate_button: u(),
            animate_settings_button: u(),
            popup_animate_settings: u(),
            proof_mode_button: u(),
            popup_proof_mode: u(),
            zoom_button: u(),
            grid_button: u(),
            grid_settings_button: u(),
            zoom_out_button: u(),
            zoom_normal_button: u(),
            zoom_in_button: u(),
            undo_button: u(),
            redo_button: u(),
            flip_x_button: u(),
            flip_y_button: u(),
            ccw_button: u(),
            cw_button: u(),
            rotation_amount: u(),
            pipette_button: u(),
            modifier_button: u(),
            popup_modifier: u(),
            brush_draw_mode_button: u(),
            pipette_screen_button: u(),
            popup_event: u(),
            null_ui_target: u(),
            map_view: u(),
            popup_map_tab: u(),
            add_sound_button: u(),
            audio_play_pause_button: u(),
            audio_stop_button: u(),
            audio_seek_bar: u(),
            saved_colors: std::array::from_fn(|_| u()),
        }
    }
}

/// A `CDataFileWriterFinishJob` running on a worker thread.
pub struct WriterFinishJob {
    pub real_filename: String,
    pub done: Arc<Mutex<Option<String>>>,
}

/// `CEditor`.
pub struct Editor {
    pub env: Rc<EditorEnv>,
    pub graphics: Rc<RefCell<Graphics>>,
    pub text: Rc<RefCell<TextRender>>,
    pub sound: Rc<RefCell<Sound>>,
    /// `m_UI`: taken out while the editor draws a frame.
    ui: Option<Box<Ui>>,
    /// `m_pClient` (and `Input()`, `Config()`) for the duration of a call.
    client: *mut Client,
    /// The textures of `g_pData->m_aImages` (from the game client).
    pub data_images: Vec<TextureHandle>,
    /// `CRenderMap`'s state.
    pub tune_color_mapper: TuneColorMapper,

    pub(crate) maps: Vec<Box<EditorMap>>,
    pub(crate) selected_map: usize,

    pub entities_texture: std::cell::Cell<TextureHandle>,
    pub front_texture: std::cell::Cell<TextureHandle>,
    pub tele_texture: std::cell::Cell<TextureHandle>,
    pub speedup_texture: std::cell::Cell<TextureHandle>,
    pub switch_texture: std::cell::Cell<TextureHandle>,
    pub tune_texture: std::cell::Cell<TextureHandle>,
    /// `Client()->GetDebugFont()` (loaded by the editor itself).
    pub debug_font: std::cell::Cell<TextureHandle>,
    pub checker_texture: TextureHandle,
    pub cursor_textures: [TextureHandle; NUM_CURSORS],
    pub cursor_type: usize,

    pub saved_brushes: [Option<GroupRef>; 10],

    pub mode: i32,
    pub dialog: i32,
    pub close_map_after_save: bool,
    /// `m_aTooltip`.
    pub tooltip: String,
    pub brush_color_enabled: bool,

    pub popup_event_type: i32,
    pub popup_event_activated: bool,
    pub large_layer_was_warned: bool,
    pub prevent_unused_tiles_was_warned: bool,
    pub allow_place_unused_tiles: UnusedEntities,
    pub brush_draw_destructive: bool,

    pub mentions: i32,
    pub ingame_moved: bool,

    pub toolbar_preview_sound: i32,

    pub select_entities_files: Vec<String>,
    pub select_entities_image: String,
    /// The game skin textures and the laser door quads of `CGameClient`,
    /// set by the game client before every frame.
    pub ingame_entities_assets: Option<crate::ingame_entities::IngameEntitiesAssets>,
    /// `CGameClient::m_Camera.m_Center`, filled by the game client before
    /// each editor call (read by `LoadIngameMap`).
    pub ingame_camera_center: Vec2,
    /// `CGameClient::m_LocalServer`, lent by `with_local_server`.
    pub(crate) local_server: Option<std::ptr::NonNull<dyn crate::local_server::EditorLocalServer>>,
    /// `ShowFileDialogError` calls made without the ui (redoing an append),
    /// shown on the next frame.
    pub pending_file_dialog_errors: Vec<String>,
    /// `m_LayerSelector`.
    pub layer_selector: crate::layer_selector::LayerSelector,
    /// `m_Prompt`.
    pub prompt: crate::prompt::Prompt,
    /// `m_FontTyper`.
    pub font_typer: crate::font_typer::FontTyper,
    /// `m_TileArtImageInfo`, `m_QuadArtImageInfo` and friends.
    pub art: crate::art::ArtState,
    /// `m_PopupMapTab.m_SelectedMap`.
    pub popup_map_tab_selected_map: usize,

    pub show_mouse_pointer: bool,
    pub gui_active: bool,

    pub container_panned: Option<UiId>,
    pub container_panned_last: Option<UiId>,

    pub show_tile_info: ShowTile,
    pub active_extra_editor: ExtraEditor,
    pub extra_editor_splits: [f32; 3],
    pub tool_box_width: f32,

    pub show_envelope_preview: bool,
    pub active_envelope_preview: EnvelopePreview,
    pub quad_envelope_point_operation: QuadEnvelopePointOperation,

    pub show_picker: bool,
    pub show_picker_toggle: bool,

    pub saved_colors: [ColorRgba; 8],
    pub pipette_color: Arc<Mutex<ColorRgba>>,
    pub color_pipette_active: bool,

    pub tools_map: Box<EditorMap>,
    pub brush: GroupRef,
    pub tileset_picker: LayerRef,
    pub quadset_picker: LayerRef,

    pub ui_got_context: Option<UiId>,
    /// The state of the quad and sound source editing.
    pub quad_ui: crate::quads::QuadUiState,
    /// `m_EnvelopeEditor`.
    pub envelope_editor: crate::envelope_editor::EnvelopeEditor,
    /// `m_MapSettingsBackend`.
    pub map_settings_backend: crate::server_settings::MapSettingsBackend,
    /// The statics of `RenderMapSettingsErrorDialog`.
    pub map_settings_error: crate::server_settings::MapSettingsErrorDialogState,
    /// `static bool s_ShowServerSettingsEditorLast`.
    pub show_server_settings_editor_last: bool,

    pub mouse_axis_initial_pos: Vec2,
    pub mouse_axis_lock_state: AxisLock,

    pub last_autosave_update_time: f32,
    pub writer_finish_jobs: VecDeque<WriterFinishJob>,

    pub map_tabs_scroll_region: ScrollRegion,
    pub map_tabs_reveal_selected: bool,

    pub render_layers_state: RenderLayersState,

    // DDRace
    pub tele_number: u8,
    pub tele_checkpoint_number: u8,
    pub view_tele_number: u8,
    pub tuning_number: u8,
    pub view_tuning: u8,
    pub speedup_force: u8,
    pub speedup_max_speed: u8,
    pub speedup_angle: i16,
    pub switch_number: u8,
    pub switch_delay: u8,
    pub view_switch: u8,

    pub ids: EditorIds,
    pub qa: QuickActionIds,
    /// `m_FileBrowser`.
    pub file_browser: crate::file_browser::FileBrowser,
    pub drag_bar: DragBarState,
    pub value_selector: ValueSelectorStatics,
    pub rotation_amount: i32,
    pub map_view_start_w: Vec2,

    /// `Localize` of the game client.
    pub localize: Box<dyn Fn(&str) -> String>,
    /// `m_ColorPickerPopupContext`.
    pub color_picker_popup_context: Rc<RefCell<renet_ui::ColorPickerPopupContext>>,
    /// `m_pColorPickerPopupActiveId`.
    pub color_picker_popup_active_id: Option<UiId>,
    /// `m_PopupMessageContexts`.
    pub popup_message_contexts:
        std::collections::BTreeMap<String, Rc<RefCell<renet_ui::MessagePopupContext>>>,
    /// The ids of the drag bars (`pDragBar`), one per side.
    drag_bar_ids: [UiId; 4],
}

/// `color_cast<ColorRGBA>(ColorHSLA(h, s, l))` with the alpha of 1.
fn hsl_to_rgb(h: f32, s: f32, l: f32) -> ColorRgba {
    renet_render::color::hsla_to_rgba(h, s, l, 1.0)
}

impl Editor {
    /// `CEditor()` + `Init`.
    pub fn new(
        graphics: Rc<RefCell<Graphics>>,
        text: Rc<RefCell<TextRender>>,
        sound: Rc<RefCell<Sound>>,
        storage: Arc<renet_engine::storage::Storage>,
        data_images: Vec<TextureHandle>,
    ) -> Box<Self> {
        let env = EditorEnv::new(Some(graphics.clone()), Some(sound.clone()), storage);
        let mut tools_map = Box::new(EditorMap::new(&env));

        // `m_pTilesetPicker`
        let mut picker = Layer::new_tiles(&tools_map.shared, 16, 16);
        {
            let t = picker.tiles_mut().unwrap();
            t.make_palette();
            t.render_overlays = false;
        }
        picker.readonly = true;
        let tileset_picker = picker.into_ref();

        // `m_pQuadsetPicker`
        let mut quad_picker = Layer::new_quads(&tools_map.shared);
        tools_map.on_modify();
        quad_picker.quads_mut().unwrap().new_quad(0, 0, 64, 64);
        quad_picker.readonly = true;
        let quadset_picker = quad_picker.into_ref();

        let brush = LayerGroup::new(&tools_map.shared).into_ref();

        let mut saved_colors = [ColorRgba::new(0.0, 0.0, 0.0, 0.0); 8];
        for (i, c) in saved_colors.iter_mut().enumerate() {
            *c = hsl_to_rgb(i as f32 / 8.0, 1.0, 0.5);
        }

        let mut ed = Box::new(Editor {
            env,
            graphics,
            text,
            sound,
            ui: Some(Box::new(Ui::new())),
            client: std::ptr::null_mut(),
            data_images,
            tune_color_mapper: TuneColorMapper::new(),
            maps: Vec::new(),
            selected_map: 0,
            entities_texture: Default::default(),
            front_texture: Default::default(),
            tele_texture: Default::default(),
            speedup_texture: Default::default(),
            switch_texture: Default::default(),
            tune_texture: Default::default(),
            debug_font: Default::default(),
            checker_texture: TextureHandle::default(),
            cursor_textures: [TextureHandle::default(); NUM_CURSORS],
            cursor_type: CURSOR_NORMAL,
            saved_brushes: Default::default(),
            mode: MODE_LAYERS,
            dialog: DIALOG_NONE,
            close_map_after_save: false,
            tooltip: String::new(),
            brush_color_enabled: true,
            popup_event_type: 0,
            popup_event_activated: false,
            large_layer_was_warned: false,
            prevent_unused_tiles_was_warned: false,
            allow_place_unused_tiles: UnusedEntities::NotAllowed,
            brush_draw_destructive: true,
            mentions: 0,
            ingame_moved: false,
            toolbar_preview_sound: -1,
            select_entities_files: Vec::new(),
            select_entities_image: "DDNet".to_string(),
            ingame_entities_assets: None,
            ingame_camera_center: Vec2::new(0.0, 0.0),
            local_server: None,
            pending_file_dialog_errors: Vec::new(),
            layer_selector: Default::default(),
            prompt: Default::default(),
            font_typer: Default::default(),
            art: Default::default(),
            popup_map_tab_selected_map: 0,
            show_mouse_pointer: true,
            gui_active: true,
            container_panned: None,
            container_panned_last: None,
            show_tile_info: ShowTile::Off,
            active_extra_editor: ExtraEditor::None,
            extra_editor_splits: [250.0, 250.0, 250.0],
            tool_box_width: 100.0,
            show_envelope_preview: false,
            active_envelope_preview: EnvelopePreview::None,
            quad_envelope_point_operation: QuadEnvelopePointOperation::None,
            show_picker: false,
            show_picker_toggle: false,
            saved_colors,
            pipette_color: Arc::new(Mutex::new(ColorRgba::new(1.0, 1.0, 1.0, 1.0))),
            color_pipette_active: false,
            tools_map,
            brush,
            tileset_picker,
            quadset_picker,
            ui_got_context: None,
            quad_ui: crate::quads::QuadUiState::default(),
            envelope_editor: crate::envelope_editor::EnvelopeEditor::default(),
            map_settings_backend: crate::server_settings::MapSettingsBackend::new(),
            map_settings_error: Default::default(),
            show_server_settings_editor_last: false,
            mouse_axis_initial_pos: Vec2::new(0.0, 0.0),
            mouse_axis_lock_state: AxisLock::Start,
            last_autosave_update_time: -1.0,
            writer_finish_jobs: VecDeque::new(),
            map_tabs_scroll_region: ScrollRegion::new(),
            map_tabs_reveal_selected: false,
            render_layers_state: RenderLayersState::default(),
            tele_number: 1,
            tele_checkpoint_number: 1,
            view_tele_number: 0,
            tuning_number: 1,
            view_tuning: 0,
            speedup_force: 50,
            speedup_max_speed: 0,
            speedup_angle: 0,
            switch_number: 1,
            switch_delay: 0,
            view_switch: 0,
            ids: EditorIds::new(),
            qa: QuickActionIds::new(),
            file_browser: Default::default(),
            drag_bar: DragBarState::default(),
            value_selector: ValueSelectorStatics {
                did_scroll: false,
                scroll_value: 0.0,
                number_input: renet_ui::LineInputNumber::new(),
                button_used: -1,
                last_text_id: None,
                editing: None,
            },
            rotation_amount: 90,
            map_view_start_w: Vec2::new(0.0, 0.0),
            localize: Box::new(|s: &str| s.to_string()),
            color_picker_popup_context: Rc::new(RefCell::new(
                renet_ui::ColorPickerPopupContext::new(),
            )),
            color_picker_popup_active_id: None,
            popup_message_contexts: Default::default(),
            drag_bar_ids: std::array::from_fn(|_| UiId::new_unique()),
        });

        // `Reset()` + `AddDefaultMap()`
        ed.reset_state();
        ed.add_default_map();

        {
            let mut g = ed.graphics.borrow_mut();
            use renet_engine::storage::TYPE_ALL;
            ed.checker_texture = g.load_texture("editor/checker.png", TYPE_ALL, 0);
            ed.cursor_textures[CURSOR_NORMAL] = g.load_texture("editor/cursor.png", TYPE_ALL, 0);
            ed.cursor_textures[CURSOR_RESIZE_H] =
                g.load_texture("editor/cursor_resize.png", TYPE_ALL, 0);
            ed.cursor_textures[CURSOR_RESIZE_V] = ed.cursor_textures[CURSOR_RESIZE_H];
        }
        ed.font_typer_on_init();
        ed
    }

    // ---- engine access -------------------------------------------------

    /// `Client()`.
    #[allow(clippy::mut_from_ref)]
    pub(crate) fn client(&self) -> &mut Client {
        assert!(
            !self.client.is_null(),
            "editor used outside of a client call"
        );
        // SAFETY: `client` is set by `with_client` from a `&mut Client` that
        // outlives the call and is not used by the caller meanwhile.
        unsafe { &mut *self.client }
    }

    /// `g_Config`.
    pub(crate) fn config(&self) -> &Config {
        self.client().config()
    }

    pub(crate) fn config_mut(&self) -> &mut Config {
        self.client().config_mut()
    }

    pub(crate) fn global_time(&self) -> f32 {
        self.client().global_time()
    }

    /// `Map()`.
    pub fn map(&self) -> &EditorMap {
        assert!(
            self.selected_map < self.maps.len(),
            "Invalid m_SelectedMap: {}",
            self.selected_map
        );
        &self.maps[self.selected_map]
    }

    pub fn map_mut(&mut self) -> &mut EditorMap {
        assert!(
            self.selected_map < self.maps.len(),
            "Invalid m_SelectedMap: {}",
            self.selected_map
        );
        &mut self.maps[self.selected_map]
    }

    /// The `CRenderConfig` of the client config.
    pub(crate) fn render_config(&self) -> RenderConfig {
        let c = self.config();
        RenderConfig {
            cl_text_entities_size: c.cl_text_entities_size,
            gfx_text_overlay: c.gfx_text_overlay,
            gfx_noclip: c.gfx_noclip,
            cl_background_show_tiles_layers: c.cl_background_show_tiles_layers,
            gfx_high_detail: c.gfx_high_detail,
            cl_show_quads: c.cl_showquads,
            cl_fat_skins: c.cl_fat_skins,
            cl_dummy: c.cl_dummy,
            cl_airjumpindicator: c.cl_airjumpindicator,
            speedup_arrow_texture: self.data_image(renet_protocol::data::IMAGE_SPEEDUP_ARROW),
            time_get: (renet_net::time::time_get() as i128 * 1_000_000_000
                / renet_net::time::time_freq() as i128) as i64,
        }
    }

    /// Runs `f` with `RenderMap()` (the editor's `CRenderMap`).
    pub(crate) fn with_render_map<R>(
        &mut self,
        ui: &mut UiCtx<'_>,
        f: impl FnOnce(&mut RenderMap<'_>) -> R,
    ) -> R {
        let config = self.render_config();
        let mut rm = RenderMap {
            graphics: ui.gfx,
            text: ui.text,
            config: &config,
        };
        f(&mut rm)
    }

    /// Runs `f` with the client lent to the editor.
    fn with_client<R>(&mut self, client: &mut Client, f: impl FnOnce(&mut Self) -> R) -> R {
        self.client = client as *mut Client;
        self.env.global_time.set(client.global_time());
        let r = f(self);
        self.client = std::ptr::null_mut();
        r
    }

    /// Runs `f` with the editor's UI and its frame pieces.
    fn with_ui<R>(&mut self, f: impl FnOnce(&mut Self, &mut UiCtx<'_>) -> R) -> R {
        let mut ui = self.ui.take().expect("editor UI in use");
        let gfx_rc = self.graphics.clone();
        let text_rc = self.text.clone();
        let mut input: Box<dyn EngineInput> =
            std::mem::replace(&mut self.client().input, Box::new(HeadlessInput::default()));
        let ui_client = EditorUiClient {
            global_time: self.client().global_time(),
            render_frame_time: self.client().render_frame_time(),
        };
        let r = {
            let mut gfx = gfx_rc.borrow_mut();
            let mut text = text_rc.borrow_mut();
            {
                let c = self.client().config();
                ui.config = renet_ui::UiConfig {
                    ui_mousesens: c.ui_mousesens,
                    ui_controller_sens: c.ui_controller_sens,
                    ui_smooth_scroll_time: c.ui_smooth_scroll_time,
                    cl_back_button: c.cl_back_button,
                    cl_back_button_x: c.cl_back_button_x,
                    cl_back_button_y: c.cl_back_button_y,
                };
            }
            let mut ui_input = EditorUiInput(&mut *input);
            let gfx_ptr: *mut Graphics = &mut *gfx;
            let mut uictx = ui.ctx(&mut gfx, &mut text, &mut ui_input, &ui_client);
            // SAFETY: the map loader reaches the graphics through this
            // pointer only while `f` does not use `uictx.gfx`.
            crate::env::with_lent_graphics(unsafe { &mut *gfx_ptr }, || f(self, &mut uictx))
        };
        self.client().input = input;
        self.ui = Some(ui);
        self.env
            .process_pending_unloads(&mut self.graphics.borrow_mut());
        r
    }

    // ---- IEditor ---------------------------------------------------------

    /// `OnUpdate`.
    pub fn on_update(&mut self, client: &mut Client) {
        self.with_client(client, |ed| {
            // `Input()->CursorRelative` and `Input()->ConsumeEvents`
            let cursor = ed.client().input.cursor_relative();
            let mut events = Vec::new();
            ed.client().input.state().consume_events(|e| {
                events.push(InputEvent {
                    flags: e.flags,
                    key: e.key,
                    input_count: e.input_count,
                    text: e.text.clone(),
                })
            });
            ed.with_ui(|ed, ui| {
                ed.container_panned_last = ed.container_panned;

                // handle mouse movement
                let cursor = cursor.map(|(x, y, ty)| {
                    let ty = match ty {
                        renet_client::CursorType::Mouse => CursorType::Mouse,
                        renet_client::CursorType::Joystick => CursorType::Joystick,
                    };
                    (x, y, ty)
                });
                if let Some((mut x, mut y, ty)) = cursor {
                    ui.ui.convert_mouse_move(&mut x, &mut y, ty);
                    let mut rel = Vec2::new(x, y);
                    ed.mouse_axis_lock(ui, &mut rel);
                    ui.on_cursor_move(rel.x, rel.y);
                }

                // handle key presses
                for e in &events {
                    ed.on_input(ui, e);
                }

                ed.update_mouse_world(ui);
                ed.layer_selector_update_hovered_tiles(ui);
                ed.handle_autosave();
                ed.handle_writer_finish_jobs(ui);
            });
        });
    }

    /// `OnInput`.
    pub(crate) fn on_input(&mut self, ui: &mut UiCtx<'_>, event: &InputEvent) {
        if self.dialog == DIALOG_NONE && LineInput::active_input().is_none() && event.key == KEY_F1
        {
            if event.flags & renet_ui::input::FLAG_PRESS != 0
                && event.flags & renet_ui::input::FLAG_REPEAT == 0
            {
                self.qa_call(ui, crate::quick_actions::QuickAction::ShowHelp);
            }
            return;
        }

        // `m_vComponents[i].OnInput(Event)`
        if self.prompt_on_input(ui) && (event.flags & !renet_ui::input::FLAG_RELEASE) != 0 {
            return;
        }
        if self.font_typer_on_input(ui, event)
            && (event.flags & !renet_ui::input::FLAG_RELEASE) != 0
        {
            return;
        }
        ui.on_input(event);
    }

    /// `OnRender`.
    pub fn on_render(&mut self, client: &mut Client) {
        self.with_client(client, |ed| {
            ed.with_ui(|ed, ui| {
                ui.ui.set_mouse_slow(false);

                // toggle gui
                if ed.dialog == DIALOG_NONE
                    && LineInput::active_input().is_none()
                    && !ui.input.modifier_is_pressed()
                    && !ui.input.shift_is_pressed()
                    && ui.input.key_press(KEY_TAB)
                {
                    ed.gui_active = !ed.gui_active;
                }

                if ui.input.key_press(KEY_F10) {
                    ed.show_mouse_pointer = false;
                }

                let now = ed.global_time();
                let ev = &mut ed.map_mut().ed.envelope_evaluator;
                if ev.animate {
                    ev.animate_time = now - ev.animate_start;
                }

                ed.ui_got_context = None;
                ui.ui.start_check();

                ui.update();

                ui.do_back_button();

                for e in std::mem::take(&mut ed.pending_file_dialog_errors) {
                    ed.show_file_dialog_error(ui, &e);
                }

                ed.render(ui);

                ed.reset_mouse_delta_world();

                if ui.input.key_press(KEY_F10) {
                    ui.gfx.take_screenshot(None);
                    ed.show_mouse_pointer = true;
                }

                if ed.config().debug != 0 {
                    let h = ui.screen().h;
                    ui.debug_render(2.0, h - 27.0);
                }

                ui.ui.finish_check();
                ui.ui.clear_hotkeys();

                LineInput::render_candidates(ui.gfx, ui.text, ui.input);

                #[cfg(debug_assertions)]
                ed.map().check_integrity();
            });
            // `Input()->Clear()`
            ed.client().input.state_mut().clear();
        });
    }

    /// `OnActivate`.
    pub fn on_activate(&mut self) {
        self.mentions = 0;
        self.ingame_moved = false;
    }

    /// `OnWindowResize`.
    pub fn on_window_resize(&mut self, client: &mut Client) {
        self.with_client(client, |ed| ed.with_ui(|_, ui| ui.on_window_resize()));
    }

    /// `OnClose`.
    pub fn on_close(&mut self) {
        self.color_pipette_active = false;

        if self.toolbar_preview_sound >= 0 {
            let s = self.sound.borrow();
            if s.is_playing(self.toolbar_preview_sound) {
                s.pause(self.toolbar_preview_sound);
            }
        }
        self.file_browser_on_editor_close();
    }

    /// `HasUnsavedData`.
    pub fn has_unsaved_data(&self) -> bool {
        self.maps.iter().any(|m| m.modified())
    }

    /// `UpdateMentions`.
    pub fn update_mentions(&mut self) {
        self.mentions += 1;
    }

    /// `ResetMentions`.
    pub fn reset_mentions(&mut self) {
        self.mentions = 0;
    }

    /// `OnIngameMoved`.
    pub fn on_ingame_moved(&mut self) {
        self.ingame_moved = true;
    }

    /// `ResetIngameMoved`.
    pub fn reset_ingame_moved(&mut self) {
        self.ingame_moved = false;
    }

    /// `HandleMapDrop`.
    pub fn handle_map_drop(
        &mut self,
        client: &mut Client,
        filename: &str,
        storage_type: i32,
    ) -> bool {
        self.with_client(client, |ed| {
            ed.with_ui(|ed, ui| {
                ed.on_dialog_close();
                ed.load(ui, filename, storage_type)
            })
        })
    }

    /// `OnDialogClose`.
    pub(crate) fn on_dialog_close(&mut self) {
        self.dialog = DIALOG_NONE;
        self.close_map_after_save = false;
    }

    /// `Load`.
    /// `LoadIngameMap`.
    pub(crate) fn load_ingame_map(&mut self, ui: &mut UiCtx<'_>) {
        let path = self
            .client()
            .map()
            .get()
            .map(|m| m.path().to_owned())
            .unwrap_or_default();

        if self.load(ui, &path, renet_engine::storage::TYPE_SAVE) {
            self.map_mut().valid_save_filename = !path.starts_with("downloadedmaps/");
        } else {
            self.load(ui, &path, renet_engine::storage::TYPE_ALL);
            self.map_mut().valid_save_filename = false;
        }

        let center = self.ingame_camera_center;
        self.set_world_offset(center);
    }

    pub(crate) fn load(&mut self, ui: &mut UiCtx<'_>, filename: &str, storage_type: i32) -> bool {
        self.reset(ui);
        let mut new_map = Box::new(EditorMap::new(&self.env));
        let mut errors = Vec::new();
        let result = new_map.load(filename, storage_type, &mut |e: &str| {
            errors.push(e.to_string())
        });
        for e in &errors {
            self.show_file_dialog_error(ui, e);
            log::error!(target: "editor/load", "{e}");
        }
        if result {
            self.maps.push(new_map);
            self.selected_map = self.maps.len() - 1;
            self.map_tabs_reveal_selected = true;
            self.update_map_display_names();

            // `OnMapLoad` of the components
            self.proof_mode_init_menu_background_positions();
            self.map_settings_backend_on_map_load();

            log::info!(target: "editor/load", "Loaded map '{}'", self.map().filename);
        }
        result
    }

    /// `Save`.
    pub(crate) fn save(&mut self, ui: &mut UiCtx<'_>, filename: &str) -> bool {
        if self.is_saving(filename) {
            return false;
        }
        let mut errors = Vec::new();
        let job = self
            .map_mut()
            .save(filename, &mut |e: &str| errors.push(e.to_string()));
        for e in &errors {
            self.show_file_dialog_error(ui, e);
            log::error!(target: "editor/save", "{e}");
        }
        match job {
            Some(job) => {
                self.start_writer_finish_job(job);
                true
            }
            None => false,
        }
    }

    /// `Engine()->AddJob(pWriterFinishJob)` and `m_WriterFinishJobs.push_back`.
    pub(crate) fn start_writer_finish_job(&mut self, mut job: DataFileWriterFinishJob) {
        let done = Arc::new(Mutex::new(None));
        let real_filename = job.real_filename.clone();
        let storage = self.env.storage.clone();
        let done2 = done.clone();
        std::thread::spawn(move || {
            job.run(&storage);
            *done2.lock().unwrap() = Some(job.error_message.clone());
        });
        self.writer_finish_jobs.push_back(WriterFinishJob {
            real_filename,
            done,
        });
    }

    /// `IsSaving`.
    pub(crate) fn is_saving(&self, filename: &str) -> bool {
        self.writer_finish_jobs
            .iter()
            .any(|j| j.real_filename == filename)
    }

    /// `HandleWriterFinishJobs`.
    fn handle_writer_finish_jobs(&mut self, ui: &mut UiCtx<'_>) {
        let Some(job) = self.writer_finish_jobs.front() else {
            return;
        };
        let Some(error) = job.done.lock().unwrap().clone() else {
            return;
        };
        let job = self.writer_finish_jobs.pop_front().unwrap();

        if !error.is_empty() {
            self.show_file_dialog_error(ui, &error);
            return;
        }

        if let Some(index) = self
            .maps
            .iter()
            .position(|m| m.filename == job.real_filename)
            && self.maps[index].shared.close_on_save.get()
        {
            assert!(
                !self.maps[index].modified(),
                "Map to be closed was modified, should be prevented in OnModify"
            );
            self.close_map(ui, index, false);
        }

        // send rcon.. if we can
        let client = self.client();
        if client.rcon_authed() && self.config().ed_auto_map_reload != 0 {
            let local = renet_net::addr::net_addr_is_local(&client.server_address());
            if local {
                let base = renet_map::datafile::fs_filename(&job.real_filename);
                let map_name = base.strip_suffix(".map").unwrap_or(base).to_string();
                if client.server_info().map == map_name {
                    client.rcon("hot_reload");
                }
            }
        }
    }

    /// `HandleAutosave`.
    fn handle_autosave(&mut self) {
        let time = self.global_time();
        let last_autosave_update_time = self.last_autosave_update_time;
        self.last_autosave_update_time = time;

        if self.config().ed_autosave_interval == 0 {
            return; // autosave disabled
        }

        let interval = self.config().ed_autosave_interval;
        let autosave_max = self.config().ed_autosave_max;
        let mut jobs = Vec::new();
        for map in &mut self.maps {
            let shared = &map.shared;
            if !shared.modified_auto.get() || shared.last_modified_time.get() < 0.0 {
                continue; // no unsaved changes
            }

            // Add time to autosave timer if the editor was disabled for more than 10 seconds,
            // to prevent autosave from immediately activating when the editor is activated
            // after being deactivated for some time.
            if last_autosave_update_time >= 0.0 && time - last_autosave_update_time > 10.0 {
                shared
                    .last_save_time
                    .set(shared.last_save_time.get() + (time - last_autosave_update_time));
            }

            // Check if autosave timer has expired.
            if shared.last_save_time.get() >= time - interval as f32 * 60.0 {
                continue;
            }

            let mut errors = Vec::new();
            if let Some(job) =
                map.perform_autosave(autosave_max, &mut |e: &str| errors.push(e.to_string()))
            {
                jobs.push(job);
            }
            for e in errors {
                log::error!(target: "editor/autosave", "{e}");
            }
        }
        for job in jobs {
            self.start_writer_finish_job(job);
        }
    }

    /// `UpdateMapDisplayNames`.
    pub(crate) fn update_map_display_names(&mut self) {
        use std::collections::HashMap;
        let mut occurrences: HashMap<String, i32> = HashMap::new();
        for map in &self.maps {
            *occurrences.entry(map.filename.clone()).or_insert(0) += 1;
        }
        let mut counts: HashMap<String, i32> = HashMap::new();
        for map in &mut self.maps {
            if map.filename.is_empty() {
                map.display_name = "Unnamed".to_string();
                map.autosave_name = "unnamed".to_string();
            } else {
                let base = renet_map::datafile::fs_filename(&map.filename);
                let stem = match base.rfind('.') {
                    Some(dot) if dot > 0 => &base[..dot],
                    _ => base,
                };
                map.display_name = stem.to_string();
                map.autosave_name = map.display_name.clone();
            }
            if occurrences[&map.filename] <= 1 {
                continue;
            }

            let count = counts.entry(map.filename.clone()).or_insert(0);
            *count += 1;
            map.display_name = crate::mapitems::layer::str_copy_sized(
                &format!("{} ({})", map.display_name, *count),
                512,
            );
            map.autosave_name = crate::mapitems::layer::str_copy_sized(
                &format!("{}_{:02}", map.autosave_name, *count),
                512,
            );
        }
    }

    /// `Reset` without the UI parts (used before the UI exists).
    fn reset_state(&mut self) {
        self.toolbar_preview_sound = -1;
        self.container_panned = None;
        self.container_panned_last = None;
        self.active_envelope_preview = EnvelopePreview::None;
        self.quad_envelope_point_operation = QuadEnvelopePointOperation::None;
        self.render_layers_state.reset();
        self.envelope_editor.on_reset();
    }

    /// `Reset`.
    pub(crate) fn reset(&mut self, ui: &mut UiCtx<'_>) {
        ui.ui.close_popup_menus();
        ui.ui.set_active_item(None);
        self.reset_state();
    }

    /// `AddDefaultMap`.
    pub(crate) fn add_default_map(&mut self) {
        let mut new_map = Box::new(EditorMap::new(&self.env));
        new_map.create_default();
        self.maps.push(new_map);
        self.selected_map = self.maps.len() - 1;
        self.map_tabs_reveal_selected = true;
        self.update_map_display_names();
    }

    /// `CloseMap`.
    pub(crate) fn close_map(&mut self, ui: &mut UiCtx<'_>, index: usize, confirm: bool) {
        if self.is_saving(&self.maps[index].filename.clone()) {
            return;
        }

        if confirm && self.maps[index].modified() {
            if index != self.selected_map {
                self.selected_map = index;
                self.map_tabs_reveal_selected = true;
                self.reset(ui);
            }
            self.popup_event_type = POPEVENT_CLOSE_MAP;
            self.popup_event_activated = true;
            return;
        }

        if index == self.selected_map {
            self.reset(ui);
        }

        ui.ui.close_popup_menu(self.ids.popup_map_tab, false);
        self.maps.remove(index);
        if self.maps.is_empty() {
            self.add_default_map();
        } else {
            self.update_map_display_names();
            if self.selected_map > 0 && self.selected_map >= index {
                self.selected_map -= 1;
            }
        }
    }

    /// `ShowFileDialogError`.
    pub(crate) fn show_file_dialog_error(&mut self, ui: &mut UiCtx<'_>, message: &str) {
        let message = renet_console::cstr::copy_trunc_str(message, 1024);
        crate::popups::show_message_popup(self, ui, &message);
    }

    /// `MouseAxisLock`.
    fn mouse_axis_lock(&mut self, ui: &mut UiCtx<'_>, cursor_rel: &mut Vec2) {
        if ui.input.alt_is_pressed() {
            // only lock with the paint brush and inside editor map area to avoid duplicate Alt behavior
            if self.brush.borrow().is_empty() || ui.ui.hot_item() != Some(self.ids.map_view) {
                return;
            }

            let p = self.mouse_world_pos();
            let current_world_pos = Vec2::new(p.x / 32.0, p.y / 32.0);

            if self.mouse_axis_lock_state == AxisLock::Start {
                self.mouse_axis_initial_pos = current_world_pos;
                self.mouse_axis_lock_state = AxisLock::None;
                return; // delta would be 0, calculate it in next frame
            }

            let delta = Vec2::new(
                current_world_pos.x - self.mouse_axis_initial_pos.x,
                current_world_pos.y - self.mouse_axis_initial_pos.y,
            );

            // lock to axis if moved mouse by 1 block
            if self.mouse_axis_lock_state == AxisLock::None
                && (delta.x.abs() > 1.0 || delta.y.abs() > 1.0)
            {
                self.mouse_axis_lock_state = if delta.x.abs() > delta.y.abs() {
                    AxisLock::Horizontal
                } else {
                    AxisLock::Vertical
                };
            }

            if self.mouse_axis_lock_state == AxisLock::Horizontal {
                cursor_rel.y = 0.0;
            } else if self.mouse_axis_lock_state == AxisLock::Vertical {
                cursor_rel.x = 0.0;
            }
        } else {
            self.mouse_axis_lock_state = AxisLock::Start;
        }
    }

    /// `IsAllowPlaceUnusedTiles`.
    pub fn is_allow_place_unused_tiles(&self) -> bool {
        // explicit allow and implicit allow
        self.allow_place_unused_tiles != UnusedEntities::NotAllowed
    }

    // ---- textures --------------------------------------------------------

    fn lazy_texture(
        gfx: &mut Graphics,
        slot: &std::cell::Cell<TextureHandle>,
        file: &str,
    ) -> TextureHandle {
        if !slot.get().is_valid() {
            let flags = gfx.texture_load_flags();
            slot.set(gfx.load_texture(file, renet_engine::storage::TYPE_ALL, flags));
        }
        slot.get()
    }

    /// `GetEntitiesTexture`.
    pub(crate) fn entities_texture(&self, gfx: &mut Graphics) -> TextureHandle {
        Self::lazy_texture(gfx, &self.entities_texture, "editor/entities/DDNet.png")
    }
    /// `GetFrontTexture`.
    pub(crate) fn front_texture(&self, gfx: &mut Graphics) -> TextureHandle {
        Self::lazy_texture(gfx, &self.front_texture, "editor/front.png")
    }
    /// `GetTeleTexture`.
    pub(crate) fn tele_texture(&self, gfx: &mut Graphics) -> TextureHandle {
        Self::lazy_texture(gfx, &self.tele_texture, "editor/tele.png")
    }
    /// `GetSpeedupTexture`.
    pub(crate) fn speedup_texture(&self, gfx: &mut Graphics) -> TextureHandle {
        Self::lazy_texture(gfx, &self.speedup_texture, "editor/speedup.png")
    }
    /// `GetSwitchTexture`.
    pub(crate) fn switch_texture(&self, gfx: &mut Graphics) -> TextureHandle {
        Self::lazy_texture(gfx, &self.switch_texture, "editor/switch.png")
    }
    /// `GetTuneTexture`.
    pub(crate) fn tune_texture(&self, gfx: &mut Graphics) -> TextureHandle {
        Self::lazy_texture(gfx, &self.tune_texture, "editor/tune.png")
    }

    /// `Client()->GetDebugFont()`.
    pub(crate) fn debug_font_texture(&self, gfx: &mut Graphics) -> TextureHandle {
        if !self.debug_font.get().is_valid() {
            let t = gfx.load_texture("debug_font.png", renet_engine::storage::TYPE_ALL, 0);
            self.debug_font.set(t);
        }
        self.debug_font.get()
    }

    /// The id of the drag bar on `side`.
    pub(crate) fn drag_bar_id(&self, side: DragSide) -> UiId {
        self.drag_bar_ids[side as usize]
    }

    pub(crate) fn data_image(&self, id: i32) -> TextureHandle {
        self.data_images
            .get(id as usize)
            .copied()
            .unwrap_or_default()
    }
}
