//! Port of the quad and sound source editing in the map view
//! (editor.cpp: `DoSoundSource`, `UpdateHotSoundSource`, the quad
//! point/pivot interactions, alignments and handles, `UpdateHotQuadPoint`),
//! `CQuadKnife` (quad_knife.cpp), `CQuadEditTracker` and the sound source
//! trackers (editor_trackers.cpp), the quad and sound source actions
//! (editor_actions.cpp), `PopupQuad`, `PopupPoint`, `PopupSource`
//! (popups.cpp), `CMapGrid::SnapToGrid`/`PopupGridSettings` (map_grid.cpp)
//! and `AddQuadOrSound` (quick_actions.cpp).

use std::collections::BTreeMap;

use renet_console::keys::{KEY_Q, KEY_R};
use renet_graphics::{LineItem, QuadItem, Vec2};
use renet_map::mapitems::{
    Color, LAYERTYPE_QUADS, LAYERTYPE_SOUNDS, Quad, SOUNDSHAPE_CIRCLE, SOUNDSHAPE_RECTANGLE,
    pack_color, rotate_points, unpack_color,
};
use renet_map::math::{IVec2, IVec4, f2fx, fx2f};
use renet_ui::{
    BUTTONFLAG_LEFT, EditState, LineInput, PopupMenuProperties, PopupResult, UiCtx, UiId, UiRect,
};

use crate::editor::*;
use crate::history::{ActionBulk, EditorAction, HistoryType, LayerBase, display};
use crate::mapitems::layer::{LayerRef, i2fx};
use crate::popups::{editor_popup, sid};
use crate::props::*;

type Point = IVec2;

/// `fx2i`.
fn fx2i(v: i32) -> i32 {
    v / 1024
}

/// `CPoint + ivec2`.
fn padd(a: Point, b: Point) -> Point {
    Point::new(a.x.wrapping_add(b.x), a.y.wrapping_add(b.y))
}

/// `CPoint - CPoint`.
fn psub(a: Point, b: Point) -> Point {
    Point::new(a.x.wrapping_sub(b.x), a.y.wrapping_sub(b.y))
}

/// `(Min + Max) / 2.0f`: `ivec2 / int`.
fn pcenter(min: Point, max: Point) -> Point {
    let s = padd(min, max);
    Point::new(s.x / 2, s.y / 2)
}

fn distance_squared(a: Vec2, b: Vec2) -> f32 {
    let d = Vec2::new(a.x - b.x, a.y - b.y);
    d.x * d.x + d.y * d.y
}

fn distance(a: Vec2, b: Vec2) -> f32 {
    distance_squared(a, b).sqrt()
}

/// `EQuadProp`.
pub mod quad_prop {
    pub const NONE: i32 = -1;
    pub const ORDER: i32 = 0;
    pub const POS_X: i32 = 1;
    pub const POS_Y: i32 = 2;
    pub const POS_ENV: i32 = 3;
    pub const POS_ENV_OFFSET: i32 = 4;
    pub const COLOR: i32 = 5;
    pub const COLOR_ENV: i32 = 6;
    pub const COLOR_ENV_OFFSET: i32 = 7;
    pub const NUM_PROPS: usize = 8;
}

/// `EQuadPointProp`.
pub mod quad_point_prop {
    pub const NONE: i32 = -1;
    pub const POS_X: i32 = 0;
    pub const POS_Y: i32 = 1;
    pub const COLOR: i32 = 2;
    pub const TEX_U: i32 = 3;
    pub const TEX_V: i32 = 4;
    pub const NUM_PROPS: usize = 5;
}

/// `ESoundProp`.
pub mod sound_prop {
    pub const NONE: i32 = -1;
    pub const POS_X: i32 = 0;
    pub const POS_Y: i32 = 1;
    pub const LOOP: i32 = 2;
    pub const PAN: i32 = 3;
    pub const TIME_DELAY: i32 = 4;
    pub const FALLOFF: i32 = 5;
    pub const POS_ENV: i32 = 6;
    pub const POS_ENV_OFFSET: i32 = 7;
    pub const SOUND_ENV: i32 = 8;
    pub const SOUND_ENV_OFFSET: i32 = 9;
    pub const NUM_PROPS: usize = 10;
}

/// `ESoundSourceOp`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SoundSourceOp {
    #[default]
    None,
    Move,
    ContextMenu,
}

/// `EAxis`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Axis {
    None,
    X,
    Y,
}

/// `SAlignmentInfo`.
#[derive(Clone, Copy, Debug)]
struct AlignmentInfo {
    aligned_point: Point,
    /// `union { int m_X; int m_Y; }`.
    value: i32,
    axis: Axis,
    #[allow(dead_code)]
    point_index: i32,
    diff: i32,
}

/// `SAxisAlignedBoundingBox`: TL, TR, BL, BR, center.
type Aabb = [Point; 5];
const POINT_TL: usize = 0;
const POINT_TR: usize = 1;
const POINT_BL: usize = 2;
const POINT_BR: usize = 3;
const POINT_CENTER: usize = 4;

/// `CQuadKnife::CState`.
#[derive(Clone, Copy, Debug, Default)]
pub struct QuadKnifeState {
    pub active: bool,
    pub selected_quad_index: i32,
    pub count: i32,
    pub points: [Vec2; 4],
}

impl QuadKnifeState {
    /// `Reset`.
    pub fn reset(&mut self) {
        self.active = false;
        self.count = 0;
        self.selected_quad_index = -1;
        self.points = [Vec2::new(0.0, 0.0); 4];
    }
}

// Pivot interaction operations.
const OP_NONE: i32 = 0;
const OP_SELECT: i32 = 1;
const OP_MOVE_ALL: i32 = 2;
const OP_MOVE_PIVOT: i32 = 3;
const OP_ROTATE: i32 = 4;
const OP_CONTEXT_MENU: i32 = 5;
const OP_DELETE: i32 = 6;

// Point interaction operations.
const POP_NONE: i32 = 0;
const POP_SELECT: i32 = 1;
const POP_MOVEPOINT: i32 = 2;
const POP_MOVEUV: i32 = 3;
const POP_CONTEXT_MENU: i32 = 4;

/// The static variables of the quad and sound source interactions, the
/// quad and point popup contexts and `m_QuadDragOriginalPoints`.
pub struct QuadUiState {
    // `DoQuadPivotInteraction`
    rotate_points: Vec<[Point; 4]>,
    pivot_operation: i32,
    pivot_mouse_start: Vec2,
    rotate_angle: f32,
    original_position: Point,
    pivot_alignments: Vec<AlignmentInfo>,
    aabb_alignments: Vec<AlignmentInfo>,
    selection_aabb: Aabb,
    pivot_last_offset: Point,
    // `DoQuadPointInteraction`
    point_operation: i32,
    point_mouse_start: Vec2,
    original_point: Point,
    point_alignments: Vec<AlignmentInfo>,
    point_last_offset: Point,
    // `DoSoundSource`
    sound_operation: SoundSourceOp,
    /// `m_QuadPopupContext`.
    pub quad_popup_selected_quad_index: i32,
    pub quad_popup_color: i32,
    /// `m_PointPopupContext`.
    pub point_popup_selected_quad_point: i32,
    pub point_popup_selected_quad_index: i32,
    /// `m_QuadDragOriginalPoints`.
    drag_original_points: BTreeMap<i32, [Point; 5]>,
}

impl Default for QuadUiState {
    fn default() -> Self {
        QuadUiState {
            rotate_points: Vec::new(),
            pivot_operation: OP_NONE,
            pivot_mouse_start: Vec2::new(0.0, 0.0),
            rotate_angle: 0.0,
            original_position: Point::default(),
            pivot_alignments: Vec::new(),
            aabb_alignments: Vec::new(),
            selection_aabb: [Point::default(); 5],
            pivot_last_offset: Point::default(),
            point_operation: POP_NONE,
            point_mouse_start: Vec2::new(0.0, 0.0),
            original_point: Point::default(),
            point_alignments: Vec::new(),
            point_last_offset: Point::default(),
            sound_operation: SoundSourceOp::None,
            quad_popup_selected_quad_index: 0,
            quad_popup_color: 0,
            point_popup_selected_quad_point: 0,
            point_popup_selected_quad_index: 0,
            drag_original_points: BTreeMap::new(),
        }
    }
}

/// `CQuadEditTracker`.
#[derive(Default)]
pub struct QuadEditTracker {
    selected_quads: Vec<i32>,
    selected_quad_points: i32,
    initial_points: BTreeMap<i32, Vec<Point>>,
    initial_colors: BTreeMap<i32, Vec<Color>>,
    tracking: bool,
    layer: Option<LayerRef>,
    tracked_prop: Option<i32>,
    tracked_props: Vec<i32>,
    previous_values: BTreeMap<i32, i32>,
    previous_values_point: BTreeMap<i32, Vec<BTreeMap<i32, i32>>>,
    layer_index: i32,
    group_index: i32,
}

/// `CSoundSourceOperationTracker`.
#[derive(Default)]
pub struct SoundSourceOperationTracker {
    /// `m_pSource`: the layer and the index of the source.
    source: Option<(LayerRef, usize)>,
    tracked_op: SoundSourceOp,
    layer_index: i32,
    original_point: Point,
}

/// The quad and sound source trackers of a map.
#[derive(Default)]
pub struct QuadTrackers {
    pub quad: QuadEditTracker,
    pub sound_source_operation: SoundSourceOperationTracker,
    pub sound_source_prop: PropTracker,
    pub sound_source_rect_shape_prop: PropTracker,
    pub sound_source_circle_shape_prop: PropTracker,
}

thread_local! {
    static QUAD_PROP_IDS: PropIds = PropIds::new(quad_prop::NUM_PROPS);
    static POINT_PROP_IDS: PropIds = PropIds::new(quad_point_prop::NUM_PROPS);
    static SOURCE_PROP_IDS: PropIds = PropIds::new(sound_prop::NUM_PROPS);
    static SOURCE_CIRCLE_IDS: PropIds = PropIds::new(1);
    static SOURCE_RECT_IDS: PropIds = PropIds::new(2);
    static GRID_PROP_IDS: PropIds = PropIds::new(1);
}

/// `AverageColor`.
fn average_color(quads: &[Quad]) -> Color {
    let mut average = IVec4::new(0, 0, 0, 0);
    for quad in quads {
        for c in &quad.colors {
            average.r = average.r.wrapping_add(c.r);
            average.g = average.g.wrapping_add(c.g);
            average.b = average.b.wrapping_add(c.b);
            average.a = average.a.wrapping_add(c.a);
        }
    }
    let n = quads.len() as i32;
    Color::new(
        average.r / 4 / n,
        average.g / 4 / n,
        average.b / 4 / n,
        average.a / 4 / n,
    )
}

/// `TriangleArea`.
fn triangle_area(a: Vec2, b: Vec2, c: Vec2) -> f32 {
    (((b.x - a.x) * (c.y - a.y) - (c.x - a.x) * (b.y - a.y)) * 0.5).abs()
}

/// `IsInTriangle`.
fn is_in_triangle(point: Vec2, a: Vec2, b: Vec2, c: Vec2) -> bool {
    // Normalize to increase precision
    let min = Vec2::new(a.x.min(b.x).min(c.x), a.y.min(b.y).min(c.y));
    let max = Vec2::new(a.x.max(b.x).max(c.x), a.y.max(b.y).max(c.y));
    let size = Vec2::new(max.x - min.x, max.y - min.y);

    if size.x < 0.000_000_1 || size.y < 0.000_000_1 {
        return false;
    }

    let normal = Vec2::new(1.0 / size.x, 1.0 / size.y);
    let n = |p: Vec2| Vec2::new((p.x - min.x) * normal.x, (p.y - min.y) * normal.y);
    let (a, b, c, point) = (n(a), n(b), n(c), n(point));

    let area = triangle_area(a, b, c);
    area > 0.0
        && (triangle_area(point, a, b) + triangle_area(point, b, c) + triangle_area(point, c, a)
            - area)
            .abs()
            < 0.000_001
}

fn in_range_f(v: f32, lo: f32, hi: f32) -> bool {
    lo <= v && v <= hi
}

impl Editor {
    fn mws(&self) -> f32 {
        self.map().ed.map_view.mouse_world_scale
    }

    fn mouse_delta_world(&self) -> Vec2 {
        self.map().ed.map_view.mouse_delta_world
    }

    /// `CMapGrid::IsEnabled`.
    pub(crate) fn map_grid_is_enabled(&self) -> bool {
        self.map().ed.map_grid.grid_active
    }

    /// `CMapGrid::SnapToGrid`.
    pub(crate) fn map_grid_snap_to_grid(&self, position: &mut Vec2) {
        let grid_distance = (self.grid_line_distance() * self.map().ed.map_grid.grid_factor) as f32;
        let snap = |v: f32| -> f32 {
            ((v + if v >= 0.0 { 1.0 } else { -1.0 } * grid_distance / 2.0) / grid_distance) as i32
                as f32
                * grid_distance
        };
        position.x = snap(position.x);
        position.y = snap(position.y);
    }

    /// `CMapGrid::DoSettingsPopup`.
    pub(crate) fn map_grid_do_settings_popup(&mut self, ui: &mut UiCtx<'_>, position: Vec2) {
        ui.do_popup_menu(
            sid("m_PopupGridSettingsId"),
            position.x,
            position.y,
            120.0,
            37.0,
            editor_popup(Editor::popup_grid_settings),
            PopupMenuProperties::default(),
        );
    }

    /// `CMapGrid::PopupGridSettings`.
    fn popup_grid_settings(
        &mut self,
        ui: &mut UiCtx<'_>,
        mut view: UiRect,
        _active: bool,
    ) -> PopupResult {
        let props = [Property::new(
            "Size",
            self.map().ed.map_grid.grid_factor,
            PropType::Int,
            1,
            15,
        )];
        let (prop, new_val) =
            GRID_PROP_IDS.with(|ids| self.do_properties(ui, &mut view, &props, ids, &[]));
        if prop == 0 {
            self.map_mut().ed.map_grid.grid_factor = new_val.clamp(1, 15);
        }

        let button;
        (view, button) = view.h_split_bottom(12.0);
        let _ = view;
        if self.do_button_ex_default(
            ui,
            sid("s_DefaultButton"),
            "Default",
            0,
            &button,
            BUTTONFLAG_LEFT,
            Some("Reset to normal grid size."),
            renet_graphics::Corners::ALL,
        ) != 0
        {
            self.map_mut().ed.map_grid.grid_factor = 1;
        }

        PopupResult::KeepOpen
    }

    // -----------------------------------------------------------------
    // Quad edit tracker

    fn quad_tracker_init(&mut self, layer: &LayerRef, group_index: i32, layer_index: i32) {
        let m = self.map();
        let gi = if group_index < 0 {
            m.selected_group
        } else {
            group_index
        };
        let li = if layer_index < 0 {
            m.selected_layers[0]
        } else {
            layer_index
        };
        let t = &mut self.map_mut().trackers.quad_trackers.quad;
        t.layer = Some(layer.clone());
        t.group_index = gi;
        t.layer_index = li;
    }

    fn quad_points(layer: &LayerRef, index: i32) -> Vec<Point> {
        layer.borrow().quads().unwrap().quads[index as usize]
            .points
            .to_vec()
    }

    /// `CQuadEditTracker::BeginQuadTrack`.
    pub(crate) fn begin_quad_track(
        &mut self,
        layer: &LayerRef,
        selected_quads: &[i32],
        group_index: i32,
        layer_index: i32,
    ) {
        if self.map().trackers.quad_trackers.quad.tracking {
            return;
        }
        self.map_mut().trackers.quad_trackers.quad.tracking = true;
        self.map_mut()
            .trackers
            .quad_trackers
            .quad
            .selected_quads
            .clear();
        self.quad_tracker_init(layer, group_index, layer_index);
        // Init all points
        for &quad_index in selected_quads {
            let points = Self::quad_points(layer, quad_index);
            let t = &mut self.map_mut().trackers.quad_trackers.quad;
            t.initial_points.insert(quad_index, points);
            t.selected_quads.push(quad_index);
        }
    }

    fn quad_point_changed(t: &QuadEditTracker, current: &[Point], quad_index: i32) -> bool {
        let initial = t.initial_points.get(&quad_index);
        current
            .iter()
            .enumerate()
            .any(|(i, p)| initial.and_then(|v| v.get(i)).copied().unwrap_or_default() != *p)
    }

