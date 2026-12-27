//! Pure camera math ported from QmClient: camera drift, dynamic FOV, freeview smoothing, and zoom guards.

use renet_game::vmath::Vec2;

const VELOCITY_EPSILON: f32 = 0.0001;
const MIN_FOV: f32 = 1.0;
const MAX_FOV: f32 = 5.0;

fn exponential_smooth_factor(smoothness: i32) -> f32 {
    ((1.0 - smoothness.clamp(0, 100) as f32 / 100.0) * 10.0).max(0.1)
}

/// Horizontal velocity-based camera lead offset kept separate from dyncam cursor offset.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CameraDriftState {
    pub target_offset: Vec2,
    pub current_offset: Vec2,
}

impl CameraDriftState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update(
        &mut self,
        dt: f32,
        enabled: bool,
        amount: i32,
        smoothness: i32,
        reverse: bool,
        can_apply: bool,
        vel_x: f32,
    ) {
        self.target_offset = Vec2::default();
        if can_apply && enabled {
            let speed = vel_x.abs();
            if speed > VELOCITY_EPSILON {
                let mut dir = if vel_x >= 0.0 { 1.0 } else { -1.0 };
                if reverse {
                    dir = -dir;
                }
                let mult = 1.0 + speed / 10.0;
                let drift = speed * (amount.clamp(0, 200) as f32 / 50.0) * mult;
                self.target_offset = Vec2::new(dir * drift, 0.0);
            }
        }

        if smoothness > 0 {
            let factor = exponential_smooth_factor(smoothness);
            let step = (dt.max(0.0) * factor).min(1.0);
            self.current_offset += (self.target_offset - self.current_offset) * step;
        } else {
            self.current_offset = self.target_offset;
        }
    }
}

/// Dynamic speed-based zoom multiplier keeping base zoom separate for network/demo/checksum consumers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DynamicFovZoom {
    pub target: f32,
    pub current: f32,
    applied_factor: f32,
    clipped_base: Option<f32>,
}

impl Default for DynamicFovZoom {
    fn default() -> Self {
        Self {
            target: 1.0,
            current: 1.0,
            applied_factor: 1.0,
            clipped_base: None,
        }
    }
}

impl DynamicFovZoom {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn active(&self) -> bool {
        (self.applied_factor - 1.0).abs() > f32::EPSILON || self.clipped_base.is_some()
    }

    /// Recovers the underlying user/spec zoom without dynamic FOV.
    pub fn base_zoom(&self, effective_zoom: f32) -> f32 {
        if let Some(base) = self.clipped_base {
            base
        } else if self.applied_factor > 0.0 {
            effective_zoom / self.applied_factor
        } else {
            effective_zoom
        }
    }

    /// Strips the last frame's dynamic FOV factor before updating base zoom curves.
    pub fn remove(&mut self, effective_zoom: f32) -> f32 {
        let base = if self.active() {
            self.base_zoom(effective_zoom)
        } else {
            effective_zoom
        };
        self.applied_factor = 1.0;
        self.clipped_base = None;
        base
    }

    /// Updates dynamic FOV smoothing from velocity and returns the resulting effective zoom.
    #[allow(clippy::too_many_arguments)]
    pub fn update_and_apply(
        &mut self,
        dt: f32,
        base_zoom: f32,
        enabled: bool,
        amount: i32,
        smoothness: i32,
        can_apply: bool,
        vel: Vec2,
    ) -> f32 {
        self.target = if can_apply && enabled {
            let speed = (vel.x * vel.x + vel.y * vel.y).sqrt();
            let mult = 1.0 + speed / 10.0;
            let fov_amount = speed * (amount.clamp(0, 200) as f32 / 50.0) * mult;
            (1.0 + fov_amount / 500.0).clamp(MIN_FOV, MAX_FOV)
        } else {
            1.0
        };

        if smoothness > 0 {
            let factor = exponential_smooth_factor(smoothness);
            let step = (dt.max(0.0) * factor).min(1.0);
            self.current += (self.target - self.current) * step;
        } else {
            self.current = self.target;
        }
        self.current = self.current.max(MIN_FOV);

        self.applied_factor = 1.0;
        self.clipped_base = None;
        if base_zoom.is_finite() && base_zoom > 0.0 && self.current.is_finite() && self.current > 1.0
        {
            let scaled = base_zoom as f64 * self.current as f64;
            if scaled > f32::MAX as f64 {
                self.clipped_base = Some(base_zoom);
                return f32::MAX;
            }
            self.applied_factor = self.current;
            return scaled as f32;
        }
        base_zoom
    }
}

