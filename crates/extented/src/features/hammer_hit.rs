//! Procedural vector-and-glow hammer hit explosion effects (`re_hammer_hit*`).

use std::collections::VecDeque;
use std::f32::consts::{PI, TAU};

use renet_game::vmath::Vec2;
use renet_graphics::{ColorRgba, FreeformItem, Graphics};

use super::info_panel::unpack_hsla_color;
use super::vector_fx::{
    draw_vector_snowflake, draw_vector_star, emit_diamond, emit_rotated_quad, emit_segment_quad,
    hash01, mix_white,
};
use crate::config::ExtentedConfig;

pub const HAMMER_HIT_STYLE_NOVA: i32 = 0;
pub const HAMMER_HIT_STYLE_MAGIC_CIRCLE: i32 = 1;
pub const HAMMER_HIT_STYLE_PARTICLES: i32 = 2;
pub const HAMMER_HIT_STYLE_BLACKHOLE: i32 = 3;
pub const HAMMER_HIT_STYLE_SLASH: i32 = 4;
pub const HAMMER_HIT_STYLE_NEW_YEAR: i32 = 5;

pub const HAMMER_HIT_COLOR_ATTACKER: i32 = 0;
pub const HAMMER_HIT_COLOR_VICTIM: i32 = 1;
pub const HAMMER_HIT_COLOR_CUSTOM: i32 = 2;

const MAX_ACTIVE_HITS: usize = 64;

#[derive(Clone, Copy, Debug)]
struct ActiveHammerHit {
    pos: Vec2,
    angle: f32,
    color: ColorRgba,
    alpha: f32,
    age: f32,
    duration: f32,
    style: i32,
    seed: u32,
}

/// Pool of active procedural hammer hit animations.
#[derive(Clone, Debug, Default)]
pub struct HammerHitFxTracker {
    hits: VecDeque<ActiveHammerHit>,
    next_seed: u32,
}

impl HammerHitFxTracker {
    pub fn reset(&mut self) {
        self.hits.clear();
    }

    pub fn active_count(&self) -> usize {
        self.hits.len()
    }

    pub fn spawn(&mut self, pos: Vec2, angle: f32, color: ColorRgba, alpha: f32, style: i32) {
        if self.hits.len() >= MAX_ACTIVE_HITS {
            self.hits.pop_front();
        }
        self.next_seed = self.next_seed.wrapping_add(0x9E37_79B9);
        let style = style.clamp(0, 5);
        let duration = match style {
            HAMMER_HIT_STYLE_MAGIC_CIRCLE => 0.56,
            HAMMER_HIT_STYLE_PARTICLES => 0.48,
            HAMMER_HIT_STYLE_BLACKHOLE => 0.50,
            HAMMER_HIT_STYLE_SLASH => 0.34,
            HAMMER_HIT_STYLE_NEW_YEAR => 0.62,
            _ => 0.40,
        };
        self.hits.push_back(ActiveHammerHit {
            pos,
            angle,
            color,
            alpha: alpha.clamp(0.0, 1.0),
            age: 0.0,
            duration,
            style,
            seed: self.next_seed
                ^ ((pos.x as i32 as u32).wrapping_mul(73_856_093))
                ^ ((pos.y as i32 as u32).wrapping_mul(19_349_663)),
        });
    }