    fn edit_quad_point_action(&self, quad_index: i32, current: Vec<Point>) -> ActionEditQuadPoint {
        let t = &self.map().trackers.quad_trackers.quad;
        ActionEditQuadPoint::new(
            self.map(),
            t.group_index,
            t.layer_index,
            quad_index,
            t.initial_points
                .get(&quad_index)
                .cloned()
                .unwrap_or_default(),
            current,
        )
    }

    /// `CQuadEditTracker::EndQuadTrack`.
    pub(crate) fn end_quad_track(&mut self) {
        if !self.map().trackers.quad_trackers.quad.tracking {
            return;
        }
        self.map_mut().trackers.quad_trackers.quad.tracking = false;

        // Record all moved stuff
        let mut actions: Vec<crate::history::ActionBox> = Vec::new();
        let (layer, selected) = {
            let t = &self.map().trackers.quad_trackers.quad;
            (t.layer.clone().unwrap(), t.selected_quads.clone())
        };
        for quad_index in selected {
            let current = Self::quad_points(&layer, quad_index);
            if Self::quad_point_changed(
                &self.map().trackers.quad_trackers.quad,
                &current,
                quad_index,
            ) {
                actions.push(Box::new(self.edit_quad_point_action(quad_index, current)));
            }
        }

        if !actions.is_empty() {
            self.record_action(
                HistoryType::Editor,
                Box::new(ActionBulk::new(actions, None, false)),
            );
        }
    }

    /// `CQuadEditTracker::BeginQuadPropTrack`.
    pub(crate) fn begin_quad_prop_track(
        &mut self,
        layer: &LayerRef,
        selected_quads: &[i32],
        prop: i32,
        group_index: i32,
        layer_index: i32,
    ) {
        if self
            .map()
            .trackers
            .quad_trackers
            .quad
            .tracked_prop
            .is_some()
        {
            return;
        }
        self.map_mut().trackers.quad_trackers.quad.tracked_prop = Some(prop);
        self.quad_tracker_init(layer, group_index, layer_index);
        let t = &mut self.map_mut().trackers.quad_trackers.quad;
        t.selected_quads = selected_quads.to_vec();
        t.previous_values.clear();

        let l = layer.borrow();
        let quads = &l.quads().unwrap().quads;
        for &quad_index in selected_quads {
            let quad = &quads[quad_index as usize];
            match prop {
                quad_prop::POS_X | quad_prop::POS_Y => {
                    t.initial_points.insert(quad_index, quad.points.to_vec());
                }
                quad_prop::POS_ENV => {
                    t.previous_values.insert(quad_index, quad.pos_env);
                }
                quad_prop::POS_ENV_OFFSET => {
                    t.previous_values.insert(quad_index, quad.pos_env_offset);
                }
                quad_prop::COLOR => {
                    t.initial_colors.insert(quad_index, quad.colors.to_vec());
                }
                quad_prop::COLOR_ENV => {
                    t.previous_values.insert(quad_index, quad.color_env);
                }
                quad_prop::COLOR_ENV_OFFSET => {
                    t.previous_values.insert(quad_index, quad.color_env_offset);
                }
                _ => {}
            }
        }
    }

    /// `CQuadEditTracker::EndQuadPropTrack`.
    pub(crate) fn end_quad_prop_track(&mut self, prop: i32) {
        if self.map().trackers.quad_trackers.quad.tracked_prop != Some(prop) {
            return;
        }
        self.map_mut().trackers.quad_trackers.quad.tracked_prop = None;

        let mut actions: Vec<crate::history::ActionBox> = Vec::new();
        let (layer, selected, gi, li) = {
            let t = &self.map().trackers.quad_trackers.quad;
            (
                t.layer.clone().unwrap(),
                t.selected_quads.clone(),
                t.group_index,
                t.layer_index,
            )
        };

        for quad_index in selected {
            let quad = layer.borrow().quads().unwrap().quads[quad_index as usize];
            let t = &self.map().trackers.quad_trackers.quad;
            if prop == quad_prop::POS_X || prop == quad_prop::POS_Y {
                let current = quad.points.to_vec();
                if Self::quad_point_changed(t, &current, quad_index) {
                    actions.push(Box::new(self.edit_quad_point_action(quad_index, current)));
                }
            } else if prop == quad_prop::COLOR {
                let current = quad.colors.to_vec();
                let initial = t
                    .initial_colors
                    .get(&quad_index)
                    .cloned()
                    .unwrap_or_default();
                let changed = current
                    .iter()
                    .enumerate()
                    .any(|(i, c)| initial.get(i).copied().unwrap_or_default() != *c);
                if changed {
                    actions.push(Box::new(ActionEditQuadColor::new(
                        self.map(),
                        gi,
                        li,
                        quad_index,
                        initial,
                        current,
                    )));
                }
            } else {
                let value = match prop {
                    quad_prop::POS_ENV => quad.pos_env,
                    quad_prop::POS_ENV_OFFSET => quad.pos_env_offset,
                    quad_prop::COLOR_ENV => quad.color_env,
                    quad_prop::COLOR_ENV_OFFSET => quad.color_env_offset,
                    _ => 0,
                };
                let previous = t.previous_values.get(&quad_index).copied().unwrap_or(0);
                if value != previous {
                    actions.push(Box::new(ActionEditQuadProp::new(
                        self.map(),
                        gi,
                        li,
                        quad_index,
                        prop,
                        previous,
                        value,
                    )));
                }
            }
        }

        if !actions.is_empty() {
            self.record_action(
                HistoryType::Editor,
                Box::new(ActionBulk::new(actions, None, false)),
            );
        }
    }

    /// `CQuadEditTracker::BeginQuadPointPropTrack`.
    pub(crate) fn begin_quad_point_prop_track(
        &mut self,
        layer: &LayerRef,
        selected_quads: &[i32],
        selected_quad_points: i32,
        group_index: i32,
        layer_index: i32,
    ) {
        if !self
            .map()
            .trackers
            .quad_trackers
            .quad
            .tracked_props
            .is_empty()
        {
            return;
        }
        self.quad_tracker_init(layer, group_index, layer_index);
        let t = &mut self.map_mut().trackers.quad_trackers.quad;
        t.selected_quad_points = selected_quad_points;
        t.selected_quads = selected_quads.to_vec();
        t.previous_values_point.clear();
        for &quad_index in selected_quads {
            t.previous_values_point
                .insert(quad_index, vec![BTreeMap::new(); 4]);
        }
    }

    /// `CQuadEditTracker::AddQuadPointPropTrack`.
    pub(crate) fn add_quad_point_prop_track(&mut self, prop: i32) {
        let t = &mut self.map_mut().trackers.quad_trackers.quad;
        if t.tracked_props.contains(&prop) {
            return;
        }
        t.tracked_props.push(prop);

        let layer = t.layer.clone().unwrap();
        let l = layer.borrow();
        let quads = &l.quads().unwrap().quads;
        for &quad_index in &t.selected_quads.clone() {
            let quad = &quads[quad_index as usize];
            if prop == quad_point_prop::POS_X || prop == quad_point_prop::POS_Y {
                t.initial_points.insert(quad_index, quad.points.to_vec());
            } else {
                for v in 0..4 {
                    if t.selected_quad_points & (1 << v) != 0 {
                        let value = match prop {
                            quad_point_prop::COLOR => pack_color(&quad.colors[v]),
                            quad_point_prop::TEX_U => quad.texcoords[v].x,
                            quad_point_prop::TEX_V => quad.texcoords[v].y,
                            _ => continue,
                        };
                        t.previous_values_point
                            .entry(quad_index)
                            .or_insert_with(|| vec![BTreeMap::new(); 4])[v]
                            .insert(prop, value);
                    }
                }
            }
        }
    }

    /// The actions recorded for one point property at its end.
    fn quad_point_prop_actions(&self, prop: i32) -> Vec<crate::history::ActionBox> {
        let mut actions: Vec<crate::history::ActionBox> = Vec::new();
        let t = &self.map().trackers.quad_trackers.quad;
        let layer = t.layer.clone().unwrap();
        for &quad_index in &t.selected_quads {
            let quad = layer.borrow().quads().unwrap().quads[quad_index as usize];
            if prop == quad_point_prop::POS_X || prop == quad_point_prop::POS_Y {
                let current = quad.points.to_vec();
                if Self::quad_point_changed(t, &current, quad_index) {
                    actions.push(Box::new(self.edit_quad_point_action(quad_index, current)));
                }
            } else {
                for v in 0..4 {
                    if t.selected_quad_points & (1 << v) != 0 {
                        let value = match prop {
                            quad_point_prop::COLOR => pack_color(&quad.colors[v]),
                            quad_point_prop::TEX_U => quad.texcoords[v].x,
                            quad_point_prop::TEX_V => quad.texcoords[v].y,
                            _ => 0,
                        };
                        let previous = t
                            .previous_values_point
                            .get(&quad_index)
                            .and_then(|p| p.get(v))
                            .and_then(|m| m.get(&prop))
                            .copied()
                            .unwrap_or(0);
                        if value != previous {
                            actions.push(Box::new(ActionEditQuadPointProp::new(
                                self.map(),
                                t.group_index,
                                t.layer_index,
                                quad_index,
                                v as i32,
                                prop,
                                previous,
                                value,
                            )));
                        }
                    }
                }
            }
        }
        actions
    }

    /// `CQuadEditTracker::EndQuadPointPropTrack`.
    pub(crate) fn end_quad_point_prop_track(&mut self, prop: i32) {
        let t = &mut self.map_mut().trackers.quad_trackers.quad;
        let Some(pos) = t.tracked_props.iter().position(|&p| p == prop) else {
            return;
        };
        t.tracked_props.remove(pos);

        let actions = self.quad_point_prop_actions(prop);
        if !actions.is_empty() {
            self.record_action(
                HistoryType::Editor,
                Box::new(ActionBulk::new(actions, None, false)),
            );
        }
    }

    /// `CQuadEditTracker::EndQuadPointPropTrackAll`.
    pub(crate) fn end_quad_point_prop_track_all(&mut self) {
        let mut actions = Vec::new();
        let props = self.map().trackers.quad_trackers.quad.tracked_props.clone();
        for prop in props {
            actions.extend(self.quad_point_prop_actions(prop));
        }

        if !actions.is_empty() {
            self.record_action(
                HistoryType::Editor,
                Box::new(ActionBulk::new(actions, None, false)),
            );
        }

        self.map_mut()
            .trackers
            .quad_trackers
            .quad
            .tracked_props
            .clear();
    }

    // -----------------------------------------------------------------
    // Sound source trackers

    /// `CSoundSourceOperationTracker::Begin`.
    fn sound_source_operation_begin(
        &mut self,
        layer: &LayerRef,
        source: usize,
        operation: SoundSourceOp,
        layer_index: i32,
    ) {
        let position = layer.borrow().sounds().unwrap().sources[source].position;
        let t = &mut self.map_mut().trackers.quad_trackers.sound_source_operation;
        if t.tracked_op == operation || t.tracked_op != SoundSourceOp::None {
            return;
        }
        t.tracked_op = operation;
        t.source = Some((layer.clone(), source));
        t.layer_index = layer_index;
        if t.tracked_op == SoundSourceOp::Move {
            t.original_point = position;
        }
    }

    /// `CSoundSourceOperationTracker::End`.
    fn sound_source_operation_end(&mut self) {
        let (op, source, layer_index, original) = {
            let t = &self.map().trackers.quad_trackers.sound_source_operation;
            (
                t.tracked_op,
                t.source.clone(),
                t.layer_index,
                t.original_point,
            )
        };
        if op == SoundSourceOp::None {
            return;
        }

        if op == SoundSourceOp::Move {
            if let Some((layer, index)) = source {
                let current = layer.borrow().sounds().unwrap().sources[index].position;
                if original != current {
                    let m = self.map();
                    let action = ActionMoveSoundSource::new(
                        m,
                        m.selected_group,
                        layer_index,
                        m.selected_sound_source,
                        original,
                        current,
                    );
                    self.record_action(HistoryType::Editor, Box::new(action));
                }
            }
        }

        self.map_mut()
            .trackers
            .quad_trackers
            .sound_source_operation
            .tracked_op = SoundSourceOp::None;
    }

    // -----------------------------------------------------------------
    // Sound sources in the map view

    /// `DoSoundSource`.
    fn do_sound_source(
        &mut self,
        ui: &mut UiCtx<'_>,
        layer_index: i32,
        layer: &LayerRef,
        index: usize,
    ) {
        let (id, position) = {
            let l = layer.borrow();
            let s = &l.sounds().unwrap().sources[index];
            (UiId::of(s), s.position)
        };
        let center_x = fx2f(position.x);
        let center_y = fx2f(position.y);

        let ignore_grid = ui.input.alt_is_pressed();

        if self.quad_ui.sound_operation == SoundSourceOp::None && !ui.mouse_button(0) {
            self.sound_source_operation_end();
        }

        if ui.check_active_item(id) {
            let op = self.quad_ui.sound_operation;
            if op != SoundSourceOp::None {
                self.sound_source_operation_begin(layer, index, op, layer_index);
            }

            let d = self.mouse_delta_world();
            if (d.x != 0.0 || d.y != 0.0) && op == SoundSourceOp::Move {
                let mut pos = self.mouse_world_pos();
                if self.map_grid_is_enabled() && !ignore_grid {
                    self.map_grid_snap_to_grid(&mut pos);
                }
                let mut l = layer.borrow_mut();
                let s = &mut l.sounds_mut().unwrap().sources[index];
                s.position.x = f2fx(pos.x);
                s.position.y = f2fx(pos.y);
            }

            if self.quad_ui.sound_operation == SoundSourceOp::ContextMenu {
                if !ui.mouse_button(1) {
                    if self.map().selected_layers.len() == 1 {
                        let (x, y) = (ui.mouse_x(), ui.mouse_y());
                        ui.do_popup_menu(
                            sid("s_PopupSourceId"),
                            x,
                            y,
                            120.0,
                            200.0,
                            editor_popup(Editor::popup_source),
                            PopupMenuProperties::default(),
                        );
                        ui.disable_mouse_lock();
                    }
                    self.quad_ui.sound_operation = SoundSourceOp::None;
                    ui.set_active_item(None);
                }
            } else if !ui.mouse_button(0) {
                ui.disable_mouse_lock();
                self.quad_ui.sound_operation = SoundSourceOp::None;
                ui.set_active_item(None);
            }

            ui.gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
        } else if ui.hot_item() == Some(id) {
            self.ui_got_context = Some(id);

            ui.gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
            self.tooltip = "Left mouse button to move. Hold alt to ignore grid.".to_owned();

            if ui.mouse_button(0) {
                self.quad_ui.sound_operation = SoundSourceOp::Move;
                ui.set_active_item(Some(id));
                self.map_mut().selected_sound_source = index as i32;
            }

            if ui.mouse_button(1) {
                self.map_mut().selected_sound_source = index as i32;
                self.quad_ui.sound_operation = SoundSourceOp::ContextMenu;
                ui.set_active_item(Some(id));
            }
        } else {
            ui.gfx.set_color_rgba(0.0, 1.0, 0.0, 1.0);
        }

        let s = 5.0 * self.mws();
        ui.gfx
            .quads_draw(&mut [QuadItem::new(center_x, center_y, s, s)]);
    }

    /// `UpdateHotSoundSource`.
    fn update_hot_sound_source(&mut self, ui: &mut UiCtx<'_>, layer: &LayerRef) {
        let mouse_world = self.mouse_world_pos();
        let scale = self.mws();

        let mut min_dist = 500.0f32;
        let mut min_id = None;

        let l = layer.borrow();
        for source in &l.sounds().unwrap().sources {
            let p = Vec2::new(fx2f(source.position.x), fx2f(source.position.y));
            let d = distance_squared(p, mouse_world) / (scale * scale);
            if d < min_dist {
                min_dist = d;
                min_id = Some(UiId::of(source));
            }
        }

        if min_id.is_some() {
            ui.set_hot_item(min_id);
        }
    }

    // -----------------------------------------------------------------
    // Quads in the map view

    /// `PreparePointDrag`.
    fn prepare_point_drag(&mut self, quad: &Quad, quad_index: i32, point_index: usize) {
        self.quad_ui
            .drag_original_points
            .entry(quad_index)
            .or_default()[point_index] = quad.points[point_index];
    }

