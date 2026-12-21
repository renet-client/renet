//! Port of `envelope_editor.{h,cpp}` (`CEnvelopeEditor`), the envelope part
//! of `mapitems/map.cpp` (`NewEnvelope`, `DeleteEnvelope`, `MoveEnvelope`,
//! the envelope point selection, ...), `references.{h,cpp}`, the envelope
//! actions of `editor_actions.cpp` and `CEnvelopeEditorOperationTracker`.

use std::collections::BTreeMap;
use std::rc::Rc;

use renet_console::keys::*;
use renet_graphics::{ColorRgba, FreeformItem, LineItem, LineItemBatch, QuadItem, Vec2};
use renet_map::mapitems::{
    CURVETYPE_BEZIER, CURVETYPE_LINEAR, CURVETYPE_SMOOTH, CURVETYPE_STEP, EnvPointRuntime,
    FixedTime, NUM_CURVETYPES,
};
use renet_map::math::{f2fx, fx2f};
use renet_text::{TEXTALIGN_ML, TEXTALIGN_MR};
use renet_ui::{
    BUTTONFLAG_LEFT, BUTTONFLAG_RIGHT, EditState, LineInput, LineInputNumber, PopupMenuProperties,
    PopupResult, UiCtx, UiId, UiRect,
};

use crate::editor::*;
use crate::history::{ActionBox, ActionBulk, EditorAction, HistoryType, display};
use crate::mapitems::envelope::{Envelope, EnvelopeRef, EnvelopeType};
use crate::mapitems::layer::{LayerKind, LayerRef};
use crate::mapitems::map::EditorMap;
use crate::popups::{editor_popup, sid};
use crate::smooth_value::SmoothValue;

type Corners = renet_graphics::Corners;

const CHANNEL_NAMES: [[&str; 4]; 4] = [
    ["V", "", "", ""],
    ["", "", "", ""],
    ["X", "Y", "R", ""],
    ["R", "G", "B", "A"],
];

const CURVE_TYPE_NAMES: [&str; 6] = ["Step", "Linear", "Slow", "Fast", "Smooth", "Bezier"];
const CURVE_TYPE_NAMES_SHORT: [&str; 6] = ["N", "L", "S", "F", "M", "B"];

/// `CurveTypeNameShort`.
fn curve_type_name_short(curve_type: i32) -> &'static str {
    if (0..CURVE_TYPE_NAMES_SHORT.len() as i32).contains(&curve_type) {
        return CURVE_TYPE_NAMES_SHORT[curve_type as usize];
    }
    "!?"
}

/// `ClampDelta`.
fn clamp_delta(val: f32, delta: f32, min: f32, max: f32) -> f32 {
    if val + delta <= min {
        return min - val;
    }
    if val + delta >= max {
        return max - val;
    }
    delta
}

/// `in_range(a, lower, upper)`.
fn in_range(a: f32, lower: f32, upper: f32) -> bool {
    lower <= a && a <= upper
}

fn distance_squared(a: Vec2, b: Vec2) -> f32 {
    let d = Vec2::new(a.x - b.x, a.y - b.y);
    d.x * d.x + d.y * d.y
}

/// `ColorRGBA::operator[]`.
fn channel(c: &ColorRgba, i: usize) -> f32 {
    match i {
        0 => c.r,
        1 => c.g,
        2 => c.b,
        _ => c.a,
    }
}

fn color_of(v: [f32; 4]) -> ColorRgba {
    ColorRgba::new(v[0], v[1], v[2], v[3])
}

/// The unit of a `CTimeStep`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TimeUnit {
    Milliseconds,
    Seconds,
    Minutes,
}

/// `CTimeStep`.
#[derive(Clone, Copy)]
struct TimeStep {
    unit: TimeUnit,
    /// `std::chrono::milliseconds`.
    value: i64,
}

impl TimeStep {
    const fn ms(v: i64) -> Self {
        TimeStep {
            unit: TimeUnit::Milliseconds,
            value: v,
        }
    }
    const fn s(v: i64) -> Self {
        TimeStep {
            unit: TimeUnit::Seconds,
            value: v * 1000,
        }
    }
    const fn min(v: i64) -> Self {
        TimeStep {
            unit: TimeUnit::Minutes,
            value: v * 60000,
        }
    }
    fn mul(self, k: i32) -> Self {
        TimeStep {
            unit: self.unit,
            value: self.value * k as i64,
        }
    }
    fn sub(self, o: TimeStep) -> Self {
        TimeStep {
            unit: self.unit,
            value: self.value - o.value,
        }
    }
    /// `Format`.
    fn format(&self) -> String {
        let milliseconds = (self.value % 1000) as i32;
        let seconds = ((self.value / 1000) % 60) as i32;
        let minutes = (self.value / 60000) as i32;
        let s = match self.unit {
            TimeUnit::Milliseconds => {
                if minutes != 0 {
                    format!("{minutes}:{seconds:02}.{milliseconds:03}min")
                } else if seconds != 0 {
                    format!("{seconds}.{milliseconds:03}s")
                } else {
                    format!("{milliseconds}ms")
                }
            }
            TimeUnit::Seconds => {
                if minutes != 0 {
                    format!("{minutes}:{seconds:02}min")
                } else {
                    format!("{seconds}s")
                }
            }
            TimeUnit::Minutes => format!("{minutes}min"),
        };
        renet_console::cstr::copy_trunc_str(&s, 16)
    }
    /// `AsSeconds`.
    fn as_seconds(&self) -> f32 {
        (self.value as f64 / 1000.0) as f32
    }
}

/// `CEnvelopeEditor::CState`.
#[derive(Clone, Debug)]
pub struct EnvelopeEditorState {
    pub zoom_x: SmoothValue,
    pub zoom_y: SmoothValue,
    pub reset_zoom: bool,
    pub offset: Vec2,
    pub active_channels: i32,
}

impl Default for EnvelopeEditorState {
    /// `Reset`.
    fn default() -> Self {
        EnvelopeEditorState {
            zoom_x: SmoothValue::new(1.0, 0.1, 600.0),
            zoom_y: SmoothValue::new(640.0, 0.1, 32000.0),
            reset_zoom: true,
            offset: Vec2::new(0.1, 0.5),
            active_channels: 0b1111,
        }
    }
}

/// `EEnvelopeEditorOp`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EnvelopeEditorOp {
    #[default]
    None,
    Select,
    DragPoint,
    DragPointX,
    DragPointY,
    ContextMenu,
    BoxSelect,
    DragTimeBar,
    Scale,
}

/// `CEnvelopeEditorOperationTracker::SPointData`.
#[derive(Clone, Debug, Default)]
struct SavedPointData {
    used: bool,
    time: FixedTime,
    values: BTreeMap<i32, i32>,
}

/// `CEnvelopeEditorOperationTracker` (the map's `m_EnvOpTracker`).
#[derive(Clone, Debug, Default)]
pub struct EnvelopeOperationTracker {
    tracked_op: EnvelopeEditorOp,
    saved_values: BTreeMap<i32, SavedPointData>,
}

/// `CPopupEnvelopePoint`'s state.
pub struct PopupEnvelopePointState {
    values: [i32; 4],
    value_input: LineInputNumber,
    time_input: LineInputNumber,
    current_time: f32,
    current_value: f32,
    color_picker_button_id: UiId,
    delete_button_id: UiId,
}

/// `CEnvelopeEditor` (the parts that are not per map).
pub struct EnvelopeEditor {
    redo_button_id: UiId,
    undo_button_id: UiId,
    new_sound_envelope_button_id: UiId,
    new_color_envelope_button_id: UiId,
    new_position_envelope_button_id: UiId,
    delete_button_id: UiId,
    move_right_button_id: UiId,
    move_left_button_id: UiId,
    zoom_out_button_id: UiId,
    reset_zoom_button_id: UiId,
    zoom_in_button_id: UiId,
    envelope_selector_id: UiId,
    prev_envelope_button_id: UiId,
    next_envelope_button_id: UiId,
    channel_button_ids: [UiId; 4],
    envelope_editor_id: UiId,
    scale_operation_id: UiId,
    name_input: LineInput,
    /// The envelope `m_NameInput` is bound to (`SetBuffer`).
    name_input_envelope: Option<EnvelopeRef>,
    button_used: i32,
    operation: EnvelopeEditorOp,
    accurate_drag_values_x: Vec<f32>,
    accurate_drag_values_y: Vec<f32>,
    mouse_start: Vec2,
    scale_factor: Vec2,
    midpoint: Vec2,
    initial_positions_x: Vec<f32>,
    initial_positions_y: Vec<f32>,

    popup_point_id: UiId,
    popup_point: PopupEnvelopePointState,
    popup_point_multi_id: UiId,
    project_onto_button_id: UiId,
    popup_point_curve_type_id: UiId,
    point_curve_type_button_ids: [UiId; (NUM_CURVETYPES - 1) as usize],
    popup_curve_type_id: UiId,
    popup_curve_type_selected_point: i32,
    curve_type_button_ids: [UiId; NUM_CURVETYPES as usize],
}

impl Default for EnvelopeEditor {
    fn default() -> Self {
        let u = UiId::new_unique;
        EnvelopeEditor {
            redo_button_id: u(),
            undo_button_id: u(),
            new_sound_envelope_button_id: u(),
            new_color_envelope_button_id: u(),
            new_position_envelope_button_id: u(),
            delete_button_id: u(),
            move_right_button_id: u(),
            move_left_button_id: u(),
            zoom_out_button_id: u(),
            reset_zoom_button_id: u(),
            zoom_in_button_id: u(),
            envelope_selector_id: u(),
            prev_envelope_button_id: u(),
            next_envelope_button_id: u(),
            channel_button_ids: [u(), u(), u(), u()],
            envelope_editor_id: u(),
            scale_operation_id: u(),
            name_input: LineInput::with_size(32),
            name_input_envelope: None,
            button_used: -1,
            operation: EnvelopeEditorOp::None,
            accurate_drag_values_x: Vec::new(),
            accurate_drag_values_y: Vec::new(),
            mouse_start: Vec2::new(0.0, 0.0),
            scale_factor: Vec2::new(1.0, 1.0),
            midpoint: Vec2::new(0.0, 0.0),
            initial_positions_x: Vec::new(),
            initial_positions_y: Vec::new(),
            popup_point_id: u(),
            popup_point: PopupEnvelopePointState {
                values: [0; 4],
                value_input: LineInputNumber::new(),
                time_input: LineInputNumber::new(),
                current_time: 0.0,
                current_value: 0.0,
                color_picker_button_id: u(),
                delete_button_id: u(),
            },
            popup_point_multi_id: u(),
            project_onto_button_id: u(),
            popup_point_curve_type_id: u(),
            point_curve_type_button_ids: [u(), u(), u(), u(), u()],
            popup_curve_type_id: u(),
            popup_curve_type_selected_point: 0,
            curve_type_button_ids: [u(), u(), u(), u(), u(), u()],
        }
    }
}

impl EnvelopeEditor {
    /// `OnReset`.
    pub fn on_reset(&mut self) {
        self.name_input_envelope = None;
        self.button_used = -1;
        self.operation = EnvelopeEditorOp::None;
        self.accurate_drag_values_x.clear();
        self.accurate_drag_values_y.clear();
        self.mouse_start = Vec2::new(0.0, 0.0);
        self.scale_factor = Vec2::new(1.0, 1.0);
        self.midpoint = Vec2::new(0.0, 0.0);
        self.initial_positions_x.clear();
        self.initial_positions_y.clear();
    }

    /// `IsPointOperationActive`.
    pub fn is_point_operation_active(&self) -> bool {
        matches!(
            self.operation,
            EnvelopeEditorOp::DragPoint
                | EnvelopeEditorOp::DragPointX
                | EnvelopeEditorOp::DragPointY
                | EnvelopeEditorOp::Scale
        )
    }
}

// ---------------------------------------------------------------------------
// references.{h,cpp}

/// `IEditorEnvelopeReference`.
#[derive(Clone)]
pub enum EnvelopeReference {
    /// `CLayerTilesEnvelopeReference`.
    Tiles(LayerRef),
    /// `CLayerQuadsEnvelopeReference`.
    Quads(LayerRef, Vec<i32>),
    /// `CLayerSoundEnvelopeReference`.
    Sounds(LayerRef, Vec<i32>),
}