/// Snapshot metadata used to detect seeks, pauses, and state switches in freeview camera smoothing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FreeviewSnapshot {
    pub valid_state: bool,
    pub spectating: bool,
    pub use_position: bool,
    pub freeview: bool,
    pub client_state: i32,
    pub dummy: usize,
    pub is_demo: bool,
    pub demo_paused: bool,
    pub demo_speed: f32,
    pub demo_tick: i32,
    pub tick_speed: i32,
}

impl FreeviewSnapshot {
    pub fn is_mouse_freeview(&self) -> bool {
        self.valid_state && self.spectating && !self.use_position && self.freeview
    }
}

/// Exponential freeview smoothing for mouse-driven free spectate and demo playback.
#[derive(Clone, Copy, Debug, Default)]
pub struct FreeviewCameraSmoothing {
    pub active: bool,
    pub position: Vec2,
    previous: FreeviewSnapshot,
}

impl FreeviewCameraSmoothing {
    pub fn reset(&mut self) {
        self.active = false;
        self.position = Vec2::default();
        self.previous = FreeviewSnapshot::default();
    }

    pub fn update(
        &mut self,
        enabled: bool,
        smoothness: i32,
        input: FreeviewSnapshot,
        current: Vec2,
        target: Vec2,
        dt: f32,
    ) -> Vec2 {
        if !enabled || !input.is_mouse_freeview() || smoothness <= 0 {
            self.reset();
            return target;
        }

        let delta = dt.clamp(0.0, 0.25);
        let mut restart = !self.active
            || self.previous.client_state != input.client_state
            || self.previous.dummy != input.dummy
            || self.previous.is_demo != input.is_demo;

        if !restart && input.is_demo {
            let tick_delta = input.demo_tick - self.previous.demo_tick;
            let expected_ticks =
                (delta * input.demo_speed.max(0.0) * input.tick_speed.max(1) as f32).ceil() + 2.0;
            if self.previous.demo_paused != input.demo_paused
                || (self.previous.demo_speed - input.demo_speed).abs() > f32::EPSILON
                || tick_delta < 0
                || (input.demo_paused && tick_delta != 0)
                || tick_delta as f32 > expected_ticks
            {
                restart = true;
            }
        }

        if restart || !self.position.x.is_finite() || !self.position.y.is_finite() {
            self.position = if current.x.is_finite() && current.y.is_finite() {
                current
            } else {
                target
            };
        }

        self.active = true;
        self.previous = input;

        let half_life = 0.0012 * smoothness.clamp(1, 100) as f32;
        if half_life > 0.0 && delta > 0.0 {
            let step = (1.0 - (-delta / half_life).exp2()).clamp(0.0, 1.0);
            self.position += (target - self.position) * step;
        }
        self.position
    }
}

/// Computes normalized transition progress, returning `1.0` when `end <= start` to avoid `0/0 = NaN`.
pub fn transition_progress(now: f32, start: f32, end: f32) -> f32 {
    if end > start {
        (now - start) / (end - start)
    } else {
        1.0
    }
}