    /// `DoPointDrag`.
    fn do_point_drag(&self, quad: &mut Quad, quad_index: i32, point_index: usize, offset: Point) {
        let original = self
            .quad_ui
            .drag_original_points
            .get(&quad_index)
            .map_or(Point::default(), |p| p[point_index]);
        quad.points[point_index] = padd(original, offset);
    }

    /// `GetDragAxis`.
    fn get_drag_axis(ui: &UiCtx<'_>, offset: Point) -> Axis {
        if ui.input.shift_is_pressed() {
            if offset.x.wrapping_abs() < offset.y.wrapping_abs() {
                Axis::Y
            } else {
                Axis::X
            }
        } else {
            Axis::None
        }
    }

    /// `DrawAxis`.
    fn draw_axis(&self, ui: &mut UiCtx<'_>, axis: Axis, original: Point, point: Point) {
        if axis == Axis::None {
            return;
        }

        let s = self.mws();
        ui.gfx.set_color_rgba(1.0, 0.0, 0.1, 1.0);
        if axis == Axis::X {
            let mut line = [QuadItem::new(
                fx2f(original.x.wrapping_add(point.x)) / 2.0,
                fx2f(original.y),
                fx2f(point.x.wrapping_sub(original.x)),
                1.0 * s,
            )];
            ui.gfx.quads_draw(&mut line);
        } else if axis == Axis::Y {
            let mut line = [QuadItem::new(
                fx2f(original.x),
                fx2f(original.y.wrapping_add(point.y)) / 2.0,
                1.0 * s,
                fx2f(point.y.wrapping_sub(original.y)),
            )];
            ui.gfx.quads_draw(&mut line);
        }

        // Draw ghost of original point
        ui.gfx.quads_draw(&mut [QuadItem::new(
            fx2f(original.x),
            fx2f(original.y),
            5.0 * s,
            5.0 * s,
        )]);
    }

    fn align_threshold(&self) -> i32 {
        f2fx((5.0f32).max(10.0 * self.mws()))
    }

    /// `ComputePointAlignments`.
    #[allow(clippy::too_many_arguments)]
    fn compute_point_alignments(
        &self,
        ui: &UiCtx<'_>,
        quads: &[Quad],
        quad_index: i32,
        point_index: i32,
        offset: Point,
        alignments: &mut Vec<AlignmentInfo>,
        append: bool,
    ) {
        if !append {
            alignments.clear();
        }
        if self.config().ed_align_quads == 0 {
            return;
        }

        let grid_enabled = self.map_grid_is_enabled() && !ui.input.alt_is_pressed();

        // Perform computation from the original position of this point
        let threshold = self.align_threshold();
        let orig_point = self.quad_ui.drag_original_points[&quad_index][point_index as usize];
        // Get the "current" point by applying the offset
        let point = padd(orig_point, offset);

        // Save smallest diff on both axis to only keep closest alignments
        let mut smallest_diff = Point::new(threshold + 1, threshold + 1);
        // Store both axis alignments in separate vectors
        let mut alignments_x = Vec::new();
        let mut alignments_y = Vec::new();

        // Check if we can align/snap to a specific point
        let mut check_alignment = |quad_point: Point| {
            let directed_diff = psub(quad_point, point);
            let diff = Point::new(
                directed_diff.x.wrapping_abs(),
                directed_diff.y.wrapping_abs(),
            );

            if diff.x <= threshold && (!grid_enabled || diff.x == 0) {
                // Only store alignments that have the smallest difference
                if diff.x < smallest_diff.x {
                    alignments_x.clear();
                    smallest_diff.x = diff.x;
                }

                // We can have multiple alignments having the same difference/distance
                if diff.x == smallest_diff.x {
                    alignments_x.push(AlignmentInfo {
                        aligned_point: quad_point,
                        value: orig_point.y,
                        axis: Axis::Y,
                        point_index,
                        diff: directed_diff.x,
                    });
                }
            }

            if diff.y <= threshold && (!grid_enabled || diff.y == 0) {
                // Only store alignments that have the smallest difference
                if diff.y < smallest_diff.y {
                    alignments_y.clear();
                    smallest_diff.y = diff.y;
                }

                if diff.y == smallest_diff.y {
                    alignments_y.push(AlignmentInfo {
                        aligned_point: quad_point,
                        value: orig_point.x,
                        axis: Axis::X,
                        point_index,
                        diff: directed_diff.y,
                    });
                }
            }
        };

        // Iterate through all the quads of the current layer
        // Check alignment with each point of the quad (corners & pivot)
        // Compute an AABB (Axis Aligned Bounding Box) to get the center of the quad
        // Check alignment with the center of the quad
        let map = self.map();
        for (i, current_quad) in quads.iter().enumerate() {
            let mut min = current_quad.points[0];
            let mut max = current_quad.points[0];
            let quad_selected = map.is_quad_selected(i as i32);

            for v in 0..5 {
                let quad_point = current_quad.points[v];

                if v != 4 {
                    // Don't use pivot to compute AABB
                    min.x = min.x.min(quad_point.x);
                    min.y = min.y.min(quad_point.y);
                    max.x = max.x.max(quad_point.x);
                    max.y = max.y.max(quad_point.y);
                }

                // Don't check alignment with current point
                if i as i32 == quad_index && v as i32 == point_index {
                    continue;
                }

                // Don't check alignment with other selected points
                let is_current_point_selected = quad_selected
                    && (map.is_quad_corner_selected(v as i32)
                        || (v as i32 == point_index && point_index == 4));
                if is_current_point_selected {
                    continue;
                }

                check_alignment(quad_point);
            }

            // Don't check alignment with center of selected quads
            if !quad_selected {
                check_alignment(pcenter(min, max));
            }
        }

        // Finally concatenate both alignment vectors into the output
        alignments.extend(alignments_x);
        alignments.extend(alignments_y);
    }

    /// `ComputePointsAlignments`.
    fn compute_points_alignments(
        &self,
        ui: &UiCtx<'_>,
        quads: &[Quad],
        pivot: bool,
        offset: Point,
        alignments: &mut Vec<AlignmentInfo>,
    ) {
        // This method is used to compute alignments from selected points
        // and only apply the closest alignment on X and Y to the offset.

        alignments.clear();
        let mut all_alignments = Vec::new();

        let map = self.map();
        for &selected in &map.selected_quads {
            if !pivot {
                for m in 0..4 {
                    if map.is_quad_corner_selected(m) {
                        self.compute_point_alignments(
                            ui,
                            quads,
                            selected,
                            m,
                            offset,
                            &mut all_alignments,
                            true,
                        );
                    }
                }
            } else {
                self.compute_point_alignments(
                    ui,
                    quads,
                    selected,
                    4,
                    offset,
                    &mut all_alignments,
                    true,
                );
            }
        }

        let mut smallest_diff = Point::new(i32::MAX, i32::MAX);
        let mut alignments_x = Vec::new();
        let mut alignments_y = Vec::new();

        for alignment in all_alignments {
            let abs_diff = alignment.diff.wrapping_abs();
            if alignment.axis == Axis::X {
                if abs_diff < smallest_diff.y {
                    smallest_diff.y = abs_diff;
                    alignments_y.clear();
                }
                if abs_diff == smallest_diff.y {
                    alignments_y.push(alignment);
                }
            } else if alignment.axis == Axis::Y {
                if abs_diff < smallest_diff.x {
                    smallest_diff.x = abs_diff;
                    alignments_x.clear();
                }
                if abs_diff == smallest_diff.x {
                    alignments_x.push(alignment);
                }
            }
        }

        alignments.extend(alignments_x);
        alignments.extend(alignments_y);
    }

    /// `ComputeAABBAlignments`.
    fn compute_aabb_alignments(
        &self,
        ui: &UiCtx<'_>,
        quads: &[Quad],
        aabb: &Aabb,
        offset: Point,
        alignments: &mut Vec<AlignmentInfo>,
    ) {
        alignments.clear();
        if self.config().ed_align_quads == 0 {
            return;
        }

        // This method is a bit different than the point alignment in the way where instead of trying to align 1 point to all quads,
        // we try to align 5 points to all quads, these 5 points being 5 points of an AABB.
        // Otherwise, the concept is the same, we use the original position of the AABB to make the computations.
        let threshold = self.align_threshold();
        let mut smallest_diff = Point::new(threshold + 1, threshold + 1);
        let mut alignments_x = Vec::new();
        let mut alignments_y = Vec::new();

        let grid_enabled = self.map_grid_is_enabled() && !ui.input.alt_is_pressed();

        let mut check_alignment = |aligned: Point, point: usize| {
            let to_check = padd(aabb[point], offset);
            let directed_diff = psub(aligned, to_check);
            let diff = Point::new(
                directed_diff.x.wrapping_abs(),
                directed_diff.y.wrapping_abs(),
            );

            if diff.x <= threshold && (!grid_enabled || diff.x == 0) {
                if diff.x < smallest_diff.x {
                    smallest_diff.x = diff.x;
                    alignments_x.clear();
                }

                if diff.x == smallest_diff.x {
                    alignments_x.push(AlignmentInfo {
                        aligned_point: aligned,
                        value: aabb[point].y,
                        axis: Axis::Y,
                        point_index: point as i32,
                        diff: directed_diff.x,
                    });
                }
            }

            if diff.y <= threshold && (!grid_enabled || diff.y == 0) {
                if diff.y < smallest_diff.y {
                    smallest_diff.y = diff.y;
                    alignments_y.clear();
                }

                if diff.y == smallest_diff.y {
                    alignments_y.push(AlignmentInfo {
                        aligned_point: aligned,
                        value: aabb[point].x,
                        axis: Axis::X,
                        point_index: point as i32,
                        diff: directed_diff.y,
                    });
                }
            }
        };

        // Iterate through all quads of the current layer
        // Compute AABB of all quads and check if the dragged AABB can be aligned to this AABB.
        let map = self.map();
        for (i, current_quad) in quads.iter().enumerate() {
            if map.is_quad_selected(i as i32) {
                // Don't check with other selected quads
                continue;
            }

            // Get AABB of this quad
            let mut quad_min = current_quad.points[0];
            let mut quad_max = current_quad.points[0];
            for v in 1..4 {
                quad_min.x = quad_min.x.min(current_quad.points[v].x);
                quad_min.y = quad_min.y.min(current_quad.points[v].y);
                quad_max.x = quad_max.x.max(current_quad.points[v].x);
                quad_max.y = quad_max.y.max(current_quad.points[v].y);
            }

            let quad_center = pcenter(quad_min, quad_max);
            let quad_points = [
                quad_min,                           // Top left
                Point::new(quad_max.x, quad_min.y), // Top right
                Point::new(quad_min.x, quad_max.y), // Bottom left
                quad_max,                           // Bottom right
                quad_center,
            ];

            // Check all points with all the other points
            for quad_point in quad_points {
                // i is the quad point which is "aligned" and that we want to compare with
                for j in 0..5 {
                    // j is the point we try to align
                    check_alignment(quad_point, j);
                }
            }
        }

        // Finally, concatenate both alignment vectors into the output
        alignments.extend(alignments_x);
        alignments.extend(alignments_y);
    }

    /// `DrawPointAlignments`.
    fn draw_point_alignments(
        &self,
        ui: &mut UiCtx<'_>,
        alignments: &[AlignmentInfo],
        offset: Point,
    ) {
        if self.config().ed_align_quads == 0 {
            return;
        }

        // Drawing an alignment is easy, we convert fixed to float for the aligned point coords
        // and we also convert the "changing" value after applying the offset (which might be edited to actually align the value with the alignment).
        let s = self.mws();
        ui.gfx.set_color_rgba(1.0, 0.0, 0.1, 1.0);
        for alignment in alignments {
            // We don't use IGraphics::CLineItem to draw because we don't want to stop QuadsBegin(), quads work just fine.
            if alignment.axis == Axis::X {
                // Alignment on X axis is same Y values but different X values
                let line = QuadItem::new(
                    fx2f(alignment.aligned_point.x),
                    fx2f(alignment.aligned_point.y),
                    fx2f(
                        alignment
                            .value
                            .wrapping_add(offset.x)
                            .wrapping_sub(alignment.aligned_point.x),
                    ),
                    1.0 * s,
                );
                ui.gfx.quads_draw_tl(&[line]);
            } else if alignment.axis == Axis::Y {
                // Alignment on Y axis is same X values but different Y values
                let line = QuadItem::new(
                    fx2f(alignment.aligned_point.x),
                    fx2f(alignment.aligned_point.y),
                    1.0 * s,
                    fx2f(
                        alignment
                            .value
                            .wrapping_add(offset.y)
                            .wrapping_sub(alignment.aligned_point.y),
                    ),
                );
                ui.gfx.quads_draw_tl(&[line]);
            }
        }
    }

    /// `DrawAABB`.
    fn draw_aabb(&self, ui: &mut UiCtx<'_>, aabb: &Aabb, offset: Point) {
        // Drawing an AABB is simply converting the points from fixed to float
        // Then making lines out of quads and drawing them
        let f = |p: Point| {
            Vec2::new(
                fx2f(p.x.wrapping_add(offset.x)),
                fx2f(p.y.wrapping_add(offset.y)),
            )
        };
        let tl = f(aabb[POINT_TL]);
        let tr = f(aabb[POINT_TR]);
        let bl = f(aabb[POINT_BL]);
        let br = f(aabb[POINT_BR]);
        let center = f(aabb[POINT_CENTER]);
        let s = self.mws();

        // We don't use IGraphics::CLineItem to draw because we don't want to stop QuadsBegin(), quads work just fine.
        let lines = [
            QuadItem::new(tl.x, tl.y, tr.x - tl.x, 1.0 * s),
            QuadItem::new(tl.x, tl.y, 1.0 * s, bl.y - tl.y),
            QuadItem::new(tr.x, tr.y, 1.0 * s, br.y - tr.y),
            QuadItem::new(bl.x, bl.y, br.x - bl.x, 1.0 * s),
        ];
        ui.gfx.set_color_rgba(1.0, 0.0, 1.0, 1.0);
        ui.gfx.quads_draw_tl(&lines);

        ui.gfx
            .quads_draw(&mut [QuadItem::new(center.x, center.y, 5.0 * s, 5.0 * s)]);
    }

    /// `QuadSelectionAABB`.
    fn quad_selection_aabb(&self, quads: &[Quad]) -> Aabb {
        // Compute an englobing AABB of the current selection of quads
        let mut min = Point::new(i32::MAX, i32::MAX);
        let mut max = Point::new(i32::MIN, i32::MIN);
        for &selected in &self.map().selected_quads {
            let quad = &quads[selected as usize];
            for point in &quad.points[..4] {
                min.x = min.x.min(point.x);
                min.y = min.y.min(point.y);
                max.x = max.x.max(point.x);
                max.y = max.y.max(point.y);
            }
        }
        let center = pcenter(min, max);
        [
            min,                      // Top left
            Point::new(max.x, min.y), // Top right
            Point::new(min.x, max.y), // Bottom left
            max,                      // Bottom right
            center,
        ]
    }

    /// `ApplyAlignments`.
    fn apply_alignments(alignments: &[AlignmentInfo], offset: &mut Point) {
        if alignments.is_empty() {
            return;
        }

        // To find the alignments we simply iterate through the vector of alignments and find the first
        // X and Y alignments.
        // Then, we use the saved m_Diff to adjust the offset
        let (mut got_x, mut got_y) = (false, false);
        let mut adjust = Point::new(0, 0);
        for alignment in alignments {
            if alignment.axis == Axis::X && !got_y {
                got_y = true;
                adjust.y = alignment.diff;
            } else if alignment.axis == Axis::Y && !got_x {
                got_x = true;
                adjust.x = alignment.diff;
            }
        }

        *offset = padd(*offset, adjust);
    }

    /// `ApplyAxisAlignment`.
    fn apply_axis_alignment(ui: &UiCtx<'_>, offset: &mut Point) {
        // This is used to preserve axis alignment when pressing `Shift`
        // Should be called before any other computation
        let axis = Self::get_drag_axis(ui, *offset);
        offset.x = if axis == Axis::None || axis == Axis::X {
            offset.x
        } else {
            0
        };
        offset.y = if axis == Axis::None || axis == Axis::Y {
            offset.y
        } else {
            0
        };
    }