    pub fn step_and_render(
        &mut self,
        gfx: &mut Graphics,
        cfg: &ExtentedConfig,
        dt: f32,
        rgb_override: Option<ColorRgba>,
    ) {
        let dt = dt.clamp(0.0, 0.1);
        for hit in &mut self.hits {
            hit.age += dt;
        }
        self.hits.retain(|hit| hit.age < hit.duration);
        if self.hits.is_empty() {
            return;
        }

        let custom_col = unpack_hsla_color(cfg.hammer_hit_color, 1.0);
        let scale = (cfg.hammer_hit_size.clamp(50, 200) as f32 / 100.0) * 60.0;
        let screen = gfx.screen();
        let pad = scale * 1.9;

        for hit in &self.hits {
            if hit.pos.x < screen.top_left.x - pad
                || hit.pos.x > screen.bottom_right.x + pad
                || hit.pos.y < screen.top_left.y - pad
                || hit.pos.y > screen.bottom_right.y + pad
            {
                continue;
            }
            let t = (hit.age / hit.duration).clamp(0.0, 1.0);
            let base = if cfg.hammer_hit_color_mode == HAMMER_HIT_COLOR_CUSTOM {
                custom_col
            } else {
                rgb_override.unwrap_or(hit.color)
            };
            let col = ColorRgba::new(base.r, base.g, base.b, hit.alpha);
            match hit.style {
                HAMMER_HIT_STYLE_MAGIC_CIRCLE => render_magic_circle(gfx, hit, t, scale, col),
                HAMMER_HIT_STYLE_PARTICLES => render_particle_burst(gfx, hit, t, scale, col),
                HAMMER_HIT_STYLE_BLACKHOLE => render_blackhole(gfx, hit, t, scale, col),
                HAMMER_HIT_STYLE_SLASH => render_directional_slash(gfx, hit, t, scale, col),
                HAMMER_HIT_STYLE_NEW_YEAR => render_new_year(gfx, hit, t, scale, col),
                _ => render_nova(gfx, hit, t, scale, col),
            }
        }
        gfx.blend_normal();
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
    }
}

fn render_nova(gfx: &mut Graphics, hit: &ActiveHammerHit, t: f32, scale: f32, col: ColorRgba) {
    let ease = 1.0 - (1.0 - t).powi(3);
    let fade = (1.0 - t).powf(1.65);

    gfx.texture_clear();
    gfx.blend_additive();
    gfx.quads_begin();

    if t < 0.48 {
        let f = 1.0 - t / 0.48;
        gfx.set_color(mix_white(col, 0.85, f * 0.9));
        gfx.draw_circle(hit.pos.x, hit.pos.y, scale * 0.44 * f, 16);

        let base_rot = hash01(hit.seed) * TAU + t * 1.4;
        for i in 0..8usize {
            let ang = base_rot + (i as f32) * (TAU / 8.0);
            let len = scale * (if i % 2 == 0 { 1.15 } else { 0.65 }) * (0.25 + 0.75 * ease);
            let thick = scale * 0.08 * f;
            gfx.set_color(mix_white(col, 0.72, f * 0.85));
            emit_diamond(gfx, hit.pos, ang, len, thick);
        }
    }

    let r_out = scale * (0.14 + 1.02 * ease);
    emit_polygon_ring(
        gfx,
        hit.pos,
        (r_out - scale * 0.16 * (1.0 - t * 0.6)).max(1.0),
        r_out,
        24,
        0.0,
        mix_white(col, 0.18, fade * 0.75),
    );
    let t_fast = (t * 1.35).min(1.0);
    if t_fast < 1.0 {
        let r_in = scale * (0.08 + 0.95 * (1.0 - (1.0 - t_fast).powi(2)));
        let f_in = (1.0 - t_fast).powi(2);
        emit_polygon_ring(
            gfx,
            hit.pos,
            (r_in - scale * 0.07).max(0.5),
            r_in,
            24,
            0.0,
            mix_white(col, 0.82, f_in * 0.9),
        );
    }

    for k in 0..14u32 {
        let s = hit.seed ^ k.wrapping_mul(83_492_791);
        let ang = hash01(s) * TAU;
        let speed = 0.55 + hash01(s ^ 0x1111_2222) * 0.75;
        let center = hit.pos + Vec2::new(ang.cos(), ang.sin()) * (scale * speed * ease);
        let len = scale * (0.18 + 0.16 * hash01(s ^ 0x3333_4444)) * fade;
        let wid = (scale * 0.045 * fade).max(1.0);
        gfx.set_color(mix_white(col, 0.55, fade * 0.88));
        emit_rotated_quad(gfx, center, len, wid, ang);
    }

    gfx.quads_end();
    gfx.blend_normal();
}

