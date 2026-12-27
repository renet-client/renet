//! 3D floating wireframe particles (`re_3d_particles*`) for world and menu rendering.

use std::f32::consts::PI;
use std::sync::OnceLock;

use renet_game::vmath::Vec2;
use renet_graphics::{ColorRgba, Graphics, LineItem};
use renet_ui::UiRect;
use renet_ui::color::{ColorHsla, hsl_to_rgb};

use super::info_panel::unpack_hsla_color;
use crate::config::ExtentedConfig;

pub const PARTICLE_3D_CUBE: i32 = 0;
pub const PARTICLE_3D_HEART: i32 = 1;
pub const PARTICLE_3D_SNOWFLAKE: i32 = 2;
pub const PARTICLE_3D_MIXED: i32 = 3;

pub const PARTICLE_3D_COLOR_CUSTOM: i32 = 0;
pub const PARTICLE_3D_COLOR_RANDOM: i32 = 1;

pub const PARTICLE_3D_TARGET_TEE: i32 = 0;
pub const PARTICLE_3D_TARGET_CURSOR: i32 = 1;
pub const PARTICLE_3D_TARGET_BOTH: i32 = 2;
pub const PARTICLE_3D_TARGET_OFF: i32 = 3;

pub const DEFAULT_PARTICLES_3D_COLOR: u32 = 255;

const MAX_DELTA: f32 = 0.1;
const MAX_ACTOR_VEL: f32 = 1800.0;
const ACTOR_TELEPORT_JUMP: f32 = 350.0;
const PROJ_DIST: f32 = 600.0;
const PROJ_SCALE_MIN: f32 = 0.5;
const PROJ_SCALE_MAX: f32 = 1.6;
const PARTICLE_MAX_CUBE: usize = 12000;
const PARTICLE_MAX_HEART: usize = 8000;
const MAX_CELL_CHECKS: usize = 24;
const GLOW_ALPHA: f32 = 0.35;
const GLOW_OFFSET: f32 = 2.0;
const DENSITY_CELL_SPARSE: f32 = 120.0;
const DENSITY_CELL_DENSE: f32 = 14.0;
const UPDATE_EXPAND: f32 = 1.35;
const HEART_POINTS: usize = 8;
const HEART_LAYERS: usize = 2;
const HEART_THICKNESS: f32 = 0.28;
const HEART_SIZE_SCALE: f32 = 0.09;
const SNOWFLAKE_ARMS: usize = 6;

#[derive(Clone, Copy, Default)]
struct Vec3 {
    x: f32,
    y: f32,
    z: f32,
}

impl Vec3 {
    const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    fn dot(self, other: Self) -> f32 {
        self.x * other.x + self.y * other.y + self.z * other.z
    }

    fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
}

impl std::ops::Add for Vec3 {
    type Output = Self;
    fn add(self, r: Self) -> Self {
        Self::new(self.x + r.x, self.y + r.y, self.z + r.z)
    }
}

impl std::ops::Sub for Vec3 {
    type Output = Self;
    fn sub(self, r: Self) -> Self {
        Self::new(self.x - r.x, self.y - r.y, self.z - r.z)
    }
}

impl std::ops::Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, s: f32) -> Self {
        Self::new(self.x * s, self.y * s, self.z * s)
    }
}

impl std::ops::AddAssign for Vec3 {
    fn add_assign(&mut self, r: Self) {
        self.x += r.x;
        self.y += r.y;
        self.z += r.z;
    }
}

impl std::ops::SubAssign for Vec3 {
    fn sub_assign(&mut self, r: Self) {
        self.x -= r.x;
        self.y -= r.y;
        self.z -= r.z;
    }
}

const CUBE_VERTICES: [Vec3; 8] = [
    Vec3::new(-1.0, -1.0, -1.0),
    Vec3::new(1.0, -1.0, -1.0),
    Vec3::new(1.0, 1.0, -1.0),
    Vec3::new(-1.0, 1.0, -1.0),
    Vec3::new(-1.0, -1.0, 1.0),
    Vec3::new(1.0, -1.0, 1.0),
    Vec3::new(1.0, 1.0, 1.0),
    Vec3::new(-1.0, 1.0, 1.0),
];

const CUBE_EDGES: [[usize; 2]; 12] = [
    [0, 1],
    [1, 2],
    [2, 3],
    [3, 0],
    [4, 5],
    [5, 6],
    [6, 7],
    [7, 4],
    [0, 4],
    [1, 5],
    [2, 6],
    [3, 7],
];

struct Rotation {
    cx: f32,
    sx: f32,
    cy: f32,
    sy: f32,
    cz: f32,
    sz: f32,
}

impl Rotation {
    fn from_euler(rot: Vec3) -> Self {
        Self {
            cx: rot.x.cos(),
            sx: rot.x.sin(),
            cy: rot.y.cos(),
            sy: rot.y.sin(),
            cz: rot.z.cos(),
            sz: rot.z.sin(),
        }
    }

