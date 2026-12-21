//! Port of the layer property UI and the layer operations it uses:
//! `CLayerTiles::RenderProperties`, `RenderCommonProperties`, `Resize`,
//! `Shift` (with the overrides of the physics layers), `FillGameTiles`,
//! `CLayerQuads::RenderProperties`, `CLayerSounds::RenderProperties`, the
//! layer/group popups (`PopupGroup`, `PopupLayer`), the property trackers
//! of the map and the actions that undo property edits
//! (`CEditorActionEditLayerTilesProp`, `...QuadsProp`, `...SoundsProp`).

use std::collections::BTreeMap;
use std::rc::Rc;

use renet_graphics::ColorRgba;
use renet_map::mapitems::*;
use renet_text::TEXTALIGN_ML;
use renet_ui::{
    BUTTONFLAG_LEFT, EditState, LabelProperties, LineInput, PopupResult, UiCtx, UiRect,
};

use crate::editor::*;
use crate::history::*;
use crate::mapitems::layer::{Layer, LayerKind, LayerRef, TilesSpecial};
use crate::mapitems::layer_group::GroupRef;
use crate::mapitems::map::EditorMap;
use crate::popups::sid;
use crate::props::*;
use crate::quick_actions::QuickAction;

/// `CLayerTiles::SCommonPropState`.
#[derive(Clone, Copy, Debug)]
pub struct CommonPropState {
    pub modified: i32,
    pub width: i32,
    pub height: i32,
    pub color: i32,
}

impl Default for CommonPropState {
    fn default() -> Self {
        CommonPropState {
            modified: 0,
            width: -1,
            height: -1,
            color: 0,
        }
    }
}

const MODIFIED_SIZE: i32 = 1 << 0;
const MODIFIED_COLOR: i32 = 1 << 1;

/// `ETilesProp`.
pub mod tiles_prop {
    pub const WIDTH: i32 = 0;
    pub const HEIGHT: i32 = 1;
    pub const SHIFT: i32 = 2;
    pub const SHIFT_BY: i32 = 3;
    pub const IMAGE: i32 = 4;
    pub const COLOR: i32 = 5;
    pub const COLOR_ENV: i32 = 6;
    pub const COLOR_ENV_OFFSET: i32 = 7;
    pub const AUTOMAPPER: i32 = 8;
    pub const AUTOMAPPER_REFERENCE: i32 = 9;
    pub const LIVE_GAMETILES: i32 = 10;
    pub const SEED: i32 = 11;
}

/// `ETilesCommonProp`.
mod common_prop {
    pub const WIDTH: i32 = 0;
    pub const HEIGHT: i32 = 1;
    pub const SHIFT: i32 = 2;
    pub const SHIFT_BY: i32 = 3;
    pub const COLOR: i32 = 4;
}

/// `GAME_TILE_OP_NAMES`.
pub const GAME_TILE_OP_NAMES: [&str; 13] = [
    "Air",
    "Hookable",
    "Death",
    "Unhookable",
    "Hookthrough",
    "Freeze",
    "Unfreeze",
    "Deep Freeze",
    "Deep Unfreeze",
    "Blue Check-Tele",
    "Red Check-Tele",
    "Live Freeze",
    "Live Unfreeze",
];

/// `std::map<int, std::shared_ptr<CLayer>>` of saved layer copies, keyed by
/// `LAYERTYPE_*`.
pub type SavedLayers = BTreeMap<i32, Rc<Layer>>;

/// The property trackers of a map (`m_LayerPropTracker`, ...), with the
/// object each one tracks (`m_pObject`).
#[derive(Default)]
pub struct MapTrackers {
    pub layer_group: PropTracker,
    pub layer_group_object: Option<GroupRef>,
    pub layer: PropTracker,
    pub layer_object: Option<LayerRef>,
    pub layer_tiles: PropTracker,
    pub layer_tiles_object: Option<LayerRef>,
    pub layer_tiles_saved: SavedLayers,
    pub layer_tiles_common: PropTracker,
    pub layer_tiles_common_layers: Vec<LayerRef>,
    pub layer_tiles_common_indices: Vec<i32>,
    pub layer_tiles_common_saved: Vec<(LayerRef, SavedLayers)>,
    pub layer_quads: PropTracker,
    pub layer_quads_object: Option<LayerRef>,
    pub layer_sounds: PropTracker,
    pub layer_sounds_object: Option<LayerRef>,
    pub quad_trackers: crate::quads::QuadTrackers,
}

thread_local! {
    /// `static int s_GametileOpSelected`.
    static GAMETILE_OP_SELECTED: std::cell::Cell<i32> = const { std::cell::Cell::new(-1) };
    static GROUP_PROP_IDS: PropIds = PropIds::new(10);
    static LAYER_PROP_IDS: PropIds = PropIds::new(3);
    static TILES_PROP_IDS: PropIds = PropIds::new(12);
    static TILES_COMMON_PROP_IDS: PropIds = PropIds::new(5);
    static QUADS_PROP_IDS: PropIds = PropIds::new(1);
    static SOUNDS_PROP_IDS: PropIds = PropIds::new(1);
    static GROUP_NAME_INPUT: LineInput = LineInput::with_size(12);
    static LAYER_NAME_INPUT: LineInput = LineInput::with_size(12);
}

fn is_slot(slot: &std::cell::RefCell<Option<LayerRef>>, layer: &LayerRef) -> bool {
    slot.borrow().as_ref().is_some_and(|l| Rc::ptr_eq(l, layer))
}

/// The `m_Has*` flags of a tile layer.
#[derive(Clone, Copy)]
struct Has {
    game: bool,
    front: bool,
    tele: bool,
    speedup: bool,
    switch: bool,
    tune: bool,
}

fn has(layer: &LayerRef) -> Has {
    let l = layer.borrow();
    let t = l.tiles().unwrap();
    Has {
        game: t.has_game,
        front: t.has_front,
        tele: t.has_tele,
        speedup: t.has_speedup,
        switch: t.has_switch,
        tune: t.has_tune,
    }
}

fn size_of(layer: &LayerRef) -> (i32, i32) {
    let l = layer.borrow();
    let t = l.tiles().unwrap();
    (t.width, t.height)
}

/// `CLayerTiles::ShiftImpl`.
fn shift_impl<T: Copy + Default>(tiles: &mut [T], w: i32, h: i32, direction: i32, shift_by: i32) {
    let (w, h) = (w as usize, h as usize);
    match direction {
        SHIFT_LEFT => {
            let by = (shift_by as usize).min(w);
            for y in 0..h {
                let row = &mut tiles[y * w..(y + 1) * w];
                if by < w {
                    row.copy_within(by.., 0);
                }
                row[w - by..].fill(T::default());
            }
        }
        SHIFT_RIGHT => {
            let by = (shift_by as usize).min(w);
            for y in 0..h {
                let row = &mut tiles[y * w..(y + 1) * w];
                if by < w {
                    row.copy_within(..w - by, by);
                }
                row[..by].fill(T::default());
            }
        }
        SHIFT_UP => {
            let by = (shift_by as usize).min(h);
            for y in by..h {
                tiles.copy_within(y * w..(y + 1) * w, (y - by) * w);
            }
            for y in h - by..h {
                tiles[y * w..(y + 1) * w].fill(T::default());
            }
        }
        SHIFT_DOWN => {
            let by = (shift_by as usize).min(h);
            for y in (0..h.saturating_sub(by)).rev() {
                tiles.copy_within(y * w..(y + 1) * w, (y + by) * w);
            }
            for y in 0..by {
                tiles[y * w..(y + 1) * w].fill(T::default());
            }
        }
        _ => panic!("Direction invalid: {direction}"),
    }
}

/// Copies a `w`×`h` grid into a new `new_w`×`new_h` one (the copy loop of
/// the `Resize` functions).
fn resized<T: Copy + Default>(old: &[T], w: i32, h: i32, new_w: i32, new_h: i32) -> Vec<T> {
    let mut new = vec![T::default(); (new_w.max(0) * new_h.max(0)) as usize];
    let cw = w.min(new_w) as usize;
    for y in 0..new_h.min(h) {
        let src = (y * w) as usize;
        let dst = (y * new_w) as usize;
        new[dst..dst + cw].copy_from_slice(&old[src..src + cw]);
    }
    new
}

/// `CLayerTiles::Resize` with the overrides of the physics layers.
pub(crate) fn layer_resize(map: &EditorMap, layer: &LayerRef, new_w: i32, new_h: i32) {
    let (kind_is_special, flags) = {
        let mut l = layer.borrow_mut();
        let t = l.tiles_mut().unwrap();
        let (w, h) = (t.width, t.height);
        match &mut t.special {
            TilesSpecial::Tele(s) => s.tele_tiles = resized(&s.tele_tiles, w, h, new_w, new_h),
            TilesSpecial::Speedup(s) => {
                s.speedup_tiles = resized(&s.speedup_tiles, w, h, new_w, new_h)
            }
            TilesSpecial::Switch(s) => {
                s.switch_tiles = resized(&s.switch_tiles, w, h, new_w, new_h)
            }
            TilesSpecial::Tune(s) => s.tune_tiles = resized(&s.tune_tiles, w, h, new_w, new_h),
            _ => {}
        }
        let special = matches!(
            t.special,
            TilesSpecial::Front
                | TilesSpecial::Tele(_)
                | TilesSpecial::Speedup(_)
                | TilesSpecial::Switch(_)
                | TilesSpecial::Tune(_)
        );
        // CLayerTiles::Resize
        t.tiles = resized(&t.tiles, w, h, new_w, new_h);
        t.width = new_w;
        t.height = new_h;
        (special, t.has_game)
    };

    if flags {
        for other in [
            map.tele_layer(),
            map.speedup_layer(),
            map.front_layer(),
            map.switch_layer(),
            map.tune_layer(),
        ]
        .into_iter()
        .flatten()
        {
            if size_of(&other) != (new_w, new_h) {
                layer_resize(map, &other, new_w, new_h);
            }
        }
    }

    // the physics layers resize the game layer too
    if kind_is_special {
        let game = map.game_layer().expect("game layer");
        if size_of(&game) != (new_w, new_h) {
            layer_resize(map, &game, new_w, new_h);
        }
    }
}

