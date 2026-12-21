//! Port of `quick_action.h` and `quick_actions.h`: the editor's named
//! actions (`CQuickAction`) with their labels, descriptions and callbacks.

use crate::file_browser::FileType;
use renet_engine::storage::{TYPE_ALL, TYPE_SAVE};
use renet_map::mapitems::{LAYERTYPE_QUADS, LAYERTYPE_SOUNDS, LAYERTYPE_TILES};
use renet_ui::{UiCtx, UiId};

use crate::editor::{Editor, EnvelopePreview, ExtraEditor, MODE_LAYERS, ShowTile};

/// A step of the port that is not done yet: logged once per call site.
#[macro_export]
macro_rules! todo_port {
    ($what:expr) => {{
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| log::warn!(target: "editor", "not ported yet: {}", $what));
    }};
}

macro_rules! quick_actions {
    ($($name:ident, $label:expr, $desc:expr;)*) => {
        /// `CQuickAction` instances (`m_QuickAction*`).
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum QuickAction {
            $($name,)*
        }

        impl QuickAction {
            pub const ALL: &'static [QuickAction] = &[$(QuickAction::$name,)*];

            /// `Label`.
            pub fn label(self) -> &'static str {
                match self {
                    $(QuickAction::$name => $label,)*
                }
            }

            /// `Description`.
            pub fn description(self) -> &'static str {
                match self {
                    $(QuickAction::$name => $desc,)*
                }
            }
        }
    };
}

