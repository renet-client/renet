//! Port of `editor_action.h`, `editor_history.{h,cpp}` and the first part
//! of `editor_actions.{h,cpp}` (the tile, layer, group and quad actions).
//!
//! The C++ actions keep a back pointer to their map (`CMapObject`) and are
//! shared through `std::shared_ptr`. Here an action is a boxed trait object
//! that is handed the editor when it is undone or redone: the history it
//! lives in belongs to the editor's current map, which is the `Map()` of
//! every action in it (undo and redo only ever run on the current map).

use std::collections::VecDeque;

use renet_graphics::{ColorRgba, Corners};
use renet_map::mapitems::{Quad, SoundSource};
use renet_text::TEXTALIGN_ML;
use renet_ui::{ListBox, UiCtx, UiId, UiRect};

use crate::editor::{Editor, ExtraEditor};
use crate::mapitems::layer::{
    LayerKind, LayerRef, SpecialTileData, SpecialTileStateChange, TileStateChange,
    TileStateChangeHistory, TilesSpecial,
};
use crate::mapitems::layer_group::GroupRef;
use crate::mapitems::map::EditorMap;

/// `IEditorAction`.
pub trait EditorAction {
    fn undo(&mut self, ed: &mut Editor);
    fn redo(&mut self, ed: &mut Editor);
    fn is_empty(&self) -> bool {
        false
    }
    /// `DisplayText` (`char m_aDisplayText[256]`).
    fn display_text(&self) -> &str;
}

pub type ActionBox = Box<dyn EditorAction>;

/// `str_format` into `m_aDisplayText[256]`.
pub(crate) fn display(s: String) -> String {
    renet_console::cstr::copy_trunc_str(&s, 256)
}

/// `CEditorHistory`.
#[derive(Default)]
pub struct EditorHistory {
    pub undo_actions: VecDeque<ActionBox>,
    pub redo_actions: VecDeque<ActionBox>,
    bulk_actions: Vec<ActionBox>,
    is_bulk: bool,
}

impl EditorHistory {
    /// `RecordAction(pAction, pDisplay)`.
    pub fn record_action_display(
        &mut self,
        action: ActionBox,
        display_text: Option<&str>,
        max_history: i32,
    ) {
        if self.is_bulk {
            self.bulk_actions.push(action);
            return;
        }

        self.redo_actions.clear();

        if self.undo_actions.len() as i32 >= max_history {
            self.undo_actions.pop_front();
        }

        match display_text {
            None => self.undo_actions.push_back(action),
            Some(d) => {
                self.undo_actions
                    .push_back(Box::new(ActionBulk::new(vec![action], Some(d), false)))
            }
        }
    }

    /// `CanUndo`.
    pub fn can_undo(&self) -> bool {
        !self.undo_actions.is_empty()
    }

    /// `CanRedo`.
    pub fn can_redo(&self) -> bool {
        !self.redo_actions.is_empty()
    }

    /// `Clear`.
    pub fn clear(&mut self) {
        self.undo_actions.clear();
        self.redo_actions.clear();
    }

    /// `BeginBulk`.
    pub fn begin_bulk(&mut self) {
        self.is_bulk = true;
        self.bulk_actions.clear();
    }

    /// `EndBulk(pDisplay)`.
    pub fn end_bulk(&mut self, display_text: Option<&str>, max_history: i32) {
        if !self.is_bulk {
            return;
        }
        self.is_bulk = false;

        // Record bulk action
        if !self.bulk_actions.is_empty() {
            let actions = std::mem::take(&mut self.bulk_actions);
            self.record_action_display(
                Box::new(ActionBulk::new(actions, display_text, true)),
                None,
                max_history,
            );
        }

        self.bulk_actions.clear();
    }

    /// `EndBulk(DisplayToUse)`.
    pub fn end_bulk_index(&mut self, display_to_use: i32, max_history: i32) {
        let text = if display_to_use < 0 || display_to_use >= self.bulk_actions.len() as i32 {
            None
        } else {
            Some(
                self.bulk_actions[display_to_use as usize]
                    .display_text()
                    .to_owned(),
            )
        };
        self.end_bulk(text.as_deref(), max_history);
    }
}

/// `EHistoryType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HistoryType {
    #[default]
    Editor = 0,
    Envelope = 1,
    ServerSettings = 2,
}

/// `CEditorHistoryUiState`.
pub struct EditorHistoryUiState {
    pub history_type: HistoryType,
    pub list_boxes: [ListBox; 3],
    pub selected_action_indices: [i32; 3],
    pub history_type_button_ids: [UiId; 3],
    pub delete_button_id: UiId,
    pub base_action_button_id: UiId,
}

impl Default for EditorHistoryUiState {
    fn default() -> Self {
        EditorHistoryUiState {
            history_type: HistoryType::Editor,
            list_boxes: [ListBox::new(), ListBox::new(), ListBox::new()],
            selected_action_indices: [0; 3],
            history_type_button_ids: [UiId::new_unique(), UiId::new_unique(), UiId::new_unique()],
            delete_button_id: UiId::new_unique(),
            base_action_button_id: UiId::new_unique(),
        }
    }
}

/// The three histories of a map (`m_EditorHistory`,
/// `m_EnvelopeEditorHistory`, `m_ServerSettingsHistory`) and the UI state
/// of the history view.
#[derive(Default)]
pub struct MapHistories {
    pub editor: EditorHistory,
    pub envelope: EditorHistory,
    pub server_settings: EditorHistory,
    pub ui_state: EditorHistoryUiState,
}

