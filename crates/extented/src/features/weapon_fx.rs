//! Pistol visual recoil, muzzle smoke puffs, and ejected brass shell casings.

use std::f32::consts::PI;

use renet_game::vmath::Vec2;
use renet_graphics::{ColorRgba, Graphics};
use renet_protocol::game::WEAPON_GUN;
use renet_protocol::system::MAX_CLIENTS;

use super::outlines::{OutlineMapGrid, OutlineTileKind};
use super::vector_fx::{emit_rotated_quad, hash01};
use crate::config::ExtentedConfig;

const MAX_SMOKE_PUFFS: usize = 96;
const MAX_SHELL_CASINGS: usize = 64;
const CASING_GRAVITY: f32 = 980.0;
const SMOKE_BUOYANCY: f32 = -52.0;

#[derive(Clone, Copy, Debug)]
struct SmokePuff {
    pos: Vec2,
    vel: Vec2,
    radius: f32,
    max_radius: f32,
    rot: f32,
    rot_speed: f32,
    age: f32,
    life: f32,
    alpha: f32,
    tone: f32,
}

#[derive(Clone, Copy, Debug)]
struct ShellCasing {
    pos: Vec2,
    vel: Vec2,
    rot: f32,
    rot_speed: f32,
    age: f32,
    life: f32,
    alpha: f32,
    bounces: u8,
}

/// Computes punchy pistol recoil `(kick_back, lift, muzzle_pitch_rad, override_default)`.
pub fn pistol_visual_recoil(
    ext: &ExtentedConfig,
    attack_ticks_passed: f32,
) -> (f32, f32, f32, bool) {
    if ext.pistol_recoil == 0 {
        return (0.0, 0.0, 0.0, false);
    }
    if !(0.0..11.0).contains(&attack_ticks_passed) {
        return (0.0, 0.0, 0.0, true);
    }
    let scale = ext.pistol_recoil_strength.clamp(25, 250) as f32 / 100.0;
    let u = (attack_ticks_passed / 11.0).clamp(0.0, 1.0);
    // rapid initial snap followed by smooth exponential recovery
    let rise = (attack_ticks_passed / 0.75).clamp(0.0, 1.0).powf(0.45);
    let decay = (1.0 - u).powf(1.85);
    let impulse = rise * decay;
    (
        impulse * 17.5 * scale,
        impulse * 6.5 * scale,
        impulse * 0.48 * scale,
        true,
    )
}

/// Stateful emitter and particle simulation for pistol smoke and shell casings.
#[derive(Clone, Debug)]
pub struct PistolFxTracker {
    smokes: Vec<SmokePuff>,
    casings: Vec<ShellCasing>,
    last_attack_ticks: Vec<i32>,
    last_weapons: Vec<i32>,
    shot_seq: u32,
}

impl Default for PistolFxTracker {
    fn default() -> Self {
        let count = MAX_CLIENTS as usize;
        Self {
            smokes: Vec::new(),
            casings: Vec::new(),
            last_attack_ticks: vec![-1; count],
            last_weapons: vec![-1; count],
            shot_seq: 0,
        }
    }
}

impl PistolFxTracker {
    pub fn reset(&mut self) {
        self.smokes.clear();
        self.casings.clear();
        self.last_attack_ticks.fill(-1);
        self.last_weapons.fill(-1);
        self.shot_seq = 0;
    }

    pub fn clear_client(&mut self, client_id: usize) {
        if let Some(slot) = self.last_attack_ticks.get_mut(client_id) {
            *slot = -1;
        }
        if let Some(slot) = self.last_weapons.get_mut(client_id) {
            *slot = -1;
        }
    }

    /// Detects real pistol fire while tracking every weapon to avoid hammer carry-over in Gores.
    #[allow(clippy::too_many_arguments)]
    pub fn observe_pistol_shot(
        &mut self,
        client_id: usize,
        weapon: i32,
        attack_tick: i32,
        attack_ticks_passed: f32,
        muzzle_pos: Vec2,
        breech_pos: Vec2,
        aim_dir: Vec2,
        alpha: f32,
        cfg: &ExtentedConfig,
    ) {
        if client_id >= self.last_attack_ticks.len() {
            return;
        }
        let prev_tick = self.last_attack_ticks[client_id];
        let prev_weapon = self.last_weapons[client_id];
        self.last_attack_ticks[client_id] = attack_tick;
        self.last_weapons[client_id] = weapon;
        if weapon != WEAPON_GUN || prev_weapon != WEAPON_GUN || alpha <= 0.01 {
            return;
        }
        if prev_tick < 0 || attack_tick <= prev_tick || !(0.0..=3.2).contains(&attack_ticks_passed) {
            return;
        }
        if cfg.pistol_smoke != 0 {
            self.spawn_smoke_burst(muzzle_pos, aim_dir, alpha);
        }
        if cfg.pistol_casings != 0 {
            self.spawn_casing(breech_pos, aim_dir, alpha);
        }
        self.shot_seq = self.shot_seq.wrapping_add(1);
    }