    fn rotate(&self, v: Vec3) -> Vec3 {
        let r = Vec3::new(v.x * self.cz - v.y * self.sz, v.x * self.sz + v.y * self.cz, v.z);
        let r = Vec3::new(r.x, r.y * self.cx - r.z * self.sx, r.y * self.sx + r.z * self.cx);
        Vec3::new(r.x * self.cy + r.z * self.sy, r.y, -r.x * self.sy + r.z * self.cy)
    }
}

fn project_point(pos: Vec3, center: Vec2) -> Vec2 {
    let scale = (PROJ_DIST / (PROJ_DIST + pos.z)).clamp(PROJ_SCALE_MIN, PROJ_SCALE_MAX);
    let rel = Vec2::new(pos.x - center.x, pos.y - center.y);
    center + rel * scale
}

fn heart_vertices() -> &'static [Vec3; HEART_POINTS] {
    static VERTS: OnceLock<[Vec3; HEART_POINTS]> = OnceLock::new();
    VERTS.get_or_init(|| {
        let mut out = [Vec3::default(); HEART_POINTS];
        for (i, slot) in out.iter_mut().enumerate() {
            let t = 2.0 * PI * i as f32 / HEART_POINTS as f32;
            let x = 16.0 * t.sin().powi(3);
            let y = 13.0 * t.cos() - 5.0 * (2.0 * t).cos() - 2.0 * (3.0 * t).cos() - (4.0 * t).cos();
            *slot = Vec3::new(x, -y, 0.0);
        }
        out
    })
}

fn push_snowflake_branch(
    segs: &mut Vec<(Vec3, Vec3)>,
    a_dir: Vec3,
    r: f32,
    arm_len: f32,
    z_tilt: f32,
) {
    let base = a_dir * r;
    let perp = Vec3::new(-a_dir.y, a_dir.x, z_tilt);
    let tip_a = (a_dir * (r + arm_len * 0.85)) + perp * arm_len;
    let tip_b = (a_dir * (r + arm_len * 0.85)) - perp * arm_len;
    segs.push((base, tip_a));
    segs.push((base, tip_b));
}

fn snowflake_segments() -> &'static Vec<(Vec3, Vec3)> {
    static SEGS: OnceLock<Vec<(Vec3, Vec3)>> = OnceLock::new();
    SEGS.get_or_init(|| {
        let mut segs = Vec::with_capacity(SNOWFLAKE_ARMS * 5 + 1);
        for i in 0..SNOWFLAKE_ARMS {
            let ang = 2.0 * PI * i as f32 / SNOWFLAKE_ARMS as f32;
            let dir = Vec3::new(ang.cos(), ang.sin(), 0.0);
            let z_tilt = if i % 2 == 0 { 0.35 } else { -0.35 };
            segs.push((Vec3::default(), dir * 1.15));
            push_snowflake_branch(&mut segs, dir, 0.45, 0.24, z_tilt);
            push_snowflake_branch(&mut segs, dir, 0.78, 0.19, -z_tilt);
        }
        // subtle transverse crystal axis gives depth even edge-on
        segs.push((Vec3::new(0.0, 0.0, -0.35), Vec3::new(0.0, 0.0, 0.35)));
        segs
    })
}

#[derive(Clone, Copy)]
struct Particle3D {
    pos: Vec3,
    vel: Vec3,
    rot: Vec3,
    rot_vel: Vec3,
    color: ColorRgba,
    size: f32,
    kind: i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct ConfigSnapshot {
    kind: i32,
    size_max: i32,
    density: i32,
    color_mode: i32,
    color: u32,
}

/// Independent 3D particle simulation and renderer for one bounded domain (world or menu).
pub struct Particles3DField {
    particles: Vec<Particle3D>,
    last_tee_pos: Option<Vec2>,
    last_cursor_pos: Option<Vec2>,
    snapshot: Option<ConfigSnapshot>,
    last_bounds_w: i32,
    last_bounds_h: i32,
    last_target_count: usize,
    rng_state: u64,
    grid_scratch: Vec<(i64, usize)>,
}

impl Default for Particles3DField {
    fn default() -> Self {
        Self {
            particles: Vec::new(),
            last_tee_pos: None,
            last_cursor_pos: None,
            snapshot: None,
            last_bounds_w: 0,
            last_bounds_h: 0,
            last_target_count: 0,
            rng_state: 0x9E37_79B9_7F4A_7C15,
            grid_scratch: Vec::new(),
        }
    }
}

impl Particles3DField {
    /// Clears all active particles and velocity tracking.
    pub fn reset(&mut self) {
        self.particles.clear();
        self.last_tee_pos = None;
        self.last_cursor_pos = None;
        self.snapshot = None;
        self.last_bounds_w = 0;
        self.last_bounds_h = 0;
        self.last_target_count = 0;
    }

    fn rand01(&mut self) -> f32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        ((x >> 40) as f32) / ((1u32 << 24) as f32)
    }

    fn rand_range(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.rand01()
    }