    /// `DrawQuadPivotHandle`.
    fn draw_quad_pivot_handle(&self, ui: &mut UiCtx<'_>, quad: &Quad, selected: bool) {
        let id = UiId::of(&quad.points[4]); // use pivot addr as id
        let center = Vec2::new(fx2f(quad.points[4].x), fx2f(quad.points[4].y));
        let s = self.mws();

        // draw selection background
        if selected {
            ui.gfx.set_color_rgba(0.0, 0.0, 0.0, 1.0);
            ui.gfx
                .quads_draw(&mut [QuadItem::new(center.x, center.y, 7.0 * s, 7.0 * s)]);
        }

        if ui.check_active_item(id) || ui.hot_item() == Some(id) {
            ui.gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
        } else if selected {
            ui.gfx.set_color_rgba(1.0, 0.0, 1.0, 1.0);
        } else {
            ui.gfx.set_color_rgba(0.0, 1.0, 0.0, 1.0);
        }

        ui.gfx
            .quads_draw(&mut [QuadItem::new(center.x, center.y, 5.0 * s, 5.0 * s)]);
    }

    /// `DrawQuadPointHandle`.
    fn draw_quad_point_handle(
        &self,
        ui: &mut UiCtx<'_>,
        quad: &Quad,
        point_index: usize,
        selected: bool,
    ) {
        let id = UiId::of(&quad.points[point_index]);
        let center = Vec2::new(
            fx2f(quad.points[point_index].x),
            fx2f(quad.points[point_index].y),
        );
        let point_selected = selected && self.map().is_quad_corner_selected(point_index as i32);
        let s = self.mws();

        // draw selection background
        if point_selected {
            ui.gfx.set_color_rgba(0.0, 0.0, 0.0, 1.0);
            ui.gfx
                .quads_draw(&mut [QuadItem::new(center.x, center.y, 7.0 * s, 7.0 * s)]);
        }

        if ui.check_active_item(id) || ui.hot_item() == Some(id) {
            ui.gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
        } else if point_selected {
            ui.gfx.set_color_rgba(0.0, 1.0, 1.0, 1.0);
        } else {
            ui.gfx.set_color_rgba(1.0, 0.0, 0.0, 1.0);
        }

        ui.gfx
            .quads_draw(&mut [QuadItem::new(center.x, center.y, 5.0 * s, 5.0 * s)]);
    }

    /// The drag offset of a pivot or point drag (`GetDragOffset`).
    fn get_drag_offset(&self, ui: &UiCtx<'_>, original: Point) -> Point {
        let mut pos = self.mouse_world_pos();
        if self.map_grid_is_enabled() && !ui.input.alt_is_pressed() {
            self.map_grid_snap_to_grid(&mut pos);
        }
        Point::new(
            f2fx(pos.x).wrapping_sub(original.x),
            f2fx(pos.y).wrapping_sub(original.y),
        )
    }

    fn layer_quads(layer: &LayerRef) -> Vec<Quad> {
        layer.borrow().quads().unwrap().quads.clone()
    }

    /// `DoQuadPivotInteraction`.
    fn do_quad_pivot_interaction(
        &mut self,
        ui: &mut UiCtx<'_>,
        layer_index: i32,
        layer: &LayerRef,
        index: usize,
    ) {
        // some basic values
        let id = UiId::of(&layer.borrow().quads().unwrap().quads[index].points[4]); // use pivot addr as id
        let index_i = index as i32;

        if ui.check_active_item(id) {
            let d = self.mouse_delta_world();
            if d.x != 0.0 || d.y != 0.0 {
                if self.quad_ui.pivot_operation == OP_SELECT
                    && distance_squared(self.quad_ui.pivot_mouse_start, ui.mouse_pos()) > 20.0
                {
                    if !self.map().is_quad_selected(index_i) {
                        self.map_mut().select_quad(index_i);
                    }

                    let quads = Self::layer_quads(layer);
                    self.quad_ui.original_position = quads[index].points[4];

                    if ui.input.shift_is_pressed() {
                        self.quad_ui.pivot_operation = OP_MOVE_PIVOT;
                        // When moving, we need to save the original position of all selected pivots
                        for selected in self.map().selected_quads.clone() {
                            let q = quads[selected as usize];
                            self.prepare_point_drag(&q, selected, 4);
                        }
                    } else {
                        self.quad_ui.pivot_operation = OP_MOVE_ALL;
                        // When moving, we need to save the original position of all selected quads points
                        for selected in self.map().selected_quads.clone() {
                            let q = quads[selected as usize];
                            for v in 0..5 {
                                self.prepare_point_drag(&q, selected, v);
                            }
                        }
                        // And precompute AABB of selection since it will not change during drag
                        if self.config().ed_align_quads != 0 {
                            self.quad_ui.selection_aabb = self.quad_selection_aabb(&quads);
                        }
                    }
                }

                // check if we only should move pivot
                let op = self.quad_ui.pivot_operation;
                if op == OP_MOVE_PIVOT {
                    let selected = self.map().selected_quads.clone();
                    self.begin_quad_track(layer, &selected, -1, layer_index);

                    let mut offset = self.get_drag_offset(ui, self.quad_ui.original_position); // Update offset
                    Self::apply_axis_alignment(ui, &mut offset); // Apply axis alignment to the offset

                    let quads = Self::layer_quads(layer);
                    let mut alignments = Vec::new();
                    self.compute_points_alignments(ui, &quads, true, offset, &mut alignments);
                    Self::apply_alignments(&alignments, &mut offset);
                    self.quad_ui.pivot_alignments = alignments;
                    self.quad_ui.pivot_last_offset = offset;

                    let mut l = layer.borrow_mut();
                    let q = &mut l.quads_mut().unwrap().quads;
                    for &selected in &self.map().selected_quads {
                        self.do_point_drag(&mut q[selected as usize], selected, 4, offset);
                    }
                } else if op == OP_MOVE_ALL {
                    let selected = self.map().selected_quads.clone();
                    self.begin_quad_track(layer, &selected, -1, layer_index);

                    // Compute drag offset
                    let mut offset = self.get_drag_offset(ui, self.quad_ui.original_position);
                    Self::apply_axis_alignment(ui, &mut offset);

                    // Then compute possible alignments with the selection AABB
                    let quads = Self::layer_quads(layer);
                    let mut alignments = Vec::new();
                    let aabb = self.quad_ui.selection_aabb;
                    self.compute_aabb_alignments(ui, &quads, &aabb, offset, &mut alignments);
                    // Apply alignments before drag
                    Self::apply_alignments(&alignments, &mut offset);
                    self.quad_ui.aabb_alignments = alignments;
                    self.quad_ui.pivot_last_offset = offset;
                    // Then do the drag
                    let mut l = layer.borrow_mut();
                    let q = &mut l.quads_mut().unwrap().quads;
                    for &selected in &self.map().selected_quads {
                        for v in 0..5 {
                            self.do_point_drag(&mut q[selected as usize], selected, v, offset);
                        }
                    }
                } else if op == OP_ROTATE {
                    let selected = self.map().selected_quads.clone();
                    self.begin_quad_track(layer, &selected, -1, layer_index);

                    {
                        let mut l = layer.borrow_mut();
                        let q = &mut l.quads_mut().unwrap().quads;
                        for (i, &s) in selected.iter().enumerate() {
                            let quad = &mut q[s as usize];
                            quad.points[..4].copy_from_slice(&self.quad_ui.rotate_points[i]);
                            let pivot = quad.points[4];
                            rotate_points(&pivot, &mut quad.points[..4], self.quad_ui.rotate_angle);
                        }
                    }

                    self.quad_ui.rotate_angle += ui.mouse_delta_x()
                        * if ui.input.shift_is_pressed() {
                            0.0001
                        } else {
                            0.002
                        };
                }
            }

            // Draw axis and alignments when moving
            let op = self.quad_ui.pivot_operation;
            if op == OP_MOVE_PIVOT || op == OP_MOVE_ALL {
                let axis = Self::get_drag_axis(ui, self.quad_ui.pivot_last_offset);
                let pivot = layer.borrow().quads().unwrap().quads[index].points[4];
                self.draw_axis(ui, axis, self.quad_ui.original_position, pivot);

                self.tooltip = "Hold shift to keep alignment on one axis.".to_owned();
            }

            if op == OP_MOVE_PIVOT {
                let a = std::mem::take(&mut self.quad_ui.pivot_alignments);
                self.draw_point_alignments(ui, &a, self.quad_ui.pivot_last_offset);
                self.quad_ui.pivot_alignments = a;
            }

            if op == OP_MOVE_ALL {
                let a = std::mem::take(&mut self.quad_ui.aabb_alignments);
                self.draw_point_alignments(ui, &a, self.quad_ui.pivot_last_offset);
                self.quad_ui.aabb_alignments = a;

                if self.config().ed_show_quads_rect != 0 {
                    let aabb = self.quad_ui.selection_aabb;
                    self.draw_aabb(ui, &aabb, self.quad_ui.pivot_last_offset);
                }
            }

            if op == OP_CONTEXT_MENU {
                if !ui.mouse_button(1) {
                    if self.map().selected_layers.len() == 1 {
                        let selected_index = self.map().find_selected_quad_index(index_i);
                        assert!(
                            selected_index >= 0,
                            "Selected quad index not found for quad popup"
                        );
                        let color = {
                            let l = layer.borrow();
                            let quads = &l.quads().unwrap().quads;
                            let selected: Vec<Quad> = self
                                .map()
                                .selected_quads
                                .iter()
                                .filter(|&&s| (s as usize) < quads.len())
                                .map(|&s| quads[s as usize])
                                .collect();
                            pack_color(&average_color(&selected))
                        };
                        self.quad_ui.quad_popup_selected_quad_index = selected_index;
                        self.quad_ui.quad_popup_color = color;
                        let (x, y) = (ui.mouse_x(), ui.mouse_y());
                        ui.do_popup_menu(
                            sid("m_QuadPopupContext"),
                            x,
                            y,
                            120.0,
                            251.0,
                            editor_popup(Editor::popup_quad),
                            PopupMenuProperties::default(),
                        );
                        ui.disable_mouse_lock();
                    }
                    self.quad_ui.pivot_operation = OP_NONE;
                    ui.set_active_item(None);
                }
            } else if op == OP_DELETE {
                if !ui.mouse_button(1) {
                    if self.map().selected_layers.len() == 1 {
                        ui.disable_mouse_lock();
                        self.map().on_modify();
                        self.delete_selected_quads();
                    }
                    self.quad_ui.pivot_operation = OP_NONE;
                    ui.set_active_item(None);
                }
            } else if op == OP_ROTATE {
                if ui.mouse_button(0) {
                    ui.disable_mouse_lock();
                    self.quad_ui.pivot_operation = OP_NONE;
                    ui.set_active_item(None);
                    self.end_quad_track();
                } else if ui.mouse_button(1) {
                    ui.disable_mouse_lock();
                    self.quad_ui.pivot_operation = OP_NONE;
                    ui.set_active_item(None);

                    // Reset points to old position
                    let selected = self.map().selected_quads.clone();
                    let mut l = layer.borrow_mut();
                    let q = &mut l.quads_mut().unwrap().quads;
                    for (i, &s) in selected.iter().enumerate() {
                        q[s as usize].points[..4].copy_from_slice(&self.quad_ui.rotate_points[i]);
                    }
                }
            } else if !ui.mouse_button(0) {
                if op == OP_SELECT {
                    if ui.input.shift_is_pressed() {
                        self.map_mut().toggle_select_quad(index_i);
                    } else {
                        self.map_mut().select_quad(index_i);
                    }
                } else if op == OP_MOVE_PIVOT || op == OP_MOVE_ALL {
                    self.end_quad_track();
                }

                ui.disable_mouse_lock();
                self.quad_ui.pivot_operation = OP_NONE;
                ui.set_active_item(None);

                self.quad_ui.pivot_last_offset = Point::default();
                self.quad_ui.original_position = Point::default();
                self.quad_ui.aabb_alignments.clear();
                self.quad_ui.pivot_alignments.clear();
            }
        } else if ui.input.key_press(KEY_R)
            && !self.map().selected_quads.is_empty()
            && self.dialog == DIALOG_NONE
            && LineInput::active_input().is_none()
            && !ui.is_popup_open()
        {
            ui.enable_mouse_lock(id);
            ui.set_active_item(Some(id));
            self.quad_ui.pivot_operation = OP_ROTATE;
            self.quad_ui.rotate_angle = 0.0;

            let l = layer.borrow();
            let q = &l.quads().unwrap().quads;
            self.quad_ui.rotate_points = self
                .map()
                .selected_quads
                .iter()
                .map(|&s| {
                    let p = &q[s as usize].points;
                    [p[0], p[1], p[2], p[3]]
                })
                .collect();
        } else if ui.hot_item() == Some(id) {
            self.ui_got_context = Some(id);

            self.tooltip = "Left mouse button to move. Hold shift to move pivot. Hold alt to ignore grid. Shift+right click to delete.".to_owned();

            if ui.mouse_button(0) {
                ui.set_active_item(Some(id));

                self.quad_ui.pivot_mouse_start = ui.mouse_pos();
                self.quad_ui.pivot_operation = OP_SELECT;
            } else if ui.mouse_button_clicked(1) {
                if ui.input.shift_is_pressed() {
                    self.quad_ui.pivot_operation = OP_DELETE;
                } else {
                    self.quad_ui.pivot_operation = OP_CONTEXT_MENU;
                }

                if !self.map().is_quad_selected(index_i) {
                    self.map_mut().select_quad(index_i);
                }

                ui.set_active_item(Some(id));
            }
        }
    }