quick_actions! {
    ShowHelp, "Show help", "[F1] Open the DDNet Wiki page for the map editor in a web browser.";
    Exit, "Exit", "[Escape] Exit from the editor.";
    BrushPicker, "Brush picker", "[Ctrl+Space, Hold Space] Toggle brush picker.";
    ToggleGrid, "Toggle grid", "[Ctrl+G] Toggle grid.";
    GameTilesAir, "Game tiles: Air", "Construct game tiles from this layer.";
    GameTilesHookable, "Game tiles: Hookable", "Construct game tiles from this layer.";
    GameTilesDeath, "Game tiles: Death", "Construct game tiles from this layer.";
    GameTilesUnhookable, "Game tiles: Unhookable", "Construct game tiles from this layer.";
    GameTilesHookthrough, "Game tiles: Hookthrough", "Construct game tiles from this layer.";
    GameTilesFreeze, "Game tiles: Freeze", "Construct game tiles from this layer.";
    GameTilesUnfreeze, "Game tiles: Unfreeze", "Construct game tiles from this layer.";
    GameTilesDeepFreeze, "Game tiles: Deep Freeze", "Construct game tiles from this layer.";
    GameTilesDeepUnfreeze, "Game tiles: Deep Unfreeze", "Construct game tiles from this layer.";
    GameTilesBlueCheckTele, "Game tiles: Blue Check Tele", "Construct game tiles from this layer.";
    GameTilesRedCheckTele, "Game tiles: Red Check Tele", "Construct game tiles from this layer.";
    GameTilesLiveFreeze, "Game tiles: Live Freeze", "Construct game tiles from this layer.";
    GameTilesLiveUnfreeze, "Game tiles: Live Unfreeze", "Construct game tiles from this layer.";
    AddGroup, "Add group", "Add a new group.";
    ResetZoom, "Reset zoom", "[Numpad*] Zoom to normal and remove editor offset.";
    ZoomOut, "Zoom out", "[Numpad-] Zoom out.";
    ZoomIn, "Zoom in", "[Numpad+] Zoom in.";
    Refocus, "Refocus", "[Home] Restore map focus.";
    GotoPosition, "Goto position", "Go to a specified coordinate point on the map.";
    Proof, "Proof", "Toggle proof borders. These borders represent the area that a player can see with default zoom.";
    AddTileLayer, "Add tile layer", "Create a new tile layer.";
    AddSwitchLayer, "Add switch layer", "Create a new switch layer.";
    AddTuneLayer, "Add tune layer", "Create a new tuning layer.";
    AddSpeedupLayer, "Add speedup layer", "Create a new speedup layer.";
    AddTeleLayer, "Add tele layer", "Create a new tele layer.";
    AddFrontLayer, "Add front layer", "Create a new item layer.";
    AddQuadsLayer, "Add quads layer", "Create a new quads layer.";
    AddSoundLayer, "Add sound layer", "Create a new sound layer.";
    NewMap, "New map", "[Ctrl+N] Create a new map.";
    Save, "Save", "[Ctrl+S] Save the current map.";
    SaveAs, "Save as", "[Ctrl+Shift+S] Save the current map under a new name.";
    SaveCopy, "Save copy", "[Ctrl+Shift+Alt+S] Save a copy of the current map under a new name.";
    LoadMap, "Load map", "[Ctrl+L] Open a map for editing.";
    LoadIngameMap, "Load ingame map", "[Ctrl+Shift+L] Open the current ingame map for editing.";
    AppendMap, "Append map", "[Ctrl+A] Open a map and add everything from that map to the current map.";
    CloseMap, "Close map", "[Ctrl+F4] Close the current map.";
    Envelopes, "Envelopes", "Toggle the envelope editor.";
    ServerSettings, "Server settings", "Toggle the server settings editor.";
    Undo, "Undo", "[Ctrl+Z] Undo the last action.";
    Redo, "Redo", "[Ctrl+Y] Redo the last undone action.";
    History, "History", "Toggle the editor history view.";
    AddImage, "Add image", "Load a new image to use in the map.";
    LayerPropAddImage, "Layer: add image", "Pick mapres image for currently selected layer.";
    ShowInfoOff, "Show info: Off", "Do not show tile information.";
    ShowInfoDec, "Show info: Dec", "[Ctrl+I] Show tile information.";
    ShowInfoHex, "Show info: Hex", "[Ctrl+Shift+I] Show tile information in hexadecimal.";
    PreviewQuadEnvelopes, "Preview quad envelopes", "Toggle previewing the paths of quads with a position envelope when a quad layer is selected.";
    DeleteLayer, "Delete layer", "Delete the layer.";
    Pipette, "Pipette", "[Ctrl+Shift+C] Color pipette. Pick a color from the screen by clicking on it.";
    MapDetails, "Map details", "Adjust the map details of the current map.";
    AddQuad, "Add quad", "[Ctrl+Q] Add a new quad.";
    AddSoundSource, "Add sound source", "[Ctrl+Q] Add a new sound source.";
    TestMapLocally, "Test map locally", "Run a local server with the current map and connect you to it.";
}

impl QuickAction {
    /// `LabelShort`: the part of the label after the first ": ".
    pub fn label_short(self) -> &'static str {
        let label = self.label();
        match label.find(": ") {
            Some(i) => &label[i + 2..],
            None => label,
        }
    }
}

/// The ids of the quick action objects (`&m_QuickAction*`, used as button
/// ids) and of their `m_ActionButtonId`.
pub struct QuickActionIds {
    ids: Vec<UiId>,
    button_ids: Vec<UiId>,
}

impl QuickActionIds {
    pub fn new() -> Self {
        QuickActionIds {
            ids: QuickAction::ALL
                .iter()
                .map(|_| UiId::new_unique())
                .collect(),
            button_ids: QuickAction::ALL
                .iter()
                .map(|_| UiId::new_unique())
                .collect(),
        }
    }

    /// `&m_QuickAction*`.
    pub fn id(&self, qa: QuickAction) -> UiId {
        self.ids[qa as usize]
    }

    /// `ActionButtonId`.
    pub fn action_button_id(&self, qa: QuickAction) -> UiId {
        self.button_ids[qa as usize]
    }
}

impl Default for QuickActionIds {
    fn default() -> Self {
        Self::new()
    }
}