impl MapHistories {
    pub fn get_mut(&mut self, t: HistoryType) -> &mut EditorHistory {
        match t {
            HistoryType::Editor => &mut self.editor,
            HistoryType::Envelope => &mut self.envelope,
            HistoryType::ServerSettings => &mut self.server_settings,
        }
    }

    pub fn get(&self, t: HistoryType) -> &EditorHistory {
        match t {
            HistoryType::Editor => &self.editor,
            HistoryType::Envelope => &self.envelope,
            HistoryType::ServerSettings => &self.server_settings,
        }
    }
}

impl Editor {
    fn max_history(&self) -> i32 {
        self.config().cl_editor_max_history
    }

    /// `Map()->m_*History.RecordAction(pAction)`.
    pub(crate) fn record_action(&mut self, t: HistoryType, action: ActionBox) {
        let max = self.max_history();
        self.map_mut()
            .history
            .get_mut(t)
            .record_action_display(action, None, max);
    }

    /// `RecordAction(pAction, pDisplay)`.
    pub(crate) fn record_action_display(
        &mut self,
        t: HistoryType,
        action: ActionBox,
        display_text: Option<&str>,
    ) {
        let max = self.max_history();
        self.map_mut()
            .history
            .get_mut(t)
            .record_action_display(action, display_text, max);
    }

    /// `Execute(pAction, pDisplay)`.
    pub(crate) fn execute_action(
        &mut self,
        t: HistoryType,
        mut action: ActionBox,
        display_text: Option<&str>,
    ) {
        action.redo(self);
        self.record_action_display(t, action, display_text);
    }

    pub(crate) fn begin_bulk(&mut self, t: HistoryType) {
        self.map_mut().history.get_mut(t).begin_bulk();
    }

    pub(crate) fn end_bulk(&mut self, t: HistoryType, display_text: Option<&str>) {
        let max = self.max_history();
        self.map_mut()
            .history
            .get_mut(t)
            .end_bulk(display_text, max);
    }

    pub(crate) fn end_bulk_index(&mut self, t: HistoryType, display_to_use: i32) {
        let max = self.max_history();
        self.map_mut()
            .history
            .get_mut(t)
            .end_bulk_index(display_to_use, max);
    }

    /// `CEditorHistory::Undo`.
    pub(crate) fn history_undo(&mut self, t: HistoryType) -> bool {
        let Some(mut action) = self.map_mut().history.get_mut(t).undo_actions.pop_back() else {
            return false;
        };
        action.undo(self);
        self.map_mut()
            .history
            .get_mut(t)
            .redo_actions
            .push_back(action);
        true
    }

    /// `CEditorHistory::Redo`.
    pub(crate) fn history_redo(&mut self, t: HistoryType) -> bool {
        let Some(mut action) = self.map_mut().history.get_mut(t).redo_actions.pop_back() else {
            return false;
        };
        action.redo(self);
        self.map_mut()
            .history
            .get_mut(t)
            .undo_actions
            .push_back(action);
        true
    }

    /// `ActiveHistory`.
    pub(crate) fn active_history(&self) -> HistoryType {
        match self.active_extra_editor {
            ExtraEditor::ServerSettings => HistoryType::ServerSettings,
            ExtraEditor::Envelopes => HistoryType::Envelope,
            _ => HistoryType::Editor,
        }
    }