    /// `DoQuadPointInteraction`.
    fn do_quad_point_interaction(
        &mut self,
        ui: &mut UiCtx<'_>,
        layer_index: i32,
        layer: &LayerRef,
        quad_index: usize,
        point_index: usize,
    ) {
        let id = UiId::of(&layer.borrow().quads().unwrap().quads[quad_index].points[point_index]);
        let qi = quad_index as i32;
        let pi = point_index as i32;

        if ui.check_active_item(id) {
            let d = self.mouse_delta_world();
            if d.x != 0.0 || d.y != 0.0 {
                if self.quad_ui.point_operation == POP_SELECT
                    && distance_squared(self.quad_ui.point_mouse_start, ui.mouse_pos()) > 20.0
                {
                    if !self.map().is_quad_point_selected(qi, pi) {
                        self.map_mut().select_quad_point(qi, pi);
                    }

                    if ui.input.shift_is_pressed() {
                        self.quad_ui.point_operation = POP_MOVEUV;
                        ui.enable_mouse_lock(id);
                    } else {
                        self.quad_ui.point_operation = POP_MOVEPOINT;
                        // Save original positions before moving
                        let quads = Self::layer_quads(layer);
                        self.quad_ui.original_point = quads[quad_index].points[point_index];
                        for selected in self.map().selected_quads.clone() {
                            for m in 0..4 {
                                if self.map().is_quad_corner_selected(m as i32) {
                                    let q = quads[selected as usize];
                                    self.prepare_point_drag(&q, selected, m);
                                }
                            }
                        }
                    }
                }

                let op = self.quad_ui.point_operation;
                if op == POP_MOVEPOINT {
                    let selected = self.map().selected_quads.clone();
                    self.begin_quad_track(layer, &selected, -1, layer_index);

                    let mut offset = self.get_drag_offset(ui, self.quad_ui.original_point); // Update offset
                    Self::apply_axis_alignment(ui, &mut offset); // Apply axis alignment to offset

                    let quads = Self::layer_quads(layer);
                    let mut alignments = Vec::new();
                    self.compute_points_alignments(ui, &quads, false, offset, &mut alignments);
                    Self::apply_alignments(&alignments, &mut offset);
                    self.quad_ui.point_alignments = alignments;
                    self.quad_ui.point_last_offset = offset;

                    let mut l = layer.borrow_mut();
                    let q = &mut l.quads_mut().unwrap().quads;
                    for &selected in &self.map().selected_quads {
                        for m in 0..4 {
                            if self.map().is_quad_corner_selected(m as i32) {
                                self.do_point_drag(&mut q[selected as usize], selected, m, offset);
                            }
                        }
                    }
                } else if op == POP_MOVEUV {
                    let selected_points = (1 << 0) | (1 << 1) | (1 << 2) | (1 << 3);

                    let selected = self.map().selected_quads.clone();
                    self.begin_quad_point_prop_track(
                        layer,
                        &selected,
                        selected_points,
                        -1,
                        layer_index,
                    );
                    self.add_quad_point_prop_track(quad_point_prop::TEX_U);
                    self.add_quad_point_prop_track(quad_point_prop::TEX_V);

                    let dx = f2fx(d.x * 0.001);
                    let dy = f2fx(d.y * 0.001);
                    let mut l = layer.borrow_mut();
                    let q = &mut l.quads_mut().unwrap().quads;
                    for &s in &selected {
                        let quad = &mut q[s as usize];
                        for m in 0..4 {
                            if self.map().is_quad_corner_selected(m as i32) {
                                // 0,2;1,3 - line x
                                // 0,1;2,3 - line y

                                quad.texcoords[m].x = quad.texcoords[m].x.wrapping_add(dx);
                                quad.texcoords[(m + 2) % 4].x =
                                    quad.texcoords[(m + 2) % 4].x.wrapping_add(dx);

                                quad.texcoords[m].y = quad.texcoords[m].y.wrapping_add(dy);
                                quad.texcoords[m ^ 1].y = quad.texcoords[m ^ 1].y.wrapping_add(dy);
                            }
                        }
                    }
                }
            }

            // Draw axis and alignments when dragging
            let op = self.quad_ui.point_operation;
            if op == POP_MOVEPOINT {
                ui.gfx.set_color_rgba(1.0, 0.0, 0.1, 1.0);

                // Axis
                let axis = Self::get_drag_axis(ui, self.quad_ui.point_last_offset);
                let point = layer.borrow().quads().unwrap().quads[quad_index].points[point_index];
                self.draw_axis(ui, axis, self.quad_ui.original_point, point);

                // Alignments
                let a = std::mem::take(&mut self.quad_ui.point_alignments);
                self.draw_point_alignments(ui, &a, self.quad_ui.point_last_offset);
                self.quad_ui.point_alignments = a;

                self.tooltip = "Hold shift to keep alignment on one axis.".to_owned();
            }

            if op == POP_CONTEXT_MENU {
                if !ui.mouse_button(1) {
                    if self.map().selected_layers.len() == 1 {
                        if !self.map().is_quad_selected(qi) {
                            self.map_mut().select_quad(qi);
                        }

                        let selected_index = self.map().find_selected_quad_index(qi);
                        assert!(
                            selected_index >= 0,
                            "Selected quad index not found for quad point popup"
                        );
                        self.quad_ui.point_popup_selected_quad_point = pi;
                        self.quad_ui.point_popup_selected_quad_index = selected_index;
                        let (x, y) = (ui.mouse_x(), ui.mouse_y());
                        ui.do_popup_menu(
                            sid("m_PointPopupContext"),
                            x,
                            y,
                            120.0,
                            75.0,
                            editor_popup(Editor::popup_point),
                            PopupMenuProperties::default(),
                        );
                    }
                    ui.set_active_item(None);
                }
            } else if !ui.mouse_button(0) {
                if op == POP_SELECT {
                    if ui.input.shift_is_pressed() {
                        self.map_mut().toggle_select_quad_point(qi, pi);
                    } else {
                        self.map_mut().select_quad_point(qi, pi);
                    }
                }

                if op == POP_MOVEPOINT {
                    self.end_quad_track();
                } else if op == POP_MOVEUV {
                    self.end_quad_point_prop_track_all();
                }

                ui.disable_mouse_lock();
                ui.set_active_item(None);
            }
        } else if ui.hot_item() == Some(id) {
            self.ui_got_context = Some(id);

            self.tooltip = "Left mouse button to move. Hold shift to move the texture. Hold alt to ignore grid.".to_owned();

            if ui.mouse_button(0) {
                ui.set_active_item(Some(id));

                self.quad_ui.point_mouse_start = ui.mouse_pos();
                self.quad_ui.point_operation = POP_SELECT;
            } else if ui.mouse_button_clicked(1) {
                self.quad_ui.point_operation = POP_CONTEXT_MENU;

                ui.set_active_item(Some(id));

                if !self.map().is_quad_point_selected(qi, pi) {
                    self.map_mut().select_quad_point(qi, pi);
                }
            }
        }
    }

    /// `UpdateHotQuadPoint`.
    fn update_hot_quad_point(
        &mut self,
        ui: &mut UiCtx<'_>,
        layer: &LayerRef,
        quad_selected: &[bool],
    ) {
        let mouse_world = self.mouse_world_pos();
        let scale = self.mws();

        let mut min_dist = 500.0f32;
        let mut min_id = None;
        let mut min_selected = false;

        let mut update_minimum = |position: Vec2, id: UiId, selected: bool| -> bool {
            let curr_dist = distance_squared(position, mouse_world) / (scale * scale);
            // Prefer points of selected quads when they overlap exactly.
            if curr_dist < min_dist || (curr_dist == min_dist && selected && !min_selected) {
                min_dist = curr_dist;
                min_id = Some(id);
                min_selected = selected;
                return true;
            }
            false
        };

        let mut current_quad_index = None;
        {
            let l = layer.borrow();
            let map = self.map();
            for (quad_index, quad) in l.quads().unwrap().quads.iter().enumerate() {
                let selected = quad_selected.get(quad_index).copied().unwrap_or(false);

                if self.show_envelope_preview
                    && self.active_envelope_preview != EnvelopePreview::None
                    && quad.pos_env >= 0
                    && (quad.pos_env as usize) < map.envelopes.len()
                {
                    let env = map.envelopes[quad.pos_env as usize].borrow();
                    for env_point in &env.points {
                        let position = Vec2::new(
                            fx2f(quad.points[4].x) + fx2f(env_point.point.values[0]),
                            fx2f(quad.points[4].y) + fx2f(env_point.point.values[1]),
                        );
                        if update_minimum(position, UiId::of(env_point), selected)
                            && ui.active_item().is_none()
                        {
                            current_quad_index = Some(quad_index as i32);
                        }
                    }
                }

                for point in &quad.points {
                    update_minimum(
                        Vec2::new(fx2f(point.x), fx2f(point.y)),
                        UiId::of(point),
                        selected,
                    );
                }
            }
        }
        if let Some(i) = current_quad_index {
            self.map_mut().current_quad_index = i;
        }

        if min_id.is_some() {
            ui.set_hot_item(min_id);
        }
    }

    /// `CEditorMap::DeleteSelectedQuads`.
    pub(crate) fn delete_selected_quads(&mut self) {
        let m = self.map();
        if m.selected_layer_type(0, LAYERTYPE_QUADS).is_none()
            || m.selected_quads.is_empty()
            || m.selected_layers.len() != 1
        {
            return;
        }

        let action =
            crate::history::ActionDeleteQuad::new(m, m.selected_group, m.selected_layers[0]);
        self.execute_action(HistoryType::Editor, Box::new(action), None);
    }

    // -----------------------------------------------------------------
    // Quad knife

    /// `CQuadKnife::DoSlice`.
    fn quad_knife_do_slice(&mut self, ui: &mut UiCtx<'_>) {
        if self.dialog != DIALOG_NONE || ui.is_popup_open() {
            return;
        }

        let knife = self.map().ed.quad_knife;
        let quad_index = self.map().selected_quads[knife.selected_quad_index as usize] as usize;
        let Some(layer) = self.map().selected_layer_type(0, LAYERTYPE_QUADS) else {
            return;
        };
        let quad = layer.borrow().quads().unwrap().quads[quad_index];

        let ignore_grid = ui.input.alt_is_pressed();
        let snap_radius = 4.0 * self.mws();

        let mouse = self.mouse_world_pos();
        let mut point = mouse;

        let pv = |i: usize| Vec2::new(fx2f(quad.points[i].x), fx2f(quad.points[i].y));
        let v = [pv(0), pv(1), pv(3), pv(2)];

        self.tooltip = "Left click inside the quad to select an area to slice. Hold alt to ignore grid. Right click to leave knife mode.".to_owned();

        if ui.mouse_button_clicked(1) {
            self.map_mut().ed.quad_knife.reset();
            return;
        }

        // Handle snapping
        if self.map_grid_is_enabled() && !ignore_grid {
            let cell_size = self.grid_line_distance() as f32;
            let mut on_grid = mouse;
            self.map_grid_snap_to_grid(&mut on_grid);

            if is_in_triangle(on_grid, v[0], v[1], v[2])
                || is_in_triangle(on_grid, v[0], v[3], v[2])
            {
                point = on_grid;
            } else {
                let mut min_distance = -1.0f32;

                for i in 0..4 {
                    let j = (i + 1) % 4;
                    let min = Vec2::new(v[i].x.min(v[j].x), v[i].y.min(v[j].y));
                    let max = Vec2::new(v[i].x.max(v[j].x), v[i].y.max(v[j].y));

                    if in_range_f(on_grid.y, min.y, max.y) && max.y - min.y > 0.000_000_1 {
                        let on_edge = Vec2::new(
                            v[i].x + (on_grid.y - v[i].y) / (v[j].y - v[i].y) * (v[j].x - v[i].x),
                            on_grid.y,
                        );
                        let distance = (on_grid.x - on_edge.x).abs();

                        if distance < cell_size && (distance < min_distance || min_distance < 0.0) {
                            min_distance = distance;
                            point = on_edge;
                        }
                    }

                    if in_range_f(on_grid.x, min.x, max.x) && max.x - min.x > 0.000_000_1 {
                        let on_edge = Vec2::new(
                            on_grid.x,
                            v[i].y + (on_grid.x - v[i].x) / (v[j].x - v[i].x) * (v[j].y - v[i].y),
                        );
                        let distance = (on_grid.y - on_edge.y).abs();

                        if distance < cell_size && (distance < min_distance || min_distance < 0.0) {
                            min_distance = distance;
                            point = on_edge;
                        }
                    }
                }
            }
        } else {
            let mut min_distance = -1.0f32;

            // Try snapping to corners
            for x in &v {
                let d = distance(mouse, *x);

                if d <= snap_radius && (d < min_distance || min_distance < 0.0) {
                    min_distance = d;
                    point = *x;
                }
            }

            if min_distance < 0.0 {
                // Try snapping to edges
                for i in 0..4 {
                    let j = (i + 1) % 4;
                    let s = Vec2::new(v[j].x - v[i].x, v[j].y - v[i].y);

                    let t = ((mouse.x - v[i].x) * s.x + (mouse.y - v[i].y) * s.y)
                        / (s.x * s.x + s.y * s.y);

                    if in_range_f(t, 0.0, 1.0) {
                        let on_edge = Vec2::new(v[i].x + t * s.x, v[i].y + t * s.y);
                        let d = distance(mouse, on_edge);

                        if d <= snap_radius && (d < min_distance || min_distance < 0.0) {
                            min_distance = d;
                            point = on_edge;
                        }
                    }
                }
            }
        }

        let valid_position =
            is_in_triangle(point, v[0], v[1], v[2]) || is_in_triangle(point, v[0], v[3], v[2]);

        if ui.mouse_button_clicked(0) && valid_position {
            let k = &mut self.map_mut().ed.quad_knife;
            k.points[k.count as usize] = point;
            k.count += 1;
        }

        if self.map().ed.quad_knife.count == 4 {
            let mut points = self.map().ed.quad_knife.points;
            if is_in_triangle(points[3], points[0], points[1], points[2])
                || is_in_triangle(points[1], points[0], points[2], points[3])
            {
                // Fix concave order
                points.swap(0, 3);
                points.swap(1, 2);
            }

            points.swap(2, 3);

            {
                let mut l = layer.borrow_mut();
                let lq = l.quads_mut().unwrap();
                lq.new_quad(64, 64, 64, 64);
                let quad = lq.quads[quad_index];
                let result = lq.quads.last_mut().unwrap();

                for i in 0..4 {
                    let t = if is_in_triangle(points[i], v[0], v[3], v[2]) {
                        2
                    } else {
                        1
                    };

                    let a = Vec2::new(fx2f(quad.points[0].x), fx2f(quad.points[0].y));
                    let b = Vec2::new(fx2f(quad.points[3].x), fx2f(quad.points[3].y));
                    let c = Vec2::new(fx2f(quad.points[t].x), fx2f(quad.points[t].y));

                    let tri_area = triangle_area(a, b, c);
                    let weight_a = triangle_area(points[i], b, c) / tri_area;
                    let weight_b = triangle_area(points[i], c, a) / tri_area;
                    let weight_c = triangle_area(points[i], a, b) / tri_area;

                    let mix = |x0: i32, x3: i32, xt: i32| -> i32 {
                        (x0 as f32 * weight_a + x3 as f32 * weight_b + xt as f32 * weight_c).round()
                            as i32
                    };
                    let (c0, c3, ct) = (quad.colors[0], quad.colors[3], quad.colors[t]);
                    result.colors[i].r = mix(c0.r, c3.r, ct.r);
                    result.colors[i].g = mix(c0.g, c3.g, ct.g);
                    result.colors[i].b = mix(c0.b, c3.b, ct.b);
                    result.colors[i].a = mix(c0.a, c3.a, ct.a);

                    let (t0, t3, tt) = (quad.texcoords[0], quad.texcoords[3], quad.texcoords[t]);
                    result.texcoords[i].x = mix(t0.x, t3.x, tt.x);
                    result.texcoords[i].y = mix(t0.y, t3.y, tt.y);

                    result.points[i].x = f2fx(points[i].x);
                    result.points[i].y = f2fx(points[i].y);
                }

                let rp = result.points;
                result.points[4].x = ((rp[0].x + rp[3].x) / 2 + (rp[1].x + rp[2].x) / 2) / 2;
                result.points[4].y = ((rp[0].y + rp[3].y) / 2 + (rp[1].y + rp[2].y) / 2) / 2;
            }

            let k = &mut self.map_mut().ed.quad_knife;
            k.points = points;
            k.count = 0;
            let m = self.map();
            let action = ActionNewQuad::new(m, m.selected_group, m.selected_layers[0]);
            self.record_action(HistoryType::Editor, Box::new(action));
        }

        // Render
        let knife = self.map().ed.quad_knife;
        ui.gfx.texture_clear();
        ui.gfx.lines_begin();

        let li = |a: Vec2, b: Vec2| LineItem::new(a.x, a.y, b.x, b.y);
        let edges = [
            li(v[0], v[1]),
            li(v[1], v[2]),
            li(v[2], v[3]),
            li(v[3], v[0]),
        ];

        ui.gfx.set_color_rgba(1.0, 0.5, 0.0, 1.0);
        ui.gfx.lines_draw(&edges);

        let line_count = (knife.count - 1).max(0) as usize;
        let lines: Vec<LineItem> = (0..line_count)
            .map(|i| li(knife.points[i], knife.points[i + 1]))
            .collect();

        ui.gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
        ui.gfx.lines_draw(&lines);

        if valid_position {
            if knife.count > 0 {
                ui.gfx
                    .lines_draw(&[li(point, knife.points[knife.count as usize - 1])]);
            }

            if knife.count == 3 {
                ui.gfx.lines_draw(&[li(point, knife.points[0])]);
            }
        }

        ui.gfx.lines_end();
        ui.gfx.quads_begin();

        let s = 5.0 * self.mws();
        let mut markers: Vec<QuadItem> = (0..knife.count as usize)
            .map(|i| QuadItem::new(knife.points[i].x, knife.points[i].y, s, s))
            .collect();

        ui.gfx.set_color_rgba(0.0, 0.0, 1.0, 1.0);
        ui.gfx.quads_draw(&mut markers);

        if valid_position {
            ui.gfx
                .quads_draw(&mut [QuadItem::new(point.x, point.y, s, s)]);
        }

        ui.gfx.quads_end();
    }

    // -----------------------------------------------------------------
    // The quad & sound editing part of `CMapView::DoMapEditor`