    fn pick_kind(&mut self, kind: i32) -> i32 {
        if kind == PARTICLE_3D_MIXED {
            match (self.rand01() * 3.0) as i32 {
                0 => PARTICLE_3D_CUBE,
                1 => PARTICLE_3D_HEART,
                _ => PARTICLE_3D_SNOWFLAKE,
            }
        } else {
            kind.clamp(PARTICLE_3D_CUBE, PARTICLE_3D_SNOWFLAKE)
        }
    }

    fn make_color(&mut self, cfg: &ExtentedConfig) -> ColorRgba {
        let base = unpack_hsla_color(cfg.particles_3d_color, 1.0);
        if cfg.particles_3d_color_mode == PARTICLE_3D_COLOR_RANDOM {
            let hue = self.rand01();
            return hsl_to_rgb(ColorHsla::new(hue, 0.85, 0.65, base.a));
        }
        base
    }

    fn sync_config(&mut self, cfg: &ExtentedConfig) {
        let snap = ConfigSnapshot {
            kind: cfg.particles_3d_type.clamp(0, 3),
            size_max: cfg.particles_3d_size_max.clamp(2, 200),
            density: cfg.particles_3d_density.clamp(1, 600),
            color_mode: cfg.particles_3d_color_mode.clamp(0, 1),
            color: cfg.particles_3d_color,
        };
        let structural = self.snapshot.is_none_or(|prev| {
            prev.kind != snap.kind || prev.size_max != snap.size_max || prev.density != snap.density
        });
        if structural {
            self.reset();
            self.snapshot = Some(snap);
            return;
        }
        if let Some(prev) = self.snapshot
            && (prev.color_mode != snap.color_mode || prev.color != snap.color)
        {
            for idx in 0..self.particles.len() {
                self.particles[idx].color = self.make_color(cfg);
            }
            self.snapshot = Some(snap);
        }
    }

    fn ensure_populated(&mut self, bounds: UiRect, cfg: &ExtentedConfig) {
        let bounds_w = bounds.w.round() as i32;
        let bounds_h = bounds.h.round() as i32;
        if bounds.w <= 0.0 || bounds.h <= 0.0 {
            return;
        }
        let kind = cfg.particles_3d_type.clamp(0, 3);
        let density = cfg.particles_3d_density.clamp(1, 600);
        let size_max = cfg.particles_3d_size_max.clamp(2, 200) as f32;
        let size_min = (size_max - 3.0).max(2.0);
        let depth = cfg.particles_3d_depth.clamp(10, 1000) as f32;
        let speed = cfg.particles_3d_speed.clamp(1, 500) as f32;
        let max_count = if kind == PARTICLE_3D_HEART {
            PARTICLE_MAX_HEART
        } else {
            PARTICLE_MAX_CUBE
        };

        let density_t = ((density - 1) as f32 / 599.0).clamp(0.0, 1.0);
        let cell = DENSITY_CELL_SPARSE + (DENSITY_CELL_DENSE - DENSITY_CELL_SPARSE) * density_t;
        let cols = (bounds.w / cell).round().max(1.0) as usize;
        let rows = (bounds.h / cell).round().max(1.0) as usize;
        let target_count = (cols * rows).clamp(48, max_count);

        let refill = self.particles.len() != target_count
            || bounds_w != self.last_bounds_w
            || bounds_h != self.last_bounds_h
            || target_count != self.last_target_count;
        if !refill {
            return;
        }

        self.particles.clear();
        self.particles.reserve(target_count);
        let fill_cols = ((target_count as f32 * bounds.w / bounds.h).sqrt().ceil() as usize).max(1);
        let fill_rows = (target_count.div_ceil(fill_cols)).max(1);
        let cell_w = bounds.w / fill_cols as f32;
        let cell_h = bounds.h / fill_rows as f32;

        for i in 0..target_count {
            let col = i % fill_cols;
            let row = i / fill_cols;
            let mut dir = Vec3::new(self.rand_range(-1.0, 1.0), self.rand_range(-1.0, 1.0), 0.0);
            let len = dir.len();
            dir = if len < 0.001 {
                Vec3::new(1.0, 0.0, 0.0)
            } else {
                dir * (1.0 / len)
            };
            let x = (bounds.x + (col as f32 + self.rand_range(0.15, 0.85)) * cell_w)
                .clamp(bounds.x, bounds.x + bounds.w);
            let y = (bounds.y + (row as f32 + self.rand_range(0.15, 0.85)) * cell_h)
                .clamp(bounds.y, bounds.y + bounds.h);
            let p_kind = self.pick_kind(kind);
            let size = self.rand_range(size_min, size_max);
            let color = self.make_color(cfg);
            let pos = Vec3::new(x, y, self.rand_range(-depth, depth));
            let rot = Vec3::new(
                self.rand_range(-0.35, 0.35),
                self.rand_range(-0.35, 0.35),
                self.rand_range(0.0, 2.0 * PI),
            );
            let rot_vel = Vec3::new(
                self.rand_range(-0.55, 0.55),
                self.rand_range(-0.55, 0.55),
                self.rand_range(-0.85, 0.85),
            );
            self.particles.push(Particle3D {
                pos,
                vel: dir * speed,
                rot,
                rot_vel,
                color,
                size,
                kind: p_kind,
            });
        }
        self.last_bounds_w = bounds_w;
        self.last_bounds_h = bounds_h;
        self.last_target_count = target_count;
    }

