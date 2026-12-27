//! `CCamera` (`components/camera.{h,cpp}`): camera center, zoom (with its
//! smoothing), dyncam offsets, spectator camera smoothing and the
//! `zoom`/`set_view`/`goto_*` commands.

use renet_client::ClientState;
use renet_console::{CFGFLAG_CLIENT, Config};
use renet_game::vmath::*;
use renet_map::math::IVec2;
use renet_protocol::game::SPEC_FOLLOW;

use super::controls::MouseInputType;
use crate::component::{Component, Ctx};
use crate::component_any;
use crate::state::NUM_DUMMIES;

pub const CAMTYPE_UNDEFINED: i32 = -1;
pub const CAMTYPE_SPEC: i32 = 0;
pub const CAMTYPE_PLAYER: i32 = 1;

/// `CCubicBezier` (`base/bezier.h`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CubicBezier {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
}

impl CubicBezier {
    pub fn with(start: f32, start_derivative: f32, end_derivative: f32, end: f32) -> Self {
        CubicBezier {
            a: start,
            b: start + start_derivative / 3.0,
            c: end - end_derivative / 3.0,
            d: end,
        }
    }
    /// f(t) = (1-t)³ a + 3(1-t)²t b + 3(1-t)t² c + t³ d
    pub fn evaluate(&self, t: f32) -> f32 {
        (1.0 - t) * (1.0 - t) * (1.0 - t) * self.a
            + 3.0 * (1.0 - t) * (1.0 - t) * t * self.b
            + 3.0 * (1.0 - t) * t * t * self.c
            + t * t * t * self.d
    }
    /// f(t) = 3(1-t)²(b-a) + 6(1-t)t(c-b) + 3t²(d-c)
    pub fn derivative(&self, t: f32) -> f32 {
        3.0 * (1.0 - t) * (1.0 - t) * (self.b - self.a)
            + 6.0 * (1.0 - t) * t * (self.c - self.b)
            + 3.0 * t * t * (self.d - self.c)
    }
}

/// `CCamera`.
#[derive(Clone, Debug)]
pub struct Camera {
    cam_type: i32,
    last_pos: [Vec2; NUM_DUMMIES],
    prev_center: Vec2,
    prev_spec_id: i32,
    was_spectating: bool,

    camera_smoothing: bool,
    camera_smoothing_center: Vec2,
    camera_smoothing_target: Vec2,
    camera_smoothing_bezier_x: CubicBezier,
    camera_smoothing_bezier_y: CubicBezier,
    camera_smoothing_start: f32,
    camera_smoothing_end: f32,
    center_before_smoothing: Vec2,

    zoom_smoothing: CubicBezier,
    zoom_smoothing_start: f32,
    zoom_smoothing_end: f32,

    last_target_pos: Vec2,
    dyncam_smoothing_speed_bias: f32,

    drift: renet_extented::CameraDriftState,
    dynamic_fov: renet_extented::DynamicFovZoom,
    freeview_smoothing: renet_extented::FreeviewCameraSmoothing,
    spectator_transition: renet_extented::SpectatorTransitionState,
    death_transition: renet_extented::DeathTransitionState,
    dummy_transition: renet_extented::DummyTransitionState,
    zoom_smoothing_is_reset: bool,
    smooth_zoom_mode: bool,
    smooth_zoom_value: i32,

    can_use_camera_info: bool,
    using_auto_spec_camera: bool,
    auto_spec_camera_tooltip: String,

    pub center: Vec2,
    pub zoom_set: bool,
    pub zooming: bool,
    pub zoom: f32,
    pub zoom_smoothing_target: f32,
    pub auto_spec_camera_zooming: bool,
    pub auto_spec_camera: bool,
    pub user_zoom_target: f32,
    pub dyncam_target_camera_offset: Vec2,
    pub dyncam_current_camera_offset: [Vec2; NUM_DUMMIES],

    force_freeview: bool,
    force_freeview_pos: Vec2,
    goto_switch_offset: i32,
    goto_tele_offset: i32,
    #[allow(dead_code)] // written, never read (as upstream)
    goto_switch_last_pos: IVec2,
    goto_tele_last_pos: IVec2,
    goto_tele_last_number: i32,
}

impl Default for Camera {
    /// `CCamera()`.
    fn default() -> Self {
        Camera {
            cam_type: CAMTYPE_UNDEFINED,
            last_pos: [Vec2::default(); NUM_DUMMIES],
            prev_center: Vec2::default(),
            prev_spec_id: -1,
            was_spectating: false,
            camera_smoothing: false,
            camera_smoothing_center: Vec2::default(),
            camera_smoothing_target: Vec2::default(),
            camera_smoothing_bezier_x: CubicBezier::default(),
            camera_smoothing_bezier_y: CubicBezier::default(),
            camera_smoothing_start: 0.0,
            camera_smoothing_end: 0.0,
            center_before_smoothing: Vec2::default(),
            zoom_smoothing: CubicBezier::default(),
            zoom_smoothing_start: 0.0,
            zoom_smoothing_end: 0.0,
            last_target_pos: Vec2::default(),
            dyncam_smoothing_speed_bias: 0.5,
            drift: renet_extented::CameraDriftState::default(),
            dynamic_fov: renet_extented::DynamicFovZoom::default(),
            freeview_smoothing: renet_extented::FreeviewCameraSmoothing::default(),
            spectator_transition: renet_extented::SpectatorTransitionState::default(),
            death_transition: renet_extented::DeathTransitionState::default(),
            dummy_transition: renet_extented::DummyTransitionState::default(),
            zoom_smoothing_is_reset: false,
            smooth_zoom_mode: false,
            smooth_zoom_value: 80,
            can_use_camera_info: false,
            using_auto_spec_camera: false,
            auto_spec_camera_tooltip: String::new(),
            center: Vec2::default(),
            zoom_set: false,
            zooming: false,
            zoom: 1.0,
            zoom_smoothing_target: 0.0,
            auto_spec_camera_zooming: false,
            auto_spec_camera: true,
            user_zoom_target: 0.0,
            dyncam_target_camera_offset: Vec2::default(),
            dyncam_current_camera_offset: [Vec2::default(); NUM_DUMMIES],
            force_freeview: false,
            force_freeview_pos: Vec2::default(),
            goto_switch_offset: 0,
            goto_tele_offset: 0,
            goto_switch_last_pos: IVec2::new(-1, -1),
            goto_tele_last_pos: IVec2::new(-1, -1),
            goto_tele_last_number: -1,
        }
    }
}