/// Detailed multi-ring counter-rotating magic circle with hexagram, octagon seal, and rune ticks.
fn render_magic_circle(
    gfx: &mut Graphics,
    hit: &ActiveHammerHit,
    t: f32,
    scale: f32,
    col: ColorRgba,
) {
    let reveal = (t / 0.22).min(1.0);
    let ease_scale = 0.25 + 0.75 * (1.0 - (1.0 - reveal).powi(3));
    let drift_out = 1.0 + t * 0.18;
    let fade = if t < 0.7 {
        1.0
    } else {
        1.0 - ((t - 0.7) / 0.3).powi(2)
    };
    let r_out = scale * 0.98 * ease_scale * drift_out;
    let r_mid = r_out * 0.86;
    let r_in = r_out * 0.54;
    let rot_cw = hash01(hit.seed) * TAU + t * 1.35;
    let rot_ccw = -rot_cw * 1.45;
    let line_w = (scale * 0.026).max(1.0);

    gfx.texture_clear();
    gfx.blend_additive();
    gfx.quads_begin();

    // Outer double rim + 12 radial rune tick marks between rings.
    emit_polygon_ring(
        gfx,
        hit.pos,
        (r_out - line_w * 1.4).max(1.0),
        r_out,
        32,
        0.0,
        mix_white(col, 0.35, fade * 0.85),
    );
    emit_polygon_ring(
        gfx,
        hit.pos,
        (r_mid - line_w * 0.9).max(0.8),
        r_mid,
        32,
        0.0,
        mix_white(col, 0.65, fade * 0.70),
    );
    let tick_col = mix_white(col, 0.82, fade * 0.85);
    for i in 0..12usize {
        let ang = rot_cw + (i as f32) * (TAU / 12.0);
        let dir = Vec2::new(ang.cos(), ang.sin());
        emit_segment_quad(gfx, hit.pos + dir * r_mid, hit.pos + dir * r_out, line_w * 0.9, tick_col);
    }

    // Two interlocking triangles forming a hexagram rotating with the outer circle.
    let hex_col = mix_white(col, 0.45, fade * 0.80);
    emit_regular_star_polygon(gfx, hit.pos, r_mid * 0.98, 3, rot_cw, line_w, hex_col);
    emit_regular_star_polygon(gfx, hit.pos, r_mid * 0.98, 3, rot_cw + PI, line_w, hex_col);

    // 6 glowing diamond sigils anchored on the outer rim.
    for i in 0..6usize {
        let ang = rot_cw + (i as f32) * (TAU / 6.0);
        let p = hit.pos + Vec2::new(ang.cos(), ang.sin()) * (r_out * 0.93);
        let d_sz = scale * 0.085 * ease_scale;
        gfx.set_color(mix_white(col, 0.9, fade));
        emit_rotated_quad(gfx, p, d_sz, d_sz, ang + PI * 0.25);
    }

    // Counter-rotating inner ring + dual crossed squares (octagram seal).
    emit_polygon_ring(
        gfx,
        hit.pos,
        (r_in - line_w).max(0.6),
        r_in,
        24,
        0.0,
        mix_white(col, 0.75, fade * 0.85),
    );
    let oct_col = mix_white(col, 0.80, fade * 0.82);
    emit_regular_star_polygon(gfx, hit.pos, r_in * 0.96, 4, rot_ccw, line_w * 0.9, oct_col);
    emit_regular_star_polygon(
        gfx,
        hit.pos,
        r_in * 0.96,
        4,
        rot_ccw + PI * 0.25,
        line_w * 0.9,
        oct_col,
    );

    // Central 4-point arcane star + pulsing core + floating motes.
    let core_pulse = 0.75 + 0.25 * (t * TAU * 3.0).sin();
    gfx.set_color(mix_white(col, 0.92, fade * 0.9 * core_pulse));
    emit_diamond(gfx, hit.pos, rot_ccw, r_in * 0.52, scale * 0.055 * ease_scale);
    emit_diamond(
        gfx,
        hit.pos,
        rot_ccw + PI * 0.5,
        r_in * 0.52,
        scale * 0.055 * ease_scale,
    );
    gfx.draw_circle(hit.pos.x, hit.pos.y, scale * 0.09 * ease_scale, 12);

    gfx.quads_end();
    gfx.blend_normal();
}

