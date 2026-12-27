//! Luminous hook chain and hook-head glow rendering.

use renet_game::vmath::Vec2;
use renet_graphics::{ColorRgba, Graphics};

use super::info_panel::unpack_hsla_color;
use super::tee_tail::{TEE_TAIL_COLOR_RGB, TEE_TAIL_COLOR_SPEED, TEE_TAIL_COLOR_TEE};
use super::vector_fx::emit_segment_quad;
use crate::config::ExtentedConfig;

pub const DEFAULT_HOOK_GLOW_COLOR: i32 = 0x99_FF_C8_u32 as i32;
pub const HOOK_GLOW_TARGET_OWN: i32 = 0;
pub const HOOK_GLOW_TARGET_ALL: i32 = 1;

/// Resolves hook glow color matching tee-tail color modes (`Solid`, `Tee`, `RGB`, `Speed`).
pub fn resolve_hook_glow_color(
    cfg: &ExtentedConfig,
    tee_color: ColorRgba,
    speed: f32,
    now_s: f64,
) -> ColorRgba {
    match cfg.hook_glow_color_mode {
        TEE_TAIL_COLOR_TEE => tee_color,
        TEE_TAIL_COLOR_RGB => {
            let speed_hz = cfg.hook_glow_rainbow_speed.clamp(1, 200) as f32 / 100.0;
            let hue = ((now_s as f32 * speed_hz * 0.45) % 1.0 + 1.0) % 1.0;
            renet_ui::color::hsl_to_rgb(renet_ui::color::ColorHsla::new(hue, 0.9, 0.55, 1.0))
        }
        TEE_TAIL_COLOR_SPEED => {
            let t = (speed / 28.0).clamp(0.0, 1.0);
            let hue = (0.62 - t * 0.58 + 1.0) % 1.0;
            renet_ui::color::hsl_to_rgb(renet_ui::color::ColorHsla::new(hue, 0.92, 0.55, 1.0))
        }
        _ => unpack_hsla_color(cfg.hook_glow_color, 1.0),
    }
}

/// Returns whether hook glow should render for `client_id`.
pub fn should_render_hook_glow(
    cfg: &ExtentedConfig,
    client_id: i32,
    local_ids: [i32; 2],
    spec_active: bool,
    spec_id: i32,
) -> bool {
    if cfg.hook_glow == 0 {
        return false;
    }
    if cfg.hook_glow_target == HOOK_GLOW_TARGET_ALL {
        return true;
    }
    if spec_active && spec_id >= 0 {
        return client_id == spec_id;
    }
    client_id == local_ids[0] || client_id == local_ids[1]
}

/// Renders soft layered additive glow along a hook chain without tip circle blobs.
pub fn render_hook_glow_chain(
    gfx: &mut Graphics,
    chain_start: Vec2,
    hook_pos: Vec2,
    color: ColorRgba,
    thickness: f32,
    intensity: f32,
    alpha: f32,
) {
    if alpha <= 0.01 || intensity <= 0.01 {
        return;
    }
    let dir = hook_pos - chain_start;
    if dir.x * dir.x + dir.y * dir.y <= 1.0 {
        return;
    }
    let a = alpha * intensity;
    let outer_w = thickness * 2.1;
    let inner_w = thickness * 0.9;

    gfx.texture_clear();
    gfx.blend_additive();
    gfx.quads_begin();
    emit_segment_quad(
        gfx,
        chain_start,
        hook_pos,
        outer_w,
        ColorRgba::new(color.r, color.g, color.b, (a * 0.18).min(0.65)),
    );
    emit_segment_quad(
        gfx,
        chain_start,
        hook_pos,
        inner_w,
        ColorRgba::new(
            (color.r * 0.75 + 0.25).min(1.0),
            (color.g * 0.75 + 0.25).min(1.0),
            (color.b * 0.75 + 0.25).min(1.0),
            (a * 0.42).min(0.85),
        ),
    );
    gfx.quads_end();
    gfx.blend_normal();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn own_hook_target_filters_correctly() {
        let mut cfg = ExtentedConfig::default();
        cfg.hook_glow = 1;
        cfg.hook_glow_target = HOOK_GLOW_TARGET_OWN;
        assert!(should_render_hook_glow(&cfg, 2, [2, -1], false, -1));
        assert!(!should_render_hook_glow(&cfg, 5, [2, -1], false, -1));
        assert!(should_render_hook_glow(&cfg, 7, [2, -1], true, 7));

        cfg.hook_glow_target = HOOK_GLOW_TARGET_ALL;
        assert!(should_render_hook_glow(&cfg, 5, [2, -1], false, -1));
    }

    #[test]
    fn resolve_hook_color_modes_work() {
        let mut cfg = ExtentedConfig::default();
        let tee = ColorRgba::new(0.2, 0.8, 0.4, 1.0);
        cfg.hook_glow_color_mode = TEE_TAIL_COLOR_TEE;
        assert_eq!(resolve_hook_glow_color(&cfg, tee, 0.0, 1.0), tee);

        cfg.hook_glow_color_mode = crate::TEE_TAIL_COLOR_SOLID;
        let solid = resolve_hook_glow_color(&cfg, tee, 0.0, 1.0);
        assert!(solid.a > 0.9);
    }
}