/// What the camera reads from the rest of the game client in one call.
#[derive(Clone, Copy, Debug, Default)]
pub struct CameraEnv {
    pub state_demo: bool,
    pub multi_view_active: bool,
    pub demo_spec_id: i32,
    pub spec_active: bool,
    pub spec_id: i32,
    pub spec_use_position: bool,
    pub spec_position: Vec2,
    pub spec_has_camera_info: bool,
    pub spec_zoom: f32,
    pub spec_deadzone: i32,
    pub spec_follow_factor: i32,
    pub local_ids: [i32; NUM_DUMMIES],
    pub dummy_connected: bool,
    pub allow_zoom: bool,
    pub tile_buffering: bool,
    pub local_time: f32,
    pub render_frame_time: f32,
    pub cursor_target: Vec2,
    pub local_character_pos: Vec2,
    pub local_alive: bool,
    pub local_death_seq: u64,
    pub dummy: usize,
    pub client_state_id: i32,
    pub demo_paused: bool,
    pub demo_speed: f32,
    pub demo_tick: i32,
    pub tick_speed: i32,
}

impl CameraEnv {
    /// Collects the inputs from the game client.
    pub fn from_ctx(ctx: &mut Ctx<'_>) -> Self {
        let tile_buffering = ctx.media.graphics.borrow().is_tile_buffering_enabled();
        Self::from_ctx_with_tile_buffering(ctx, tile_buffering)
    }

    /// [`CameraEnv::from_ctx`] while the graphics are lent out (the UI pass).
    pub fn from_ctx_with_tile_buffering(ctx: &mut Ctx<'_>, tile_buffering: bool) -> Self {
        let multi_view_active = ctx.comps.multi_view().is_activated();
        Self::from_ctx_with_parts(ctx, tile_buffering, multi_view_active)
    }

    /// [`CameraEnv::from_ctx`] when the caller already owns `MultiView`.
    pub fn from_ctx_with_multi_view(ctx: &mut Ctx<'_>, multi_view_active: bool) -> Self {
        let tile_buffering = ctx.media.graphics.borrow().is_tile_buffering_enabled();
        Self::from_ctx_with_parts(ctx, tile_buffering, multi_view_active)
    }

    fn from_ctx_with_parts(
        ctx: &mut Ctx<'_>,
        tile_buffering: bool,
        multi_view_active: bool,
    ) -> Self {
        let spec = ctx.gs.snap.spec_info;
        let state_enum = ctx.client.state();
        let demo_info = if state_enum == ClientState::DemoPlayback {
            let d = ctx.client.demo_player().info();
            (d.info.paused, d.info.speed, d.info.current_tick)
        } else {
            (false, 1.0, 0)
        };
        CameraEnv {
            state_demo: state_enum == ClientState::DemoPlayback,
            multi_view_active,
            demo_spec_id: ctx.gs.demo_spec_id,
            spec_active: spec.active,
            spec_id: spec.spectator_id,
            spec_use_position: spec.use_position,
            spec_position: spec.position,
            spec_has_camera_info: spec.has_camera_info,
            spec_zoom: spec.zoom,
            spec_deadzone: spec.deadzone,
            spec_follow_factor: spec.follow_factor,
            local_ids: ctx.gs.local_ids,
            dummy_connected: ctx.client.dummy_connected(),
            allow_zoom: ctx.gs.game_info.allow_zoom,
            tile_buffering,
            local_time: ctx.client.local_time(),
            render_frame_time: ctx.client.render_frame_time(),
            cursor_target: ctx.gs.cursor_info.target(),
            local_character_pos: ctx.gs.local_character_pos,
            local_alive: {
                let d = ctx.dummy();
                let lid = ctx.gs.local_ids[d];
                lid >= 0
                    && ctx
                        .gs
                        .snap
                        .characters
                        .get(lid as usize)
                        .is_some_and(|c| c.active)
            },
            local_death_seq: ctx.gs.local_death_seq[ctx.dummy()],
            dummy: ctx.dummy(),
            client_state_id: state_enum as i32,
            demo_paused: demo_info.0,
            demo_speed: demo_info.1,
            demo_tick: demo_info.2,
            tick_speed: ctx.client.game_tick_speed(),
        }
    }
}

impl Camera {
    /// `ZoomStepsToValue`: `std::pow(ZOOM_STEP, Steps)`.
    pub fn zoom_steps_to_value(steps: f32) -> f32 {
        Self::ZOOM_STEP.powf(steps)
    }
    pub const ZOOM_STEP: f32 = 0.866025;

    pub fn cam_type(&self) -> i32 {
        self.cam_type
    }
    /// Underlying zoom level excluding temporary dynamic speed FOV scaling.
    pub fn base_zoom(&self) -> f32 {
        self.dynamic_fov.base_zoom(self.zoom)
    }

    fn remove_dynamic_fov_zoom(&mut self) {
        self.zoom = self.dynamic_fov.remove(self.zoom);
    }
    /// `SpectatingPlayer()`.
    pub fn spectating_player(&self) -> bool {
        self.can_use_camera_info
    }
    pub fn auto_spec_camera_tooltip(&self) -> &str {
        &self.auto_spec_camera_tooltip
    }

    fn camera_smoothing_progress(&self, current_time: f32) -> f32 {
        let progress = (current_time - self.camera_smoothing_start)
            / (self.camera_smoothing_end - self.camera_smoothing_start);
        (1.0 - 2.0f64.powf(-10.0 * progress as f64)) as f32
    }