/// Dense multi-tier particle explosion with tracers, spinning pixels, and twinkling glints.
fn render_particle_burst(
    gfx: &mut Graphics,
    hit: &ActiveHammerHit,
    t: f32,
    scale: f32,
    col: ColorRgba,
) {
    let ease = 1.0 - (1.0 - t).powi(3);
    let fade = (1.0 - t).powf(1.35);

    gfx.texture_clear();
    gfx.blend_additive();
    gfx.quads_begin();

    if t < 0.24 {
        let f = 1.0 - t / 0.24;
        gfx.set_color(mix_white(col, 0.88, f * 0.85));
        gfx.draw_circle(hit.pos.x, hit.pos.y, scale * 0.34 * f, 14);
    }

    let r_ring = scale * (0.12 + 0.88 * ease);
    emit_polygon_ring(
        gfx,
        hit.pos,
        (r_ring - scale * 0.055 * fade).max(0.5),
        r_ring,
        24,
        0.0,
        mix_white(col, 0.65, fade * 0.55),
    );

    // 32 particles across fast tracers, tumbling square pixels, and twinkling sparkles.
    for k in 0..32u32 {
        let s = hit.seed ^ k.wrapping_mul(73_856_093);
        let h0 = hash01(s ^ 0x1111_AAAA);
        let h1 = hash01(s ^ 0x2222_BBBB);
        let h2 = hash01(s ^ 0x3333_CCCC);

        let ang = h0 * TAU + (h1 - 0.5) * 0.35 * t;
        let speed = 0.35 + h1 * 1.15;
        let gravity_drop = scale * 0.28 * t * t * (0.5 + h2);
        let dist = scale * speed * ease;
        let pos = Vec2::new(
            hit.pos.x + ang.cos() * dist,
            hit.pos.y + ang.sin() * dist + gravity_drop,
        );
        let p_fade = (1.0 - t * (0.75 + 0.35 * h2)).clamp(0.0, 1.0);
        let sz = (scale * (0.045 + 0.065 * h2) * (0.35 + 0.65 * p_fade)).max(1.2);

        if k % 4 == 0 {
            let twinkle = (0.5 + 0.5 * (t * 22.0 + h0 * 14.0).sin()).powi(2);
            let glint_len = sz * (2.4 + 1.4 * twinkle);
            let glint_w = (sz * 0.38).max(0.9);
            let rot = h2 * TAU + t * 3.0;
            gfx.set_color(mix_white(col, 0.86, p_fade * (0.55 + 0.45 * twinkle)));
            emit_rotated_quad(gfx, pos, glint_len, glint_w, rot);
            emit_rotated_quad(gfx, pos, glint_w, glint_len, rot);
        } else if k % 3 == 0 {
            gfx.set_color(mix_white(col, 0.72, p_fade * 0.92));
            emit_rotated_quad(gfx, pos, sz * 2.5, sz * 0.52, ang);
        } else {
            let rot = h1 * TAU + t * (h2 - 0.5) * 14.0;
            gfx.set_color(mix_white(col, 0.42 + 0.35 * h2, p_fade * 0.95));
            emit_rotated_quad(gfx, pos, sz, sz, rot);
        }
    }

    gfx.quads_end();
    gfx.blend_normal();
}