    /// `RenderEditorHistory`.
    pub(crate) fn render_editor_history(&mut self, ui: &mut UiCtx<'_>, view: UiRect) {
        let ht = self.map().history.ui_state.history_type;
        let hti = ht as usize;
        let dialog_none = self.dialog == crate::editor::DIALOG_NONE;
        let popup_open = ui.is_popup_open();
        let list_active = {
            let state = &mut self.map_mut().history.ui_state;
            state.list_boxes[hti].set_active(dialog_none && !popup_open);
            state.list_boxes[hti].active()
        };

        let got_selection = {
            let m = self.map();
            let sel = m.history.ui_state.selected_action_indices[hti];
            list_active && sel >= 0 && (sel as usize) < m.settings.len()
        };

        let mut view = view;
        let (mut drag_bar, _) = view.h_split_top(22.0);
        drag_bar.y -= 2.0;
        drag_bar.w += 2.0;
        drag_bar.h += 4.0;
        let mut split = self.extra_editor_splits[ExtraEditor::History as usize];
        self.do_editor_drag_bar(
            ui,
            view,
            &drag_bar,
            crate::editor::DragSide::Top,
            &mut split,
            100.0,
            400.0,
        );
        self.extra_editor_splits[ExtraEditor::History as usize] = split;
        let tool_bar;
        (tool_bar, view) = view.h_split_top(20.0);
        let (_, list) = view.h_split_top(2.0);
        let mut tool_bar = tool_bar.h_margin(2.0);

        const HISTORY_TYPE_BTN_SIZE: f32 = 70.0;
        let (mut type_buttons, label) = tool_bar.v_split_left(3.0 * HISTORY_TYPE_BTN_SIZE);

        // history type buttons
        {
            let ids = self.map().history.ui_state.history_type_button_ids;
            let entries = [
                (
                    HistoryType::Editor,
                    "Editor",
                    "Show map editor history.",
                    Corners::L,
                ),
                (
                    HistoryType::Envelope,
                    "Envelope",
                    "Show envelope editor history.",
                    Corners::NONE,
                ),
                (
                    HistoryType::ServerSettings,
                    "Settings",
                    "Show server settings editor history.",
                    Corners::R,
                ),
            ];
            for (t, text, tooltip, corners) in entries {
                let button;
                (button, type_buttons) = type_buttons.v_split_left(HISTORY_TYPE_BTN_SIZE);
                if self.do_button_ex_default(
                    ui,
                    ids[t as usize],
                    text,
                    i32::from(ht == t),
                    &button,
                    renet_ui::BUTTONFLAG_LEFT,
                    Some(tooltip),
                    corners,
                ) != 0
                {
                    self.map_mut().history.ui_state.history_type = t;
                }
            }
        }

        let (_, label) = label.v_split_left(8.0);
        let _ = &mut drag_bar;
        let info_props = renet_ui::LabelProperties {
            max_width: tool_bar.w - 60.0,
            ellipsis_at_end: true,
            ..Default::default()
        };
        ui.do_label(
            &label,
            "Editor history. Click on an action to undo all actions above.",
            10.0,
            TEXTALIGN_ML,
            &info_props,
        );

        // delete button
        let button;
        (tool_bar, button) = tool_bar.v_split_right(25.0);
        let _ = tool_bar.v_split_right(5.0);
        let (has_actions, delete_id) = {
            let m = self.map();
            let h = m.history.get(ht);
            (
                !h.undo_actions.is_empty() || !h.redo_actions.is_empty(),
                m.history.ui_state.delete_button_id,
            )
        };
        if self.do_button_font_icon(
            ui,
            delete_id,
            renet_ui::font_icon::TRASH,
            if has_actions { 0 } else { -1 },
            &button,
            renet_ui::BUTTONFLAG_LEFT,
            Some("Clear the history."),
            Corners::ALL,
            9.0,
        ) != 0
            || (got_selection
                && renet_ui::LineInput::active_input().is_none()
                && dialog_none
                && ui.consume_hotkey(renet_ui::HOTKEY_DELETE))
        {
            let m = self.map_mut();
            m.history.get_mut(ht).clear();
            m.history.ui_state.selected_action_indices[hti] = 0;
        }

        // actions list
        let (redo_size, undo_size, texts_redo, texts_undo, ids_redo, ids_undo, base_id) = {
            let m = self.map();
            let h = m.history.get(ht);
            (
                h.redo_actions.len() as i32,
                h.undo_actions.len() as i32,
                h.redo_actions
                    .iter()
                    .map(|a| a.display_text().to_owned())
                    .collect::<Vec<_>>(),
                h.undo_actions
                    .iter()
                    .map(|a| a.display_text().to_owned())
                    .collect::<Vec<_>>(),
                h.redo_actions
                    .iter()
                    .map(|a| UiId::of(&**a))
                    .collect::<Vec<_>>(),
                h.undo_actions
                    .iter()
                    .map(|a| UiId::of(&**a))
                    .collect::<Vec<_>>(),
                m.history.ui_state.base_action_button_id,
            )
        };
        let selected_action_index = redo_size;
        self.map_mut().history.ui_state.selected_action_indices[hti] = selected_action_index;

        let mut list_box = std::mem::replace(
            &mut self.map_mut().history.ui_state.list_boxes[hti],
            ListBox::new(),
        );
        list_box.do_start(
            ui,
            15.0,
            redo_size + undo_size,
            1,
            3,
            selected_action_index,
            Some(&list),
            true,
            Corners::ALL,
            false,
        );

        for i in 0..redo_size {
            let item = list_box.do_next_item(
                ui,
                ids_redo[i as usize],
                selected_action_index >= 0 && selected_action_index == i,
                5.0,
            );
            if !item.visible {
                continue;
            }

            let label = item.rect.v_margin(5.0);
            let props = renet_ui::LabelProperties {
                max_width: label.w,
                ellipsis_at_end: true,
                ..Default::default()
            };
            ui.text.set_text_color(ColorRgba::new(0.5, 0.5, 0.5, 1.0));
            ui.text
                .set_text_outline_color(renet_text::DEFAULT_TEXT_OUTLINE_COLOR);
            ui.do_label(&label, &texts_redo[i as usize], 10.0, TEXTALIGN_ML, &props);
            ui.text.set_text_color(renet_text::DEFAULT_TEXT_COLOR);
        }

        for i in 0..undo_size {
            let idx = (undo_size - i - 1) as usize;
            let item = list_box.do_next_item(
                ui,
                ids_undo[idx],
                selected_action_index >= redo_size && selected_action_index == i + redo_size,
                5.0,
            );
            if !item.visible {
                continue;
            }

            let label = item.rect.v_margin(5.0);
            let props = renet_ui::LabelProperties {
                max_width: label.w,
                ellipsis_at_end: true,
                ..Default::default()
            };
            ui.do_label(&label, &texts_undo[idx], 10.0, TEXTALIGN_ML, &props);
        }

        {
            // Base action "Loaded map" that cannot be undone
            let item = list_box.do_next_item(
                ui,
                base_id,
                selected_action_index == redo_size + undo_size,
                5.0,
            );
            if item.visible {
                let label = item.rect.v_margin(5.0);
                ui.label(&label, "Loaded map", 10.0, TEXTALIGN_ML);
            }
        }

        let new_selected = list_box.do_end(ui);
        self.map_mut().history.ui_state.list_boxes[hti] = list_box;
        if selected_action_index != new_selected {
            // Figure out if we should undo or redo some actions
            // Undo everything until the selected index
            if new_selected > selected_action_index {
                for _ in 0..(new_selected - selected_action_index) {
                    self.history_undo(ht);
                }
            } else {
                for _ in 0..(selected_action_index - new_selected) {
                    self.history_redo(ht);
                }
            }
            self.map_mut().history.ui_state.selected_action_indices[hti] = new_selected;
        }
    }
}