    /// Advances simulation for the current frame and returns visible render cull bounds.
    #[allow(clippy::too_many_arguments)]
    pub fn step(
        &mut self,
        dt: f32,
        bounds: UiRect,
        screen_rect: UiRect,
        camera_center: Vec2,
        tee_pos: Option<Vec2>,
        cursor_pos: Option<Vec2>,
        cfg: &ExtentedConfig,
    ) -> Option<UiRect> {
        let delta = dt.clamp(0.0, MAX_DELTA);
        if delta <= 0.0 || bounds.w <= 0.0 || bounds.h <= 0.0 {
            return None;
        }
        self.sync_config(cfg);
        self.ensure_populated(bounds, cfg);

        let tee_state = track_actor_velocity(&mut self.last_tee_pos, tee_pos, delta);
        let cursor_state = track_actor_velocity(&mut self.last_cursor_pos, cursor_pos, delta);

        let view_margin = cfg.particles_3d_view_margin.clamp(0, 1000) as f32;
        let size_max = cfg.particles_3d_size_max.clamp(2, 200) as f32;
        let cull_pad = size_max * PROJ_SCALE_MAX + 8.0;
        let cull_half_w = screen_rect.w * 0.5 / PROJ_SCALE_MIN + cull_pad;
        let cull_half_h = screen_rect.h * 0.5 / PROJ_SCALE_MIN + cull_pad;
        let render_bounds = UiRect::new(
            camera_center.x - cull_half_w - view_margin,
            camera_center.y - cull_half_h - view_margin,
            (cull_half_w + view_margin) * 2.0,
            (cull_half_h + view_margin) * 2.0,
        );

        let update_half_w = ((cull_half_w + view_margin) * UPDATE_EXPAND).max(500.0);
        let update_half_h = ((cull_half_h + view_margin) * UPDATE_EXPAND).max(500.0);
        let update_bounds = UiRect::new(
            camera_center.x - update_half_w,
            camera_center.y - update_half_h,
            update_half_w * 2.0,
            update_half_h * 2.0,
        );

        let active = self.step_particles(
            delta,
            bounds,
            update_bounds,
            camera_center,
            tee_state,
            cursor_state,
            cfg,
        );
        if cfg.particles_3d_collide != 0 {
            self.resolve_collisions(&active, size_max);
        }
        Some(render_bounds)
    }

    #[allow(clippy::too_many_arguments)]
    fn step_particles(
        &mut self,
        delta: f32,
        bounds: UiRect,
        update_bounds: UiRect,
        camera_center: Vec2,
        tee_state: Option<ActorMotion>,
        cursor_state: Option<ActorMotion>,
        cfg: &ExtentedConfig,
    ) -> Vec<usize> {
        let depth = cfg.particles_3d_depth.clamp(10, 1000) as f32;
        let speed = cfg.particles_3d_speed.clamp(1, 500) as f32;
        let max_speed = (speed * 5.0).max(60.0);
        let push_r = cfg.particles_3d_push_radius.clamp(0, 1000) as f32;
        let push_s = cfg.particles_3d_push_strength.clamp(0, 2000) as f32;
        let max_x = bounds.x + bounds.w;
        let max_y = bounds.y + bounds.h;
        let u_max_x = update_bounds.x + update_bounds.w;
        let u_max_y = update_bounds.y + update_bounds.h;

        let mut active = Vec::with_capacity(256);
        for (i, part) in self.particles.iter_mut().enumerate() {
            if part.pos.x < update_bounds.x
                || part.pos.x > u_max_x
                || part.pos.y < update_bounds.y
                || part.pos.y > u_max_y
            {
                continue;
            }
            active.push(i);
            part.pos += part.vel * delta;
            part.rot += part.rot_vel * delta;

            if let Some(tee) = tee_state {
                apply_tee_physics(part, tee, push_r, push_s, delta, i);
            }
            if let Some(cursor) = cursor_state {
                apply_cursor_physics(part, cursor, camera_center, push_r, push_s, delta, i);
            }

            stabilize_particle_speed(part, speed, max_speed, delta, i);
            clamp_particle_to_bounds(part, bounds, max_x, max_y, depth);
        }
        active
    }