    fn zoom_progress(&self, current_time: f32) -> f32 {
        renet_extented::transition_progress(
            current_time,
            self.zoom_smoothing_start,
            self.zoom_smoothing_end,
        )
    }

    fn scale_zoom(
        &mut self,
        cfg: &Config,
        env: &CameraEnv,
        factor: f32,
        instant_reverse: bool,
    ) {
        self.remove_dynamic_fov_zoom();
        let current_target = renet_extented::zoom_target_base_on_retarget(
            self.zoom,
            self.zoom_smoothing_target,
            factor,
            self.zooming,
            instant_reverse,
            self.zoom_smoothing_is_reset,
        );
        let smoothness = if env.spec_active && env.multi_view_active {
            cfg.cl_multiview_zoom_smoothness
        } else {
            cfg.cl_smooth_zoom_time
        };
        self.change_zoom_ext(
            cfg,
            env,
            current_target * factor,
            smoothness,
            true,
            false,
            instant_reverse,
        );

        self.auto_spec_camera = false;
    }

    fn max_zoom_level(cfg: &Config, env: &CameraEnv) -> f32 {
        if cfg.cl_limit_max_zoom_level != 0 {
            if env.tile_buffering { 240.0 } else { 30.0 }
        } else {
            2000.0
        }
    }

    fn min_zoom_level() -> f32 {
        0.01
    }

    fn change_zoom(
        &mut self,
        cfg: &Config,
        env: &CameraEnv,
        target: f32,
        smoothness: i32,
        is_user: bool,
    ) {
        self.change_zoom_ext(cfg, env, target, smoothness, is_user, false, false);
    }

    #[allow(clippy::too_many_arguments)]
    fn change_zoom_ext(
        &mut self,
        cfg: &Config,
        env: &CameraEnv,
        target: f32,
        smoothness: i32,
        is_user: bool,
        is_reset: bool,
        instant_reverse: bool,
    ) {
        self.remove_dynamic_fov_zoom();
        if !target.is_finite()
            || target > Self::max_zoom_level(cfg, env)
            || target < Self::min_zoom_level()
        {
            return;
        }

        let now = env.local_time;
        let use_exp_smooth = self.smooth_zoom_mode && self.smooth_zoom_value > 0;
        let mut current = self.zoom;
        let mut derivative = 0.0f32;
        if self.zooming && !use_exp_smooth {
            let progress = self.zoom_progress(now);
            current = self.zoom_smoothing.evaluate(progress);
            derivative = renet_extented::zoom_derivative_on_retarget(
                current,
                self.zoom_smoothing.derivative(progress),
                target,
                is_user && instant_reverse,
            );
        }

        self.zoom_smoothing_target = target;
        self.zoom_smoothing =
            CubicBezier::with(current, derivative, 0.0, self.zoom_smoothing_target);
        self.zoom_smoothing_start = now;
        self.zoom_smoothing_end = now + smoothness as f32 / 1000.0;
        self.zoom_smoothing_is_reset = is_reset;

        if is_user {
            self.user_zoom_target = target;
        }

        self.zooming = if use_exp_smooth {
            (current - target).abs() > f32::EPSILON
        } else {
            self.zoom_smoothing_end > self.zoom_smoothing_start
        };
        if !self.zooming {
            self.zoom = target;
            self.auto_spec_camera_zooming = false;
        }
    }

    /// `ResetAutoSpecCamera`.
    pub fn reset_auto_spec_camera(&mut self) {
        self.auto_spec_camera = true;
    }

    /// `UpdateCamera`.
    pub fn update_camera(&mut self, cfg: &Config, env: &CameraEnv, mouse_pos: Vec2) {
        let ext = renet_extented::ExtentedConfig::default();
        self.update_camera_with_ext(cfg, &ext, env, mouse_pos, false, Vec2::default());
    }

