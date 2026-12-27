//! Elastic squash-and-stretch spring deformation when tees are struck by hammer.

use std::f32::consts::PI;

use renet_game::vmath::Vec2;
use renet_graphics::Vec2 as GVec2;
use renet_protocol::system::MAX_CLIENTS;

use crate::config::ExtentedConfig;

#[derive(Clone, Copy, Debug, Default)]
struct ElasticSpring {
    age_s: f32,
    duration_s: f32,
    amplitude: f32,
    horizontal_bias: f32,
}

/// Tracks hammer-hit spring squash-and-stretch deformation across all clients.
#[derive(Clone, Debug)]
pub struct TeeElasticState {
    springs: Vec<ElasticSpring>,
}

impl Default for TeeElasticState {
    fn default() -> Self {
        Self {
            springs: vec![ElasticSpring::default(); MAX_CLIENTS as usize],
        }
    }
}

impl TeeElasticState {
    pub fn reset(&mut self) {
        for slot in &mut self.springs {
            *slot = ElasticSpring::default();
        }
    }

    pub fn clear_client(&mut self, client_id: usize) {
        if let Some(s) = self.springs.get_mut(client_id) {
            *s = ElasticSpring::default();
        }
    }

    /// Triggers a squash-and-stretch wobble along `impact_dir` for one tee.
    pub fn trigger(&mut self, client_id: usize, impact_dir: Vec2, strength: f32) {
        let Some(slot) = self.springs.get_mut(client_id) else {
            return;
        };
        let amp = strength.clamp(0.05, 0.42);
        let bias = if impact_dir.y.abs() > impact_dir.x.abs() {
            -1.0
        } else {
            1.0
        };
        slot.age_s = 0.0;
        slot.duration_s = 0.30;
        slot.amplitude = amp.max(slot.amplitude * 0.65);
        slot.horizontal_bias = bias;
    }

    /// Triggers elastic wobble on active tees near a hammer hit event.
    pub fn trigger_near(
        &mut self,
        event_pos: Vec2,
        impact_dir: Vec2,
        radius: f32,
        strength: f32,
        candidates: impl IntoIterator<Item = (usize, Vec2)>,
    ) {
        let r2 = radius * radius;
        for (cid, pos) in candidates {
            let dx = pos.x - event_pos.x;
            let dy = pos.y - event_pos.y;
            let d2 = dx * dx + dy * dy;
            if d2 <= r2 {
                let falloff = 1.0 - (d2.sqrt() / radius.max(1.0)) * 0.45;
                let dir = if impact_dir.x.abs() + impact_dir.y.abs() > 0.01 {
                    impact_dir
                } else {
                    Vec2::new(dx, dy)
                };
                self.trigger(cid, dir, strength * falloff);
            }
        }
    }

    /// Advances all active elastic springs by `dt_s`.
    pub fn step_all(&mut self, dt_s: f32) {
        let dt = dt_s.clamp(0.0, 0.05);
        if dt <= 0.0 {
            return;
        }
        for slot in &mut self.springs {
            if slot.duration_s <= 0.0 {
                continue;
            }
            slot.age_s += dt;
            if slot.age_s >= slot.duration_s {
                *slot = ElasticSpring::default();
            }
        }
    }

    /// Evaluates current area-preserving `(stretch_x, stretch_y)` for `client_id`.
    pub fn stretch_for(&self, client_id: usize, ext: &ExtentedConfig) -> GVec2 {
        if ext.tee_elastic == 0 {
            return GVec2::new(1.0, 1.0);
        }
        let Some(slot) = self.springs.get(client_id) else {
            return GVec2::new(1.0, 1.0);
        };
        if slot.duration_s <= 0.0 || slot.amplitude <= 0.001 {
            return GVec2::new(1.0, 1.0);
        }
        let u = (slot.age_s / slot.duration_s).clamp(0.0, 1.0);
        let scale = ext.tee_elastic_strength.clamp(20, 200) as f32 / 100.0;
        let envelope = (1.0 - u).powf(1.5);
        let osc = (u * PI * 3.5).cos();
        let deform = (slot.amplitude * scale * envelope * osc * slot.horizontal_bias).clamp(-0.42, 0.42);
        let sx = (1.0 - deform).clamp(0.58, 1.55);
        let sy = (1.0 / sx).clamp(0.62, 1.65);
        GVec2::new(sx, sy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_deforms_and_returns_to_identity() {
        let mut st = TeeElasticState::default();
        let mut ext = ExtentedConfig::default();
        ext.tee_elastic = 1;
        ext.tee_elastic_strength = 100;

        st.trigger(3, Vec2::new(1.0, 0.0), 0.28);
        let start = st.stretch_for(3, &ext);
        assert!(start.x < 0.9 && start.y > 1.1);
        assert!((start.x * start.y - 1.0).abs() < 0.05);

        for _ in 0..20 {
            st.step_all(0.02);
        }
        assert_eq!(st.stretch_for(3, &ext), GVec2::new(1.0, 1.0));
    }
}