/// `CLayerTiles::Shift` with the overrides of the physics layers.
pub(crate) fn layer_shift(map: &EditorMap, layer: &LayerRef, direction: i32) {
    let by = map.shift_by;
    let mut l = layer.borrow_mut();
    let t = l.tiles_mut().unwrap();
    let (w, h) = (t.width, t.height);
    shift_impl(&mut t.tiles, w, h, direction, by);
    match &mut t.special {
        TilesSpecial::Tele(s) => shift_impl(&mut s.tele_tiles, w, h, direction, by),
        TilesSpecial::Speedup(s) => shift_impl(&mut s.speedup_tiles, w, h, direction, by),
        TilesSpecial::Switch(s) => shift_impl(&mut s.switch_tiles, w, h, direction, by),
        TilesSpecial::Tune(s) => shift_impl(&mut s.tune_tiles, w, h, direction, by),
        _ => {}
    }
}

/// Saves copies of a tile layer, and of all physics layers when it is one
/// (`CLayerTilesPropTracker::OnStart` for width/height).
fn save_layers_for_resize(map: &EditorMap, layer: &LayerRef) -> SavedLayers {
    let mut saved = SavedLayers::new();
    saved.insert(LAYERTYPE_TILES, Rc::new(layer.borrow().duplicate()));
    let h = has(layer);
    if h.game || h.front || h.switch || h.speedup || h.tune || h.tele {
        // Need to save all entities layers when any entity layer
        let dup = |l: Option<LayerRef>| l.map(|l| Rc::new(l.borrow().duplicate()));
        if !h.front
            && let Some(d) = dup(map.front_layer())
        {
            saved.insert(LAYERTYPE_FRONT, d);
        }
        if !h.tele
            && let Some(d) = dup(map.tele_layer())
        {
            saved.insert(LAYERTYPE_TELE, d);
        }
        if !h.switch
            && let Some(d) = dup(map.switch_layer())
        {
            saved.insert(LAYERTYPE_SWITCH, d);
        }
        if !h.speedup
            && let Some(d) = dup(map.speedup_layer())
        {
            saved.insert(LAYERTYPE_SPEEDUP, d);
        }
        if !h.tune
            && let Some(d) = dup(map.tune_layer())
        {
            saved.insert(LAYERTYPE_TUNE, d);
        }
        if !h.game
            && let Some(d) = dup(map.game_layer())
        {
            saved.insert(LAYERTYPE_GAME, d);
        }
    }
    saved
}

/// `CEditorActionEditLayerTilesProp`.
pub struct ActionEditLayerTilesProp {
    group_index: i32,
    layer_index: i32,
    layer: LayerRef,
    prop: i32,
    previous: i32,
    current: i32,
    saved_layers: SavedLayers,
    display_text: String,
}

impl ActionEditLayerTilesProp {
    pub fn new(
        map: &EditorMap,
        group_index: i32,
        layer_index: i32,
        prop: i32,
        previous: i32,
        current: i32,
    ) -> Self {
        const NAMES: [&str; 12] = [
            "width",
            "height",
            "shift",
            "shift by",
            "image",
            "color",
            "color env",
            "color env offset",
            "automapper",
            "automapper reference",
            "live gametiles",
            "seed",
        ];
        let layer = map.groups[group_index as usize].borrow().layers[layer_index as usize].clone();
        ActionEditLayerTilesProp {
            group_index,
            layer_index,
            layer,
            prop,
            previous,
            current,
            saved_layers: SavedLayers::new(),
            display_text: renet_console::cstr::copy_trunc_str(
                &format!(
                    "Edit tiles layer {} in group {} {} property",
                    layer_index, group_index, NAMES[prop as usize]
                ),
                256,
            ),
        }
    }

    /// `SetSavedLayers`.
    pub fn set_saved_layers(&mut self, saved_layers: &SavedLayers) {
        self.saved_layers = saved_layers.clone();
    }

    /// `RestoreLayer`.
    fn restore_layer(&self, type_: i32, layer: &LayerRef) {
        let Some(saved) = self.saved_layers.get(&type_) else {
            return;
        };
        let saved = saved.tiles().unwrap();
        let mut l = layer.borrow_mut();
        let t = l.tiles_mut().unwrap();
        let n = (t.width * t.height) as usize;
        t.tiles[..n].copy_from_slice(&saved.tiles[..n]);
        match (&mut t.special, &saved.special) {
            (TilesSpecial::Tele(d), TilesSpecial::Tele(s)) if t.has_tele => {
                d.tele_tiles[..n].copy_from_slice(&s.tele_tiles[..n])
            }
            (TilesSpecial::Speedup(d), TilesSpecial::Speedup(s)) if t.has_speedup => {
                d.speedup_tiles[..n].copy_from_slice(&s.speedup_tiles[..n])
            }
            (TilesSpecial::Switch(d), TilesSpecial::Switch(s)) if t.has_switch => {
                d.switch_tiles[..n].copy_from_slice(&s.switch_tiles[..n])
            }
            (TilesSpecial::Tune(d), TilesSpecial::Tune(s)) if t.has_tune => {
                d.tune_tiles[..n].copy_from_slice(&s.tune_tiles[..n])
            }
            _ => {}
        }
    }

    fn apply_simple(&self, ed: &mut Editor, value: i32) {
        let num_images = ed.map().images.len() as i32;
        let mut l = self.layer.borrow_mut();
        let t = l.tiles_mut().unwrap();
        match self.prop {
            tiles_prop::IMAGE => {
                if value == -1 || num_images == 0 {
                    t.image = -1;
                } else {
                    t.image = value % num_images;
                    t.automapper_config = -1;
                }
            }
            tiles_prop::COLOR => {
                let color_pick = renet_ui::color::unpack_alpha_last(value as u32, true);
                t.color.r = (color_pick.r * 255.0) as i32;
                t.color.g = (color_pick.g * 255.0) as i32;
                t.color.b = (color_pick.b * 255.0) as i32;
                t.color.a = (color_pick.a * 255.0) as i32;

                let mut ctx = ed.color_picker_popup_context.borrow_mut();
                ctx.rgba_color = color_pick;
                ctx.hsla_color_value = renet_ui::color::rgb_to_hsl(color_pick);
                ctx.hsva_color = renet_ui::color::hsl_to_hsv(ctx.hsla_color_value);
            }
            tiles_prop::COLOR_ENV => t.color_env = value,
            tiles_prop::COLOR_ENV_OFFSET => t.color_env_offset = value,
            tiles_prop::AUTOMAPPER => t.automapper_config = value,
            tiles_prop::LIVE_GAMETILES => t.live_game_tiles = value != 0,
            tiles_prop::SEED => t.seed = value,
            _ => {}
        }
    }
}

impl EditorAction for ActionEditLayerTilesProp {
    fn undo(&mut self, ed: &mut Editor) {
        let _ = (self.group_index, self.layer_index);
        match self.prop {
            tiles_prop::WIDTH | tiles_prop::HEIGHT => {
                let (w, h) = size_of(&self.layer);
                if self.prop == tiles_prop::HEIGHT {
                    layer_resize(ed.map(), &self.layer, w, self.previous);
                } else {
                    layer_resize(ed.map(), &self.layer, self.previous, h);
                }

                self.restore_layer(LAYERTYPE_TILES, &self.layer);
                let hs = has(&self.layer);
                if hs.game || hs.front || hs.switch || hs.speedup || hs.tune {
                    let m = ed.map();
                    if !hs.front
                        && let Some(l) = m.front_layer()
                    {
                        self.restore_layer(LAYERTYPE_FRONT, &l);
                    }
                    if !hs.tele
                        && let Some(l) = m.tele_layer()
                    {
                        self.restore_layer(LAYERTYPE_TELE, &l);
                    }
                    if !hs.switch
                        && let Some(l) = m.switch_layer()
                    {
                        self.restore_layer(LAYERTYPE_SWITCH, &l);
                    }
                    if !hs.speedup
                        && let Some(l) = m.speedup_layer()
                    {
                        self.restore_layer(LAYERTYPE_SPEEDUP, &l);
                    }
                    if !hs.tune
                        && let Some(l) = m.tune_layer()
                    {
                        self.restore_layer(LAYERTYPE_TUNE, &l);
                    }
                    if !hs.game
                        && let Some(l) = m.game_layer()
                    {
                        self.restore_layer(LAYERTYPE_GAME, &l);
                    }
                }
            }
            tiles_prop::SHIFT => self.restore_layer(LAYERTYPE_TILES, &self.layer),
            tiles_prop::SHIFT_BY => ed.map_mut().shift_by = self.previous,
            _ => self.apply_simple(ed, self.previous),
        }
        ed.map().on_modify();
    }