impl EnvelopeReference {
    /// `SetEnvelope`.
    fn set_envelope(&self, envelope_type: EnvelopeType, envelope_index: i32) {
        match self {
            EnvelopeReference::Tiles(layer) => {
                if envelope_type == EnvelopeType::Color
                    && let LayerKind::Tiles(t) = &mut layer.borrow_mut().kind
                {
                    t.color_env = envelope_index;
                }
            }
            EnvelopeReference::Quads(layer, indices) => {
                if let LayerKind::Quads(q) = &mut layer.borrow_mut().kind {
                    for &quad_index in indices {
                        if quad_index >= 0 && (quad_index as usize) < q.quads.len() {
                            let quad = &mut q.quads[quad_index as usize];
                            if envelope_type == EnvelopeType::Color {
                                quad.color_env = envelope_index;
                            } else if envelope_type == EnvelopeType::Position {
                                quad.pos_env = envelope_index;
                            }
                        }
                    }
                }
            }
            EnvelopeReference::Sounds(layer, indices) => {
                if let LayerKind::Sounds(s) = &mut layer.borrow_mut().kind {
                    for &source_index in indices {
                        // C++ checks `<= size` here
                        if source_index >= 0
                            && let Some(source) = s.sources.get_mut(source_index as usize)
                        {
                            if envelope_type == EnvelopeType::Sound {
                                source.sound_env = envelope_index;
                            } else if envelope_type == EnvelopeType::Position {
                                source.pos_env = envelope_index;
                            }
                        }
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// CEditorMap envelope functions

impl EditorMap {
    /// `NewEnvelope`.
    pub fn new_envelope(&mut self, type_: EnvelopeType) -> EnvelopeRef {
        self.on_modify();
        let mut envelope = Envelope::new(type_);
        if type_ == EnvelopeType::Color {
            envelope.add_point(FixedTime::from_seconds(0.0), [f2fx(1.0); 4]);
            envelope.add_point(FixedTime::from_seconds(1.0), [f2fx(1.0); 4]);
        } else {
            envelope.add_point(FixedTime::from_seconds(0.0), [0; 4]);
            envelope.add_point(FixedTime::from_seconds(1.0), [0; 4]);
        }
        let envelope = envelope.into_ref();
        self.envelopes.push(envelope.clone());
        envelope
    }

    /// `InsertEnvelope`.
    pub fn insert_envelope(&mut self, index: i32, envelope: &EnvelopeRef) {
        if index < 0 || index > self.envelopes.len() as i32 {
            return;
        }
        self.envelopes.push(envelope.clone());
        self.selected_envelope = self.move_envelope(self.envelopes.len() as i32 - 1, index);
    }

    /// `UpdateEnvelopeReferences`.
    pub fn update_envelope_references(
        &mut self,
        index: i32,
        envelope: &EnvelopeRef,
        references: &[EnvelopeReference],
    ) {
        // update unrestored quad and soundsource references
        let type_ = envelope.borrow().type_();
        for reference in references {
            reference.set_envelope(type_, index);
        }
    }

    /// `DeleteEnvelope`.
    pub fn delete_envelope(&mut self, index: i32) -> Vec<EnvelopeReference> {
        if index < 0 || index >= self.envelopes.len() as i32 {
            return Vec::new();
        }

        self.on_modify();

        let references = self.visit_envelope_references(&mut |element_index| {
            if *element_index == index {
                *element_index = -1;
                true
            } else {
                if *element_index > index {
                    *element_index -= 1;
                }
                false
            }
        });

        self.envelopes.remove(index as usize);
        references
    }

    /// `MoveEnvelope`.
    pub fn move_envelope(&mut self, index_from: i32, index_to: i32) -> i32 {
        let n = self.envelopes.len() as i32;
        if index_from < 0 || index_from >= n {
            return index_from;
        }
        if index_to < 0 || index_to >= n {
            return index_from;
        }
        if index_from == index_to {
            return index_from;
        }

        self.on_modify();

        self.visit_envelope_references(&mut |element_index| {
            if *element_index == index_from {
                *element_index = index_to;
            } else if index_from < index_to
                && *element_index > index_from
                && *element_index <= index_to
            {
                *element_index -= 1;
            } else if index_to < index_from
                && *element_index < index_from
                && *element_index >= index_to
            {
                *element_index += 1;
            }
            false
        });

        let moved = self.envelopes.remove(index_from as usize);
        self.envelopes.insert(index_to as usize, moved);

        index_to
    }

    /// `VisitEnvelopeReferences`.
    fn visit_envelope_references(
        &mut self,
        visitor: &mut dyn FnMut(&mut i32) -> bool,
    ) -> Vec<EnvelopeReference> {
        let mut updated = Vec::new();
        for group in &self.groups {
            let layers = group.borrow().layers.clone();
            for layer in layers {
                let mut l = layer.borrow_mut();
                match &mut l.kind {
                    LayerKind::Quads(q) => {
                        let mut indices = Vec::new();
                        for (quad_id, quad) in q.quads.iter_mut().enumerate() {
                            if visitor(&mut quad.pos_env) {
                                indices.push(quad_id as i32);
                            }
                            if visitor(&mut quad.color_env) {
                                indices.push(quad_id as i32);
                            }
                        }
                        drop(l);
                        if !indices.is_empty() {
                            updated.push(EnvelopeReference::Quads(layer.clone(), indices));
                        }
                    }
                    LayerKind::Tiles(t) => {
                        if visitor(&mut t.color_env) {
                            drop(l);
                            updated.push(EnvelopeReference::Tiles(layer.clone()));
                        }
                    }
                    LayerKind::Sounds(s) => {
                        let mut indices = Vec::new();
                        for (source_id, source) in s.sources.iter_mut().enumerate() {
                            if visitor(&mut source.pos_env) {
                                indices.push(source_id as i32);
                            }
                            if visitor(&mut source.sound_env) {
                                indices.push(source_id as i32);
                            }
                        }
                        drop(l);
                        if !indices.is_empty() {
                            updated.push(EnvelopeReference::Sounds(layer.clone(), indices));
                        }
                    }
                }
            }
        }
        updated
    }

    /// `FindEnvPointIndex`.
    pub fn find_env_point_index(&self, index: i32, channel: i32) -> i32 {
        self.selected_envelope_points
            .iter()
            .position(|&p| p == (index, channel))
            .map_or(-1, |i| i as i32)
    }

    /// `SelectEnvPoint(Index)`.
    pub fn select_env_point_all(&mut self, index: i32) {
        self.selected_envelope_points.clear();
        for c in 0..4 {
            self.selected_envelope_points.push((index, c));
        }
    }

    /// `SelectEnvPoint(Index, Channel)`.
    pub fn select_env_point(&mut self, index: i32, channel: i32) {
        self.deselect_env_points();
        self.selected_envelope_points.push((index, channel));
    }

    /// `ToggleEnvPoint`.
    pub fn toggle_env_point(&mut self, index: i32, channel: i32) {
        if self.is_tangent_selected() {
            self.deselect_env_points();
        }

        let list_index = self.find_env_point_index(index, channel);
        if list_index >= 0 {
            self.selected_envelope_points.remove(list_index as usize);
        } else {
            self.selected_envelope_points.push((index, channel));
        }
    }

    /// `IsEnvPointSelected(Index, Channel)`.
    pub fn is_env_point_selected_channel(&self, index: i32, channel: i32) -> bool {
        self.find_env_point_index(index, channel) >= 0
    }

    /// `IsEnvPointSelected(Index)`.
    pub fn is_env_point_selected(&self, index: i32) -> bool {
        self.selected_envelope_points.iter().any(|p| p.0 == index)
    }

    /// `DeselectEnvPoints`.
    pub fn deselect_env_points(&mut self) {
        self.selected_envelope_points.clear();
        self.selected_tangent_in_point = (-1, -1);
        self.selected_tangent_out_point = (-1, -1);
    }

    /// `IsTangentSelected`.
    pub fn is_tangent_selected(&self) -> bool {
        self.is_tangent_in_selected() || self.is_tangent_out_selected()
    }

    /// `IsTangentOutPointSelected`.
    pub fn is_tangent_out_point_selected(&self, index: i32, channel: i32) -> bool {
        self.selected_tangent_out_point == (index, channel)
    }

    /// `IsTangentOutSelected`.
    pub fn is_tangent_out_selected(&self) -> bool {
        self.selected_tangent_out_point != (-1, -1)
    }

    /// `SelectTangentOutPoint`.
    pub fn select_tangent_out_point(&mut self, index: i32, channel: i32) {
        self.deselect_env_points();
        self.selected_tangent_out_point = (index, channel);
    }

    /// `IsTangentInPointSelected`.
    pub fn is_tangent_in_point_selected(&self, index: i32, channel: i32) -> bool {
        self.selected_tangent_in_point == (index, channel)
    }

    /// `IsTangentInSelected`.
    pub fn is_tangent_in_selected(&self) -> bool {
        self.selected_tangent_in_point != (-1, -1)
    }

    /// `SelectTangentInPoint`.
    pub fn select_tangent_in_point(&mut self, index: i32, channel: i32) {
        self.deselect_env_points();
        self.selected_tangent_in_point = (index, channel);
    }

    /// `SelectedEnvelopeTimeAndValue`.
    pub fn selected_envelope_time_and_value(&self) -> (FixedTime, i32) {
        if self.selected_envelope < 0 || self.selected_envelope >= self.envelopes.len() as i32 {
            return (FixedTime(0), 0);
        }

        let env = self.envelopes[self.selected_envelope as usize].borrow();
        if self.is_tangent_in_selected() {
            let (i, c) = self.selected_tangent_in_point;
            let p = &env.points[i as usize];
            (
                p.point.time + p.bezier.in_tangent_delta_x[c as usize],
                p.point.values[c as usize].wrapping_add(p.bezier.in_tangent_delta_y[c as usize]),
            )
        } else if self.is_tangent_out_selected() {
            let (i, c) = self.selected_tangent_out_point;
            let p = &env.points[i as usize];
            (
                p.point.time + p.bezier.out_tangent_delta_x[c as usize],
                p.point.values[c as usize].wrapping_add(p.bezier.out_tangent_delta_y[c as usize]),
            )
        } else {
            let (i, c) = self.selected_envelope_points[0];
            let p = &env.points[i as usize];
            (p.point.time, p.point.values[c as usize])
        }
    }
}

impl Editor {
    /// `CEditorMap::RemoveUnusedEnvelopes`.
    pub(crate) fn remove_unused_envelopes(&mut self) {
        self.begin_bulk(HistoryType::Envelope);
        let mut deleted_count = 0;
        let mut envelope_index = 0;
        while envelope_index < self.map().envelopes.len() {
            if self.map().is_envelope_used(envelope_index as i32) {
                envelope_index += 1;
            } else {
                // deleting removes the shared ptr from the map
                let envelope = self.map().envelopes[envelope_index].clone();
                let references = self.map_mut().delete_envelope(envelope_index as i32);
                self.record_action(
                    HistoryType::Envelope,
                    Box::new(ActionEnvelopeDelete::new(
                        envelope_index as i32,
                        references,
                        envelope,
                    )),
                );
                deleted_count += 1;
            }
        }
        let text = format!("Tool 'Remove unused envelopes': delete {deleted_count} envelopes");
        self.end_bulk(HistoryType::Envelope, Some(&text));
    }

    fn envelope_at(&self, index: i32) -> EnvelopeRef {
        self.map().envelopes[index as usize].clone()
    }

    // ---- CEnvelopeEditorOperationTracker -----------------------------------

    /// `CEnvelopeEditorOperationTracker::Begin`.
    fn env_op_tracker_begin(&mut self, operation: EnvelopeEditorOp) {
        if self.map().ed.env_op_tracker.tracked_op == operation {
            return;
        }

        if self.map().ed.env_op_tracker.tracked_op != EnvelopeEditorOp::None {
            self.env_op_tracker_stop(true);
        }

        self.map_mut().ed.env_op_tracker.tracked_op = operation;

        if matches!(
            operation,
            EnvelopeEditorOp::DragPoint
                | EnvelopeEditorOp::DragPointX
                | EnvelopeEditorOp::DragPointY
                | EnvelopeEditorOp::Scale
        ) {
            self.env_op_tracker_handle_point_drag_start();
        }
    }

    /// `CEnvelopeEditorOperationTracker::Stop`.
    fn env_op_tracker_stop(&mut self, switch: bool) {
        let op = self.map().ed.env_op_tracker.tracked_op;
        if op == EnvelopeEditorOp::None {
            return;
        }

        if matches!(
            op,
            EnvelopeEditorOp::DragPoint
                | EnvelopeEditorOp::DragPointX
                | EnvelopeEditorOp::DragPointY
                | EnvelopeEditorOp::Scale
        ) {
            self.env_op_tracker_handle_point_drag_end(switch);
        }

        self.map_mut().ed.env_op_tracker.tracked_op = EnvelopeEditorOp::None;
    }

    /// `CEnvelopeEditorOperationTracker::HandlePointDragStart`.
    fn env_op_tracker_handle_point_drag_start(&mut self) {
        // Figure out which points are selected and which channels
        // Save their X and Y position (time and value)
        let envelope = self.envelope_at(self.map().selected_envelope);
        let env = envelope.borrow();
        let selected = self.map().selected_envelope_points.clone();
        let tracker = &mut self.map_mut().ed.env_op_tracker;
        for (point_index, channel) in selected {
            let point = &env.points[point_index as usize];
            let data = tracker.saved_values.entry(point_index).or_default();
            data.values
                .insert(channel, point.point.values[channel as usize]);
            if data.used {
                continue;
            }
            data.time = point.point.time;
            data.used = true;
        }
    }

    /// `CEnvelopeEditorOperationTracker::HandlePointDragEnd`.
    fn env_op_tracker_handle_point_drag_end(&mut self, switch: bool) {
        if switch && self.map().ed.env_op_tracker.tracked_op != EnvelopeEditorOp::Scale {
            return;
        }

        let envelope_index = self.map().selected_envelope;
        let envelope = self.envelope_at(envelope_index);
        let saved = std::mem::take(&mut self.map_mut().ed.env_op_tracker.saved_values);
        let mut actions: Vec<ActionBox> = Vec::new();
        {
            let env = envelope.borrow();
            for (&point_index, data) in &saved {
                let point = &env.points[point_index as usize];

                if data.time != point.point.time {
                    // Save time
                    actions.push(Box::new(ActionEnvelopeEditPointTime::new(
                        envelope_index,
                        point_index,
                        data.time,
                        point.point.time,
                    )));
                }

                for (&channel, &value) in &data.values {
                    if value != point.point.values[channel as usize] {
                        // Save value
                        actions.push(Box::new(ActionEnvelopeEditPoint::new(
                            envelope_index,
                            point_index,
                            channel,
                            EnvelopeEditPointType::Value,
                            value,
                            point.point.values[channel as usize],
                        )));
                    }
                }
            }
        }

        if !actions.is_empty() {
            self.record_action(
                HistoryType::Envelope,
                Box::new(ActionBulk::new(actions, Some("Envelope point drag"), false)),
            );
        }
    }
}

// ---------------------------------------------------------------------------
// editor_actions.cpp: envelope actions

/// `CEditorActionEnvelopeAdd`.
pub struct ActionEnvelopeAdd {
    envelope_type: EnvelopeType,
    previous_selected_envelope: i32,
    display_text: String,
}

impl ActionEnvelopeAdd {
    pub fn new(map: &EditorMap, envelope_type: EnvelopeType) -> Self {
        let name = match envelope_type {
            EnvelopeType::Color => "color",
            EnvelopeType::Position => "position",
            EnvelopeType::Sound => "sound",
        };
        ActionEnvelopeAdd {
            envelope_type,
            previous_selected_envelope: map.selected_envelope,
            display_text: display(format!("Add new {name} envelope")),
        }
    }
}

impl EditorAction for ActionEnvelopeAdd {
    fn undo(&mut self, ed: &mut Editor) {
        // Undo is removing the envelope, which was added at the back of the list
        let m = ed.map_mut();
        m.envelopes.pop();
        m.on_modify();
        m.selected_envelope = self.previous_selected_envelope;
    }
    fn redo(&mut self, ed: &mut Editor) {
        // Redo is adding a new envelope at the back of the list
        let m = ed.map_mut();
        m.new_envelope(self.envelope_type);
        m.selected_envelope = m.envelopes.len() as i32 - 1;
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `CEditorActionEnvelopeDelete`.
pub struct ActionEnvelopeDelete {
    envelope_index: i32,
    envelope: EnvelopeRef,
    object_references: Vec<EnvelopeReference>,
    display_text: String,
}

impl ActionEnvelopeDelete {
    pub fn new(
        envelope_index: i32,
        object_references: Vec<EnvelopeReference>,
        envelope: EnvelopeRef,
    ) -> Self {
        ActionEnvelopeDelete {
            envelope_index,
            envelope,
            object_references,
            display_text: display(format!("Delete envelope {envelope_index}")),
        }
    }
}

impl EditorAction for ActionEnvelopeDelete {
    fn undo(&mut self, ed: &mut Editor) {
        // Undo is adding back the envelope
        let m = ed.map_mut();
        m.insert_envelope(self.envelope_index, &self.envelope);
        m.update_envelope_references(self.envelope_index, &self.envelope, &self.object_references);
    }
    fn redo(&mut self, ed: &mut Editor) {
        // Redo is erasing the same envelope index
        ed.map_mut().delete_envelope(self.envelope_index);
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `CEditorActionEnvelopeEdit::EEditType`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EnvelopeEditType {
    Sync,
    Order,
}

/// `CEditorActionEnvelopeEdit`.
pub struct ActionEnvelopeEdit {
    envelope_index: i32,
    edit_type: EnvelopeEditType,
    previous: i32,
    current: i32,
    display_text: String,
}

impl ActionEnvelopeEdit {
    pub fn new(
        envelope_index: i32,
        edit_type: EnvelopeEditType,
        previous: i32,
        current: i32,
    ) -> Self {
        let name = match edit_type {
            EnvelopeEditType::Sync => "sync",
            EnvelopeEditType::Order => "order",
        };
        ActionEnvelopeEdit {
            envelope_index,
            edit_type,
            previous,
            current,
            display_text: display(format!("Edit envelope {envelope_index} {name}")),
        }
    }
}

impl EditorAction for ActionEnvelopeEdit {
    fn undo(&mut self, ed: &mut Editor) {
        let m = ed.map_mut();
        match self.edit_type {
            EnvelopeEditType::Order => {
                m.move_envelope(self.current, self.previous);
            }
            EnvelopeEditType::Sync => {
                m.envelopes[self.envelope_index as usize]
                    .borrow_mut()
                    .synchronized = self.previous != 0;
            }
        }
        m.on_modify();
        m.selected_envelope = self.envelope_index;
    }
    fn redo(&mut self, ed: &mut Editor) {
        let m = ed.map_mut();
        match self.edit_type {
            EnvelopeEditType::Order => {
                m.move_envelope(self.previous, self.current);
            }
            EnvelopeEditType::Sync => {
                m.envelopes[self.envelope_index as usize]
                    .borrow_mut()
                    .synchronized = self.current != 0;
            }
        }
        m.on_modify();
        m.selected_envelope = self.envelope_index;
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `CEditorActionEnvelopeEditPointTime`.
pub struct ActionEnvelopeEditPointTime {
    envelope_index: i32,
    point_index: i32,
    previous: FixedTime,
    current: FixedTime,
    display_text: String,
}

impl ActionEnvelopeEditPointTime {
    pub fn new(
        envelope_index: i32,
        point_index: i32,
        previous: FixedTime,
        current: FixedTime,
    ) -> Self {
        ActionEnvelopeEditPointTime {
            envelope_index,
            point_index,
            previous,
            current,
            display_text: display(format!(
                "Edit time of point {point_index} of env {envelope_index}"
            )),
        }
    }

    fn apply(&self, ed: &mut Editor, value: FixedTime) {
        let m = ed.map_mut();
        m.envelopes[self.envelope_index as usize]
            .borrow_mut()
            .points[self.point_index as usize]
            .point
            .time = value;
        m.on_modify();
    }
}

impl EditorAction for ActionEnvelopeEditPointTime {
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

/// `CEditorActionEnvelopeEditPoint::EEditType`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EnvelopeEditPointType {
    Value,
    CurveType,
}

/// `CEditorActionEnvelopeEditPoint`.
pub struct ActionEnvelopeEditPoint {
    envelope_index: i32,
    point_index: i32,
    channel: i32,
    edit_type: EnvelopeEditPointType,
    previous: i32,
    current: i32,
    display_text: String,
}

impl ActionEnvelopeEditPoint {
    pub fn new(
        envelope_index: i32,
        point_index: i32,
        channel: i32,
        edit_type: EnvelopeEditPointType,
        previous: i32,
        current: i32,
    ) -> Self {
        let name = match edit_type {
            EnvelopeEditPointType::Value => "value",
            EnvelopeEditPointType::CurveType => "curve type",
        };
        ActionEnvelopeEditPoint {
            envelope_index,
            point_index,
            channel,
            edit_type,
            previous,
            current,
            display_text: display(format!(
                "Edit {name} of point {point_index} (channel {channel}) of env {envelope_index}"
            )),
        }
    }

    fn apply(&self, ed: &mut Editor, value: i32) {
        let envelope = ed.map().envelopes[self.envelope_index as usize].clone();
        {
            let mut env = envelope.borrow_mut();
            let channels = env.get_channels();
            let point = &mut env.points[self.point_index as usize];
            if self.edit_type == EnvelopeEditPointType::Value {
                point.point.values[self.channel as usize] = value;

                if channels == 4 {
                    let color = color_of(point.point.color_value());
                    let mut ctx = ed.color_picker_popup_context.borrow_mut();
                    ctx.rgba_color = color;
                    ctx.hsla_color_value = renet_ui::color::rgb_to_hsl(color);
                    ctx.hsva_color = renet_ui::color::hsl_to_hsv(ctx.hsla_color_value);
                }
            } else {
                point.point.curvetype = value;
            }
        }
        ed.map().on_modify();
    }
}

impl EditorAction for ActionEnvelopeEditPoint {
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

/// `CEditorActionEditEnvelopePointValue::EType`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EnvelopePointValueType {
    Point,
    TangentIn,
    TangentOut,
}

/// `CEditorActionEditEnvelopePointValue` (and
/// `CEditorActionResetEnvelopePointTangent`).
pub struct ActionEditEnvelopePointValue {
    envelope_index: i32,
    point_index: i32,
    channel: i32,
    type_: EnvelopePointValueType,
    old_time: FixedTime,
    old_value: i32,
    new_time: FixedTime,
    new_value: i32,
    display_text: String,
}

impl ActionEditEnvelopePointValue {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        envelope_index: i32,
        point_index: i32,
        channel: i32,
        type_: EnvelopePointValueType,
        old_time: FixedTime,
        old_value: i32,
        new_time: FixedTime,
        new_value: i32,
    ) -> Self {
        let t = match type_ {
            EnvelopePointValueType::TangentIn => "tangent in",
            EnvelopePointValueType::TangentOut => "tangent out",
            EnvelopePointValueType::Point => "",
        };
        ActionEditEnvelopePointValue {
            envelope_index,
            point_index,
            channel,
            type_,
            old_time,
            old_value,
            new_time,
            new_value,
            display_text: display(format!(
                "Edit point {point_index}{t} value (envelope {envelope_index}, channel {channel})"
            )),
        }
    }

    /// `CEditorActionResetEnvelopePointTangent`.
    pub fn reset_tangent(
        envelope_index: i32,
        point_index: i32,
        channel: i32,
        in_: bool,
        old_time: FixedTime,
        old_value: i32,
    ) -> Self {
        let mut a = Self::new(
            envelope_index,
            point_index,
            channel,
            if in_ {
                EnvelopePointValueType::TangentIn
            } else {
                EnvelopePointValueType::TangentOut
            },
            old_time,
            old_value,
            FixedTime(0),
            0,
        );
        a.display_text = display(format!(
            "Reset point {point_index} of env {envelope_index} tangent {}",
            if in_ { "in" } else { "out" }
        ));
        a
    }

    fn apply(&self, ed: &mut Editor, undo: bool) {
        let mut current_value = fx2f(if undo { self.old_value } else { self.new_value });
        let current_time = if undo { self.old_time } else { self.new_time };

        let envelope = ed.map().envelopes[self.envelope_index as usize].clone();
        {
            let mut env = envelope.borrow_mut();
            let channels = env.get_channels();
            let pi = self.point_index as usize;
            let c = self.channel as usize;
            match self.type_ {
                EnvelopePointValueType::TangentIn => {
                    let p = &mut env.points[pi];
                    p.bezier.in_tangent_delta_x[c] =
                        (current_time - p.point.time).min(FixedTime(0));
                    p.bezier.in_tangent_delta_y[c] =
                        f2fx(current_value).wrapping_sub(p.point.values[c]);
                }
                EnvelopePointValueType::TangentOut => {
                    let p = &mut env.points[pi];
                    p.bezier.out_tangent_delta_x[c] =
                        (current_time - p.point.time).max(FixedTime(0));
                    p.bezier.out_tangent_delta_y[c] =
                        f2fx(current_value).wrapping_sub(p.point.values[c]);
                }
                EnvelopePointValueType::Point => {
                    if channels == 1 || channels == 4 {
                        current_value = current_value.clamp(0.0, 1.0);
                    }
                    env.points[pi].point.values[c] = f2fx(current_value);

                    if self.point_index != 0 {
                        env.points[pi].point.time = current_time;

                        if env.points[pi].point.time < env.points[pi - 1].point.time {
                            env.points[pi].point.time =
                                env.points[pi - 1].point.time + FixedTime(1);
                        }
                        if pi + 1 != env.points.len()
                            && env.points[pi].point.time > env.points[pi + 1].point.time
                        {
                            env.points[pi].point.time =
                                env.points[pi + 1].point.time - FixedTime(1);
                        }
                    } else {
                        env.points[pi].point.time = FixedTime(0);
                    }
                }
            }
        }

        let m = ed.map_mut();
        m.on_modify();
        m.update_env_point_info = true;
    }
}

impl EditorAction for ActionEditEnvelopePointValue {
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

/// `CEditorActionAddEnvelopePoint`.
pub struct ActionAddEnvelopePoint {
    envelope_index: i32,
    time: FixedTime,
    channels: ColorRgba,
    display_text: String,
}

impl ActionAddEnvelopePoint {
    pub fn new(envelope_index: i32, time: FixedTime, channels: ColorRgba) -> Self {
        ActionAddEnvelopePoint {
            envelope_index,
            time,
            channels,
            display_text: display(format!(
                "Add new point in envelope {envelope_index} at time {:.6}",
                time.as_seconds()
            )),
        }
    }
}

impl EditorAction for ActionAddEnvelopePoint {
    fn undo(&mut self, ed: &mut Editor) {
        // Delete added point
        let envelope = ed.map().envelopes[self.envelope_index as usize].clone();
        {
            let mut env = envelope.borrow_mut();
            if let Some(i) = env.points.iter().position(|p| p.point.time == self.time) {
                env.points.remove(i);
            }
        }
        ed.map().on_modify();
    }
    fn redo(&mut self, ed: &mut Editor) {
        let envelope = ed.map().envelopes[self.envelope_index as usize].clone();
        let c = self.channels;
        envelope
            .borrow_mut()
            .add_point(self.time, [f2fx(c.r), f2fx(c.g), f2fx(c.b), f2fx(c.a)]);
        ed.map().on_modify();
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

/// `CEditorActionDeleteEnvelopePoint`.
pub struct ActionDeleteEnvelopePoint {
    envelope_index: i32,
    point_index: i32,
    point: EnvPointRuntime,
    display_text: String,
}

impl ActionDeleteEnvelopePoint {
    pub fn new(map: &EditorMap, envelope_index: i32, point_index: i32) -> Self {
        let point = map.envelopes[envelope_index as usize].borrow().points[point_index as usize];
        ActionDeleteEnvelopePoint {
            envelope_index,
            point_index,
            point,
            display_text: display(format!(
                "Delete point {point_index} of envelope {envelope_index}"
            )),
        }
    }
}

impl EditorAction for ActionDeleteEnvelopePoint {
    fn undo(&mut self, ed: &mut Editor) {
        let envelope = ed.map().envelopes[self.envelope_index as usize].clone();
        envelope
            .borrow_mut()
            .points
            .insert(self.point_index as usize, self.point);
        ed.map().on_modify();
    }
    fn redo(&mut self, ed: &mut Editor) {
        let envelope = ed.map().envelopes[self.envelope_index as usize].clone();
        envelope
            .borrow_mut()
            .points
            .remove(self.point_index as usize);

        let m = ed.map_mut();
        if let Some(i) = m
            .selected_envelope_points
            .iter()
            .position(|p| p.0 == self.point_index)
        {
            m.selected_envelope_points.remove(i);
        }
        m.on_modify();
    }
    fn display_text(&self) -> &str {
        &self.display_text
    }
}

// ---------------------------------------------------------------------------
// CEnvelopeEditor

/// `std::max(a, b)` on floats.
fn cpp_max(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}

/// `std::min(a, b)` on floats.
fn cpp_min(a: f32, b: f32) -> f32 {
    if b < a { b } else { a }
}

/// `std::clamp(v, lo, hi)` on floats.
fn cpp_clamp(v: f32, lo: f32, hi: f32) -> f32 {
    crate::smooth_value::std_clamp(v, lo, hi)
}

const ENV_COLORS: [ColorRgba; 4] = [
    ColorRgba::new(1.0, 0.2, 0.2, 1.0),
    ColorRgba::new(0.2, 1.0, 0.2, 1.0),
    ColorRgba::new(0.2, 0.2, 1.0, 1.0),
    ColorRgba::new(1.0, 1.0, 0.2, 1.0),
];

fn timebar_id() -> UiId {
    // `&Map()->m_EnvelopeEvaluator.m_AnimateTime`
    sid("CMapEnvelopeEvaluator::m_AnimateTime")
}

fn point_id(env: &Envelope, i: usize, c: usize) -> UiId {
    UiId::of(&env.points[i].point.values[c])
}

fn tangent_in_id(env: &Envelope, i: usize, c: usize) -> UiId {
    UiId::of(&env.points[i].bezier.in_tangent_delta_x[c])
}

fn tangent_out_id(env: &Envelope, i: usize, c: usize) -> UiId {
    UiId::of(&env.points[i].bezier.out_tangent_delta_x[c])
}

impl Editor {
    fn env_state(&self) -> &EnvelopeEditorState {
        &self.map().ed.envelope_editor
    }

    fn env_state_mut(&mut self) -> &mut EnvelopeEditorState {
        &mut self.map_mut().ed.envelope_editor
    }

    /// `CEnvelopeEditor::Render`.
    pub(crate) fn render_envelope_editor(&mut self, ui: &mut UiCtx<'_>, view: UiRect) {
        let mut view = view;
        {
            let m = self.map_mut();
            m.selected_envelope = if m.envelopes.is_empty() {
                -1
            } else {
                m.selected_envelope.clamp(0, m.envelopes.len() as i32 - 1)
            };
        }
        let mut envelope: Option<EnvelopeRef> = if self.map().envelopes.is_empty() {
            None
        } else {
            Some(self.envelope_at(self.map().selected_envelope))
        };

        let (mut drag_bar, _) = view.h_split_top(30.0);
        drag_bar.y -= 2.0;
        drag_bar.w += 2.0;
        drag_bar.h += 4.0;
        let mut split = self.extra_editor_splits[ExtraEditor::Envelopes as usize];
        self.do_editor_drag_bar(ui, view, &drag_bar, DragSide::Top, &mut split, 100.0, 400.0);
        self.extra_editor_splits[ExtraEditor::Envelopes as usize] = split;
        let (tool_bar, rest) = view.h_split_top(15.0);
        view = rest;
        let (curve_bar, rest) = view.h_split_top(15.0);
        view = rest;
        let mut tool_bar = tool_bar.margin(2.0);
        let curve_bar = curve_bar.margin(2.0);

        let mut current_envelope_switched = false;
        let now = self.global_time();
        let smooth = self.config().ed_smooth_zoom_time;

        // do the toolbar
        {
            let mut button;

            // redo button
            (tool_bar, button) = tool_bar.v_split_right(25.0);
            let can_redo = self.map().history.envelope.can_redo();
            if self.do_button_font_icon(
                ui,
                self.envelope_editor.redo_button_id,
                renet_ui::font_icon::REDO,
                if can_redo { 0 } else { -1 },
                &button,
                BUTTONFLAG_LEFT,
                Some("[Ctrl+Y] Redo the last action."),
                Corners::R,
                11.0,
            ) == 1
            {
                self.history_redo(HistoryType::Envelope);
            }

            // undo button
            (tool_bar, button) = tool_bar.v_split_right(25.0);
            (tool_bar, _) = tool_bar.v_split_right(10.0);
            let can_undo = self.map().history.envelope.can_undo();
            if self.do_button_font_icon(
                ui,
                self.envelope_editor.undo_button_id,
                renet_ui::font_icon::UNDO,
                if can_undo { 0 } else { -1 },
                &button,
                BUTTONFLAG_LEFT,
                Some("[Ctrl+Z] Undo the last action."),
                Corners::L,
                11.0,
            ) == 1
            {
                self.history_undo(HistoryType::Envelope);
            }

            let new_buttons = [
                (
                    self.envelope_editor.new_sound_envelope_button_id,
                    "Sound+",
                    "Create a new sound envelope.",
                    EnvelopeType::Sound,
                ),
                (
                    self.envelope_editor.new_color_envelope_button_id,
                    "Color+",
                    "Create a new color envelope.",
                    EnvelopeType::Color,
                ),
                (
                    self.envelope_editor.new_position_envelope_button_id,
                    "Pos.+",
                    "Create a new position envelope.",
                    EnvelopeType::Position,
                ),
            ];
            for (n, (id, text, tooltip, type_)) in new_buttons.into_iter().enumerate() {
                if n > 0 {
                    (tool_bar, _) = tool_bar.v_split_right(5.0);
                }
                (tool_bar, button) = tool_bar.v_split_right(50.0);
                if self.do_button_editor(ui, id, text, 0, &button, BUTTONFLAG_LEFT, Some(tooltip))
                    != 0
                {
                    let action = ActionEnvelopeAdd::new(self.map(), type_);
                    self.execute_action(HistoryType::Envelope, Box::new(action), None);
                    envelope = Some(self.envelope_at(self.map().selected_envelope));
                    current_envelope_switched = true;
                }
            }

            if self.map().selected_envelope >= 0 {
                // Delete button
                (tool_bar, _) = tool_bar.v_split_right(10.0);
                (tool_bar, button) = tool_bar.v_split_right(25.0);
                if self.do_button_editor(
                    ui,
                    self.envelope_editor.delete_button_id,
                    "✗",
                    0,
                    &button,
                    BUTTONFLAG_LEFT,
                    Some("Delete this envelope."),
                ) != 0
                {
                    let selected = self.map().selected_envelope;
                    let references = self.map_mut().delete_envelope(selected);
                    self.record_action(
                        HistoryType::Envelope,
                        Box::new(ActionEnvelopeDelete::new(
                            selected,
                            references,
                            envelope.clone().unwrap(),
                        )),
                    );

                    let m = self.map_mut();
                    m.selected_envelope = if m.envelopes.is_empty() {
                        -1
                    } else {
                        m.selected_envelope.clamp(0, m.envelopes.len() as i32 - 1)
                    };
                    envelope = if m.envelopes.is_empty() {
                        None
                    } else {
                        Some(m.envelopes[m.selected_envelope as usize].clone())
                    };
                    m.on_modify();
                }
            }

            // check again, because the last envelope might has been deleted
            if self.map().selected_envelope >= 0 {
                // Move right button
                (tool_bar, _) = tool_bar.v_split_right(5.0);
                (tool_bar, button) = tool_bar.v_split_right(25.0);
                let at_end = self.map().selected_envelope >= self.map().envelopes.len() as i32 - 1;
                if self.do_button_ex_default(
                    ui,
                    self.envelope_editor.move_right_button_id,
                    "→",
                    if at_end { -1 } else { 0 },
                    &button,
                    BUTTONFLAG_LEFT,
                    Some("Move this envelope to the right."),
                    Corners::R,
                ) != 0
                {
                    let move_from = self.map().selected_envelope;
                    self.move_selected_envelope(move_from, move_from + 1, &mut envelope);
                }

                // Move left button
                (tool_bar, button) = tool_bar.v_split_right(25.0);
                let at_start = self.map().selected_envelope <= 0;
                if self.do_button_ex_default(
                    ui,
                    self.envelope_editor.move_left_button_id,
                    "←",
                    if at_start { -1 } else { 0 },
                    &button,
                    BUTTONFLAG_LEFT,
                    Some("Move this envelope to the left."),
                    Corners::L,
                ) != 0
                {
                    let move_from = self.map().selected_envelope;
                    self.move_selected_envelope(move_from, move_from - 1, &mut envelope);
                }

                if let Some(env) = envelope.clone() {
                    (tool_bar, _) = tool_bar.v_split_right(5.0);
                    (tool_bar, button) = tool_bar.v_split_right(20.0);
                    if self.do_button_font_icon(
                        ui,
                        self.envelope_editor.zoom_out_button_id,
                        renet_ui::font_icon::MINUS,
                        0,
                        &button,
                        BUTTONFLAG_LEFT,
                        Some("[NumPad-] Zoom out horizontally, hold shift to zoom vertically."),
                        Corners::R,
                        9.0,
                    ) != 0
                    {
                        if ui.input.shift_is_pressed() {
                            self.env_state_mut().zoom_y.scale_value(1.1, now, smooth);
                        } else {
                            self.env_state_mut().zoom_x.scale_value(1.1, now, smooth);
                        }
                    }

                    (tool_bar, button) = tool_bar.v_split_right(20.0);
                    if self.do_button_font_icon(
                        ui,
                        self.envelope_editor.reset_zoom_button_id,
                        renet_ui::font_icon::MAGNIFYING_GLASS,
                        0,
                        &button,
                        BUTTONFLAG_LEFT,
                        Some("[NumPad*] Reset zoom to default value."),
                        Corners::NONE,
                        9.0,
                    ) != 0
                    {
                        let active = self.env_state().active_channels;
                        self.reset_zoom_envelope(&env, active);
                    }

                    (tool_bar, button) = tool_bar.v_split_right(20.0);
                    if self.do_button_font_icon(
                        ui,
                        self.envelope_editor.zoom_in_button_id,
                        renet_ui::font_icon::PLUS,
                        0,
                        &button,
                        BUTTONFLAG_LEFT,
                        Some("[NumPad+] Zoom in horizontally, hold shift to zoom vertically."),
                        Corners::L,
                        9.0,
                    ) != 0
                    {
                        if ui.input.shift_is_pressed() {
                            self.env_state_mut()
                                .zoom_y
                                .scale_value(1.0 / 1.1, now, smooth);
                        } else {
                            self.env_state_mut()
                                .zoom_x
                                .scale_value(1.0 / 1.1, now, smooth);
                        }
                    }
                }

                // Margin on the right side
                (tool_bar, _) = tool_bar.v_split_right(7.0);
            }

            let shifter;
            (shifter, tool_bar) = tool_bar.v_split_left(60.0);
            let (shifter, inc) = shifter.v_split_right(15.0);
            let (dec, shifter) = shifter.v_split_left(15.0);
            let label = format!(
                "{}/{}",
                self.map().selected_envelope + 1,
                self.map().envelopes.len()
            );

            let mut env_color = ColorRgba::new(1.0, 1.0, 1.0, 0.5);
            if !self.map().envelopes.is_empty() {
                env_color = if self.map().is_envelope_used(self.map().selected_envelope) {
                    ColorRgba::new(1.0, 0.7, 0.7, 0.5)
                } else {
                    ColorRgba::new(0.7, 1.0, 0.7, 0.5)
                };
            }

            let new_value = self
                .ui_do_value_selector(
                    ui,
                    self.envelope_editor.envelope_selector_id,
                    &shifter,
                    &label,
                    self.map().selected_envelope + 1,
                    1,
                    self.map().envelopes.len() as i32,
                    1,
                    1.0,
                    Some("Select the envelope."),
                    false,
                    false,
                    Corners::NONE,
                    Some(env_color),
                    false,
                )
                .value;
            if new_value - 1 != self.map().selected_envelope {
                self.map_mut().selected_envelope = new_value - 1;
                current_envelope_switched = true;
            }

            if self.do_button_font_icon(
                ui,
                self.envelope_editor.prev_envelope_button_id,
                renet_ui::font_icon::MINUS,
                0,
                &dec,
                BUTTONFLAG_LEFT,
                Some("Select previous envelope."),
                Corners::L,
                7.0,
            ) != 0
            {
                let m = self.map_mut();
                m.selected_envelope -= 1;
                if m.selected_envelope < 0 {
                    m.selected_envelope = m.envelopes.len() as i32 - 1;
                }
                current_envelope_switched = true;
            }

            if self.do_button_font_icon(
                ui,
                self.envelope_editor.next_envelope_button_id,
                renet_ui::font_icon::PLUS,
                0,
                &inc,
                BUTTONFLAG_LEFT,
                Some("Select next envelope."),
                Corners::R,
                7.0,
            ) != 0
            {
                let m = self.map_mut();
                m.selected_envelope += 1;
                if m.selected_envelope >= m.envelopes.len() as i32 {
                    m.selected_envelope = 0;
                }
                current_envelope_switched = true;
            }

            if let Some(env) = envelope.clone() {
                (_, tool_bar) = tool_bar.v_split_left(15.0);
                (button, tool_bar) = tool_bar.v_split_left(40.0);
                ui.label(&button, "Name:", 10.0, TEXTALIGN_MR);

                (_, tool_bar) = tool_bar.v_split_left(3.0);
                let w = if tool_bar.w > tool_bar.h * 40.0 {
                    80.0
                } else {
                    60.0
                };
                (button, tool_bar) = tool_bar.v_split_left(w);

                self.bind_envelope_name_input(&env);
                let input = self.envelope_editor.name_input.clone();
                if self.do_edit_box(
                    ui,
                    &input,
                    &button,
                    10.0,
                    Corners::ALL,
                    Some("The name of the selected envelope."),
                    &[],
                ) {
                    env.borrow_mut().name = input.string().to_string();
                    self.map().on_modify();
                }
            }
        }

        let show_color_bar = envelope
            .as_ref()
            .is_some_and(|e| e.borrow().get_channels() == 4);
        let mut color_bar = UiRect::default();
        if show_color_bar {
            (color_bar, view) = view.h_split_top(20.0);
            color_bar = color_bar.h_margin(2.0);
        }

        Self::render_background(ui, view, self.checker_texture, 32.0, 0.1);

        let Some(env) = envelope else {
            return;
        };

        if self.env_state().reset_zoom {
            self.env_state_mut().reset_zoom = false;
            let active = self.env_state().active_channels;
            self.reset_zoom_envelope(&env, active);
        }

        let channels = env.borrow().get_channels();

        {
            let (_, rest) = tool_bar.v_split_left(15.0);
            tool_bar = rest;

            const CHANNEL_DESCRIPTIONS: [[&str; 4]; 4] = [
                ["Volume of the envelope.", "", "", ""],
                ["", "", "", ""],
                [
                    "X-axis of the envelope.",
                    "Y-axis of the envelope.",
                    "Rotation of the envelope.",
                    "",
                ],
                [
                    "Red value of the envelope.",
                    "Green value of the envelope.",
                    "Blue value of the envelope.",
                    "Alpha value of the envelope.",
                ],
            ];

            let mut bit = 1;
            for i in 0..4 {
                let button;
                (button, tool_bar) = tool_bar.v_split_left(15.0);
                if i < channels {
                    let corners = if channels == 1 {
                        Corners::ALL
                    } else if i == 0 {
                        Corners::L
                    } else if i == channels - 1 {
                        Corners::R
                    } else {
                        Corners::NONE
                    };

                    let active = self.env_state().active_channels;
                    if self.do_button_env(
                        ui,
                        self.envelope_editor.channel_button_ids[i as usize],
                        CHANNEL_NAMES[(channels - 1) as usize][i as usize],
                        active & bit,
                        &button,
                        Some(CHANNEL_DESCRIPTIONS[(channels - 1) as usize][i as usize]),
                        ENV_COLORS[i as usize],
                        corners,
                    ) != 0
                    {
                        self.env_state_mut().active_channels ^= bit;
                    }
                }
                bit <<= 1;
            }
        }

        let editor_id = self.envelope_editor.envelope_editor_id;
        let should_pan = self.envelope_editor.operation == EnvelopeEditorOp::None
            && (ui.mouse_button(2) || (ui.mouse_button(0) && ui.input.modifier_is_pressed()));
        if self.container_panned == Some(editor_id) {
            if !should_pan {
                self.container_panned = None;
            } else {
                let screen = ui.screen();
                let dx = ui.mouse_delta_x() / ui.gfx.screen_width() as f32 * screen.w / view.w;
                let dy = ui.mouse_delta_y() / ui.gfx.screen_height() as f32 * screen.h / view.h;
                let s = self.env_state_mut();
                s.offset.x += dx;
                s.offset.y -= dy;
            }
        }

        if ui.mouse_inside(&view) && self.dialog == DIALOG_NONE {
            ui.set_hot_item(Some(editor_id));

            if should_pan && self.container_panned.is_none() {
                self.container_panned = Some(editor_id);
            }

            let no_input = LineInput::active_input().is_none();
            if ui.input.key_press(KEY_KP_MULTIPLY) && no_input {
                let active = self.env_state().active_channels;
                self.reset_zoom_envelope(&env, active);
            }
            let shift = ui.input.shift_is_pressed();
            let minus = ui.input.key_press(KEY_KP_MINUS) && no_input;
            let plus = ui.input.key_press(KEY_KP_PLUS) && no_input;
            let wheel_down = ui.input.key_press(KEY_MOUSE_WHEEL_DOWN);
            let wheel_up = ui.input.key_press(KEY_MOUSE_WHEEL_UP);
            let s = self.env_state_mut();
            let zoom = if shift { &mut s.zoom_y } else { &mut s.zoom_x };
            if minus {
                zoom.scale_value(1.1, now, smooth);
            }
            if plus {
                zoom.scale_value(1.0 / 1.1, now, smooth);
            }
            if wheel_down {
                zoom.scale_value(1.1, now, smooth);
            }
            if wheel_up {
                zoom.scale_value(1.0 / 1.1, now, smooth);
            }
        }

        if ui.hot_item() == Some(editor_id) {
            // do stuff
            if ui.mouse_button(0) {
                self.envelope_editor.button_used = 0;
                if self.envelope_editor.operation != EnvelopeEditorOp::BoxSelect
                    && !ui.input.modifier_is_pressed()
                {
                    self.envelope_editor.operation = EnvelopeEditorOp::BoxSelect;
                    self.envelope_editor.mouse_start = ui.mouse_pos();
                }
            } else if self.envelope_editor.button_used == 0 {
                if ui.do_double_click_logic(editor_id) && !ui.input.modifier_is_pressed() {
                    // add point
                    let time = self.screen_to_envelope_x(&view, ui.mouse_x());
                    let mut ch = ColorRgba::new(0.0, 0.0, 0.0, 0.0);
                    {
                        let e = env.borrow();
                        e.eval(cpp_clamp(time, 0.0, e.end_time()), &mut ch, 4);
                    }

                    let fixed_time = FixedTime::from_seconds(time);
                    let time_found = env
                        .borrow()
                        .points
                        .iter()
                        .any(|p| p.point.time == fixed_time);

                    if !time_found {
                        let action = ActionAddEnvelopePoint::new(
                            self.map().selected_envelope,
                            fixed_time,
                            ch,
                        );
                        self.execute_action(HistoryType::Envelope, Box::new(action), None);
                    }

                    if fixed_time < FixedTime(0) {
                        self.remove_time_offset_envelope(&env);
                    }
                    self.map().on_modify();
                }
                self.envelope_editor.button_used = -1;
            }

            self.active_envelope_preview = EnvelopePreview::Selected;
            self.tooltip = "Double click to create a new point. Use shift to change the zoom axis. Press S to scale selected envelope points.".to_string();
        }

        self.update_zoom_envelope_x(ui, &view);
        self.update_zoom_envelope_y(ui, &view);

        // horizontal grid lines with values
        {
            let zoom_y = self.env_state().zoom_y.value();
            let mut units_per_line_y = 0.001f32;
            const UNIT_PER_LINE_OPTIONS_Y: [f32; 19] = [
                0.005,
                0.01,
                0.025,
                0.05,
                0.1,
                0.25,
                0.5,
                1.0,
                2.0,
                4.0,
                8.0,
                16.0,
                32.0,
                2.0 * 32.0,
                5.0 * 32.0,
                10.0 * 32.0,
                20.0 * 32.0,
                50.0 * 32.0,
                100.0 * 32.0,
            ];
            for value in UNIT_PER_LINE_OPTIONS_Y {
                if value / zoom_y * view.h < 40.0 {
                    units_per_line_y = value;
                }
            }
            let num_lines_y = (zoom_y / units_per_line_y + 1.0) as i32;

            ui.clip_enable(&view);
            ui.gfx.texture_clear();
            ui.gfx.lines_begin();
            ui.gfx.set_color_rgba(1.0, 1.0, 1.0, 0.2);

            let base_value = ((self.env_state().offset.y * zoom_y / units_per_line_y) as i32)
                as f32
                * units_per_line_y;
            for i in 0..=num_lines_y {
                let value = units_per_line_y * i as f32 - base_value;
                let y = self.envelope_to_screen_y(&view, value);
                ui.gfx
                    .lines_draw(&[LineItem::new(view.x, y, view.x + view.w, y)]);
            }

            ui.gfx.lines_end();

            ui.text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, 0.4));
            for i in 0..=num_lines_y {
                let value = units_per_line_y * i as f32 - base_value;
                let text = if units_per_line_y >= 1.0 {
                    format!("{}", value as i32)
                } else {
                    format!("{value:.3}")
                };
                let y = self.envelope_to_screen_y(&view, value) + 4.0;
                ui.text.text(ui.gfx, view.x, y, 8.0, &text, -1.0);
            }
            ui.text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));
            ui.clip_disable();
        }

        // handle time bar
        {
            if self.envelope_editor.operation == EnvelopeEditorOp::None {
                let active = self.env_state().active_channels;
                self.update_hot_envelope_object(ui, &view, &env, active);
            }

            let bar_color;
            let tb_id = timebar_id();
            if ui.check_active_item(tb_id) {
                if self.envelope_editor.operation == EnvelopeEditorOp::Select
                    && distance_squared(self.envelope_editor.mouse_start, ui.mouse_pos()) > 20.0
                {
                    self.envelope_editor.operation = EnvelopeEditorOp::DragTimeBar;
                }

                if self.envelope_editor.operation == EnvelopeEditorOp::DragTimeBar {
                    if ui.input.modifier_is_pressed() {
                        ui.set_mouse_slow(true);
                    }

                    let delta = self.screen_to_envelope_delta_x(ui, &view, ui.mouse_delta_x());
                    let ev = &mut self.map_mut().ed.envelope_evaluator;
                    ev.animate_time += delta / ev.animate_speed;
                    ev.animate_time = cpp_max(ev.animate_time, 0.0);
                }

                if !ui.mouse_button(0) {
                    ui.set_active_item(None);
                    self.envelope_editor.operation = EnvelopeEditorOp::None;
                }

                self.active_envelope_preview = EnvelopePreview::Selected;
                bar_color = ColorRgba::new(1.0, 1.0, 0.0, 0.8);
                self.tooltip =
                    "Timebar. Press left-click to drag. Hold ctrl to be more precise.".to_string();
            } else if ui.hot_item() == Some(tb_id) {
                if ui.mouse_button(0) {
                    ui.set_active_item(Some(tb_id));
                    self.envelope_editor.operation = EnvelopeEditorOp::Select;
                    self.envelope_editor.mouse_start = ui.mouse_pos();
                }

                self.active_envelope_preview = EnvelopePreview::Selected;
                bar_color = ColorRgba::new(1.0, 1.0, 0.0, 0.8);
                self.tooltip =
                    "Timebar. Press left-click to drag. Hold ctrl to be more precise.".to_string();
            } else {
                bar_color = ColorRgba::new(1.0, 1.0, 0.0, 0.5);
            }

            ui.clip_enable(&view);
            let ev = self.map().ed.envelope_evaluator;
            let time = ev.animate_time * ev.animate_speed;
            const BAR_WIDTH: f32 = 1.5;
            let mut time_bar = UiRect::new(
                self.envelope_to_screen_x(&view, time) - BAR_WIDTH / 2.0,
                view.y,
                BAR_WIDTH,
                view.h,
            );
            time_bar.draw(ui.gfx, bar_color, Corners::NONE, 0.0);

            let end_time = env.borrow().end_time();
            if time > end_time {
                let looped_time = time % end_time;
                time_bar.x = self.envelope_to_screen_x(&view, looped_time) - BAR_WIDTH / 2.0;
                time_bar.draw(ui.gfx, bar_color, Corners::NONE, 0.0);
            }
            ui.clip_disable();
        }

        // vertical grid lines with times
        {
            let zoom_x = self.env_state().zoom_x.value();
            let mut units_per_line_x = TimeStep::ms(1);
            const UNIT_PER_LINE_OPTIONS_X: [TimeStep; 14] = [
                TimeStep::ms(5),
                TimeStep::ms(10),
                TimeStep::ms(25),
                TimeStep::ms(50),
                TimeStep::ms(100),
                TimeStep::ms(250),
                TimeStep::ms(500),
                TimeStep::s(1),
                TimeStep::s(2),
                TimeStep::s(5),
                TimeStep::s(10),
                TimeStep::s(15),
                TimeStep::s(30),
                TimeStep::min(1),
            ];
            for value in UNIT_PER_LINE_OPTIONS_X {
                if value.as_seconds() / zoom_x * view.w < 160.0 {
                    units_per_line_x = value;
                }
            }
            let num_lines_x = (zoom_x / units_per_line_x.as_seconds() + 1.0) as i32;

            ui.clip_enable(&view);
            ui.gfx.texture_clear();
            ui.gfx.lines_begin();
            ui.gfx.set_color_rgba(1.0, 1.0, 1.0, 0.2);

            let base_value = units_per_line_x
                .mul((self.env_state().offset.x * zoom_x / units_per_line_x.as_seconds()) as i32);
            for i in 0..=num_lines_x {
                let value = units_per_line_x.as_seconds() * i as f32 - base_value.as_seconds();
                let x = self.envelope_to_screen_x(&view, value);
                ui.gfx
                    .lines_draw(&[LineItem::new(x, view.y, x, view.y + view.h)]);
            }

            ui.gfx.lines_end();

            ui.text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, 0.4));
            for i in 0..=num_lines_x {
                let value = units_per_line_x.mul(i).sub(base_value);
                if value.as_seconds() >= 0.0 {
                    let text = value.format();
                    let x = self.envelope_to_screen_x(&view, value.as_seconds()) + 1.0;
                    ui.text
                        .text(ui.gfx, x, view.y + view.h - 8.0, 8.0, &text, -1.0);
                }
            }
            ui.text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));
            ui.clip_disable();
        }

        // render lines
        {
            let end_x = view.x + view.w;
            let start_x = cpp_clamp(
                view.x + view.w * self.env_state().offset.x,
                view.x,
                view.x + view.w,
            );

            let end_time = self.screen_to_envelope_x(&view, end_x);
            let start_time = self.screen_to_envelope_x(&view, start_x);

            ui.clip_enable(&view);
            ui.gfx.texture_clear();
            let mut batch = LineItemBatch::default();
            let active = self.env_state().active_channels;
            let screen_w = ui.screen().w;
            let e = env.borrow();
            for c in 0..channels as usize {
                ui.gfx.lines_batch_begin(&mut batch);
                let col = ENV_COLORS[c];
                if active & (1 << c) != 0 {
                    ui.gfx.set_color_rgba(col.r, col.g, col.b, 1.0);
                } else {
                    ui.gfx
                        .set_color_rgba(col.r * 0.5, col.g * 0.5, col.b * 0.5, 1.0);
                }

                let steps = (((end_x - start_x) / screen_w) * ui.gfx.screen_width() as f32) as i32;
                let step_time = (end_time - start_time) / steps as f32;
                let step_size = (end_x - start_x) / steps as f32;

                let mut ch = ColorRgba::new(0.0, 0.0, 0.0, 0.0);
                e.eval(start_time, &mut ch, c + 1);
                let mut prev_time = start_time;
                let mut prev_x = start_x;
                let mut prev_y = self.envelope_to_screen_y(&view, channel(&ch, c));
                for step in 1..=steps {
                    let mut current_time = start_time + step as f32 * step_time;
                    if current_time >= end_time {
                        current_time = end_time - 0.001;
                        if current_time <= prev_time {
                            break;
                        }
                    }

                    ch = ColorRgba::new(0.0, 0.0, 0.0, 0.0);
                    e.eval(current_time, &mut ch, c + 1);
                    let current_x = start_x + step as f32 * step_size;
                    let current_y = self.envelope_to_screen_y(&view, channel(&ch, c));

                    let item = LineItem::new(prev_x, prev_y, current_x, current_y);
                    ui.gfx.lines_batch_draw(&mut batch, &[item]);

                    prev_time = current_time;
                    prev_x = current_x;
                    prev_y = current_y;
                }
                ui.gfx.lines_batch_end(&mut batch);
            }
            ui.clip_disable();
        }

        let end_time = env.borrow().end_time();
        let inactive_region_left = UiRect::new(
            view.x,
            view.y,
            cpp_clamp(self.envelope_to_screen_x(&view, 0.0) - view.x, 0.0, view.w),
            view.h,
        );
        let end_x = self.envelope_to_screen_x(&view, end_time);
        let inactive_region_right = UiRect::new(
            cpp_max(view.x, end_x),
            view.y,
            cpp_clamp(view.x + view.w - end_x, 0.0, view.w),
            view.h,
        );
        inactive_region_left.draw(
            ui.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.5),
            Corners::NONE,
            0.0,
        );
        inactive_region_right.draw(
            ui.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.5),
            Corners::NONE,
            0.0,
        );

        // render tangents for bezier curves
        {
            ui.clip_enable(&view);
            ui.gfx.texture_clear();
            ui.gfx.lines_begin();
            let active = self.env_state().active_channels;
            let e = env.borrow();
            let n = e.points.len();
            for c in 0..channels as usize {
                if active & (1 << c) == 0 {
                    continue;
                }

                for i in 0..n {
                    let p = &e.points[i];
                    let pos_x = self.envelope_to_screen_x(&view, p.point.time.as_seconds());
                    let pos_y = self.envelope_to_screen_y(&view, fx2f(p.point.values[c]));

                    // Out-Tangent
                    if i + 1 < n && p.point.curvetype == CURVETYPE_BEZIER {
                        let tx = self.envelope_to_screen_x(
                            &view,
                            (p.point.time + p.bezier.out_tangent_delta_x[c]).as_seconds(),
                        );
                        let ty = self.envelope_to_screen_y(
                            &view,
                            fx2f(p.point.values[c].wrapping_add(p.bezier.out_tangent_delta_y[c])),
                        );

                        if self.map().is_tangent_out_point_selected(i as i32, c as i32) {
                            ui.gfx.set_color_rgba(1.0, 1.0, 1.0, 0.4);
                        } else {
                            let col = ENV_COLORS[c];
                            ui.gfx.set_color_rgba(col.r, col.g, col.b, 0.4);
                        }

                        ui.gfx.lines_draw(&[LineItem::new(tx, ty, pos_x, pos_y)]);
                    }

                    // In-Tangent
                    if i > 0 && e.points[i - 1].point.curvetype == CURVETYPE_BEZIER {
                        let tx = self.envelope_to_screen_x(
                            &view,
                            (p.point.time + p.bezier.in_tangent_delta_x[c]).as_seconds(),
                        );
                        let ty = self.envelope_to_screen_y(
                            &view,
                            fx2f(p.point.values[c].wrapping_add(p.bezier.in_tangent_delta_y[c])),
                        );

                        if self.map().is_tangent_in_point_selected(i as i32, c as i32) {
                            ui.gfx.set_color_rgba(1.0, 1.0, 1.0, 0.4);
                        } else {
                            let col = ENV_COLORS[c];
                            ui.gfx.set_color_rgba(col.r, col.g, col.b, 0.4);
                        }

                        ui.gfx.lines_draw(&[LineItem::new(tx, ty, pos_x, pos_y)]);
                    }
                }
            }
            ui.gfx.lines_end();
            ui.clip_disable();
        }

        // render curve options
        {
            let mut i = 0;
            while i + 1 < env.borrow().points.len() {
                let (t0, t1, curvetype, id) = {
                    let e = env.borrow();
                    (
                        e.points[i].point.time.as_seconds(),
                        e.points[i + 1].point.time.as_seconds(),
                        e.points[i].point.curvetype,
                        UiId::of(&e.points[i].point.curvetype),
                    )
                };

                let mut curve_button = UiRect::new(
                    self.envelope_to_screen_x(&view, t0 + (t1 - t0) * 0.5),
                    curve_bar.y,
                    curve_bar.h,
                    curve_bar.h,
                );
                curve_button.x -= curve_button.w / 2.0;

                if curve_button.x >= view.x {
                    let result = self.do_button_editor(
                        ui,
                        id,
                        curve_type_name_short(curvetype),
                        0,
                        &curve_button,
                        BUTTONFLAG_LEFT | BUTTONFLAG_RIGHT,
                        Some("Switch curve type (N = step, L = linear, S = slow, F = fast, M = smooth, B = bezier)."),
                    );
                    if result == 1 {
                        let prev_curve = curvetype;
                        let direction = if ui.input.shift_is_pressed() { -1 } else { 1 };
                        let new_curve = (curvetype + direction + NUM_CURVETYPES) % NUM_CURVETYPES;
                        env.borrow_mut().points[i].point.curvetype = new_curve;

                        let action = ActionEnvelopeEditPoint::new(
                            self.map().selected_envelope,
                            i as i32,
                            0,
                            EnvelopeEditPointType::CurveType,
                            prev_curve,
                            new_curve,
                        );
                        self.record_action(HistoryType::Envelope, Box::new(action));
                        self.map().on_modify();
                    } else if result == 2 {
                        self.envelope_editor.popup_curve_type_selected_point = i as i32;
                        let (x, y) = (ui.mouse_x(), ui.mouse_y());
                        ui.do_popup_menu(
                            self.envelope_editor.popup_curve_type_id,
                            x,
                            y,
                            80.0,
                            NUM_CURVETYPES as f32 * 14.0 + 10.0,
                            editor_popup(Editor::popup_envelope_curve_type),
                            PopupMenuProperties::default(),
                        );
                    }
                }
                i += 1;
            }
        }

        // render colorbar
        if show_color_bar {
            self.render_color_bar(ui, color_bar, &env);
        }

        // render handles
        if current_envelope_switched {
            self.map_mut().deselect_env_points();
            self.env_state_mut().reset_zoom = true;
        }

        self.render_envelope_handles(ui, &view, &env, channels);

        // handle scaling
        self.handle_envelope_scaling(ui, &view, &env, channels);

        // handle box selection
        if self.envelope_editor.operation == EnvelopeEditorOp::BoxSelect {
            ui.clip_enable(&view);
            let ms = self.envelope_editor.mouse_start;
            let selection_rect = UiRect::new(ms.x, ms.y, ui.mouse_x() - ms.x, ui.mouse_y() - ms.y);
            selection_rect.draw_outline(ui.gfx, ColorRgba::new(1.0, 1.0, 1.0, 1.0));
            ui.clip_disable();

            if !ui.mouse_button(0) {
                self.envelope_editor.operation = EnvelopeEditorOp::None;
                ui.set_active_item(None);

                let time_start = self.screen_to_envelope_x(&view, ms.x);
                let time_end = self.screen_to_envelope_x(&view, ui.mouse_x());
                let value_start = self.screen_to_envelope_y(&view, ms.y);
                let value_end = self.screen_to_envelope_y(&view, ui.mouse_y());

                let time_min = cpp_min(time_start, time_end);
                let time_max = cpp_max(time_start, time_end);
                let value_min = cpp_min(value_start, value_end);
                let value_max = cpp_max(value_start, value_end);

                if !ui.input.shift_is_pressed() {
                    self.map_mut().deselect_env_points();
                }

                let active = self.env_state().active_channels;
                let points: Vec<(f32, [i32; 4])> = env
                    .borrow()
                    .points
                    .iter()
                    .map(|p| (p.point.time.as_seconds(), p.point.values))
                    .collect();
                for (i, (time, values)) in points.into_iter().enumerate() {
                    for c in 0..channels {
                        if active & (1 << c) == 0 {
                            continue;
                        }

                        let value = fx2f(values[c as usize]);

                        if in_range(time, time_min, time_max)
                            && in_range(value, value_min, value_max)
                        {
                            self.map_mut().toggle_env_point(i as i32, c);
                        }
                    }
                }
            }
        }

        // tooltips
        let op = self.envelope_editor.operation;
        if matches!(
            op,
            EnvelopeEditorOp::DragPoint
                | EnvelopeEditorOp::DragPointX
                | EnvelopeEditorOp::DragPointY
        ) {
            let n = env.borrow().points.len();
            'outer: for point_index in 0..n {
                for ch in 0..channels as usize {
                    let (point, tangent_in, tangent_out) = {
                        let e = env.borrow();
                        (
                            point_id(&e, point_index, ch),
                            tangent_in_id(&e, point_index, ch),
                            tangent_out_id(&e, point_index, ch),
                        )
                    };
                    if matches!(
                        op,
                        EnvelopeEditorOp::DragPointX | EnvelopeEditorOp::DragPointY
                    ) && ui.check_active_item(point)
                    {
                        if op == EnvelopeEditorOp::DragPointX {
                            self.render_point_time_tooltip(ui, view, point_index, &env);
                        } else {
                            self.render_point_value_tooltip(ui, view, point_index, &env);
                        }
                        break 'outer;
                    } else if op == EnvelopeEditorOp::DragPoint && ui.check_active_item(tangent_in)
                    {
                        let (t, v) = {
                            let e = env.borrow();
                            let b = &e.points[point_index].bezier;
                            (b.in_tangent_delta_x[ch], b.in_tangent_delta_y[ch])
                        };
                        self.render_tangent_tooltip(ui, view, point_index, ch, t, v, &env);
                        break 'outer;
                    } else if op == EnvelopeEditorOp::DragPoint && ui.check_active_item(tangent_out)
                    {
                        let (t, v) = {
                            let e = env.borrow();
                            let b = &e.points[point_index].bezier;
                            (b.out_tangent_delta_x[ch], b.out_tangent_delta_y[ch])
                        };
                        self.render_tangent_tooltip(ui, view, point_index, ch, t, v, &env);
                        break 'outer;
                    }
                }
            }
        } else if op == EnvelopeEditorOp::Scale {
            self.render_scale_tooltip(ui, view, &env);
        } else if ui.check_active_item(timebar_id()) {
            self.render_timebar_tooltip(ui, view, &env);
        }
    }

    /// The move right/left buttons.
    fn move_selected_envelope(
        &mut self,
        move_from: i32,
        move_to: i32,
        envelope: &mut Option<EnvelopeRef>,
    ) {
        let m = self.map_mut();
        m.selected_envelope = m.move_envelope(move_from, move_to);
        if m.selected_envelope != move_from {
            let selected = m.selected_envelope;
            self.record_action(
                HistoryType::Envelope,
                Box::new(ActionEnvelopeEdit::new(
                    selected,
                    EnvelopeEditType::Order,
                    move_from,
                    selected,
                )),
            );
            *envelope = Some(self.envelope_at(selected));
            self.map().on_modify();
        }
    }

    /// `m_NameInput.SetBuffer(pEnvelope->m_aName, sizeof(pEnvelope->m_aName))`.
    fn bind_envelope_name_input(&mut self, env: &EnvelopeRef) {
        let ee = &mut self.envelope_editor;
        let name = env.borrow().name.clone();
        let same = ee
            .name_input_envelope
            .as_ref()
            .is_some_and(|e| Rc::ptr_eq(e, env));
        let input = &ee.name_input;
        if !same {
            let first = ee.name_input_envelope.is_none();
            let (cursor, sel_start, sel_end) = if first {
                (0, 0, 0)
            } else {
                (
                    input.cursor_offset(),
                    input.selection_start(),
                    input.selection_end(),
                )
            };
            input.set(&name);
            let len = input.len();
            input.set_cursor_offset(cursor.min(len));
            input.set_selection(sel_start.min(len), sel_end.min(len));
            ee.name_input_envelope = Some(env.clone());
        } else if *input.string() != *name {
            // the buffer was changed from outside the input
            let (cursor, sel_start, sel_end) = (
                input.cursor_offset(),
                input.selection_start(),
                input.selection_end(),
            );
            input.set(&name);
            let len = input.len();
            input.set_cursor_offset(cursor.min(len));
            input.set_selection(sel_start.min(len), sel_end.min(len));
        }
    }
}

impl Editor {
    /// `ShowPopupEnvPoint`.
    fn show_popup_env_point(&mut self, ui: &mut UiCtx<'_>, channels: i32) {
        let extra = if channels == 4 && !self.map().is_tangent_selected() {
            16.0
        } else {
            0.0
        };
        let (x, y) = (ui.mouse_x(), ui.mouse_y());
        ui.do_popup_menu(
            self.envelope_editor.popup_point_id,
            x,
            y,
            150.0,
            56.0 + extra,
            editor_popup(Editor::popup_envelope_point),
            PopupMenuProperties::default(),
        );
    }

    /// The bounds `DRAG_POINT_X` and `SCALE` keep a selected point within.
    fn selected_point_time_bounds(
        &self,
        view: &UiRect,
        env: &Envelope,
        selected_index: i32,
    ) -> (FixedTime, FixedTime) {
        let mut bound_low = FixedTime::from_seconds(self.screen_to_envelope_x(view, view.x));
        let mut bound_high =
            FixedTime::from_seconds(self.screen_to_envelope_x(view, view.x + view.w));
        for j in 0..selected_index {
            if !self.map().is_env_point_selected(j) {
                bound_low = (env.points[j as usize].point.time + FixedTime(1)).max(bound_low);
            }
        }
        for j in selected_index + 1..env.points.len() as i32 {
            if !self.map().is_env_point_selected(j) {
                bound_high = (env.points[j as usize].point.time - FixedTime(1)).min(bound_high);
            }
        }
        (bound_low, bound_high)
    }

    /// The point and tangent handles of `Render`.
    fn render_envelope_handles(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: &UiRect,
        env: &EnvelopeRef,
        channels: i32,
    ) {
        let view = *view;
        if self.envelope_editor.operation == EnvelopeEditorOp::None {
            let active = self.env_state().active_channels;
            self.update_hot_envelope_object(ui, &view, env, active);
            if !ui.mouse_button(0) {
                self.env_op_tracker_stop(false);
            }
        } else {
            let op = self.envelope_editor.operation;
            self.env_op_tracker_begin(op);
        }

        ui.clip_enable(&view);
        ui.gfx.texture_clear();
        ui.gfx.quads_begin();
        let active = self.env_state().active_channels;
        for c in 0..channels as usize {
            if active & (1 << c) == 0 {
                continue;
            }

            let mut i = 0usize;
            while i < env.borrow().points.len() {
                // point handle
                {
                    let (px, py, id) = {
                        let e = env.borrow();
                        let p = &e.points[i];
                        (
                            self.envelope_to_screen_x(&view, p.point.time.as_seconds()),
                            self.envelope_to_screen_y(&view, fx2f(p.point.values[c])),
                            point_id(&e, i, c),
                        )
                    };
                    let final_ = UiRect::new(px - 2.0, py - 2.0, 4.0, 4.0);

                    let selected = {
                        let m = self.map();
                        (m.selected_quad_envelope == -1
                            && m.is_env_point_selected_channel(i as i32, c as i32))
                            || (m.selected_quad_envelope == m.selected_envelope
                                && m.selected_quad_envelope_point == i as i32)
                    };
                    if selected {
                        ui.gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
                        let background = UiRect::new(
                            final_.x - 0.2 * final_.w,
                            final_.y - 0.2 * final_.h,
                            final_.w * 1.4,
                            final_.h * 1.4,
                        );
                        ui.gfx.quads_draw_tl(&[QuadItem::new(
                            background.x,
                            background.y,
                            background.w,
                            background.h,
                        )]);
                    }

                    if ui.check_active_item(id) {
                        self.active_envelope_preview = EnvelopePreview::Selected;

                        if self.envelope_editor.operation == EnvelopeEditorOp::Select
                            && distance_squared(self.envelope_editor.mouse_start, ui.mouse_pos())
                                > 20.0
                        {
                            self.envelope_editor.operation = EnvelopeEditorOp::DragPoint;

                            if !self.map().is_env_point_selected_channel(i as i32, c as i32) {
                                self.map_mut().select_env_point(i as i32, c as i32);
                            }
                        }

                        let op = self.envelope_editor.operation;
                        if matches!(
                            op,
                            EnvelopeEditorOp::DragPoint
                                | EnvelopeEditorOp::DragPointX
                                | EnvelopeEditorOp::DragPointY
                        ) {
                            if ui.input.modifier_is_pressed() {
                                ui.set_mouse_slow(true);
                            }

                            if ui.input.shift_is_pressed() {
                                self.drag_points_x(ui, &view, env);
                            } else {
                                self.drag_points_y(ui, &view, env, channels);
                            }
                        }

                        if self.envelope_editor.operation == EnvelopeEditorOp::ContextMenu {
                            if !ui.mouse_button(1) {
                                let n = self.map().selected_envelope_points.len();
                                if n == 1 {
                                    self.map_mut().update_env_point_info = true;
                                    self.show_popup_env_point(ui, channels);
                                } else if n > 1 {
                                    let (x, y) = (ui.mouse_x(), ui.mouse_y());
                                    ui.do_popup_menu(
                                        self.envelope_editor.popup_point_multi_id,
                                        x,
                                        y,
                                        100.0,
                                        24.0,
                                        editor_popup(Editor::popup_envelope_point_multi),
                                        PopupMenuProperties::default(),
                                    );
                                }
                                ui.set_active_item(None);
                                self.envelope_editor.operation = EnvelopeEditorOp::None;
                            }
                        } else if !ui.mouse_button(0) {
                            ui.set_active_item(None);
                            self.map_mut().selected_quad_envelope = -1;

                            if self.envelope_editor.operation == EnvelopeEditorOp::Select {
                                if ui.input.shift_is_pressed() {
                                    self.map_mut().toggle_env_point(i as i32, c as i32);
                                } else {
                                    self.map_mut().select_env_point(i as i32, c as i32);
                                }
                            }

                            self.envelope_editor.operation = EnvelopeEditorOp::None;
                            self.map().on_modify();
                        }

                        ui.gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
                    } else if ui.hot_item() == Some(id) {
                        if ui.mouse_button(0) {
                            ui.set_active_item(Some(id));
                            self.envelope_editor.operation = EnvelopeEditorOp::Select;
                            let m = self.map_mut();
                            m.selected_quad_envelope = m.selected_envelope;
                            self.envelope_editor.mouse_start = ui.mouse_pos();
                        } else if ui.mouse_button_clicked(1) {
                            if ui.input.shift_is_pressed() {
                                let action = ActionDeleteEnvelopePoint::new(
                                    self.map(),
                                    self.map().selected_envelope,
                                    i as i32,
                                );
                                self.execute_action(HistoryType::Envelope, Box::new(action), None);
                            } else {
                                self.envelope_editor.operation = EnvelopeEditorOp::ContextMenu;
                                if !self.map().is_env_point_selected_channel(i as i32, c as i32) {
                                    self.map_mut().select_env_point(i as i32, c as i32);
                                }
                                ui.set_active_item(Some(id));
                            }
                        }

                        self.active_envelope_preview = EnvelopePreview::Selected;
                        ui.gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
                        self.tooltip = "Envelope point. Left mouse to drag. Hold ctrl to be more precise. Hold shift to alter time. Shift+right click to delete.".to_string();
                        self.ui_got_context = Some(id);
                    } else {
                        let col = ENV_COLORS[c];
                        ui.gfx.set_color_rgba(col.r, col.g, col.b, 1.0);
                    }

                    ui.gfx
                        .quads_draw_tl(&[QuadItem::new(final_.x, final_.y, final_.w, final_.h)]);
                }

                // tangent handles for bezier curves
                if i < env.borrow().points.len() {
                    // Out-Tangent handle
                    let has_out = {
                        let e = env.borrow();
                        i + 1 < e.points.len() && e.points[i].point.curvetype == CURVETYPE_BEZIER
                    };
                    if has_out {
                        self.do_tangent_handle(ui, &view, env, i, c, channels, false);
                    }

                    // In-Tangent handle
                    let has_in = {
                        let e = env.borrow();
                        i > 0 && e.points[i - 1].point.curvetype == CURVETYPE_BEZIER
                    };
                    if has_in {
                        self.do_tangent_handle(ui, &view, env, i, c, channels, true);
                    }
                }
                i += 1;
            }
        }
        ui.gfx.quads_end();
        ui.clip_disable();
    }

    /// `DRAG_POINT_X` of a point handle.
    fn drag_points_x(&mut self, ui: &mut UiCtx<'_>, view: &UiRect, env: &EnvelopeRef) {
        let op = self.envelope_editor.operation;
        if op == EnvelopeEditorOp::DragPoint || op == EnvelopeEditorOp::DragPointY {
            self.envelope_editor.operation = EnvelopeEditorOp::DragPointX;
            let e = env.borrow();
            self.envelope_editor.accurate_drag_values_x = self
                .map()
                .selected_envelope_points
                .iter()
                .map(|&(si, _)| e.points[si as usize].point.time.get_internal() as f32)
                .collect();
            return;
        }

        let mut delta_x = self.screen_to_envelope_delta_x(ui, view, ui.mouse_delta_x()) * 1000.0;

        let selected = self.map().selected_envelope_points.clone();
        {
            let e = env.borrow();
            for (k, &(selected_index, _)) in selected.iter().enumerate() {
                let (bound_low, bound_high) =
                    self.selected_point_time_bounds(view, &e, selected_index);
                delta_x = clamp_delta(
                    self.envelope_editor.accurate_drag_values_x[k],
                    delta_x,
                    bound_low.get_internal() as f32,
                    bound_high.get_internal() as f32,
                );
            }
        }
        {
            let mut e = env.borrow_mut();
            for (k, &(selected_index, _)) in selected.iter().enumerate() {
                self.envelope_editor.accurate_drag_values_x[k] += delta_x;
                e.points[selected_index as usize].point.time =
                    FixedTime(self.envelope_editor.accurate_drag_values_x[k].round() as i32);
            }
        }
        for (k, &(selected_index, _)) in selected.iter().enumerate() {
            if selected_index == 0 && env.borrow().points[0].point.time != FixedTime(0) {
                self.remove_time_offset_envelope(env);
                let offset = self.envelope_editor.accurate_drag_values_x[k];
                for value in &mut self.envelope_editor.accurate_drag_values_x {
                    *value -= offset;
                }
                break;
            }
        }
    }

    /// `DRAG_POINT_Y` of a point handle.
    fn drag_points_y(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: &UiRect,
        env: &EnvelopeRef,
        channels: i32,
    ) {
        let op = self.envelope_editor.operation;
        if op == EnvelopeEditorOp::DragPoint || op == EnvelopeEditorOp::DragPointX {
            self.envelope_editor.operation = EnvelopeEditorOp::DragPointY;
            let e = env.borrow();
            self.envelope_editor.accurate_drag_values_y = self
                .map()
                .selected_envelope_points
                .iter()
                .map(|&(si, sc)| e.points[si as usize].point.values[sc as usize] as f32)
                .collect();
            return;
        }

        let delta_y = self.screen_to_envelope_delta_y(ui, view, ui.mouse_delta_y()) * 1024.0;
        let selected = self.map().selected_envelope_points.clone();
        let mut e = env.borrow_mut();
        for (k, &(selected_index, selected_channel)) in selected.iter().enumerate() {
            let acc = &mut self.envelope_editor.accurate_drag_values_y[k];
            *acc -= delta_y;
            let value =
                &mut e.points[selected_index as usize].point.values[selected_channel as usize];
            *value = acc.round() as i32;

            if channels == 1 || channels == 4 {
                *value = (*value).clamp(0, 1024);
                *acc = cpp_clamp(*acc, 0.0, 1024.0);
            }
        }
    }

    /// The out- (`in_ == false`) or in-tangent handle of point `i`.
    #[allow(clippy::too_many_arguments)]
    fn do_tangent_handle(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: &UiRect,
        env: &EnvelopeRef,
        i: usize,
        c: usize,
        channels: i32,
        in_: bool,
    ) {
        let view = *view;
        let (fx, fy, id) = {
            let e = env.borrow();
            let p = &e.points[i];
            let (dx, dy) = if in_ {
                (
                    p.bezier.in_tangent_delta_x[c],
                    p.bezier.in_tangent_delta_y[c],
                )
            } else {
                (
                    p.bezier.out_tangent_delta_x[c],
                    p.bezier.out_tangent_delta_y[c],
                )
            };
            (
                self.envelope_to_screen_x(&view, (p.point.time + dx).as_seconds()),
                self.envelope_to_screen_y(&view, fx2f(p.point.values[c].wrapping_add(dy))),
                if in_ {
                    tangent_in_id(&e, i, c)
                } else {
                    tangent_out_id(&e, i, c)
                },
            )
        };
        let final_ = UiRect::new(fx - 2.0, fy - 2.0, 4.0, 4.0);

        let is_selected = |m: &EditorMap| {
            if in_ {
                m.is_tangent_in_point_selected(i as i32, c as i32)
            } else {
                m.is_tangent_out_point_selected(i as i32, c as i32)
            }
        };
        let select = |m: &mut EditorMap| {
            if in_ {
                m.select_tangent_in_point(i as i32, c as i32);
            } else {
                m.select_tangent_out_point(i as i32, c as i32);
            }
        };

        if is_selected(self.map()) {
            ui.gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
            ui.gfx.quads_draw_freeform(&[FreeformItem::new(
                final_.x + final_.w / 2.0,
                final_.y - 1.0,
                final_.x + final_.w / 2.0,
                final_.y - 1.0,
                final_.x + final_.w + 1.0,
                final_.y + final_.h + 1.0,
                final_.x - 1.0,
                final_.y + final_.h + 1.0,
            )]);
        }

        if ui.check_active_item(id) {
            self.active_envelope_preview = EnvelopePreview::Selected;

            if self.envelope_editor.operation == EnvelopeEditorOp::Select
                && distance_squared(self.envelope_editor.mouse_start, ui.mouse_pos()) > 20.0
            {
                self.envelope_editor.operation = EnvelopeEditorOp::DragPoint;

                let (dx, dy) = {
                    let e = env.borrow();
                    let b = &e.points[i].bezier;
                    if in_ {
                        (b.in_tangent_delta_x[c], b.in_tangent_delta_y[c])
                    } else {
                        (b.out_tangent_delta_x[c], b.out_tangent_delta_y[c])
                    }
                };
                self.envelope_editor.accurate_drag_values_x = vec![dx.get_internal() as f32];
                self.envelope_editor.accurate_drag_values_y = vec![dy as f32];

                if !is_selected(self.map()) {
                    select(self.map_mut());
                }
            }

            if self.envelope_editor.operation == EnvelopeEditorOp::DragPoint {
                if ui.input.modifier_is_pressed() {
                    ui.set_mouse_slow(true);
                }

                self.envelope_editor.accurate_drag_values_x[0] +=
                    self.screen_to_envelope_delta_x(ui, &view, ui.mouse_delta_x()) * 1000.0;
                self.envelope_editor.accurate_drag_values_y[0] -=
                    self.screen_to_envelope_delta_y(ui, &view, ui.mouse_delta_y()) * 1024.0;

                let low = FixedTime::from_seconds(self.screen_to_envelope_x(&view, view.x));
                let high =
                    FixedTime::from_seconds(self.screen_to_envelope_x(&view, view.x + view.w));
                let mut e = env.borrow_mut();
                let p = &mut e.points[i];
                let acc_x = self.envelope_editor.accurate_drag_values_x[0];
                let acc_y = self.envelope_editor.accurate_drag_values_y[0];
                // clamp time value
                if in_ {
                    p.bezier.in_tangent_delta_x[c] = FixedTime(acc_x.round() as i32);
                    p.bezier.in_tangent_delta_y[c] = acc_y.round() as i32;
                    let lo = low - p.point.time;
                    p.bezier.in_tangent_delta_x[c] =
                        cpp_clamp_fixed(p.bezier.in_tangent_delta_x[c], lo, FixedTime(0));
                    self.envelope_editor.accurate_drag_values_x[0] =
                        cpp_clamp(acc_x, lo.get_internal() as f32, 0.0);
                } else {
                    p.bezier.out_tangent_delta_x[c] = FixedTime(acc_x.round() as i32);
                    p.bezier.out_tangent_delta_y[c] = acc_y.round() as i32;
                    let hi = high - p.point.time;
                    p.bezier.out_tangent_delta_x[c] =
                        cpp_clamp_fixed(p.bezier.out_tangent_delta_x[c], FixedTime(0), hi);
                    self.envelope_editor.accurate_drag_values_x[0] =
                        cpp_clamp(acc_x, 0.0, hi.get_internal() as f32);
                }
            }

            if self.envelope_editor.operation == EnvelopeEditorOp::ContextMenu {
                if !ui.mouse_button(1) {
                    if is_selected(self.map()) {
                        self.map_mut().update_env_point_info = true;
                        self.show_popup_env_point(ui, channels);
                    }
                    ui.set_active_item(None);
                    self.envelope_editor.operation = EnvelopeEditorOp::None;
                }
            } else if !ui.mouse_button(0) {
                ui.set_active_item(None);
                self.map_mut().selected_quad_envelope = -1;

                if self.envelope_editor.operation == EnvelopeEditorOp::Select {
                    select(self.map_mut());
                }

                self.envelope_editor.operation = EnvelopeEditorOp::None;
                self.map().on_modify();
            }

            ui.gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
        } else if ui.hot_item() == Some(id) {
            if ui.mouse_button(0) {
                ui.set_active_item(Some(id));
                self.envelope_editor.operation = EnvelopeEditorOp::Select;
                let m = self.map_mut();
                m.selected_quad_envelope = m.selected_envelope;
                self.envelope_editor.mouse_start = ui.mouse_pos();
            } else if ui.mouse_button_clicked(1) {
                if ui.input.shift_is_pressed() {
                    select(self.map_mut());
                    {
                        let mut e = env.borrow_mut();
                        let b = &mut e.points[i].bezier;
                        if in_ {
                            b.in_tangent_delta_x[c] = FixedTime(0);
                            b.in_tangent_delta_y[c] = 0;
                        } else {
                            b.out_tangent_delta_x[c] = FixedTime(0);
                            b.out_tangent_delta_y[c] = 0;
                        }
                    }
                    self.map().on_modify();
                } else {
                    self.envelope_editor.operation = EnvelopeEditorOp::ContextMenu;
                    select(self.map_mut());
                    ui.set_active_item(Some(id));
                }
            }

            self.active_envelope_preview = EnvelopePreview::Selected;
            ui.gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
            self.tooltip = if in_ {
                "Bezier in-tangent. Left mouse to drag. Hold ctrl to be more precise. Shift+right click to reset."
            } else {
                "Bezier out-tangent. Left mouse to drag. Hold ctrl to be more precise. Shift+right click to reset."
            }
            .to_string();
            self.ui_got_context = Some(id);
        } else {
            let col = ENV_COLORS[c];
            ui.gfx.set_color_rgba(col.r, col.g, col.b, 1.0);
        }

        // draw triangle
        ui.gfx.quads_draw_freeform(&[FreeformItem::new(
            final_.x + final_.w / 2.0,
            final_.y,
            final_.x + final_.w / 2.0,
            final_.y,
            final_.x + final_.w,
            final_.y + final_.h,
            final_.x,
            final_.y + final_.h,
        )]);
    }

    /// The scaling part of `Render`.
    fn handle_envelope_scaling(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: &UiRect,
        env: &EnvelopeRef,
        channels: i32,
    ) {
        if self.envelope_editor.operation == EnvelopeEditorOp::None
            && self.dialog == DIALOG_NONE
            && !ui.is_popup_open()
            && LineInput::active_input().is_none()
            && ui.input.key_is_pressed(KEY_S)
            && !ui.input.modifier_is_pressed()
            && !self.map().selected_envelope_points.is_empty()
        {
            let selected = self.map().selected_envelope_points.clone();
            let e = env.borrow();
            let ee = &mut self.envelope_editor;
            ee.operation = EnvelopeEditorOp::Scale;
            ee.scale_factor = Vec2::new(1.0, 1.0);
            let (first_index, first_channel) = selected[0];

            let mut maximum_x = e.points[first_index as usize].point.time.get_internal() as f32;
            let mut minimum_x = maximum_x;
            ee.initial_positions_x.clear();
            for &(si, _) in &selected {
                let value = e.points[si as usize].point.time.get_internal() as f32;
                ee.initial_positions_x.push(value);
                maximum_x = cpp_max(maximum_x, value);
                minimum_x = cpp_min(minimum_x, value);
            }
            ee.midpoint.x = (maximum_x - minimum_x) / 2.0 + minimum_x;

            let mut maximum_y =
                e.points[first_index as usize].point.values[first_channel as usize] as f32;
            let mut minimum_y = maximum_y;
            ee.initial_positions_y.clear();
            for &(si, sc) in &selected {
                let value = e.points[si as usize].point.values[sc as usize] as f32;
                ee.initial_positions_y.push(value);
                maximum_y = cpp_max(maximum_y, value);
                minimum_y = cpp_min(minimum_y, value);
            }
            ee.midpoint.y = (maximum_y - minimum_y) / 2.0 + minimum_y;
        }

        if self.envelope_editor.operation != EnvelopeEditorOp::Scale {
            return;
        }

        self.tooltip = "Press shift to scale the time. Press alt to scale along midpoint. Press ctrl to be more precise.".to_string();
        // Prevent other UI elements from being activated during scale operation
        ui.set_active_item(Some(self.envelope_editor.scale_operation_id));
        self.active_envelope_preview = EnvelopePreview::Selected;

        if ui.input.modifier_is_pressed() {
            ui.set_mouse_slow(true);
        }

        let selected = self.map().selected_envelope_points.clone();
        if ui.input.shift_is_pressed() {
            self.envelope_editor.scale_factor.x +=
                ui.mouse_delta_x() / ui.gfx.screen_width() as f32 * 10.0;
            let midpoint = if ui.input.alt_is_pressed() {
                self.envelope_editor.midpoint.x
            } else {
                0.0
            };
            {
                let e = env.borrow();
                for (k, &(selected_index, _)) in selected.iter().enumerate() {
                    let (bound_low, bound_high) =
                        self.selected_point_time_bounds(view, &e, selected_index);

                    let value = self.envelope_editor.initial_positions_x[k];
                    let scale_bound_low =
                        (bound_low.get_internal() as f32 - midpoint) / (value - midpoint);
                    let scale_bound_high =
                        (bound_high.get_internal() as f32 - midpoint) / (value - midpoint);
                    let scale_bound_min = cpp_min(scale_bound_low, scale_bound_high);
                    let scale_bound_max = cpp_max(scale_bound_low, scale_bound_high);
                    self.envelope_editor.scale_factor.x = cpp_clamp(
                        self.envelope_editor.scale_factor.x,
                        scale_bound_min,
                        scale_bound_max,
                    );
                }
            }

            {
                let mut e = env.borrow_mut();
                let ee = &self.envelope_editor;
                for (k, &(selected_index, _)) in selected.iter().enumerate() {
                    let rel = ee.initial_positions_x[k] - midpoint;
                    let one = FixedTime(1).as_seconds();
                    let scale_minimum = if rel > one { one / rel } else { 0.0 };
                    let scale_factor = cpp_max(scale_minimum, ee.scale_factor.x);
                    e.points[selected_index as usize].point.time =
                        FixedTime((rel * scale_factor + midpoint).round() as i32);
                }
                for k in 1..e.points.len() {
                    if e.points[k].point.time <= e.points[k - 1].point.time {
                        e.points[k].point.time = e.points[k - 1].point.time + FixedTime(1);
                    }
                }
            }
            for &(selected_index, _) in &selected {
                if selected_index == 0 && env.borrow().points[0].point.time != FixedTime(0) {
                    let offset = env.borrow().points[0].point.time.get_internal() as f32;
                    self.remove_time_offset_envelope(env);
                    self.envelope_editor.midpoint.x -= offset;
                    for value in &mut self.envelope_editor.initial_positions_x {
                        *value -= offset;
                    }
                    break;
                }
            }
        } else {
            self.envelope_editor.scale_factor.y -=
                ui.mouse_delta_y() / ui.gfx.screen_height() as f32 * 10.0;
            let alt = ui.input.alt_is_pressed();
            let mut e = env.borrow_mut();
            let ee = &self.envelope_editor;
            for (k, &(selected_index, selected_channel)) in selected.iter().enumerate() {
                let value =
                    &mut e.points[selected_index as usize].point.values[selected_channel as usize];
                *value = if alt {
                    ((ee.initial_positions_y[k] - ee.midpoint.y) * ee.scale_factor.y
                        + ee.midpoint.y)
                        .round() as i32
                } else {
                    (ee.initial_positions_y[k] * ee.scale_factor.y).round() as i32
                };

                if channels == 1 || channels == 4 {
                    *value = (*value).clamp(0, 1024);
                }
            }
        }

        if ui.mouse_button(0) {
            self.envelope_editor.operation = EnvelopeEditorOp::None;
            self.env_op_tracker_stop(false);
        } else if ui.mouse_button(1) || ui.consume_hotkey(renet_ui::HOTKEY_ESCAPE) {
            {
                let mut e = env.borrow_mut();
                let ee = &self.envelope_editor;
                for (k, &(selected_index, _)) in selected.iter().enumerate() {
                    e.points[selected_index as usize].point.time =
                        FixedTime(ee.initial_positions_x[k].round() as i32);
                }
                for (k, &(selected_index, selected_channel)) in selected.iter().enumerate() {
                    e.points[selected_index as usize].point.values[selected_channel as usize] =
                        ee.initial_positions_y[k].round() as i32;
                }
            }
            self.remove_time_offset_envelope(env);
            self.envelope_editor.operation = EnvelopeEditorOp::None;
        }
    }

    /// `RenderColorBar`.
    fn render_color_bar(&mut self, ui: &mut UiCtx<'_>, color_bar: UiRect, env: &EnvelopeRef) {
        let e = env.borrow();
        if e.points.len() < 2 {
            return;
        }
        let view_start_time = self.screen_to_envelope_x(&color_bar, color_bar.x);
        let view_end_time = self.screen_to_envelope_x(&color_bar, color_bar.x + color_bar.w);
        if view_end_time < 0.0 || view_start_time > e.end_time() {
            return;
        }
        let start_x = cpp_max(self.envelope_to_screen_x(&color_bar, 0.0), color_bar.x);
        let total_width = cpp_min(
            self.envelope_to_screen_x(&color_bar, e.end_time()) - start_x,
            color_bar.x + color_bar.w - start_x,
        );

        ui.clip_enable(&color_bar);
        let mut background = UiRect::new(start_x, color_bar.y, total_width, color_bar.h);
        Self::render_background(ui, background, self.checker_texture, background.h, 1.0);
        ui.gfx.texture_clear();
        ui.gfx.quads_begin();

        let mut point_begin_index = e.find_point_index(FixedTime::from_seconds(view_start_time));
        if point_begin_index == -1 {
            point_begin_index = 0;
        }
        let mut point_end_index = e.find_point_index(FixedTime::from_seconds(view_end_time));
        if point_end_index == -1 {
            point_end_index = e.points.len() as i32 - 2;
        }
        for point_index in point_begin_index..=point_end_index {
            let point_start = &e.points[point_index as usize];
            let point_end = &e.points[point_index as usize + 1];
            let point_start_time = point_start.point.time.as_seconds();
            let point_end_time = point_end.point.time.as_seconds();

            let steps = if point_start.point.curvetype == CURVETYPE_LINEAR
                || point_start.point.curvetype == CURVETYPE_STEP
            {
                1 // let the GPU do the work
            } else {
                let clamped_start_x = cpp_max(
                    self.envelope_to_screen_x(&color_bar, point_start_time),
                    color_bar.x,
                );
                let clamped_end_x = cpp_min(
                    self.envelope_to_screen_x(&color_bar, point_end_time),
                    color_bar.x + color_bar.w,
                );
                ((5.0 * (clamped_end_x - clamped_start_x)).sqrt() as i32).clamp(1, 250)
            };
            let overall_start_time = if steps == 1 {
                point_start_time
            } else {
                cpp_max(point_start_time, view_start_time)
            };
            let overall_end_time = if steps == 1 {
                point_end_time
            } else {
                cpp_min(point_end_time, view_end_time)
            };
            let mut section_start_time = overall_start_time;
            let mut section_start_x = self.envelope_to_screen_x(&color_bar, section_start_time);
            for step in 1..=steps {
                let section_end_time = overall_start_time
                    + (overall_end_time - overall_start_time) * (step as f32 / steps as f32);
                let section_end_x = self.envelope_to_screen_x(&color_bar, section_end_time);

                let start_color = if step == 1 && overall_start_time == point_start_time {
                    color_of(point_start.point.color_value())
                } else {
                    let mut c = ColorRgba::new(0.0, 0.0, 0.0, 0.0);
                    e.eval(section_start_time, &mut c, 4);
                    c
                };

                let end_color = if point_start.point.curvetype == CURVETYPE_STEP {
                    start_color
                } else if step == steps && overall_end_time == point_end_time {
                    color_of(point_end.point.color_value())
                } else {
                    let mut c = ColorRgba::new(0.0, 0.0, 0.0, 0.0);
                    e.eval(section_end_time, &mut c, 4);
                    c
                };

                ui.gfx
                    .set_color4(start_color, end_color, start_color, end_color);
                ui.gfx.quads_draw_tl(&[QuadItem::new(
                    section_start_x,
                    color_bar.y,
                    section_end_x - section_start_x,
                    color_bar.h,
                )]);

                section_start_time = section_end_time;
                section_start_x = section_end_x;
            }
        }
        ui.gfx.quads_end();
        ui.clip_disable();
        // hack to fix alignment of bottom border
        background.h -= ui.screen().h / ui.gfx.screen_height() as f32;
        background.draw_outline(ui.gfx, ColorRgba::new(0.7, 0.7, 0.7, 1.0));
    }
}

/// `std::clamp` on `CFixedTime`.
fn cpp_clamp_fixed(v: FixedTime, lo: FixedTime, hi: FixedTime) -> FixedTime {
    if v < lo {
        lo
    } else if hi < v {
        hi
    } else {
        v
    }
}

const TOOLTIP_MARGIN: f32 = 5.0;
const TOOLTIP_FONT_SIZE: f32 = 10.0;

impl Editor {
    fn tooltip_text_width(ui: &mut UiCtx<'_>, text: &str) -> f32 {
        ui.text
            .text_width(ui.gfx, TOOLTIP_FONT_SIZE, text, None, -1.0, 0)
    }

    /// `RenderPointTimeTooltip`.
    fn render_point_time_tooltip(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: UiRect,
        point_index: usize,
        env: &EnvelopeRef,
    ) {
        assert!(
            !self.map().selected_envelope_points.is_empty(),
            "Envelope time tooltip without selected envelope points"
        );

        let e = env.borrow();
        let time = e.points[point_index].point.time;
        let mut selected_channels_count = 0i64;
        let mut selected_values_sum = 0i64;
        for &(si, sc) in &self.map().selected_envelope_points {
            if point_index as i32 != si {
                continue;
            }
            selected_channels_count += 1;
            selected_values_sum += e.points[si as usize].point.values[sc as usize] as i64;
        }

        let time_label = format!("{:.3}s", time.as_seconds());
        let time_width = Self::tooltip_text_width(ui, &time_label);

        let mut tooltip_rect = UiRect::new(
            self.envelope_to_screen_x(&view, time.as_seconds()),
            self.envelope_to_screen_y(
                &view,
                fx2f((selected_values_sum / selected_channels_count) as i32),
            ),
            time_width + 2.0 * TOOLTIP_MARGIN,
            TOOLTIP_FONT_SIZE + 2.0 * TOOLTIP_MARGIN,
        );
        Self::render_env_tooltip(ui, &mut tooltip_rect, view);

        ui.label(&tooltip_rect, &time_label, TOOLTIP_FONT_SIZE, TEXTALIGN_ML);
    }

    /// `RenderPointValueTooltip`.
    fn render_point_value_tooltip(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: UiRect,
        point_index: usize,
        env: &EnvelopeRef,
    ) {
        assert!(
            !self.map().selected_envelope_points.is_empty(),
            "Envelope value tooltip without selected envelope points"
        );

        let e = env.borrow();
        let mut channel_selected = [false; 4];
        let mut selected_channels_count = 0i64;
        let mut value_labels: [String; 4] = Default::default();
        let mut max_value_width = -1.0f32;
        let mut selected_values_sum = 0i64;
        for &(si, sc) in &self.map().selected_envelope_points {
            if point_index as i32 != si {
                continue;
            }

            channel_selected[sc as usize] = true;
            selected_channels_count += 1;

            value_labels[sc as usize] = format!(
                "{:.3}",
                fx2f(e.points[si as usize].point.values[sc as usize])
            );

            let width = Self::tooltip_text_width(ui, &value_labels[sc as usize]);
            max_value_width = cpp_max(max_value_width, width);
            selected_values_sum += e.points[si as usize].point.values[sc as usize] as i64;
        }
        assert!(
            selected_channels_count > 0,
            "Envelope value tooltip without selected channel"
        );

        const MAX_CHANNEL_WIDTH: f32 = 12.0;
        let mut tooltip_rect = UiRect::new(
            self.envelope_to_screen_x(&view, e.points[point_index].point.time.as_seconds()),
            self.envelope_to_screen_y(
                &view,
                fx2f((selected_values_sum / selected_channels_count) as i32),
            ),
            MAX_CHANNEL_WIDTH + max_value_width + 3.0 * TOOLTIP_MARGIN,
            selected_channels_count as f32 * TOOLTIP_FONT_SIZE + 2.0 * TOOLTIP_MARGIN,
        );
        Self::render_env_tooltip(ui, &mut tooltip_rect, view);

        let channels = e.get_channels();
        for selected_channel in 0..channels as usize {
            if !channel_selected[selected_channel] {
                continue;
            }
            let row;
            (row, tooltip_rect) = tooltip_rect.h_split_top(TOOLTIP_FONT_SIZE);
            let (label, row) = row.v_split_left(MAX_CHANNEL_WIDTH);
            ui.label(
                &label,
                CHANNEL_NAMES[(channels - 1) as usize][selected_channel],
                TOOLTIP_FONT_SIZE,
                TEXTALIGN_ML,
            );
            let (_, label) = row.v_split_left(TOOLTIP_MARGIN);
            ui.label(
                &label,
                &value_labels[selected_channel],
                TOOLTIP_FONT_SIZE,
                TEXTALIGN_ML,
            );
        }
    }

    /// `RenderTangentTooltip`.
    #[allow(clippy::too_many_arguments)]
    fn render_tangent_tooltip(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: UiRect,
        point_index: usize,
        channel: usize,
        time: FixedTime,
        value: i32,
        env: &EnvelopeRef,
    ) {
        let time_label = format!("{:.3}s", time.as_seconds());
        let value_label = format!("{:.3}", fx2f(value));

        let time_width = Self::tooltip_text_width(ui, &time_label);
        let value_width = Self::tooltip_text_width(ui, &value_label);

        let (pt, pv) = {
            let e = env.borrow();
            let p = &e.points[point_index];
            (p.point.time, p.point.values[channel])
        };
        let mut tooltip_rect = UiRect::new(
            self.envelope_to_screen_x(&view, (pt + time).as_seconds()),
            self.envelope_to_screen_y(&view, fx2f(pv.wrapping_add(value))),
            time_width + value_width + 3.0 * TOOLTIP_MARGIN,
            TOOLTIP_FONT_SIZE + 2.0 * TOOLTIP_MARGIN,
        );
        Self::render_env_tooltip(ui, &mut tooltip_rect, view);

        let (time_rect, rest) = tooltip_rect.v_split_left(time_width);
        let (_, rest) = rest.v_split_left(TOOLTIP_MARGIN);
        let (value_rect, _) = rest.v_split_left(value_width);
        ui.label(&time_rect, &time_label, TOOLTIP_FONT_SIZE, TEXTALIGN_ML);
        ui.label(&value_rect, &value_label, TOOLTIP_FONT_SIZE, TEXTALIGN_ML);
    }

    /// `RenderScaleTooltip`.
    fn render_scale_tooltip(&mut self, ui: &mut UiCtx<'_>, view: UiRect, env: &EnvelopeRef) {
        assert!(
            !self.map().selected_envelope_points.is_empty(),
            "Envelope scale tooltip without selected envelope points"
        );

        let e = env.borrow();
        let mut selected_times_sum = 0i64;
        let mut selected_values_sum = 0i64;
        for &(si, sc) in &self.map().selected_envelope_points {
            selected_times_sum += e.points[si as usize].point.time.get_internal() as i64;
            selected_values_sum += e.points[si as usize].point.values[sc as usize] as i64;
        }

        let time_label = format!("Time ×{:.3}", self.envelope_editor.scale_factor.x);
        let value_label = format!("Value ×{:.3}", self.envelope_editor.scale_factor.y);

        let time_width = Self::tooltip_text_width(ui, &time_label);
        let value_width = Self::tooltip_text_width(ui, &value_label);

        let n = self.map().selected_envelope_points.len() as i64;
        let mut tooltip_rect = UiRect::new(
            self.envelope_to_screen_x(
                &view,
                FixedTime((selected_times_sum / n) as i32).as_seconds(),
            ),
            self.envelope_to_screen_y(&view, fx2f((selected_values_sum / n) as i32)),
            cpp_max(time_width, value_width) + 2.0 * TOOLTIP_MARGIN,
            2.0 * TOOLTIP_FONT_SIZE + 2.0 * TOOLTIP_MARGIN,
        );
        Self::render_env_tooltip(ui, &mut tooltip_rect, view);

        let (time_rect, value_rect) = tooltip_rect.h_split_top(TOOLTIP_FONT_SIZE);
        ui.label(&time_rect, &time_label, TOOLTIP_FONT_SIZE, TEXTALIGN_ML);
        ui.label(&value_rect, &value_label, TOOLTIP_FONT_SIZE, TEXTALIGN_ML);
    }

    /// `RenderTimebarTooltip`.
    fn render_timebar_tooltip(&mut self, ui: &mut UiCtx<'_>, view: UiRect, env: &EnvelopeRef) {
        let ev = self.map().ed.envelope_evaluator;
        let time = ev.animate_time * ev.animate_speed;
        let looped_time = time % env.borrow().end_time();
        let current_timebar_x = self.envelope_to_screen_x(&view, time);
        let looped_timebar_x = self.envelope_to_screen_x(&view, looped_time);
        let lo = view.x + TOOLTIP_MARGIN;
        let hi = view.x + view.w - TOOLTIP_MARGIN;
        let tooltip_timebar_x =
            if in_range(current_timebar_x, lo, hi) || !in_range(looped_timebar_x, lo, hi) {
                current_timebar_x
            } else {
                looped_timebar_x
            };

        let time_label = format!("{time:.3}s");
        let time_width = Self::tooltip_text_width(ui, &time_label);

        let mut tooltip_rect = UiRect::new(
            tooltip_timebar_x,
            ui.mouse_y(),
            time_width + 2.0 * TOOLTIP_MARGIN,
            TOOLTIP_FONT_SIZE + 2.0 * TOOLTIP_MARGIN,
        );
        Self::render_env_tooltip(ui, &mut tooltip_rect, view);

        ui.label(&tooltip_rect, &time_label, TOOLTIP_FONT_SIZE, TEXTALIGN_ML);
    }

    /// `RenderTooltip`.
    fn render_env_tooltip(ui: &mut UiCtx<'_>, tooltip_rect: &mut UiRect, boundary: UiRect) {
        tooltip_rect.y -= tooltip_rect.h / 2.0;

        const OFFSET_X: f32 = 10.0;
        if tooltip_rect.x + OFFSET_X < boundary.x + TOOLTIP_MARGIN {
            tooltip_rect.x = boundary.x + TOOLTIP_MARGIN;
        } else if tooltip_rect.x + OFFSET_X + tooltip_rect.w
            > boundary.x + boundary.w - TOOLTIP_MARGIN
        {
            tooltip_rect.x = cpp_clamp(
                tooltip_rect.x - OFFSET_X - tooltip_rect.w,
                boundary.x + TOOLTIP_MARGIN,
                boundary.x + boundary.w - TOOLTIP_MARGIN - tooltip_rect.w,
            );
        } else {
            tooltip_rect.x += OFFSET_X;
        }

        if tooltip_rect.y < boundary.y + TOOLTIP_MARGIN {
            tooltip_rect.y = boundary.y + TOOLTIP_MARGIN;
        } else if tooltip_rect.y + tooltip_rect.h > boundary.y + boundary.h - TOOLTIP_MARGIN {
            tooltip_rect.y = cpp_max(
                boundary.y + boundary.h - TOOLTIP_MARGIN - tooltip_rect.h,
                boundary.y + TOOLTIP_MARGIN,
            );
        }

        tooltip_rect.draw(
            ui.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.25),
            Corners::ALL,
            3.0,
        );
        *tooltip_rect = tooltip_rect.margin(TOOLTIP_MARGIN);
    }

    /// `UpdateHotEnvelopeObject`.
    fn update_hot_envelope_object(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: &UiRect,
        env: &EnvelopeRef,
        active_channels: i32,
    ) {
        if !ui.mouse_inside(view) {
            return;
        }

        let mouse_pos = ui.mouse_pos();

        let mut min_dist = 200.0f32;
        let mut min_point_id: Option<UiId> = None;

        let mut update_minimum = |position: Vec2, id: UiId| {
            let curr_dist = distance_squared(position, mouse_pos);
            if curr_dist < min_dist {
                min_dist = curr_dist;
                min_point_id = Some(id);
            }
        };

        let e = env.borrow();
        let n = e.points.len();
        for i in 0..n {
            for c in (0..e.get_channels() as usize).rev() {
                if active_channels & (1 << c) == 0 {
                    continue;
                }
                let p = &e.points[i];

                if i > 0 && e.points[i - 1].point.curvetype == CURVETYPE_BEZIER {
                    let position = Vec2::new(
                        self.envelope_to_screen_x(
                            view,
                            (p.point.time + p.bezier.in_tangent_delta_x[c]).as_seconds(),
                        ),
                        self.envelope_to_screen_y(
                            view,
                            fx2f(p.point.values[c].wrapping_add(p.bezier.in_tangent_delta_y[c])),
                        ),
                    );
                    update_minimum(position, tangent_in_id(&e, i, c));
                }

                if i + 1 < n && p.point.curvetype == CURVETYPE_BEZIER {
                    let position = Vec2::new(
                        self.envelope_to_screen_x(
                            view,
                            (p.point.time + p.bezier.out_tangent_delta_x[c]).as_seconds(),
                        ),
                        self.envelope_to_screen_y(
                            view,
                            fx2f(p.point.values[c].wrapping_add(p.bezier.out_tangent_delta_y[c])),
                        ),
                    );
                    update_minimum(position, tangent_out_id(&e, i, c));
                }

                let position = Vec2::new(
                    self.envelope_to_screen_x(view, p.point.time.as_seconds()),
                    self.envelope_to_screen_y(view, fx2f(p.point.values[c])),
                );
                update_minimum(position, point_id(&e, i, c));
            }
        }

        if let Some(id) = min_point_id {
            ui.set_hot_item(Some(id));
        } else if !self.map().ed.envelope_evaluator.animate {
            let ev = self.map().ed.envelope_evaluator;
            let time = ev.animate_time * ev.animate_speed;
            let looped_time = time % e.end_time();
            if (self.envelope_to_screen_x(view, time) - mouse_pos.x).abs() < 20.0
                || (self.envelope_to_screen_x(view, looped_time) - mouse_pos.x).abs() < 20.0
            {
                ui.set_hot_item(Some(timebar_id()));
            }
        }
    }

    /// `ZoomAdaptOffsetX`.
    fn zoom_adapt_offset_x(&mut self, ui: &UiCtx<'_>, zoom_factor: f32, view: &UiRect) {
        let pos_x = if self.config().ed_zoom_target != 0 {
            (ui.mouse_x() - view.x) / view.w
        } else {
            0.5
        };
        let s = self.env_state_mut();
        s.offset.x = pos_x - (pos_x - s.offset.x) * zoom_factor;
    }

    /// `UpdateZoomEnvelopeX`.
    fn update_zoom_envelope_x(&mut self, ui: &UiCtx<'_>, view: &UiRect) {
        let now = self.global_time();
        let old_zoom = self.env_state().zoom_x.value();
        if self.env_state_mut().zoom_x.update_value(now) {
            let factor = old_zoom / self.env_state().zoom_x.value();
            self.zoom_adapt_offset_x(ui, factor, view);
        }
    }

    /// `ZoomAdaptOffsetY`.
    fn zoom_adapt_offset_y(&mut self, ui: &UiCtx<'_>, zoom_factor: f32, view: &UiRect) {
        let pos_y = if self.config().ed_zoom_target != 0 {
            1.0 - (ui.mouse_y() - view.y) / view.h
        } else {
            0.5
        };
        let s = self.env_state_mut();
        s.offset.y = pos_y - (pos_y - s.offset.y) * zoom_factor;
    }

    /// `UpdateZoomEnvelopeY`.
    fn update_zoom_envelope_y(&mut self, ui: &UiCtx<'_>, view: &UiRect) {
        let now = self.global_time();
        let old_zoom = self.env_state().zoom_y.value();
        if self.env_state_mut().zoom_y.update_value(now) {
            let factor = old_zoom / self.env_state().zoom_y.value();
            self.zoom_adapt_offset_y(ui, factor, view);
        }
    }

    /// `ResetZoomEnvelope`.
    fn reset_zoom_envelope(&mut self, env: &EnvelopeRef, active_channels: i32) {
        let (bottom, top) = env.borrow().get_value_range(active_channels);
        let end_time = env.borrow().end_time();
        let value_range = (top - bottom).abs();
        let s = self.env_state_mut();

        if value_range < s.zoom_y.min_value() {
            // Set view to some sane default if range is too small
            s.offset.y =
                0.5 - value_range / s.zoom_y.min_value() / 2.0 - bottom / s.zoom_y.min_value();
            let v = s.zoom_y.min_value();
            s.zoom_y.set_value_instant(v);
        } else if value_range > s.zoom_y.max_value() {
            s.offset.y = -bottom / s.zoom_y.max_value();
            let v = s.zoom_y.max_value();
            s.zoom_y.set_value_instant(v);
        } else {
            // calculate biggest possible spacing
            let spacing_factor = cpp_min(1.25, s.zoom_y.max_value() / value_range);
            s.zoom_y.set_value_instant(spacing_factor * value_range);
            let space = 1.0 / spacing_factor;
            let spacing = (1.0 - space) / 2.0;

            if (top >= 0.0 && bottom >= 0.0) || (top <= 0.0 && bottom <= 0.0) {
                s.offset.y = spacing - bottom / s.zoom_y.value();
            } else {
                s.offset.y = spacing + space * bottom.abs() / value_range;
            }
        }

        if end_time < s.zoom_x.min_value() {
            s.offset.x = 0.5 - end_time / s.zoom_x.min_value();
            let v = s.zoom_x.min_value();
            s.zoom_x.set_value_instant(v);
        } else if end_time > s.zoom_x.max_value() {
            s.offset.x = 0.0;
            let v = s.zoom_x.max_value();
            s.zoom_x.set_value_instant(v);
        } else {
            let spacing_factor = cpp_min(1.25, s.zoom_x.max_value() / end_time);
            s.zoom_x.set_value_instant(spacing_factor * end_time);
            let space = 1.0 / spacing_factor;
            let spacing = (1.0 - space) / 2.0;
            s.offset.x = spacing;
        }
    }

    /// `ScreenToEnvelopeX`.
    fn screen_to_envelope_x(&self, view: &UiRect, x: f32) -> f32 {
        let s = self.env_state();
        (x - view.x - view.w * s.offset.x) / view.w * s.zoom_x.value()
    }

    /// `EnvelopeToScreenX`.
    fn envelope_to_screen_x(&self, view: &UiRect, x: f32) -> f32 {
        let s = self.env_state();
        view.x + view.w * s.offset.x + x / s.zoom_x.value() * view.w
    }

    /// `ScreenToEnvelopeY`.
    fn screen_to_envelope_y(&self, view: &UiRect, y: f32) -> f32 {
        let s = self.env_state();
        (view.h - y + view.y) / view.h * s.zoom_y.value() - s.offset.y * s.zoom_y.value()
    }

    /// `EnvelopeToScreenY`.
    fn envelope_to_screen_y(&self, view: &UiRect, y: f32) -> f32 {
        let s = self.env_state();
        view.y + view.h - y / s.zoom_y.value() * view.h - s.offset.y * view.h
    }

    /// `ScreenToEnvelopeDeltaX`.
    fn screen_to_envelope_delta_x(&self, ui: &mut UiCtx<'_>, view: &UiRect, delta_x: f32) -> f32 {
        let screen_w = ui.screen().w;
        delta_x / ui.gfx.screen_width() as f32 * screen_w / view.w * self.env_state().zoom_x.value()
    }

    /// `ScreenToEnvelopeDeltaY`.
    fn screen_to_envelope_delta_y(&self, ui: &mut UiCtx<'_>, view: &UiRect, delta_y: f32) -> f32 {
        let screen_h = ui.screen().h;
        delta_y / ui.gfx.screen_height() as f32 * screen_h / view.h
            * self.env_state().zoom_y.value()
    }

    /// `RemoveTimeOffsetEnvelope`.
    fn remove_time_offset_envelope(&mut self, env: &EnvelopeRef) {
        let time_offset = {
            let mut e = env.borrow_mut();
            let time_offset = e.points[0].point.time;
            for point in &mut e.points {
                point.point.time -= time_offset;
            }
            time_offset
        };

        let s = self.env_state_mut();
        s.offset.x += time_offset.as_seconds() / s.zoom_x.value();
    }
}

// ---------------------------------------------------------------------------
// Popups

impl Editor {
    /// `CPopupEnvelopePoint::Render`.
    fn popup_envelope_point(
        &mut self,
        ui: &mut UiCtx<'_>,
        mut view: UiRect,
        _active: bool,
    ) -> PopupResult {
        let selected_envelope = self.map().selected_envelope;
        if selected_envelope < 0 || selected_envelope >= self.map().envelopes.len() as i32 {
            return PopupResult::CloseCurrent;
        }

        const ROW_HEIGHT: f32 = 12.0;
        let mut row;
        let mut label;
        let mut edit_box;

        self.active_envelope_preview = EnvelopePreview::Selected;

        let env = self.envelope_at(selected_envelope);
        let channels = env.borrow().get_channels();

        if channels == 4 && !self.map().is_tangent_selected() {
            (row, view) = view.h_split_top(ROW_HEIGHT);
            (_, view) = view.h_split_top(4.0);
            (label, row) = row.v_split_left(60.0);
            (_, edit_box) = row.v_split_left(10.0);
            ui.label(&label, "Color:", ROW_HEIGHT - 2.0, TEXTALIGN_ML);

            let selected_index = self.map().selected_envelope_points[0].0 as usize;
            let color = color_of(env.borrow().points[selected_index].point.color_value());
            let button_id = self.envelope_editor.popup_point.color_picker_button_id;
            if let Some((new_color, state)) =
                self.do_color_picker_button(ui, button_id, &edit_box, color)
            {
                // SetColor
                if !(color == new_color && state == EditState::Editing) {
                    if state == EditState::Start || state == EditState::OneGo {
                        let values = env.borrow().points[selected_index].point.values;
                        self.envelope_editor.popup_point.values = values;
                    }

                    env.borrow_mut().points[selected_index]
                        .point
                        .set_color_value([new_color.r, new_color.g, new_color.b, new_color.a]);

                    if state == EditState::End || state == EditState::OneGo {
                        let new_values = [new_color.r, new_color.g, new_color.b, new_color.a];
                        let mut actions: Vec<ActionBox> = Vec::new();
                        for channel in 0..4 {
                            actions.push(Box::new(ActionEnvelopeEditPoint::new(
                                selected_envelope,
                                selected_index as i32,
                                channel as i32,
                                EnvelopeEditPointType::Value,
                                self.envelope_editor.popup_point.values[channel],
                                f2fx(new_values[channel]),
                            )));
                        }

                        let text = format!(
                            "Edit color of point {selected_index} of envelope {selected_envelope}"
                        );
                        self.record_action(
                            HistoryType::Envelope,
                            Box::new(ActionBulk::new(actions, Some(&text), false)),
                        );
                    }

                    self.map_mut().update_env_point_info = true;
                    self.map().on_modify();
                }
            }
        }

        let pp = &self.envelope_editor.popup_point;
        let value_input = pp.value_input.0.clone();
        let time_input = pp.time_input.0.clone();

        if self.map().update_env_point_info {
            self.map_mut().update_env_point_info = false;

            let (current_time, current_value) = self.map().selected_envelope_time_and_value();

            // update displayed text
            let pp = &mut self.envelope_editor.popup_point;
            pp.value_input.set_float(fx2f(current_value));
            pp.time_input.set_float(current_time.as_seconds());

            pp.current_time = pp.time_input.float();
            pp.current_value = pp.value_input.float();
        }

        (row, view) = view.h_split_top(ROW_HEIGHT);
        (label, row) = row.v_split_left(60.0);
        (_, edit_box) = row.v_split_left(10.0);
        ui.label(&label, "Value:", ROW_HEIGHT - 2.0, TEXTALIGN_ML);
        self.do_edit_box(
            ui,
            &value_input,
            &edit_box,
            ROW_HEIGHT - 2.0,
            Corners::ALL,
            Some("The value of the selected envelope point."),
            &[],
        );

        (_, view) = view.h_split_top(4.0);
        (row, view) = view.h_split_top(ROW_HEIGHT);
        (label, row) = row.v_split_left(60.0);
        (_, edit_box) = row.v_split_left(10.0);
        ui.label(&label, "Time (in s):", ROW_HEIGHT - 2.0, TEXTALIGN_ML);
        self.do_edit_box(
            ui,
            &time_input,
            &edit_box,
            ROW_HEIGHT - 2.0,
            Corners::ALL,
            Some("The time of the selected envelope point."),
            &[],
        );

        if ui.input.key_is_pressed(KEY_RETURN) || ui.input.key_is_pressed(KEY_KP_ENTER) {
            let pp = &self.envelope_editor.popup_point;
            let mut current_time = pp.time_input.float();
            let current_value = pp.value_input.float();
            if !((current_time - pp.current_time).abs() < 0.0001
                && (current_value - pp.current_value).abs() < 0.0001)
            {
                let (old_time, old_value) = self.map().selected_envelope_time_and_value();

                if self.map().is_tangent_in_selected() {
                    let (si, sc) = self.map().selected_tangent_in_point;
                    let action = ActionEditEnvelopePointValue::new(
                        selected_envelope,
                        si,
                        sc,
                        EnvelopePointValueType::TangentIn,
                        old_time,
                        old_value,
                        FixedTime::from_seconds(current_time),
                        f2fx(current_value),
                    );
                    self.execute_action(HistoryType::Envelope, Box::new(action), None);
                    let e = env.borrow();
                    let p = &e.points[si as usize];
                    current_time =
                        (p.point.time + p.bezier.in_tangent_delta_x[sc as usize]).as_seconds();
                } else if self.map().is_tangent_out_selected() {
                    let (si, sc) = self.map().selected_tangent_out_point;
                    let action = ActionEditEnvelopePointValue::new(
                        selected_envelope,
                        si,
                        sc,
                        EnvelopePointValueType::TangentOut,
                        old_time,
                        old_value,
                        FixedTime::from_seconds(current_time),
                        f2fx(current_value),
                    );
                    self.execute_action(HistoryType::Envelope, Box::new(action), None);
                    let e = env.borrow();
                    let p = &e.points[si as usize];
                    current_time =
                        (p.point.time + p.bezier.out_tangent_delta_x[sc as usize]).as_seconds();
                } else {
                    let (si, sc) = self.map().selected_envelope_points[0];
                    let action = ActionEditEnvelopePointValue::new(
                        selected_envelope,
                        si,
                        sc,
                        EnvelopePointValueType::Point,
                        old_time,
                        old_value,
                        FixedTime::from_seconds(current_time),
                        f2fx(current_value),
                    );
                    self.execute_action(HistoryType::Envelope, Box::new(action), None);

                    if si != 0 {
                        current_time = env.borrow().points[si as usize].point.time.as_seconds();
                    } else {
                        current_time = 0.0;
                        env.borrow_mut().points[si as usize].point.time = FixedTime(0);
                    }
                }

                let pp = &mut self.envelope_editor.popup_point;
                pp.time_input
                    .set_float(FixedTime::from_seconds(current_time).as_seconds());
                pp.value_input.set_float(fx2f(f2fx(current_value)));

                pp.current_time = pp.time_input.float();
                pp.current_value = pp.value_input.float();
            }
        }

        (_, view) = view.h_split_top(6.0);
        (row, _) = view.h_split_top(ROW_HEIGHT);
        let tangent_selected = self.map().is_tangent_selected();
        let button_text = if tangent_selected { "Reset" } else { "Delete" };
        let tooltip = if tangent_selected {
            "Reset tangent point to default value."
        } else {
            "Delete current envelope point in all channels."
        };
        if self.do_button_editor(
            ui,
            self.envelope_editor.popup_point.delete_button_id,
            button_text,
            0,
            &row,
            BUTTONFLAG_LEFT,
            Some(tooltip),
        ) != 0
        {
            if self.map().is_tangent_in_selected() {
                let (si, sc) = self.map().selected_tangent_in_point;
                let (old_time, old_value) = self.map().selected_envelope_time_and_value();
                let action = ActionEditEnvelopePointValue::reset_tangent(
                    selected_envelope,
                    si,
                    sc,
                    true,
                    old_time,
                    old_value,
                );
                self.execute_action(HistoryType::Envelope, Box::new(action), None);
            } else if self.map().is_tangent_out_selected() {
                let (si, sc) = self.map().selected_tangent_out_point;
                let (old_time, old_value) = self.map().selected_envelope_time_and_value();
                let action = ActionEditEnvelopePointValue::reset_tangent(
                    selected_envelope,
                    si,
                    sc,
                    false,
                    old_time,
                    old_value,
                );
                self.execute_action(HistoryType::Envelope, Box::new(action), None);
            } else {
                let (si, _) = self.map().selected_envelope_points[0];
                let action = ActionDeleteEnvelopePoint::new(self.map(), selected_envelope, si);
                self.execute_action(HistoryType::Envelope, Box::new(action), None);
            }

            return PopupResult::CloseCurrent;
        }

        PopupResult::KeepOpen
    }

    /// `CPopupEnvelopePointMulti::Render`.
    fn popup_envelope_point_multi(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: UiRect,
        _active: bool,
    ) -> PopupResult {
        let (project_onto_button, _) = view.h_split_top(14.0);
        if self.do_button_menu_item(
            ui,
            self.envelope_editor.project_onto_button_id,
            "Project onto",
            0,
            &project_onto_button,
            BUTTONFLAG_LEFT,
            Some("Project all selected envelopes onto the curve between the first and last selected envelope."),
        ) != 0
        {
            let (x, y) = (ui.mouse_x(), ui.mouse_y());
            ui.do_popup_menu(
                self.envelope_editor.popup_point_curve_type_id,
                x,
                y,
                80.0,
                80.0,
                editor_popup(Editor::popup_envelope_point_curve_type),
                PopupMenuProperties::default(),
            );
        }

        PopupResult::KeepOpen
    }

    /// `CPopupEnvelopePointCurveType::Render`.
    fn popup_envelope_point_curve_type(
        &mut self,
        ui: &mut UiCtx<'_>,
        mut view: UiRect,
        _active: bool,
    ) -> PopupResult {
        let mut selected_curve_type = -1;
        for type_ in 0..=CURVETYPE_SMOOTH {
            let button;
            (button, view) = view.h_split_top(14.0);
            if self.do_button_menu_item(
                ui,
                self.envelope_editor.point_curve_type_button_ids[type_ as usize],
                CURVE_TYPE_NAMES[type_ as usize],
                0,
                &button,
                BUTTONFLAG_LEFT,
                None,
            ) != 0
            {
                selected_curve_type = type_;
            }
        }
        if selected_curve_type < 0 {
            return PopupResult::KeepOpen;
        }

        let selected_envelope = self.map().selected_envelope;
        let env = self.envelope_at(selected_envelope);
        let selected = self.map().selected_envelope_points.clone();
        let mut actions: Vec<ActionBox> = Vec::new();
        let channels = env.borrow().get_channels();
        for channel in 0..channels {
            let mut first_selected_index = env.borrow().points.len() as i32;
            let mut last_selected_index = -1;
            for &(si, sc) in &selected {
                if sc == channel {
                    first_selected_index = first_selected_index.min(si);
                    last_selected_index = last_selected_index.max(si);
                }
            }

            if first_selected_index < env.borrow().points.len() as i32
                && last_selected_index >= 0
                && first_selected_index != last_selected_index
            {
                let mut e = env.borrow_mut();
                let first_point = e.points[first_selected_index as usize].point;
                let last_point = e.points[last_selected_index as usize].point;

                let mut helper = Envelope::with_channels(1);
                helper.add_point(
                    first_point.time,
                    [first_point.values[channel as usize], 0, 0, 0],
                );
                helper.add_point(
                    last_point.time,
                    [last_point.values[channel as usize], 0, 0, 0],
                );
                helper.points[0].point.curvetype = selected_curve_type;

                for &(si, sc) in &selected {
                    if sc == channel && si != first_selected_index && si != last_selected_index {
                        let current_point = &mut e.points[si as usize].point;
                        let mut ch = ColorRgba::new(0.0, 0.0, 0.0, 0.0);
                        helper.eval(current_point.time.as_seconds(), &mut ch, 1);
                        let prev_value = current_point.values[channel as usize];
                        current_point.values[channel as usize] = f2fx(ch.r);
                        actions.push(Box::new(ActionEnvelopeEditPoint::new(
                            selected_envelope,
                            si,
                            sc,
                            EnvelopeEditPointType::Value,
                            prev_value,
                            current_point.values[channel as usize],
                        )));
                    }
                }
            }
        }

        if !actions.is_empty() {
            self.record_action(
                HistoryType::Envelope,
                Box::new(ActionBulk::new(actions, Some("Project points"), false)),
            );
        }

        self.map().on_modify();
        PopupResult::CloseCurrent
    }

    /// `CPopupEnvelopeCurveType::Render`.
    fn popup_envelope_curve_type(
        &mut self,
        ui: &mut UiCtx<'_>,
        mut view: UiRect,
        _active: bool,
    ) -> PopupResult {
        let selected_envelope = self.map().selected_envelope;
        if selected_envelope < 0 || selected_envelope >= self.map().envelopes.len() as i32 {
            return PopupResult::CloseCurrent;
        }
        let env = self.envelope_at(selected_envelope);

        let selected_point = self.envelope_editor.popup_curve_type_selected_point;
        if selected_point < 0 || selected_point >= env.borrow().points.len() as i32 {
            return PopupResult::CloseCurrent;
        }

        for type_ in 0..NUM_CURVETYPES {
            let button;
            (button, view) = view.h_split_top(14.0);

            let curvetype = env.borrow().points[selected_point as usize].point.curvetype;
            if self.do_button_menu_item(
                ui,
                self.envelope_editor.curve_type_button_ids[type_ as usize],
                CURVE_TYPE_NAMES[type_ as usize],
                i32::from(type_ == curvetype),
                &button,
                BUTTONFLAG_LEFT,
                None,
            ) != 0
            {
                let prev_curve = curvetype;
                if prev_curve != type_ {
                    env.borrow_mut().points[selected_point as usize]
                        .point
                        .curvetype = type_;
                    let action = ActionEnvelopeEditPoint::new(
                        selected_envelope,
                        selected_point,
                        0,
                        EnvelopeEditPointType::CurveType,
                        prev_curve,
                        type_,
                    );
                    self.record_action(HistoryType::Envelope, Box::new(action));
                    self.map().on_modify();
                    return PopupResult::CloseCurrent;
                }
            }
        }

        PopupResult::KeepOpen
    }
}

// ---------------------------------------------------------------------------
// CEditor::DoQuadEnvelopes, DoQuadEnvPoint

/// `round_to_int`.
fn round_to_int(f: f32) -> i32 {
    if f > 0.0 {
        (f + 0.5) as i32
    } else {
        (f - 0.5) as i32
    }
}

impl Editor {
    /// `DoQuadEnvelopes`.
    pub(crate) fn do_quad_envelopes(&mut self, ui: &mut UiCtx<'_>, layer: &LayerRef) {
        let (quads, image) = {
            let l = layer.borrow();
            let q = l.quads().unwrap();
            (q.quads.clone(), q.image)
        };
        if quads.is_empty() {
            return;
        }

        let mut quads_with_envelopes: Vec<(usize, renet_map::mapitems::Quad, EnvelopeRef)> =
            Vec::with_capacity(quads.len());
        for (index, quad) in quads.iter().enumerate() {
            if self.active_envelope_preview != EnvelopePreview::All
                && !(self.active_envelope_preview == EnvelopePreview::Selected
                    && quad.pos_env == self.map().selected_envelope)
            {
                continue;
            }
            if quad.pos_env < 0
                || quad.pos_env >= self.map().envelopes.len() as i32
                || self.map().envelopes[quad.pos_env as usize]
                    .borrow()
                    .points
                    .is_empty()
            {
                continue;
            }
            quads_with_envelopes.push((index, *quad, self.envelope_at(quad.pos_env)));
        }
        if quads_with_envelopes.is_empty() {
            return;
        }

        {
            let map = self.map();
            if let Some(group) = map.selected_group() {
                map.group_map_screen(ui.gfx, &group.borrow());
            }
        }

        // Draw lines between points
        ui.gfx.texture_clear();
        let mut batch = LineItemBatch::default();
        ui.gfx.lines_batch_begin(&mut batch);
        ui.gfx.set_color(ColorRgba::new(0.0, 1.0, 1.0, 0.75));
        for (_, quad, envelope) in &quads_with_envelopes {
            let env = envelope.borrow();
            if env.points.len() < 2 {
                continue;
            }

            let pivot = Vec2::new(fx2f(quad.points[4].x), fx2f(quad.points[4].y));

            for point_index in 0..=env.points.len() as i32 - 2 {
                let point_start = &env.points[point_index as usize];
                let point_end = &env.points[point_index as usize + 1];
                let point_start_time = point_start.point.time.as_seconds();
                let point_end_time = point_end.point.time.as_seconds();
                let time_range = point_end_time - point_start_time;

                let steps = if point_start.point.curvetype == CURVETYPE_BEZIER {
                    round_to_int(time_range * 10.0).clamp(50, 150)
                } else {
                    1
                };
                let mut start_position = color_of(point_start.point.color_value());
                for step in 1..=steps {
                    let end_position = if step == steps {
                        color_of(point_end.point.color_value())
                    } else {
                        let section_end_time =
                            point_start_time + time_range * (step as f32 / steps as f32);
                        let mut c = ColorRgba::new(0.0, 0.0, 0.0, 0.0);
                        env.eval(section_end_time, &mut c, 2);
                        c
                    };

                    let item = LineItem::new(
                        pivot.x + start_position.r,
                        pivot.y + start_position.g,
                        pivot.x + end_position.r,
                        pivot.y + end_position.g,
                    );
                    ui.gfx.lines_batch_draw(&mut batch, &[item]);

                    start_position = end_position;
                }
            }
        }
        ui.gfx.lines_batch_end(&mut batch);

        // Draw quads at points
        if image >= 0 && image < self.map().images.len() as i32 {
            let texture = self.map().images[image as usize].borrow().texture;
            ui.gfx.texture_set(texture);
        } else {
            ui.gfx.texture_clear();
        }
        ui.gfx.quads_begin();
        for (_, quad, envelope) in &quads_with_envelopes {
            let env = envelope.borrow();
            for (point_index, env_point) in env.points.iter().enumerate() {
                let offset = Vec2::new(
                    fx2f(env_point.point.values[0]),
                    fx2f(env_point.point.values[1]),
                );
                let rotation = fx2f(env_point.point.values[2]) / 180.0 * std::f32::consts::PI;

                let highlighted = {
                    let m = self.map();
                    (m.selected_quad_envelope == quad.pos_env
                        && m.selected_quad_envelope_point == point_index as i32)
                        || (self.envelope_editor.is_point_operation_active()
                            && m.selected_envelope == quad.pos_env
                            && m.is_env_point_selected(point_index as i32))
                };
                let alpha = if highlighted { 0.65 } else { 0.35 };
                let col = |c: &renet_map::mapitems::Color| {
                    let f = 1.0 / 255.0;
                    ColorRgba::new(
                        c.r as f32 * f,
                        c.g as f32 * f,
                        c.b as f32 * f,
                        c.a as f32 * f * alpha,
                    )
                };
                ui.gfx.set_color4(
                    col(&quad.colors[0]),
                    col(&quad.colors[1]),
                    col(&quad.colors[3]),
                    col(&quad.colors[2]),
                );

                let mut points = [
                    quad.points[0],
                    quad.points[1],
                    quad.points[2],
                    quad.points[3],
                ];
                if rotation != 0.0 {
                    renet_map::mapitems::rotate_points(&quad.points[4], &mut points, rotation);
                }

                let t = &quad.texcoords;
                ui.gfx.quads_set_subset_free(
                    fx2f(t[0].x),
                    fx2f(t[0].y),
                    fx2f(t[1].x),
                    fx2f(t[1].y),
                    fx2f(t[2].x),
                    fx2f(t[2].y),
                    fx2f(t[3].x),
                    fx2f(t[3].y),
                    -1,
                );

                ui.gfx.quads_draw_freeform(&[FreeformItem::new(
                    fx2f(points[0].x) + offset.x,
                    fx2f(points[0].y) + offset.y,
                    fx2f(points[1].x) + offset.x,
                    fx2f(points[1].y) + offset.y,
                    fx2f(points[2].x) + offset.x,
                    fx2f(points[2].y) + offset.y,
                    fx2f(points[3].x) + offset.x,
                    fx2f(points[3].y) + offset.y,
                )]);
            }
        }
        ui.gfx.quads_end();

        // Draw quad envelope point handles
        ui.gfx.texture_clear();
        ui.gfx.quads_begin();
        for (quad_index, quad, envelope) in &quads_with_envelopes {
            let n = envelope.borrow().points.len();
            for point_index in 0..n {
                self.do_quad_env_point(ui, quad, envelope, *quad_index as i32, point_index);
            }
        }
        ui.gfx.quads_end();
    }

    /// `DoQuadEnvPoint`.
    fn do_quad_env_point(
        &mut self,
        ui: &mut UiCtx<'_>,
        quad: &renet_map::mapitems::Quad,
        envelope: &EnvelopeRef,
        quad_index: i32,
        point_index: usize,
    ) {
        let (center, id) = {
            let env = envelope.borrow();
            let p = &env.points[point_index];
            (
                Vec2::new(
                    fx2f(quad.points[4].x) + fx2f(p.point.values[0]),
                    fx2f(quad.points[4].y) + fx2f(p.point.values[1]),
                ),
                UiId::of(p),
            )
        };
        let ignore_grid = ui.input.alt_is_pressed();
        let current_quad = self.map().current_quad_index == quad_index;

        if ui.check_active_item(id) && current_quad {
            let delta = self.map().ed.map_view.mouse_delta_world;
            if delta.x != 0.0 || delta.y != 0.0 {
                if self.quad_envelope_point_operation == QuadEnvelopePointOperation::Move {
                    let mut pos = self.mouse_world_pos();
                    if self.map_grid_is_enabled() && !ignore_grid {
                        self.map_grid_snap_to_grid(&mut pos);
                    }
                    let mut env = envelope.borrow_mut();
                    let p = &mut env.points[point_index];
                    p.point.values[0] = f2fx(pos.x).wrapping_sub(quad.points[4].x);
                    p.point.values[1] = f2fx(pos.y).wrapping_sub(quad.points[4].y);
                } else if self.quad_envelope_point_operation == QuadEnvelopePointOperation::Rotate {
                    let mut env = envelope.borrow_mut();
                    let v = &mut env.points[point_index].point.values[2];
                    *v = (*v as f32 + 10.0 * ui.mouse_delta_x()) as i32;
                }
            }

            if !ui.mouse_button(0) {
                ui.disable_mouse_lock();
                self.quad_envelope_point_operation = QuadEnvelopePointOperation::None;
                ui.set_active_item(None);
                let m = self.map_mut();
                m.selected_quad_envelope = -1;
                m.selected_quad_envelope_point = -1;
            } else {
                let m = self.map_mut();
                m.selected_quad_envelope = quad.pos_env;
                m.selected_quad_envelope_point = point_index as i32;
            }

            ui.gfx.set_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));
        } else if ui.hot_item() == Some(id) && current_quad {
            ui.gfx.set_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));
            self.tooltip =
                "Left mouse button to move. Hold ctrl to rotate. Hold alt to ignore grid."
                    .to_string();

            if ui.mouse_button(0) {
                if ui.input.modifier_is_pressed() {
                    ui.enable_mouse_lock(id);
                    self.quad_envelope_point_operation = QuadEnvelopePointOperation::Rotate;
                } else {
                    self.quad_envelope_point_operation = QuadEnvelopePointOperation::Move;
                }
                let m = self.map_mut();
                m.select_quad(quad_index);
                m.selected_quad_envelope = quad.pos_env;
                m.selected_quad_envelope_point = point_index as i32;
                ui.set_active_item(Some(id));
            } else {
                let m = self.map_mut();
                m.selected_quad_envelope = -1;
                m.selected_quad_envelope_point = -1;
            }
        } else {
            ui.gfx.set_color(ColorRgba::new(0.0, 1.0, 1.0, 1.0));
        }

        let s = self.map().ed.map_view.mouse_world_scale;
        ui.gfx
            .quads_draw(&mut [QuadItem::new(center.x, center.y, 5.0 * s, 5.0 * s)]);
    }
}
