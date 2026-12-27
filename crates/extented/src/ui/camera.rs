//! `Camera` settings section in `Visuals` (camera drift, dynamic FOV, freeview smoothing, zoom reverse).

use renet_ui::{ButtonContainer, ScrollRegion, UiCtx, UiId, UiRect};

use super::ExtentedUiHost;
use super::widgets::{
    ExtSliderState, ROW_HEIGHT, SectionBoxHelp, SectionBoxOptions, begin_section_box,
    ext_checkbox, ext_slider, next_row,
};
use crate::commands::{
    CMD_CAMERA_DRIFT, CMD_CAMERA_DRIFT_AMOUNT, CMD_CAMERA_DRIFT_REVERSE,
    CMD_CAMERA_DRIFT_SMOOTHNESS, CMD_CINEMATIC_CAMERA, CMD_CINEMATIC_CAMERA_SMOOTHNESS,
    CMD_DYNAMIC_FOV, CMD_DYNAMIC_FOV_AMOUNT, CMD_DYNAMIC_FOV_SMOOTHNESS,
    CMD_SMOOTH_DEATH_TRANSITION, CMD_SMOOTH_DEATH_TRANSITION_SMOOTHNESS,
    CMD_SMOOTH_DUMMY_TRANSITION, CMD_SMOOTH_DUMMY_TRANSITION_SMOOTHNESS,
    CMD_SMOOTH_SPEC_TRANSITION, CMD_SMOOTH_SPEC_TRANSITION_SMOOTHNESS, CMD_SMOOTH_ZOOM,
    CMD_SMOOTH_ZOOM_SMOOTHNESS, CMD_ZOOM_INSTANT_REVERSE,
};
use crate::config::ExtentedConfig;

/// Persistent widget states for the `Camera` section.
pub(crate) struct CameraUiState {
    pub help_button: ButtonContainer,
    pub drift_id: UiId,
    pub drift_amount: ExtSliderState,
    pub drift_smoothness: ExtSliderState,
    pub drift_reverse_id: UiId,
    pub dyn_fov_id: UiId,
    pub dyn_fov_amount: ExtSliderState,
    pub dyn_fov_smoothness: ExtSliderState,
    pub cinematic_id: UiId,
    pub cinematic_smoothness: ExtSliderState,
    pub smooth_spec_transition_id: UiId,
    pub smooth_spec_transition_smoothness: ExtSliderState,
    pub smooth_death_transition_id: UiId,
    pub smooth_death_transition_smoothness: ExtSliderState,
    pub smooth_dummy_transition_id: UiId,
    pub smooth_dummy_transition_smoothness: ExtSliderState,
    pub smooth_zoom_id: UiId,
    pub smooth_zoom_smoothness: ExtSliderState,
    pub instant_zoom_reverse_id: UiId,
}

impl Default for CameraUiState {
    fn default() -> Self {
        Self {
            help_button: ButtonContainer::new(),
            drift_id: UiId::new_unique(),
            drift_amount: ExtSliderState::default(),
            drift_smoothness: ExtSliderState::default(),
            drift_reverse_id: UiId::new_unique(),
            dyn_fov_id: UiId::new_unique(),
            dyn_fov_amount: ExtSliderState::default(),
            dyn_fov_smoothness: ExtSliderState::default(),
            cinematic_id: UiId::new_unique(),
            cinematic_smoothness: ExtSliderState::default(),
            smooth_spec_transition_id: UiId::new_unique(),
            smooth_spec_transition_smoothness: ExtSliderState::default(),
            smooth_death_transition_id: UiId::new_unique(),
            smooth_death_transition_smoothness: ExtSliderState::default(),
            smooth_dummy_transition_id: UiId::new_unique(),
            smooth_dummy_transition_smoothness: ExtSliderState::default(),
            smooth_zoom_id: UiId::new_unique(),
            smooth_zoom_smoothness: ExtSliderState::default(),
            instant_zoom_reverse_id: UiId::new_unique(),
        }
    }
}