fn render_blackhole(
    gfx: &mut Graphics,
    hit: &ActiveHammerHit,
    t: f32,
    scale: f32,
    col: ColorRgba,
) {
    let split = 0.30;
    if t < split {
        let p = t / split;
        let r_ring = scale * (0.95 - 0.78 * p * p);
        let r_core = scale * (0.06 + 0.14 * p);
        let alpha = (0.35 + 0.65 * p) * hit.alpha;

        gfx.texture_clear();
        gfx.blend_additive();
        gfx.quads_begin();
        emit_polygon_ring(
            gfx,
            hit.pos,
            (r_ring - scale * 0.09).max(1.0),
            r_ring,
            24,
            0.0,
            mix_white(col, 0.45, alpha),
        );
        for k in 0..14u32 {
            let s = hit.seed ^ k.wrapping_mul(48_271);
            let ang = hash01(s) * TAU + p * 1.8;
            let dist = scale * (0.2 + 0.75 * hash01(s ^ 0xABCD)) * (1.0 - p * 0.85);
            let pos = hit.pos + Vec2::new(ang.cos(), ang.sin()) * dist;
            let sz = (scale * 0.055 * (0.5 + 0.5 * p)).max(1.2);
            gfx.set_color(mix_white(col, 0.65, alpha));
            emit_rotated_quad(gfx, pos, sz, sz, ang);
        }
        gfx.quads_end();

        gfx.blend_normal();
        gfx.quads_begin();
        gfx.set_color(ColorRgba::new(0.02, 0.01, 0.04, (alpha * 1.1).min(1.0)));
        gfx.draw_circle(hit.pos.x, hit.pos.y, r_core, 16);
        gfx.quads_end();
        return;
    }

    let p = (t - split) / (1.0 - split);
    let ease = 1.0 - (1.0 - p).powi(3);
    let fade = (1.0 - p).powf(1.5);

    gfx.texture_clear();
    gfx.blend_additive();
    gfx.quads_begin();
    if p < 0.35 {
        let f = 1.0 - p / 0.35;
        gfx.set_color(mix_white(col, 0.9, f));
        gfx.draw_circle(hit.pos.x, hit.pos.y, scale * 0.35 * f, 16);
    }
    let r_out = scale * (0.16 + 1.10 * ease);
    emit_polygon_ring(
        gfx,
        hit.pos,
        (r_out - scale * 0.14 * (1.0 - p * 0.5)).max(1.0),
        r_out,
        24,
        0.0,
        mix_white(col, 0.35, fade * 0.85),
    );
    emit_polygon_ring(
        gfx,
        hit.pos,
        (r_out * 0.66 - scale * 0.06).max(0.5),
        r_out * 0.66,
        24,
        0.0,
        mix_white(col, 0.82, fade * 0.7),
    );
    for k in 0..14u32 {
        let s = hit.seed ^ k.wrapping_mul(48_271);
        let ang = hash01(s) * TAU + 1.8 - ease * 1.1;
        let dist = scale * (0.15 + 1.05 * ease) * (0.65 + 0.4 * hash01(s ^ 0xABCD));
        let pos = hit.pos + Vec2::new(ang.cos(), ang.sin()) * dist;
        let sz = (scale * 0.075 * fade).max(1.0);
        gfx.set_color(mix_white(col, 0.75, fade));
        emit_rotated_quad(gfx, pos, sz * 1.7, sz * 0.65, ang);
    }
    gfx.quads_end();
    gfx.blend_normal();
}

