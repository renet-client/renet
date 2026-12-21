//! Port of the physics tile number tools: `CLayerTele`/`CLayerSwitch`/
//! `CLayerTune` `FindNextFreeNumber`, `ContainsElementWithId` and `GetPos`,
//! `CEditor::AdjustBrushSpecialTiles` (editor.cpp), `PopupTele`,
//! `PopupSpeedup`, `PopupSwitch`, `PopupTune`, `PopupGoto` and
//! `PopupMapInfo` (popups.cpp) and the `MapDetails`/`GotoPosition` quick
//! actions (quick_actions.cpp).

use std::cell::RefCell;

use renet_console::keys::{KEY_F, KEY_N};
use renet_graphics::{ColorRgba, Vec2};
use renet_map::mapitems::{
    LAYERTYPE_TILES, is_switch_tile_number_used, is_tele_tile_checkpoint, is_tele_tile_number_used,
    is_tele_tile_number_used_any, is_valid_speedup_tile, is_valid_switch_tile, is_valid_tele_tile,
    is_valid_tune_tile,
};
use renet_map::math::IVec2;
use renet_text::{TEXTALIGN_MC, TEXTALIGN_ML};
use renet_ui::{
    BUTTONFLAG_LEFT, HOTKEY_ENTER, LineInput, PopupMenuProperties, PopupResult, UiCtx, UiRect,
};

use crate::editor::*;
use crate::mapitems::layer::{Layer, LayerSwitch, LayerTele, LayerTiles, LayerTune, TilesSpecial};
use crate::popups::{editor_popup, sid};
use crate::props::*;

/// `distance` of two `ivec2`: the length truncated to `int`.
fn idistance(a: IVec2, b: IVec2) -> i32 {
    let dx = a.x - b.x;
    let dy = a.y - b.y;
    ((dx * dx + dy * dy) as f32).sqrt() as i32
}

fn fdistance(a: IVec2, b: IVec2) -> f32 {
    let dx = a.x as f32 - b.x as f32;
    let dy = a.y as f32 - b.y as f32;
    (dx * dx + dy * dy).sqrt()
}

impl LayerTele {
    /// `CLayerTele::ContainsElementWithId`.
    pub fn contains_element_with_id(&self, id: i32, checkpoint: bool) -> bool {
        self.tele_tiles
            .iter()
            .any(|t| is_tele_tile_number_used(t.type_ as i32, checkpoint) && t.number as i32 == id)
    }

    /// `CLayerTele::FindNextFreeNumber`.
    pub fn find_next_free_number(&self, checkpoint: bool) -> i32 {
        (1..=255)
            .find(|&i| !self.contains_element_with_id(i, checkpoint))
            .unwrap_or(-1)
    }

    /// `CLayerTele::GetPos`.
    pub fn get_pos(&mut self, width: i32, height: i32, number: i32, offset: i32) -> (i32, i32) {
        let is_matching_tile = |t: &renet_map::mapitems::TeleTile| {
            if t.number == 0 || t.number as i32 != number {
                return false;
            }
            is_valid_tele_tile(t.type_ as i32) && is_tele_tile_number_used_any(t.type_ as i32)
        };

        const MIN_CLUSTER_DISTANCE: f32 = 10.0;

        let mut matched = -1;
        let mut match_pos = IVec2::new(-1, -1);

        let mut find_tile = |this: &mut LayerTele, matched: &mut i32, match_pos: &mut IVec2| {
            for y in 0..height {
                for x in 0..width {
                    if !is_matching_tile(&this.tele_tiles[(y * width + x) as usize]) {
                        continue;
                    }
                    *matched += 1;
                    if offset != -1 {
                        if *matched == offset {
                            *match_pos = IVec2::new(x, y);
                            this.goto_tele_offset = *matched;
                            return;
                        }
                        continue;
                    }
                    if *matched <= this.goto_tele_offset {
                        continue;
                    }
                    let far_enough = this.goto_tele_last_pos == IVec2::new(-1, -1)
                        || fdistance(this.goto_tele_last_pos, IVec2::new(x, y))
                            >= MIN_CLUSTER_DISTANCE;
                    if far_enough {
                        *match_pos = IVec2::new(x, y);
                        this.goto_tele_offset = *matched;
                        return;
                    }
                }
            }
        };
        find_tile(self, &mut matched, &mut match_pos);
        // Wrap around when no further distinct location found
        if match_pos == IVec2::new(-1, -1) && offset == -1 && matched != -1 {
            self.goto_tele_offset = -1;
            self.goto_tele_last_pos = IVec2::new(-1, -1);
            matched = -1;
            find_tile(self, &mut matched, &mut match_pos);
        }

        if match_pos != IVec2::new(-1, -1) {
            self.goto_tele_last_pos = match_pos;
            (match_pos.x, match_pos.y)
        } else {
            self.goto_tele_last_pos = IVec2::new(-1, -1);
            self.goto_tele_offset = 0;
            (-1, -1)
        }
    }
}

impl LayerSwitch {
    /// `CLayerSwitch::ContainsElementWithId`.
    pub fn contains_element_with_id(&self, id: i32) -> bool {
        self.switch_tiles
            .iter()
            .any(|t| is_switch_tile_number_used(t.type_ as i32) && t.number as i32 == id)
    }