pub(super) fn render_camera_box(
    ui: &mut UiCtx<'_>,
    scroll: &mut ScrollRegion,
    col: &mut UiRect,
    state: &mut CameraUiState,
    cfg: &mut ExtentedConfig,
    host: &mut dyn ExtentedUiHost,
) -> bool {
    let drift_on = cfg.camera_drift != 0;
    let fov_on = cfg.dynamic_fov != 0;
    let cine_on = cfg.cinematic_camera != 0;
    let spec_trans_on = cfg.smooth_spec_transition != 0;
    let death_trans_on = cfg.smooth_death_transition != 0;
    let dummy_trans_on = cfg.smooth_dummy_transition != 0;
    let smooth_zoom_on = cfg.smooth_zoom != 0;
    let rows = 8
        + 3 * usize::from(drift_on)
        + 2 * usize::from(fov_on)
        + usize::from(cine_on)
        + usize::from(spec_trans_on)
        + usize::from(death_trans_on)
        + usize::from(dummy_trans_on)
        + usize::from(smooth_zoom_on);
    let help = host.localize(
        "Smooth camera effects: velocity-based horizontal drift, dynamic speed FOV zoom, smoothed free-spectate/demo camera, smooth spectator target/mode transitions, smooth death-to-spawn transitions, and instant zoom direction reversal.",
    );
    let (mut area, clipped) = begin_section_box(
        ui,
        scroll,
        col,
        &host.localize("Camera"),
        rows,
        SectionBoxOptions {
            help: Some(SectionBoxHelp {
                button: &state.help_button,
                text: &help,
            }),
            ..SectionBoxOptions::default()
        },
        host,
    );
    if clipped {
        return false;
    }

    let mut changed = false;
    let drift_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.drift_id,
        &host.localize("Camera drift"),
        &mut cfg.camera_drift,
        &drift_row,
        ROW_HEIGHT,
        &CMD_CAMERA_DRIFT,
    );
    if drift_on {
        let amt_row = next_row(&mut area);
        changed |= ext_slider(
            ui,
            host,
            &state.drift_amount,
            &mut cfg.camera_drift_amount,
            &amt_row,
            &host.localize("Drift amount"),
            0,
            200,
            0,
            "",
            &CMD_CAMERA_DRIFT_AMOUNT,
        );
        let sm_row = next_row(&mut area);
        changed |= ext_slider(
            ui,
            host,
            &state.drift_smoothness,
            &mut cfg.camera_drift_smoothness,
            &sm_row,
            &host.localize("Drift smoothness"),
            0,
            100,
            0,
            "%",
            &CMD_CAMERA_DRIFT_SMOOTHNESS,
        );
        let rev_row = next_row(&mut area);
        changed |= ext_checkbox(
            ui,
            host,
            state.drift_reverse_id,
            &host.localize("Reverse drift"),
            &mut cfg.camera_drift_reverse,
            &rev_row,
            ROW_HEIGHT,
            &CMD_CAMERA_DRIFT_REVERSE,
        );
    }

    let fov_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.dyn_fov_id,
        &host.localize("Dynamic FOV"),
        &mut cfg.dynamic_fov,
        &fov_row,
        ROW_HEIGHT,
        &CMD_DYNAMIC_FOV,
    );
    if fov_on {
        let amt_row = next_row(&mut area);
        changed |= ext_slider(
            ui,
            host,
            &state.dyn_fov_amount,
            &mut cfg.dynamic_fov_amount,
            &amt_row,
            &host.localize("Dynamic FOV amount"),
            0,
            200,
            0,
            "",
            &CMD_DYNAMIC_FOV_AMOUNT,
        );
        let sm_row = next_row(&mut area);
        changed |= ext_slider(
            ui,
            host,
            &state.dyn_fov_smoothness,
            &mut cfg.dynamic_fov_smoothness,
            &sm_row,
            &host.localize("Dynamic FOV smoothness"),
            0,
            100,
            0,
            "%",
            &CMD_DYNAMIC_FOV_SMOOTHNESS,
        );
    }

    let cine_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.cinematic_id,
        &host.localize("Smooth freeview camera"),
        &mut cfg.cinematic_camera,
        &cine_row,
        ROW_HEIGHT,
        &CMD_CINEMATIC_CAMERA,
    );
    if cine_on {
        let sm_row = next_row(&mut area);
        changed |= ext_slider(
            ui,
            host,
            &state.cinematic_smoothness,
            &mut cfg.cinematic_camera_smoothness,
            &sm_row,
            &host.localize("Freeview smoothness"),
            0,
            100,
            0,
            "%",
            &CMD_CINEMATIC_CAMERA_SMOOTHNESS,
        );
    }

    let spec_trans_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.smooth_spec_transition_id,
        &host.localize("Smooth spectator target transition"),
        &mut cfg.smooth_spec_transition,
        &spec_trans_row,
        ROW_HEIGHT,
        &CMD_SMOOTH_SPEC_TRANSITION,
    );
    if spec_trans_on {
        let sm_row = next_row(&mut area);
        changed |= ext_slider(
            ui,
            host,
            &state.smooth_spec_transition_smoothness,
            &mut cfg.smooth_spec_transition_smoothness,
            &sm_row,
            &host.localize("Transition smoothness"),
            10,
            100,
            0,
            "%",
            &CMD_SMOOTH_SPEC_TRANSITION_SMOOTHNESS,
        );
    }

    let death_trans_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.smooth_death_transition_id,
        &host.localize("Smooth camera on death"),
        &mut cfg.smooth_death_transition,
        &death_trans_row,
        ROW_HEIGHT,
        &CMD_SMOOTH_DEATH_TRANSITION,
    );
    if death_trans_on {
        let sm_row = next_row(&mut area);
        changed |= ext_slider(
            ui,
            host,
            &state.smooth_death_transition_smoothness,
            &mut cfg.smooth_death_transition_smoothness,
            &sm_row,
            &host.localize("Death transition smoothness"),
            10,
            100,
            0,
            "%",
            &CMD_SMOOTH_DEATH_TRANSITION_SMOOTHNESS,
        );
    }

    let dummy_trans_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.smooth_dummy_transition_id,
        &host.localize("Smooth dummy switch"),
        &mut cfg.smooth_dummy_transition,
        &dummy_trans_row,
        ROW_HEIGHT,
        &CMD_SMOOTH_DUMMY_TRANSITION,
    );
    if dummy_trans_on {
        let sm_row = next_row(&mut area);
        changed |= ext_slider(
            ui,
            host,
            &state.smooth_dummy_transition_smoothness,
            &mut cfg.smooth_dummy_transition_smoothness,
            &sm_row,
            &host.localize("Dummy transition smoothness"),
            10,
            100,
            0,
            "%",
            &CMD_SMOOTH_DUMMY_TRANSITION_SMOOTHNESS,
        );
    }

    let smooth_zoom_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.smooth_zoom_id,
        &host.localize("Smooth zoom"),
        &mut cfg.smooth_zoom,
        &smooth_zoom_row,
        ROW_HEIGHT,
        &CMD_SMOOTH_ZOOM,
    );
    if smooth_zoom_on {
        let sm_row = next_row(&mut area);
        changed |= ext_slider(
            ui,
            host,
            &state.smooth_zoom_smoothness,
            &mut cfg.smooth_zoom_smoothness,
            &sm_row,
            &host.localize("Zoom smoothness"),
            0,
            100,
            0,
            "%",
            &CMD_SMOOTH_ZOOM_SMOOTHNESS,
        );
    }

    let zoom_rev_row = next_row(&mut area);
    changed |= ext_checkbox(
        ui,
        host,
        state.instant_zoom_reverse_id,
        &host.localize("Instant zoom reverse"),
        &mut cfg.zoom_instant_reverse,
        &zoom_rev_row,
        ROW_HEIGHT,
        &CMD_ZOOM_INSTANT_REVERSE,
    );

    changed
}