/// Directional crescent shock-arc oriented toward the struck target direction (`hit.angle`).
fn render_directional_slash(
    gfx: &mut Graphics,
    hit: &ActiveHammerHit,
    t: f32,
    scale: f32,
    col: ColorRgba,
) {
    let ease = 1.0 - (1.0 - t).powi(3);
    let fade = (1.0 - t).powf(1.4);
    let forward = Vec2::new(hit.angle.cos(), hit.angle.sin());
    let arc_origin = hit.pos - forward * (scale * 0.36);

    gfx.texture_clear();
    gfx.blend_additive();
    gfx.quads_begin();

    // Primary crescent blade sweeping outward in the strike direction.
    let main_r = scale * (0.38 + 0.70 * ease);
    emit_crescent_slash(
        gfx,
        arc_origin,
        hit.angle,
        main_r,
        scale * 0.30 * fade,
        mix_white(col, 0.25, fade * 0.85),
    );
    emit_crescent_slash(
        gfx,
        arc_origin,
        hit.angle,
        main_r,
        scale * 0.11 * fade,
        mix_white(col, 0.90, fade),
    );

    // Secondary crisp shockwave arc leading slightly ahead.
    let lead_t = (t * 1.2).min(1.0);
    let lead_ease = 1.0 - (1.0 - lead_t).powi(2);
    let lead_fade = (1.0 - lead_t).powi(2);
    if lead_fade > 0.02 {
        emit_crescent_slash(
            gfx,
            arc_origin + forward * (scale * 0.12 * lead_ease),
            hit.angle,
            scale * (0.45 + 0.75 * lead_ease),
            scale * 0.07 * lead_fade,
            mix_white(col, 0.82, lead_fade * 0.85),
        );
    }

    if t < 0.38 {
        let f = 1.0 - t / 0.38;
        gfx.set_color(mix_white(col, 0.9, f));
        emit_diamond(gfx, hit.pos, hit.angle, scale * 0.60 * f, scale * 0.09 * f);
    }

    // Forward cone of spark shards following the hit direction.
    for k in 0..10u32 {
        let s = hit.seed ^ k.wrapping_mul(65_537);
        let ang = hit.angle + (hash01(s) - 0.5) * 1.7;
        let dist = scale * (0.20 + 0.95 * ease) * (0.6 + 0.5 * hash01(s ^ 0xBEEF));
        let pos = hit.pos + Vec2::new(ang.cos(), ang.sin()) * dist;
        let sz = scale * 0.095 * fade;
        gfx.set_color(mix_white(col, 0.78, fade));
        emit_diamond(gfx, pos, ang, sz * 1.4, sz * 0.45);
    }

    gfx.quads_end();
    gfx.blend_normal();
}

fn emit_regular_star_polygon(
    gfx: &mut Graphics,
    center: Vec2,
    radius: f32,
    sides: usize,
    rot: f32,
    line_w: f32,
    col: ColorRgba,
) {
    for i in 0..sides {
        let a0 = rot + (i as f32 / sides as f32) * TAU;
        let a1 = rot + (((i + 1) % sides) as f32 / sides as f32) * TAU;
        let p0 = center + Vec2::new(a0.cos(), a0.sin()) * radius;
        let p1 = center + Vec2::new(a1.cos(), a1.sin()) * radius;
        emit_segment_quad(gfx, p0, p1, line_w, col);
    }
}

fn emit_crescent_slash(
    gfx: &mut Graphics,
    center: Vec2,
    mid_angle: f32,
    radius: f32,
    max_thick: f32,
    col: ColorRgba,
) {
    const SEGMENTS: usize = 14;
    let half_span = 1.05;
    let mut prev_out = Vec2::new(0.0, 0.0);
    let mut prev_in = Vec2::new(0.0, 0.0);
    let mut prev_col = col;
    for i in 0..=SEGMENTS {
        let u = i as f32 / SEGMENTS as f32;
        let a = mid_angle - half_span + u * half_span * 2.0;
        let profile = (u * PI).sin();
        let dir = Vec2::new(a.cos(), a.sin());
        let half_w = max_thick * profile * 0.5;
        let out_p = center + dir * (radius + half_w);
        let in_p = center + dir * (radius - half_w).max(0.0);
        let mut c = col;
        c.a *= profile;
        if i > 0 {
            gfx.set_color4(c, c, prev_col, prev_col);
            gfx.quads_draw_freeform(&[FreeformItem::new(
                out_p.x, out_p.y, in_p.x, in_p.y, prev_out.x, prev_out.y, prev_in.x, prev_in.y,
            )]);
        }
        prev_out = out_p;
        prev_in = in_p;
        prev_col = c;
    }
}