// ---------------------------------------------------------------------------
// Actions

/// `CEditorActionLayerBase`: the group and layer indices and the layer.
pub(crate) struct LayerBase {
    pub(crate) group_index: i32,
    pub(crate) layer_index: i32,
    pub(crate) layer: LayerRef,
}

impl LayerBase {
    pub(crate) fn new(map: &EditorMap, group_index: i32, layer_index: i32) -> Self {
        let layer = map.groups[group_index as usize].borrow().layers[layer_index as usize].clone();
        LayerBase {
            group_index,
            layer_index,
            layer,
        }
    }
}

fn group_at(map: &EditorMap, index: i32) -> GroupRef {
    map.groups[index as usize].clone()
}

/// Writes a recorded special tile state back into a physics layer (the
/// assignments of `CEditorBrushDrawAction::Apply`).
fn apply_special_data(layer: &LayerRef, x: i32, y: i32, data: SpecialTileData) {
    let mut l = layer.borrow_mut();
    let LayerKind::Tiles(t) = &mut l.kind else {
        return;
    };
    let index = (y * t.width + x) as usize;
    match &mut t.special {
        TilesSpecial::Speedup(s) => {
            s.speedup_tiles[index].force = data.force as _;
            s.speedup_tiles[index].max_speed = data.max_speed as _;
            s.speedup_tiles[index].angle = data.angle as _;
            s.speedup_tiles[index].type_ = data.type_ as _;
        }
        TilesSpecial::Tele(s) => {
            s.tele_tiles[index].number = data.number as _;
            s.tele_tiles[index].type_ = data.type_ as _;
        }
        TilesSpecial::Switch(s) => {
            s.switch_tiles[index].number = data.number as _;
            s.switch_tiles[index].type_ = data.type_ as _;
            s.switch_tiles[index].flags = data.flags as _;
            s.switch_tiles[index].delay = data.delay as _;
        }
        TilesSpecial::Tune(s) => {
            s.tune_tiles[index].number = data.number as _;
            s.tune_tiles[index].type_ = data.type_ as _;
        }
        _ => return,
    }
    t.tiles[index].index = data.index as u8;
}

fn take_special_history(layer: &LayerRef) -> TileStateChangeHistory<SpecialTileStateChange> {
    let mut l = layer.borrow_mut();
    let LayerKind::Tiles(t) = &mut l.kind else {
        return Default::default();
    };
    match &mut t.special {
        TilesSpecial::Tele(s) => std::mem::take(&mut s.history),
        TilesSpecial::Speedup(s) => std::mem::take(&mut s.history),
        TilesSpecial::Switch(s) => std::mem::take(&mut s.history),
        TilesSpecial::Tune(s) => std::mem::take(&mut s.history),
        _ => Default::default(),
    }
}

/// `CEditorBrushDrawAction`.
pub struct BrushDrawAction {
    group: i32,
    tile_changes: Vec<(i32, TileStateChangeHistory<TileStateChange>)>,
    tele_tile_changes: TileStateChangeHistory<SpecialTileStateChange>,
    speedup_tile_changes: TileStateChangeHistory<SpecialTileStateChange>,
    switch_tile_changes: TileStateChangeHistory<SpecialTileStateChange>,
    tune_tile_changes: TileStateChangeHistory<SpecialTileStateChange>,
    total_tiles_drawn: i32,
    total_layers: i32,
    display_text: String,
}

impl BrushDrawAction {
    pub fn new(map: &EditorMap, group: i32) -> Self {
        let mut a = BrushDrawAction {
            group,
            tile_changes: Vec::new(),
            tele_tile_changes: Default::default(),
            speedup_tile_changes: Default::default(),
            switch_tile_changes: Default::default(),
            tune_tile_changes: Default::default(),
            total_tiles_drawn: 0,
            total_layers: 0,
            display_text: String::new(),
        };
        let layers = map.groups[group as usize].borrow().layers.clone();
        let is = |o: Option<LayerRef>, l: &LayerRef| o.is_some_and(|o| std::rc::Rc::ptr_eq(&o, l));
        for (k, layer) in layers.iter().enumerate() {
            if !matches!(layer.borrow().kind, LayerKind::Tiles(_)) {
                continue;
            }
            if is(map.tele_layer(), layer) {
                let h = take_special_history(layer);
                if !h.is_empty() {
                    a.tele_tile_changes = h;
                }
            } else if is(map.tune_layer(), layer) {
                let h = take_special_history(layer);
                if !h.is_empty() {
                    a.tune_tile_changes = h;
                }
            } else if is(map.switch_layer(), layer) {
                let h = take_special_history(layer);
                if !h.is_empty() {
                    a.switch_tile_changes = h;
                }
            } else if is(map.speedup_layer(), layer) {
                let h = take_special_history(layer);
                if !h.is_empty() {
                    a.speedup_tile_changes = h;
                }
            }

            let mut l = layer.borrow_mut();
            let t = l.tiles_mut().unwrap();
            if !t.tiles_history.is_empty() {
                a.tile_changes
                    .push((k as i32, std::mem::take(&mut t.tiles_history)));
                t.clear_history();
            }
        }

        a.set_infos(map);
        a.display_text = display(format!(
            "Brush draw (x{}) on {} layers",
            a.total_tiles_drawn, a.total_layers
        ));
        a
    }