    fn resolve_collisions(&mut self, active: &[usize], size_max: f32) {
        if active.len() <= 1 {
            return;
        }
        let cell_size = (size_max * 2.2).max(16.0);
        self.grid_scratch.clear();
        self.grid_scratch.reserve(active.len());
        for &idx in active {
            let p = self.particles[idx].pos;
            let cx = (p.x / cell_size).floor() as i32;
            let cy = (p.y / cell_size).floor() as i32;
            self.grid_scratch.push((pack_cell(cx, cy), idx));
        }
        self.grid_scratch.sort_unstable_by_key(|e| e.0);

        let mut run_start = 0;
        while run_start < self.grid_scratch.len() {
            let key = self.grid_scratch[run_start].0;
            let mut run_end = run_start + 1;
            while run_end < self.grid_scratch.len() && self.grid_scratch[run_end].0 == key {
                run_end += 1;
            }
            let (cx, cy) = unpack_cell(key);
            let neighbors = [
                pack_cell(cx + 1, cy),
                pack_cell(cx - 1, cy + 1),
                pack_cell(cx, cy + 1),
                pack_cell(cx + 1, cy + 1),
            ];
            let local_end = run_end.min(run_start + MAX_CELL_CHECKS);
            for a in run_start..local_end {
                let ia = self.grid_scratch[a].1;
                for b in (a + 1)..local_end {
                    let ib = self.grid_scratch[b].1;
                    collide_particle_pair(&mut self.particles, ia, ib);
                }
                for nkey in neighbors {
                    let nstart = self.grid_scratch.partition_point(|e| e.0 < nkey);
                    let mut k = 0;
                    while nstart + k < self.grid_scratch.len()
                        && self.grid_scratch[nstart + k].0 == nkey
                        && k < MAX_CELL_CHECKS
                    {
                        let ib = self.grid_scratch[nstart + k].1;
                        collide_particle_pair(&mut self.particles, ia, ib);
                        k += 1;
                    }
                }
            }
            run_start = run_end;
        }
    }

    /// Updates and renders 3D particles inside `bounds` using the active projection center.
    #[allow(clippy::too_many_arguments)]
    pub fn update_and_render(
        &mut self,
        gfx: &mut Graphics,
        dt: f32,
        bounds: UiRect,
        screen_rect: UiRect,
        camera_center: Vec2,
        tee_pos: Option<Vec2>,
        cursor_pos: Option<Vec2>,
        cfg: &ExtentedConfig,
    ) {
        let Some(cull) = self.step(
            dt,
            bounds,
            screen_rect,
            camera_center,
            tee_pos,
            cursor_pos,
            cfg,
        ) else {
            return;
        };
        self.render(gfx, cull, camera_center, cfg);
    }

    fn render(&self, gfx: &mut Graphics, cull: UiRect, center: Vec2, cfg: &ExtentedConfig) {
        if self.particles.is_empty() {
            return;
        }
        let base_alpha = (cfg.particles_3d_alpha.clamp(1, 100) as f32 / 100.0).clamp(0.0, 1.0);
        if base_alpha <= 0.0 {
            return;
        }
        let glow = cfg.particles_3d_glow != 0;
        let glow_offset = Vec3::new(-GLOW_OFFSET, -GLOW_OFFSET, 0.0);
        let cull_max_x = cull.x + cull.w;
        let cull_max_y = cull.y + cull.h;

        gfx.texture_clear();
        gfx.lines_begin();
        for part in &self.particles {
            if part.pos.x < cull.x
                || part.pos.x > cull_max_x
                || part.pos.y < cull.y
                || part.pos.y > cull_max_y
            {
                continue;
            }
            if glow {
                draw_particle(gfx, part, part.pos + glow_offset, center, base_alpha * GLOW_ALPHA);
            }
            draw_particle(gfx, part, part.pos, center, base_alpha);
        }
        gfx.lines_end();
    }
}

#[derive(Clone, Copy)]
struct ActorMotion {
    prev: Vec2,
    pos: Vec2,
    vel: Vec2,
    swept: bool,
}

fn track_actor_velocity(
    prev: &mut Option<Vec2>,
    current: Option<Vec2>,
    delta: f32,
) -> Option<ActorMotion> {
    let pos = current?;
    let (prev_pos, vel, swept) = prev
        .map(|old| {
            let diff = pos - old;
            let dist = (diff.x * diff.x + diff.y * diff.y).sqrt();
            if dist > ACTOR_TELEPORT_JUMP || dist <= 0.0001 {
                (pos, Vec2::default(), false)
            } else {
                let speed = (dist / delta).min(MAX_ACTOR_VEL);
                (old, Vec2::new(diff.x / dist * speed, diff.y / dist * speed), true)
            }
        })
        .unwrap_or((pos, Vec2::default(), false));
    *prev = Some(pos);
    Some(ActorMotion {
        prev: prev_pos,
        pos,
        vel,
        swept,
    })
}

fn closest_point_on_segment_2d(p: Vec2, a: Vec2, b: Vec2) -> (Vec2, f32) {
    let ab = b - a;
    let ab_sq = ab.x * ab.x + ab.y * ab.y;
    if ab_sq <= 0.0001 {
        let d = p - b;
        return (b, d.x * d.x + d.y * d.y);
    }
    let ap = p - a;
    let t = ((ap.x * ab.x + ap.y * ab.y) / ab_sq).clamp(0.0, 1.0);
    let closest = Vec2::new(a.x + ab.x * t, a.y + ab.y * t);
    let d = p - closest;
    (closest, d.x * d.x + d.y * d.y)
}