    fn redo(&mut self, ed: &mut Editor) {
        match self.prop {
            tiles_prop::WIDTH | tiles_prop::HEIGHT => {
                let (w, h) = size_of(&self.layer);
                if self.prop == tiles_prop::HEIGHT {
                    layer_resize(ed.map(), &self.layer, w, self.current);
                } else {
                    layer_resize(ed.map(), &self.layer, self.current, h);
                }

                let hs = has(&self.layer);
                if hs.game || hs.front || hs.switch || hs.speedup || hs.tune {
                    let (w, h) = size_of(&self.layer);
                    let m = ed.map();
                    for (cond, l) in [
                        (!hs.front, m.front_layer()),
                        (!hs.tele, m.tele_layer()),
                        (!hs.switch, m.switch_layer()),
                        (!hs.speedup, m.speedup_layer()),
                        (!hs.tune, m.tune_layer()),
                        (!hs.game, m.game_layer()),
                    ] {
                        if cond && let Some(l) = l {
                            layer_resize(m, &l, w, h);
                        }
                    }
                }
            }
            tiles_prop::SHIFT => layer_shift(ed.map(), &self.layer, self.current),
            tiles_prop::SHIFT_BY => ed.map_mut().shift_by = self.current,
            _ => self.apply_simple(ed, self.current),
        }
        ed.map().on_modify();
    }

    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `CEditorActionEditLayerQuadsProp` and `CEditorActionEditLayerSoundsProp`:
/// the image of a quads layer or the sound of a sounds layer.
pub struct ActionEditLayerResourceProp {
    layer: LayerRef,
    previous: i32,
    current: i32,
    display_text: String,
}

impl ActionEditLayerResourceProp {
    pub fn new(
        map: &EditorMap,
        group_index: i32,
        layer_index: i32,
        previous: i32,
        current: i32,
    ) -> Self {
        let layer = map.groups[group_index as usize].borrow().layers[layer_index as usize].clone();
        let text = if layer.borrow().quads().is_some() {
            format!("Edit quads layer {layer_index} in group {group_index} image property")
        } else {
            format!("Edit sounds layer {layer_index} in group {group_index} sound property")
        };
        ActionEditLayerResourceProp {
            layer,
            previous,
            current,
            display_text: text,
        }
    }