    /// `CLayerSwitch::FindNextFreeNumber`.
    pub fn find_next_free_number(&self) -> i32 {
        (1..=255)
            .find(|&i| !self.contains_element_with_id(i))
            .unwrap_or(-1)
    }

    /// `CLayerSwitch::GetPos`.
    pub fn get_pos(&mut self, width: i32, height: i32, number: i32, offset: i32) -> IVec2 {
        let (pos, goto_offset, last_pos) = get_pos_columns(
            width,
            height,
            number,
            offset,
            self.goto_switch_offset,
            self.goto_switch_last_pos,
            |i| self.switch_tiles[i].number as i32,
        );
        self.goto_switch_offset = goto_offset;
        self.goto_switch_last_pos = last_pos;
        pos
    }
}

impl LayerTune {
    /// `CLayerTune::ContainsElementWithId`.
    pub fn contains_element_with_id(&self, id: i32) -> bool {
        self.tune_tiles
            .iter()
            .any(|t| is_valid_tune_tile(t.type_ as i32) && t.number as i32 == id)
    }

    /// `CLayerTune::FindNextFreeNumber`.
    pub fn find_next_free_number(&self) -> i32 {
        (1..=255)
            .find(|&i| !self.contains_element_with_id(i))
            .unwrap_or(-1)
    }

    /// `CLayerTune::GetPos`.
    pub fn get_pos(&mut self, width: i32, height: i32, number: i32, offset: i32) -> IVec2 {
        let (pos, goto_offset, last_pos) = get_pos_columns(
            width,
            height,
            number,
            offset,
            self.goto_tune_offset,
            self.goto_tune_last_pos,
            |i| self.tune_tiles[i].number as i32,
        );
        self.goto_tune_offset = goto_offset;
        self.goto_tune_last_pos = last_pos;
        pos
    }
}

/// The shared body of `CLayerSwitch::GetPos` and `CLayerTune::GetPos`.
/// Returns the position and the new goto offset and last position.
fn get_pos_columns(
    width: i32,
    height: i32,
    number: i32,
    offset: i32,
    mut goto_offset: i32,
    mut goto_last_pos: IVec2,
    tile_number: impl Fn(usize) -> i32,
) -> (IVec2, i32, IVec2) {
    let mut matched = -1;
    let mut match_pos = IVec2::new(-1, -1);

    'find: for x in 0..width {
        for y in 0..height {
            let i = (y * width + x) as usize;
            if number == tile_number(i) {
                matched += 1;
                if offset != -1 {
                    if matched == offset {
                        match_pos = IVec2::new(x, y);
                        goto_offset = matched;
                        break 'find;
                    }
                    continue;
                }
                match_pos = IVec2::new(x, y);
                if goto_last_pos != IVec2::new(-1, -1) && idistance(goto_last_pos, match_pos) < 10 {
                    goto_offset += 1;
                    continue;
                }
                goto_last_pos = match_pos;
                if matched == goto_offset {
                    break 'find;
                }
            }
        }
    }

    if match_pos == IVec2::new(-1, -1) {
        return (IVec2::new(-1, -1), goto_offset, goto_last_pos);
    }
    if matched < goto_offset {
        goto_offset = -1;
    }
    (match_pos, goto_offset + 1, goto_last_pos)
}

fn tele_of(l: &mut Layer) -> Option<(&mut LayerTele, i32, i32)> {
    let t = l.tiles_mut()?;
    let (w, h) = (t.width, t.height);
    match &mut t.special {
        TilesSpecial::Tele(s) => Some((s, w, h)),
        _ => None,
    }
}

fn switch_of(l: &mut Layer) -> Option<(&mut LayerSwitch, i32, i32)> {
    let t = l.tiles_mut()?;
    let (w, h) = (t.width, t.height);
    match &mut t.special {
        TilesSpecial::Switch(s) => Some((s, w, h)),
        _ => None,
    }
}

fn tune_of(l: &mut Layer) -> Option<(&mut LayerTune, i32, i32)> {
    let t = l.tiles_mut()?;
    let (w, h) = (t.width, t.height);
    match &mut t.special {
        TilesSpecial::Tune(s) => Some((s, w, h)),
        _ => None,
    }
}

/// `AdjustNumber`.
fn adjust_number(number: i32, adjust_value: i32, min: i32, max: i32) -> i32 {
    let n = number + adjust_value;
    if n < min {
        max
    } else if n > max {
        min
    } else {
        n
    }
}