fn apply_contact_impulse(
    part: &mut Particle3D,
    dir_2d: Vec2,
    dist: f32,
    hit_r: f32,
    core_r: f32,
    inv_scale: f32,
    actor_vel: Vec2,
    push_s: f32,
    delta: f32,
    idx: usize,
) {
    let factor = 1.0 - dist / hit_r;
    let shove = factor * (push_s / 120.0).clamp(0.35, 3.0);
    part.vel.x += (dir_2d.x * push_s * factor * delta + actor_vel.x * 1.4 * shove * delta) * inv_scale;
    part.vel.y += (dir_2d.y * push_s * factor * delta + actor_vel.y * 1.4 * shove * delta) * inv_scale;
    let z_sign = if idx.is_multiple_of(2) { 1.0 } else { -1.0 };
    part.vel.z += z_sign * push_s * 0.15 * factor * delta;

    // nudge core overlaps outward so fast sweeps visibly part particles immediately
    if dist < core_r {
        let pen = (core_r - dist) * 0.35 * inv_scale;
        part.pos.x += dir_2d.x * pen;
        part.pos.y += dir_2d.y * pen;
    }

    let torque = (dir_2d.x * actor_vel.y - dir_2d.y * actor_vel.x) * 0.00004 * factor;
    part.rot_vel.z = (part.rot_vel.z + torque).clamp(-4.0, 4.0);
    part.rot_vel.x = (part.rot_vel.x + dir_2d.y * push_s * 0.0005 * factor * delta).clamp(-3.0, 3.0);
    part.rot_vel.y = (part.rot_vel.y - dir_2d.x * push_s * 0.0005 * factor * delta).clamp(-3.0, 3.0);
}

fn contact_direction(delta_vec: Vec2, dist: f32, actor_vel: Vec2, idx: usize) -> Vec2 {
    if dist > 0.001 {
        return Vec2::new(delta_vec.x / dist, delta_vec.y / dist);
    }
    let vel_len = (actor_vel.x * actor_vel.x + actor_vel.y * actor_vel.y).sqrt();
    if vel_len > 0.001 {
        return Vec2::new(-actor_vel.y / vel_len, actor_vel.x / vel_len);
    }
    let ang = (idx as f32) * 2.399_963_2;
    Vec2::new(ang.cos(), ang.sin())
}

fn apply_tee_physics(
    part: &mut Particle3D,
    tee: ActorMotion,
    push_r: f32,
    push_s: f32,
    delta: f32,
    idx: usize,
) {
    if push_s <= 0.0 || push_r <= 0.0 {
        return;
    }
    let hit_r = push_r + part.size;
    let p_xy = Vec2::new(part.pos.x, part.pos.y);
    let (closest, dist_sq) = if tee.swept {
        closest_point_on_segment_2d(p_xy, tee.prev, tee.pos)
    } else {
        let d = p_xy - tee.pos;
        (tee.pos, d.x * d.x + d.y * d.y)
    };
    if dist_sq >= hit_r * hit_r {
        return;
    }
    let dist = dist_sq.sqrt();
    let dir = contact_direction(p_xy - closest, dist, tee.vel, idx);
    apply_contact_impulse(
        part,
        dir,
        dist,
        hit_r,
        part.size + 14.0,
        1.0,
        tee.vel,
        push_s,
        delta,
        idx,
    );
}

fn apply_cursor_physics(
    part: &mut Particle3D,
    cursor: ActorMotion,
    center: Vec2,
    push_r: f32,
    push_s: f32,
    delta: f32,
    idx: usize,
) {
    if push_s <= 0.0 || push_r <= 0.0 {
        return;
    }
    let scale = (PROJ_DIST / (PROJ_DIST + part.pos.z)).clamp(PROJ_SCALE_MIN, PROJ_SCALE_MAX);
    let proj = project_point(part.pos, center);
    let part_r = part.size * scale * 0.9;
    let hit_r = push_r + part_r;
    let (closest, dist_sq) = if cursor.swept {
        closest_point_on_segment_2d(proj, cursor.prev, cursor.pos)
    } else {
        let d = proj - cursor.pos;
        (cursor.pos, d.x * d.x + d.y * d.y)
    };
    if dist_sq >= hit_r * hit_r {
        return;
    }
    let dist = dist_sq.sqrt();
    let dir = contact_direction(proj - closest, dist, cursor.vel, idx);
    apply_contact_impulse(
        part,
        dir,
        dist,
        hit_r,
        part_r + 12.0,
        1.0 / scale,
        cursor.vel,
        push_s,
        delta,
        idx,
    );
}

fn stabilize_particle_speed(
    part: &mut Particle3D,
    cruise_speed: f32,
    max_speed: f32,
    delta: f32,
    idx: usize,
) {
    let speed = part.vel.len();
    if speed <= 0.001 {
        let ang = (idx as f32) * 2.399_963_2;
        part.vel = Vec3::new(ang.cos(), ang.sin(), 0.0) * cruise_speed;
    } else {
        let next_speed = if speed > cruise_speed {
            let damp = (-3.0 * delta).exp();
            (cruise_speed + (speed - cruise_speed) * damp).min(max_speed)
        } else {
            let restore = 1.0 - (-2.5 * delta).exp();
            speed + (cruise_speed - speed) * restore
        };
        part.vel = part.vel * (next_speed / speed);
    }

    // softly settle spin impulses toward gentle cruise tumble
    let spin_damp = (-1.5 * delta).exp();
    part.rot_vel.x = (part.rot_vel.x * spin_damp).clamp(-4.0, 4.0);
    part.rot_vel.y = (part.rot_vel.y * spin_damp).clamp(-4.0, 4.0);
    if part.rot_vel.z.abs() > 0.85 {
        part.rot_vel.z *= spin_damp;
    }
}