    pub(crate) fn map_view_quad_sound_editing(
        &mut self,
        ui: &mut UiCtx<'_>,
        edit_layers: &[(i32, LayerRef)],
    ) {
        // fetch layers
        {
            let map = self.map();
            if let Some(group) = map.selected_group() {
                map.group_map_screen(ui.gfx, &group.borrow());
            }
        }

        for (layer_index, layer) in edit_layers {
            let layer_index = *layer_index;
            let t = layer.borrow().type_;
            if t == LAYERTYPE_QUADS {
                if self.active_envelope_preview == EnvelopePreview::None {
                    self.active_envelope_preview = EnvelopePreview::All;
                }

                if self.map().ed.quad_knife.active {
                    self.quad_knife_do_slice(ui);
                } else {
                    ui.gfx.texture_clear();
                    ui.gfx.quads_begin();

                    // Interactions, i.e. selection, deletions, move operations
                    let mut quad_index = 0;
                    while quad_index < layer.borrow().quads().unwrap().quads.len() {
                        self.do_quad_pivot_interaction(ui, layer_index, layer, quad_index);
                        quad_index += 1;
                    }

                    let mut quad_index = 0;
                    while quad_index < layer.borrow().quads().unwrap().quads.len() {
                        for corner_index in 0..4 {
                            if quad_index >= layer.borrow().quads().unwrap().quads.len() {
                                break;
                            }
                            self.do_quad_point_interaction(
                                ui,
                                layer_index,
                                layer,
                                quad_index,
                                corner_index,
                            );
                        }
                        quad_index += 1;
                    }

                    // buffer selection, so this is not searched up over and over again
                    let num_quads = layer.borrow().quads().unwrap().quads.len();
                    let mut quad_selected = vec![false; num_quads];
                    for &selected in &self.map().selected_quads {
                        if selected >= 0 && (selected as usize) < num_quads {
                            quad_selected[selected as usize] = true;
                        }
                    }

                    // Compute the hot item for the next frame from the final
                    // selection and positions, preferring selected quads on ties.
                    self.update_hot_quad_point(ui, layer, &quad_selected);

                    // Draw unselected handles before selected ones
                    let l = layer.borrow();
                    let quads = &l.quads().unwrap().quads;
                    for selected in [false, true] {
                        for (quad_index, quad) in quads.iter().enumerate() {
                            if quad_selected[quad_index] == selected {
                                self.draw_quad_pivot_handle(ui, quad, selected);
                            }
                        }

                        for (quad_index, quad) in quads.iter().enumerate() {
                            if quad_selected[quad_index] == selected {
                                for corner_index in 0..4 {
                                    self.draw_quad_point_handle(ui, quad, corner_index, selected);
                                }
                            }
                        }
                    }
                    drop(l);

                    ui.gfx.quads_end();
                }
            } else if t == LAYERTYPE_SOUNDS {
                self.update_hot_sound_source(ui, layer);

                ui.gfx.texture_clear();
                ui.gfx.quads_begin();
                let mut i = 0;
                while i < layer.borrow().sounds().unwrap().sources.len() {
                    self.do_sound_source(ui, layer_index, layer, i);
                    i += 1;
                }
                ui.gfx.quads_end();
            }
        }

        ui.map_screen();
    }

    // -----------------------------------------------------------------
    // Popups

    /// `PopupQuad`.
    fn popup_quad(&mut self, ui: &mut UiCtx<'_>, mut view: UiRect, _active: bool) -> PopupResult {
        let selected_quad_index = self.quad_ui.quad_popup_selected_quad_index;
        let layer = self.map().selected_layer_type(0, LAYERTYPE_QUADS);
        // `SelectedQuads()`: the quads by their slots in the layer
        let slots: Vec<usize> = match &layer {
            None => Vec::new(),
            Some(l) => {
                let n = l.borrow().quads().unwrap().quads.len();
                self.map()
                    .selected_quads
                    .iter()
                    .filter(|&&s| (s as usize) < n)
                    .map(|&s| s as usize)
                    .collect()
            }
        };
        if selected_quad_index < 0 || selected_quad_index as usize >= slots.len() {
            return PopupResult::CloseCurrent;
        }
        let layer = layer.unwrap();
        let current_slot = slots[selected_quad_index as usize];
        let selected_quads = self.map().selected_quads.clone();

        let mut button;

        // delete button
        (view, button) = view.h_split_bottom(12.0);
        if self.do_button_editor(
            ui,
            sid("PopupQuad::s_DeleteButton"),
            "Delete",
            0,
            &button,
            BUTTONFLAG_LEFT,
            Some("Delete the current quad."),
        ) != 0
        {
            self.map().on_modify();
            self.delete_selected_quads();
            return PopupResult::CloseCurrent;
        }

        // aspect ratio button
        (view, _) = view.h_split_bottom(10.0);
        (view, button) = view.h_split_bottom(12.0);
        let image = layer.borrow().quads().unwrap().image;
        if image >= 0 && (image as usize) < self.map().images.len() {
            if self.do_button_editor(
                ui,
                sid("PopupQuad::s_AspectRatioButton"),
                "Aspect ratio",
                0,
                &button,
                BUTTONFLAG_LEFT,
                Some("Resize the current quad based on the aspect ratio of its image."),
            ) != 0
            {
                self.begin_quad_track(&layer, &selected_quads, -1, -1);
                let (iw, ih) = {
                    let img = self.map().images[image as usize].borrow();
                    (img.width as i32, img.height as i32)
                };
                for &slot in &slots {
                    {
                        let mut l = layer.borrow_mut();
                        let quad = &mut l.quads_mut().unwrap().quads[slot];
                        let mut top = quad.points[0].y;
                        let mut left = quad.points[0].x;
                        let mut right = quad.points[0].x;

                        for k in 1..4 {
                            top = top.min(quad.points[k].y);
                            left = left.min(quad.points[k].x);
                            right = right.max(quad.points[k].x);
                        }

                        let height = (right - left).wrapping_mul(ih) / iw;

                        quad.points[0] = Point::new(left, top);
                        quad.points[1] = Point::new(right, top);
                        quad.points[2] = Point::new(left, top + height);
                        quad.points[3] = Point::new(right, top + height);
                    }
                    self.map().on_modify();
                }
                self.end_quad_track();

                return PopupResult::CloseCurrent;
            }
        }

        // center pivot button
        (view, _) = view.h_split_bottom(6.0);
        (view, button) = view.h_split_bottom(12.0);
        if self.do_button_editor(
            ui,
            sid("PopupQuad::s_CenterButton"),
            "Center pivot",
            0,
            &button,
            BUTTONFLAG_LEFT,
            Some("Center the pivot of the current quad."),
        ) != 0
        {
            self.begin_quad_track(&layer, &selected_quads, -1, -1);
            {
                let mut l = layer.borrow_mut();
                let quad = &mut l.quads_mut().unwrap().quads[current_slot];
                let mut top = quad.points[0].y;
                let mut left = quad.points[0].x;
                let mut bottom = quad.points[0].y;
                let mut right = quad.points[0].x;

                for k in 1..4 {
                    top = top.min(quad.points[k].y);
                    left = left.min(quad.points[k].x);
                    bottom = bottom.max(quad.points[k].y);
                    right = right.max(quad.points[k].x);
                }

                quad.points[4].x = left + (right - left) / 2;
                quad.points[4].y = top + (bottom - top) / 2;
            }
            self.end_quad_track();
            self.map().on_modify();
            return PopupResult::CloseCurrent;
        }

        // align button
        (view, _) = view.h_split_bottom(6.0);
        (view, button) = view.h_split_bottom(12.0);
        if self.do_button_editor(
            ui,
            sid("PopupQuad::s_AlignButton"),
            "Align",
            0,
            &button,
            BUTTONFLAG_LEFT,
            Some("Align coordinates of the quad points."),
        ) != 0
        {
            self.begin_quad_track(&layer, &selected_quads, -1, -1);
            for &slot in &slots {
                {
                    let mut l = layer.borrow_mut();
                    let quad = &mut l.quads_mut().unwrap().quads[slot];
                    for k in 1..4 {
                        quad.points[k].x = (1000.0f32 * (quad.points[k].x / 1000) as f32) as i32;
                        quad.points[k].y = (1000.0f32 * (quad.points[k].y / 1000) as f32) as i32;
                    }
                }
                self.map().on_modify();
            }
            self.end_quad_track();
            return PopupResult::CloseCurrent;
        }

        // square button
        (view, _) = view.h_split_bottom(6.0);
        (view, button) = view.h_split_bottom(12.0);
        if self.do_button_editor(
            ui,
            sid("PopupQuad::s_Button"),
            "Square",
            0,
            &button,
            BUTTONFLAG_LEFT,
            Some("Square the current quad."),
        ) != 0
        {
            self.begin_quad_track(&layer, &selected_quads, -1, -1);
            for &slot in &slots {
                {
                    let mut l = layer.borrow_mut();
                    let quad = &mut l.quads_mut().unwrap().quads[slot];
                    let mut top = quad.points[0].y;
                    let mut left = quad.points[0].x;
                    let mut bottom = quad.points[0].y;
                    let mut right = quad.points[0].x;

                    for k in 1..4 {
                        top = top.min(quad.points[k].y);
                        left = left.min(quad.points[k].x);
                        bottom = bottom.max(quad.points[k].y);
                        right = right.max(quad.points[k].x);
                    }

                    quad.points[0] = Point::new(left, top);
                    quad.points[1] = Point::new(right, top);
                    quad.points[2] = Point::new(left, bottom);
                    quad.points[3] = Point::new(right, bottom);
                }
                self.map().on_modify();
            }
            self.end_quad_track();
            return PopupResult::CloseCurrent;
        }

        // slice button
        (view, _) = view.h_split_bottom(6.0);
        (view, button) = view.h_split_bottom(12.0);
        if self.do_button_editor(
            ui,
            sid("PopupQuad::s_SliceButton"),
            "Slice",
            0,
            &button,
            BUTTONFLAG_LEFT,
            Some("Enable quad knife mode."),
        ) != 0
        {
            let k = &mut self.map_mut().ed.quad_knife;
            k.active = true;
            k.count = 0;
            k.selected_quad_index = selected_quad_index;
            return PopupResult::CloseCurrent;
        }

        let (num_quads, current) = {
            let l = layer.borrow();
            let q = &l.quads().unwrap().quads;
            (q.len() as i32, q[current_slot])
        };
        let props = [
            Property::new(
                "Order",
                selected_quads[selected_quad_index as usize],
                PropType::Int,
                0,
                num_quads,
            ),
            Property::new(
                "Pos X",
                fx2i(current.points[4].x),
                PropType::Int,
                -1_000_000,
                1_000_000,
            ),
            Property::new(
                "Pos Y",
                fx2i(current.points[4].y),
                PropType::Int,
                -1_000_000,
                1_000_000,
            ),
            Property::new("Pos. Env", current.pos_env + 1, PropType::Envelope, 0, 0),
            Property::new(
                "Pos. TO",
                current.pos_env_offset,
                PropType::Int,
                -1_000_000,
                1_000_000,
            ),
            Property::new(
                "Color",
                self.quad_ui.quad_popup_color,
                PropType::Color,
                0,
                0,
            ),
            Property::new("Color Env", current.color_env + 1, PropType::Envelope, 0, 0),
            Property::new(
                "Color TO",
                current.color_env_offset,
                PropType::Int,
                -1_000_000,
                1_000_000,
            ),
        ];

        let r = QUAD_PROP_IDS
            .with(|ids| self.do_properties_with_state(ui, &mut view, &props, ids, &[]));
        let (state, prop, new_val) = (r.state, r.prop, r.new_val);
        if prop != quad_prop::NONE && (state == EditState::Start || state == EditState::OneGo) {
            self.begin_quad_prop_track(&layer, &selected_quads, prop, -1, -1);
        }

        let offset_x = i2fx(new_val).wrapping_sub(current.points[4].x) as f32;
        let offset_y = i2fx(new_val).wrapping_sub(current.points[4].y) as f32;

        if prop == quad_prop::ORDER {
            let quad_index = layer
                .borrow_mut()
                .quads_mut()
                .unwrap()
                .swap_quads(selected_quads[selected_quad_index as usize], new_val);
            self.map_mut().selected_quads[selected_quad_index as usize] = quad_index;
        }

        let num_envelopes = self.map().envelopes.len() as i32;
        let channels: Vec<i32> = self
            .map()
            .envelopes
            .iter()
            .map(|e| e.borrow().get_channels())
            .collect();
        let find_env = |new_val: i32, current: i32, wanted: i32| -> Option<i32> {
            let mut index = (new_val - 1).clamp(-1, num_envelopes - 1);
            let step = if index < current { -1 } else { 1 };
            while index >= -1 && index < num_envelopes {
                if index == -1 || channels[index as usize] == wanted {
                    return Some(index);
                }
                index += step;
            }
            None
        };

        for &slot in &slots {
            let mut l = layer.borrow_mut();
            let quad = &mut l.quads_mut().unwrap().quads[slot];
            match prop {
                quad_prop::POS_X => {
                    for point in &mut quad.points {
                        point.x = (point.x as f32 + offset_x) as i32;
                    }
                }
                quad_prop::POS_Y => {
                    for point in &mut quad.points {
                        point.y = (point.y as f32 + offset_y) as i32;
                    }
                }
                quad_prop::POS_ENV => {
                    if let Some(index) = find_env(new_val, quad.pos_env, 3) {
                        quad.pos_env = index;
                    }
                }
                quad_prop::POS_ENV_OFFSET => quad.pos_env_offset = new_val,
                quad_prop::COLOR => {
                    self.quad_ui.quad_popup_color = new_val;
                    quad.colors = [unpack_color(new_val); 4];
                }
                quad_prop::COLOR_ENV => {
                    if let Some(index) = find_env(new_val, quad.color_env, 4) {
                        quad.color_env = index;
                    }
                }
                quad_prop::COLOR_ENV_OFFSET => quad.color_env_offset = new_val,
                _ => {}
            }
        }

        if prop != quad_prop::NONE && (state == EditState::End || state == EditState::OneGo) {
            self.end_quad_prop_track(prop);
            self.map().on_modify();
        }

        PopupResult::KeepOpen
    }

    /// `PopupPoint`.
    fn popup_point(&mut self, ui: &mut UiCtx<'_>, mut view: UiRect, _active: bool) -> PopupResult {
        let selected_quad_index = self.quad_ui.point_popup_selected_quad_index;
        let selected_quad_point = self.quad_ui.point_popup_selected_quad_point as usize;
        let layer = self.map().selected_layer_type(0, LAYERTYPE_QUADS);
        let slots: Vec<usize> = match &layer {
            None => Vec::new(),
            Some(l) => {
                let n = l.borrow().quads().unwrap().quads.len();
                self.map()
                    .selected_quads
                    .iter()
                    .filter(|&&s| (s as usize) < n)
                    .map(|&s| s as usize)
                    .collect()
            }
        };
        if selected_quad_index < 0 || selected_quad_index as usize >= slots.len() {
            return PopupResult::CloseCurrent;
        }
        let layer = layer.unwrap();
        let current = layer.borrow().quads().unwrap().quads[slots[selected_quad_index as usize]];

        let x = fx2i(current.points[selected_quad_point].x);
        let y = fx2i(current.points[selected_quad_point].y);
        let texture_u = (fx2f(current.texcoords[selected_quad_point].x) * 1024.0) as i32;
        let texture_v = (fx2f(current.texcoords[selected_quad_point].y) * 1024.0) as i32;

        let props = [
            Property::new("Pos X", x, PropType::Int, -1_000_000, 1_000_000),
            Property::new("Pos Y", y, PropType::Int, -1_000_000, 1_000_000),
            Property::new(
                "Color",
                pack_color(&current.colors[selected_quad_point]),
                PropType::Color,
                0,
                0,
            ),
            Property::new("Tex U", texture_u, PropType::Int, -1_000_000, 1_000_000),
            Property::new("Tex V", texture_v, PropType::Int, -1_000_000, 1_000_000),
        ];

        let r = POINT_PROP_IDS
            .with(|ids| self.do_properties_with_state(ui, &mut view, &props, ids, &[]));
        let (state, prop, new_val) = (r.state, r.prop, r.new_val);
        if prop != quad_point_prop::NONE && (state == EditState::Start || state == EditState::OneGo)
        {
            let selected = self.map().selected_quads.clone();
            let points = self.map().selected_quad_points;
            self.begin_quad_point_prop_track(&layer, &selected, points, -1, -1);
            self.add_quad_point_prop_track(prop);
        }

        for &slot in &slots {
            let mut l = layer.borrow_mut();
            let quad = &mut l.quads_mut().unwrap().quads[slot];
            for v in 0..4 {
                if !self.map().is_quad_corner_selected(v as i32) {
                    continue;
                }
                match prop {
                    quad_point_prop::POS_X => {
                        quad.points[v].x = i2fx(fx2i(quad.points[v].x) + new_val - x);
                    }
                    quad_point_prop::POS_Y => {
                        quad.points[v].y = i2fx(fx2i(quad.points[v].y) + new_val - y);
                    }
                    quad_point_prop::COLOR => quad.colors[v] = unpack_color(new_val),
                    quad_point_prop::TEX_U => {
                        quad.texcoords[v].x =
                            f2fx(fx2f(quad.texcoords[v].x) + (new_val - texture_u) as f32 / 1024.0);
                    }
                    quad_point_prop::TEX_V => {
                        quad.texcoords[v].y =
                            f2fx(fx2f(quad.texcoords[v].y) + (new_val - texture_v) as f32 / 1024.0);
                    }
                    _ => {}
                }
            }
        }

        if prop != quad_point_prop::NONE && (state == EditState::End || state == EditState::OneGo) {
            self.end_quad_point_prop_track(prop);
            self.map().on_modify();
        }

        PopupResult::KeepOpen
    }

