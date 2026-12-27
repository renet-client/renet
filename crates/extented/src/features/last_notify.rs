//! Bubble HUD indicator shown when only one unfrozen player remains in the team.

use renet_graphics::{ColorRgba, Corners, Graphics};
use renet_text::{DEFAULT_TEXT_COLOR, DEFAULT_TEXT_OUTLINE_COLOR, FontPreset, TextRender};

use super::frozen_tees::FrozenTeeEntry;
use super::info_panel::unpack_hsla_color;
use crate::config::ExtentedConfig;

pub const DEFAULT_LAST_NOTIFY_TEXT: &str = "Last!";
// Packed HSLA (H=142, S=64, L=28): dark slate bubble matching Gores toast style.
pub const DEFAULT_LAST_NOTIFY_BG_COLOR: u32 = (142 << 16) | (64 << 8) | 28;
pub const DEFAULT_LAST_NOTIFY_TEXT_COLOR: u32 = 255;

/// Default RGBA color for the last-alive bubble background.
pub fn default_last_notify_bg_rgba() -> ColorRgba {
    unpack_hsla_color(DEFAULT_LAST_NOTIFY_BG_COLOR, 1.0)
}

/// Returns the sole unfrozen client ID in `entries` when team size > 1 and filter passes.
pub fn find_last_unfrozen_in_team(
    entries: &[FrozenTeeEntry],
    include_others: bool,
    target_client_id: Option<usize>,
) -> Option<usize> {
    find_last_unfrozen_in_team_filtered(entries, include_others, target_client_id, false, None)
}

/// Returns the sole unfrozen client ID, optionally excluding the connected dummy from team checks.
pub fn find_last_unfrozen_in_team_filtered(
    entries: &[FrozenTeeEntry],
    include_others: bool,
    target_client_id: Option<usize>,
    ignore_dummy: bool,
    dummy_client_id: Option<usize>,
) -> Option<usize> {
    let excluded = if ignore_dummy { dummy_client_id } else { None };
    let eligible_count = entries
        .iter()
        .filter(|e| Some(e.client_id) != excluded)
        .count();
    if eligible_count <= 1 {
        return None;
    }
    let mut unfrozen_id: Option<usize> = None;
    let mut unfrozen_count = 0usize;
    for entry in entries {
        if Some(entry.client_id) == excluded {
            continue;
        }
        if !entry.frozen {
            unfrozen_id = Some(entry.client_id);
            unfrozen_count += 1;
            if unfrozen_count > 1 {
                return None;
            }
        }
    }
    if unfrozen_count != 1 {
        return None;
    }
    if include_others {
        return unfrozen_id;
    }
    unfrozen_id.filter(|&uid| target_client_id == Some(uid))
}

/// Returns true when the team has >1 eligible players, exactly 1 unfrozen, and team/self filters pass.
pub fn should_show_last_notify(
    cfg: &ExtentedConfig,
    local_team: i32,
    entries: &[FrozenTeeEntry],
    target_client_id: Option<usize>,
    dummy_client_id: Option<usize>,
) -> bool {
    if cfg.hud_last_notify == 0 || (cfg.hud_last_notify_team_only != 0 && local_team == 0) {
        return false;
    }
    find_last_unfrozen_in_team_filtered(
        entries,
        cfg.hud_last_notify_others != 0,
        target_client_id,
        cfg.hud_last_notify_ignore_dummy != 0,
        dummy_client_id,
    )
    .is_some()
}

/// Smooth fade animator for the last-alive HUD bubble.
#[derive(Clone, Copy, Debug, Default)]
pub struct LastNotifyAnimator {
    factor: f32,
}

impl LastNotifyAnimator {
    pub fn reset(&mut self) {
        self.factor = 0.0;
    }

    pub fn update(&mut self, active: bool, dt_s: f32) -> f32 {
        let dt = dt_s.clamp(0.0, 0.05);
        let target = f32::from(active);
        let speed = if active { 18.0 } else { 12.0 };
        self.factor += (target - self.factor) * (1.0 - (-speed * dt).exp());
        if (target - self.factor).abs() < 0.005 {
            self.factor = target;
        }
        self.factor
    }
}