    fn apply(&self, ed: &mut Editor, value: i32) {
        let num_images = ed.map().images.len() as i32;
        let num_sounds = ed.map().sounds.len() as i32;
        {
            let mut l = self.layer.borrow_mut();
            match &mut l.kind {
                LayerKind::Quads(q) => {
                    q.image = if value >= 0 && num_images > 0 {
                        value % num_images
                    } else {
                        -1
                    };
                }
                LayerKind::Sounds(s) => {
                    s.sound = if value >= 0 && num_sounds > 0 {
                        value % num_sounds
                    } else {
                        -1
                    };
                }
                LayerKind::Tiles(_) => {}
            }
        }
        ed.map().on_modify();
    }
}

impl EditorAction for ActionEditLayerResourceProp {
    fn undo(&mut self, ed: &mut Editor) {
        self.apply(ed, self.previous);
    }
    fn redo(&mut self, ed: &mut Editor) {
        self.apply(ed, self.current);
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

fn index_of<T>(v: &[Rc<T>], x: &Rc<T>) -> i32 {
    v.iter()
        .position(|e| Rc::ptr_eq(e, x))
        .map_or(v.len() as i32, |p| p as i32)
}

impl Editor {
    fn default_tracker_indices(&self) -> (i32, i32) {
        let m = self.map();
        (m.selected_group, m.selected_layers[0])
    }

    /// `m_LayerGroupPropTracker.Begin/End` around a group property edit.
    fn group_tracker_value(&self, prop: i32) -> i32 {
        let m = self.map();
        let g = m.trackers.layer_group_object.clone();
        let Some(g) = g else { return 0 };
        let g = g.borrow();
        match prop {
            0 => m.selected_group,
            1 => g.offset_x,
            2 => g.offset_y,
            3 => g.parallax_x,
            4 => g.parallax_y,
            5 => g.use_clipping,
            6 => g.clip_x,
            7 => g.clip_y,
            8 => g.clip_w,
            9 => g.clip_h,
            _ => 0,
        }
    }

    /// `PopupGroup`.
    pub(crate) fn popup_group(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: UiRect,
        _active: bool,
    ) -> PopupResult {
        // remove group button
        let (mut view, button) = view.h_split_bottom(12.0);
        let selected_group = self.map().selected_group().unwrap();
        let is_game_group = self
            .map()
            .game_group
            .as_ref()
            .is_some_and(|g| Rc::ptr_eq(g, &selected_group));

        // don't allow deletion of game group
        if !is_game_group {
            if self.do_button_editor(
                ui,
                sid("PopupGroup:s_DeleteButton"),
                "Delete group",
                0,
                &button,
                BUTTONFLAG_LEFT,
                Some("Delete the group."),
            ) != 0
            {
                let sel = self.map().selected_group;
                let action = ActionGroup::new(self.map(), sel, true);
                self.record_action(HistoryType::Editor, Box::new(action));
                let m = self.map_mut();
                m.delete_group(sel);
                m.selected_group = (sel - 1).max(0);
                return PopupResult::CloseCurrent;
            }
        } else if self.do_button_editor(
            ui,
            sid("PopupGroup:s_DeleteButton"),
            "Clean up game tiles",
            0,
            &button,
            BUTTONFLAG_LEFT,
            Some("Remove game tiles that aren't based on a layer."),
        ) != 0
        {
            self.clean_up_game_tiles();
            return PopupResult::CloseCurrent;
        }

        let game = selected_group.borrow().game_group;
        let m = self.map();
        let rows = [
            (game && m.tele_layer().is_none(), QuickAction::AddTeleLayer),
            (
                game && m.speedup_layer().is_none(),
                QuickAction::AddSpeedupLayer,
            ),
            (game && m.tune_layer().is_none(), QuickAction::AddTuneLayer),
            (
                game && m.front_layer().is_none(),
                QuickAction::AddFrontLayer,
            ),
            (
                game && m.switch_layer().is_none(),
                QuickAction::AddSwitchLayer,
            ),
            (true, QuickAction::AddQuadsLayer),
            (true, QuickAction::AddTileLayer),
            (true, QuickAction::AddSoundLayer),
        ];
        for (show, qa) in rows {
            if !show {
                continue;
            }
            let button;
            (view, _) = view.h_split_bottom(5.0);
            (view, button) = view.h_split_bottom(12.0);
            if self.do_button_editor(
                ui,
                self.qa.id(qa),
                qa.label(),
                0,
                &button,
                BUTTONFLAG_LEFT,
                Some(qa.description()),
            ) != 0
            {
                self.qa_call(ui, qa);
                return PopupResult::CloseCurrent;
            }
        }

        // group name
        if !game {
            let mut button;
            (view, _) = view.h_split_bottom(5.0);
            (view, button) = view.h_split_bottom(12.0);
            ui.label(&button, "Name:", 10.0, TEXTALIGN_ML);
            (_, button) = button.v_split_left(40.0);
            let input = GROUP_NAME_INPUT.with(|i| i.clone());
            let name = selected_group.borrow().name.clone();
            if *input.string() != *name {
                input.set(&name);
            }
            if self.do_edit_box(
                ui,
                &input,
                &button,
                10.0,
                renet_graphics::Corners::ALL,
                None,
                &[],
            ) {
                selected_group.borrow_mut().name = input.string().to_owned();
                self.map().on_modify();
            }
        }

        let (props, n) = {
            let m = self.map();
            let g = selected_group.borrow();
            let num_groups = m.groups.len() as i32;
            let mut props = [
                Property::new("Order", m.selected_group, PropType::Int, 0, num_groups - 1),
                Property::new("Pos X", -g.offset_x, PropType::Int, -1_000_000, 1_000_000),
                Property::new("Pos Y", -g.offset_y, PropType::Int, -1_000_000, 1_000_000),
                Property::new("Para X", g.parallax_x, PropType::Int, -1_000_000, 1_000_000),
                Property::new("Para Y", g.parallax_y, PropType::Int, -1_000_000, 1_000_000),
                Property::new("Use Clipping", g.use_clipping, PropType::Bool, 0, 1),
                Property::new("Clip X", g.clip_x, PropType::Int, -1_000_000, 1_000_000),
                Property::new("Clip Y", g.clip_y, PropType::Int, -1_000_000, 1_000_000),
                Property::new("Clip W", g.clip_w, PropType::Int, 0, 1_000_000),
                Property::new("Clip H", g.clip_h, PropType::Int, 0, 1_000_000),
            ];
            // cut the properties that aren't needed
            if g.game_group {
                props[1].name = None;
            }
            (props, 10)
        };
        let _ = n;

        let res = GROUP_PROP_IDS
            .with(|ids| self.do_properties_with_state(ui, &mut view, &props, ids, &[]));
        let (state, prop, new_val) = (res.state, res.prop, res.new_val);
        if prop != -1 && (state == EditState::End || state == EditState::OneGo) {
            self.map().on_modify();
        }

        // m_LayerGroupPropTracker.Begin
        {
            let (gi, li) = self.default_tracker_indices();
            if !self.map().trackers.layer_group.tracking && prop != -1 {
                self.map_mut().trackers.layer_group_object = Some(selected_group.clone());
            }
            let v = self.group_tracker_value(prop);
            self.map_mut()
                .trackers
                .layer_group
                .begin(prop, state, gi, li, |_| v);
        }

        if prop == 0 {
            let m = self.map_mut();
            m.selected_group = m.move_group(m.selected_group, new_val);
        }

        // these can not be changed on the game group
        if !game {
            let group = self.map().selected_group().unwrap();
            let mut g = group.borrow_mut();
            match prop {
                3 => g.parallax_x = new_val,
                4 => g.parallax_y = new_val,
                1 => g.offset_x = -new_val,
                2 => g.offset_y = -new_val,
                5 => g.use_clipping = new_val,
                6 => g.clip_x = new_val,
                7 => g.clip_y = new_val,
                8 => g.clip_w = new_val,
                9 => g.clip_h = new_val,
                _ => {}
            }
        }

        // m_LayerGroupPropTracker.End
        {
            let (gi, li) = self.default_tracker_indices();
            let v = self.group_tracker_value(prop);
            let end = self.map_mut().trackers.layer_group.end(
                prop,
                state,
                gi,
                li,
                |_| v,
                |t, v| v != t.original_value,
            );
            if let Some(value) = end {
                let original = self.map().trackers.layer_group.original_value;
                let action = ActionEditGroupProp::new(
                    self.map().selected_group,
                    group_prop_from(prop),
                    original,
                    value,
                );
                self.record_action(HistoryType::Editor, Box::new(action));
            }
        }

        PopupResult::KeepOpen
    }

    /// The "Clean up game tiles" button of `PopupGroup`.
    fn clean_up_game_tiles(&mut self) {
        let m = self.map();
        let game_group = m.game_group.clone().unwrap();
        let game_layer = m.game_layer().unwrap();

        // gather all tile layers
        let mut layers = Vec::new();
        let mut game_layer_index = -1;
        for (layer_index, layer) in game_group.borrow().layers.iter().enumerate() {
            if !Rc::ptr_eq(layer, &game_layer) && layer.borrow().type_ == LAYERTYPE_TILES {
                layers.push(layer.clone());
            } else if Rc::ptr_eq(layer, &game_layer) {
                game_layer_index = layer_index as i32;
            }
        }

        // search for unneeded game tiles
        let (w, h) = size_of(&game_layer);
        for y in 0..h {
            for x in 0..w {
                let index = game_layer.borrow().tiles().unwrap().tiles[(y * w + x) as usize].index;
                if index > TILE_NOHOOK as u8 {
                    continue;
                }

                let found = layers.iter().any(|l| {
                    let l = l.borrow();
                    let t = l.tiles().unwrap();
                    x < t.width && y < t.height && t.tiles[(y * t.width + x) as usize].index != 0
                });

                let mut tile = game_layer.borrow().get_tile(x, y);
                if !found && tile.index != TILE_AIR as u8 {
                    tile.index = TILE_AIR as u8;
                    self.tiles_set_tile(&game_layer, x, y, tile);
                    self.map().on_modify();
                }
            }
        }

        let history = {
            let mut l = game_layer.borrow_mut();
            let t = l.tiles_mut().unwrap();
            if t.tiles_history.is_empty() {
                None
            } else {
                let h = std::mem::take(&mut t.tiles_history);
                t.clear_history();
                Some(h)
            }
        };
        if let Some(history) = history {
            if game_layer_index == -1 {
                log::info!(target: "editor", "failed to record action (GameLayerIndex not found)");
            } else {
                // record undo
                let action = ActionTileChanges::new(
                    self.map(),
                    self.map().selected_group,
                    game_layer_index,
                    "Clean up game tiles",
                    history,
                );
                self.record_action(HistoryType::Editor, Box::new(action));
            }
        }
    }

    /// `PopupLayer`.
    pub(crate) fn popup_layer(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: UiRect,
        _active: bool,
    ) -> PopupResult {
        let mut view = view;
        let current_group = self.map().groups[self.map().selected_group as usize].clone();
        let Some(current_layer) = self.map().selected_layer(0) else {
            return PopupResult::CloseCurrent;
        };

        if self.render_layers_state.layer_popup_layers.len() > 1 {
            return self.render_common_properties(ui, &mut view);
        }

        let entities_layer = current_layer.borrow().is_entities_layer();
        let is_game_layer = self
            .map()
            .game_layer()
            .is_some_and(|g| Rc::ptr_eq(&g, &current_layer));

        // delete button
        if !is_game_layer {
            // entities layers except the game layer can be deleted
            let delete_button;
            (view, delete_button) = view.h_split_bottom(12.0);
            let qa = QuickAction::DeleteLayer;
            if self.do_button_editor(
                ui,
                self.qa.id(qa),
                qa.label(),
                0,
                &delete_button,
                BUTTONFLAG_LEFT,
                Some(qa.description()),
            ) != 0
            {
                self.qa_call(ui, qa);
                return PopupResult::CloseCurrent;
            }
        }

        // duplicate button
        if !entities_layer {
            // entities layers cannot be duplicated
            let duplicate_button;
            (view, _) = view.h_split_bottom(4.0);
            (view, duplicate_button) = view.h_split_bottom(12.0);
            if self.do_button_editor(
                ui,
                sid("PopupLayer:s_DuplicationButton"),
                "Duplicate layer",
                0,
                &duplicate_button,
                BUTTONFLAG_LEFT,
                Some("Create an identical copy of the selected layer."),
            ) != 0
            {
                let layer_index = self.map().selected_layers[0];
                current_group.borrow_mut().duplicate_layer(layer_index);
                let action = ActionAddLayer::new(
                    self.map(),
                    self.map().selected_group,
                    layer_index + 1,
                    true,
                );
                self.record_action(HistoryType::Editor, Box::new(action));
                return PopupResult::CloseCurrent;
            }
        }

        // layer name
        if !entities_layer {
            // name cannot be changed for entities layers
            let label;
            (view, _) = view.h_split_bottom(5.0);
            (view, label) = view.h_split_bottom(12.0);
            let (label, edit_box) = label.v_split_left(40.0);
            ui.label(&label, "Name:", 10.0, TEXTALIGN_ML);
            let input = LAYER_NAME_INPUT.with(|i| i.clone());
            let name = current_layer.borrow().name.clone();
            if *input.string() != *name {
                input.set(&name);
            }
            if self.do_edit_box(
                ui,
                &input,
                &edit_box,
                10.0,
                renet_graphics::Corners::ALL,
                None,
                &[],
            ) {
                current_layer.borrow_mut().name = input.string().to_owned();
                self.map().on_modify();
            }
        }

        // spacing if any button was rendered
        if !entities_layer || !is_game_layer {
            (view, _) = view.h_split_bottom(10.0);
        }

        let mut props = {
            let m = self.map();
            [
                Property::new(
                    "Group",
                    m.selected_group,
                    PropType::Int,
                    0,
                    m.groups.len() as i32 - 1,
                ),
                Property::new(
                    "Order",
                    m.selected_layers[0],
                    PropType::Int,
                    0,
                    current_group.borrow().layers.len() as i32 - 1,
                ),
                Property::new(
                    "Detail",
                    current_layer.borrow().flags & LAYERFLAG_DETAIL,
                    PropType::Bool,
                    0,
                    1,
                ),
            ]
        };

        // don't use Group and Detail from the selection if this is an entities layer
        if entities_layer {
            props[0].type_ = PropType::Null;
            props[2].type_ = PropType::Null;
        }

        let res = LAYER_PROP_IDS
            .with(|ids| self.do_properties_with_state(ui, &mut view, &props, ids, &[]));
        let (state, prop, new_val) = (res.state, res.prop, res.new_val);
        if prop != -1 && (state == EditState::End || state == EditState::OneGo) {
            self.map().on_modify();
        }

        // m_LayerPropTracker.Begin
        {
            let (gi, li) = self.default_tracker_indices();
            if !self.map().trackers.layer.tracking && prop != -1 {
                self.map_mut().trackers.layer_object = Some(current_layer.clone());
            }
            let flags = current_layer.borrow().flags;
            self.map_mut()
                .trackers
                .layer
                .begin(prop, state, gi, li, |t| layer_prop_value(t, prop, flags));
        }

        if prop == 1 {
            let li = self.map().selected_layers[0];
            let index = current_group.borrow_mut().move_layer(li, new_val);
            self.map_mut().select_layer(index, -1);
        } else if prop == 0 {
            let m = self.map_mut();
            if new_val >= 0 && (new_val as usize) < m.groups.len() && new_val != m.selected_group {
                {
                    let mut cg = current_group.borrow_mut();
                    if let Some(pos) = cg.layers.iter().position(|l| Rc::ptr_eq(l, &current_layer))
                    {
                        cg.layers.remove(pos);
                    }
                }
                m.groups[new_val as usize]
                    .borrow_mut()
                    .layers
                    .push(current_layer.clone());
                m.selected_group = new_val;
                let n = m.groups[new_val as usize].borrow().layers.len() as i32;
                m.select_layer(n - 1, -1);
            }
        } else if prop == 2 {
            let mut l = current_layer.borrow_mut();
            l.flags &= !LAYERFLAG_DETAIL;
            if new_val != 0 {
                l.flags |= LAYERFLAG_DETAIL;
            }
        }

        // m_LayerPropTracker.End
        {
            let (gi, li) = self.default_tracker_indices();
            let flags = self
                .map()
                .trackers
                .layer_object
                .as_ref()
                .map_or(0, |l| l.borrow().flags);
            let end = self.map_mut().trackers.layer.end(
                prop,
                state,
                gi,
                li,
                |t| layer_prop_value(t, prop, flags),
                |t, v| v != t.original_value,
            );
            if let Some(value) = end {
                let t = self.map().trackers.layer;
                let action: ActionBox = if prop == 0 {
                    Box::new(ActionEditLayersGroupAndOrder::new(
                        t.original_group_index,
                        &[t.original_layer_index],
                        t.current_group_index,
                        &[t.current_layer_index],
                    ))
                } else {
                    Box::new(ActionEditLayerProp::new(
                        self.map(),
                        t.current_group_index,
                        t.current_layer_index,
                        if prop == 1 {
                            LayerProp::Order
                        } else {
                            LayerProp::Hq
                        },
                        t.original_value,
                        value,
                    ))
                };
                self.record_action(HistoryType::Editor, action);
            }
        }

        let kind = current_layer.borrow().type_;
        match kind {
            LAYERTYPE_TILES => self.render_tiles_properties(ui, &mut view, &current_layer),
            LAYERTYPE_QUADS | LAYERTYPE_SOUNDS => {
                self.render_resource_properties(ui, &mut view, &current_layer)
            }
            _ => PopupResult::KeepOpen,
        }
    }

    /// `CLayerQuads::RenderProperties` and `CLayerSounds::RenderProperties`.
    fn render_resource_properties(
        &mut self,
        ui: &mut UiCtx<'_>,
        tool_box: &mut UiRect,
        layer: &LayerRef,
    ) -> PopupResult {
        let quads = layer.borrow().quads().is_some();
        let value = {
            let l = layer.borrow();
            match &l.kind {
                LayerKind::Quads(q) => q.image,
                LayerKind::Sounds(s) => s.sound,
                LayerKind::Tiles(_) => 0,
            }
        };
        let props = [if quads {
            Property::new("Image", value, PropType::Image, -1, 0)
        } else {
            Property::new("Sound", value, PropType::Sound, -1, 0)
        }];

        let ids = if quads {
            &QUADS_PROP_IDS
        } else {
            &SOUNDS_PROP_IDS
        };
        let res = ids.with(|ids| self.do_properties_with_state(ui, tool_box, &props, ids, &[]));
        let (state, prop, new_val) = (res.state, res.prop, res.new_val);
        if prop != -1 && (state == EditState::End || state == EditState::OneGo) {
            self.map().on_modify();
        }

        let value_of = |l: &LayerRef| -> i32 {
            match &l.borrow().kind {
                LayerKind::Quads(q) => q.image,
                LayerKind::Sounds(s) => s.sound,
                LayerKind::Tiles(_) => 0,
            }
        };

        // Begin
        {
            let (gi, li) = self.default_tracker_indices();
            let tr = &mut self.map_mut().trackers;
            let (tracker, object) = if quads {
                (&mut tr.layer_quads, &mut tr.layer_quads_object)
            } else {
                (&mut tr.layer_sounds, &mut tr.layer_sounds_object)
            };
            if !tracker.tracking && prop != -1 {
                *object = Some(layer.clone());
            }
            let v = value_of(layer);
            tracker.begin(prop, state, gi, li, |_| v);
        }

        if prop == 0 {
            let num = if quads {
                self.map().images.len()
            } else {
                self.map().sounds.len()
            } as i32;
            let mut l = layer.borrow_mut();
            let v = if new_val >= 0 { new_val % num } else { -1 };
            match &mut l.kind {
                LayerKind::Quads(q) => q.image = v,
                LayerKind::Sounds(s) => s.sound = v,
                LayerKind::Tiles(_) => {}
            }
        }

        // End
        {
            let (gi, li) = self.default_tracker_indices();
            let v = value_of(layer);
            let tr = &mut self.map_mut().trackers;
            let tracker = if quads {
                &mut tr.layer_quads
            } else {
                &mut tr.layer_sounds
            };
            let end = tracker.end(prop, state, gi, li, |_| v, |t, v| v != t.original_value);
            if let Some(value) = end {
                let t = *tracker;
                let action = ActionEditLayerResourceProp::new(
                    self.map(),
                    t.original_group_index,
                    t.original_layer_index,
                    t.original_value,
                    value,
                );
                self.record_action(HistoryType::Editor, Box::new(action));
            }
        }

        PopupResult::KeepOpen
    }

    /// `CLayerTiles::CanFillGameTiles`.
    fn layer_can_fill_game_tiles(&self, layer: &LayerRef) -> bool {
        if layer.borrow().is_entities_layer() {
            return false;
        }
        let m = self.map();
        let g = m.groups[m.selected_group as usize].borrow();
        // Game tiles can only be constructed if the layer is relative to the game layer
        g.offset_x % 32 == 0 && g.offset_y % 32 == 0 && g.parallax_x == 100 && g.parallax_y == 100
    }

    /// `PopupSelectGametileOpInvoke`.
    fn popup_select_gametile_op_invoke(&mut self, ui: &mut UiCtx<'_>, x: f32, y: f32) {
        GAMETILE_OP_SELECTED.with(|s| s.set(-1));
        ui.do_popup_menu(
            sid("s_PopupSelectGametileOpId"),
            x,
            y,
            120.0,
            GAME_TILE_OP_NAMES.len() as f32 * 14.0 + 10.0,
            crate::popups::editor_popup(Editor::popup_select_gametile_op),
            renet_ui::PopupMenuProperties::default(),
        );
    }

    /// `PopupSelectGameTileOpResult`.
    fn popup_select_gametile_op_result() -> i32 {
        GAMETILE_OP_SELECTED.with(|s| {
            let r = s.get();
            if r < 0 {
                return -1;
            }
            s.set(-1);
            r
        })
    }

    /// `PopupSelectGametileOp`.
    fn popup_select_gametile_op(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: UiRect,
        _active: bool,
    ) -> PopupResult {
        let previous_selected = GAMETILE_OP_SELECTED.with(|s| s.get());
        let mut view = view;
        for (i, name) in GAME_TILE_OP_NAMES.iter().enumerate() {
            let button;
            (_, view) = view.h_split_top(2.0);
            (button, view) = view.h_split_top(12.0);
            if self.do_button_editor(
                ui,
                sid(&format!("s_apGametileOpButtonNames:{i}")),
                name,
                0,
                &button,
                BUTTONFLAG_LEFT,
                None,
            ) != 0
            {
                GAMETILE_OP_SELECTED.with(|s| s.set(i as i32));
            }
        }
        if GAMETILE_OP_SELECTED.with(|s| s.get()) == previous_selected {
            PopupResult::KeepOpen
        } else {
            PopupResult::CloseCurrent
        }
    }

    /// `CLayerTiles::FillGameTiles`.
    pub(crate) fn fill_game_tiles(&mut self, layer: &LayerRef, fill: i32) {
        if !self.layer_can_fill_game_tiles(layer) {
            return;
        }

        let result = match fill {
            0 => TILE_AIR,
            1 => TILE_SOLID,
            2 => TILE_DEATH,
            3 => TILE_NOHOOK,
            4 => TILE_THROUGH_CUT,
            5 => TILE_FREEZE,
            6 => TILE_UNFREEZE,
            7 => TILE_DFREEZE,
            8 => TILE_DUNFREEZE,
            9 => TILE_TELECHECKIN,
            10 => TILE_TELECHECKINEVIL,
            11 => TILE_LFREEZE,
            12 => TILE_LUNFREEZE,
            _ => -1,
        };
        if result <= -1 {
            return;
        }

        let (offset_x, offset_y) = {
            let m = self.map();
            let g = m.groups[m.selected_group as usize].borrow();
            (-g.offset_x / 32, -g.offset_y / 32)
        };
        layer.borrow_mut().tiles_mut().unwrap().fill_game_tile = result;
        let (w, h) = size_of(layer);

        let mut actions: Vec<ActionBox> = Vec::new();
        let m = self.map();
        let g_layer = m.game_layer().unwrap();
        let game_group = m.game_group.clone().unwrap();
        let game_layer_index = index_of(&game_group.borrow().layers, &g_layer);
        let game_group_index = index_of(&m.groups, &game_group);

        let mut push_resize = |ed: &Editor,
                               actions: &mut Vec<ActionBox>,
                               layer_index: i32,
                               saved: &SavedLayers,
                               prev: (i32, i32),
                               new: (i32, i32)| {
            let mut a1 = ActionEditLayerTilesProp::new(
                ed.map(),
                game_group_index,
                layer_index,
                tiles_prop::WIDTH,
                prev.0,
                new.0,
            );
            let mut a2 = ActionEditLayerTilesProp::new(
                ed.map(),
                game_group_index,
                layer_index,
                tiles_prop::HEIGHT,
                prev.1,
                new.1,
            );
            a1.set_saved_layers(saved);
            a2.set_saved_layers(saved);
            actions.push(Box::new(a1));
            actions.push(Box::new(a2));
        };

        if result != TILE_TELECHECKIN && result != TILE_TELECHECKINEVIL {
            let (gw, gh) = size_of(&g_layer);
            if gw < w + offset_x || gh < h + offset_y {
                let mut saved = SavedLayers::new();
                let dup = Rc::new(g_layer.borrow().duplicate());
                saved.insert(LAYERTYPE_TILES, dup.clone());
                saved.insert(LAYERTYPE_GAME, dup);

                let new_w = if gw < w + offset_x { w + offset_x } else { gw };
                let new_h = if gh < h + offset_y { h + offset_y } else { gh };
                layer_resize(self.map(), &g_layer, new_w, new_h);
                push_resize(
                    self,
                    &mut actions,
                    game_layer_index,
                    &saved,
                    (gw, gh),
                    (new_w, new_h),
                );
            }

            let mut changes = 0;
            for y in (if offset_y < 0 { -offset_y } else { 0 })..h {
                for x in (if offset_x < 0 { -offset_x } else { 0 })..w {
                    if layer.borrow().get_tile(x, y).index != 0 {
                        let tile = Tile {
                            index: result as u8,
                            ..Tile::default()
                        };
                        self.tiles_set_tile(&g_layer, x + offset_x, y + offset_y, tile);
                        changes += 1;
                    }
                }
            }

            actions.push(Box::new(BrushDrawAction::new(self.map(), game_group_index)));
            let display = format!(
                "Construct '{}' game tiles (x{})",
                GAME_TILE_OP_NAMES[fill as usize], changes
            );
            self.record_action(
                HistoryType::Editor,
                Box::new(ActionBulk::new(actions, Some(&display), true)),
            );
        } else {
            if self.map().tele_layer().is_none() {
                let tele = Layer::new_tele(&self.map().shared, w, h).into_ref();
                self.map_mut().make_tele_layer(tele.clone());
                game_group.borrow_mut().add_layer(tele.clone());

                let n = game_group.borrow().layers.len() as i32;
                actions.push(Box::new(ActionAddLayer::new(
                    self.map(),
                    game_group_index,
                    n - 1,
                    false,
                )));

                let (gw, gh) = size_of(&g_layer);
                if w != gw || h > gh {
                    let mut saved = SavedLayers::new();
                    let dup = Rc::new(g_layer.borrow().duplicate());
                    saved.insert(LAYERTYPE_TILES, dup.clone());
                    saved.insert(LAYERTYPE_GAME, dup);

                    let new_w = if w > gw { w } else { gw };
                    let new_h = if h > gh { h } else { gh };
                    layer_resize(self.map(), &tele, new_w, new_h);
                    push_resize(
                        self,
                        &mut actions,
                        game_layer_index,
                        &saved,
                        (gw, gh),
                        (new_w, new_h),
                    );
                }
            }

            let t_layer = self.map().tele_layer().unwrap();
            let tele_layer_index = index_of(&game_group.borrow().layers, &t_layer);

            let (tw, th) = size_of(&t_layer);
            if tw < w + offset_x || th < h + offset_y {
                let mut saved = SavedLayers::new();
                let dup = Rc::new(t_layer.borrow().duplicate());
                saved.insert(LAYERTYPE_TILES, dup.clone());
                saved.insert(LAYERTYPE_TELE, dup);

                let new_w = if tw < w + offset_x { w + offset_x } else { tw };
                let new_h = if th < h + offset_y { h + offset_y } else { th };
                layer_resize(self.map(), &t_layer, new_w, new_h);
                push_resize(
                    self,
                    &mut actions,
                    tele_layer_index,
                    &saved,
                    (tw, th),
                    (new_w, new_h),
                );
            }

            let mut changes = 0;
            for y in (if offset_y < 0 { -offset_y } else { 0 })..h {
                for x in (if offset_x < 0 { -offset_x } else { 0 })..w {
                    if layer.borrow().get_tile(x, y).index != 0 {
                        let mut tl = t_layer.borrow_mut();
                        let t = tl.tiles_mut().unwrap();
                        let tile_index = ((y + offset_y) * t.width + x + offset_x) as usize;
                        changes += 1;
                        if let TilesSpecial::Tele(s) = &mut t.special {
                            let previous = crate::brush::tele_data(
                                &s.tele_tiles[tile_index],
                                &t.tiles[tile_index],
                            );

                            t.tiles[tile_index].index = (TILE_AIR + result) as u8;
                            s.tele_tiles[tile_index].number = 1;
                            s.tele_tiles[tile_index].type_ = (TILE_AIR + result) as u8;

                            let current = crate::brush::tele_data(
                                &s.tele_tiles[tile_index],
                                &t.tiles[tile_index],
                            );
                            crate::brush::record_special(
                                &mut s.history,
                                x + offset_x,
                                y + offset_y,
                                previous,
                                current,
                            );
                        }
                    }
                }
            }

            actions.push(Box::new(BrushDrawAction::new(self.map(), game_group_index)));
            let display = format!("Construct 'tele' game tiles (x{changes})");
            self.record_action(
                HistoryType::Editor,
                Box::new(ActionBulk::new(actions, Some(&display), true)),
            );
        }
    }

    /// `CLayerTilesPropTracker::PropToValue`.
    fn tiles_tracker_value(&self, prop: i32) -> i32 {
        let Some(l) = self.map().trackers.layer_tiles_object.clone() else {
            return 0;
        };
        let l = l.borrow();
        let t = l.tiles().unwrap();
        match prop {
            tiles_prop::AUTOMAPPER => t.automapper_config,
            tiles_prop::LIVE_GAMETILES => i32::from(t.live_game_tiles),
            tiles_prop::COLOR => pack_color(&t.color),
            tiles_prop::COLOR_ENV => t.color_env,
            tiles_prop::COLOR_ENV_OFFSET => t.color_env_offset,
            tiles_prop::HEIGHT => t.height,
            tiles_prop::WIDTH => t.width,
            tiles_prop::IMAGE => t.image,
            tiles_prop::SEED => t.seed,
            tiles_prop::SHIFT_BY => self.map().shift_by,
            _ => 0,
        }
    }

    /// `CLayerTiles::RenderProperties`.
    fn render_tiles_properties(
        &mut self,
        ui: &mut UiCtx<'_>,
        tool_box: &mut UiRect,
        layer: &LayerRef,
    ) -> PopupResult {
        let entities_layer = layer.borrow().is_entities_layer();

        if self.layer_can_fill_game_tiles(layer) {
            let button;
            (*tool_box, button) = tool_box.h_split_bottom(12.0);

            let game_tile_to_op = |tile_index: i32| -> usize {
                match tile_index {
                    TILE_AIR => 0,
                    TILE_SOLID => 1,
                    TILE_DEATH => 2,
                    TILE_NOHOOK => 3,
                    TILE_THROUGH_CUT => 4,
                    TILE_FREEZE => 5,
                    TILE_UNFREEZE => 6,
                    TILE_DFREEZE => 7,
                    TILE_DUNFREEZE => 8,
                    TILE_TELECHECKIN => 9,
                    TILE_TELECHECKINEVIL => 10,
                    TILE_LFREEZE => 11,
                    TILE_LUNFREEZE => 12,
                    _ => 0,
                }
            };

            let mut buf = "Game tiles".to_owned();
            {
                let l = layer.borrow();
                let t = l.tiles().unwrap();
                if t.live_game_tiles {
                    let op = game_tile_to_op(t.fill_game_tile);
                    if op != 0 {
                        buf = format!("Game tiles: {}", GAME_TILE_OP_NAMES[op]);
                    }
                }
            }
            if self.do_button_editor(
                ui,
                sid("RenderProperties:s_GameTilesButton"),
                &buf,
                0,
                &button,
                BUTTONFLAG_LEFT,
                Some("Construct game tiles from this layer."),
            ) != 0
            {
                let (x, y) = (ui.mouse_x(), ui.mouse_y());
                self.popup_select_gametile_op_invoke(ui, x, y);
            }
            let selected = Self::popup_select_gametile_op_result();
            self.fill_game_tiles(layer, selected);
        }

        let is_game_layer = self
            .map()
            .game_layer()
            .is_some_and(|g| Rc::ptr_eq(&g, layer));
        if !is_game_layer {
            let (image, automapper_config) = {
                let l = layer.borrow();
                let t = l.tiles().unwrap();
                (t.image, t.automapper_config)
            };
            if image >= 0
                && (image as usize) < self.map().images.len()
                && self.map().images[image as usize]
                    .borrow()
                    .automapper
                    .is_loaded()
                && automapper_config != -1
            {
                (*tool_box, _) = tool_box.h_split_bottom(2.0);
                let mut button;
                (*tool_box, button) = tool_box.h_split_bottom(12.0);
                let (seed, auto_automapper) = {
                    let l = layer.borrow();
                    let t = l.tiles().unwrap();
                    (t.seed, t.auto_automapper)
                };
                if seed != 0 {
                    let button_auto;
                    (button, button_auto) = button.v_split_right(16.0);
                    (button, _) = button.v_split_right(2.0);
                    if self.do_button_editor(
                        ui,
                        sid("RenderProperties:s_AutomapperButtonAuto"),
                        "A",
                        i32::from(auto_automapper),
                        &button_auto,
                        BUTTONFLAG_LEFT,
                        Some("Automatically run the automapper after modifications."),
                    ) != 0
                    {
                        let (w, h) = {
                            let mut l = layer.borrow_mut();
                            let t = l.tiles_mut().unwrap();
                            t.auto_automapper = !t.auto_automapper;
                            (t.width, t.height)
                        };
                        self.flag_modified(layer, 0, 0, w, h);
                        // Sometimes pressing that button causes the automap to run so we should be able to undo that
                        let history = {
                            let l = layer.borrow();
                            let t = l.tiles().unwrap();
                            (!t.tiles_history.is_empty()).then(|| t.tiles_history.clone())
                        };
                        if let Some(history) = history {
                            // record undo
                            let action = ActionTileChanges::new(
                                self.map(),
                                self.map().selected_group,
                                self.map().selected_layers[0],
                                "Auto map",
                                history,
                            );
                            self.record_action(HistoryType::Editor, Box::new(action));
                            layer.borrow_mut().tiles_mut().unwrap().clear_history();
                        }
                    }
                }

                if self.do_button_editor(
                    ui,
                    sid("RenderProperties:s_AutomapperButton"),
                    "Automap",
                    0,
                    &button,
                    BUTTONFLAG_LEFT,
                    Some("Run the automapper."),
                ) != 0
                {
                    self.automapper_proceed(layer);
                    // record undo
                    let history = layer.borrow().tiles().unwrap().tiles_history.clone();
                    let action = ActionTileChanges::new(
                        self.map(),
                        self.map().selected_group,
                        self.map().selected_layers[0],
                        "Auto map",
                        history,
                    );
                    self.record_action(HistoryType::Editor, Box::new(action));
                    layer.borrow_mut().tiles_mut().unwrap().clear_history();
                    return PopupResult::CloseCurrent;
                }
            }
        }

        let mut props = {
            let m = self.map();
            let l = layer.borrow();
            let t = l.tiles().unwrap();
            [
                Property::new("Width", t.width, PropType::Int, 2, 100_000),
                Property::new("Height", t.height, PropType::Int, 2, 100_000),
                Property::new("Shift", 0, PropType::Shift, 0, 0),
                Property::new("Shift by", m.shift_by, PropType::Int, 1, 100_000),
                Property::new("Image", t.image, PropType::Image, 0, 0),
                Property::new("Color", pack_color(&t.color), PropType::Color, 0, 0),
                Property::new("Color Env", t.color_env + 1, PropType::Envelope, 0, 0),
                Property::new(
                    "Color TO",
                    t.color_env_offset,
                    PropType::Int,
                    -1_000_000,
                    1_000_000,
                ),
                Property::new(
                    "Auto Rule",
                    t.automapper_config,
                    PropType::Automapper,
                    t.image,
                    0,
                ),
                Property::new(
                    "Reference",
                    t.automapper_reference,
                    PropType::AutomapperReference,
                    0,
                    0,
                ),
                Property::new(
                    "Live Gametiles",
                    i32::from(t.live_game_tiles),
                    PropType::Bool,
                    0,
                    1,
                ),
                Property::new("Seed", t.seed, PropType::Int, 0, 1_000_000_000),
            ]
        };
        let image = layer.borrow().tiles().unwrap().image;
        if entities_layer {
            // remove the image and color properties if this is a game layer
            props[tiles_prop::IMAGE as usize].name = None;
            props[tiles_prop::COLOR as usize].name = None;
            props[tiles_prop::AUTOMAPPER as usize].name = None;
            props[tiles_prop::AUTOMAPPER_REFERENCE as usize].name = None;
        }
        if image == -1 {
            props[tiles_prop::AUTOMAPPER as usize].name = None;
            props[tiles_prop::AUTOMAPPER_REFERENCE as usize].name = None;
            props[tiles_prop::SEED as usize].name = None;
        }

        let res = TILES_PROP_IDS
            .with(|ids| self.do_properties_with_state(ui, tool_box, &props, ids, &[]));
        let (state, prop, new_val) = (res.state, res.prop, res.new_val);

        // m_LayerTilesPropTracker.Begin
        {
            let (gi, li) = self.default_tracker_indices();
            if !self.map().trackers.layer_tiles.tracking && prop != -1 {
                self.map_mut().trackers.layer_tiles_object = Some(layer.clone());
            }
            let v = self.tiles_tracker_value(prop);
            let started = self
                .map_mut()
                .trackers
                .layer_tiles
                .begin(prop, state, gi, li, |_| v);
            if started {
                // OnStart
                if prop == tiles_prop::WIDTH || prop == tiles_prop::HEIGHT {
                    let saved = save_layers_for_resize(self.map(), layer);
                    self.map_mut().trackers.layer_tiles_saved = saved;
                } else if prop == tiles_prop::SHIFT {
                    let dup = Rc::new(layer.borrow().duplicate());
                    self.map_mut()
                        .trackers
                        .layer_tiles_saved
                        .insert(LAYERTYPE_TILES, dup);
                }
            }
        }
        self.begin_bulk(HistoryType::Editor);

        match prop {
            tiles_prop::WIDTH | tiles_prop::HEIGHT => {
                if new_val > 1000 && !self.large_layer_was_warned {
                    self.popup_event_type = POPEVENT_LARGELAYER;
                    self.popup_event_activated = true;
                    self.large_layer_was_warned = true;
                }
                let (w, h) = size_of(layer);
                if prop == tiles_prop::WIDTH {
                    layer_resize(self.map(), layer, new_val, h);
                } else {
                    layer_resize(self.map(), layer, w, new_val);
                }
            }
            tiles_prop::SHIFT => layer_shift(self.map(), layer, new_val),
            tiles_prop::SHIFT_BY => self.map_mut().shift_by = new_val,
            tiles_prop::IMAGE => {
                let num_images = self.map().images.len() as i32;
                let mut l = layer.borrow_mut();
                let t = l.tiles_mut().unwrap();
                t.image = new_val;
                if new_val == -1 {
                    t.image = -1;
                } else {
                    t.image = new_val % num_images;
                    t.automapper_config = -1;

                    let img = self.map().images[t.image as usize].clone();
                    let img = img.borrow();
                    if img.width % 16 != 0 || img.height % 16 != 0 {
                        self.popup_event_type = POPEVENT_IMAGEDIV16;
                        self.popup_event_activated = true;
                        t.image = -1;
                    }
                }
            }
            tiles_prop::COLOR => {
                layer.borrow_mut().tiles_mut().unwrap().color = unpack_color(new_val);
            }
            tiles_prop::COLOR_ENV => {
                let num_envelopes = self.map().envelopes.len() as i32;
                let color_env = layer.borrow().tiles().unwrap().color_env;
                let mut index = (new_val - 1).clamp(-1, num_envelopes - 1);
                let step = (index - color_env) % 2;
                if step != 0 {
                    while index >= -1 && index < num_envelopes {
                        if index == -1
                            || self.map().envelopes[index as usize].borrow().get_channels() == 4
                        {
                            layer.borrow_mut().tiles_mut().unwrap().color_env = index;
                            break;
                        }
                        index += step;
                    }
                }
            }
            tiles_prop::COLOR_ENV_OFFSET => {
                layer.borrow_mut().tiles_mut().unwrap().color_env_offset = new_val;
            }
            tiles_prop::SEED => layer.borrow_mut().tiles_mut().unwrap().seed = new_val,
            tiles_prop::AUTOMAPPER => {
                let image = layer.borrow().tiles().unwrap().image;
                let num = if image >= 0 {
                    self.map().images[image as usize]
                        .borrow()
                        .automapper
                        .config_names_num()
                } else {
                    0
                };
                let mut l = layer.borrow_mut();
                let t = l.tiles_mut().unwrap();
                if image >= 0 && num > 0 && new_val >= 0 {
                    t.automapper_config = new_val % num;
                } else {
                    t.automapper_config = -1;
                }
            }
            tiles_prop::AUTOMAPPER_REFERENCE => {
                layer.borrow_mut().tiles_mut().unwrap().automapper_reference = new_val;
            }
            tiles_prop::LIVE_GAMETILES => {
                layer.borrow_mut().tiles_mut().unwrap().live_game_tiles = new_val != 0;
            }
            _ => {}
        }

        // m_LayerTilesPropTracker.End
        {
            let (gi, li) = self.default_tracker_indices();
            let v = self.tiles_tracker_value(prop);
            let end = self.map_mut().trackers.layer_tiles.end(
                prop,
                state,
                gi,
                li,
                |_| v,
                |t, v| v != t.original_value || prop == tiles_prop::SHIFT,
            );
            if let Some(value) = end {
                let t = self.map().trackers.layer_tiles;
                let mut action = ActionEditLayerTilesProp::new(
                    self.map(),
                    t.original_group_index,
                    t.original_layer_index,
                    prop,
                    t.original_value,
                    value,
                );
                let saved = std::mem::take(&mut self.map_mut().trackers.layer_tiles_saved);
                action.set_saved_layers(&saved);
                self.record_action(HistoryType::Editor, Box::new(action));
            }
        }

        // Check if modified property could have an effect on automapper
        let has_automap_effect = matches!(
            prop,
            tiles_prop::WIDTH
                | tiles_prop::HEIGHT
                | tiles_prop::SHIFT
                | tiles_prop::IMAGE
                | tiles_prop::AUTOMAPPER
                | tiles_prop::SEED
        );
        if (state == EditState::End || state == EditState::OneGo) && has_automap_effect {
            let (w, h) = size_of(layer);
            self.flag_modified(layer, 0, 0, w, h);

            // Record undo if automapper was ran
            let history = {
                let mut l = layer.borrow_mut();
                let t = l.tiles_mut().unwrap();
                if t.auto_automapper && !t.tiles_history.is_empty() {
                    let h = std::mem::take(&mut t.tiles_history);
                    t.clear_history();
                    Some(h)
                } else {
                    None
                }
            };
            if let Some(history) = history {
                let action = ActionTileChanges::new(
                    self.map(),
                    self.map().selected_group,
                    self.map().selected_layers[0],
                    "Auto map",
                    history,
                );
                self.record_action(HistoryType::Editor, Box::new(action));
            }
        }

        // End undo bulk, taking the first action display as the displayed text in the history
        self.end_bulk_index(HistoryType::Editor, 0);

        PopupResult::KeepOpen
    }

    /// `CLayerTiles::RenderCommonProperties`.
    fn render_common_properties(
        &mut self,
        ui: &mut UiCtx<'_>,
        tool_box: &mut UiRect,
    ) -> PopupResult {
        let layers = self.render_layers_state.layer_popup_layers.clone();
        let layer_indices = self.render_layers_state.layer_popup_layer_indices.clone();
        let mut state = self.render_layers_state.layer_popup_common_prop_state;

        if state.modified != 0 {
            let commit;
            (*tool_box, commit) = tool_box.h_split_bottom(20.0);
            if self.do_button_editor(
                ui,
                sid("RenderCommonProperties:s_CommitButton"),
                "Commit",
                0,
                &commit,
                BUTTONFLAG_LEFT,
                Some("Apply the changes."),
            ) != 0
            {
                let has_modified_size = (state.modified & MODIFIED_SIZE) != 0;
                let has_modified_color = (state.modified & MODIFIED_COLOR) != 0;

                let mut actions: Vec<ActionBox> = Vec::new();
                let group_index = self.map().selected_group;
                for (j, layer) in layers.iter().enumerate() {
                    let layer_index = layer_indices[j];
                    if has_modified_size {
                        let saved = save_layers_for_resize(self.map(), layer);

                        let (prev_w, prev_h) = size_of(layer);
                        layer_resize(self.map(), layer, state.width, state.height);

                        if prev_w != state.width {
                            let mut a = ActionEditLayerTilesProp::new(
                                self.map(),
                                group_index,
                                layer_index,
                                tiles_prop::WIDTH,
                                prev_w,
                                state.width,
                            );
                            a.set_saved_layers(&saved);
                            actions.push(Box::new(a));
                        }

                        if prev_h != state.height {
                            let mut a = ActionEditLayerTilesProp::new(
                                self.map(),
                                group_index,
                                layer_index,
                                tiles_prop::HEIGHT,
                                prev_h,
                                state.height,
                            );
                            a.set_saved_layers(&saved);
                            actions.push(Box::new(a));
                        }
                    }

                    if has_modified_color && !layer.borrow().is_entities_layer() {
                        let packed_color = pack_color(&layer.borrow().tiles().unwrap().color);
                        layer.borrow_mut().tiles_mut().unwrap().color = unpack_color(state.color);
                        actions.push(Box::new(ActionEditLayerTilesProp::new(
                            self.map(),
                            group_index,
                            layer_index,
                            tiles_prop::COLOR,
                            packed_color,
                            state.color,
                        )));
                    }

                    let (w, h) = size_of(layer);
                    self.flag_modified(layer, 0, 0, w, h);
                }
                state.modified = 0;

                let display = format!(
                    "Edit {} layers common properties: {}",
                    layers.len(),
                    if has_modified_color && has_modified_size {
                        "color, size"
                    } else if has_modified_color {
                        "color"
                    } else {
                        "size"
                    }
                );
                self.record_action(
                    HistoryType::Editor,
                    Box::new(ActionBulk::new(actions, Some(&display), false)),
                );
            }
        } else {
            for layer in &layers {
                let (w, h) = size_of(layer);
                if w > state.width {
                    state.width = w;
                }
                if h > state.height {
                    state.height = h;
                }
            }
            state.color = pack_color(&layers[0].borrow().tiles().unwrap().color);
        }

        {
            let warning;
            (warning, *tool_box) = tool_box.h_split_top(13.0);
            let warning = warning.h_margin(0.5);

            ui.text.set_text_color(ColorRgba::new(1.0, 0.0, 0.0, 1.0));
            let props = LabelProperties {
                max_width: warning.w,
                ..Default::default()
            };
            ui.do_label(
                &warning,
                "Editing multiple layers",
                9.0,
                TEXTALIGN_ML,
                &props,
            );
            ui.text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));
            (_, *tool_box) = tool_box.h_split_top(2.0);
        }

        let props = [
            Property::new("Width", state.width, PropType::Int, 2, 100_000),
            Property::new("Height", state.height, PropType::Int, 2, 100_000),
            Property::new("Shift", 0, PropType::Shift, 0, 0),
            Property::new("Shift by", self.map().shift_by, PropType::Int, 1, 100_000),
            Property::new("Color", state.color, PropType::Color, 0, 0),
        ];

        let res = TILES_COMMON_PROP_IDS
            .with(|ids| self.do_properties_with_state(ui, tool_box, &props, ids, &[]));
        let (prop_state, prop, new_val) = (res.state, res.prop, res.new_val);

        {
            let tr = &mut self.map_mut().trackers;
            tr.layer_tiles_common_layers = layers.clone();
            tr.layer_tiles_common_indices = layer_indices.clone();
        }

        // Begin
        {
            let (gi, li) = self.default_tracker_indices();
            let shift_by = self.map().shift_by;
            let v = if prop == common_prop::SHIFT_BY {
                shift_by
            } else {
                0
            };
            let started =
                self.map_mut()
                    .trackers
                    .layer_tiles_common
                    .begin(prop, prop_state, gi, li, |_| v);
            if started && prop == common_prop::SHIFT {
                // OnStart
                let saved: Vec<(LayerRef, SavedLayers)> = layers
                    .iter()
                    .map(|l| {
                        let mut s = SavedLayers::new();
                        s.insert(LAYERTYPE_TILES, Rc::new(l.borrow().duplicate()));
                        (l.clone(), s)
                    })
                    .collect();
                self.map_mut().trackers.layer_tiles_common_saved = saved;
            }
        }

        match prop {
            common_prop::WIDTH | common_prop::HEIGHT => {
                if new_val > 1000 && !self.large_layer_was_warned {
                    self.popup_event_type = POPEVENT_LARGELAYER;
                    self.popup_event_activated = true;
                    self.large_layer_was_warned = true;
                }
                if prop == common_prop::WIDTH {
                    state.width = new_val;
                } else {
                    state.height = new_val;
                }
            }
            common_prop::SHIFT => {
                for layer in &layers {
                    layer_shift(self.map(), layer, new_val);
                }
            }
            common_prop::SHIFT_BY => self.map_mut().shift_by = new_val,
            common_prop::COLOR => state.color = new_val,
            _ => {}
        }

        // End
        {
            let (gi, li) = self.default_tracker_indices();
            let shift_by = self.map().shift_by;
            let v = if prop == common_prop::SHIFT_BY {
                shift_by
            } else {
                0
            };
            let end = self.map_mut().trackers.layer_tiles_common.end(
                prop,
                prop_state,
                gi,
                li,
                |_| v,
                |t, v| v != t.original_value || prop == common_prop::SHIFT,
            );
            if let Some(value) = end {
                const PROP_MAP: [i32; 5] = [
                    tiles_prop::WIDTH,
                    tiles_prop::HEIGHT,
                    tiles_prop::SHIFT,
                    tiles_prop::SHIFT_BY,
                    tiles_prop::COLOR,
                ];
                // `s_PropMap` only maps color, shift and shift by; the other
                // props are value-initialized (`ETilesProp::WIDTH`)
                let mapped = match prop {
                    common_prop::COLOR | common_prop::SHIFT | common_prop::SHIFT_BY => {
                        PROP_MAP[prop as usize]
                    }
                    _ => tiles_prop::WIDTH,
                };
                let t = self.map().trackers.layer_tiles_common;
                let saved = std::mem::take(&mut self.map_mut().trackers.layer_tiles_common_saved);
                let mut actions: Vec<ActionBox> = Vec::new();
                for (j, layer) in layers.iter().enumerate() {
                    let layer_index = layer_indices[j];
                    let mut a = ActionEditLayerTilesProp::new(
                        self.map(),
                        t.original_group_index,
                        layer_index,
                        mapped,
                        t.original_value,
                        value,
                    );
                    if let Some((_, s)) = saved.iter().find(|(l, _)| Rc::ptr_eq(l, layer)) {
                        a.set_saved_layers(s);
                    }
                    actions.push(Box::new(a));
                }

                const NAMES: [&str; 5] = ["width", "height", "shift", "shift by", "color"];
                let display = format!(
                    "Edit {} layers common property: {}",
                    layers.len(),
                    NAMES[prop as usize]
                );
                self.record_action(
                    HistoryType::Editor,
                    Box::new(ActionBulk::new(actions, Some(&display), false)),
                );
            }
        }

        if prop_state == EditState::End || prop_state == EditState::OneGo {
            if prop == common_prop::WIDTH || prop == common_prop::HEIGHT {
                state.modified |= MODIFIED_SIZE;
            } else if prop == common_prop::COLOR {
                state.modified |= MODIFIED_COLOR;
            }
        }

        self.render_layers_state.layer_popup_common_prop_state = state;
        PopupResult::KeepOpen
    }