    /// The value `CSoundSourcePropTracker::PropToValue` reads.
    fn sound_source_prop_value(&self, prop: i32) -> i32 {
        let Some((layer, index)) = self.selected_sound_source() else {
            return 0;
        };
        let l = layer.borrow();
        let s = &l.sounds().unwrap().sources[index];
        match prop {
            sound_prop::POS_X => s.position.x,
            sound_prop::POS_Y => s.position.y,
            sound_prop::LOOP => s.looped,
            sound_prop::PAN => s.pan,
            sound_prop::TIME_DELAY => s.time_delay,
            sound_prop::FALLOFF => s.falloff,
            sound_prop::POS_ENV => s.pos_env,
            sound_prop::POS_ENV_OFFSET => s.pos_env_offset,
            sound_prop::SOUND_ENV => s.sound_env,
            sound_prop::SOUND_ENV_OFFSET => s.sound_env_offset,
            _ => 0,
        }
    }

    /// `CEditorMap::SelectedSoundSource`: the layer and the index.
    pub(crate) fn selected_sound_source(&self) -> Option<(LayerRef, usize)> {
        let m = self.map();
        let layer = m.selected_layer_type(0, LAYERTYPE_SOUNDS)?;
        let n = layer.borrow().sounds().unwrap().sources.len();
        if m.selected_sound_source >= 0 && (m.selected_sound_source as usize) < n {
            Some((layer, m.selected_sound_source as usize))
        } else {
            None
        }
    }

    /// `PopupSource`.
    fn popup_source(&mut self, ui: &mut UiCtx<'_>, mut view: UiRect, _active: bool) -> PopupResult {
        let Some((layer, source_index)) = self.selected_sound_source() else {
            return PopupResult::CloseCurrent;
        };

        let mut button;

        // delete button
        (view, button) = view.h_split_bottom(12.0);
        if self.do_button_editor(
            ui,
            sid("PopupSource::s_DeleteButton"),
            "Delete",
            0,
            &button,
            BUTTONFLAG_LEFT,
            Some("Delete the current sound source."),
        ) != 0
        {
            let m = self.map();
            let action = ActionDeleteSoundSource::new(
                m,
                m.selected_group,
                m.selected_layers[0],
                m.selected_sound_source,
            );
            self.execute_action(HistoryType::Editor, Box::new(action), None);
            return PopupResult::CloseCurrent;
        }

        // Sound shape button
        (view, _) = view.h_split_bottom(3.0);
        (view, button) = view.h_split_bottom(12.0);

        const SHAPE_NAMES: [&str; 2] = ["Rectangle", "Circle"];

        let shape_type = {
            let mut l = layer.borrow_mut();
            let s = &mut l.sounds_mut().unwrap().sources[source_index];
            s.shape.type_ %= 2; // prevent out of array errors
            s.shape.type_
        };

        if self.do_button_editor(
            ui,
            sid("PopupSource::s_ShapeTypeButton"),
            SHAPE_NAMES[shape_type.rem_euclid(2) as usize],
            0,
            &button,
            BUTTONFLAG_LEFT,
            Some("Change sound source shape."),
        ) != 0
        {
            let m = self.map();
            let action = ActionEditSoundSourceShape::new(
                m,
                m.selected_group,
                m.selected_layers[0],
                m.selected_sound_source,
                (shape_type + 1) % 2,
            );
            self.execute_action(HistoryType::Editor, Box::new(action), None);
        }

        let source = layer.borrow().sounds().unwrap().sources[source_index];
        let props = [
            Property::new(
                "Pos X",
                source.position.x / 1000,
                PropType::Int,
                -1_000_000,
                1_000_000,
            ),
            Property::new(
                "Pos Y",
                source.position.y / 1000,
                PropType::Int,
                -1_000_000,
                1_000_000,
            ),
            Property::new("Loop", source.looped, PropType::Bool, 0, 1),
            Property::new("Pan", source.pan, PropType::Bool, 0, 1),
            Property::new("Delay", source.time_delay, PropType::Int, 0, 1_000_000),
            Property::new("Falloff", source.falloff, PropType::Int, 0, 255),
            Property::new("Pos. Env", source.pos_env + 1, PropType::Envelope, 0, 0),
            Property::new(
                "Pos. TO",
                source.pos_env_offset,
                PropType::Int,
                -1_000_000,
                1_000_000,
            ),
            Property::new("Sound Env", source.sound_env + 1, PropType::Envelope, 0, 0),
            Property::new(
                "Sound. TO",
                source.sound_env_offset,
                PropType::Int,
                -1_000_000,
                1_000_000,
            ),
        ];

        let r = SOURCE_PROP_IDS
            .with(|ids| self.do_properties_with_state(ui, &mut view, &props, ids, &[]));
        let (state, prop, new_val) = (r.state, r.prop, r.new_val);
        if prop != sound_prop::NONE && (state == EditState::End || state == EditState::OneGo) {
            self.map().on_modify();
        }

        // m_SoundSourcePropTracker.Begin
        {
            let (gi, li) = {
                let m = self.map();
                (m.selected_group, m.selected_layers[0])
            };
            let v = self.sound_source_prop_value(prop);
            self.map_mut()
                .trackers
                .quad_trackers
                .sound_source_prop
                .begin(prop, state, gi, li, |_| v);
        }

        let num_envelopes = self.map().envelopes.len() as i32;
        let channels: Vec<i32> = self
            .map()
            .envelopes
            .iter()
            .map(|e| e.borrow().get_channels())
            .collect();
        {
            let mut l = layer.borrow_mut();
            let s = &mut l.sounds_mut().unwrap().sources[source_index];
            match prop {
                sound_prop::POS_X => s.position.x = new_val.wrapping_mul(1000),
                sound_prop::POS_Y => s.position.y = new_val.wrapping_mul(1000),
                sound_prop::LOOP => s.looped = new_val,
                sound_prop::PAN => s.pan = new_val,
                sound_prop::TIME_DELAY => s.time_delay = new_val,
                sound_prop::FALLOFF => s.falloff = new_val,
                sound_prop::POS_ENV | sound_prop::SOUND_ENV => {
                    let (current, wanted) = if prop == sound_prop::POS_ENV {
                        (s.pos_env, 3)
                    } else {
                        (s.sound_env, 1)
                    };
                    let mut index = (new_val - 1).clamp(-1, num_envelopes - 1);
                    let step = if index < current { -1 } else { 1 };
                    while index >= -1 && index < num_envelopes {
                        if index == -1 || channels[index as usize] == wanted {
                            if prop == sound_prop::POS_ENV {
                                s.pos_env = index;
                            } else {
                                s.sound_env = index;
                            }
                            break;
                        }
                        index += step;
                    }
                }
                sound_prop::POS_ENV_OFFSET => s.pos_env_offset = new_val,
                sound_prop::SOUND_ENV_OFFSET => s.sound_env_offset = new_val,
                _ => {}
            }
        }

        // m_SoundSourcePropTracker.End
        {
            let (gi, li) = {
                let m = self.map();
                (m.selected_group, m.selected_layers[0])
            };
            let v = self.sound_source_prop_value(prop);
            let tracker = &mut self.map_mut().trackers.quad_trackers.sound_source_prop;
            if let Some(value) =
                tracker.end(prop, state, gi, li, |_| v, |t, v| v != t.original_value)
            {
                let t = *tracker;
                let m = self.map();
                let action = ActionEditSoundSourceProp::new(
                    m,
                    t.original_group_index,
                    t.original_layer_index,
                    m.selected_sound_source,
                    prop,
                    t.original_value,
                    value,
                );
                self.record_action(HistoryType::Editor, Box::new(action));
            }
        }

        // source shape properties
        let source = layer.borrow().sounds().unwrap().sources[source_index];
        let shape_value = |ed: &Editor, rect: bool, prop: i32| -> i32 {
            let Some((layer, index)) = ed.selected_sound_source() else {
                return 0;
            };
            let s = layer.borrow().sounds().unwrap().sources[index].shape;
            if rect {
                match prop {
                    0 => s.data[0],
                    1 => s.data[1],
                    _ => 0,
                }
            } else if prop == 0 {
                s.data[0]
            } else {
                0
            }
        };
        match source.shape.type_ {
            SOUNDSHAPE_CIRCLE => {
                let props = [Property::new(
                    "Radius",
                    source.shape.data[0],
                    PropType::Int,
                    0,
                    1_000_000,
                )];
                let r = SOURCE_CIRCLE_IDS
                    .with(|ids| self.do_properties_with_state(ui, &mut view, &props, ids, &[]));
                let (local_state, local_prop, new_val) = (r.state, r.prop, r.new_val);
                if local_prop != -1
                    && (local_state == EditState::End || local_state == EditState::OneGo)
                {
                    self.map().on_modify();
                }

                let (gi, li) = {
                    let m = self.map();
                    (m.selected_group, m.selected_layers[0])
                };
                let v = shape_value(self, false, local_prop);
                self.map_mut()
                    .trackers
                    .quad_trackers
                    .sound_source_circle_shape_prop
                    .begin(local_prop, local_state, gi, li, |_| v);

                if local_prop == 0 {
                    layer.borrow_mut().sounds_mut().unwrap().sources[source_index]
                        .shape
                        .data[0] = new_val;
                }

                let v = shape_value(self, false, local_prop);
                let tracker = &mut self
                    .map_mut()
                    .trackers
                    .quad_trackers
                    .sound_source_circle_shape_prop;
                if let Some(value) = tracker.end(
                    local_prop,
                    local_state,
                    gi,
                    li,
                    |_| v,
                    |t, v| v != t.original_value,
                ) {
                    let t = *tracker;
                    let m = self.map();
                    let action = ActionEditSoundSourceShapeProp::new(
                        m,
                        t.original_group_index,
                        t.original_layer_index,
                        m.selected_sound_source,
                        false,
                        local_prop,
                        t.original_value,
                        value,
                    );
                    self.record_action(HistoryType::Editor, Box::new(action));
                }
            }
            SOUNDSHAPE_RECTANGLE => {
                let props = [
                    Property::new(
                        "Width",
                        source.shape.data[0] / 1024,
                        PropType::Int,
                        0,
                        1_000_000,
                    ),
                    Property::new(
                        "Height",
                        source.shape.data[1] / 1024,
                        PropType::Int,
                        0,
                        1_000_000,
                    ),
                ];
                let r = SOURCE_RECT_IDS
                    .with(|ids| self.do_properties_with_state(ui, &mut view, &props, ids, &[]));
                let (local_state, local_prop, new_val) = (r.state, r.prop, r.new_val);
                if local_prop != -1
                    && (local_state == EditState::End || local_state == EditState::OneGo)
                {
                    self.map().on_modify();
                }

                let (gi, li) = {
                    let m = self.map();
                    (m.selected_group, m.selected_layers[0])
                };
                let v = shape_value(self, true, local_prop);
                self.map_mut()
                    .trackers
                    .quad_trackers
                    .sound_source_rect_shape_prop
                    .begin(local_prop, local_state, gi, li, |_| v);

                if local_prop == 0 || local_prop == 1 {
                    layer.borrow_mut().sounds_mut().unwrap().sources[source_index]
                        .shape
                        .data[local_prop as usize] = new_val.wrapping_mul(1024);
                }

                let v = shape_value(self, true, local_prop);
                let tracker = &mut self
                    .map_mut()
                    .trackers
                    .quad_trackers
                    .sound_source_rect_shape_prop;
                if let Some(value) = tracker.end(
                    local_prop,
                    local_state,
                    gi,
                    li,
                    |_| v,
                    |t, v| v != t.original_value,
                ) {
                    let t = *tracker;
                    let m = self.map();
                    let action = ActionEditSoundSourceShapeProp::new(
                        m,
                        t.original_group_index,
                        t.original_layer_index,
                        m.selected_sound_source,
                        true,
                        local_prop,
                        t.original_value,
                        value,
                    );
                    self.record_action(HistoryType::Editor, Box::new(action));
                }
            }
            _ => {}
        }

        PopupResult::KeepOpen
    }

    /// `AddQuadOrSound`.
    pub(crate) fn add_quad_or_sound(&mut self, ui: &mut UiCtx<'_>) {
        let Some(layer) = self.map().selected_layer(0) else {
            return;
        };
        let t = layer.borrow().type_;
        if t != LAYERTYPE_QUADS && t != LAYERTYPE_SOUNDS {
            return;
        }

        let Some(group) = self.map().selected_group() else {
            return;
        };

        let (mut x, mut y);
        {
            let map = self.map();
            let g = group.borrow();
            let group_rect =
                crate::map_view::group_mapping(ui.gfx, &g, &map.ed.map_view, map.preview_zoom);
            x = (group_rect.top_left.x + group_rect.width() / 2.0) as i32;
            y = (group_rect.top_left.y + group_rect.height() / 2.0) as i32;
            if self.dialog == DIALOG_NONE
                && LineInput::active_input().is_none()
                && ui.input.key_press(KEY_Q)
                && ui.input.modifier_is_pressed()
            {
                let mouse = self.mouse_world_pos();
                let world_offset = map.ed.map_view.world_offset;
                x = (x as f32
                    + (mouse.x
                        - (world_offset.x * g.parallax_x as f32 / 100.0)
                        - g.offset_x as f32)) as i32;
                y = (y as f32
                    + (mouse.y
                        - (world_offset.y * g.parallax_y as f32 / 100.0)
                        - g.offset_y as f32)) as i32;
            }
        }

        let m = self.map();
        let (gi, li) = (m.selected_group, m.selected_layers[0]);
        if t == LAYERTYPE_QUADS {
            let action = ActionNewEmptyQuad::new(m, gi, li, x, y);
            self.execute_action(HistoryType::Editor, Box::new(action), None);
        } else {
            let action = ActionNewEmptySound::new(m, gi, li, x, y);
            self.execute_action(HistoryType::Editor, Box::new(action), None);
        }
    }
}

// ---------------------------------------------------------------------------
// Actions

/// `CEditorActionEditQuadPoint`.
pub struct ActionEditQuadPoint {
    base: LayerBase,
    quad_index: i32,
    previous_points: Vec<Point>,
    current_points: Vec<Point>,
    display_text: String,
}

impl ActionEditQuadPoint {
    pub fn new(
        map: &crate::mapitems::map::EditorMap,
        group_index: i32,
        layer_index: i32,
        quad_index: i32,
        previous_points: Vec<Point>,
        current_points: Vec<Point>,
    ) -> Self {
        ActionEditQuadPoint {
            base: LayerBase::new(map, group_index, layer_index),
            quad_index,
            previous_points,
            current_points,
            display_text: display("Edit quad points".to_owned()),
        }
    }

    fn apply(&self, value: &[Point]) {
        let mut l = self.base.layer.borrow_mut();
        let quad = &mut l.quads_mut().unwrap().quads[self.quad_index as usize];
        assert!(
            quad.points.len() == value.len(),
            "Expected {} values, got {}",
            quad.points.len(),
            value.len()
        );
        quad.points.copy_from_slice(value);
    }
}