    /// `UpdateCamera` with ReNet Extented drift and dynamic FOV.
    pub fn update_camera_with_ext(
        &mut self,
        cfg: &Config,
        ext: &renet_extented::ExtentedConfig,
        env: &CameraEnv,
        mouse_pos: Vec2,
        has_local_pred: bool,
        local_vel: Vec2,
    ) {
        self.remove_dynamic_fov_zoom();
        self.smooth_zoom_mode = ext.smooth_zoom != 0;
        self.smooth_zoom_value = ext.smooth_zoom_smoothness;
        let d = env.dummy;
        // use hardcoded smooth camera for spectating unless player explicitly turn it off
        let mut can_use_camera_info = !env.multi_view_active;
        if env.state_demo {
            // only follow mode have the correct camera info
            can_use_camera_info = can_use_camera_info && env.demo_spec_id == SPEC_FOLLOW;
        } else {
            can_use_camera_info = can_use_camera_info
                && env.spec_active
                && env.spec_id >= 0
                && env.spec_id != env.local_ids[0]
                && (!env.dummy_connected || env.spec_id != env.local_ids[1]);
        }

        let using_auto_spec_camera =
            self.auto_spec_camera && self.can_use_auto_spec_camera(cfg, env);
        let current_zoom = if self.zooming {
            self.zoom_smoothing_target
        } else {
            self.zoom
        };
        let mut zoom_changed = false;
        if can_use_camera_info && using_auto_spec_camera && current_zoom != env.spec_zoom {
            // start spectating player / turn on auto spec camera
            let change_target = self.prev_spec_id != env.spec_id;
            let smooth_time = if change_target {
                cfg.cl_smooth_spectating_time
            } else {
                250
            };
            // float SmoothTime: the int smoothness parameter truncates it again
            self.change_zoom(cfg, env, env.spec_zoom, smooth_time, false);

            // it is auto spec camera zooming if only the zoom is changed
            // during activation, not at the start of the activation
            self.auto_spec_camera_zooming =
                !change_target && can_use_camera_info && self.using_auto_spec_camera;

            zoom_changed = true;
        } else if (can_use_camera_info && !using_auto_spec_camera)
            && current_zoom != self.user_zoom_target
        {
            // turning off auto spec camera
            self.change_zoom(
                cfg,
                env,
                self.user_zoom_target,
                cfg.cl_smooth_zoom_time,
                false,
            );
            self.auto_spec_camera_zooming = false;

            zoom_changed = true;
        } else if !can_use_camera_info && current_zoom != self.user_zoom_target {
            // stop spectating player
            if !env.multi_view_active {
                self.change_zoom(
                    cfg,
                    env,
                    self.user_zoom_target,
                    cfg.cl_smooth_zoom_time,
                    false,
                );
            }
            self.auto_spec_camera_zooming = false;

            zoom_changed = true;
        }

        // snap zoom when going in and out of spectating (unless smooth spec transitions are enabled)
        if zoom_changed && self.was_spectating != env.spec_active && ext.smooth_spec_transition == 0 {
            self.zoom = self.zoom_smoothing_target;
            self.zooming = false;
        }

        if self.zooming {
            if ext.smooth_zoom != 0 && ext.smooth_zoom_smoothness > 0 {
                let next = renet_extented::smooth_log_zoom_step(
                    self.zoom,
                    self.zoom_smoothing_target,
                    env.render_frame_time,
                    ext.smooth_zoom_smoothness,
                );
                self.zoom = next;
                if next == self.zoom_smoothing_target {
                    self.zooming = false;
                    self.auto_spec_camera_zooming = false;
                }
            } else {
                let time = env.local_time;
                if time >= self.zoom_smoothing_end {
                    self.zoom = self.zoom_smoothing_target;
                    self.zooming = false;
                    self.auto_spec_camera_zooming = false;
                } else {
                    let old_level = self.zoom;
                    self.zoom = self.zoom_smoothing.evaluate(self.zoom_progress(time));
                    if (old_level < self.zoom_smoothing_target
                        && self.zoom > self.zoom_smoothing_target)
                        || (old_level > self.zoom_smoothing_target
                            && self.zoom < self.zoom_smoothing_target)
                    {
                        self.zoom = self.zoom_smoothing_target;
                        self.zooming = false;
                        self.auto_spec_camera_zooming = false;
                    }
                }
            }
            self.zoom = clamp_f32(
                self.zoom,
                Self::min_zoom_level(),
                Self::max_zoom_level(cfg, env),
            );
        }

        if !self.zoom_allowed(env) {
            self.zoom_set = false;
            self.zoom = 1.0;
            self.zooming = false;
            self.auto_spec_camera_zooming = false;
        } else if !self.zoom_set && cfg.cl_default_zoom != 10 {
            self.zoom_set = true;
            self.reset(cfg);
        }

        if env.spec_active && !env.spec_use_position {
            self.dyncam_current_camera_offset[d] = Vec2::new(0.0, 0.0);
            self.can_use_camera_info = can_use_camera_info;
            self.using_auto_spec_camera = using_auto_spec_camera;
            self.drift.update(
                env.render_frame_time,
                ext.camera_drift != 0,
                ext.camera_drift_amount,
                ext.camera_drift_smoothness,
                ext.camera_drift_reverse != 0,
                false,
                0.0,
            );
            self.zoom = self.dynamic_fov.update_and_apply(
                env.render_frame_time,
                self.zoom,
                ext.dynamic_fov != 0,
                ext.dynamic_fov_amount,
                ext.dynamic_fov_smoothness,
                false,
                Vec2::default(),
            );
            return;
        }

        let target_pos = if can_use_camera_info {
            env.cursor_target
        } else {
            mouse_pos
        };
        let smoothness = if can_use_camera_info {
            50
        } else {
            cfg.cl_dyncam_smoothness
        };
        let stabilizing = if can_use_camera_info {
            50
        } else {
            cfg.cl_dyncam_stabilizing
        };
        let is_dyncam = if can_use_camera_info {
            true
        } else {
            cfg.cl_dyncam != 0
        };

        let delta_time = env.render_frame_time;

        if smoothness > 0 {
            let camera_speed = (1.0 - (smoothness as f32 / 100.0)) * 9.5 + 0.5;
            let camera_stabilizing_factor = 1.0 + stabilizing as f32 / 100.0;

            self.dyncam_smoothing_speed_bias += camera_speed * delta_time;
            if is_dyncam {
                self.dyncam_smoothing_speed_bias -= length(target_pos - self.last_target_pos)
                    * camera_stabilizing_factor.log10()
                    * 0.02;
                self.dyncam_smoothing_speed_bias =
                    clamp_f32(self.dyncam_smoothing_speed_bias, 0.5, camera_speed);
            } else {
                // make sure toggle back is fast
                self.dyncam_smoothing_speed_bias = if 5.0 < camera_speed {
                    camera_speed
                } else {
                    5.0
                };
            }
        }

        self.dyncam_target_camera_offset = Vec2::new(0.0, 0.0);
        let l = length(target_pos);
        if l > 0.0001 {
            // make sure that this isn't 0
            let mut current_deadzone = self.deadzone(cfg) as f32;
            let mut current_follow_factor = self.follow_factor(cfg) as f32;

            // use provided camera setting from server
            if can_use_camera_info {
                current_deadzone = env.spec_deadzone as f32;
                current_follow_factor = env.spec_follow_factor as f32;

                if !using_auto_spec_camera {
                    // turn off dyncam if user zooms when spectating
                    current_deadzone = 0.0;
                    current_follow_factor = 0.0;
                }
            }

            let diff = l - current_deadzone;
            let mut offset_amount =
                (if diff < 0.0 { 0.0 } else { diff }) * (current_follow_factor / 100.0);

            if can_use_camera_info {
                let cap = 350.0 * self.zoom;
                offset_amount = if cap < offset_amount {
                    cap
                } else {
                    offset_amount
                };
            }

            self.dyncam_target_camera_offset = normalize_pre_length(target_pos, l) * offset_amount;
        }

        self.last_target_pos = target_pos;
        let mut current_camera_offset = self.dyncam_current_camera_offset[d];
        let speed_bias = if self.camera_smoothing {
            50.0
        } else {
            self.dyncam_smoothing_speed_bias
        };
        if smoothness > 0 {
            let f = delta_time * speed_bias;
            current_camera_offset += (self.dyncam_target_camera_offset - current_camera_offset)
                * (if 1.0 < f { 1.0 } else { f });
        } else {
            current_camera_offset = self.dyncam_target_camera_offset;
        }

        // directly put the camera in place when switching in and out of
        // freeview or spectate mode
        if self.can_use_camera_info != can_use_camera_info {
            current_camera_offset = self.dyncam_target_camera_offset;
        }

        self.dyncam_current_camera_offset[d] = current_camera_offset;
        self.can_use_camera_info = can_use_camera_info;
        self.using_auto_spec_camera = using_auto_spec_camera;

        let can_apply_effects = !env.spec_active && has_local_pred;
        self.drift.update(
            env.render_frame_time,
            ext.camera_drift != 0,
            ext.camera_drift_amount,
            ext.camera_drift_smoothness,
            ext.camera_drift_reverse != 0,
            can_apply_effects,
            local_vel.x,
        );
        self.zoom = self.dynamic_fov.update_and_apply(
            env.render_frame_time,
            self.zoom,
            ext.dynamic_fov != 0,
            ext.dynamic_fov_amount,
            ext.dynamic_fov_smoothness,
            can_apply_effects,
            local_vel,
        );
    }