thread_local! {
    static TELE_COLORS: RefCell<Vec<ColorRgba>> = RefCell::new(vec![
        ColorRgba::new(0.5, 1.0, 0.5, 0.5),
        ColorRgba::new(0.5, 1.0, 0.5, 0.5),
        ColorRgba::new(1.0, 0.5, 0.5, 0.5),
    ]);
    static TELE_PREVIOUS: RefCell<[i32; 3]> = const { RefCell::new([0; 3]) };
    static TELE_IDS: PropIds = PropIds::new(3);
    static SPEEDUP_IDS: PropIds = PropIds::new(3);
    static SWITCH_COLORS: RefCell<Vec<ColorRgba>> = RefCell::new(vec![
        ColorRgba::new(1.0, 1.0, 1.0, 0.5),
        ColorRgba::new(1.0, 1.0, 1.0, 0.5),
        ColorRgba::new(1.0, 1.0, 1.0, 0.5),
    ]);
    static SWITCH_PREVIOUS: RefCell<[i32; 2]> = const { RefCell::new([-1, -1]) };
    static SWITCH_IDS: PropIds = PropIds::new(3);
    static TUNE_COLORS: RefCell<Vec<ColorRgba>> = RefCell::new(vec![
        ColorRgba::new(1.0, 1.0, 1.0, 0.5),
        ColorRgba::new(1.0, 0.5, 0.5, 0.5),
    ]);
    static TUNE_PREVIOUS: RefCell<[i32; 2]> = const { RefCell::new([-1, -1]) };
    static TUNE_IDS: PropIds = PropIds::new(2);
    static GOTO_POS: RefCell<IVec2> = const { RefCell::new(IVec2::new(0, 0)) };
    static GOTO_IDS: PropIds = PropIds::new(2);
    static AUTHOR_INPUT: LineInput = LineInput::with_size(32);
    static VERSION_INPUT: LineInput = LineInput::with_size(16);
    static CREDITS_INPUT: LineInput = LineInput::with_size(128);
    static LICENSE_INPUT: LineInput = LineInput::with_size(32);
}

const GREEN: ColorRgba = ColorRgba {
    r: 0.5,
    g: 1.0,
    b: 0.5,
    a: 0.5,
};
const RED: ColorRgba = ColorRgba {
    r: 1.0,
    g: 0.5,
    b: 0.5,
    a: 0.5,
};

impl Editor {
    /// `CMapView::SetWorldOffset`.
    pub(crate) fn set_world_offset(&mut self, offset: Vec2) {
        self.map_mut().ed.map_view.world_offset = offset;
    }

