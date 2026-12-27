//! Floating pet companion state and spring-damped movement simulation.

use renet_game::vmath::{Vec2, length, mix, normalize};

pub const DEFAULT_PET_SKIN: &str = "twinbop";

/// Input snapshot for updating the companion pet for the current render frame.
#[derive(Clone, Copy, Debug)]
pub struct PetInput {
    pub active: bool,
    pub player_pos: Vec2,
    pub dt_s: f32,
    pub now_s: f32,
    pub size_pct: i32,
    pub alpha_pct: i32,
    pub spec_active: bool,
    pub camera_center: Vec2,
    pub mouse_pos: Vec2,
    pub player_emote: i32,
}

/// Output geometry and render parameters produced by [`PetState::update`].
#[derive(Clone, Copy, Debug)]
pub struct PetRenderFrame {
    pub position: Vec2,
    pub dir: Vec2,
    pub size: f32,
    pub alpha: f32,
    pub emote: i32,
    pub got_air_jump: bool,
}

/// Persistent pet physics and fade state across frames.
#[derive(Clone, Copy, Debug)]
pub struct PetState {
    target: Vec2,
    position: Vec2,
    velocity: Vec2,
    dir: Vec2,
    alpha: f32,
}

impl Default for PetState {
    fn default() -> Self {
        Self {
            target: Vec2::default(),
            position: Vec2::default(),
            velocity: Vec2::default(),
            dir: Vec2::new(1.0, 0.0),
            alpha: 0.0,
        }
    }
}

impl PetState {
    /// Resets pet visibility on map change or disconnect.
    pub fn reset(&mut self) {
        self.alpha = 0.0;
        self.velocity = Vec2::default();
    }

    /// Advances pet motion and fade, returning render parameters when visible.
    pub fn update(&mut self, input: PetInput) -> Option<PetRenderFrame> {
        let dt = input.dt_s.clamp(0.0, 0.1);
        let scale = input.size_pct.clamp(10, 500) as f32 / 100.0;

        if input.active {
            let side = if self.position.x > input.player_pos.x {
                1.0
            } else {
                -1.0
            };
            self.target = Vec2::new(
                input.player_pos.x + (64.0 + scale * 32.0) * side,
                input.player_pos.y - (100.0 + scale * 32.0) + (input.now_s * 0.5).sin() * 8.0,
            );
            if self.alpha <= 0.0 {
                self.position = self.target;
                self.velocity = Vec2::default();
                self.dir = Vec2::new(1.0, 0.0);
            }
            self.alpha = (self.alpha + dt).min(1.0);
            self.position += self.velocity * dt;

            let delta_pos = self.target - self.position;
            let delta_len = length(delta_pos);
            if delta_len > 512.0 {
                self.alpha = 0.01;
            }

            const K: f32 = 50.0;
            const FRICTION: f32 = 0.01;
            let delta_damped = (self.velocity * (-2.0 * K.sqrt()) + delta_pos * K) * dt;
            let delta_wizzy =
                (self.velocity + delta_pos * (dt * 50.0)) * FRICTION.powf(dt) - self.velocity;
            self.velocity += mix(delta_damped, delta_wizzy, (delta_len / 64.0).clamp(0.0, 1.0));
        } else {
            self.alpha = (self.alpha - dt).max(0.0);
        }

        if self.alpha <= 0.0 {
            return None;
        }

        let (emote, dir_target) = if input.spec_active {
            let d = input.camera_center - self.target;
            let dir = if length(d) > 1.0 { normalize(d) } else { d };
            (0, dir)
        } else {
            let dir_mouse = if length(input.mouse_pos) > 1.0 {
                normalize(input.mouse_pos)
            } else {
                input.mouse_pos
            };
            let dir_vel = if length(self.velocity) > 1.0 {
                normalize(self.velocity)
            } else {
                self.velocity
            };
            let blend = (length(self.velocity) / 32.0).clamp(0.0, 1.0);
            (input.player_emote, mix(dir_mouse, dir_vel, blend))
        };

        self.dir = (dir_target + self.dir) * 0.5;
        let alpha_cfg = input.alpha_pct.clamp(10, 100) as f32 / 100.0;
        Some(PetRenderFrame {
            position: self.position,
            dir: self.dir,
            size: 64.0 * scale,
            alpha: self.alpha * alpha_cfg,
            emote,
            got_air_jump: self.velocity.y > -10.0,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pet_spawns_fades_and_resets_when_far() {
        let mut pet = PetState::default();
        let frame = pet
            .update(PetInput {
                active: true,
                player_pos: Vec2::new(100.0, 200.0),
                dt_s: 0.05,
                now_s: 0.0,
                size_pct: 60,
                alpha_pct: 90,
                spec_active: false,
                camera_center: Vec2::default(),
                mouse_pos: Vec2::new(10.0, 0.0),
                player_emote: 1,
            })
            .expect("visible");
        assert!(frame.alpha > 0.0);
        assert!((frame.size - 64.0 * 0.6).abs() < 0.01);

        let far = pet
            .update(PetInput {
                active: true,
                player_pos: Vec2::new(2000.0, 200.0),
                dt_s: 0.016,
                now_s: 1.0,
                size_pct: 60,
                alpha_pct: 90,
                spec_active: false,
                camera_center: Vec2::default(),
                mouse_pos: Vec2::new(10.0, 0.0),
                player_emote: 1,
            })
            .expect("visible");
        assert!(far.alpha < 0.02);
    }
}