fn clamp_particle_to_bounds(part: &mut Particle3D, bounds: UiRect, max_x: f32, max_y: f32, depth: f32) {
    if part.pos.z < -depth {
        part.pos.z = -depth;
        part.vel.z = part.vel.z.abs();
    } else if part.pos.z > depth {
        part.pos.z = depth;
        part.vel.z = -part.vel.z.abs();
    }
    if part.pos.x < bounds.x {
        part.pos.x = bounds.x;
        part.vel.x = part.vel.x.abs();
    } else if part.pos.x > max_x {
        part.pos.x = max_x;
        part.vel.x = -part.vel.x.abs();
    }
    if part.pos.y < bounds.y {
        part.pos.y = bounds.y;
        part.vel.y = part.vel.y.abs();
    } else if part.pos.y > max_y {
        part.pos.y = max_y;
        part.vel.y = -part.vel.y.abs();
    }
}

fn pack_cell(cx: i32, cy: i32) -> i64 {
    ((cx as i64) << 32) | ((cy as u32) as i64)
}

fn unpack_cell(key: i64) -> (i32, i32) {
    ((key >> 32) as i32, key as i32)
}

fn collide_particle_pair(particles: &mut [Particle3D], ia: usize, ib: usize) {
    let (a_pos, a_vel, a_size) = (particles[ia].pos, particles[ia].vel, particles[ia].size);
    let (b_pos, b_vel, b_size) = (particles[ib].pos, particles[ib].vel, particles[ib].size);
    let diff = a_pos - b_pos;
    let radius = (a_size + b_size) * 0.65;
    let dist_sq = diff.dot(diff);
    if dist_sq <= 0.0001 || dist_sq >= radius * radius {
        return;
    }
    let dist = dist_sq.sqrt();
    let dir = diff * (1.0 / dist);
    let pen = radius - dist;
    let mass_a = a_size.max(1.0);
    let mass_b = b_size.max(1.0);
    let inv_mass = 1.0 / mass_a + 1.0 / mass_b;
    particles[ia].pos += dir * (pen * (mass_b / (mass_a + mass_b)));
    particles[ib].pos -= dir * (pen * (mass_a / (mass_a + mass_b)));

    let rel_along = (a_vel - b_vel).dot(dir);
    if rel_along < 0.0 {
        let impulse = -(1.75 * rel_along) / inv_mass;
        particles[ia].vel += dir * (impulse / mass_a);
        particles[ib].vel -= dir * (impulse / mass_b);
        let spin_kick = (dir.x * (a_vel.y - b_vel.y) - dir.y * (a_vel.x - b_vel.x)) * 0.0015;
        particles[ia].rot_vel.z = (particles[ia].rot_vel.z + spin_kick).clamp(-4.0, 4.0);
        particles[ib].rot_vel.z = (particles[ib].rot_vel.z - spin_kick).clamp(-4.0, 4.0);
    }
}

fn draw_particle(
    gfx: &mut Graphics,
    part: &Particle3D,
    render_pos: Vec3,
    center: Vec2,
    final_alpha: f32,
) {
    if final_alpha <= 0.0 {
        return;
    }
    gfx.set_color(ColorRgba::new(
        part.color.r,
        part.color.g,
        part.color.b,
        part.color.a * final_alpha,
    ));
    let rot = Rotation::from_euler(part.rot);
    match part.kind {
        PARTICLE_3D_HEART => draw_heart(gfx, &rot, render_pos, part.size, center),
        PARTICLE_3D_SNOWFLAKE => draw_snowflake(gfx, &rot, render_pos, part.size, center),
        _ => draw_cube(gfx, &rot, render_pos, part.size, center),
    }
}

fn draw_cube(gfx: &mut Graphics, rot: &Rotation, pos: Vec3, size: f32, center: Vec2) {
    let mut projected = [Vec2::default(); 8];
    for (i, v) in CUBE_VERTICES.iter().enumerate() {
        projected[i] = project_point(rot.rotate(*v * size) + pos, center);
    }
    let mut lines = [LineItem::default(); 12];
    for (i, [a, b]) in CUBE_EDGES.iter().enumerate() {
        let pa = projected[*a];
        let pb = projected[*b];
        lines[i] = LineItem::new(pa.x, pa.y, pb.x, pb.y);
    }
    gfx.lines_draw(&lines);
}