/// Returns starting base target for `scale_zoom`, reversing immediately from `current_zoom` if requested.
pub fn zoom_target_base_on_retarget(
    current_zoom: f32,
    smoothing_target: f32,
    factor: f32,
    zooming: bool,
    instant_reverse: bool,
    is_reset: bool,
) -> f32 {
    if zooming
        && instant_reverse
        && !is_reset
        && (factor - 1.0) * (smoothing_target - current_zoom) < 0.0
    {
        current_zoom
    } else if zooming {
        smoothing_target
    } else {
        current_zoom
    }
}

/// Frame-rate-independent exponential zoom damping in log-zoom space.
pub fn smooth_log_zoom_step(current: f32, target: f32, dt: f32, smoothness: i32) -> f32 {
    if !current.is_finite() || current <= 0.0 || !target.is_finite() || target <= 0.0 {
        return target;
    }
    if smoothness <= 0 {
        return target;
    }
    let s = smoothness.clamp(1, 100) as f32 / 100.0;
    let half_life = 0.015 + 0.145 * s * s;
    let ln_cur = current.ln();
    let ln_tgt = target.ln();
    if (ln_tgt - ln_cur).abs() <= 0.0002 {
        return target;
    }
    if !dt.is_finite() || dt <= 0.0 {
        return current;
    }
    let step = 1.0 - (-dt / half_life).exp2();
    (ln_cur + (ln_tgt - ln_cur) * step).exp()
}

/// Zeroes curve derivative when reversing zoom direction with instant reverse enabled.
pub fn zoom_derivative_on_retarget(
    current: f32,
    derivative: f32,
    target: f32,
    instant_reverse: bool,
) -> f32 {
    if instant_reverse && (target - current) * derivative < 0.0 {
        0.0
    } else {
        derivative
    }
}

/// High-level spectator/camera mode used to detect mode switches cleanly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpectatorCameraMode {
    #[default]
    Playing,
    Freeview,
    Follow,
    MultiView,
}

/// Snapshot metadata for smooth transitions across targets and camera modes.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpectatorTransitionSnapshot {
    pub valid_state: bool,
    pub spec_active: bool,
    pub multi_view_active: bool,
    pub spec_use_position: bool,
    pub spec_id: i32,
    pub demo_spec_id: i32,
    pub client_state: i32,
    pub dummy: usize,
    pub is_demo: bool,
    pub demo_paused: bool,
    pub demo_speed: f32,
    pub demo_tick: i32,
    pub tick_speed: i32,
}

impl SpectatorTransitionSnapshot {
    pub fn mode(&self) -> SpectatorCameraMode {
        if !self.spec_active {
            SpectatorCameraMode::Playing
        } else if self.multi_view_active {
            SpectatorCameraMode::MultiView
        } else if self.spec_use_position {
            SpectatorCameraMode::Follow
        } else {
            SpectatorCameraMode::Freeview
        }
    }
}

/// Bounded-time C1 smooth camera transition when switching spectator targets or modes.
#[derive(Clone, Copy, Debug, Default)]
pub struct SpectatorTransitionState {
    pub initialized: bool,
    pub transitioning: bool,
    pub position: Vec2,
    start_pos: Vec2,
    elapsed_s: f32,
    duration_s: f32,
    retargeted: bool,
    previous: SpectatorTransitionSnapshot,
}

impl SpectatorTransitionState {
    pub fn reset(&mut self) {
        self.initialized = false;
        self.transitioning = false;
        self.position = Vec2::default();
        self.start_pos = Vec2::default();
        self.elapsed_s = 0.0;
        self.duration_s = 0.0;
        self.retargeted = false;
        self.previous = SpectatorTransitionSnapshot::default();
    }