    /// `SetInfos`.
    fn set_infos(&mut self, map: &EditorMap) {
        self.total_tiles_drawn = 0;
        self.total_layers = 0;

        // Process normal tiles
        for (layer, changes) in &self.tile_changes {
            let l = map.groups[self.group as usize].borrow().layers[*layer as usize].clone();
            self.total_layers += 1;
            if matches!(l.borrow().kind, LayerKind::Tiles(_)) {
                for line in changes.values() {
                    self.total_tiles_drawn += line.len() as i32;
                }
            }
        }

        for h in [
            &self.speedup_tile_changes,
            &self.tele_tile_changes,
            &self.switch_tile_changes,
            &self.tune_tile_changes,
        ] {
            for line in h.values() {
                self.total_tiles_drawn += line.len() as i32;
            }
        }

        self.total_layers += i32::from(!self.speedup_tile_changes.is_empty());
        self.total_layers += i32::from(!self.switch_tile_changes.is_empty());
        self.total_layers += i32::from(!self.tele_tile_changes.is_empty());
        self.total_layers += i32::from(!self.tune_tile_changes.is_empty());
    }

    fn apply(&self, map: &EditorMap, undo: bool) {
        // Process normal tiles
        for (layer, changes) in &self.tile_changes {
            let l = map.groups[self.group as usize].borrow().layers[*layer as usize].clone();
            let mut l = l.borrow_mut();
            if let Some(t) = l.tiles_mut() {
                for (y, line) in changes {
                    for (x, state) in line {
                        t.set_tile_ignore_history(
                            *x,
                            *y,
                            if undo { state.previous } else { state.current },
                        );
                    }
                }
            }
        }

        for (h, layer) in [
            (&self.speedup_tile_changes, map.speedup_layer()),
            (&self.tele_tile_changes, map.tele_layer()),
            (&self.switch_tile_changes, map.switch_layer()),
            (&self.tune_tile_changes, map.tune_layer()),
        ] {
            if h.is_empty() {
                continue;
            }
            let layer = layer.expect("physics layer of a recorded brush draw");
            for (y, line) in h {
                for (x, state) in line {
                    apply_special_data(
                        &layer,
                        *x,
                        *y,
                        if undo { state.previous } else { state.current },
                    );
                }
            }
        }
    }
}