    /// `AdjustBrushSpecialTiles`.
    pub(crate) fn adjust_brush_special_tiles(
        &mut self,
        use_next_free: bool,
        adjust_modifiers: i32,
        adjust_value: i32,
    ) {
        // Adjust m_Angle of speedup or m_Number field of tune, switch and tele tiles by `Adjust` if `UseNextFree` is false
        // If `AdjustValue` is 0 and `UseNextFree` is false, then update numbers of brush tiles to global values
        // If true, then use the next free number instead

        assert!(
            adjust_value == -1 || adjust_value == 0 || adjust_value == 1,
            "Invalid AdjustValue: {adjust_value}"
        );

        let next_free_tele = |m: &crate::mapitems::map::EditorMap, cp: bool| -> Option<i32> {
            let l = m.tele_layer()?;
            let mut l = l.borrow_mut();
            tele_of(&mut l).map(|(t, _, _)| t.find_next_free_number(cp))
        };
        let next_free_switch = |m: &crate::mapitems::map::EditorMap| -> Option<i32> {
            let l = m.switch_layer()?;
            let mut l = l.borrow_mut();
            switch_of(&mut l).map(|(t, _, _)| t.find_next_free_number())
        };
        let next_free_tune = |m: &crate::mapitems::map::EditorMap| -> Option<i32> {
            let l = m.tune_layer()?;
            let mut l = l.borrow_mut();
            tune_of(&mut l).map(|(t, _, _)| t.find_next_free_number())
        };

        let layers = self.brush.borrow().layers.clone();
        for layer in layers {
            if layer.borrow().type_ != LAYERTYPE_TILES {
                continue;
            }

            let (has_tele, has_tune, has_switch, has_speedup) = {
                let l = layer.borrow();
                let t = l.tiles().unwrap();
                (t.has_tele, t.has_tune, t.has_switch, t.has_speedup)
            };
            let map = self.map();

            if has_tele && (!use_next_free || map.tele_layer().is_some()) {
                let next_free_tele_number = if use_next_free {
                    next_free_tele(map, false).unwrap_or(0)
                } else {
                    0
                };
                let next_free_checkpoint_number = if use_next_free {
                    next_free_tele(map, true).unwrap_or(0)
                } else {
                    0
                };
                let (tele_number, checkpoint_number) =
                    (self.tele_number as i32, self.tele_checkpoint_number as i32);
                let mut l = layer.borrow_mut();
                let t = l.tiles_mut().unwrap();
                let LayerTiles { tiles, special, .. } = t;
                if let TilesSpecial::Tele(tele) = special {
                    for (i, tile) in tiles.iter().enumerate() {
                        let index = tile.index as i32;
                        let tt = &mut tele.tele_tiles[i];
                        if !is_valid_tele_tile(index) || (!use_next_free && tt.number == 0) {
                            continue;
                        }

                        if use_next_free {
                            if is_tele_tile_checkpoint(index) {
                                tt.number = next_free_checkpoint_number as u8;
                            } else if is_tele_tile_number_used_any(index) {
                                tt.number = next_free_tele_number as u8;
                            }
                        } else if adjust_value == 0 {
                            if is_tele_tile_checkpoint(index) {
                                tt.number = checkpoint_number as u8;
                            } else if is_tele_tile_number_used_any(index) {
                                tt.number = tele_number as u8;
                            }
                        } else if adjust_modifiers == 0 {
                            tt.number = adjust_number(tt.number as i32, adjust_value, 1, 255) as u8;
                        }
                    }
                }
            } else if has_tune && (!use_next_free || map.tune_layer().is_some()) {
                let next_free_number = if use_next_free {
                    next_free_tune(map).unwrap_or(0)
                } else {
                    0
                };
                let mut l = layer.borrow_mut();
                let t = l.tiles_mut().unwrap();
                let LayerTiles { tiles, special, .. } = t;
                if let TilesSpecial::Tune(tune) = special {
                    for (i, tile) in tiles.iter().enumerate() {
                        let tt = &mut tune.tune_tiles[i];
                        if !is_valid_tune_tile(tile.index as i32)
                            || (!use_next_free && tt.number == 0)
                        {
                            continue;
                        }

                        if use_next_free {
                            tt.number = next_free_number as u8;
                        } else if adjust_modifiers == 0 {
                            tt.number = adjust_number(tt.number as i32, adjust_value, 1, 255) as u8;
                        }
                    }
                }
            } else if has_switch && (!use_next_free || map.switch_layer().is_some()) {
                let next_free_number = if use_next_free {
                    next_free_switch(map).unwrap_or(0)
                } else {
                    0
                };
                let mut l = layer.borrow_mut();
                let t = l.tiles_mut().unwrap();
                let LayerTiles { tiles, special, .. } = t;
                if let TilesSpecial::Switch(switch) = special {
                    for (i, tile) in tiles.iter().enumerate() {
                        let st = &mut switch.switch_tiles[i];
                        if !is_valid_switch_tile(tile.index as i32)
                            || (!use_next_free && st.number == 0)
                        {
                            continue;
                        }

                        if use_next_free {
                            st.number = next_free_number as u8;
                        } else if adjust_modifiers == 0 {
                            st.number = adjust_number(st.number as i32, adjust_value, 1, 255) as u8;
                        } else if adjust_modifiers == 1 {
                            st.delay = adjust_number(st.delay as i32, adjust_value, 0, 255) as u8;
                        }
                    }
                }
            } else if has_speedup && !use_next_free {
                let speedup_angle = self.speedup_angle;
                let mut l = layer.borrow_mut();
                let t = l.tiles_mut().unwrap();
                let LayerTiles { tiles, special, .. } = t;
                if let TilesSpecial::Speedup(speedup) = special {
                    for (i, tile) in tiles.iter().enumerate() {
                        if !is_valid_speedup_tile(tile.index as i32) {
                            continue;
                        }
                        let st = &mut speedup.speedup_tiles[i];

                        if adjust_value == 0 {
                            st.angle = speedup_angle;
                            speedup.speedup_angle = speedup_angle as i32;
                        } else if adjust_modifiers == 0 {
                            st.angle = adjust_number(st.angle as i32, adjust_value, 0, 359) as i16;
                        } else if adjust_modifiers == 1 {
                            st.force = adjust_number(st.force as i32, adjust_value, 1, 255) as u8;
                        } else if adjust_modifiers == 2 {
                            st.max_speed =
                                adjust_number(st.max_speed as i32, adjust_value, 0, 255) as u8;
                        }
                    }
                }
            }
        }
    }

    /// The modifier button of the toolbar (`s_PopupModifierId`).
    pub(crate) fn open_popup_modifier(
        &mut self,
        ui: &mut UiCtx<'_>,
        button: &UiRect,
        name: &str,
        rows: i32,
        extra_width: i32,
    ) {
        let id = sid("s_PopupModifierId");
        if ui.is_popup_open_id(id) {
            return;
        }
        let f: fn(&mut Editor, &mut UiCtx<'_>, UiRect, bool) -> PopupResult = match name {
            "Switch" => Editor::popup_switch,
            "Speedup" => Editor::popup_speedup,
            "Tune" => Editor::popup_tune,
            _ => Editor::popup_tele,
        };
        ui.do_popup_menu(
            id,
            button.x,
            button.y + button.h,
            (120 + extra_width) as f32,
            10.0 + rows as f32 * 13.0,
            editor_popup(f),
            PopupMenuProperties::default(),
        );
    }

    /// `ViewTele`.
    fn view_tele(&mut self) -> bool {
        if self.view_tele_number == 0 {
            return false;
        }
        let Some(layer) = self.map().tele_layer() else {
            return false;
        };
        let number = self.view_tele_number as i32;
        let (x, y) = {
            let mut l = layer.borrow_mut();
            let Some((t, w, h)) = tele_of(&mut l) else {
                return false;
            };
            t.get_pos(w, h, number, -1)
        };
        if x != -1 && y != -1 {
            self.set_world_offset(Vec2::new(32.0 * (x as f32 + 0.5), 32.0 * (y as f32 + 0.5)));
            return true;
        }
        false
    }

    fn tele_contains(&self, id: i32, checkpoint: bool) -> bool {
        let Some(layer) = self.map().tele_layer() else {
            return false;
        };
        let mut l = layer.borrow_mut();
        tele_of(&mut l).is_some_and(|(t, _, _)| t.contains_element_with_id(id, checkpoint))
    }