    /// `UpdateCamera` with the game client's state.
    pub fn update_camera_ctx(&mut self, ctx: &mut Ctx<'_>) {
        let env = CameraEnv::from_ctx(ctx);
        let cfg = ctx.config().clone();
        let ext = ctx.gs.extented.clone();
        let local_id = env.local_ids[env.dummy];
        let (has_local_pred, local_vel) = if local_id >= 0 {
            if let Some(c) = ctx.gs.clients.get(local_id as usize) {
                (true, c.predicted.vel)
            } else {
                (false, Vec2::default())
            }
        } else {
            (false, Vec2::default())
        };
        let mouse = ctx.comps.controls().mouse_pos[env.dummy];
        self.update_camera_with_ext(&cfg, &ext, &env, mouse, has_local_pred, local_vel);
    }

    /// `OnRender` (the camera update part; it moves the mouse position of
    /// the controls on camera type changes).
    pub fn render(
        &mut self,
        cfg: &Config,
        env: &CameraEnv,
        controls: &mut super::controls::Controls,
        collision_size: (i32, i32),
    ) {
        let ext = renet_extented::ExtentedConfig::default();
        self.render_with_ext(cfg, &ext, env, controls, collision_size);
    }

    /// `OnRender` with ReNet Extented drift and freeview smoothing.
    pub fn render_with_ext(
        &mut self,
        cfg: &Config,
        ext: &renet_extented::ExtentedConfig,
        env: &CameraEnv,
        controls: &mut super::controls::Controls,
        collision_size: (i32, i32),
    ) {
        let d = env.dummy;
        if self.camera_smoothing {
            if !env.spec_active {
                self.center = self.camera_smoothing_target;
                self.camera_smoothing = false;
            } else {
                let time = env.local_time;
                if time >= self.camera_smoothing_end {
                    self.center = self.camera_smoothing_target;
                    self.camera_smoothing = false;
                } else {
                    let p = self.camera_smoothing_progress(time);
                    self.camera_smoothing_center = Vec2::new(
                        self.camera_smoothing_bezier_x.evaluate(p),
                        self.camera_smoothing_bezier_y
                            .evaluate(self.camera_smoothing_progress(time)),
                    );
                    if distance(self.camera_smoothing_center, self.camera_smoothing_target) <= 0.1 {
                        self.center = self.camera_smoothing_target;
                        self.camera_smoothing = false;
                    }
                }
            }
        }

        let spec_free = env.spec_active && env.spec_id < 0;
        // update camera center
        if env.spec_active && !env.spec_use_position {
            if self.cam_type != CAMTYPE_SPEC {
                self.last_pos[d] = controls.mouse_pos[d];
                controls.mouse_pos[d] = self.prev_center;
                controls.mouse_input_type[d] = MouseInputType::Automated;
                controls.clamp_mouse_pos(cfg, d, spec_free, collision_size);
                self.cam_type = CAMTYPE_SPEC;
            }
            let fv_snap = renet_extented::FreeviewSnapshot {
                valid_state: true,
                spectating: env.spec_active,
                use_position: env.spec_use_position,
                freeview: spec_free,
                client_state: env.client_state_id,
                dummy: d,
                is_demo: env.state_demo,
                demo_paused: env.demo_paused,
                demo_speed: env.demo_speed,
                demo_tick: env.demo_tick,
                tick_speed: env.tick_speed,
            };
            self.center = self.freeview_smoothing.update(
                ext.cinematic_camera != 0,
                ext.cinematic_camera_smoothness,
                fv_snap,
                self.center,
                controls.mouse_pos[d],
                env.render_frame_time,
            );
            if self.freeview_smoothing.active {
                self.camera_smoothing = false;
            }
        } else {
            self.freeview_smoothing.reset();
            if self.cam_type != CAMTYPE_PLAYER {
                controls.mouse_pos[d] = self.last_pos[d];
                controls.mouse_input_type[d] = MouseInputType::Automated;
                controls.clamp_mouse_pos(cfg, d, spec_free, collision_size);
                self.cam_type = CAMTYPE_PLAYER;
            }

            if env.spec_active {
                self.center = env.spec_position + self.dyncam_current_camera_offset[d];
            } else {
                self.center =
                    env.local_character_pos + self.dyncam_current_camera_offset[d] + self.drift.current_offset;
            }
        }

        if self.force_freeview && self.cam_type == CAMTYPE_SPEC {
            controls.mouse_input_type[d] = MouseInputType::Automated;
            controls.mouse_pos[d] = self.force_freeview_pos;
            self.center = self.force_freeview_pos;
            self.force_freeview = false;
            self.freeview_smoothing.reset();
        } else {
            self.force_freeview_pos = self.center;
        }

        let spec_id = env.spec_id;

        if ext.smooth_death_transition != 0 {
            let death_snap = renet_extented::DeathTransitionSnapshot {
                valid_state: true,
                spec_active: env.spec_active,
                local_alive: env.local_alive,
                death_seq: env.local_death_seq,
                client_state: env.client_state_id,
                dummy: d,
                is_demo: env.state_demo,
                demo_paused: env.demo_paused,
                demo_speed: env.demo_speed,
                demo_tick: env.demo_tick,
                tick_speed: env.tick_speed,
            };
            let (next_center, active) = self.death_transition.update(
                true,
                ext.smooth_death_transition_smoothness,
                death_snap,
                self.prev_center,
                self.center,
                env.render_frame_time,
            );
            if active {
                self.center = next_center;
            }
        } else {
            self.death_transition.reset();
        }

        if ext.smooth_spec_transition != 0 {
            self.camera_smoothing = false;
            let trans_snap = renet_extented::SpectatorTransitionSnapshot {
                valid_state: true,
                spec_active: env.spec_active,
                multi_view_active: env.multi_view_active,
                spec_use_position: env.spec_use_position,
                spec_id: env.spec_id,
                demo_spec_id: env.demo_spec_id,
                client_state: env.client_state_id,
                dummy: d,
                is_demo: env.state_demo,
                demo_paused: env.demo_paused,
                demo_speed: env.demo_speed,
                demo_tick: env.demo_tick,
                tick_speed: env.tick_speed,
            };
            let (next_center, active) = self.spectator_transition.update(
                true,
                ext.smooth_spec_transition_smoothness,
                trans_snap,
                self.prev_center,
                self.center,
                env.render_frame_time,
            );
            if active {
                self.center = next_center;
            }
        } else {
            self.spectator_transition.reset();

            // start smoothing from the current position when the target changes
            if self.camera_smoothing && spec_id != self.prev_spec_id {
                self.camera_smoothing = false;
            }

            if env.spec_active
                && (spec_id != self.prev_spec_id
                    || (self.camera_smoothing && self.camera_smoothing_target != self.center)) // the target is moving during camera smoothing
                && !(!self.was_spectating && self.center != self.prev_center) // dont smooth when starting to spectate
                && self.cam_type != CAMTYPE_SPEC
                && !env.multi_view_active
            {
                let now = env.local_time;
                if !self.camera_smoothing {
                    self.center_before_smoothing = self.prev_center;
                }

                let mut derivative = Vec2::new(0.0, 0.0);
                if self.camera_smoothing {
                    let progress = self.camera_smoothing_progress(now);
                    derivative.x = self.camera_smoothing_bezier_x.derivative(progress);
                    derivative.y = self.camera_smoothing_bezier_y.derivative(progress);
                }

                self.camera_smoothing_target = self.center;
                self.camera_smoothing_bezier_x = CubicBezier::with(
                    self.center_before_smoothing.x,
                    derivative.x,
                    0.0,
                    self.camera_smoothing_target.x,
                );
                self.camera_smoothing_bezier_y = CubicBezier::with(
                    self.center_before_smoothing.y,
                    derivative.y,
                    0.0,
                    self.camera_smoothing_target.y,
                );

                if !self.camera_smoothing {
                    self.camera_smoothing_start = now;
                    self.camera_smoothing_end = now + cfg.cl_smooth_spectating_time as f32 / 1000.0;
                }

                if !self.camera_smoothing {
                    self.camera_smoothing_center = self.prev_center;
                }

                self.camera_smoothing = true;
            }

            if self.camera_smoothing {
                self.center = self.camera_smoothing_center;
            }
        }

        if ext.smooth_dummy_transition != 0 {
            let dummy_snap = renet_extented::DummyTransitionSnapshot {
                valid_state: true,
                dummy_connected: env.dummy_connected,
                client_state: env.client_state_id,
                dummy: d,
                is_demo: env.state_demo,
            };
            let (next_center, active) = self.dummy_transition.update(
                true,
                ext.smooth_dummy_transition_smoothness,
                dummy_snap,
                self.prev_center,
                self.center,
                env.render_frame_time,
            );
            if active {
                self.center = next_center;
            }
        } else {
            self.dummy_transition.reset();
        }

        self.prev_center = self.center;
        self.prev_spec_id = spec_id;

        // demo always count as spectating
        self.was_spectating = env.spec_active;
    }