impl EditorAction for BrushDrawAction {
    fn undo(&mut self, ed: &mut Editor) {
        self.apply(ed.map(), true);
    }
    fn redo(&mut self, ed: &mut Editor) {
        self.apply(ed.map(), false);
    }
    fn is_empty(&self) -> bool {
        self.tile_changes.is_empty()
            && self.speedup_tile_changes.is_empty()
            && self.switch_tile_changes.is_empty()
            && self.tele_tile_changes.is_empty()
            && self.tune_tile_changes.is_empty()
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `CEditorActionQuadPlace`.
pub struct ActionQuadPlace {
    base: LayerBase,
    brush: Vec<Quad>,
    display_text: String,
}

impl ActionQuadPlace {
    pub fn new(map: &EditorMap, group_index: i32, layer_index: i32, brush: Vec<Quad>) -> Self {
        let display_text = display(format!("Quad place (x{})", brush.len()));
        ActionQuadPlace {
            base: LayerBase::new(map, group_index, layer_index),
            brush,
            display_text,
        }
    }
}

impl EditorAction for ActionQuadPlace {
    fn undo(&mut self, ed: &mut Editor) {
        {
            let mut l = self.base.layer.borrow_mut();
            let q = l.quads_mut().unwrap();
            for _ in 0..self.brush.len() {
                q.quads.pop();
            }
        }
        ed.map().on_modify();
    }
    fn redo(&mut self, ed: &mut Editor) {
        {
            let mut l = self.base.layer.borrow_mut();
            let q = l.quads_mut().unwrap();
            q.quads.extend(self.brush.iter().cloned());
        }
        ed.map().on_modify();
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `CEditorActionSoundPlace`.
pub struct ActionSoundPlace {
    base: LayerBase,
    brush: Vec<SoundSource>,
    display_text: String,
}

impl ActionSoundPlace {
    pub fn new(
        map: &EditorMap,
        group_index: i32,
        layer_index: i32,
        brush: Vec<SoundSource>,
    ) -> Self {
        let display_text = display(format!("Sound place (x{})", brush.len()));
        ActionSoundPlace {
            base: LayerBase::new(map, group_index, layer_index),
            brush,
            display_text,
        }
    }
}

impl EditorAction for ActionSoundPlace {
    fn undo(&mut self, ed: &mut Editor) {
        {
            let mut l = self.base.layer.borrow_mut();
            let s = l.sounds_mut().unwrap();
            for _ in 0..self.brush.len() {
                s.sources.pop();
            }
        }
        ed.map().on_modify();
    }
    fn redo(&mut self, ed: &mut Editor) {
        {
            let mut l = self.base.layer.borrow_mut();
            let s = l.sounds_mut().unwrap();
            s.sources.extend(self.brush.iter().cloned());
        }
        ed.map().on_modify();
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `CEditorActionDeleteQuad`.
pub struct ActionDeleteQuad {
    base: LayerBase,
    quads_indices: Vec<i32>,
    deleted_quads: Vec<Quad>,
    display_text: String,
}

impl ActionDeleteQuad {
    pub fn new(map: &EditorMap, group_index: i32, layer_index: i32) -> Self {
        let base = LayerBase::new(map, group_index, layer_index);
        let mut quads_indices = map.selected_quads.clone();
        // make sure the indices are descending
        quads_indices.sort_by(|a, b| b.cmp(a));
        let deleted_quads = {
            let l = base.layer.borrow();
            let q = l.quads().unwrap();
            assert!(
                (quads_indices[0] as usize) < q.quads.len(),
                "Tried to delete quad with Id {}, while the layer only contains {} quads",
                quads_indices[0],
                q.quads.len()
            );
            assert!(
                *quads_indices.last().unwrap() >= 0,
                "Tried to delete quad with negative Id {}",
                quads_indices.last().unwrap()
            );
            quads_indices
                .iter()
                .map(|&i| q.quads[i as usize].clone())
                .collect::<Vec<_>>()
        };
        let display_text = display(format!("Delete quad (x{})", deleted_quads.len()));
        ActionDeleteQuad {
            base,
            quads_indices,
            deleted_quads,
            display_text,
        }
    }
}

impl EditorAction for ActionDeleteQuad {
    fn undo(&mut self, ed: &mut Editor) {
        {
            let mut l = self.base.layer.borrow_mut();
            let q = l.quads_mut().unwrap();
            // Quad indices are in descending order, so we add them back in ascending order
            for index_id in (0..self.quads_indices.len()).rev() {
                q.quads.insert(
                    self.quads_indices[index_id] as usize,
                    self.deleted_quads[index_id].clone(),
                );
            }
        }
        let m = ed.map_mut();
        m.selected_quads = self.quads_indices.clone();
        m.on_modify();
    }
    fn redo(&mut self, ed: &mut Editor) {
        {
            let mut l = self.base.layer.borrow_mut();
            let q = l.quads_mut().unwrap();
            // Quad indices are in descending order
            for &quad_id in &self.quads_indices {
                q.quads.remove(quad_id as usize);
            }
        }
        let m = ed.map_mut();
        m.selected_quads.clear();
        m.on_modify();
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `CEditorActionBulk`.
pub struct ActionBulk {
    actions: Vec<ActionBox>,
    reverse: bool,
    display_text: String,
}

impl ActionBulk {
    pub fn new(actions: Vec<ActionBox>, display_text: Option<&str>, reverse: bool) -> Self {
        // Assuming we only use bulk for actions of same type, if no display was provided
        let display_text = match display_text {
            None => {
                let base = actions[0].display_text();
                if actions.len() == 1 {
                    display(base.to_owned())
                } else {
                    display(format!("{} (x{})", base, actions.len()))
                }
            }
            Some(d) => display(d.to_owned()),
        };
        ActionBulk {
            actions,
            reverse,
            display_text,
        }
    }
}

impl EditorAction for ActionBulk {
    fn undo(&mut self, ed: &mut Editor) {
        if self.reverse {
            for a in self.actions.iter_mut().rev() {
                a.undo(ed);
            }
        } else {
            for a in self.actions.iter_mut() {
                a.undo(ed);
            }
        }
    }
    fn redo(&mut self, ed: &mut Editor) {
        for a in self.actions.iter_mut() {
            a.redo(ed);
        }
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `CEditorActionTileChanges`.
pub struct ActionTileChanges {
    base: LayerBase,
    changes: TileStateChangeHistory<TileStateChange>,
    display_text: String,
}

impl ActionTileChanges {
    pub fn new(
        map: &EditorMap,
        group_index: i32,
        layer_index: i32,
        action: &str,
        changes: TileStateChangeHistory<TileStateChange>,
    ) -> Self {
        // ComputeInfos
        let total_changes: usize = changes.values().map(|l| l.len()).sum();
        ActionTileChanges {
            base: LayerBase::new(map, group_index, layer_index),
            changes,
            display_text: display(format!("{} (x{})", action, total_changes)),
        }
    }

    fn apply(&self, ed: &mut Editor, undo: bool) {
        {
            let mut l = self.base.layer.borrow_mut();
            let t = l.tiles_mut().unwrap();
            for (y, line) in &self.changes {
                for (x, state) in line {
                    t.set_tile_ignore_history(
                        *x,
                        *y,
                        if undo { state.previous } else { state.current },
                    );
                }
            }
        }
        ed.map().on_modify();
    }
}

impl EditorAction for ActionTileChanges {
    fn undo(&mut self, ed: &mut Editor) {
        self.apply(ed, true);
    }
    fn redo(&mut self, ed: &mut Editor) {
        self.apply(ed, false);
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// Clears (`set` false) or sets the map's physics layer pointer that a
/// front/tele/speedup/switch/tune layer stands for.
fn set_physics_layer_pointer(map: &EditorMap, layer: &LayerRef, set: bool) {
    let l = layer.borrow();
    let LayerKind::Tiles(t) = &l.kind else {
        return;
    };
    let slot = if t.has_front {
        &map.shared.front_layer
    } else if t.has_tele {
        &map.shared.tele_layer
    } else if t.has_speedup {
        &map.shared.speedup_layer
    } else if t.has_switch {
        &map.shared.switch_layer
    } else if t.has_tune {
        &map.shared.tune_layer
    } else {
        return;
    };
    *slot.borrow_mut() = if set { Some(layer.clone()) } else { None };
}

/// `CEditorActionAddLayer`.
pub struct ActionAddLayer {
    base: LayerBase,
    display_text: String,
}

impl ActionAddLayer {
    pub fn new(map: &EditorMap, group_index: i32, layer_index: i32, duplicate: bool) -> Self {
        let base = LayerBase::new(map, group_index, layer_index);
        let display_text = display(format!(
            "{} {} layer in group {}",
            if duplicate { "Duplicate" } else { "New" },
            base.layer.borrow().type_name(),
            group_index
        ));
        ActionAddLayer { base, display_text }
    }
}

fn remove_layer(ed: &mut Editor, base: &LayerBase, via_delete_layer: bool) {
    let m = ed.map_mut();
    set_physics_layer_pointer(m, &base.layer, false);
    let group = group_at(m, base.group_index);
    let len = {
        let mut g = group.borrow_mut();
        if via_delete_layer {
            g.delete_layer(base.layer_index);
        } else {
            g.layers.remove(base.layer_index as usize);
        }
        g.collapse = false;
        g.layers.len() as i32
    };
    if base.layer_index >= len {
        m.select_layer(len - 1, base.group_index);
    }
    m.on_modify();
}

fn insert_layer(ed: &mut Editor, base: &LayerBase) {
    let m = ed.map_mut();
    set_physics_layer_pointer(m, &base.layer, true);
    let group = group_at(m, base.group_index);
    {
        let mut g = group.borrow_mut();
        g.layers
            .insert(base.layer_index as usize, base.layer.clone());
        g.collapse = false;
    }
    m.select_layer(base.layer_index, base.group_index);
    m.on_modify();
}

impl EditorAction for ActionAddLayer {
    fn undo(&mut self, ed: &mut Editor) {
        // Undo: remove layer from vector but keep it in case we want to add it back
        remove_layer(ed, &self.base, false);
    }
    fn redo(&mut self, ed: &mut Editor) {
        // Redo: add back the removed layer contained in this class
        insert_layer(ed, &self.base);
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `CEditorActionDeleteLayer`.
pub struct ActionDeleteLayer {
    base: LayerBase,
    display_text: String,
}

impl ActionDeleteLayer {
    pub fn new(map: &EditorMap, group_index: i32, layer_index: i32) -> Self {
        let base = LayerBase::new(map, group_index, layer_index);
        let display_text = display(format!(
            "Delete {} layer of group {}",
            base.layer.borrow().type_name(),
            group_index
        ));
        ActionDeleteLayer { base, display_text }
    }
}

impl EditorAction for ActionDeleteLayer {
    fn redo(&mut self, ed: &mut Editor) {
        // Redo: remove layer from vector but keep it in case we want to add it back
        remove_layer(ed, &self.base, true);
    }
    fn undo(&mut self, ed: &mut Editor) {
        // Undo: add back the removed layer contained in this class
        insert_layer(ed, &self.base);
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `CEditorActionGroup`.
pub struct ActionGroup {
    group_index: i32,
    delete: bool,
    group: GroupRef,
    display_text: String,
}

impl ActionGroup {
    pub fn new(map: &EditorMap, group_index: i32, delete: bool) -> Self {
        ActionGroup {
            group_index,
            delete,
            group: group_at(map, group_index),
            display_text: if delete {
                display(format!("Delete group {}", group_index))
            } else {
                "New group".to_owned()
            },
        }
    }

    fn add_back(&self, m: &mut EditorMap) {
        m.groups
            .insert(self.group_index as usize, self.group.clone());
        m.selected_group = self.group_index;
    }

    fn delete(&self, m: &mut EditorMap) {
        m.delete_group(self.group_index);
        m.selected_group = (self.group_index - 1).max(0);
    }
}

impl EditorAction for ActionGroup {
    fn undo(&mut self, ed: &mut Editor) {
        let m = ed.map_mut();
        if self.delete {
            // Undo: add back the group
            self.add_back(m);
            m.on_modify();
        } else {
            // Undo: delete the group
            self.delete(m);
        }
        m.on_modify();
    }
    fn redo(&mut self, ed: &mut Editor) {
        let m = ed.map_mut();
        if !self.delete {
            // Redo: add back the group
            self.add_back(m);
        } else {
            // Redo: delete the group
            self.delete(m);
        }
        m.on_modify();
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `EGroupProp`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GroupProp {
    Order = 0,
    PosX,
    PosY,
    ParaX,
    ParaY,
    UseClipping,
    ClipX,
    ClipY,
    ClipW,
    ClipH,
}

/// `CEditorActionEditGroupProp`.
pub struct ActionEditGroupProp {
    group_index: i32,
    prop: GroupProp,
    previous: i32,
    current: i32,
    display_text: String,
}

impl ActionEditGroupProp {
    pub fn new(group_index: i32, prop: GroupProp, previous: i32, current: i32) -> Self {
        const NAMES: [&str; 10] = [
            "order",
            "pos X",
            "pos Y",
            "para X",
            "para Y",
            "use clipping",
            "clip X",
            "clip Y",
            "clip W",
            "clip H",
        ];
        ActionEditGroupProp {
            group_index,
            prop,
            previous,
            current,
            display_text: display(format!(
                "Edit group {} {} property",
                group_index, NAMES[prop as usize]
            )),
        }
    }

    fn apply(&self, m: &EditorMap, value: i32) {
        {
            let group = group_at(m, self.group_index);
            let mut g = group.borrow_mut();
            match self.prop {
                GroupProp::PosX => g.offset_x = value,
                GroupProp::PosY => g.offset_y = value,
                GroupProp::ParaX => g.parallax_x = value,
                GroupProp::ParaY => g.parallax_y = value,
                GroupProp::UseClipping => g.use_clipping = value,
                GroupProp::ClipX => g.clip_x = value,
                GroupProp::ClipY => g.clip_y = value,
                GroupProp::ClipW => g.clip_w = value,
                GroupProp::ClipH => g.clip_h = value,
                GroupProp::Order => {}
            }
        }
        m.on_modify();
    }
}

impl EditorAction for ActionEditGroupProp {
    fn undo(&mut self, ed: &mut Editor) {
        let m = ed.map_mut();
        if self.prop == GroupProp::Order {
            m.selected_group = m.move_group(self.current, self.previous);
        } else {
            self.apply(m, self.previous);
        }
    }
    fn redo(&mut self, ed: &mut Editor) {
        let m = ed.map_mut();
        if self.prop == GroupProp::Order {
            m.selected_group = m.move_group(self.previous, self.current);
        } else {
            self.apply(m, self.current);
        }
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `ELayerProp`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayerProp {
    Group = 0,
    Order,
    Hq,
}

/// `CEditorActionEditLayerProp`.
pub struct ActionEditLayerProp {
    base: LayerBase,
    prop: LayerProp,
    previous: i32,
    current: i32,
    display_text: String,
}

impl ActionEditLayerProp {
    pub fn new(
        map: &EditorMap,
        group_index: i32,
        layer_index: i32,
        prop: LayerProp,
        previous: i32,
        current: i32,
    ) -> Self {
        const NAMES: [&str; 3] = ["group", "order", "HQ"];
        ActionEditLayerProp {
            base: LayerBase::new(map, group_index, layer_index),
            prop,
            previous,
            current,
            display_text: display(format!(
                "Edit layer {} in group {} {} property",
                layer_index, group_index, NAMES[prop as usize]
            )),
        }
    }

    fn apply(&self, m: &mut EditorMap, value: i32) {
        if self.prop == LayerProp::Group {
            let current_group = group_at(
                m,
                if value == self.previous {
                    self.current
                } else {
                    self.previous
                },
            );
            let previous_group = group_at(m, value);
            {
                let mut c = current_group.borrow_mut();
                c.layers.pop();
            }
            {
                let mut p = previous_group.borrow_mut();
                if value == self.previous {
                    p.layers
                        .insert(self.base.layer_index as usize, self.base.layer.clone());
                } else {
                    p.layers.push(self.base.layer.clone());
                }
            }
            m.selected_group = value;
            m.select_layer(self.base.layer_index, -1);
        } else if self.prop == LayerProp::Hq {
            self.base.layer.borrow_mut().flags = value;
        }

        m.on_modify();
    }
}

impl EditorAction for ActionEditLayerProp {
    fn undo(&mut self, ed: &mut Editor) {
        let m = ed.map_mut();
        if self.prop == LayerProp::Order {
            let group = group_at(m, self.base.group_index);
            let index = group.borrow_mut().move_layer(self.current, self.previous);
            m.select_layer(index, -1);
        } else {
            self.apply(m, self.previous);
        }
    }
    fn redo(&mut self, ed: &mut Editor) {
        let m = ed.map_mut();
        if self.prop == LayerProp::Order {
            let group = group_at(m, self.base.group_index);
            let index = group.borrow_mut().move_layer(self.previous, self.current);
            m.select_layer(index, -1);
        } else {
            self.apply(m, self.current);
        }
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `CEditorActionEditLayersGroupAndOrder`.
pub struct ActionEditLayersGroupAndOrder {
    group_index: i32,
    layer_indices: Vec<i32>,
    new_group_index: i32,
    new_layer_indices: Vec<i32>,
    display_text: String,
}

impl ActionEditLayersGroupAndOrder {
    pub fn new(
        group_index: i32,
        layer_indices: &[i32],
        new_group_index: i32,
        new_layer_indices: &[i32],
    ) -> Self {
        let mut layer_indices = layer_indices.to_vec();
        let mut new_layer_indices = new_layer_indices.to_vec();
        layer_indices.sort();
        new_layer_indices.sort();
        let display_text = display(format!(
            "Edit layers group and order (x{})",
            layer_indices.len()
        ));
        ActionEditLayersGroupAndOrder {
            group_index,
            layer_indices,
            new_group_index,
            new_layer_indices,
            display_text,
        }
    }

    fn move_layers(
        m: &mut EditorMap,
        from: i32,
        from_indices: &[i32],
        to: i32,
        to_indices: &[i32],
    ) {
        let current_group = group_at(m, from);
        let previous_group = group_at(m, to);
        let layers: Vec<LayerRef> = {
            let c = current_group.borrow();
            from_indices
                .iter()
                .map(|&i| c.layers[i as usize].clone())
                .collect()
        };
        for (k, layer) in layers.iter().enumerate() {
            {
                let mut c = current_group.borrow_mut();
                let pos = c
                    .layers
                    .iter()
                    .position(|l| std::rc::Rc::ptr_eq(l, layer))
                    .unwrap();
                c.layers.remove(pos);
            }
            previous_group
                .borrow_mut()
                .layers
                .insert(to_indices[k] as usize, layer.clone());
        }
        m.selected_layers = to_indices.to_vec();
        m.selected_group = to;
    }
}

impl EditorAction for ActionEditLayersGroupAndOrder {
    fn undo(&mut self, ed: &mut Editor) {
        // Undo : restore group and order
        Self::move_layers(
            ed.map_mut(),
            self.new_group_index,
            &self.new_layer_indices,
            self.group_index,
            &self.layer_indices,
        );
    }
    fn redo(&mut self, ed: &mut Editor) {
        // Redo : move layers
        Self::move_layers(
            ed.map_mut(),
            self.group_index,
            &self.layer_indices,
            self.new_group_index,
            &self.new_layer_indices,
        );
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}