    /// `PopupTele`.
    fn popup_tele(&mut self, ui: &mut UiCtx<'_>, view: UiRect, active: bool) -> PopupResult {
        if self.map().tele_layer().is_none() {
            return PopupResult::CloseCurrent;
        }

        let (number_picker, find_empty_slot) = view.v_split_right(15.0);
        let (mut number_picker, _) = number_picker.v_split_right(2.0);

        let (find_free_tele_slot, find_empty_slot) = find_empty_slot.h_split_top(13.0);
        let (find_free_checkpoint_slot, find_empty_slot) = find_empty_slot.h_split_top(13.0);
        let (find_free_view_slot, _) = find_empty_slot.h_split_top(13.0);

        let find_free_tele_slot = find_free_tele_slot.h_margin(1.0);
        let find_free_checkpoint_slot = find_free_checkpoint_slot.h_margin(1.0);
        let find_free_view_slot = find_free_view_slot.h_margin(1.0);

        // find next free numbers buttons
        {
            // Pressing ctrl+f will find next free numbers for both tele and checkpoints

            if self.do_button_editor(
                ui,
                sid("s_NextFreeTelePid"),
                "F",
                0,
                &find_free_tele_slot,
                BUTTONFLAG_LEFT,
                Some("[Ctrl+F] Find next free tele number."),
            ) != 0
                || (active && ui.input.modifier_is_pressed() && ui.input.key_press(KEY_F))
            {
                let n = {
                    let layer = self.map().tele_layer().unwrap();
                    let mut l = layer.borrow_mut();
                    tele_of(&mut l).map_or(-1, |(t, _, _)| t.find_next_free_number(false))
                };
                if n != -1 {
                    self.tele_number = n as u8;
                    self.adjust_brush_special_tiles(false, 0, 0);
                }
            }

            if self.do_button_editor(
                ui,
                sid("s_NextFreeCheckpointPid"),
                "F",
                0,
                &find_free_checkpoint_slot,
                BUTTONFLAG_LEFT,
                Some("[Ctrl+F] Find next free checkpoint number."),
            ) != 0
                || (active && ui.input.modifier_is_pressed() && ui.input.key_press(KEY_F))
            {
                let n = {
                    let layer = self.map().tele_layer().unwrap();
                    let mut l = layer.borrow_mut();
                    tele_of(&mut l).map_or(-1, |(t, _, _)| t.find_next_free_number(true))
                };
                if n != -1 {
                    self.tele_checkpoint_number = n as u8;
                    self.adjust_brush_special_tiles(false, 0, 0);
                }
            }

            if self.do_button_editor(
                ui,
                sid("s_NextFreeViewPid"),
                "N",
                0,
                &find_free_view_slot,
                BUTTONFLAG_LEFT,
                Some("[N] Show next tele with this number."),
            ) != 0
                || (active && ui.input.key_press(KEY_N))
            {
                let c = if self.view_tele() { GREEN } else { RED };
                TELE_COLORS.with(|v| v.borrow_mut()[2] = c);
            }
        }

        // number picker
        {
            let props = [
                Property::new("Number", self.tele_number as i32, PropType::Int, 1, 255),
                Property::new(
                    "Checkpoint",
                    self.tele_checkpoint_number as i32,
                    PropType::Int,
                    1,
                    255,
                ),
                Property::new("View", self.view_tele_number as i32, PropType::Int, 1, 255),
            ];

            let colors = TELE_COLORS.with(|v| v.borrow().clone());
            let (prop, new_val) = TELE_IDS
                .with(|ids| self.do_properties(ui, &mut number_picker, &props, ids, &colors));
            if prop == 0 {
                self.tele_number = ((new_val - 1 + 255) % 255 + 1) as u8;
                self.adjust_brush_special_tiles(false, 0, 0);
            } else if prop == 1 {
                self.tele_checkpoint_number = ((new_val - 1 + 255) % 255 + 1) as u8;
                self.adjust_brush_special_tiles(false, 0, 0);
            } else if prop == 2 {
                self.view_tele_number = ((new_val - 1 + 255) % 255 + 1) as u8;
            }

            let previous = TELE_PREVIOUS.with(|p| *p.borrow());
            if previous[0] == 1 || previous[0] != self.tele_number as i32 {
                let c = if self.tele_contains(self.tele_number as i32, false) {
                    RED
                } else {
                    GREEN
                };
                TELE_COLORS.with(|v| v.borrow_mut()[0] = c);
            }

            if previous[1] == 1 || previous[1] != self.tele_checkpoint_number as i32 {
                let c = if self.tele_contains(self.tele_checkpoint_number as i32, true) {
                    RED
                } else {
                    GREEN
                };
                TELE_COLORS.with(|v| v.borrow_mut()[1] = c);
            }

            if previous[2] != self.view_tele_number as i32 {
                let c = if self.view_tele() { GREEN } else { RED };
                TELE_COLORS.with(|v| v.borrow_mut()[2] = c);
            }
        }

        TELE_PREVIOUS.with(|p| {
            *p.borrow_mut() = [
                self.tele_number as i32,
                self.tele_checkpoint_number as i32,
                self.view_tele_number as i32,
            ]
        });

        PopupResult::KeepOpen
    }