fn draw_heart(gfx: &mut Graphics, rot: &Rotation, pos: Vec3, size: f32, center: Vec2) {
    let verts = heart_vertices();
    let scale = size * HEART_SIZE_SCALE;
    let mut projected = [[Vec2::default(); HEART_POINTS]; HEART_LAYERS];
    for (layer, slot) in projected.iter_mut().enumerate() {
        let layer_t = if layer == 0 { -1.0 } else { 1.0 };
        let z = layer_t * (size * HEART_THICKNESS);
        let layer_scale = 1.0 - layer_t.abs() * 0.06;
        for i in 0..HEART_POINTS {
            let local = Vec3::new(verts[i].x * scale * layer_scale, verts[i].y * scale * layer_scale, z);
            slot[i] = project_point(rot.rotate(local) + pos, center);
        }
    }
    let mut lines = [LineItem::default(); HEART_POINTS * 3];
    let mut idx = 0;
    for layer in &projected {
        for i in 0..HEART_POINTS {
            let next = (i + 1) % HEART_POINTS;
            lines[idx] = LineItem::new(layer[i].x, layer[i].y, layer[next].x, layer[next].y);
            idx += 1;
        }
    }
    for i in 0..HEART_POINTS {
        lines[idx] = LineItem::new(projected[0][i].x, projected[0][i].y, projected[1][i].x, projected[1][i].y);
        idx += 1;
    }
    gfx.lines_draw(&lines[..idx]);
}

fn draw_snowflake(gfx: &mut Graphics, rot: &Rotation, pos: Vec3, size: f32, center: Vec2) {
    let segs = snowflake_segments();
    let mut lines = Vec::with_capacity(segs.len());
    for (a, b) in segs {
        let pa = project_point(rot.rotate(*a * size) + pos, center);
        let pb = project_point(rot.rotate(*b * size) + pos, center);
        lines.push(LineItem::new(pa.x, pa.y, pb.x, pb.y));
    }
    gfx.lines_draw(&lines);
}

/// Holds independent world and menu 3D particle fields.
#[derive(Default)]
pub struct Particles3DTracker {
    pub world: Particles3DField,
    pub menu: Particles3DField,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixed_includes_snowflake_and_step_pushes_particles() {
        let mut field = Particles3DField::default();
        let mut cfg = ExtentedConfig {
            particles_3d: 1,
            particles_3d_type: PARTICLE_3D_MIXED,
            particles_3d_density: 80,
            particles_3d_push_radius: 400,
            particles_3d_push_strength: 500,
            ..ExtentedConfig::default()
        };
        let bounds = UiRect::new(0.0, 0.0, 800.0, 600.0);
        let center = Vec2::new(400.0, 300.0);
        let cull = field.step(0.016, bounds, bounds, center, Some(center), None, &cfg);
        assert!(cull.is_some());
        assert!(!field.particles.is_empty());
        assert!(field.particles.iter().any(|p| p.kind == PARTICLE_3D_SNOWFLAKE));

        cfg.particles_3d_type = PARTICLE_3D_SNOWFLAKE;
        field.step(0.016, bounds, bounds, center, Some(center), None, &cfg);
        assert!(field.particles.iter().all(|p| p.kind == PARTICLE_3D_SNOWFLAKE));
    }

    #[test]
    fn deep_z_particles_react_to_cursor_and_over_200_particles_collide() {
        let mut field = Particles3DField::default();
        let cfg = ExtentedConfig {
            particles_3d: 1,
            particles_3d_speed: 20,
            particles_3d_density: 500,
            particles_3d_size_max: 24,
            particles_3d_depth: 300,
            particles_3d_push_radius: 60,
            particles_3d_push_strength: 500,
            particles_3d_collide: 1,
            ..ExtentedConfig::default()
        };
        let bounds = UiRect::new(0.0, 0.0, 800.0, 600.0);
        let center = Vec2::new(400.0, 300.0);
        field.step(0.016, bounds, bounds, center, None, None, &cfg);
        assert!(field.particles.len() > 200);

        // Find a deep-Z particle (|z| > push_radius) and place cursor on its projected 2D pos
        let deep_idx = field
            .particles
            .iter()
            .position(|p| p.pos.z.abs() > 150.0)
            .expect("expected deep-z particles");
        let deep_proj = project_point(field.particles[deep_idx].pos, center);
        let vel_before = field.particles[deep_idx].vel;
        field.step(0.016, bounds, bounds, center, None, Some(deep_proj), &cfg);
        field.step(
            0.016,
            bounds,
            bounds,
            center,
            None,
            Some(deep_proj + Vec2::new(15.0, 8.0)),
            &cfg,
        );
        let vel_after = field.particles[deep_idx].vel;
        assert!(
            (vel_after - vel_before).len() > 0.5,
            "deep-z particle should physically react to projected cursor hit"
        );

        // Verify two colliding particles push each other even when total > 200
        field.particles[0].pos = Vec3::new(200.0, 200.0, 0.0);
        field.particles[0].vel = Vec3::new(80.0, 0.0, 0.0);
        field.particles[1].pos = Vec3::new(210.0, 200.0, 0.0);
        field.particles[1].vel = Vec3::new(-80.0, 0.0, 0.0);
        field.step(0.016, bounds, bounds, center, None, None, &cfg);
        assert!(field.particles[0].vel.x < 80.0 && field.particles[1].vel.x > -80.0);
    }
}