    pub fn update(
        &mut self,
        enabled: bool,
        smoothness: i32,
        input: SpectatorTransitionSnapshot,
        current: Vec2,
        target: Vec2,
        dt: f32,
    ) -> (Vec2, bool) {
        if !enabled || !input.valid_state || smoothness <= 0 {
            self.reset();
            return (target, false);
        }

        let delta_t = dt.clamp(0.0, 0.25);
        let mut hard_reset = !self.initialized
            || !self.position.x.is_finite()
            || !self.position.y.is_finite()
            || self.previous.client_state != input.client_state
            || self.previous.dummy != input.dummy
            || self.previous.is_demo != input.is_demo;

        if !hard_reset && input.is_demo {
            let tick_delta = input.demo_tick - self.previous.demo_tick;
            let expected_ticks =
                (delta_t * input.demo_speed.max(0.0) * input.tick_speed.max(1) as f32).ceil()
                    + 2.0;
            if tick_delta < 0 || tick_delta as f32 > expected_ticks {
                hard_reset = true;
            }
        }

        if hard_reset {
            self.initialized = true;
            self.transitioning = false;
            self.position = target;
            self.start_pos = target;
            self.elapsed_s = 0.0;
            self.duration_s = 0.0;
            self.retargeted = false;
            self.previous = input;
            return (target, false);
        }

        let prev_mode = self.previous.mode();
        let next_mode = input.mode();
        let mode_changed = prev_mode != next_mode;
        let target_changed = self.previous.spec_id != input.spec_id
            || self.previous.demo_spec_id != input.demo_spec_id
            || self.previous.spec_use_position != input.spec_use_position;

        if mode_changed || target_changed {
            if next_mode == SpectatorCameraMode::Freeview {
                // Entering freeview inherits current camera center cleanly via cursor sync.
                self.transitioning = false;
                self.position = target;
                self.start_pos = target;
                self.elapsed_s = 0.0;
                self.duration_s = 0.0;
                self.retargeted = false;
            } else {
                let was_transitioning = self.transitioning;
                let start = if was_transitioning {
                    self.position
                } else if current.x.is_finite() && current.y.is_finite() {
                    current
                } else {
                    self.position
                };
                self.start_pos = start;
                self.position = start;
                self.elapsed_s = 0.0;
                self.duration_s = compute_glide_duration(smoothness, 0.08, 0.34);
                self.retargeted = was_transitioning;
                self.transitioning = true;
            }
        }

        self.previous = input;

        if !self.transitioning {
            self.position = target;
            return (target, false);
        }

        if delta_t > 0.0 {
            self.elapsed_s += delta_t;
        }
        let duration = self.duration_s.max(0.001);
        let (next_pos, active) =
            step_glide_curve(self.start_pos, target, self.elapsed_s, duration, self.retargeted);
        self.position = next_pos;
        if !active {
            self.transitioning = false;
            self.retargeted = false;
        }
        (self.position, active)
    }
}

fn compute_glide_duration(smoothness: i32, min_dur: f32, span_dur: f32) -> f32 {
    let s = smoothness.clamp(10, 100) as f32 / 100.0;
    min_dur + span_dur * s * s
}

fn step_glide_curve(
    start_pos: Vec2,
    target: Vec2,
    elapsed_s: f32,
    duration_s: f32,
    retargeted: bool,
) -> (Vec2, bool) {
    let t = (elapsed_s / duration_s.max(0.001)).clamp(0.0, 1.0);
    if t >= 1.0 {
        return (target, false);
    }
    let ease = if retargeted {
        let inv = 1.0 - t;
        1.0 - inv * inv * inv
    } else {
        t * t * (3.0 - 2.0 * t)
    };
    (start_pos + (target - start_pos) * ease, true)
}

/// Snapshot metadata for smooth camera transitions when switching between main tee and dummy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DummyTransitionSnapshot {
    pub valid_state: bool,
    pub dummy_connected: bool,
    pub client_state: i32,
    pub dummy: usize,
    pub is_demo: bool,
}

/// Bounded-time C1 smooth camera transition when toggling between main tee and dummy.
#[derive(Clone, Copy, Debug, Default)]
pub struct DummyTransitionState {
    pub initialized: bool,
    pub transitioning: bool,
    pub position: Vec2,
    start_pos: Vec2,
    elapsed_s: f32,
    duration_s: f32,
    retargeted: bool,
    previous: DummyTransitionSnapshot,
}