    /// `PopupSpeedup`.
    fn popup_speedup(
        &mut self,
        ui: &mut UiCtx<'_>,
        mut view: UiRect,
        _active: bool,
    ) -> PopupResult {
        let props = [
            Property::new("Force", self.speedup_force as i32, PropType::Int, 1, 255),
            Property::new(
                "Max Speed",
                self.speedup_max_speed as i32,
                PropType::Int,
                0,
                255,
            ),
            Property::new(
                "Angle",
                self.speedup_angle as i32,
                PropType::AngleScroll,
                0,
                359,
            ),
        ];

        let (prop, new_val) =
            SPEEDUP_IDS.with(|ids| self.do_properties(ui, &mut view, &props, ids, &[]));

        if prop == 0 {
            self.speedup_force = new_val.clamp(1, 255) as u8;
        } else if prop == 1 {
            self.speedup_max_speed = new_val.clamp(0, 255) as u8;
        } else if prop == 2 {
            self.speedup_angle = new_val.clamp(0, 359) as i16;
            self.adjust_brush_special_tiles(false, 0, 0);
        }

        PopupResult::KeepOpen
    }

    /// `ViewSwitch`.
    fn view_switch(&mut self) -> bool {
        if self.view_switch == 0 {
            return false;
        }
        let Some(layer) = self.map().switch_layer() else {
            return false;
        };
        let number = self.view_switch as i32;
        let pos = {
            let mut l = layer.borrow_mut();
            let Some((t, w, h)) = switch_of(&mut l) else {
                return false;
            };
            t.get_pos(w, h, number, -1)
        };
        if pos != IVec2::new(-1, -1) {
            self.set_world_offset(Vec2::new(
                32.0 * (pos.x as f32 + 0.5),
                32.0 * (pos.y as f32 + 0.5),
            ));
            return true;
        }
        false
    }

    /// `PopupSwitch`.
    fn popup_switch(&mut self, ui: &mut UiCtx<'_>, view: UiRect, active: bool) -> PopupResult {
        let Some(switch_layer) = self.map().switch_layer() else {
            return PopupResult::CloseCurrent;
        };

        let (number_picker, find_empty_slot) = view.v_split_right(15.0);
        let (mut number_picker, _) = number_picker.v_split_right(2.0);

        let (find_empty_slot, view_empty_slot) = find_empty_slot.h_split_top(13.0);
        let (_, view_empty_slot) = view_empty_slot.h_split_top(13.0);

        let find_empty_slot = find_empty_slot.h_margin(1.0);
        let view_empty_slot = view_empty_slot.h_margin(1.0);

        // find empty number button
        {
            if self.do_button_editor(
                ui,
                sid("PopupSwitch::s_EmptySlotPid"),
                "F",
                0,
                &find_empty_slot,
                BUTTONFLAG_LEFT,
                Some("[Ctrl+F] Find empty slot."),
            ) != 0
                || (active && ui.input.modifier_is_pressed() && ui.input.key_press(KEY_F))
            {
                let number = {
                    let mut l = switch_layer.borrow_mut();
                    switch_of(&mut l).map_or(-1, |(t, _, _)| t.find_next_free_number())
                };
                if number != -1 {
                    self.switch_number = number as u8;
                }
            }

            if self.do_button_editor(
                ui,
                sid("PopupSwitch::s_NextViewPid"),
                "N",
                0,
                &view_empty_slot,
                BUTTONFLAG_LEFT,
                Some("[N] Show next switcher with this number."),
            ) != 0
                || (active && ui.input.key_press(KEY_N))
            {
                let c = if self.view_switch() { GREEN } else { RED };
                SWITCH_COLORS.with(|v| v.borrow_mut()[2] = c);
            }
        }

        // number picker
        {
            let props = [
                Property::new("Number", self.switch_number as i32, PropType::Int, 0, 255),
                Property::new("Delay", self.switch_delay as i32, PropType::Int, 0, 255),
                Property::new("View", self.view_switch as i32, PropType::Int, 0, 255),
            ];

            let colors = SWITCH_COLORS.with(|v| v.borrow().clone());
            let (prop, new_val) = SWITCH_IDS
                .with(|ids| self.do_properties(ui, &mut number_picker, &props, ids, &colors));

            if prop == 0 {
                self.switch_number = ((new_val + 256) % 256) as u8;
            } else if prop == 1 {
                self.switch_delay = ((new_val + 256) % 256) as u8;
            } else if prop == 2 {
                self.view_switch = ((new_val + 256) % 256) as u8;
            }

            let previous = SWITCH_PREVIOUS.with(|p| *p.borrow());
            if previous[0] == 1 || previous[0] != self.switch_number as i32 {
                let contains = {
                    let mut l = switch_layer.borrow_mut();
                    switch_of(&mut l).is_some_and(|(t, _, _)| {
                        t.contains_element_with_id(self.switch_number as i32)
                    })
                };
                let c = if contains { RED } else { GREEN };
                SWITCH_COLORS.with(|v| v.borrow_mut()[0] = c);
            }
            if previous[1] != self.view_switch as i32 {
                let c = if self.view_switch() { GREEN } else { RED };
                SWITCH_COLORS.with(|v| v.borrow_mut()[2] = c);
            }
        }

        SWITCH_PREVIOUS
            .with(|p| *p.borrow_mut() = [self.switch_number as i32, self.view_switch as i32]);
        PopupResult::KeepOpen
    }