    /// `OnReset`.
    pub fn reset(&mut self, cfg: &Config) {
        self.camera_smoothing = false;
        self.drift.reset();
        self.dynamic_fov.reset();
        self.freeview_smoothing.reset();
        self.spectator_transition.reset();
        self.death_transition.reset();
        self.dummy_transition.reset();
        self.zoom_smoothing_is_reset = false;

        self.zoom = Self::zoom_steps_to_value((cfg.cl_default_zoom - 10) as f32);
        self.zooming = false;
        self.auto_spec_camera_zooming = false;
        self.user_zoom_target = Self::zoom_steps_to_value((cfg.cl_default_zoom - 10) as f32);
    }

    /// `SetView(Pos, Relative)`.
    pub fn set_view(&mut self, pos: IVec2, relative: bool, collision_size: (i32, i32)) {
        let real_pos = Vec2::new((pos.x as f64 * 32.0) as f32, (pos.y as f64 * 32.0) as f32);
        let untested_view_pos = if relative {
            self.force_freeview_pos + real_pos
        } else {
            real_pos
        };

        self.force_freeview = true;

        self.force_freeview_pos = Vec2::new(
            clamp_f32(
                untested_view_pos.x,
                200.0,
                (collision_size.0 * 32) as f32 - 200.0,
            ),
            clamp_f32(
                untested_view_pos.y,
                200.0,
                (collision_size.1 * 32) as f32 - 200.0,
            ),
        );
    }