/// Renders the last-alive bubble below the race timer (or at its position when hidden).
pub fn render_last_notify_bubble(
    gfx: &mut Graphics,
    text: &mut TextRender,
    cfg: &ExtentedConfig,
    factor: f32,
    hud_width: f32,
    hud_height: f32,
    timer_visible: bool,
) {
    if factor <= 0.005 {
        return;
    }

    let label = if cfg.hud_last_notify_text.trim().is_empty() {
        DEFAULT_LAST_NOTIFY_TEXT
    } else {
        cfg.hud_last_notify_text.as_str()
    };
    let font_size = cfg.hud_last_notify_size.clamp(5, 24) as f32;
    text.set_font_preset(FontPreset::DefaultFont);
    let text_w = text.text_width(gfx, font_size, label, None, -1.0, 0);

    let pad_x = (font_size * 0.85).max(5.0);
    let pad_y = (font_size * 0.34).max(2.2);
    let box_w = text_w + pad_x * 2.0;
    let box_h = font_size + pad_y * 2.0;
    let rounding = (box_h * 0.42).min(6.0);

    let base_x = (hud_width - box_w) * 0.5;
    let base_y = if timer_visible { 14.5 } else { 2.0 };
    let box_x = (base_x + cfg.hud_last_notify_offset_x as f32)
        .clamp(2.0, (hud_width - box_w - 2.0).max(2.0));
    let box_y = (base_y + cfg.hud_last_notify_offset_y as f32)
        .clamp(1.0, (hud_height - box_h - 1.0).max(1.0))
        - (1.0 - factor) * 2.5;

    let bg_alpha = (cfg.hud_last_notify_bg_alpha.clamp(0, 100) as f32 / 100.0) * factor;
    let bg_color = unpack_hsla_color(cfg.hud_last_notify_bg_color, bg_alpha);
    gfx.draw_rect(box_x, box_y, box_w, box_h, bg_color, Corners::ALL, rounding);

    let text_color = unpack_hsla_color(cfg.hud_last_notify_text_color, factor);
    text.set_text_color(text_color);
    text.set_text_outline_color(ColorRgba::new(0.0, 0.0, 0.0, 0.48 * factor));
    let text_x = box_x + (box_w - text_w) * 0.5;
    let text_y = box_y + (box_h - font_size) * 0.5 - font_size * 0.06;
    text.text(gfx, text_x, text_y, font_size, label, -1.0);
    text.set_text_color(DEFAULT_TEXT_COLOR);
    text.set_text_outline_color(DEFAULT_TEXT_OUTLINE_COLOR);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(client_id: usize, frozen: bool) -> FrozenTeeEntry {
        FrozenTeeEntry { client_id, frozen }
    }

    #[test]
    fn last_notify_respects_team_count_team_only_and_others_flag() {
        let mut cfg = ExtentedConfig::default();
        assert!(!should_show_last_notify(
            &cfg,
            1,
            &[mk(0, false), mk(1, true)],
            Some(0),
            None,
        ));

        cfg.hud_last_notify = 1;
        // single player team never triggers
        assert!(!should_show_last_notify(&cfg, 1, &[mk(0, false)], Some(0), None));
        // 2 unfrozen players never triggers
        assert!(!should_show_last_notify(
            &cfg,
            1,
            &[mk(0, false), mk(1, false)],
            Some(0),
            None,
        ));
        // 1 unfrozen teammate triggers when hud_last_notify_others = 1 (default)
        assert!(should_show_last_notify(
            &cfg,
            0,
            &[mk(0, true), mk(1, false)],
            Some(0),
            None,
        ));
        // only in team filters out team 0
        cfg.hud_last_notify_team_only = 1;
        assert!(!should_show_last_notify(
            &cfg,
            0,
            &[mk(0, true), mk(1, false)],
            Some(0),
            None,
        ));
        assert!(should_show_last_notify(
            &cfg,
            3,
            &[mk(0, true), mk(1, false)],
            Some(0),
            None,
        ));
        // when hud_last_notify_others = 0, triggers only when target is the unfrozen one
        cfg.hud_last_notify_others = 0;
        assert!(!should_show_last_notify(
            &cfg,
            3,
            &[mk(0, true), mk(1, false)],
            Some(0),
            None,
        ));
        assert!(should_show_last_notify(
            &cfg,
            3,
            &[mk(0, false), mk(1, true)],
            Some(0),
            None,
        ));
    }

    #[test]
    fn ignore_dummy_suppresses_solo_with_dummy_and_keeps_real_teammates() {
        let mut cfg = ExtentedConfig {
            hud_last_notify: 1,
            hud_last_notify_ignore_dummy: 1,
            ..ExtentedConfig::default()
        };
        // Player (0) alone in team with dummy (1): never shows regardless of who is frozen
        assert!(!should_show_last_notify(
            &cfg,
            5,
            &[mk(0, false), mk(1, true)],
            Some(0),
            Some(1),
        ));
        assert!(!should_show_last_notify(
            &cfg,
            5,
            &[mk(0, true), mk(1, false)],
            Some(0),
            Some(1),
        ));

        // Player (0), dummy (1), and teammate (2): excluding dummy leaves [0, 2]
        assert!(should_show_last_notify(
            &cfg,
            5,
            &[mk(0, false), mk(1, true), mk(2, true)],
            Some(0),
            Some(1),
        ));
        assert!(!should_show_last_notify(
            &cfg,
            5,
            &[mk(0, false), mk(1, true), mk(2, false)],
            Some(0),
            Some(1),
        ));

        cfg.hud_last_notify_ignore_dummy = 0;
        assert!(should_show_last_notify(
            &cfg,
            5,
            &[mk(0, false), mk(1, true)],
            Some(0),
            Some(1),
        ));
    }

    #[test]
    fn animator_converges_and_resets() {
        let mut anim = LastNotifyAnimator::default();
        assert_eq!(anim.update(false, 0.016), 0.0);
        for _ in 0..30 {
            anim.update(true, 0.02);
        }
        assert!((anim.update(true, 0.02) - 1.0).abs() < 0.01);
        anim.reset();
        assert_eq!(anim.update(false, 0.016), 0.0);
    }
}