impl Editor {
    /// `Call`.
    pub(crate) fn qa_call(&mut self, ui: &mut UiCtx<'_>, qa: QuickAction) {
        use QuickAction as Q;
        let now = self.global_time();
        let smooth = self.config().ed_smooth_zoom_time;
        match qa {
            Q::ShowHelp => self.show_help(ui),
            Q::Exit => self.exit(),
            Q::BrushPicker => self.show_picker_toggle = !self.show_picker_toggle,
            Q::ToggleGrid => {
                let g = &mut self.map_mut().ed.map_grid;
                g.grid_active = !g.grid_active;
            }
            Q::GameTilesAir
            | Q::GameTilesHookable
            | Q::GameTilesDeath
            | Q::GameTilesUnhookable
            | Q::GameTilesHookthrough
            | Q::GameTilesFreeze
            | Q::GameTilesUnfreeze
            | Q::GameTilesDeepFreeze
            | Q::GameTilesDeepUnfreeze
            | Q::GameTilesBlueCheckTele
            | Q::GameTilesRedCheckTele
            | Q::GameTilesLiveFreeze
            | Q::GameTilesLiveUnfreeze => {
                let op = match qa {
                    Q::GameTilesAir => 0,
                    Q::GameTilesHookable => 1,
                    Q::GameTilesDeath => 2,
                    Q::GameTilesUnhookable => 3,
                    Q::GameTilesHookthrough => 4,
                    Q::GameTilesFreeze => 5,
                    Q::GameTilesUnfreeze => 6,
                    Q::GameTilesDeepFreeze => 7,
                    Q::GameTilesDeepUnfreeze => 8,
                    Q::GameTilesBlueCheckTele => 9,
                    Q::GameTilesRedCheckTele => 10,
                    Q::GameTilesLiveFreeze => 11,
                    _ => 12,
                };
                // `FillGameTiles`
                if let Some(layer) = self.map().selected_layer_type(0, LAYERTYPE_TILES) {
                    self.fill_game_tiles(&layer, op);
                }
            }
            Q::AddGroup => self.add_group(),
            Q::ResetZoom => self.reset_zoom(),
            Q::ZoomOut => self
                .map_mut()
                .ed
                .map_view
                .zoom
                .scale_value(1.331, now, smooth),
            Q::ZoomIn => self
                .map_mut()
                .ed
                .map_view
                .zoom
                .scale_value(1.0 / 1.331, now, smooth),
            Q::Refocus => self.map_view_focus(),
            Q::GotoPosition => self.goto_position(ui),
            Q::Proof => self.proof_mode_toggle(),
            Q::AddTileLayer
            | Q::AddSwitchLayer
            | Q::AddTuneLayer
            | Q::AddSpeedupLayer
            | Q::AddTeleLayer
            | Q::AddFrontLayer
            | Q::AddQuadsLayer
            | Q::AddSoundLayer => self.add_layer_of_kind(qa),
            Q::NewMap => {
                self.reset(ui);
                self.add_default_map();
            }
            Q::Save => {
                if !self.map().filename.is_empty() && self.map().valid_save_filename {
                    let f = self.map().filename.clone();
                    Self::callback_save_map(self, ui, &f, TYPE_SAVE);
                } else {
                    self.show_file_dialog(
                        ui,
                        TYPE_SAVE,
                        FileType::Map,
                        "Save map",
                        "Save",
                        "maps",
                        "",
                        Self::callback_save_map,
                    );
                }
            }
            Q::SaveAs => {
                let name = self.map().autosave_name.clone();
                self.show_file_dialog(
                    ui,
                    TYPE_SAVE,
                    FileType::Map,
                    "Save map",
                    "Save as",
                    "maps",
                    &name,
                    Self::callback_save_map,
                );
            }
            Q::SaveCopy => {
                let name = self.map().autosave_name.clone();
                self.show_file_dialog(
                    ui,
                    TYPE_SAVE,
                    FileType::Map,
                    "Save map",
                    "Save copy",
                    "maps",
                    &name,
                    Self::callback_save_copy_map,
                );
            }
            Q::LoadMap => self.show_file_dialog(
                ui,
                TYPE_ALL,
                FileType::Map,
                "Load map",
                "Load",
                "maps",
                "",
                Self::callback_open_map,
            ),
            Q::AppendMap => self.show_file_dialog(
                ui,
                TYPE_ALL,
                FileType::Map,
                "Append map",
                "Append",
                "maps",
                "",
                Self::callback_append_map,
            ),
            Q::AddImage => self.show_add_image_dialog(ui),
            Q::LoadIngameMap => self.load_ingame_map(ui),
            Q::CloseMap => {
                let selected = self.selected_map;
                self.close_map(ui, selected, true);
            }
            Q::Envelopes => self.toggle_extra_editor(ExtraEditor::Envelopes),
            Q::ServerSettings => self.toggle_extra_editor(ExtraEditor::ServerSettings),
            Q::Undo => {
                self.history_undo(crate::history::HistoryType::Editor);
            }
            Q::Redo => {
                self.history_redo(crate::history::HistoryType::Editor);
            }
            Q::History => self.toggle_extra_editor(ExtraEditor::History),
            Q::LayerPropAddImage => self.layer_select_image(ui),
            Q::ShowInfoOff => self.show_tile_info = ShowTile::Off,
            Q::ShowInfoDec => self.show_tile_info = ShowTile::Decimal,
            Q::ShowInfoHex => self.show_tile_info = ShowTile::Hexadecimal,
            Q::PreviewQuadEnvelopes => {
                self.show_envelope_preview = !self.show_envelope_preview;
                self.active_envelope_preview = EnvelopePreview::None;
            }
            Q::DeleteLayer => self.delete_selected_layer(),
            Q::Pipette => self.color_pipette_active = !self.color_pipette_active,
            Q::MapDetails => self.map_details(ui),
            Q::AddQuad | Q::AddSoundSource => self.add_quad_or_sound(ui),
            Q::TestMapLocally => self.test_map_locally(ui),
        }
    }