impl DummyTransitionState {
    pub fn reset(&mut self) {
        self.initialized = false;
        self.transitioning = false;
        self.position = Vec2::default();
        self.start_pos = Vec2::default();
        self.elapsed_s = 0.0;
        self.duration_s = 0.0;
        self.retargeted = false;
        self.previous = DummyTransitionSnapshot::default();
    }

    pub fn update(
        &mut self,
        enabled: bool,
        smoothness: i32,
        input: DummyTransitionSnapshot,
        current: Vec2,
        target: Vec2,
        dt: f32,
    ) -> (Vec2, bool) {
        if !enabled || !input.valid_state || !input.dummy_connected || input.is_demo || smoothness <= 0 {
            self.reset();
            return (target, false);
        }

        let delta_t = dt.clamp(0.0, 0.25);
        let hard_reset = !self.initialized
            || !self.position.x.is_finite()
            || !self.position.y.is_finite()
            || self.previous.client_state != input.client_state
            || !self.previous.dummy_connected
            || self.previous.is_demo;

        if hard_reset {
            self.initialized = true;
            self.transitioning = false;
            self.position = target;
            self.start_pos = target;
            self.elapsed_s = 0.0;
            self.duration_s = 0.0;
            self.retargeted = false;
            self.previous = input;
            return (target, false);
        }

        if self.previous.dummy != input.dummy {
            let was_transitioning = self.transitioning;
            let start = if was_transitioning {
                self.position
            } else if current.x.is_finite() && current.y.is_finite() {
                current
            } else {
                self.position
            };
            self.start_pos = start;
            self.position = start;
            self.elapsed_s = 0.0;
            self.duration_s = compute_glide_duration(smoothness, 0.08, 0.34);
            self.retargeted = was_transitioning;
            self.transitioning = true;
        }

        self.previous = input;

        if !self.transitioning {
            self.position = target;
            return (target, false);
        }

        if delta_t > 0.0 {
            self.elapsed_s += delta_t;
        }
        let (next_pos, active) = step_glide_curve(
            self.start_pos,
            target,
            self.elapsed_s,
            self.duration_s,
            self.retargeted,
        );
        self.position = next_pos;
        if !active {
            self.transitioning = false;
            self.retargeted = false;
        }
        (self.position, active)
    }
}

/// Snapshot metadata for smooth camera transitions on local player death and respawn.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DeathTransitionSnapshot {
    pub valid_state: bool,
    pub spec_active: bool,
    pub local_alive: bool,
    pub death_seq: u64,
    pub client_state: i32,
    pub dummy: usize,
    pub is_demo: bool,
    pub demo_paused: bool,
    pub demo_speed: f32,
    pub demo_tick: i32,
    pub tick_speed: i32,
}

/// Bounded-time C1 smooth camera transition from death position to spawn on respawn.
#[derive(Clone, Copy, Debug, Default)]
pub struct DeathTransitionState {
    pub initialized: bool,
    pub transitioning: bool,
    pub position: Vec2,
    has_been_alive: bool,
    dead_hold: bool,
    start_pos: Vec2,
    elapsed_s: f32,
    duration_s: f32,
    retargeted: bool,
    previous: DeathTransitionSnapshot,
}

impl DeathTransitionState {
    pub fn reset(&mut self) {
        self.initialized = false;
        self.transitioning = false;
        self.position = Vec2::default();
        self.has_been_alive = false;
        self.dead_hold = false;
        self.start_pos = Vec2::default();
        self.elapsed_s = 0.0;
        self.duration_s = 0.0;
        self.retargeted = false;
        self.previous = DeathTransitionSnapshot::default();
    }