    /// `ViewTune`.
    fn view_tune(&mut self) -> bool {
        if self.view_tuning == 0 {
            return false;
        }
        let Some(layer) = self.map().tune_layer() else {
            return false;
        };
        let number = self.view_tuning as i32;
        let pos = {
            let mut l = layer.borrow_mut();
            let Some((t, w, h)) = tune_of(&mut l) else {
                return false;
            };
            t.get_pos(w, h, number, -1)
        };

        if pos != IVec2::new(-1, -1) {
            self.set_world_offset(Vec2::new(
                32.0 * (pos.x as f32 + 0.5),
                32.0 * (pos.y as f32 + 0.5),
            ));
            return true;
        }
        false
    }

    /// `PopupTune`.
    fn popup_tune(&mut self, ui: &mut UiCtx<'_>, view: UiRect, active: bool) -> PopupResult {
        let Some(tune_layer) = self.map().tune_layer() else {
            return PopupResult::CloseCurrent;
        };

        let (number_picker, find_empty_slot) = view.v_split_right(15.0);
        let (mut number_picker, _) = number_picker.v_split_right(2.0);

        let (find_empty_slot, view_empty_slot) = find_empty_slot.h_split_top(13.0);
        let find_empty_slot = find_empty_slot.h_margin(1.0);
        let view_empty_slot = view_empty_slot.h_margin(1.0);

        // find empty number button
        {
            if self.do_button_editor(
                ui,
                sid("PopupTune::s_EmptySlotPid"),
                "F",
                0,
                &find_empty_slot,
                BUTTONFLAG_LEFT,
                Some("[Ctrl+F] Find unused zone."),
            ) != 0
                || (active && ui.input.modifier_is_pressed() && ui.input.key_press(KEY_F))
            {
                let number = {
                    let mut l = tune_layer.borrow_mut();
                    tune_of(&mut l).map_or(-1, |(t, _, _)| t.find_next_free_number())
                };
                if number != -1 {
                    self.tuning_number = number as u8;
                }
            }

            if self.do_button_editor(
                ui,
                sid("PopupTune::s_NextViewPid"),
                "N",
                0,
                &view_empty_slot,
                BUTTONFLAG_LEFT,
                Some("[N] Show next tune tile with this number."),
            ) != 0
                || (active && ui.input.key_press(KEY_N))
            {
                let c = if self.view_tune() { GREEN } else { RED };
                TUNE_COLORS.with(|v| v.borrow_mut()[1] = c);
            }
        }

        // number picker
        {
            let props = [
                Property::new("Zone", self.tuning_number as i32, PropType::Int, 1, 255),
                Property::new("View", self.view_tuning as i32, PropType::Int, 1, 255),
            ];

            let colors = TUNE_COLORS.with(|v| v.borrow().clone());
            let (prop, new_val) = TUNE_IDS
                .with(|ids| self.do_properties(ui, &mut number_picker, &props, ids, &colors));

            if prop == 0 {
                self.tuning_number = ((new_val - 1 + 255) % 255 + 1) as u8;
            } else if prop == 1 {
                self.view_tuning = ((new_val - 1 + 255) % 255 + 1) as u8;
            }

            let previous = TUNE_PREVIOUS.with(|p| *p.borrow());
            if previous[0] == 1 || previous[0] != self.tuning_number as i32 {
                let contains = {
                    let mut l = tune_layer.borrow_mut();
                    tune_of(&mut l).is_some_and(|(t, _, _)| {
                        t.contains_element_with_id(self.tuning_number as i32)
                    })
                };
                let c = if contains { RED } else { GREEN };
                TUNE_COLORS.with(|v| v.borrow_mut()[0] = c);
            }
            if previous[1] != self.view_tuning as i32 {
                let c = if self.view_tune() { GREEN } else { RED };
                TUNE_COLORS.with(|v| v.borrow_mut()[1] = c);
            }
        }

        TUNE_PREVIOUS
            .with(|p| *p.borrow_mut() = [self.tuning_number as i32, self.view_tuning as i32]);

        PopupResult::KeepOpen
    }

    /// `GotoPosition`.
    pub(crate) fn goto_position(&mut self, ui: &mut UiCtx<'_>) {
        let (x, y) = (ui.mouse_x(), ui.mouse_y());
        ui.do_popup_menu(
            sid("s_PopupGotoId"),
            x,
            y,
            120.0,
            52.0,
            editor_popup(Editor::popup_goto),
            PopupMenuProperties::default(),
        );
        ui.set_active_item(None);
    }