    /// `GotoSwitch(Number, Offset)`.
    pub fn goto_switch(
        &mut self,
        collision: &renet_map::collision::Collision,
        number: i32,
        offset: i32,
    ) {
        if collision.switch_layer().is_none() {
            return;
        }

        let mut matched = -1;
        let mut match_pos = IVec2::new(-1, -1);

        'find: for x in 0..collision.width() {
            for y in 0..collision.height() {
                let i = y * collision.width() + x;
                if number == collision.get_switch_number(i) {
                    matched += 1;
                    if offset != -1 {
                        if matched == offset {
                            match_pos = IVec2::new(x, y);
                            self.goto_switch_offset = matched;
                            break 'find;
                        }
                        continue;
                    }
                    match_pos = IVec2::new(x, y);
                    if matched == self.goto_switch_offset {
                        break 'find;
                    }
                }
            }
        }

        if match_pos == IVec2::new(-1, -1) {
            return;
        }
        if matched < self.goto_switch_offset {
            self.goto_switch_offset = -1;
        }
        self.set_view(match_pos, false, (collision.width(), collision.height()));
        self.goto_switch_offset += 1;
    }

    /// `GotoTele(Number, Offset)`.
    pub fn goto_tele(
        &mut self,
        collision: &renet_map::collision::Collision,
        number: i32,
        mut offset: i32,
    ) {
        if collision.tele_layer().is_none() {
            return;
        }
        let number = number.wrapping_sub(1);

        if self.goto_tele_last_number != number {
            self.goto_tele_last_pos = IVec2::new(-1, -1);
        }

        let mut match_pos;
        let num_teles = collision.tele_all_size(number);
        if num_teles == 0 {
            renet_client::logger::error(
                "camera",
                &format!("No teleporter with number {} found.", number + 1),
            );
            return;
        }

        if offset != -1 || self.goto_tele_last_pos == IVec2::new(-1, -1) {
            if offset as usize >= num_teles || offset < 0 {
                offset = 0;
            }
            let tele = collision.tele_all_get(number, offset as usize);
            match_pos = IVec2::new((tele.x / 32.0) as i32, (tele.y / 32.0) as i32);
            self.goto_tele_offset = offset;
        } else {
            let mut full_round = false;
            loop {
                let tele = collision.tele_all_get(number, self.goto_tele_offset as usize);
                match_pos = IVec2::new((tele.x / 32.0) as i32, (tele.y / 32.0) as i32);
                self.goto_tele_offset += 1;
                if self.goto_tele_offset as usize >= num_teles {
                    self.goto_tele_offset = 0;
                    if full_round {
                        match_pos = self.goto_tele_last_pos;
                        break;
                    }
                    full_round = true;
                }
                let dx = (self.goto_tele_last_pos.x - match_pos.x) as f32;
                let dy = (self.goto_tele_last_pos.y - match_pos.y) as f32;
                if (dx * dx + dy * dy).sqrt() >= 10.0 {
                    break;
                }
            }
        }

        if match_pos == IVec2::new(-1, -1) {
            return;
        }
        self.goto_tele_last_pos = match_pos;
        self.goto_tele_last_number = number;
        self.set_view(match_pos, false, (collision.width(), collision.height()));
    }

    /// `SetZoom(Target, Smoothness, IsUser)`.
    pub fn set_zoom(
        &mut self,
        cfg: &Config,
        env: &CameraEnv,
        target: f32,
        smoothness: i32,
        is_user: bool,
    ) {
        self.change_zoom(cfg, env, target, smoothness, is_user);
    }

    /// `ZoomAllowed`.
    pub fn zoom_allowed(&self, env: &CameraEnv) -> bool {
        env.spec_active || env.allow_zoom || env.state_demo
    }

    /// `Deadzone`.
    pub fn deadzone(&self, cfg: &Config) -> i32 {
        if cfg.cl_dyncam != 0 {
            cfg.cl_dyncam_deadzone
        } else {
            cfg.cl_mouse_deadzone
        }
    }

    /// `FollowFactor`.
    pub fn follow_factor(&self, cfg: &Config) -> i32 {
        if cfg.cl_dyncam != 0 {
            cfg.cl_dyncam_follow_factor
        } else {
            cfg.cl_mouse_followfactor
        }
    }

    /// `CanUseAutoSpecCamera`.
    pub fn can_use_auto_spec_camera(&self, cfg: &Config, env: &CameraEnv) -> bool {
        if env.state_demo {
            // only follow mode has the correct camera info
            return env.spec_has_camera_info && env.demo_spec_id == SPEC_FOLLOW;
        }

        cfg.cl_spec_auto_sync != 0
            && env.spec_has_camera_info
            && env.spec_id != env.local_ids[0]
            && (!env.dummy_connected || env.spec_id != env.local_ids[1])
    }

    /// `ToggleAutoSpecCamera`.
    pub fn toggle_auto_spec_camera(&mut self, cfg: &mut Config, env: &CameraEnv) {
        if cfg.cl_spec_auto_sync == 0 {
            cfg.cl_spec_auto_sync = 1;
            self.auto_spec_camera = true;
        } else if self.auto_spec_camera
            && self.spectating_player()
            && self.can_use_auto_spec_camera(cfg, env)
        {
            self.auto_spec_camera = false;
        } else {
            cfg.cl_spec_auto_sync = 0;
        }
    }

    /// `UpdateAutoSpecCameraTooltip`.
    pub fn update_auto_spec_camera_tooltip(&mut self, cfg: &Config, env: &CameraEnv) {
        use crate::localization::{localize, localize_ctx};
        let feature_text = localize("Auto-sync player camera");
        let state = if cfg.cl_spec_auto_sync == 0 {
            localize_ctx("Disabled", "Auto camera")
        } else if !self.spectating_player() {
            localize_ctx("Enabled", "Auto camera")
        } else if !self.can_use_auto_spec_camera(cfg, env) {
            localize_ctx("Unavailable for this player", "Auto camera")
        } else if !self.auto_spec_camera {
            localize_ctx("Inactive", "Auto camera")
        } else {
            localize_ctx("Active", "Auto camera")
        };
        self.auto_spec_camera_tooltip = format!("{feature_text}: {state}");
    }

    fn zoom_command(&mut self, ctx: &mut Ctx<'_>, amount: Option<f32>, minus: bool) {
        let env = CameraEnv::from_ctx(ctx);
        if !self.zoom_allowed(&env) {
            return;
        }
        let mut zoom_amount = amount.unwrap_or(1.0);
        if minus {
            zoom_amount *= -1.0;
        }
        let cfg = ctx.config().clone();
        self.smooth_zoom_mode = ctx.gs.extented.smooth_zoom != 0;
        self.smooth_zoom_value = ctx.gs.extented.smooth_zoom_smoothness;
        self.scale_zoom(
            &cfg,
            &env,
            Self::zoom_steps_to_value(zoom_amount),
            ctx.gs.extented.zoom_instant_reverse != 0,
        );

        if env.multi_view_active {
            ctx.comps.multi_view().add_personal_zoom(zoom_amount);
        }
    }
}

