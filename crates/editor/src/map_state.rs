//! The editor component states `CEditorMap` keeps per map
//! (`m_MapViewState`, `m_MapGridState`, `m_ProofModeState`,
//! `m_EnvelopeEvaluator`, `m_EditorUiElements`, the tab button ids).

use renet_graphics::{ColorRgba, Vec2};
use renet_render::interfaces::EnvelopeEval;
use renet_ui::{ScrollRegion, UiId};

use crate::mapitems::envelope::EnvelopeRef;
use crate::smooth_value::SmoothValue;

/// `CMapView::EActiveOp`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ActiveOp {
    #[default]
    None,
    BrushGrab,
    BrushDraw,
    BrushPaint,
    PanWorld,
    PanEditor,
}

/// `CMapView::CState`.
#[derive(Clone, Debug)]
pub struct MapViewState {
    pub zoom: SmoothValue,
    pub world_zoom: f32,
    pub world_offset: Vec2,
    pub editor_offset: Vec2,
    /// Mouse (i.e. UI) scale relative to the World (selected Group)
    pub mouse_world_scale: f32,
    pub mouse_world_pos: Vec2,
    pub mouse_world_no_para_pos: Vec2,
    pub mouse_delta_world: Vec2,
    pub active_op: ActiveOp,
}

impl Default for MapViewState {
    /// `Reset`.
    fn default() -> Self {
        MapViewState {
            zoom: SmoothValue::new(200.0, 10.0, 2000.0),
            world_zoom: 1.0,
            world_offset: Vec2::new(0.0, 0.0),
            editor_offset: Vec2::new(0.0, 0.0),
            mouse_world_scale: 1.0,
            mouse_world_pos: Vec2::new(0.0, 0.0),
            mouse_world_no_para_pos: Vec2::new(0.0, 0.0),
            mouse_delta_world: Vec2::new(0.0, 0.0),
            active_op: ActiveOp::None,
        }
    }
}

/// `CMapGrid::CState`.
#[derive(Clone, Copy, Debug)]
pub struct MapGridState {
    pub grid_active: bool,
    pub grid_factor: i32,
}

impl Default for MapGridState {
    fn default() -> Self {
        MapGridState {
            grid_active: false,
            grid_factor: 1,
        }
    }
}

/// `CProofMode::EProofBorder`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProofBorder {
    #[default]
    Off,
    Ingame,
    Menu,
}

/// `CProofMode::CState`.
#[derive(Clone, Debug, Default)]
pub struct ProofModeState {
    pub proof_borders: ProofBorder,
    pub current_menu_proof_index: i32,
    pub menu_background_positions: Vec<Vec2>,
    pub menu_background_collisions: Vec<Vec<i32>>,
}

/// `CMapEnvelopeEvaluator`'s animation state.
#[derive(Clone, Copy, Debug)]
pub struct EnvelopeEvaluatorState {
    pub animate: bool,
    pub animate_start: f32,
    pub animate_time: f32,
    pub animate_speed: f32,
    pub animate_update_popup: bool,
}

impl Default for EnvelopeEvaluatorState {
    fn default() -> Self {
        EnvelopeEvaluatorState {
            animate: false,
            animate_start: 0.0,
            animate_time: 0.0,
            animate_speed: 1.0,
            animate_update_popup: false,
        }
    }
}

/// `CMapEnvelopeEvaluator::EnvelopeEval` over a map's envelopes.
pub struct MapEnvelopeEvaluator<'a> {
    pub envelopes: &'a [EnvelopeRef],
    pub state: &'a EnvelopeEvaluatorState,
}

impl EnvelopeEval for MapEnvelopeEvaluator<'_> {
    fn envelope_eval(
        &self,
        time_offset_millis: i32,
        envelope_index: i32,
        result: &mut ColorRgba,
        channels: usize,
    ) {
        if envelope_index < 0 || envelope_index >= self.envelopes.len() as i32 {
            return;
        }
        let envelope = self.envelopes[envelope_index as usize].borrow();
        let mut time = self.state.animate_time;
        time *= self.state.animate_speed;
        time += time_offset_millis as f32 / 1000.0;
        envelope.eval(time, result, channels);
    }
}

/// `CEditorUiElements`.
#[derive(Default)]
pub struct EditorUiElements {
    pub layers_scroll_region: ScrollRegion,
    pub images_scroll_region: ScrollRegion,
    pub sounds_scroll_region: ScrollRegion,
}

/// The editor states of one map.
pub struct MapEditorState {
    pub tab_select_button_id: UiId,
    pub tab_close_button_id: UiId,
    pub map_view: MapViewState,
    pub map_grid: MapGridState,
    pub proof_mode: ProofModeState,
    pub envelope_evaluator: EnvelopeEvaluatorState,
    pub ui_elements: EditorUiElements,
    /// `m_QuadKnifeState`.
    pub quad_knife: crate::quads::QuadKnifeState,
    /// `m_EnvelopeEditorState`.
    pub envelope_editor: crate::envelope_editor::EnvelopeEditorState,
    /// `m_EnvOpTracker`.
    pub env_op_tracker: crate::envelope_editor::EnvelopeOperationTracker,
    /// `m_MapSettingsCommandContext`.
    pub map_settings_context: crate::server_settings::MapSettingsContext,
    /// `m_FontTyperState`.
    pub font_typer: crate::font_typer::FontTyperState,
}

impl Default for MapEditorState {
    fn default() -> Self {
        MapEditorState {
            tab_select_button_id: UiId::new_unique(),
            tab_close_button_id: UiId::new_unique(),
            map_view: MapViewState::default(),
            map_grid: MapGridState::default(),
            proof_mode: ProofModeState::default(),
            envelope_evaluator: EnvelopeEvaluatorState::default(),
            ui_elements: EditorUiElements::default(),
            quad_knife: {
                let mut k = crate::quads::QuadKnifeState::default();
                k.reset();
                k
            },
            envelope_editor: Default::default(),
            env_op_tracker: Default::default(),
            map_settings_context: crate::server_settings::MapSettingsContext::new(true),
            font_typer: Default::default(),
        }
    }
}