    /// `CEditor::AddGroup`.
    pub(crate) fn add_group(&mut self) {
        let m = self.map_mut();
        m.new_group();
        m.selected_group = m.groups.len() as i32 - 1;
        let action = ActionGroup::new(self.map(), self.map().selected_group, false);
        self.record_action(HistoryType::Editor, Box::new(action));
    }

    /// `CEditor::Add*Layer`.
    pub(crate) fn add_layer_of_kind(&mut self, qa: QuickAction) {
        let (gw, gh) = size_of(&self.map().game_layer().unwrap());
        let shared = self.map().shared.clone();
        let (layer, physics) = match qa {
            QuickAction::AddSoundLayer => (Layer::new_sounds(&shared), false),
            QuickAction::AddTileLayer => (Layer::new_tiles(&shared, gw, gh), false),
            QuickAction::AddQuadsLayer => (Layer::new_quads(&shared), false),
            QuickAction::AddSwitchLayer => (Layer::new_switch(&shared, gw, gh), true),
            QuickAction::AddFrontLayer => (Layer::new_front(&shared, gw, gh), true),
            QuickAction::AddTuneLayer => (Layer::new_tune(&shared, gw, gh), true),
            QuickAction::AddSpeedupLayer => (Layer::new_speedup(&shared, gw, gh), true),
            QuickAction::AddTeleLayer => (Layer::new_tele(&shared, gw, gh), true),
            _ => return,
        };
        let layer = layer.into_ref();
        match qa {
            QuickAction::AddSwitchLayer => self.map_mut().make_switch_layer(layer.clone()),
            QuickAction::AddFrontLayer => self.map_mut().make_front_layer(layer.clone()),
            QuickAction::AddTuneLayer => self.map_mut().make_tune_layer(layer.clone()),
            QuickAction::AddSpeedupLayer => self.map_mut().make_speedup_layer(layer.clone()),
            QuickAction::AddTeleLayer => self.map_mut().make_tele_layer(layer.clone()),
            _ => {}
        }
        let group = self.map().groups[self.map().selected_group as usize].clone();
        group.borrow_mut().add_layer(layer);
        let layer_index = group.borrow().layers.len() as i32 - 1;
        self.map_mut().select_layer(layer_index, -1);
        if physics {
            self.brush.borrow_mut().clear();
        } else {
            group.borrow_mut().collapse = false;
        }
        let action = ActionAddLayer::new(self.map(), self.map().selected_group, layer_index, false);
        self.record_action(HistoryType::Editor, Box::new(action));
    }