    fn toggle_extra_editor(&mut self, e: ExtraEditor) {
        self.active_extra_editor = if self.active_extra_editor == e {
            ExtraEditor::None
        } else {
            e
        };
    }

    /// `Disabled`.
    pub(crate) fn qa_disabled(&self, qa: QuickAction) -> bool {
        use QuickAction as Q;
        let map = self.map();
        let selected_type = || map.selected_layer(0).map(|l| l.borrow().type_);
        let game_group_or =
            |has: bool| map.selected_group().is_none_or(|g| !g.borrow().game_group) || has;
        match qa {
            Q::BrushPicker => {
                self.mode != MODE_LAYERS
                    || map.selected_layers.len() != 1
                    || selected_type().is_none_or(|t| t != LAYERTYPE_TILES && t != LAYERTYPE_QUADS)
            }
            Q::GameTilesAir
            | Q::GameTilesHookable
            | Q::GameTilesDeath
            | Q::GameTilesUnhookable
            | Q::GameTilesHookthrough
            | Q::GameTilesFreeze
            | Q::GameTilesUnfreeze
            | Q::GameTilesDeepFreeze
            | Q::GameTilesDeepUnfreeze
            | Q::GameTilesBlueCheckTele
            | Q::GameTilesRedCheckTele
            | Q::GameTilesLiveFreeze
            | Q::GameTilesLiveUnfreeze => !self.can_fill_game_tiles(),
            Q::AddSwitchLayer => game_group_or(map.switch_layer().is_some()),
            Q::AddTuneLayer => game_group_or(map.tune_layer().is_some()),
            Q::AddSpeedupLayer => game_group_or(map.speedup_layer().is_some()),
            Q::AddTeleLayer => game_group_or(map.tele_layer().is_some()),
            Q::AddFrontLayer => game_group_or(map.front_layer().is_some()),
            Q::LoadIngameMap => {
                let state = self.client().state();
                state != renet_client::client::ClientState::Online
                    && state != renet_client::client::ClientState::DemoPlayback
            }
            Q::Undo => !map.history.editor.can_undo(),
            Q::Redo => !map.history.editor.can_redo(),
            Q::LayerPropAddImage => !self.is_non_game_tile_layer_selected(),
            Q::DeleteLayer => match map.selected_layer(0) {
                None => true,
                Some(l) => map
                    .game_layer()
                    .is_some_and(|g| std::rc::Rc::ptr_eq(&g, &l)),
            },
            Q::AddQuad => selected_type().is_some_and(|t| t != LAYERTYPE_QUADS),
            Q::AddSoundSource => selected_type().is_some_and(|t| t != LAYERTYPE_SOUNDS),
            _ => false,
        }
    }