impl EditorAction for ActionEditQuadPoint {
    fn undo(&mut self, _ed: &mut Editor) {
        self.apply(&self.previous_points);
    }
    fn redo(&mut self, _ed: &mut Editor) {
        self.apply(&self.current_points);
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `CEditorActionEditQuadColor`.
pub struct ActionEditQuadColor {
    base: LayerBase,
    quad_index: i32,
    previous_colors: Vec<Color>,
    current_colors: Vec<Color>,
    display_text: String,
}

impl ActionEditQuadColor {
    pub fn new(
        map: &crate::mapitems::map::EditorMap,
        group_index: i32,
        layer_index: i32,
        quad_index: i32,
        previous_colors: Vec<Color>,
        current_colors: Vec<Color>,
    ) -> Self {
        ActionEditQuadColor {
            base: LayerBase::new(map, group_index, layer_index),
            quad_index,
            previous_colors,
            current_colors,
            display_text: display("Edit quad point colors".to_owned()),
        }
    }

    fn apply(&self, value: &[Color]) {
        let mut l = self.base.layer.borrow_mut();
        let quad = &mut l.quads_mut().unwrap().quads[self.quad_index as usize];
        assert!(
            quad.colors.len() == value.len(),
            "Expected {} values, got {}",
            quad.colors.len(),
            value.len()
        );
        quad.colors.copy_from_slice(value);
    }
}

impl EditorAction for ActionEditQuadColor {
    fn undo(&mut self, _ed: &mut Editor) {
        self.apply(&self.previous_colors);
    }
    fn redo(&mut self, _ed: &mut Editor) {
        self.apply(&self.current_colors);
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `CEditorActionEditQuadProp`.
pub struct ActionEditQuadProp {
    base: LayerBase,
    quad_index: i32,
    prop: i32,
    previous: i32,
    current: i32,
    display_text: String,
}

impl ActionEditQuadProp {
    pub fn new(
        map: &crate::mapitems::map::EditorMap,
        group_index: i32,
        layer_index: i32,
        quad_index: i32,
        prop: i32,
        previous: i32,
        current: i32,
    ) -> Self {
        const NAMES: [Option<&str>; 8] = [
            Some("order"),
            Some("pos X"),
            Some("pos Y"),
            Some("pos env"),
            Some("pos env offset"),
            None, // color
            Some("color env"),
            Some("color env offset"),
        ];
        assert!(
            prop != quad_prop::COLOR,
            "Color prop implemented by CEditorActionEditQuadPointProp"
        );
        let base = LayerBase::new(map, group_index, layer_index);
        let display_text = display(format!(
            "Edit quad {} property in layer {} of group {}",
            NAMES[prop as usize].unwrap_or("(null)"),
            base.layer_index,
            base.group_index
        ));
        ActionEditQuadProp {
            base,
            quad_index,
            prop,
            previous,
            current,
            display_text,
        }
    }

    fn apply(&self, value: i32) {
        let mut l = self.base.layer.borrow_mut();
        let quad = &mut l.quads_mut().unwrap().quads[self.quad_index as usize];
        match self.prop {
            quad_prop::POS_ENV => quad.pos_env = value,
            quad_prop::POS_ENV_OFFSET => quad.pos_env_offset = value,
            quad_prop::COLOR_ENV => quad.color_env = value,
            quad_prop::COLOR_ENV_OFFSET => quad.color_env_offset = value,
            _ => {}
        }
    }
}

impl EditorAction for ActionEditQuadProp {
    fn undo(&mut self, _ed: &mut Editor) {
        self.apply(self.previous);
    }
    fn redo(&mut self, _ed: &mut Editor) {
        self.apply(self.current);
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `CEditorActionEditQuadPointProp`.
pub struct ActionEditQuadPointProp {
    base: LayerBase,
    quad_index: i32,
    point_index: i32,
    prop: i32,
    previous: i32,
    current: i32,
    display_text: String,
}

impl ActionEditQuadPointProp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        map: &crate::mapitems::map::EditorMap,
        group_index: i32,
        layer_index: i32,
        quad_index: i32,
        point_index: i32,
        prop: i32,
        previous: i32,
        current: i32,
    ) -> Self {
        const NAMES: [&str; 5] = ["pos X", "pos Y", "color", "tex U", "tex V"];
        let base = LayerBase::new(map, group_index, layer_index);
        let display_text = display(format!(
            "Edit quad point {} property in layer {} of group {}",
            NAMES[prop as usize], base.layer_index, base.group_index
        ));
        ActionEditQuadPointProp {
            base,
            quad_index,
            point_index,
            prop,
            previous,
            current,
            display_text,
        }
    }

    fn apply(&self, ed: &mut Editor, value: i32) {
        let mut l = self.base.layer.borrow_mut();
        let quad = &mut l.quads_mut().unwrap().quads[self.quad_index as usize];
        let p = self.point_index as usize;

        match self.prop {
            quad_point_prop::COLOR => {
                let color_pick = renet_ui::color::unpack_alpha_last(value as u32, true);

                quad.colors[p].r = (color_pick.r * 255.0) as i32;
                quad.colors[p].g = (color_pick.g * 255.0) as i32;
                quad.colors[p].b = (color_pick.b * 255.0) as i32;
                quad.colors[p].a = (color_pick.a * 255.0) as i32;

                let mut ctx = ed.color_picker_popup_context.borrow_mut();
                ctx.rgba_color = color_pick;
                ctx.hsla_color_value = renet_ui::color::rgb_to_hsl(color_pick);
                ctx.hsva_color = renet_ui::color::hsl_to_hsv(ctx.hsla_color_value);
            }
            quad_point_prop::TEX_U => quad.texcoords[p].x = value,
            quad_point_prop::TEX_V => quad.texcoords[p].y = value,
            _ => {}
        }
    }
}

impl EditorAction for ActionEditQuadPointProp {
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

/// `CEditorActionDeleteSoundSource`.
pub struct ActionDeleteSoundSource {
    base: LayerBase,
    source_index: i32,
    source: renet_map::mapitems::SoundSource,
    display_text: String,
}

impl ActionDeleteSoundSource {
    pub fn new(
        map: &crate::mapitems::map::EditorMap,
        group_index: i32,
        layer_index: i32,
        source_index: i32,
    ) -> Self {
        let base = LayerBase::new(map, group_index, layer_index);
        let source = base.layer.borrow().sounds().unwrap().sources[source_index as usize];
        ActionDeleteSoundSource {
            base,
            source_index,
            source,
            display_text: display(format!(
                "Delete sound source {source_index} in layer {layer_index} of group {group_index}"
            )),
        }
    }
}

impl EditorAction for ActionDeleteSoundSource {
    fn undo(&mut self, ed: &mut Editor) {
        self.base
            .layer
            .borrow_mut()
            .sounds_mut()
            .unwrap()
            .sources
            .insert(self.source_index as usize, self.source);
        ed.map_mut().selected_sound_source = self.source_index;
        ed.map().on_modify();
    }
    fn redo(&mut self, ed: &mut Editor) {
        self.base
            .layer
            .borrow_mut()
            .sounds_mut()
            .unwrap()
            .sources
            .remove(self.source_index as usize);
        ed.map_mut().selected_sound_source -= 1;
        ed.map().on_modify();
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `CEditorActionEditSoundSourceShape`.
pub struct ActionEditSoundSourceShape {
    base: LayerBase,
    source_index: i32,
    current_value: i32,
    saved_shape: renet_map::mapitems::SoundShape,
    display_text: String,
}

impl ActionEditSoundSourceShape {
    pub fn new(
        map: &crate::mapitems::map::EditorMap,
        group_index: i32,
        layer_index: i32,
        source_index: i32,
        value: i32,
    ) -> Self {
        let base = LayerBase::new(map, group_index, layer_index);
        // `Save`
        let saved_shape =
            base.layer.borrow().sounds().unwrap().sources[source_index as usize].shape;
        const SHAPE_NAMES: [&str; 2] = ["rectangle", "circle"];
        ActionEditSoundSourceShape {
            base,
            source_index,
            current_value: value,
            saved_shape,
            display_text: display(format!(
                "Edit shape of sound source {source_index} in layer {layer_index} of group {group_index} to {}",
                SHAPE_NAMES[value as usize]
            )),
        }
    }
}

impl EditorAction for ActionEditSoundSourceShape {
    fn undo(&mut self, ed: &mut Editor) {
        self.base.layer.borrow_mut().sounds_mut().unwrap().sources[self.source_index as usize]
            .shape = self.saved_shape;
        ed.map().on_modify();
    }
    fn redo(&mut self, ed: &mut Editor) {
        {
            let mut l = self.base.layer.borrow_mut();
            let source = &mut l.sounds_mut().unwrap().sources[self.source_index as usize];
            source.shape.type_ = self.current_value;

            // set default values
            match source.shape.type_ {
                SOUNDSHAPE_CIRCLE => source.shape.data[0] = 1000,
                SOUNDSHAPE_RECTANGLE => {
                    source.shape.data[0] = f2fx(1000.0);
                    source.shape.data[1] = f2fx(800.0);
                }
                _ => {}
            }
        }
        ed.map().on_modify();
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `CEditorActionEditSoundSourceProp`.
pub struct ActionEditSoundSourceProp {
    base: LayerBase,
    source_index: i32,
    prop: i32,
    previous: i32,
    current: i32,
    display_text: String,
}

impl ActionEditSoundSourceProp {
    pub fn new(
        map: &crate::mapitems::map::EditorMap,
        group_index: i32,
        layer_index: i32,
        source_index: i32,
        prop: i32,
        previous: i32,
        current: i32,
    ) -> Self {
        const NAMES: [&str; 10] = [
            "pos X",
            "pos Y",
            "loop",
            "pan",
            "time delay",
            "falloff",
            "pos env",
            "pos env offset",
            "sound env",
            "sound env offset",
        ];
        ActionEditSoundSourceProp {
            base: LayerBase::new(map, group_index, layer_index),
            source_index,
            prop,
            previous,
            current,
            display_text: display(format!(
                "Edit sound source {source_index} in layer {layer_index} of group {group_index} {} property",
                NAMES[prop as usize]
            )),
        }
    }

    fn apply(&self, ed: &mut Editor, value: i32) {
        {
            let mut l = self.base.layer.borrow_mut();
            let s = &mut l.sounds_mut().unwrap().sources[self.source_index as usize];
            match self.prop {
                sound_prop::POS_X => s.position.x = value,
                sound_prop::POS_Y => s.position.y = value,
                sound_prop::LOOP => s.looped = value,
                sound_prop::PAN => s.pan = value,
                sound_prop::TIME_DELAY => s.time_delay = value,
                sound_prop::FALLOFF => s.falloff = value,
                sound_prop::POS_ENV => s.pos_env = value,
                sound_prop::POS_ENV_OFFSET => s.pos_env_offset = value,
                sound_prop::SOUND_ENV => s.sound_env = value,
                sound_prop::SOUND_ENV_OFFSET => s.sound_env_offset = value,
                _ => {}
            }
        }
        ed.map().on_modify();
    }
}

impl EditorAction for ActionEditSoundSourceProp {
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

/// `CEditorActionEditRectSoundSourceShapeProp` (`rect`) and
/// `CEditorActionEditCircleSoundSourceShapeProp`.
pub struct ActionEditSoundSourceShapeProp {
    base: LayerBase,
    source_index: i32,
    rect: bool,
    prop: i32,
    previous: i32,
    current: i32,
    display_text: String,
}

impl ActionEditSoundSourceShapeProp {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        map: &crate::mapitems::map::EditorMap,
        group_index: i32,
        layer_index: i32,
        source_index: i32,
        rect: bool,
        prop: i32,
        previous: i32,
        current: i32,
    ) -> Self {
        let name = if rect {
            ["width", "height"][prop as usize]
        } else {
            ["radius"][prop as usize]
        };
        ActionEditSoundSourceShapeProp {
            base: LayerBase::new(map, group_index, layer_index),
            source_index,
            rect,
            prop,
            previous,
            current,
            display_text: display(format!(
                "Edit sound source {source_index} in layer {layer_index} of group {group_index} sound shape {name} property"
            )),
        }
    }

    fn apply(&self, ed: &mut Editor, value: i32) {
        {
            let mut l = self.base.layer.borrow_mut();
            let s = &mut l.sounds_mut().unwrap().sources[self.source_index as usize];
            if self.rect {
                if self.prop == 0 || self.prop == 1 {
                    s.shape.data[self.prop as usize] = value;
                }
            } else if self.prop == 0 {
                s.shape.data[0] = value;
            }
        }
        ed.map().on_modify();
    }
}

impl EditorAction for ActionEditSoundSourceShapeProp {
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

/// `CEditorActionNewEmptySound`.
pub struct ActionNewEmptySound {
    base: LayerBase,
    x: i32,
    y: i32,
    display_text: String,
}

impl ActionNewEmptySound {
    pub fn new(
        map: &crate::mapitems::map::EditorMap,
        group_index: i32,
        layer_index: i32,
        x: i32,
        y: i32,
    ) -> Self {
        ActionNewEmptySound {
            base: LayerBase::new(map, group_index, layer_index),
            x,
            y,
            display_text: display(format!(
                "New sound in layer {layer_index} of group {group_index}"
            )),
        }
    }
}

impl EditorAction for ActionNewEmptySound {
    fn undo(&mut self, ed: &mut Editor) {
        // Undo is simply deleting the added source
        self.base
            .layer
            .borrow_mut()
            .sounds_mut()
            .unwrap()
            .sources
            .pop();
        ed.map().on_modify();
    }
    fn redo(&mut self, ed: &mut Editor) {
        self.base
            .layer
            .borrow_mut()
            .sounds_mut()
            .unwrap()
            .new_source(self.x, self.y);
        ed.map().on_modify();
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `CEditorActionNewEmptyQuad`.
pub struct ActionNewEmptyQuad {
    base: LayerBase,
    x: i32,
    y: i32,
    display_text: String,
}

impl ActionNewEmptyQuad {
    pub fn new(
        map: &crate::mapitems::map::EditorMap,
        group_index: i32,
        layer_index: i32,
        x: i32,
        y: i32,
    ) -> Self {
        ActionNewEmptyQuad {
            base: LayerBase::new(map, group_index, layer_index),
            x,
            y,
            display_text: display(format!(
                "New quad in layer {layer_index} of group {group_index}"
            )),
        }
    }
}

impl EditorAction for ActionNewEmptyQuad {
    fn undo(&mut self, ed: &mut Editor) {
        // Undo is simply deleting the added quad
        self.base
            .layer
            .borrow_mut()
            .quads_mut()
            .unwrap()
            .quads
            .pop();
        ed.map().on_modify();
    }
    fn redo(&mut self, ed: &mut Editor) {
        let image = self.base.layer.borrow().quads().unwrap().image;
        let (mut width, mut height) = (64, 64);
        if image >= 0 {
            let img = ed.map().images[image as usize].borrow();
            width = img.width as i32;
            height = img.height as i32;
        }

        self.base
            .layer
            .borrow_mut()
            .quads_mut()
            .unwrap()
            .new_quad(self.x, self.y, width, height);

        ed.map().on_modify();
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `CEditorActionNewQuad`.
pub struct ActionNewQuad {
    base: LayerBase,
    quad: Quad,
    display_text: String,
}

impl ActionNewQuad {
    pub fn new(map: &crate::mapitems::map::EditorMap, group_index: i32, layer_index: i32) -> Self {
        let base = LayerBase::new(map, group_index, layer_index);
        let quad = *base.layer.borrow().quads().unwrap().quads.last().unwrap();
        ActionNewQuad {
            base,
            quad,
            display_text: display(format!(
                "New quad in layer {layer_index} of group {group_index}"
            )),
        }
    }
}

impl EditorAction for ActionNewQuad {
    fn undo(&mut self, _ed: &mut Editor) {
        self.base
            .layer
            .borrow_mut()
            .quads_mut()
            .unwrap()
            .quads
            .pop();
    }
    fn redo(&mut self, _ed: &mut Editor) {
        self.base
            .layer
            .borrow_mut()
            .quads_mut()
            .unwrap()
            .quads
            .push(self.quad);
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `CEditorActionMoveSoundSource`.
pub struct ActionMoveSoundSource {
    base: LayerBase,
    source_index: i32,
    original_position: Point,
    current_position: Point,
    display_text: String,
}

impl ActionMoveSoundSource {
    pub fn new(
        map: &crate::mapitems::map::EditorMap,
        group_index: i32,
        layer_index: i32,
        source_index: i32,
        original_position: Point,
        current_position: Point,
    ) -> Self {
        ActionMoveSoundSource {
            base: LayerBase::new(map, group_index, layer_index),
            source_index,
            original_position,
            current_position,
            display_text: display(format!(
                "Move sound source {source_index} of layer {layer_index} in group {group_index}"
            )),
        }
    }
}

impl EditorAction for ActionMoveSoundSource {
    fn undo(&mut self, _ed: &mut Editor) {
        let mut l = self.base.layer.borrow_mut();
        assert!(
            l.type_ == LAYERTYPE_SOUNDS,
            "Layer type does not match a sound layer"
        );
        l.sounds_mut().unwrap().sources[self.source_index as usize].position =
            self.original_position;
    }
    fn redo(&mut self, _ed: &mut Editor) {
        let mut l = self.base.layer.borrow_mut();
        assert!(
            l.type_ == LAYERTYPE_SOUNDS,
            "Layer type does not match a sound layer"
        );
        l.sounds_mut().unwrap().sources[self.source_index as usize].position =
            self.current_position;
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}