    pub fn update(
        &mut self,
        enabled: bool,
        smoothness: i32,
        input: DeathTransitionSnapshot,
        current: Vec2,
        target: Vec2,
        dt: f32,
    ) -> (Vec2, bool) {
        if !enabled || !input.valid_state || smoothness <= 0 {
            self.reset();
            return (target, false);
        }

        let delta_t = dt.clamp(0.0, 0.25);
        let mut hard_reset = !self.initialized
            || !self.position.x.is_finite()
            || !self.position.y.is_finite()
            || self.previous.client_state != input.client_state
            || self.previous.dummy != input.dummy
            || self.previous.is_demo != input.is_demo;

        if !hard_reset && input.is_demo {
            let tick_delta = input.demo_tick - self.previous.demo_tick;
            let expected_ticks =
                (delta_t * input.demo_speed.max(0.0) * input.tick_speed.max(1) as f32).ceil()
                    + 2.0;
            if tick_delta < 0 || tick_delta as f32 > expected_ticks {
                hard_reset = true;
            }
        }

        if hard_reset {
            self.initialized = true;
            self.transitioning = false;
            self.has_been_alive = input.local_alive && !input.spec_active;
            self.dead_hold = false;
            self.position = target;
            self.start_pos = target;
            self.elapsed_s = 0.0;
            self.duration_s = 0.0;
            self.retargeted = false;
            self.previous = input;
            return (target, false);
        }

        if input.spec_active {
            self.dead_hold = false;
            self.transitioning = false;
            self.retargeted = false;
            self.position = target;
            self.previous = input;
            return (target, false);
        }

        let died = input.death_seq != self.previous.death_seq
            || (self.previous.local_alive && !input.local_alive);

        if !input.local_alive {
            if self.has_been_alive || died {
                if !self.dead_hold {
                    self.position = if self.transitioning {
                        self.position
                    } else if current.x.is_finite() && current.y.is_finite() {
                        current
                    } else {
                        self.position
                    };
                    self.dead_hold = true;
                }
                self.transitioning = false;
                self.retargeted = false;
                self.previous = input;
                return (self.position, true);
            }
            self.position = target;
            self.previous = input;
            return (target, false);
        }

        self.has_been_alive = true;
        if self.dead_hold || died {
            let was_transitioning = self.transitioning;
            let start = if self.dead_hold || was_transitioning {
                self.position
            } else if current.x.is_finite() && current.y.is_finite() {
                current
            } else {
                self.position
            };
            self.start_pos = start;
            self.position = start;
            self.elapsed_s = 0.0;
            self.duration_s = compute_glide_duration(smoothness, 0.12, 0.58);
            self.retargeted = was_transitioning;
            self.dead_hold = false;
            self.transitioning = true;
        }

        self.previous = input;

        if !self.transitioning {
            self.position = target;
            return (target, false);
        }

        if delta_t > 0.0 {
            self.elapsed_s += delta_t;
        }
        let (next_pos, active) = step_glide_curve(
            self.start_pos,
            target,
            self.elapsed_s,
            self.duration_s,
            self.retargeted,
        );
        self.position = next_pos;
        if !active {
            self.transitioning = false;
            self.retargeted = false;
        }
        (self.position, active)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dynamic_fov_preserves_base_zoom_and_clamps() {
        let mut fov = DynamicFovZoom::default();
        let effective = fov.update_and_apply(0.5, 1.0, true, 50, 0, true, Vec2::new(30.0, 0.0));
        assert!(effective > 1.0 && effective <= 5.0);
        assert!((fov.base_zoom(effective) - 1.0).abs() < 1e-5);
        assert!((fov.remove(effective) - 1.0).abs() < 1e-5);
        assert!(!fov.active());
    }

    #[test]
    fn camera_drift_respects_reverse_and_disables_when_spec() {
        let mut drift = CameraDriftState::default();
        drift.update(0.1, true, 50, 0, false, true, 20.0);
        assert!(drift.current_offset.x > 0.0);
        drift.update(0.1, true, 50, 0, true, true, 20.0);
        assert!(drift.current_offset.x < 0.0);
        drift.update(0.1, true, 50, 0, false, false, 20.0);
        assert_eq!(drift.current_offset.x, 0.0);
    }

    #[test]
    fn freeview_smoothing_smooths_and_snaps_on_demo_seek() {
        let mut smooth = FreeviewCameraSmoothing::default();
        let snap = FreeviewSnapshot {
            valid_state: true,
            spectating: true,
            use_position: false,
            freeview: true,
            is_demo: true,
            demo_speed: 1.0,
            demo_tick: 100,
            tick_speed: 50,
            ..Default::default()
        };
        let p0 = smooth.update(true, 80, snap, Vec2::new(0.0, 0.0), Vec2::new(100.0, 0.0), 0.016);
        assert!(p0.x > 0.0 && p0.x < 100.0);
        let seek_snap = FreeviewSnapshot {
            demo_tick: 500,
            ..snap
        };
        let p1 = smooth.update(
            true,
            80,
            seek_snap,
            Vec2::new(400.0, 0.0),
            Vec2::new(500.0, 0.0),
            0.016,
        );
        assert!(p1.x >= 400.0 && p1.x <= 500.0);
    }

    #[test]
    fn instant_reverse_and_zero_duration_progress_behave_cleanly() {
        assert_eq!(transition_progress(5.0, 5.0, 5.0), 1.0);
        assert_eq!(zoom_target_base_on_retarget(1.5, 2.0, 0.8, true, true, false), 1.5);
        assert_eq!(zoom_derivative_on_retarget(1.5, 4.0, 1.0, true), 0.0);
    }

    #[test]
    fn smooth_log_zoom_eases_toward_target_without_changing_target() {
        assert_eq!(smooth_log_zoom_step(1.0, 2.0, 0.016, 0), 2.0);
        let mid = smooth_log_zoom_step(1.0, 2.0, 0.016, 80);
        assert!(mid > 1.0 && mid < 2.0);
        let back = smooth_log_zoom_step(mid, 0.5, 0.016, 80);
        assert!(back < mid && back > 0.5);
        let snapped = smooth_log_zoom_step(1.9999, 2.0, 0.016, 80);
        assert_eq!(snapped, 2.0);
    }

    #[test]
    fn spectator_transition_smooths_across_targets_and_modes() {
        let mut st = SpectatorTransitionState::default();
        let s1 = SpectatorTransitionSnapshot {
            valid_state: true,
            spec_active: true,
            spec_use_position: true,
            spec_id: 1,
            ..Default::default()
        };
        let (p0, active0) = st.update(true, 70, s1, Vec2::default(), Vec2::new(100.0, 0.0), 0.016);
        assert!(!active0);
        assert_eq!(p0.x, 100.0);

        // Switching to player 2 glides instead of snapping to x = 900.
        let s2 = SpectatorTransitionSnapshot {
            spec_id: 2,
            ..s1
        };
        let (p1, active1) =
            st.update(true, 70, s2, Vec2::new(100.0, 0.0), Vec2::new(900.0, 0.0), 0.016);
        assert!(active1);
        assert!(p1.x > 100.0 && p1.x < 900.0);

        // Switching to MultiView mid-flight keeps continuous motion & glides cleanly.
        let s3 = SpectatorTransitionSnapshot {
            multi_view_active: true,
            ..s2
        };
        let (p2, active2) = st.update(true, 70, s3, p1, Vec2::new(1200.0, 300.0), 0.016);
        assert!(active2);
        assert!(p2.x > p1.x && p2.x < 1200.0);
        assert!(p2.y > 0.0 && p2.y < 300.0);

        // Even a very fast moving target (3000 px/s) is caught up completely within transition duration.
        let mut fast_target = Vec2::new(1200.0, 300.0);
        let mut pos = p2;
        let mut still_active = active2;
        for _ in 0..30 {
            fast_target.x += 3000.0 * 0.016;
            let res = st.update(true, 70, s3, pos, fast_target, 0.016);
            pos = res.0;
            still_active = res.1;
        }
        assert!(!still_active);
        assert_eq!(pos, fast_target);
    }

    #[test]
    fn death_transition_holds_on_death_and_glides_on_respawn() {
        let mut st = DeathTransitionState::default();
        let alive = DeathTransitionSnapshot {
            valid_state: true,
            local_alive: true,
            ..Default::default()
        };
        // Initial frame snaps to spawn without gliding.
        let (p0, a0) = st.update(true, 50, alive, Vec2::default(), Vec2::new(100.0, 100.0), 0.016);
        assert!(!a0);
        assert_eq!(p0, Vec2::new(100.0, 100.0));

        // Player moves to (800, 300) and dies.
        let (p1, a1) = st.update(
            true,
            50,
            alive,
            Vec2::new(800.0, 300.0),
            Vec2::new(800.0, 300.0),
            0.016,
        );
        assert!(!a1);
        assert_eq!(p1, Vec2::new(800.0, 300.0));

        let dead = DeathTransitionSnapshot {
            local_alive: false,
            death_seq: 1,
            ..alive
        };
        let (p2, a2) = st.update(
            true,
            50,
            dead,
            Vec2::new(800.0, 300.0),
            Vec2::new(800.0, 300.0),
            0.016,
        );
        assert!(a2);
        assert_eq!(p2, Vec2::new(800.0, 300.0));

        // Player respawns back at (100, 100) -> camera smoothly glides instead of snapping.
        let respawned = DeathTransitionSnapshot {
            local_alive: true,
            death_seq: 1,
            ..alive
        };
        let (p3, a3) = st.update(
            true,
            50,
            respawned,
            p2,
            Vec2::new(100.0, 100.0),
            0.05,
        );
        assert!(a3);
        assert!(p3.x < 800.0 && p3.x > 100.0);
        assert!(p3.y < 300.0 && p3.y > 100.0);

        let mut pos = p3;
        let mut active = a3;
        for _ in 0..30 {
            let res = st.update(true, 50, respawned, pos, Vec2::new(100.0, 100.0), 0.02);
            pos = res.0;
            active = res.1;
        }
        assert!(!active);
        assert_eq!(pos, Vec2::new(100.0, 100.0));
    }

    #[test]
    fn dummy_transition_glides_on_switch_and_retargets_mid_flight() {
        let mut st = DummyTransitionState::default();
        let main_snap = DummyTransitionSnapshot {
            valid_state: true,
            dummy_connected: true,
            client_state: 1,
            dummy: 0,
            is_demo: false,
        };
        let (p0, a0) = st.update(
            true,
            65,
            main_snap,
            Vec2::default(),
            Vec2::new(100.0, 200.0),
            0.016,
        );
        assert!(!a0);
        assert_eq!(p0, Vec2::new(100.0, 200.0));

        // Switch to dummy located at (900, 200) -> smoothly glides from 100 toward 900.
        let dummy_snap = DummyTransitionSnapshot {
            dummy: 1,
            ..main_snap
        };
        let (p1, a1) = st.update(
            true,
            65,
            dummy_snap,
            Vec2::new(100.0, 200.0),
            Vec2::new(900.0, 200.0),
            0.05,
        );
        assert!(a1);
        assert!(p1.x > 100.0 && p1.x < 900.0);

        // Mid-flight switch back to main -> preserves current position and finishes at 100.
        let (p2, a2) = st.update(
            true,
            65,
            main_snap,
            p1,
            Vec2::new(100.0, 200.0),
            0.02,
        );
        assert!(a2);
        assert!((p2.x - p1.x).abs() < 120.0);

        let mut pos = p2;
        let mut active = a2;
        for _ in 0..40 {
            let res = st.update(true, 65, main_snap, pos, Vec2::new(100.0, 200.0), 0.02);
            pos = res.0;
            active = res.1;
        }
        assert!(!active);
        assert_eq!(pos, Vec2::new(100.0, 200.0));
    }
}
