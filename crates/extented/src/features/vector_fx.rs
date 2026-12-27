//! Shared procedural vector geometry helpers for crisp non-textured effects.

use std::f32::consts::{PI, TAU};

use renet_game::vmath::{Vec2, normalize};
use renet_graphics::{ColorRgba, FreeformItem, Graphics};

pub(crate) fn hash01(mut seed: u32) -> f32 {
    seed ^= seed >> 16;
    seed = seed.wrapping_mul(0x7FEB_352D);
    seed ^= seed >> 15;
    seed = seed.wrapping_mul(0x846C_A68B);
    seed ^= seed >> 16;
    (seed >> 8) as f32 / ((1u32 << 24) as f32)
}

pub(crate) fn mix_white(col: ColorRgba, white_mix: f32, alpha_mul: f32) -> ColorRgba {
    let m = white_mix.clamp(0.0, 1.0);
    ColorRgba::new(
        col.r + (1.0 - col.r) * m,
        col.g + (1.0 - col.g) * m,
        col.b + (1.0 - col.b) * m,
        (col.a * alpha_mul).clamp(0.0, 1.0),
    )
}

pub(crate) fn emit_segment_quad(
    gfx: &mut Graphics,
    a: Vec2,
    b: Vec2,
    width: f32,
    col: ColorRgba,
) {
    let dir = normalize(b - a);
    if dir.x == 0.0 && dir.y == 0.0 {
        return;
    }
    let perp = Vec2::new(-dir.y, dir.x) * (width * 0.5);
    let a0 = a + perp;
    let a1 = a - perp;
    let b0 = b + perp;
    let b1 = b - perp;
    gfx.set_color(col);
    gfx.quads_draw_freeform(&[FreeformItem::new(
        b0.x, b0.y, b1.x, b1.y, a0.x, a0.y, a1.x, a1.y,
    )]);
}

pub(crate) fn emit_rotated_quad(
    gfx: &mut Graphics,
    center: Vec2,
    w: f32,
    h: f32,
    angle: f32,
) {
    let hw = w * 0.5;
    let hh = h * 0.5;
    let (s, c) = angle.sin_cos();
    let rot = |dx: f32, dy: f32| Vec2::new(center.x + dx * c - dy * s, center.y + dx * s + dy * c);
    let p0 = rot(-hw, -hh);
    let p1 = rot(hw, -hh);
    let p2 = rot(-hw, hh);
    let p3 = rot(hw, hh);
    gfx.quads_draw_freeform(&[FreeformItem::new(
        p0.x, p0.y, p1.x, p1.y, p2.x, p2.y, p3.x, p3.y,
    )]);
}

pub(crate) fn emit_diamond(
    gfx: &mut Graphics,
    center: Vec2,
    angle: f32,
    len_front: f32,
    half_w: f32,
) {
    let dir = Vec2::new(angle.cos(), angle.sin());
    let perp = Vec2::new(-dir.y, dir.x);
    let tip_f = center + dir * len_front;
    let tip_b = center - dir * (len_front * 0.35);
    let side_l = center + perp * half_w;
    let side_r = center - perp * half_w;
    gfx.quads_draw_freeform(&[FreeformItem::new(
        tip_f.x, tip_f.y, side_r.x, side_r.y, side_l.x, side_l.y, tip_b.x, tip_b.y,
    )]);
}

fn draw_snowflake_pass(
    gfx: &mut Graphics,
    center: Vec2,
    radius: f32,
    rot: f32,
    width: f32,
    col: ColorRgba,
) {
    if col.a <= 0.002 || radius <= 0.5 {
        return;
    }
    let branch_ang = 56.0_f32.to_radians();
    for i in 0..6usize {
        let ang = rot + (i as f32) * (TAU / 6.0);
        let dir = Vec2::new(ang.cos(), ang.sin());
        emit_segment_quad(gfx, center - dir * (radius * 0.12), center + dir * radius, width, col);

        for (base_frac, len_frac) in [(0.38, 0.22), (0.68, 0.34)] {
            let root = center + dir * (radius * base_frac);
            let arm_len = radius * len_frac;
            for sign in [-1.0_f32, 1.0_f32] {
                let b_ang = ang + sign * branch_ang;
                let b_dir = Vec2::new(b_ang.cos(), b_ang.sin());
                emit_segment_quad(gfx, root, root + b_dir * arm_len, width * 0.85, col);
            }
        }
    }
}

/// Draws a procedural 6-arm crystal snowflake with outer glow and bright core.
pub(crate) fn draw_vector_snowflake(
    gfx: &mut Graphics,
    center: Vec2,
    radius: f32,
    rot: f32,
    stroke_w: f32,
    glow_col: ColorRgba,
    core_col: ColorRgba,
) {
    draw_snowflake_pass(gfx, center, radius, rot, stroke_w * 1.9, glow_col);
    draw_snowflake_pass(gfx, center, radius, rot, stroke_w, core_col);
    gfx.set_color(glow_col);
    gfx.draw_circle(center.x, center.y, (radius * 0.22).max(1.2), 10);
    gfx.set_color(core_col);
    gfx.draw_circle(center.x, center.y, (radius * 0.10).max(0.7), 8);
}

/// Draws a shimmering 4-point celestial star with outer glow and crisp core flares.
pub(crate) fn draw_vector_star(
    gfx: &mut Graphics,
    center: Vec2,
    radius: f32,
    rot: f32,
    glow_col: ColorRgba,
    core_col: ColorRgba,
) {
    if radius <= 0.4 || (glow_col.a <= 0.002 && core_col.a <= 0.002) {
        return;
    }
    gfx.set_color(glow_col);
    gfx.draw_circle(center.x, center.y, radius * 0.95, 12);

    let main_w = (radius * 0.24).max(0.9);
    let sub_w = (radius * 0.14).max(0.7);
    gfx.set_color(core_col);
    for i in 0..4usize {
        let ang = rot + (i as f32) * (PI * 0.5);
        emit_diamond(gfx, center, ang, radius * 1.25, main_w * 0.5);
    }
    let diag_len = radius * 0.62;
    for i in 0..4usize {
        let ang = rot + PI * 0.25 + (i as f32) * (PI * 0.5);
        emit_diamond(gfx, center, ang, diag_len, sub_w * 0.5);
    }
    gfx.set_color(mix_white(core_col, 0.85, 1.0));
    gfx.draw_circle(center.x, center.y, (radius * 0.24).max(1.0), 8);
}