fn render_new_year(gfx: &mut Graphics, hit: &ActiveHammerHit, t: f32, scale: f32, col: ColorRgba) {
    let ease = 1.0 - (1.0 - t).powf(2.4);
    let pop = if t < 0.14 { t / 0.14 } else { 1.0 };
    let fade = (1.0 - t).powf(1.35);

    gfx.texture_clear();
    gfx.blend_additive();
    gfx.quads_begin();

    if t < 0.45 {
        let rf = 1.0 - t / 0.45;
        let ring_r = scale * (0.14 + 0.92 * ease);
        emit_polygon_ring(
            gfx,
            hit.pos,
            (ring_r - scale * 0.08 * rf).max(0.8),
            ring_r,
            24,
            0.0,
            mix_white(col, 0.78, rf * 0.55),
        );
        gfx.set_color(mix_white(col, 0.92, rf * 0.75));
        gfx.draw_circle(hit.pos.x, hit.pos.y, scale * 0.24 * rf, 12);
    }

    for i in 0..12usize {
        let seed = hit.seed.wrapping_add((i as u32).wrapping_mul(16_645_251));
        let h0 = hash01(seed ^ 0xA3C5_9AC3);
        let h1 = hash01(seed ^ 0x1F2E_3D4C);
        let h2 = hash01(seed ^ 0x7711_2233);
        let ang = hit.angle + ((i as f32 + h0 * 0.65) / 12.0) * TAU;
        let speed = scale * (0.58 + 0.78 * h1);
        let gravity = Vec2::new(0.0, scale * 0.28 * t * t);
        let center = hit.pos + Vec2::new(ang.cos(), ang.sin()) * (speed * ease) + gravity;
        let radius = scale * (0.12 + 0.13 * h2) * pop * (0.35 + 0.65 * fade);
        let spin = (h0 - 0.5) * 4.5;
        let rot = h1 * TAU + spin * t;
        let stroke_w = (radius * 0.16).clamp(1.0, 2.4);
        let glow = mix_white(col, 0.55, fade * 0.36);
        let core = mix_white(col, 0.88, fade * 0.92);
        draw_vector_snowflake(gfx, center, radius, rot, stroke_w, glow, core);
    }

    for i in 0..10usize {
        let seed = hit.seed.wrapping_add((i as u32).wrapping_mul(83_492_791));
        let h0 = hash01(seed ^ 0x517C_C1B7);
        let h1 = hash01(seed ^ 0x9E37_79B9);
        let ang = hit.angle + h0 * TAU;
        let dist = scale * (0.28 + 1.08 * h1) * ease;
        let center = hit.pos + Vec2::new(ang.cos(), ang.sin()) * dist;
        let star_r = scale * (0.04 + 0.045 * h0) * (1.0 - t * 0.7);
        let twinkle = 0.6 + 0.4 * (t * TAU * 3.0 + h0 * 10.0).sin();
        draw_vector_star(
            gfx,
            center,
            star_r,
            h1 * PI,
            mix_white(col, 0.65, fade * 0.28 * twinkle),
            mix_white(col, 0.92, fade * 0.85 * twinkle),
        );
    }

    gfx.quads_end();
    gfx.blend_normal();
}

fn emit_polygon_ring(
    gfx: &mut Graphics,
    center: Vec2,
    inner_r: f32,
    outer_r: f32,
    segments: usize,
    rot: f32,
    col: ColorRgba,
) {
    gfx.set_color(col);
    for i in 0..segments {
        let a0 = rot + (i as f32 / segments as f32) * TAU;
        let a1 = rot + ((i + 1) as f32 / segments as f32) * TAU;
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let i0 = Vec2::new(center.x + c0 * inner_r, center.y + s0 * inner_r);
        let i1 = Vec2::new(center.x + c1 * inner_r, center.y + s1 * inner_r);
        let o0 = Vec2::new(center.x + c0 * outer_r, center.y + s0 * outer_r);
        let o1 = Vec2::new(center.x + c1 * outer_r, center.y + s1 * outer_r);
        gfx.quads_draw_freeform(&[FreeformItem::new(
            o0.x, o0.y, o1.x, o1.y, i0.x, i0.y, i1.x, i1.y,
        )]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracker_spawns_caps_and_resets_cleanly() {
        let mut tracker = HammerHitFxTracker::default();
        let c = ColorRgba::new(0.2, 0.6, 1.0, 1.0);
        for i in 0..(MAX_ACTIVE_HITS + 10) {
            tracker.spawn(Vec2::new(i as f32 * 10.0, 0.0), 0.5, c, 1.0, (i % 6) as i32);
        }
        assert_eq!(tracker.active_count(), MAX_ACTIVE_HITS);
        tracker.reset();
        assert_eq!(tracker.active_count(), 0);
    }
}