    fn spawn_smoke_burst(&mut self, muzzle_pos: Vec2, aim_dir: Vec2, alpha: f32) {
        let dir = safe_norm(aim_dir);
        let perp = Vec2::new(-dir.y, dir.x);
        for i in 0..5 {
            if self.smokes.len() >= MAX_SMOKE_PUFFS {
                self.smokes.remove(0);
            }
            let base = self.shot_seq.wrapping_mul(97).wrapping_add(i * 19);
            let s1 = hash01(base.wrapping_add(3));
            let s2 = hash01(base.wrapping_add(11));
            let s3 = hash01(base.wrapping_add(19));
            let fwd = 45.0 + s1 * 75.0;
            let lat = (s2 - 0.5) * 44.0;
            self.smokes.push(SmokePuff {
                pos: muzzle_pos + dir * (s1 * 5.0),
                vel: dir * fwd + perp * lat + Vec2::new(0.0, -14.0),
                radius: 3.8 + s3 * 2.4,
                max_radius: 13.0 + s1 * 8.0,
                rot: s2 * PI * 2.0,
                rot_speed: (s3 - 0.5) * 3.5,
                age: 0.0,
                life: 0.30 + s1 * 0.18,
                alpha: alpha * (0.48 + s2 * 0.22),
                tone: 0.80 + s3 * 0.16,
            });
        }
    }

    fn spawn_casing(&mut self, breech_pos: Vec2, aim_dir: Vec2, alpha: f32) {
        if self.casings.len() >= MAX_SHELL_CASINGS {
            self.casings.remove(0);
        }
        let base = self.shot_seq.wrapping_mul(131);
        let s1 = hash01(base.wrapping_add(71));
        let s2 = hash01(base.wrapping_add(113));
        let s3 = hash01(base.wrapping_add(149));
        let dir = safe_norm(aim_dir);
        let eject_side = if dir.x < 0.0 { 1.0 } else { -1.0 };
        let vx = eject_side * (58.0 + s1 * 64.0) - dir.x * 16.0;
        let vy = -155.0 - s2 * 70.0;
        self.casings.push(ShellCasing {
            pos: breech_pos,
            vel: Vec2::new(vx, vy),
            rot: s3 * PI,
            rot_speed: eject_side * (12.0 + s2 * 10.0),
            age: 0.0,
            life: 0.85 + s1 * 0.30,
            alpha,
            bounces: 0,
        });
    }

    /// Advances active smoke puffs and shell casings by `dt_s`.
    pub fn step(&mut self, dt_s: f32, grid: &OutlineMapGrid) {
        let dt = dt_s.clamp(0.0, 0.05);
        if dt <= 0.0 {
            return;
        }
        self.step_smoke(dt);
        self.step_casings(dt, grid);
    }

    fn step_smoke(&mut self, dt: f32) {
        let drag = (-5.5 * dt).exp();
        self.smokes.retain_mut(|puff| {
            puff.age += dt;
            if puff.age >= puff.life {
                return false;
            }
            puff.vel = puff.vel * drag + Vec2::new(0.0, SMOKE_BUOYANCY * dt);
            puff.pos += puff.vel * dt;
            puff.rot += puff.rot_speed * dt;
            true
        });
    }

    fn step_casings(&mut self, dt: f32, grid: &OutlineMapGrid) {
        self.casings.retain_mut(|casing| {
            casing.age += dt;
            if casing.age >= casing.life {
                return false;
            }
            casing.vel.y += CASING_GRAVITY * dt;
            let next = casing.pos + casing.vel * dt;
            let gx = (next.x / 32.0).floor() as i32;
            let gy = (next.y / 32.0).floor() as i32;
            if grid.get(gx, gy) == OutlineTileKind::Solid && casing.bounces < 3 {
                let cur_gy = (casing.pos.y / 32.0).floor() as i32;
                if cur_gy != gy {
                    casing.vel.y = -casing.vel.y * 0.42;
                    casing.vel.x *= 0.68;
                } else {
                    casing.vel.x = -casing.vel.x * 0.5;
                }
                casing.rot_speed *= -0.6;
                casing.bounces = casing.bounces.saturating_add(1);
            } else {
                casing.pos = next;
            }
            casing.rot += casing.rot_speed * dt;
            true
        });
    }