    /// `Active`.
    pub(crate) fn qa_active(&self, qa: QuickAction) -> bool {
        use QuickAction as Q;
        match qa {
            Q::BrushPicker => self.show_picker_toggle,
            Q::ToggleGrid => self.map().ed.map_grid.grid_active,
            Q::Proof => self.proof_mode_is_enabled(),
            Q::ShowInfoOff => self.show_tile_info == ShowTile::Off,
            Q::ShowInfoDec => self.show_tile_info == ShowTile::Decimal,
            Q::ShowInfoHex => self.show_tile_info == ShowTile::Hexadecimal,
            Q::PreviewQuadEnvelopes => self.show_envelope_preview,
            Q::Pipette => self.color_pipette_active,
            _ => false,
        }
    }

    /// `Color`.
    pub(crate) fn qa_color(&self, qa: QuickAction) -> i32 {
        use QuickAction as Q;
        let extra = |e: ExtraEditor| {
            if self.show_picker {
                -1
            } else {
                (self.active_extra_editor == e) as i32
            }
        };
        match qa {
            Q::Envelopes => extra(ExtraEditor::Envelopes),
            Q::ServerSettings => extra(ExtraEditor::ServerSettings),
            Q::History => extra(ExtraEditor::History),
            _ => -1,
        }
    }

    /// `CanFillGameTiles`.
    pub(crate) fn can_fill_game_tiles(&self) -> bool {
        let Some(layer) = self.map().selected_tiles_layer() else {
            return false;
        };
        let layer = layer.borrow();
        if layer.is_entities_layer() {
            return false;
        }
        let map = self.map();
        let group = map.groups[map.selected_group as usize].borrow();
        // Game tiles can only be constructed if the layer is relative to the game layer
        group.offset_x % 32 == 0
            && group.offset_y % 32 == 0
            && group.parallax_x == 100
            && group.parallax_y == 100
    }

    /// `IsNonGameTileLayerSelected`.
    pub(crate) fn is_non_game_tile_layer_selected(&self) -> bool {
        let Some(layer) = self.map().selected_layer(0) else {
            return false;
        };
        let layer = layer.borrow();
        if layer.type_ != LAYERTYPE_TILES {
            return false;
        }
        let t = layer.tiles().unwrap();
        !(t.has_game || t.has_front || t.has_switch || t.has_tele || t.has_speedup || t.has_tune)
    }

    /// `ShowHelp`.
    pub(crate) fn show_help(&mut self, ui: &mut UiCtx<'_>) {
        let link = "https://wiki.ddnet.org/wiki/Mapping";
        if !self.client().view_link(link) {
            self.show_file_dialog_error(
                ui,
                &format!("Failed to open the link '{link}' in the default web browser."),
            );
        }
    }

    /// `Exit`.
    pub(crate) fn exit(&mut self) {
        if self.has_unsaved_data() {
            self.popup_event_type = crate::editor::POPEVENT_EXIT;
            self.popup_event_activated = true;
        } else {
            self.on_close();
            self.config_mut().cl_editor = 0;
        }
    }
}