impl Component for Camera {
    component_any!();

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let env = CameraEnv::from_ctx(ctx);
        let cfg = ctx.config().clone();
        let ext = ctx.gs.extented.clone();
        let size = (ctx.gs.collision.width(), ctx.gs.collision.height());
        let controls = ctx.comps.controls();
        self.render_with_ext(&cfg, &ext, &env, controls, size);
    }

    fn on_state_change(&mut self, _ctx: &mut Ctx<'_>, _new: ClientState, _old: ClientState) {
        self.freeview_smoothing.reset();
        self.spectator_transition.reset();
        self.death_transition.reset();
        self.dummy_transition.reset();
        self.drift.reset();
        self.dynamic_fov.reset();
    }

    fn on_reset(&mut self, ctx: &mut Ctx<'_>) {
        let cfg = ctx.config().clone();
        self.reset(&cfg);
    }

    fn on_console_init(&mut self, ctx: &mut Ctx<'_>) {
        for (name, minus, help) in [
            ("zoom+", false, "Zoom increase"),
            ("zoom-", true, "Zoom decrease"),
        ] {
            ctx.register(name, "?f[amount]", CFGFLAG_CLIENT, help, move |_, r| {
                let amount = (r.num_arguments() > 0).then(|| r.get_float(0));
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    let mut cam = ctx.comps.camera.take().expect("camera busy");
                    cam.zoom_command(ctx, amount, minus);
                    ctx.comps.camera = Some(cam);
                }))
            });
        }
        ctx.register("zoom", "?f", CFGFLAG_CLIENT, "Change zoom", |c, r| {
            let is_reset = r.num_arguments() == 0;
            let target_level = if !is_reset {
                r.get_float(0)
            } else {
                c.config.cl_default_zoom as f32
            };
            Some(Box::new(move |ctx: &mut Ctx<'_>| {
                let mut cam = ctx.comps.camera.take().expect("camera busy");
                let env = CameraEnv::from_ctx(ctx);
                if cam.zoom_allowed(&env) {
                    let cfg = ctx.config().clone();
                    cam.smooth_zoom_mode = ctx.gs.extented.smooth_zoom != 0;
                    cam.smooth_zoom_value = ctx.gs.extented.smooth_zoom_smoothness;
                    if !cam.can_use_auto_spec_camera(&cfg, &env) || !cam.can_use_camera_info {
                        let smoothness = if env.spec_active && env.multi_view_active {
                            cfg.cl_multiview_zoom_smoothness
                        } else {
                            cfg.cl_smooth_zoom_time
                        };
                        cam.change_zoom_ext(
                            &cfg,
                            &env,
                            Self::zoom_steps_to_value(target_level - 10.0),
                            smoothness,
                            true,
                            is_reset,
                            ctx.gs.extented.zoom_instant_reverse != 0,
                        );
                    } else {
                        cam.user_zoom_target = Self::zoom_steps_to_value(target_level - 10.0);
                    }

                    cam.auto_spec_camera = is_reset;

                    if env.multi_view_active && env.spec_active {
                        ctx.comps
                            .multi_view()
                            .set_personal_zoom(target_level - 10.0);
                    }
                }
                ctx.comps.camera = Some(cam);
            }))
        });
        for (name, relative, help) in [
            (
                "set_view",
                false,
                "Set camera position to x and y in the map",
            ),
            (
                "set_view_relative",
                true,
                "Set camera position relative to current view in the map",
            ),
        ] {
            ctx.register(name, "i[x]i[y]", CFGFLAG_CLIENT, help, move |_, r| {
                let pos = IVec2::new(r.get_integer(0), r.get_integer(1));
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    // wait until free view camera type to update the position
                    let size = (ctx.gs.collision.width(), ctx.gs.collision.height());
                    ctx.comps.camera().set_view(pos, relative, size);
                }))
            });
        }
        ctx.register(
            "goto_switch",
            "i[number]?i[offset]",
            CFGFLAG_CLIENT,
            "View switch found (at offset) with given number",
            |_, r| {
                let number = r.get_integer(0);
                let offset = if r.num_arguments() > 1 {
                    r.get_integer(1)
                } else {
                    -1
                };
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    let collision = &ctx.gs.collision;
                    ctx.comps.camera().goto_switch(collision, number, offset);
                }))
            },
        );
        ctx.register(
            "goto_tele",
            "i[number]?i[offset]",
            CFGFLAG_CLIENT,
            "View tele found (at offset) with given number",
            |_, r| {
                let number = r.get_integer(0);
                let offset = if r.num_arguments() > 1 {
                    r.get_integer(1)
                } else {
                    -1
                };
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    let collision = &ctx.gs.collision;
                    ctx.comps.camera().goto_tele(collision, number, offset);
                }))
            },
        );
    }
}