    /// `PopupGoto`.
    fn popup_goto(&mut self, ui: &mut UiCtx<'_>, mut view: UiRect, _active: bool) -> PopupResult {
        let goto_pos = GOTO_POS.with(|p| *p.borrow());

        let props = [
            Property::new("X", goto_pos.x, PropType::Int, i32::MIN, i32::MAX),
            Property::new("Y", goto_pos.y, PropType::Int, i32::MIN, i32::MAX),
        ];

        let (prop, new_val) =
            GOTO_IDS.with(|ids| self.do_properties(ui, &mut view, &props, ids, &[]));

        if prop == 0 {
            GOTO_POS.with(|p| p.borrow_mut().x = new_val);
        } else if prop == 1 {
            GOTO_POS.with(|p| p.borrow_mut().y = new_val);
        }

        let (_, button) = view.h_split_bottom(12.0);

        if self.do_button_editor(
            ui,
            sid("PopupGoto::s_Button"),
            "Go",
            0,
            &button,
            BUTTONFLAG_LEFT,
            None,
        ) != 0
        {
            let p = GOTO_POS.with(|p| *p.borrow());
            self.set_world_offset(Vec2::new(
                32.0 * (p.x as f32 + 0.5),
                32.0 * (p.y as f32 + 0.5),
            ));
        }

        PopupResult::KeepOpen
    }

    /// `MapDetails`.
    pub(crate) fn map_details(&mut self, ui: &mut UiCtx<'_>) {
        let screen = ui.screen();
        let info = self.map().map_info.clone();
        self.map_mut().map_info_tmp.copy(&info);
        const POPUP_WIDTH: f32 = 400.0;
        const POPUP_HEIGHT: f32 = 170.0;
        ui.do_popup_menu(
            sid("s_PopupMapInfoId"),
            screen.w / 2.0 - POPUP_WIDTH / 2.0,
            screen.h / 2.0 - POPUP_HEIGHT / 2.0,
            POPUP_WIDTH,
            POPUP_HEIGHT,
            editor_popup(Editor::popup_map_info),
            PopupMenuProperties::default(),
        );
        ui.set_active_item(None);
    }

    /// One edit box of `PopupMapInfo`.
    fn map_info_box(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: &mut UiRect,
        label_text: &str,
        input: &LineInput,
        field: fn(&mut crate::mapitems::map::MapInfo) -> &mut String,
    ) {
        let label;
        (label, *view) = view.h_split_top(20.0);
        ui.label(&label, label_text, 10.0, TEXTALIGN_ML);
        let (_, button) = label.v_split_left(60.0);
        let button = button.h_margin(3.0);
        let value = field(&mut self.map_mut().map_info_tmp).clone();
        if *input.string() != *value {
            input.set(&value);
        }
        if self.do_edit_box(
            ui,
            input,
            &button,
            10.0,
            renet_graphics::Corners::ALL,
            None,
            &[],
        ) {
            *field(&mut self.map_mut().map_info_tmp) = input.string().to_owned();
        }
    }

    /// `PopupMapInfo`.
    fn popup_map_info(&mut self, ui: &mut UiCtx<'_>, view: UiRect, active: bool) -> PopupResult {
        let view = view.margin(10.0);
        let (mut view, button_bar) = view.h_split_bottom(20.0);

        // title
        let label;
        (label, view) = view.h_split_top(20.0);
        ui.label(&label, "Map details", 20.0, TEXTALIGN_MC);
        (_, view) = view.h_split_top(10.0);

        // author box
        let input = AUTHOR_INPUT.with(|i| i.clone());
        self.map_info_box(ui, &mut view, "Author:", &input, |m| &mut m.author);

        // version box
        let input = VERSION_INPUT.with(|i| i.clone());
        self.map_info_box(ui, &mut view, "Version:", &input, |m| &mut m.version);

        // credits box
        let input = CREDITS_INPUT.with(|i| i.clone());
        self.map_info_box(ui, &mut view, "Credits:", &input, |m| &mut m.credits);

        // license box
        let input = LICENSE_INPUT.with(|i| i.clone());
        self.map_info_box(ui, &mut view, "License:", &input, |m| &mut m.license);

        // button bar
        let (label, button_bar) = button_bar.v_split_left(110.0);
        if self.do_button_editor(
            ui,
            sid("PopupMapInfo::s_CancelButton"),
            "Cancel",
            0,
            &label,
            BUTTONFLAG_LEFT,
            None,
        ) != 0
        {
            return PopupResult::CloseCurrent;
        }

        let (_, label) = button_bar.v_split_right(110.0);
        if self.do_button_editor(
            ui,
            sid("PopupMapInfo::s_ConfirmButton"),
            "Confirm",
            0,
            &label,
            BUTTONFLAG_LEFT,
            None,
        ) != 0
            || (active && ui.consume_hotkey(HOTKEY_ENTER))
        {
            let m = self.map();
            let tmp = &m.map_info_tmp;
            let info = &m.map_info;
            let different = tmp.author != info.author
                || tmp.version != info.version
                || tmp.credits != info.credits
                || tmp.license != info.license;

            if different {
                m.on_modify();
            }

            let tmp = tmp.clone();
            self.map_mut().map_info.copy(&tmp);
            return PopupResult::CloseCurrent;
        }

        PopupResult::KeepOpen
    }
}