    /// Renders active muzzle smoke puffs and spinning brass shell casings.
    pub fn render(&self, gfx: &mut Graphics) {
        self.render_smoke(gfx);
        self.render_casings(gfx);
    }

    fn render_smoke(&self, gfx: &mut Graphics) {
        if self.smokes.is_empty() {
            return;
        }
        gfx.texture_clear();
        gfx.blend_normal();
        gfx.quads_begin();
        for puff in &self.smokes {
            let t = (puff.age / puff.life).clamp(0.0, 1.0);
            let a = puff.alpha * (1.0 - t).powf(1.4);
            let size = puff.radius + (puff.max_radius - puff.radius) * t.sqrt();
            let c = ColorRgba::new(puff.tone, puff.tone, puff.tone * 1.02, a);
            gfx.set_color(c);
            emit_rotated_quad(gfx, puff.pos, size * 1.4, size * 1.15, puff.rot);
            gfx.set_color(ColorRgba::new(puff.tone, puff.tone, puff.tone, a * 0.55));
            emit_rotated_quad(gfx, puff.pos, size * 0.9, size * 1.45, puff.rot + 0.78);
        }
        gfx.quads_end();
    }

    fn render_casings(&self, gfx: &mut Graphics) {
        if self.casings.is_empty() {
            return;
        }
        gfx.texture_clear();
        gfx.blend_normal();
        gfx.quads_begin();
        for casing in &self.casings {
            let t = (casing.age / casing.life).clamp(0.0, 1.0);
            let fade = if t > 0.65 { (1.0 - t) / 0.35 } else { 1.0 };
            let a = casing.alpha * fade;
            gfx.set_color_rgba(0.28, 0.20, 0.06, a);
            emit_rotated_quad(gfx, casing.pos, 7.2, 3.6, casing.rot);
            gfx.set_color_rgba(0.95, 0.76, 0.28, a);
            emit_rotated_quad(gfx, casing.pos, 5.6, 2.2, casing.rot);
            gfx.set_color_rgba(1.0, 0.94, 0.65, a * 0.85);
            emit_rotated_quad(gfx, casing.pos, 3.2, 0.9, casing.rot);
        }
        gfx.quads_end();
    }

    #[cfg(test)]
    pub(crate) fn counts(&self) -> (usize, usize) {
        (self.smokes.len(), self.casings.len())
    }
}

fn safe_norm(v: Vec2) -> Vec2 {
    let len = (v.x * v.x + v.y * v.y).sqrt();
    if len > 0.0001 {
        Vec2::new(v.x / len, v.y / len)
    } else {
        Vec2::new(1.0, 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use renet_protocol::game::WEAPON_HAMMER;

    #[test]
    fn recoil_kicks_strongly_and_recovers() {
        let mut ext = ExtentedConfig::default();
        ext.pistol_recoil = 1;
        ext.pistol_recoil_strength = 100;
        let (kick, lift, pitch, over) = pistol_visual_recoil(&ext, 1.0);
        let (kick_late, _, _, _) = pistol_visual_recoil(&ext, 12.0);
        assert!(over);
        assert!(kick > 12.0);
        assert!(lift > 4.0);
        assert!(pitch > 0.3);
        assert_eq!(kick_late, 0.0);
    }

    #[test]
    fn gores_hammer_swap_does_not_spawn_pistol_fx() {
        let mut tracker = PistolFxTracker::default();
        let mut ext = ExtentedConfig::default();
        ext.pistol_smoke = 1;
        ext.pistol_casings = 1;
        let grid = OutlineMapGrid::default();

        tracker.observe_pistol_shot(0, WEAPON_GUN, 10, 8.0, Vec2::default(), Vec2::default(), Vec2::new(1.0, 0.0), 1.0, &ext);
        tracker.observe_pistol_shot(0, WEAPON_HAMMER, 25, 0.5, Vec2::default(), Vec2::default(), Vec2::new(1.0, 0.0), 1.0, &ext);
        tracker.observe_pistol_shot(0, WEAPON_GUN, 25, 1.2, Vec2::default(), Vec2::default(), Vec2::new(1.0, 0.0), 1.0, &ext);
        assert_eq!(tracker.counts(), (0, 0));

        tracker.observe_pistol_shot(0, WEAPON_GUN, 40, 0.5, Vec2::new(30.0, 0.0), Vec2::new(12.0, 0.0), Vec2::new(1.0, 0.0), 1.0, &ext);
        assert_eq!(tracker.counts(), (5, 1));

        for _ in 0..35 {
            tracker.step(0.05, &grid);
        }
        assert_eq!(tracker.counts(), (0, 0));
    }
}