    /// `CEditor::DeleteSelectedLayer`.
    pub(crate) fn delete_selected_layer(&mut self) {
        let Some(current_layer) = self.map().selected_layer(0) else {
            return;
        };
        let m = self.map();
        if is_slot(&m.shared.game_layer, &current_layer) {
            return;
        }

        let action = ActionDeleteLayer::new(m, m.selected_group, m.selected_layers[0]);
        self.record_action(HistoryType::Editor, Box::new(action));

        let m = self.map_mut();
        for slot in [
            &m.shared.front_layer,
            &m.shared.tele_layer,
            &m.shared.speedup_layer,
            &m.shared.switch_layer,
            &m.shared.tune_layer,
        ] {
            if is_slot(slot, &current_layer) {
                *slot.borrow_mut() = None;
            }
        }
        let li = m.selected_layers[0];
        m.groups[m.selected_group as usize]
            .borrow_mut()
            .delete_layer(li);

        m.select_previous_layer();
    }
}

/// `CLayerPropTracker::PropToValue`.
fn layer_prop_value(t: &PropTracker, prop: i32, flags: i32) -> i32 {
    match prop {
        0 => t.current_group_index,
        2 => flags,
        1 => t.current_layer_index,
        _ => 0,
    }
}

fn group_prop_from(prop: i32) -> GroupProp {
    match prop {
        0 => GroupProp::Order,
        1 => GroupProp::PosX,
        2 => GroupProp::PosY,
        3 => GroupProp::ParaX,
        4 => GroupProp::ParaY,
        5 => GroupProp::UseClipping,
        6 => GroupProp::ClipX,
        7 => GroupProp::ClipY,
        8 => GroupProp::ClipW,
        _ => GroupProp::ClipH,
    }
}
