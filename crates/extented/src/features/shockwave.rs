//! Expanding GPU-refractive shockwave rings triggered on ground jumps.

use renet_game::vmath::Vec2;
use renet_graphics::screen::map_screen_to_world;

use crate::config::ExtentedConfig;

/// Maximum simultaneous active jump waves (kept within Vulkan 128-byte push constants).
pub const MAX_SHOCKWAVES: usize = 4;

#[derive(Clone, Copy, Debug)]
struct ActiveWave {
    world_pos: Vec2,
    age_s: f32,
    duration_s: f32,
    max_radius: f32,
    strength: f32,
}

/// Manages world-space ground-jump shockwaves and packs them into GPU uniforms.
#[derive(Clone, Debug, Default)]
pub struct ShockwaveTracker {
    waves: Vec<ActiveWave>,
}

impl ShockwaveTracker {
    pub fn reset(&mut self) {
        self.waves.clear();
    }

    /// Emits a refractive shockwave ring under a jumping tee when enabled.
    pub fn emit_jump(&mut self, foot_pos: Vec2, is_local: bool, ext: &ExtentedConfig) {
        if ext.jump_shockwave == 0 {
            return;
        }
        if !is_local && ext.jump_shockwave_others == 0 {
            return;
        }
        let max_tiles = ext.jump_shockwave_radius.clamp(10, 45) as f32 / 10.0;
        let max_radius = max_tiles * 32.0;
        let strength = 0.032 * (ext.jump_shockwave_strength.clamp(10, 200) as f32 / 100.0);
        if self.waves.len() >= MAX_SHOCKWAVES {
            self.waves.remove(0);
        }
        self.waves.push(ActiveWave {
            world_pos: foot_pos,
            age_s: 0.0,
            duration_s: 0.30,
            max_radius,
            strength,
        });
    }

    /// Advances waves by `dt_s` and returns normalized top-down `(cx, cy, radius_y, strength)` entries.
    pub fn step_and_pack(
        &mut self,
        dt_s: f32,
        cam_center: Vec2,
        cam_zoom: f32,
        world_aspect: f32,
        enabled: bool,
    ) -> (f32, Vec<[f32; 4]>) {
        if !enabled {
            self.waves.clear();
            return (world_aspect, Vec::new());
        }
        let dt = dt_s.clamp(0.0, 0.05);
        self.waves.retain_mut(|w| {
            w.age_s += dt;
            w.age_s < w.duration_s
        });
        if self.waves.is_empty() || world_aspect <= 0.001 {
            return (world_aspect, Vec::new());
        }
        let rect = map_screen_to_world(
            cam_center.x,
            cam_center.y,
            100.0,
            100.0,
            100.0,
            0.0,
            0.0,
            world_aspect,
            cam_zoom,
        );
        let world_w = (rect.bottom_right.x - rect.top_left.x).max(1.0);
        let world_h = (rect.bottom_right.y - rect.top_left.y).max(1.0);
        let packed = self
            .waves
            .iter()
            .take(MAX_SHOCKWAVES)
            .filter_map(|w| {
                let u = (w.world_pos.x - rect.top_left.x) / world_w;
                let v = (w.world_pos.y - rect.top_left.y) / world_h;
                if !(-0.25..=1.25).contains(&u) || !(-0.25..=1.25).contains(&v) {
                    return None;
                }
                let p = (w.age_s / w.duration_s).clamp(0.0, 1.0);
                // ease-out ring expansion, quadratic fade-out
                let ease = 1.0 - (1.0 - p).powi(3);
                let r_norm = (w.max_radius * ease) / world_h;
                let amp = w.strength * (1.0 - p).powi(2);
                Some([u, v, r_norm.max(0.001), amp])
            })
            .collect();
        (world_aspect, packed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shockwave_projects_center_and_expires() {
        let mut tracker = ShockwaveTracker::default();
        let mut ext = ExtentedConfig::default();
        ext.jump_shockwave = 1;
        ext.jump_shockwave_radius = 25;
        ext.jump_shockwave_strength = 100;

        tracker.emit_jump(Vec2::new(100.0, 200.0), true, &ext);
        let (aspect, waves) = tracker.step_and_pack(0.05, Vec2::new(100.0, 200.0), 1.0, 16.0 / 9.0, true);
        assert!((aspect - 16.0 / 9.0).abs() < 0.001);
        assert_eq!(waves.len(), 1);
        assert!((waves[0][0] - 0.5).abs() < 0.001);
        assert!((waves[0][1] - 0.5).abs() < 0.001);
        assert!(waves[0][2] > 0.0 && waves[0][3] > 0.0);

        for _ in 0..15 {
            let _ = tracker.step_and_pack(0.03, Vec2::new(100.0, 200.0), 1.0, 16.0 / 9.0, true);
        }
        let (_, empty) = tracker.step_and_pack(0.03, Vec2::new(100.0, 200.0), 1.0, 16.0 / 9.0, true);
        assert!(empty.is_empty());
    }
}
