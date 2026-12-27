//! Persistent extended configuration stored in `settings_extented.cfg`.

use std::io::Write;

use renet_engine::storage::{IOFLAG_WRITE, Storage, TYPE_ALL, TYPE_SAVE};

use crate::commands::EXTENTED_COMMANDS;
use crate::features::{
    DEFAULT_AUTO_REPLY_MUTED_TEXT, DEFAULT_AUTO_REPLY_TABBED_TEXT, DEFAULT_AUTO_VOTE_FAR_TEXT,
    DEFAULT_GRADIENT_COLOR1, DEFAULT_GRADIENT_COLOR2, DEFAULT_GRADIENT_COLOR3,
    DEFAULT_GRADIENT_COLOR4, DEFAULT_IDENTITY_HIDE_ALIAS, DEFAULT_INFO_PANEL_ACCENT_COLOR,
    DEFAULT_INFO_PANEL_BG_COLOR, DEFAULT_INFO_PANEL_LABEL_COLOR, DEFAULT_INFO_PANEL_ORDER,
    DEFAULT_INFO_PANEL_TEXT_COLOR, DEFAULT_JUMP_HEIGHT_COLOR, DEFAULT_LASER_GLOW_COLOR,
    DEFAULT_LAST_NOTIFY_BG_COLOR, DEFAULT_LAST_NOTIFY_TEXT, DEFAULT_LAST_NOTIFY_TEXT_COLOR,
    DEFAULT_LIBRE_TRANSLATE_URL, DEFAULT_MOTION_BLUR_STRENGTH, DEFAULT_NOTIFY_BG_COLOR,
    DEFAULT_NOTIFY_TEXT_COLOR, DEFAULT_PARTICLES_3D_COLOR, DEFAULT_PET_SKIN,
    DEFAULT_SHOTGUN_GLOW_COLOR, DEFAULT_TRANSLATE_CMD, DEFAULT_TRANSLATE_TARGET, MAX_PROFILES,
    ProfileEntry, normalize_info_panel_order, parse_profile_entry,
};

pub const EXTENTED_CONFIG_FILE: &str = "settings_extented.cfg";
pub const DEFAULT_CUSTOM_FONT: &str = "DejaVu Sans";

pub const DEFAULT_OUTLINE_COLOR_PACKED: u32 = 0xFF00_0000;
pub const DEFAULT_BG_DRAW_COLOR_PACKED: u32 = 14_024_576;
pub const DEFAULT_INDICATOR_ALIVE_COLOR: u32 = 255;
pub const DEFAULT_INDICATOR_FREEZE_COLOR: u32 = 65_407;
pub const DEFAULT_INDICATOR_SAVED_COLOR: u32 = 0;
pub const DEFAULT_HAMMER_HIT_COLOR: u32 = 1_900_428;
pub const DEFAULT_BINDWHEEL_BG_COLOR: u32 = (145 << 16) | (48 << 8) | 18;
pub const DEFAULT_BINDWHEEL_ACCENT_COLOR: u32 = (130 << 16) | (210 << 8) | 135;
pub const DEFAULT_BINDWHEEL_BORDER_COLOR: u32 = 220;
pub const MAX_BINDWHEEL_BINDS: usize = 64;
pub const DEFAULT_FROZEN_SKIN_COLOR: u32 = (135 << 16) | (200 << 8) | 160;
pub const DEFAULT_HOOK_WHEEL_COLOR: u32 = (146 << 16) | (255 << 8) | 153;
pub const DEFAULT_HOOK_WHEEL_WARNING_COLOR: u32 = (27 << 16) | (255 << 8) | 147;
pub const DEFAULT_HOOK_WHEEL_URGENT_COLOR: u32 = (0 << 16) | (255 << 8) | 159;
pub const DEFAULT_FREEZE_TIMER_SAFE_COLOR: u32 = (85 << 16) | (235 << 8) | 160;
pub const DEFAULT_FREEZE_TIMER_WARN_COLOR: u32 = (22 << 16) | (245 << 8) | 150;
pub const DEFAULT_FREEZE_TIMER_DANGER_COLOR: u32 = (0 << 16) | (245 << 8) | 150;

pub const UI_SOUND_NONE: i32 = 0;
pub const UI_SOUND_HOVER: i32 = 1;
pub const UI_SOUND_ACTIVATE: i32 = 2;
pub const UI_SOUND_ADJUST: i32 = 3;
pub const UI_SOUND_OPEN: i32 = 4;
pub const UI_SOUND_CLOSE: i32 = 5;
pub const UI_SOUND_ENABLE: i32 = 6;
pub const UI_SOUND_DISABLE: i32 = 7;
pub const UI_SOUND_FOCUS: i32 = 8;
pub const UI_SOUND_TAB: i32 = 9;
pub const UI_SOUND_MAX_INDEX: i32 = 9;
pub const UI_SOUND_CHOICE_NAMES: [&str; 10] = [
    "No sound",
    "hover",
    "activate",
    "adjust",
    "open",
    "close",
    "enable",
    "disable",
    "focus",
    "tab",
];

/// Single slot entry stored inside the Bind Wheel (`bindwheel "<name>" "<cmd>" [color]`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BindWheelEntry {
    pub name: String,
    pub command: String,
    pub color: Option<u32>,
    pub hide_command: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExtentedConfig {
    pub custom_font: String,
    pub font_size: i32,
    pub hammer_mode: i32,
    pub emote_wheel_anim_ms: i32,
    pub emote_wheel_anim_mode: i32,
    pub emote_wheel_hover_scale: i32,
    pub emote_wheel_hover_anim_ms: i32,
    pub nameplate_ping_circle: i32,
    pub nameplate_ping_position: i32,
    pub nameplate_ping_style: i32,
    pub nameplate_ping_hide_ms: i32,
    pub nameplate_country: i32,
    pub white_feet: i32,
    pub fast_input: i32,
    pub fast_input_amount: i32,
    pub fast_input_others: i32,
    pub fast_input_repredict_hook: i32,
    pub input_pred_mode: i32,
    pub input_pred_amount_ticks: i32,
    pub input_f_amount: i32,
    pub input_best_smoothing: i32,
    pub input_latency_comp: i32,
    pub input_pred_interp: i32,
    pub input_pred_interp_curve: i32,
    pub input_adaptive_jitter: i32,
    pub input_boundary_filter: i32,
    pub input_split_hook: i32,
    pub input_hook_amount_ms: i32,
    pub input_hook_amount_ticks: i32,
    pub input_snow_hook_link: i32,
    pub input_others_separate: i32,
    pub input_others_amount_ms: i32,
    pub input_others_amount_ticks: i32,
    pub input_others_only_frozen: i32,
    pub input_others_immediate: i32,
    pub always_repredict: i32,
    pub input_debounce: i32,
    pub snap_tap: i32,
    pub snap_tap_delay_ms: i32,
    pub micro_tap: i32,
    pub micro_tap_condition: i32,
    pub micro_tap_ticks: i32,
    pub auto_margin: i32,
    pub fast_map_download: i32,
    pub fast_map_download_window: i32,
    pub predict_ddnet_teleport: i32,
    pub predict_tele_to_death: i32,
    pub predict_death_tiles: i32,
    pub predict_others_effects: i32,
    pub predict_grenade_gores_tele: i32,
    pub predict_vanilla_hammer_fix: i32,
    pub gores_mode: i32,
    pub gores_return_delay_ms: i32,
    pub gores_buffer: i32,
    pub gores_hud_hammer: i32,
    pub gores_notify_hammer: i32,
    pub gores_notify_hammer_ms: i32,
    pub hud_weapon_anim: i32,
    pub remove_anti: i32,
    pub remove_anti_ticks: i32,
    pub remove_anti_delay_ticks: i32,
    pub unpred_others_in_freeze: i32,
    pub pred_margin_in_freeze: i32,
    pub pred_margin_in_freeze_amount: i32,
    pub antiping_improved: i32,
    pub antiping_stable_direction: i32,
    pub antiping_negative_buffer: i32,
    pub antiping_uncertainty_scale: i32,
    pub hide_join_motd: i32,
    pub scoreboard_always_cursor: i32,
    pub auto_select_hammer: i32,
    pub chat_strip_server_prefix: i32,
    pub chat_strip_echo_dash: i32,
    pub chat_hide_ids: i32,
    pub chat_bubble_gap: i32,
    pub chat_bubble_rounding: i32,
    pub chat_bubble_custom_opacity: i32,
    pub chat_bubble_opacity: i32,
    pub chat_accent_stripe: i32,
    pub chat_actions: i32,
    pub chat_text_select: i32,
    pub chat_multi_select: i32,
    pub chat_player_picker: i32,
    pub chat_command_hints: i32,
    pub chat_fix_layout: i32,
    pub chat_show_layout: i32,
    pub chat_save_draft: i32,
    pub chat_draft_share_modes: i32,
    pub chat_draft_reset_secs: i32,
    pub chat_draft_saved_notify: i32,
    pub chat_draft_reset_notify: i32,
    pub chat_scroll: i32,
    pub chat_scrollbar_side: i32,
    pub chat_anim_open: i32,
    pub chat_anim_messages: i32,
    pub chat_anim_typing: i32,
    pub chat_anim_cursor: i32,
    pub chat_translate_provider: i32,
    pub chat_translate_target: String,
    pub chat_translate_cmd: String,
    pub chat_translate_instant: i32,
    pub chat_translate_libre_url: String,
    pub chat_translate_libre_key: String,
    pub jump_height: i32,
    pub jump_height_color: u32,
    pub jump_height_size: i32,
    pub jump_height_alpha: i32,
    pub jump_height_ceiling_stop: i32,
    pub jump_height_hide_no_jump: i32,
    pub info_panel: i32,
    pub info_panel_anchor: i32,
    pub info_panel_offset_y: i32,
    pub info_panel_width: i32,
    pub info_panel_fit_width: i32,
    pub info_panel_font_size: i32,
    pub info_panel_rounding: i32,
    pub info_panel_bg_color: u32,
    pub info_panel_bg_alpha: i32,
    pub info_panel_text_color: u32,
    pub info_panel_text_alpha: i32,
    pub info_panel_label_color: u32,
    pub info_panel_accent: i32,
    pub info_panel_accent_color: u32,
    pub info_panel_labels: i32,
    pub info_panel_icons: i32,
    pub info_panel_icons_position: i32,
    pub info_panel_dividers: i32,
    pub info_panel_compact: i32,
    pub info_panel_dynamic_colors: i32,
    pub info_panel_12h: i32,
    pub info_panel_seconds: i32,
    pub info_panel_timezone: i32,
    pub info_panel_timezone_format: i32,
    pub info_panel_ping_ms: i32,
    pub info_panel_pred_ms: i32,
    pub info_panel_fps_cur: i32,
    pub info_panel_fps_avg: i32,
    pub info_panel_fps_max: i32,
    pub info_panel_order: String,
    pub info_panel_show_local_time: i32,
    pub info_panel_show_race_time: i32,
    pub info_panel_show_fps: i32,
    pub info_panel_show_ping: i32,
    pub info_panel_show_prediction: i32,
    pub info_panel_show_position: i32,
    pub info_panel_show_velocity: i32,
    pub info_panel_show_angle: i32,
    pub info_panel_show_zoom: i32,
    pub frozen_tees: i32,
    pub frozen_tees_layout: i32,
    pub frozen_tees_skins: i32,
    pub frozen_tees_team_only: i32,
    pub frozen_tees_text: i32,
    pub frozen_tees_size: i32,
    pub frozen_tees_max_rows: i32,
    pub outline: i32,
    pub outline_entities: i32,
    pub outline_solid: i32,
    pub outline_width_solid: i32,
    pub outline_color_solid: u32,
    pub outline_freeze: i32,
    pub outline_width_freeze: i32,
    pub outline_color_freeze: u32,
    pub outline_unfreeze: i32,
    pub outline_width_unfreeze: i32,
    pub outline_color_unfreeze: u32,
    pub outline_kill: i32,
    pub outline_width_kill: i32,
    pub outline_color_kill: u32,
    pub outline_tele: i32,
    pub outline_width_tele: i32,
    pub outline_color_tele: u32,
    pub rgb_tees: i32,
    pub rgb_weapons: i32,
    pub rgb_hook: i32,
    pub rgb_others: i32,
    pub rgb_mode: i32,
    pub rgb_speed: i32,
    pub tee_tail: i32,
    pub tee_tail_others: i32,
    pub tee_tail_fade: i32,
    pub tee_tail_taper: i32,
    pub tee_tail_color_mode: i32,
    pub tee_tail_style: i32,
    pub tee_tail_sparkle_density: i32,
    pub tee_tail_sparkle_size: i32,
    pub tee_tail_sparkle_spread: i32,
    pub tee_tail_sparkle_speed: i32,
    pub tee_tail_helix_count: i32,
    pub tee_tail_color: u32,
    pub tee_tail_width: i32,
    pub tee_tail_length: i32,
    pub tee_tail_alpha: i32,
    pub bg_draw_color: u32,
    pub bg_draw_width: i32,
    pub bg_draw_fade_time: i32,
    pub bg_draw_max_items: i32,
    pub player_indicator: i32,
    pub player_indicator_freeze_only: i32,
    pub player_indicator_team_only: i32,
    pub player_indicator_hide_visible: i32,
    pub player_indicator_tees: i32,
    pub player_indicator_radius: i32,
    pub player_indicator_opacity: i32,
    pub player_indicator_var_dist: i32,
    pub player_indicator_offset: i32,
    pub player_indicator_offset_max: i32,
    pub player_indicator_max_dist: i32,
    pub player_indicator_alive_color: u32,
    pub player_indicator_freeze_color: u32,
    pub player_indicator_saved_color: u32,
    pub player_indicator_smooth: i32,
    pub player_indicator_trail: i32,
    pub player_indicator_events: i32,
    pub hammer_hit: i32,
    pub hammer_hit_style: i32,
    pub hammer_hit_color_mode: i32,
    pub hammer_hit_color: u32,
    pub hammer_hit_size: i32,
    pub detailed_votes_counts: i32,
    pub detailed_votes_bar: i32,
    pub notify_center: i32,
    pub notify_finish: i32,
    pub notify_kill: i32,
    pub notify_friend_join: i32,
    pub notify_friend_leave: i32,
    pub notify_friend_death: i32,
    pub notify_pause_move: i32,
    pub notify_pause_pushed: i32,
    pub notify_pause_delay_ms: i32,
    pub notify_icons: i32,
    pub notify_anim: i32,
    pub notify_accent: i32,
    pub notify_accent_side: i32,
    pub notify_progress: i32,
    pub notify_progress_pos: i32,
    pub notify_duration_ms: i32,
    pub notify_max_visible: i32,
    pub notify_width: i32,
    pub notify_font_size: i32,
    pub notify_rounding: i32,
    pub notify_offset_y: i32,
    pub notify_gap: i32,
    pub notify_bg_color: u32,
    pub notify_bg_alpha: i32,
    pub notify_text_color: u32,
    pub notify_text_alpha: i32,
    pub hud_last_notify: i32,
    pub hud_last_notify_others: i32,
    pub hud_last_notify_team_only: i32,
    pub hud_last_notify_ignore_dummy: i32,
    pub hud_last_notify_text: String,
    pub hud_last_notify_size: i32,
    pub hud_last_notify_text_color: u32,
    pub hud_last_notify_bg_color: u32,
    pub hud_last_notify_bg_alpha: i32,
    pub hud_last_notify_offset_x: i32,
    pub hud_last_notify_offset_y: i32,
    pub notify_last_alive: i32,
    pub notify_last_alive_others: i32,
    pub notify_last_alive_team_only: i32,
    pub notify_last_alive_ignore_dummy: i32,
    pub floating_chat: i32,
    pub floating_chat_self: i32,
    pub floating_chat_replace_emote: i32,
    pub floating_chat_status_dots_only: i32,
    pub floating_chat_duration: i32,
    pub floating_chat_max_count: i32,
    pub floating_chat_anim: i32,
    pub floating_chat_width: i32,
    pub floating_chat_font_size: i32,
    pub floating_chat_padding: i32,
    pub floating_chat_rounding: i32,
    pub floating_chat_gap: i32,
    pub floating_chat_offset_y: i32,
    pub floating_chat_bg_color: u32,
    pub floating_chat_bg_alpha: i32,
    pub floating_chat_text_alpha: i32,
    pub floating_chat_self_alpha: i32,
    pub nameplate_menu_icon: i32,
    pub hide_menu_status: i32,
    pub hide_chat_status: i32,
    pub hide_chat_status_commands_only: i32,
    pub menu_tee_cursor: i32,
    pub menu_anim_hover: i32,
    pub menu_anim_settings: i32,
    pub menu_anim_other: i32,
    pub menu_ui_sounds: i32,
    pub menu_ui_sound_hover: i32,
    pub menu_ui_sound_button: i32,
    pub menu_ui_sound_checkbox: i32,
    pub menu_ui_sound_slider: i32,
    pub menu_ui_sound_open: i32,
    pub menu_ui_sound_close: i32,
    pub menu_ui_sound_focus: i32,
    pub menu_ui_sound_tab: i32,
    pub unpause_on_move: i32,
    pub unpause_on_move_only_frozen: i32,
    pub close_chat_on_move: i32,
    pub close_chat_on_move_only_frozen: i32,
    pub close_menu_on_move: i32,
    pub close_menu_on_move_only_frozen: i32,
    pub camera_drift: i32,
    pub camera_drift_amount: i32,
    pub camera_drift_smoothness: i32,
    pub camera_drift_reverse: i32,
    pub dynamic_fov: i32,
    pub dynamic_fov_amount: i32,
    pub dynamic_fov_smoothness: i32,
    pub cinematic_camera: i32,
    pub cinematic_camera_smoothness: i32,
    pub smooth_spec_transition: i32,
    pub smooth_spec_transition_smoothness: i32,
    pub smooth_death_transition: i32,
    pub smooth_death_transition_smoothness: i32,
    pub smooth_dummy_transition: i32,
    pub smooth_dummy_transition_smoothness: i32,
    pub smooth_zoom: i32,
    pub smooth_zoom_smoothness: i32,
    pub zoom_instant_reverse: i32,
    pub keep_failed_vote_reason: i32,
    pub vote_queue: i32,
    pub desktop_notify: i32,
    pub desktop_notify_mention: i32,
    pub desktop_notify_vote: i32,
    pub desktop_notify_alert: i32,
    pub desktop_notify_hooked: i32,
    pub desktop_notify_moved: i32,
    pub desktop_notify_finish: i32,
    pub desktop_notify_friend_join: i32,
    pub desktop_notify_freeze_alone: i32,
    pub auto_reply_tabbed: i32,
    pub auto_reply_tabbed_text: String,
    pub auto_reply_muted: i32,
    pub auto_reply_muted_text: String,
    pub mention_bubbles: i32,
    pub mention_bubbles_size: i32,
    pub mention_bubbles_x: i32,
    pub mention_bubbles_y: i32,
    pub mention_bubbles_duration: i32,
    pub mention_bubbles_hide_in_floating_chat: i32,
    pub scoreboard_show_muted: i32,
    pub chat_log_muted: i32,
    pub chat_filter: i32,
    pub chat_filter_char: i32,
    pub chat_filter_whole_words: i32,
    pub chat_filter_console: i32,
    pub chat_filter_server: i32,
    pub chat_filter_names: i32,
    pub bindwheel_mode: i32,
    pub bindwheel_reset_mouse: i32,
    pub bindwheel_anim_mode: i32,
    pub bindwheel_anim_ms: i32,
    pub bindwheel_hover_scale: i32,
    pub bindwheel_hover_anim_ms: i32,
    pub bindwheel_smooth_highlight: i32,
    pub bindwheel_outer_radius: i32,
    pub bindwheel_inner_radius: i32,
    pub bindwheel_sector_gap: i32,
    pub bindwheel_dividers: i32,
    pub bindwheel_show_command: i32,
    pub bindwheel_font_size: i32,
    pub bindwheel_bg_color: u32,
    pub bindwheel_bg_alpha: i32,
    pub bindwheel_accent_color: u32,
    pub bindwheel_accent_alpha: i32,
    pub bindwheel_border_color: u32,
    pub bindwheel_border_alpha: i32,
    pub bindwheel_color_preset: i32,
    pub bindwheel_color_fx: i32,
    pub bindwheel_color_fx_speed: i32,
    pub bindwheel_binds: Vec<BindWheelEntry>,
    pub block_pause_in_air: i32,
    pub block_pause_allow_wall_hook: i32,
    pub block_pause_allow_solid_below: i32,
    pub block_pause_allow_frozen: i32,
    pub block_pause_disallow_on_players: i32,
    pub block_pause_notify: i32,
    pub block_chat_in_air: i32,
    pub block_chat_allow_wall_hook: i32,
    pub block_chat_allow_solid_below: i32,
    pub block_chat_allow_frozen: i32,
    pub block_chat_disallow_on_players: i32,
    pub block_chat_notify: i32,
    pub frozen_hammer_icon: i32,
    pub frozen_hammer_scope: i32,
    pub frozen_hammer_size: i32,
    pub frozen_hammer_alpha: i32,
    pub frozen_keep_skin: i32,
    pub frozen_show_weapon: i32,
    pub frozen_skin_filter: i32,
    pub frozen_skin_intensity: i32,
    pub frozen_skin_color: u32,
    pub frozen_skin_feet: i32,
    pub hook_wheel: i32,
    pub hook_wheel_others: i32,
    pub hook_wheel_smooth: i32,
    pub hook_wheel_smoothness: i32,
    pub hook_wheel_effects: i32,
    pub hook_wheel_endless_style: i32,
    pub hook_wheel_size: i32,
    pub hook_wheel_color: u32,
    pub hook_wheel_warning_color: u32,
    pub hook_wheel_urgent_color: u32,
    pub freeze_timer: i32,
    pub freeze_timer_size: i32,
    pub freeze_timer_colorize: i32,
    pub freeze_timer_green_tiles: i32,
    pub freeze_timer_orange_tiles: i32,
    pub freeze_timer_safe_surface: i32,
    pub freeze_timer_safe_color: u32,
    pub freeze_timer_warn_color: u32,
    pub freeze_timer_danger_color: u32,
    pub profile_skin: i32,
    pub profile_colors: i32,
    pub profile_emote: i32,
    pub profile_name: i32,
    pub profile_clan: i32,
    pub profile_flag: i32,
    pub profile_overwrite_clan_with_empty: i32,
    pub profiles: Vec<ProfileEntry>,
    pub pet_show: i32,
    pub pet_skin: String,
    pub pet_size: i32,
    pub pet_alpha: i32,
    pub freeze_kill: i32,
    pub freeze_kill_on_ground: i32,
    pub nameplate_finish_flag: i32,
    pub nameplate_spec_dim: i32,
    pub identity_hide: i32,
    pub identity_hide_dummy: i32,
    pub identity_hide_name: i32,
    pub identity_hide_alias: String,
    pub identity_hide_skin: i32,
    pub identity_hide_messages: i32,
    pub identity_hide_extras: i32,
    pub auto_vote_far: i32,
    pub auto_vote_far_time: i32,
    pub auto_vote_far_tag: i32,
    pub auto_vote_far_text: String,
    pub nameplate_gradient: i32,
    pub nameplate_gradient_clan: i32,
    pub nameplate_gradient_mode: i32,
    pub nameplate_gradient_target: i32,
    pub nameplate_gradient_animate_speed: i32,
    pub nameplate_gradient_color_count: i32,
    pub nameplate_gradient_color1: u32,
    pub nameplate_gradient_color2: u32,
    pub nameplate_gradient_color3: u32,
    pub nameplate_gradient_color4: u32,
    pub particles_3d: i32,
    pub particles_3d_only_entities: i32,
    pub particles_3d_in_menu: i32,
    pub particles_3d_type: i32,
    pub particles_3d_density: i32,
    pub particles_3d_size_max: i32,
    pub particles_3d_speed: i32,
    pub particles_3d_depth: i32,
    pub particles_3d_alpha: i32,
    pub particles_3d_push_radius: i32,
    pub particles_3d_push_strength: i32,
    pub particles_3d_collide: i32,
    pub particles_3d_view_margin: i32,
    pub particles_3d_color_mode: i32,
    pub particles_3d_color: u32,
    pub particles_3d_glow: i32,
    pub particles_3d_target: i32,
    pub particles_3d_cursor_physics: i32,
    pub laser_glow: i32,
    pub laser_glow_power: i32,
    pub laser_glow_mode: i32,
    pub laser_glow_color: u32,
    pub shotgun_glow: i32,
    pub shotgun_glow_power: i32,
    pub shotgun_glow_mode: i32,
    pub shotgun_glow_color: u32,
    pub motion_blur: i32,
    pub motion_blur_strength: i32,
    pub color_correction: i32,
    pub color_preset: i32,
    pub color_preset_strength: i32,
    pub color_brightness: i32,
    pub color_contrast: i32,
    pub color_saturation: i32,
    pub color_vibrance: i32,
    pub color_temperature: i32,
    pub color_tint: i32,
    pub color_gamma: i32,
    pub color_adaptive: i32,
    pub color_adaptive_strength: i32,
    pub cvd_enabled: i32,
    pub cvd_protanomaly: i32,
    pub cvd_protanomaly_sev: i32,
    pub cvd_deuteranomaly: i32,
    pub cvd_deuteranomaly_sev: i32,
    pub cvd_tritanomaly: i32,
    pub cvd_tritanomaly_sev: i32,
    pub cvd_protanopia: i32,
    pub cvd_protanopia_sev: i32,
    pub cvd_deuteranopia: i32,
    pub cvd_deuteranopia_sev: i32,
    pub cvd_tritanopia: i32,
    pub cvd_tritanopia_sev: i32,
    pub cvd_rod_mono: i32,
    pub cvd_rod_mono_sev: i32,
    pub cvd_bcm: i32,
    pub cvd_bcm_sev: i32,
    pub cvd_verriest1: i32,
    pub cvd_verriest1_sev: i32,
    pub cvd_verriest2: i32,
    pub cvd_verriest2_sev: i32,
    pub cvd_verriest3: i32,
    pub cvd_verriest3_sev: i32,
    pub pistol_recoil: i32,
    pub pistol_recoil_strength: i32,
    pub pistol_smoke: i32,
    pub pistol_casings: i32,
    pub tee_elastic: i32,
    pub tee_elastic_strength: i32,
    pub jump_shockwave: i32,
    pub jump_shockwave_others: i32,
    pub jump_shockwave_radius: i32,
    pub jump_shockwave_strength: i32,
    pub hook_glow: i32,
    pub hook_glow_target: i32,
    pub hook_glow_color_mode: i32,
    pub hook_glow_color: u32,
    pub hook_glow_rainbow_speed: i32,
    pub hook_glow_thickness: i32,
    pub hook_glow_intensity: i32,
    pub screen_stretch: i32,
    pub screen_stretch_ratio: i32,
    pub screen_stretch_world: i32,
    pub screen_stretch_hud: i32,
    pub screen_stretch_menus: i32,
    pub extented_binds: Vec<(String, String)>,
}

impl Default for ExtentedConfig {
    fn default() -> Self {
        Self {
            custom_font: DEFAULT_CUSTOM_FONT.to_owned(),
            font_size: 100,
            hammer_mode: 0,
            emote_wheel_anim_ms: 80,
            emote_wheel_anim_mode: 0,
            emote_wheel_hover_scale: 1,
            emote_wheel_hover_anim_ms: 40,
            nameplate_ping_circle: 0,
            nameplate_ping_position: 0,
            nameplate_ping_style: 0,
            nameplate_ping_hide_ms: 0,
            nameplate_country: 0,
            white_feet: 0,
            fast_input: 0,
            fast_input_amount: 20,
            fast_input_others: 0,
            fast_input_repredict_hook: 0,
            input_pred_mode: 0,
            input_pred_amount_ticks: 100,
            input_f_amount: 1000,
            input_best_smoothing: 0,
            input_latency_comp: 0,
            input_pred_interp: 0,
            input_pred_interp_curve: 1,
            input_adaptive_jitter: 1,
            input_boundary_filter: 1,
            input_split_hook: 0,
            input_hook_amount_ms: 20,
            input_hook_amount_ticks: 100,
            input_snow_hook_link: 0,
            input_others_separate: 0,
            input_others_amount_ms: 10,
            input_others_amount_ticks: 100,
            input_others_only_frozen: 0,
            input_others_immediate: 0,
            always_repredict: 0,
            input_debounce: 0,
            snap_tap: 0,
            snap_tap_delay_ms: 0,
            micro_tap: 0,
            micro_tap_condition: 1,
            micro_tap_ticks: 1,
            auto_margin: 0,
            fast_map_download: 0,
            fast_map_download_window: 100,
            predict_ddnet_teleport: 0,
            predict_tele_to_death: 0,
            predict_death_tiles: 0,
            predict_others_effects: 0,
            predict_grenade_gores_tele: 0,
            predict_vanilla_hammer_fix: 0,
            gores_mode: 0,
            gores_return_delay_ms: 0,
            gores_buffer: 1,
            gores_hud_hammer: 1,
            gores_notify_hammer: 0,
            gores_notify_hammer_ms: 200,
            hud_weapon_anim: 0,
            remove_anti: 0,
            remove_anti_ticks: 5,
            remove_anti_delay_ticks: 25,
            unpred_others_in_freeze: 0,
            pred_margin_in_freeze: 0,
            pred_margin_in_freeze_amount: 15,
            antiping_improved: 0,
            antiping_stable_direction: 1,
            antiping_negative_buffer: 0,
            antiping_uncertainty_scale: 150,
            hide_join_motd: 0,
            scoreboard_always_cursor: 0,
            auto_select_hammer: 0,
            chat_strip_server_prefix: 0,
            chat_strip_echo_dash: 0,
            chat_hide_ids: 0,
            chat_bubble_gap: 1,
            chat_bubble_rounding: 35,
            chat_bubble_custom_opacity: 0,
            chat_bubble_opacity: 35,
            chat_accent_stripe: 0,
            chat_actions: 0,
            chat_text_select: 0,
            chat_multi_select: 0,
            chat_player_picker: 0,
            chat_command_hints: 0,
            chat_fix_layout: 0,
            chat_show_layout: 0,
            chat_save_draft: 0,
            chat_draft_share_modes: 0,
            chat_draft_reset_secs: 300,
            chat_draft_saved_notify: 0,
            chat_draft_reset_notify: 0,
            chat_scroll: 0,
            chat_scrollbar_side: 1,
            chat_anim_open: 0,
            chat_anim_messages: 0,
            chat_anim_typing: 0,
            chat_anim_cursor: 0,
            chat_translate_provider: 0,
            chat_translate_target: DEFAULT_TRANSLATE_TARGET.to_owned(),
            chat_translate_cmd: DEFAULT_TRANSLATE_CMD.to_owned(),
            chat_translate_instant: 0,
            chat_translate_libre_url: DEFAULT_LIBRE_TRANSLATE_URL.to_owned(),
            chat_translate_libre_key: String::new(),
            jump_height: 0,
            jump_height_color: DEFAULT_JUMP_HEIGHT_COLOR,
            jump_height_size: 2,
            jump_height_alpha: 75,
            jump_height_ceiling_stop: 0,
            jump_height_hide_no_jump: 1,
            info_panel: 0,
            info_panel_anchor: 0,
            info_panel_offset_y: 0,
            info_panel_width: 78,
            info_panel_fit_width: 1,
            info_panel_font_size: 60,
            info_panel_rounding: 5,
            info_panel_bg_color: DEFAULT_INFO_PANEL_BG_COLOR,
            info_panel_bg_alpha: 55,
            info_panel_text_color: DEFAULT_INFO_PANEL_TEXT_COLOR,
            info_panel_text_alpha: 100,
            info_panel_label_color: DEFAULT_INFO_PANEL_LABEL_COLOR,
            info_panel_accent: 0,
            info_panel_accent_color: DEFAULT_INFO_PANEL_ACCENT_COLOR,
            info_panel_labels: 0,
            info_panel_icons: 1,
            info_panel_icons_position: 0,
            info_panel_dividers: 0,
            info_panel_compact: 1,
            info_panel_dynamic_colors: 1,
            info_panel_12h: 0,
            info_panel_seconds: 0,
            info_panel_timezone: 0,
            info_panel_timezone_format: 0,
            info_panel_ping_ms: 1,
            info_panel_pred_ms: 1,
            info_panel_fps_cur: 1,
            info_panel_fps_avg: 0,
            info_panel_fps_max: 0,
            info_panel_order: DEFAULT_INFO_PANEL_ORDER.to_owned(),
            info_panel_show_local_time: 1,
            info_panel_show_race_time: 1,
            info_panel_show_fps: 1,
            info_panel_show_ping: 1,
            info_panel_show_prediction: 0,
            info_panel_show_position: 1,
            info_panel_show_velocity: 1,
            info_panel_show_angle: 1,
            info_panel_show_zoom: 1,
            frozen_tees: 0,
            frozen_tees_layout: 0,
            frozen_tees_skins: 1,
            frozen_tees_team_only: 0,
            frozen_tees_text: 0,
            frozen_tees_size: 15,
            frozen_tees_max_rows: 1,
            outline: 0,
            outline_entities: 0,
            outline_solid: 0,
            outline_width_solid: 2,
            outline_color_solid: DEFAULT_OUTLINE_COLOR_PACKED,
            outline_freeze: 0,
            outline_width_freeze: 2,
            outline_color_freeze: DEFAULT_OUTLINE_COLOR_PACKED,
            outline_unfreeze: 0,
            outline_width_unfreeze: 2,
            outline_color_unfreeze: DEFAULT_OUTLINE_COLOR_PACKED,
            outline_kill: 0,
            outline_width_kill: 2,
            outline_color_kill: DEFAULT_OUTLINE_COLOR_PACKED,
            outline_tele: 0,
            outline_width_tele: 2,
            outline_color_tele: DEFAULT_OUTLINE_COLOR_PACKED,
            rgb_tees: 0,
            rgb_weapons: 0,
            rgb_hook: 0,
            rgb_others: 0,
            rgb_mode: 0,
            rgb_speed: 100,
            tee_tail: 0,
            tee_tail_others: 1,
            tee_tail_fade: 0,
            tee_tail_taper: 1,
            tee_tail_color_mode: 0,
            tee_tail_style: 0,
            tee_tail_sparkle_density: 3,
            tee_tail_sparkle_size: 100,
            tee_tail_sparkle_spread: 100,
            tee_tail_sparkle_speed: 100,
            tee_tail_helix_count: 2,
            tee_tail_color: 255,
            tee_tail_width: 15,
            tee_tail_length: 25,
            tee_tail_alpha: 80,
            bg_draw_color: DEFAULT_BG_DRAW_COLOR_PACKED,
            bg_draw_width: 5,
            bg_draw_fade_time: 0,
            bg_draw_max_items: 128,
            player_indicator: 0,
            player_indicator_freeze_only: 0,
            player_indicator_team_only: 0,
            player_indicator_hide_visible: 0,
            player_indicator_tees: 0,
            player_indicator_radius: 4,
            player_indicator_opacity: 50,
            player_indicator_var_dist: 0,
            player_indicator_offset: 42,
            player_indicator_offset_max: 100,
            player_indicator_max_dist: 1000,
            player_indicator_alive_color: DEFAULT_INDICATOR_ALIVE_COLOR,
            player_indicator_freeze_color: DEFAULT_INDICATOR_FREEZE_COLOR,
            player_indicator_saved_color: DEFAULT_INDICATOR_SAVED_COLOR,
            player_indicator_smooth: 1,
            player_indicator_trail: 0,
            player_indicator_events: 1,
            hammer_hit: 0,
            hammer_hit_style: 0,
            hammer_hit_color_mode: 0,
            hammer_hit_color: DEFAULT_HAMMER_HIT_COLOR,
            hammer_hit_size: 100,
            detailed_votes_counts: 0,
            detailed_votes_bar: 0,
            notify_center: 0,
            notify_finish: 1,
            notify_kill: 1,
            notify_friend_join: 0,
            notify_friend_leave: 0,
            notify_friend_death: 0,
            notify_pause_move: 0,
            notify_pause_pushed: 0,
            notify_pause_delay_ms: 500,
            notify_icons: 1,
            notify_anim: 0,
            notify_accent: 1,
            notify_accent_side: 0,
            notify_progress: 1,
            notify_progress_pos: 1,
            notify_duration_ms: 4000,
            notify_max_visible: 4,
            notify_width: 124,
            notify_font_size: 60,
            notify_rounding: 6,
            notify_offset_y: 0,
            notify_gap: 3,
            notify_bg_color: DEFAULT_NOTIFY_BG_COLOR,
            notify_bg_alpha: 74,
            notify_text_color: DEFAULT_NOTIFY_TEXT_COLOR,
            notify_text_alpha: 100,
            hud_last_notify: 0,
            hud_last_notify_others: 1,
            hud_last_notify_team_only: 0,
            hud_last_notify_ignore_dummy: 0,
            hud_last_notify_text: DEFAULT_LAST_NOTIFY_TEXT.to_owned(),
            hud_last_notify_size: 8,
            hud_last_notify_text_color: DEFAULT_LAST_NOTIFY_TEXT_COLOR,
            hud_last_notify_bg_color: DEFAULT_LAST_NOTIFY_BG_COLOR,
            hud_last_notify_bg_alpha: 72,
            hud_last_notify_offset_x: 0,
            hud_last_notify_offset_y: 0,
            notify_last_alive: 0,
            notify_last_alive_others: 1,
            notify_last_alive_team_only: 0,
            notify_last_alive_ignore_dummy: 0,
            floating_chat: 1,
            floating_chat_self: 1,
            floating_chat_replace_emote: 0,
            floating_chat_status_dots_only: 0,
            floating_chat_duration: 4,
            floating_chat_max_count: 2,
            floating_chat_anim: 0,
            floating_chat_width: 280,
            floating_chat_font_size: 22,
            floating_chat_padding: 8,
            floating_chat_rounding: 5,
            floating_chat_gap: 5,
            floating_chat_offset_y: 12,
            floating_chat_bg_color: 0,
            floating_chat_bg_alpha: 40,
            floating_chat_text_alpha: 100,
            floating_chat_self_alpha: 60,
            nameplate_menu_icon: 0,
            hide_menu_status: 0,
            hide_chat_status: 0,
            hide_chat_status_commands_only: 0,
            menu_tee_cursor: 0,
            menu_anim_hover: 0,
            menu_anim_settings: 0,
            menu_anim_other: 0,
            menu_ui_sounds: 0,
            menu_ui_sound_hover: UI_SOUND_HOVER,
            menu_ui_sound_button: UI_SOUND_ACTIVATE,
            menu_ui_sound_checkbox: UI_SOUND_ACTIVATE,
            menu_ui_sound_slider: UI_SOUND_ADJUST,
            menu_ui_sound_open: UI_SOUND_OPEN,
            menu_ui_sound_close: UI_SOUND_CLOSE,
            menu_ui_sound_focus: UI_SOUND_FOCUS,
            menu_ui_sound_tab: UI_SOUND_TAB,
            unpause_on_move: 0,
            unpause_on_move_only_frozen: 0,
            close_chat_on_move: 0,
            close_chat_on_move_only_frozen: 0,
            close_menu_on_move: 0,
            close_menu_on_move_only_frozen: 0,
            camera_drift: 0,
            camera_drift_amount: 50,
            camera_drift_smoothness: 80,
            camera_drift_reverse: 0,
            dynamic_fov: 0,
            dynamic_fov_amount: 50,
            dynamic_fov_smoothness: 80,
            cinematic_camera: 0,
            cinematic_camera_smoothness: 80,
            smooth_spec_transition: 0,
            smooth_spec_transition_smoothness: 65,
            smooth_death_transition: 0,
            smooth_death_transition_smoothness: 50,
            smooth_dummy_transition: 0,
            smooth_dummy_transition_smoothness: 65,
            smooth_zoom: 0,
            smooth_zoom_smoothness: 80,
            zoom_instant_reverse: 1,
            keep_failed_vote_reason: 0,
            vote_queue: 0,
            desktop_notify: 1,
            desktop_notify_mention: 1,
            desktop_notify_vote: 1,
            desktop_notify_alert: 1,
            desktop_notify_hooked: 0,
            desktop_notify_moved: 0,
            desktop_notify_finish: 0,
            desktop_notify_friend_join: 0,
            desktop_notify_freeze_alone: 0,
            auto_reply_tabbed: 0,
            auto_reply_tabbed_text: DEFAULT_AUTO_REPLY_TABBED_TEXT.to_owned(),
            auto_reply_muted: 0,
            auto_reply_muted_text: DEFAULT_AUTO_REPLY_MUTED_TEXT.to_owned(),
            mention_bubbles: 0,
            mention_bubbles_size: 8,
            mention_bubbles_x: 50,
            mention_bubbles_y: 75,
            mention_bubbles_duration: 4,
            mention_bubbles_hide_in_floating_chat: 1,
            scoreboard_show_muted: 0,
            chat_log_muted: 0,
            chat_filter: 0,
            chat_filter_char: 0,
            chat_filter_whole_words: 1,
            chat_filter_console: 0,
            chat_filter_server: 0,
            chat_filter_names: 0,
            bindwheel_mode: 0,
            bindwheel_reset_mouse: 0,
            bindwheel_anim_mode: 0,
            bindwheel_anim_ms: 120,
            bindwheel_hover_scale: 1,
            bindwheel_hover_anim_ms: 60,
            bindwheel_smooth_highlight: 1,
            bindwheel_outer_radius: 195,
            bindwheel_inner_radius: 72,
            bindwheel_sector_gap: 2,
            bindwheel_dividers: 1,
            bindwheel_show_command: 1,
            bindwheel_font_size: 13,
            bindwheel_bg_color: DEFAULT_BINDWHEEL_BG_COLOR,
            bindwheel_bg_alpha: 58,
            bindwheel_accent_color: DEFAULT_BINDWHEEL_ACCENT_COLOR,
            bindwheel_accent_alpha: 38,
            bindwheel_border_color: DEFAULT_BINDWHEEL_BORDER_COLOR,
            bindwheel_border_alpha: 45,
            bindwheel_color_preset: 0,
            bindwheel_color_fx: 0,
            bindwheel_color_fx_speed: 100,
            bindwheel_binds: Vec::new(),
            block_pause_in_air: 0,
            block_pause_allow_wall_hook: 0,
            block_pause_allow_solid_below: 0,
            block_pause_allow_frozen: 0,
            block_pause_disallow_on_players: 0,
            block_pause_notify: 0,
            block_chat_in_air: 0,
            block_chat_allow_wall_hook: 0,
            block_chat_allow_solid_below: 0,
            block_chat_allow_frozen: 0,
            block_chat_disallow_on_players: 0,
            block_chat_notify: 0,
            frozen_hammer_icon: 0,
            frozen_hammer_scope: 0,
            frozen_hammer_size: 70,
            frozen_hammer_alpha: 90,
            frozen_keep_skin: 0,
            frozen_show_weapon: 0,
            frozen_skin_filter: 1,
            frozen_skin_intensity: 55,
            frozen_skin_color: DEFAULT_FROZEN_SKIN_COLOR,
            frozen_skin_feet: 1,
            hook_wheel: 0,
            hook_wheel_others: 0,
            hook_wheel_smooth: 1,
            hook_wheel_smoothness: 65,
            hook_wheel_effects: 1,
            hook_wheel_endless_style: 0,
            hook_wheel_size: 100,
            hook_wheel_color: DEFAULT_HOOK_WHEEL_COLOR,
            hook_wheel_warning_color: DEFAULT_HOOK_WHEEL_WARNING_COLOR,
            hook_wheel_urgent_color: DEFAULT_HOOK_WHEEL_URGENT_COLOR,
            freeze_timer: 0,
            freeze_timer_size: 12,
            freeze_timer_colorize: 1,
            freeze_timer_green_tiles: 3,
            freeze_timer_orange_tiles: 1,
            freeze_timer_safe_surface: 1,
            freeze_timer_safe_color: DEFAULT_FREEZE_TIMER_SAFE_COLOR,
            freeze_timer_warn_color: DEFAULT_FREEZE_TIMER_WARN_COLOR,
            freeze_timer_danger_color: DEFAULT_FREEZE_TIMER_DANGER_COLOR,
            profile_skin: 1,
            profile_colors: 1,
            profile_emote: 1,
            profile_name: 0,
            profile_clan: 0,
            profile_flag: 0,
            profile_overwrite_clan_with_empty: 0,
            profiles: Vec::new(),
            pet_show: 0,
            pet_skin: DEFAULT_PET_SKIN.to_owned(),
            pet_size: 60,
            pet_alpha: 90,
            freeze_kill: 0,
            freeze_kill_on_ground: 0,
            nameplate_finish_flag: 0,
            nameplate_spec_dim: 0,
            identity_hide: 0,
            identity_hide_dummy: 0,
            identity_hide_name: 1,
            identity_hide_alias: DEFAULT_IDENTITY_HIDE_ALIAS.to_owned(),
            identity_hide_skin: 1,
            identity_hide_messages: 1,
            identity_hide_extras: 1,
            auto_vote_far: 0,
            auto_vote_far_time: 10,
            auto_vote_far_tag: 1,
            auto_vote_far_text: DEFAULT_AUTO_VOTE_FAR_TEXT.to_owned(),
            nameplate_gradient: 0,
            nameplate_gradient_clan: 0,
            nameplate_gradient_mode: 0,
            nameplate_gradient_target: 2,
            nameplate_gradient_animate_speed: 35,
            nameplate_gradient_color_count: 2,
            nameplate_gradient_color1: DEFAULT_GRADIENT_COLOR1,
            nameplate_gradient_color2: DEFAULT_GRADIENT_COLOR2,
            nameplate_gradient_color3: DEFAULT_GRADIENT_COLOR3,
            nameplate_gradient_color4: DEFAULT_GRADIENT_COLOR4,
            particles_3d: 0,
            particles_3d_only_entities: 1,
            particles_3d_in_menu: 0,
            particles_3d_type: 0,
            particles_3d_density: 50,
            particles_3d_size_max: 8,
            particles_3d_speed: 18,
            particles_3d_depth: 300,
            particles_3d_alpha: 35,
            particles_3d_push_radius: 120,
            particles_3d_push_strength: 120,
            particles_3d_collide: 1,
            particles_3d_view_margin: 200,
            particles_3d_color_mode: 0,
            particles_3d_color: DEFAULT_PARTICLES_3D_COLOR,
            particles_3d_glow: 0,
            particles_3d_target: 2,
            particles_3d_cursor_physics: 1,
            laser_glow: 0,
            laser_glow_power: 50,
            laser_glow_mode: 0,
            laser_glow_color: DEFAULT_LASER_GLOW_COLOR,
            shotgun_glow: 0,
            shotgun_glow_power: 50,
            shotgun_glow_mode: 0,
            shotgun_glow_color: DEFAULT_SHOTGUN_GLOW_COLOR,
            motion_blur: 0,
            motion_blur_strength: DEFAULT_MOTION_BLUR_STRENGTH,
            color_correction: 0,
            color_preset: 0,
            color_preset_strength: 100,
            color_brightness: 0,
            color_contrast: 100,
            color_saturation: 100,
            color_vibrance: 0,
            color_temperature: 0,
            color_tint: 0,
            color_gamma: 100,
            color_adaptive: 0,
            color_adaptive_strength: 80,
            cvd_enabled: 0,
            cvd_protanomaly: 0,
            cvd_protanomaly_sev: 75,
            cvd_deuteranomaly: 0,
            cvd_deuteranomaly_sev: 75,
            cvd_tritanomaly: 0,
            cvd_tritanomaly_sev: 75,
            cvd_protanopia: 0,
            cvd_protanopia_sev: 100,
            cvd_deuteranopia: 0,
            cvd_deuteranopia_sev: 100,
            cvd_tritanopia: 0,
            cvd_tritanopia_sev: 100,
            cvd_rod_mono: 0,
            cvd_rod_mono_sev: 100,
            cvd_bcm: 0,
            cvd_bcm_sev: 100,
            cvd_verriest1: 0,
            cvd_verriest1_sev: 80,
            cvd_verriest2: 0,
            cvd_verriest2_sev: 80,
            cvd_verriest3: 0,
            cvd_verriest3_sev: 80,
            pistol_recoil: 0,
            pistol_recoil_strength: 100,
            pistol_smoke: 0,
            pistol_casings: 0,
            tee_elastic: 0,
            tee_elastic_strength: 100,
            jump_shockwave: 0,
            jump_shockwave_others: 1,
            jump_shockwave_radius: 24,
            jump_shockwave_strength: 100,
            hook_glow: 0,
            hook_glow_target: 0,
            hook_glow_color_mode: 1,
            hook_glow_color: 0x008C_FF96,
            hook_glow_rainbow_speed: 60,
            hook_glow_thickness: 3,
            hook_glow_intensity: 70,
            screen_stretch: 0,
            screen_stretch_ratio: 133,
            screen_stretch_world: 1,
            screen_stretch_hud: 0,
            screen_stretch_menus: 0,
            extented_binds: Vec::new(),
        }
    }
}

impl ExtentedConfig {
    /// Active input prediction mode, preserving legacy `re_fast_input 1` configs as `TClient` (`1`).
    pub fn active_input_pred_mode(&self) -> i32 {
        if self.input_pred_mode != 0 {
            self.input_pred_mode.clamp(0, 13)
        } else if self.fast_input != 0 {
            1
        } else {
            0
        }
    }

    /// Whether input prediction also applies to other players.
    pub fn input_others_enabled(&self) -> i32 {
        i32::from(self.fast_input_others != 0)
    }

    /// Loads `settings_extented.cfg` from storage, returning defaults if absent.
    pub fn load(storage: &Storage) -> Self {
        let mut cfg = Self::default();
        if let Some(contents) = storage.read_file_str(EXTENTED_CONFIG_FILE, TYPE_ALL) {
            let text = String::from_utf8_lossy(&contents);
            cfg.parse_str(&text);
        }
        cfg
    }

    /// Saves the configuration to `settings_extented.cfg` in save storage.
    pub fn save(&self, storage: &Storage) -> bool {
        let Some((mut file, _)) = storage.open_file(EXTENTED_CONFIG_FILE, IOFLAG_WRITE, TYPE_SAVE)
        else {
            return false;
        };
        let body = self.to_cfg_string();
        file.write_all(body.as_bytes()).is_ok()
    }

    /// Saves or replaces a `re_*` bind entry stored inside `settings_extented.cfg`.
    pub fn set_extented_bind(&mut self, key_name: &str, command: &str) {
        let key = key_name.trim();
        if key.is_empty() || command.is_empty() {
            return;
        }
        if let Some(entry) = self.extented_binds.iter_mut().find(|(k, _)| k == key) {
            entry.1 = command.to_owned();
        } else {
            self.extented_binds.push((key.to_owned(), command.to_owned()));
        }
    }

    pub fn parse_str(&mut self, text: &str) {
        for raw_line in text.lines() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, rest)) = split_key_value(line) else {
                continue;
            };
            if key == "bind"
                && let Some((bind_key, bind_cmd)) = parse_bind_entry(rest)
            {
                self.set_extented_bind(&bind_key, &bind_cmd);
                continue;
            }
            if key == "bindwheel"
                && let Some(entry) = parse_bindwheel_entry(rest)
                && self.bindwheel_binds.len() < MAX_BINDWHEEL_BINDS
            {
                self.bindwheel_binds.push(entry);
                continue;
            }
            if key == "add_profile"
                && let Some(entry) = parse_profile_entry(rest, parse_quoted_token)
                && self.profiles.len() < MAX_PROFILES
            {
                self.profiles.push(entry);
                continue;
            }
            let _ = self.apply_key_value(key, rest);
        }
    }

    /// Sets an extended setting by `re_*` name (or legacy `ext_*` alias) and
    /// clamps it to its valid domain.
    pub fn apply_key_value(&mut self, key: &str, raw_value: &str) -> Result<(), String> {
        let canonical = EXTENTED_COMMANDS
            .iter()
            .find(|c| c.name == key || c.legacy_name == key)
            .map(|c| c.name)
            .ok_or_else(|| format!("unknown extended setting '{key}'"))?;

        if canonical == "re_custom_font" {
            let parsed = unquote(raw_value);
            if parsed.is_empty() {
                return Err("font name cannot be empty".to_owned());
            }
            self.custom_font = parsed;
            return Ok(());
        }

        if canonical == "re_info_panel_order" {
            let parsed = unquote(raw_value);
            self.info_panel_order = normalize_info_panel_order(&parsed);
            return Ok(());
        }

        if let Some(target) = self.translate_text_field_mut(canonical) {
            let parsed = unquote(raw_value);
            if canonical == "re_chat_translate_target" && parsed.is_empty() {
                *target = DEFAULT_TRANSLATE_TARGET.to_owned();
            } else {
                *target = parsed;
            }
            return Ok(());
        }

        if let Some((target, has_alpha)) = self.color_field_mut(canonical) {
            *target = parse_color_u32(raw_value, canonical, has_alpha)?;
            return Ok(());
        }

        let val = raw_value
            .trim()
            .parse::<i32>()
            .map_err(|_| format!("expected integer value for '{canonical}'"))?;

        match canonical {
            "re_font_size" => self.font_size = val.clamp(70, 150),
            "re_hammer_mode" => self.hammer_mode = val.clamp(0, 2),
            "re_emote_wheel_anim_ms" => self.emote_wheel_anim_ms = val.clamp(0, 1000),
            "re_emote_wheel_anim_mode" => self.emote_wheel_anim_mode = val.clamp(0, 1),
            "re_emote_wheel_hover_scale" => self.emote_wheel_hover_scale = i32::from(val != 0),
            "re_emote_wheel_hover_anim_ms" => self.emote_wheel_hover_anim_ms = val.clamp(0, 1000),
            "re_nameplate_ping_circle" => self.nameplate_ping_circle = i32::from(val != 0),
            "re_nameplate_ping_position" => self.nameplate_ping_position = val.clamp(0, 1),
            "re_nameplate_ping_style" => self.nameplate_ping_style = val.clamp(0, 2),
            "re_nameplate_ping_hide_ms" => self.nameplate_ping_hide_ms = i32::from(val != 0),
            "re_nameplate_country" => self.nameplate_country = i32::from(val != 0),
            "re_white_feet" => self.white_feet = i32::from(val != 0),
            "re_fast_input" => {
                self.fast_input = i32::from(val != 0);
                if self.fast_input == 0 {
                    self.input_pred_mode = 0;
                } else if self.input_pred_mode == 0 {
                    self.input_pred_mode = 1;
                }
            }
            "re_fast_input_amount" => self.fast_input_amount = val.clamp(1, 100),
            "re_fast_input_others" => self.fast_input_others = i32::from(val != 0),
            "re_fast_input_repredict_hook" => self.fast_input_repredict_hook = i32::from(val != 0),
            "re_input_pred_mode" => {
                self.input_pred_mode = val.clamp(0, 13);
                self.fast_input = i32::from(self.input_pred_mode != 0);
            }
            "re_input_pred_amount_ticks" => self.input_pred_amount_ticks = val.clamp(0, 1000),
            "re_input_f_amount" => self.input_f_amount = val.clamp(0, 5000),
            "re_input_best_smoothing" => self.input_best_smoothing = val.clamp(0, 100),
            "re_input_latency_comp" => self.input_latency_comp = val.clamp(0, 50),
            "re_input_pred_interp" => self.input_pred_interp = val.clamp(0, 6),
            "re_input_pred_interp_curve" => self.input_pred_interp_curve = val.clamp(1, 3),
            "re_input_adaptive_jitter" => self.input_adaptive_jitter = val.clamp(0, 4),
            "re_input_boundary_filter" => self.input_boundary_filter = val.clamp(0, 4),
            "re_input_split_hook" => self.input_split_hook = i32::from(val != 0),
            "re_input_hook_amount_ms" => self.input_hook_amount_ms = val.clamp(1, 100),
            "re_input_hook_amount_ticks" => self.input_hook_amount_ticks = val.clamp(0, 3000),
            "re_input_snow_hook_link" => self.input_snow_hook_link = i32::from(val != 0),
            "re_input_others_separate" => self.input_others_separate = i32::from(val != 0),
            "re_input_others_amount_ms" => self.input_others_amount_ms = val.clamp(1, 100),
            "re_input_others_amount_ticks" => self.input_others_amount_ticks = val.clamp(0, 1000),
            "re_input_others_only_frozen" => self.input_others_only_frozen = i32::from(val != 0),
            "re_input_others_immediate" => self.input_others_immediate = val.clamp(0, 2),
            "re_always_repredict" => self.always_repredict = i32::from(val != 0),
            "re_input_debounce" => self.input_debounce = i32::from(val != 0),
            "re_snap_tap" => self.snap_tap = i32::from(val != 0),
            "re_snap_tap_delay_ms" => self.snap_tap_delay_ms = val.clamp(0, 200),
            "re_micro_tap" => self.micro_tap = i32::from(val != 0),
            "re_micro_tap_condition" => self.micro_tap_condition = val.clamp(0, 2),
            "re_micro_tap_ticks" => self.micro_tap_ticks = val.clamp(1, 5),
            "re_auto_margin" => self.auto_margin = i32::from(val != 0),
            "re_fast_map_download" => self.fast_map_download = i32::from(val != 0),
            "re_fast_map_download_window" => self.fast_map_download_window = val.clamp(10, 500),
            "re_predict_ddnet_teleport" => self.predict_ddnet_teleport = i32::from(val != 0),
            "re_predict_tele_to_death" => self.predict_tele_to_death = i32::from(val != 0),
            "re_predict_death_tiles" => self.predict_death_tiles = i32::from(val != 0),
            "re_predict_others_effects" => self.predict_others_effects = i32::from(val != 0),
            "re_predict_grenade_gores_tele" => {
                self.predict_grenade_gores_tele = i32::from(val != 0);
            }
            "re_predict_vanilla_hammer_fix" => {
                self.predict_vanilla_hammer_fix = i32::from(val != 0);
            }
            "re_gores_mode" => self.gores_mode = i32::from(val != 0),
            "re_gores_return_delay_ms" => self.gores_return_delay_ms = val.clamp(0, 500),
            "re_gores_buffer" => self.gores_buffer = i32::from(val != 0),
            "re_gores_hud_hammer" => self.gores_hud_hammer = i32::from(val != 0),
            "re_gores_notify_hammer" => self.gores_notify_hammer = i32::from(val != 0),
            "re_gores_notify_hammer_ms" => self.gores_notify_hammer_ms = val.clamp(50, 2000),
            "re_hud_weapon_anim" => self.hud_weapon_anim = val.clamp(0, 2),
            "re_remove_anti" => self.remove_anti = i32::from(val != 0),
            "re_remove_anti_ticks" => self.remove_anti_ticks = val.clamp(0, 20),
            "re_remove_anti_delay_ticks" => self.remove_anti_delay_ticks = val.clamp(5, 150),
            "re_unpred_others_in_freeze" => self.unpred_others_in_freeze = i32::from(val != 0),
            "re_pred_margin_in_freeze" => self.pred_margin_in_freeze = i32::from(val != 0),
            "re_pred_margin_in_freeze_amount" => {
                self.pred_margin_in_freeze_amount = val.clamp(0, 2000);
            }
            "re_antiping_improved" => self.antiping_improved = i32::from(val != 0),
            "re_antiping_stable_direction" => self.antiping_stable_direction = i32::from(val != 0),
            "re_antiping_negative_buffer" => self.antiping_negative_buffer = i32::from(val != 0),
            "re_antiping_uncertainty_scale" => {
                self.antiping_uncertainty_scale = val.clamp(25, 400);
            }
            "re_hide_join_motd" => self.hide_join_motd = i32::from(val != 0),
            "re_scoreboard_always_cursor" => {
                self.scoreboard_always_cursor = i32::from(val != 0);
            }
            "re_auto_select_hammer" => self.auto_select_hammer = i32::from(val != 0),
            "re_chat_strip_server_prefix" => {
                self.chat_strip_server_prefix = i32::from(val != 0);
            }
            "re_chat_strip_echo_dash" => {
                self.chat_strip_echo_dash = i32::from(val != 0);
            }
            "re_chat_hide_ids" => {
                self.chat_hide_ids = i32::from(val != 0);
            }
            "re_chat_bubble_gap" => {
                self.chat_bubble_gap = val.clamp(0, 6);
            }
            "re_chat_bubble_rounding" => {
                self.chat_bubble_rounding = val.clamp(0, 100);
            }
            "re_chat_bubble_custom_opacity" => {
                self.chat_bubble_custom_opacity = i32::from(val != 0);
            }
            "re_chat_bubble_opacity" => {
                self.chat_bubble_opacity = val.clamp(0, 100);
            }
            "re_chat_accent_stripe" => {
                self.chat_accent_stripe = i32::from(val != 0);
            }
            "re_chat_actions" => {
                self.chat_actions = i32::from(val != 0);
            }
            "re_chat_text_select" => {
                self.chat_text_select = i32::from(val != 0);
            }
            "re_chat_multi_select" => {
                self.chat_multi_select = i32::from(val != 0);
            }
            "re_chat_player_picker" => {
                self.chat_player_picker = i32::from(val != 0);
            }
            "re_chat_command_hints" => {
                self.chat_command_hints = i32::from(val != 0);
            }
            "re_chat_fix_layout" => {
                self.chat_fix_layout = i32::from(val != 0);
            }
            "re_chat_show_layout" => {
                self.chat_show_layout = i32::from(val != 0);
            }
            "re_chat_save_draft" => {
                self.chat_save_draft = i32::from(val != 0);
            }
            "re_chat_draft_share_modes" => {
                self.chat_draft_share_modes = i32::from(val != 0);
            }
            "re_chat_draft_reset_secs" => {
                self.chat_draft_reset_secs = val.clamp(0, 3600);
            }
            "re_chat_draft_saved_notify" => {
                self.chat_draft_saved_notify = i32::from(val != 0);
            }
            "re_chat_draft_reset_notify" => {
                self.chat_draft_reset_notify = i32::from(val != 0);
            }
            "re_chat_scroll" => {
                self.chat_scroll = i32::from(val != 0);
            }
            "re_chat_scrollbar_side" => {
                self.chat_scrollbar_side = val.clamp(0, 1);
            }
            "re_chat_anim_open" => {
                self.chat_anim_open = i32::from(val != 0);
            }
            "re_chat_anim_messages" => {
                self.chat_anim_messages = i32::from(val != 0);
            }
            "re_chat_anim_typing" => {
                self.chat_anim_typing = i32::from(val != 0);
            }
            "re_chat_anim_cursor" => {
                self.chat_anim_cursor = i32::from(val != 0);
            }
            "re_chat_translate_provider" => {
                self.chat_translate_provider = val.clamp(0, 1);
            }
            "re_chat_translate_instant" => {
                self.chat_translate_instant = i32::from(val != 0);
            }
            "re_jump_height" => self.jump_height = i32::from(val != 0),
            "re_jump_height_size" => self.jump_height_size = val.clamp(0, 20),
            "re_jump_height_alpha" => self.jump_height_alpha = val.clamp(0, 100),
            "re_jump_height_ceiling_stop" => {
                self.jump_height_ceiling_stop = i32::from(val != 0);
            }
            "re_jump_height_hide_no_jump" => {
                self.jump_height_hide_no_jump = i32::from(val != 0);
            }
            "re_info_panel" => self.info_panel = i32::from(val != 0),
            "re_info_panel_anchor" => self.info_panel_anchor = val.clamp(0, 2),
            "re_info_panel_offset_y" => self.info_panel_offset_y = val.clamp(-150, 150),
            "re_info_panel_width" => self.info_panel_width = val.clamp(55, 140),
            "re_info_panel_fit_width" => self.info_panel_fit_width = val.clamp(0, 2),
            "re_info_panel_font_size" => self.info_panel_font_size = val.clamp(45, 100),
            "re_info_panel_rounding" => self.info_panel_rounding = val.clamp(0, 10),
            "re_info_panel_bg_alpha" => self.info_panel_bg_alpha = val.clamp(0, 100),
            "re_info_panel_text_alpha" => self.info_panel_text_alpha = val.clamp(0, 100),
            "re_info_panel_accent" => self.info_panel_accent = i32::from(val != 0),
            "re_info_panel_labels" => self.info_panel_labels = val.clamp(0, 2),
            "re_info_panel_icons" => self.info_panel_icons = i32::from(val != 0),
            "re_info_panel_icons_position" => self.info_panel_icons_position = val.clamp(0, 1),
            "re_info_panel_dividers" => self.info_panel_dividers = i32::from(val != 0),
            "re_info_panel_compact" => self.info_panel_compact = val.clamp(0, 1),
            "re_info_panel_dynamic_colors" => {
                self.info_panel_dynamic_colors = i32::from(val != 0);
            }
            "re_info_panel_12h" => self.info_panel_12h = i32::from(val != 0),
            "re_info_panel_seconds" => self.info_panel_seconds = i32::from(val != 0),
            "re_info_panel_timezone" => self.info_panel_timezone = i32::from(val != 0),
            "re_info_panel_timezone_format" => {
                self.info_panel_timezone_format = val.clamp(0, 1);
            }
            "re_info_panel_ping_ms" => self.info_panel_ping_ms = i32::from(val != 0),
            "re_info_panel_pred_ms" => self.info_panel_pred_ms = i32::from(val != 0),
            "re_info_panel_fps_cur" => self.info_panel_fps_cur = i32::from(val != 0),
            "re_info_panel_fps_avg" => self.info_panel_fps_avg = i32::from(val != 0),
            "re_info_panel_fps_max" => self.info_panel_fps_max = i32::from(val != 0),
            "re_info_panel_show_local_time" => {
                self.info_panel_show_local_time = i32::from(val != 0);
            }
            "re_info_panel_show_race_time" => {
                self.info_panel_show_race_time = i32::from(val != 0);
            }
            "re_info_panel_show_fps" => self.info_panel_show_fps = i32::from(val != 0),
            "re_info_panel_show_ping" => self.info_panel_show_ping = i32::from(val != 0),
            "re_info_panel_show_prediction" => {
                self.info_panel_show_prediction = i32::from(val != 0);
            }
            "re_info_panel_show_position" => {
                self.info_panel_show_position = i32::from(val != 0);
            }
            "re_info_panel_show_velocity" => {
                self.info_panel_show_velocity = i32::from(val != 0);
            }
            "re_info_panel_show_angle" => self.info_panel_show_angle = i32::from(val != 0),
            "re_info_panel_show_zoom" => self.info_panel_show_zoom = i32::from(val != 0),
            "re_frozen_tees" => self.frozen_tees = i32::from(val != 0),
            "re_frozen_tees_layout" => self.frozen_tees_layout = val.clamp(0, 2),
            "re_frozen_tees_skins" => self.frozen_tees_skins = i32::from(val != 0),
            "re_frozen_tees_team_only" => self.frozen_tees_team_only = i32::from(val != 0),
            "re_frozen_tees_text" => self.frozen_tees_text = val.clamp(0, 2),
            "re_frozen_tees_size" => self.frozen_tees_size = val.clamp(8, 27),
            "re_frozen_tees_max_rows" => self.frozen_tees_max_rows = val.clamp(1, 6),
            "re_outline" => self.outline = i32::from(val != 0),
            "re_outline_entities" => self.outline_entities = i32::from(val != 0),
            "re_outline_solid" => self.outline_solid = i32::from(val != 0),
            "re_outline_width_solid" => self.outline_width_solid = val.clamp(1, 16),
            "re_outline_freeze" => self.outline_freeze = i32::from(val != 0),
            "re_outline_width_freeze" => self.outline_width_freeze = val.clamp(1, 16),
            "re_outline_unfreeze" => self.outline_unfreeze = i32::from(val != 0),
            "re_outline_width_unfreeze" => self.outline_width_unfreeze = val.clamp(1, 16),
            "re_outline_kill" => self.outline_kill = i32::from(val != 0),
            "re_outline_width_kill" => self.outline_width_kill = val.clamp(1, 16),
            "re_outline_tele" => self.outline_tele = i32::from(val != 0),
            "re_outline_width_tele" => self.outline_width_tele = val.clamp(1, 16),
            "re_rgb_tees" => self.rgb_tees = i32::from(val != 0),
            "re_rgb_weapons" => self.rgb_weapons = i32::from(val != 0),
            "re_rgb_hook" => self.rgb_hook = i32::from(val != 0),
            "re_rgb_others" => self.rgb_others = i32::from(val != 0),
            "re_rgb_mode" => self.rgb_mode = val.clamp(0, 3),
            "re_rgb_speed" => self.rgb_speed = val.clamp(0, 1000),
            "re_tee_tail" => self.tee_tail = i32::from(val != 0),
            "re_tee_tail_others" => self.tee_tail_others = i32::from(val != 0),
            "re_tee_tail_fade" => self.tee_tail_fade = i32::from(val != 0),
            "re_tee_tail_taper" => self.tee_tail_taper = i32::from(val != 0),
            "re_tee_tail_color_mode" => self.tee_tail_color_mode = val.clamp(0, 3),
            "re_tee_tail_style" => self.tee_tail_style = val.clamp(0, 6),
            "re_tee_tail_sparkle_density" => self.tee_tail_sparkle_density = val.clamp(1, 8),
            "re_tee_tail_sparkle_size" => self.tee_tail_sparkle_size = val.clamp(50, 250),
            "re_tee_tail_sparkle_spread" => self.tee_tail_sparkle_spread = val.clamp(20, 250),
            "re_tee_tail_sparkle_speed" => self.tee_tail_sparkle_speed = val.clamp(0, 300),
            "re_tee_tail_helix_count" => self.tee_tail_helix_count = val.clamp(2, 4),
            "re_tee_tail_width" => self.tee_tail_width = val.clamp(0, 20),
            "re_tee_tail_length" => self.tee_tail_length = val.clamp(5, 200),
            "re_tee_tail_alpha" => self.tee_tail_alpha = val.clamp(1, 100),
            "re_bg_draw_width" => self.bg_draw_width = val.clamp(1, 50),
            "re_bg_draw_fade_time" => self.bg_draw_fade_time = val.clamp(0, 600),
            "re_bg_draw_max_items" => self.bg_draw_max_items = val.clamp(0, 2048),
            "re_player_indicator" => self.player_indicator = i32::from(val != 0),
            "re_player_indicator_freeze_only" => {
                self.player_indicator_freeze_only = i32::from(val != 0);
            }
            "re_player_indicator_team_only" => {
                self.player_indicator_team_only = i32::from(val != 0);
            }
            "re_player_indicator_hide_visible" => {
                self.player_indicator_hide_visible = i32::from(val != 0);
            }
            "re_player_indicator_tees" => self.player_indicator_tees = i32::from(val != 0),
            "re_player_indicator_radius" => self.player_indicator_radius = val.clamp(1, 16),
            "re_player_indicator_opacity" => self.player_indicator_opacity = val.clamp(0, 100),
            "re_player_indicator_var_dist" => {
                self.player_indicator_var_dist = i32::from(val != 0);
            }
            "re_player_indicator_offset" => self.player_indicator_offset = val.clamp(16, 200),
            "re_player_indicator_offset_max" => {
                self.player_indicator_offset_max = val.clamp(16, 200);
            }
            "re_player_indicator_max_dist" => {
                self.player_indicator_max_dist = val.clamp(500, 7000);
            }
            "re_player_indicator_smooth" => self.player_indicator_smooth = i32::from(val != 0),
            "re_player_indicator_trail" => self.player_indicator_trail = i32::from(val != 0),
            "re_player_indicator_events" => self.player_indicator_events = i32::from(val != 0),
            "re_hammer_hit" => self.hammer_hit = i32::from(val != 0),
            "re_hammer_hit_style" => self.hammer_hit_style = val.clamp(0, 5),
            "re_hammer_hit_color_mode" => self.hammer_hit_color_mode = val.clamp(0, 2),
            "re_hammer_hit_size" => self.hammer_hit_size = val.clamp(50, 200),
            "re_detailed_votes_counts" => self.detailed_votes_counts = i32::from(val != 0),
            "re_detailed_votes_bar" => self.detailed_votes_bar = i32::from(val != 0),
            "re_notify_center" => self.notify_center = i32::from(val != 0),
            "re_notify_finish" => self.notify_finish = i32::from(val != 0),
            "re_notify_kill" => self.notify_kill = i32::from(val != 0),
            "re_notify_friend_join" => self.notify_friend_join = i32::from(val != 0),
            "re_notify_friend_leave" => self.notify_friend_leave = i32::from(val != 0),
            "re_notify_friend_death" => self.notify_friend_death = i32::from(val != 0),
            "re_notify_pause_move" => self.notify_pause_move = i32::from(val != 0),
            "re_notify_pause_pushed" => self.notify_pause_pushed = i32::from(val != 0),
            "re_notify_pause_delay_ms" => self.notify_pause_delay_ms = val.clamp(0, 2000),
            "re_notify_icons" => self.notify_icons = i32::from(val != 0),
            "re_notify_anim" => self.notify_anim = val.clamp(0, 3),
            "re_notify_accent" => self.notify_accent = i32::from(val != 0),
            "re_notify_accent_side" => self.notify_accent_side = val.clamp(0, 1),
            "re_notify_progress" => self.notify_progress = i32::from(val != 0),
            "re_notify_progress_pos" => self.notify_progress_pos = val.clamp(0, 1),
            "re_notify_duration_ms" => self.notify_duration_ms = val.clamp(1500, 10000),
            "re_notify_max_visible" => self.notify_max_visible = val.clamp(1, 8),
            "re_notify_width" => self.notify_width = val.clamp(80, 180),
            "re_notify_font_size" => self.notify_font_size = val.clamp(45, 100),
            "re_notify_rounding" => self.notify_rounding = val.clamp(0, 12),
            "re_notify_offset_y" => self.notify_offset_y = val.clamp(-20, 120),
            "re_notify_gap" => self.notify_gap = val.clamp(0, 10),
            "re_notify_bg_alpha" => self.notify_bg_alpha = val.clamp(0, 100),
            "re_notify_text_alpha" => self.notify_text_alpha = val.clamp(0, 100),
            "re_hud_last_notify" => self.hud_last_notify = i32::from(val != 0),
            "re_hud_last_notify_others" => self.hud_last_notify_others = i32::from(val != 0),
            "re_hud_last_notify_team_only" => self.hud_last_notify_team_only = i32::from(val != 0),
            "re_hud_last_notify_ignore_dummy" => {
                self.hud_last_notify_ignore_dummy = i32::from(val != 0);
            }
            "re_hud_last_notify_size" => self.hud_last_notify_size = val.clamp(5, 24),
            "re_hud_last_notify_bg_alpha" => self.hud_last_notify_bg_alpha = val.clamp(0, 100),
            "re_hud_last_notify_offset_x" => self.hud_last_notify_offset_x = val.clamp(-250, 250),
            "re_hud_last_notify_offset_y" => self.hud_last_notify_offset_y = val.clamp(-50, 250),
            "re_notify_last_alive" => self.notify_last_alive = i32::from(val != 0),
            "re_notify_last_alive_others" => {
                self.notify_last_alive_others = i32::from(val != 0);
            }
            "re_notify_last_alive_team_only" => {
                self.notify_last_alive_team_only = i32::from(val != 0);
            }
            "re_notify_last_alive_ignore_dummy" => {
                self.notify_last_alive_ignore_dummy = i32::from(val != 0);
            }
            "re_floating_chat" => self.floating_chat = i32::from(val != 0),
            "re_floating_chat_self" => self.floating_chat_self = i32::from(val != 0),
            "re_floating_chat_replace_emote" => {
                self.floating_chat_replace_emote = i32::from(val != 0);
            }
            "re_floating_chat_status_dots_only" => {
                self.floating_chat_status_dots_only = i32::from(val != 0);
            }
            "re_floating_chat_duration" => self.floating_chat_duration = val.clamp(1, 30),
            "re_floating_chat_max_count" => self.floating_chat_max_count = val.clamp(1, 6),
            "re_floating_chat_anim" => self.floating_chat_anim = val.clamp(0, 3),
            "re_floating_chat_width" => self.floating_chat_width = val.clamp(120, 500),
            "re_floating_chat_font_size" => self.floating_chat_font_size = val.clamp(12, 40),
            "re_floating_chat_padding" => self.floating_chat_padding = val.clamp(2, 16),
            "re_floating_chat_rounding" => self.floating_chat_rounding = val.clamp(0, 10),
            "re_floating_chat_gap" => self.floating_chat_gap = val.clamp(0, 16),
            "re_floating_chat_offset_y" => self.floating_chat_offset_y = val.clamp(0, 60),
            "re_floating_chat_bg_alpha" => self.floating_chat_bg_alpha = val.clamp(0, 100),
            "re_floating_chat_text_alpha" => self.floating_chat_text_alpha = val.clamp(10, 100),
            "re_floating_chat_self_alpha" => self.floating_chat_self_alpha = val.clamp(15, 95),
            "re_nameplate_menu_icon" => self.nameplate_menu_icon = i32::from(val != 0),
            "re_hide_menu_status" => self.hide_menu_status = i32::from(val != 0),
            "re_hide_chat_status" => self.hide_chat_status = i32::from(val != 0),
            "re_hide_chat_status_commands_only" => {
                self.hide_chat_status_commands_only = i32::from(val != 0);
            }
            "re_menu_tee_cursor" => self.menu_tee_cursor = i32::from(val != 0),
            "re_menu_anim_hover" => self.menu_anim_hover = i32::from(val != 0),
            "re_menu_anim_settings" => self.menu_anim_settings = i32::from(val != 0),
            "re_menu_anim_other" => self.menu_anim_other = i32::from(val != 0),
            "re_menu_ui_sounds" => self.menu_ui_sounds = i32::from(val != 0),
            "re_menu_ui_sound_hover" => self.menu_ui_sound_hover = val.clamp(0, UI_SOUND_MAX_INDEX),
            "re_menu_ui_sound_button" => self.menu_ui_sound_button = val.clamp(0, UI_SOUND_MAX_INDEX),
            "re_menu_ui_sound_checkbox" => self.menu_ui_sound_checkbox = val.clamp(0, UI_SOUND_MAX_INDEX),
            "re_menu_ui_sound_slider" => self.menu_ui_sound_slider = val.clamp(0, UI_SOUND_MAX_INDEX),
            "re_menu_ui_sound_open" => self.menu_ui_sound_open = val.clamp(0, UI_SOUND_MAX_INDEX),
            "re_menu_ui_sound_close" => self.menu_ui_sound_close = val.clamp(0, UI_SOUND_MAX_INDEX),
            "re_menu_ui_sound_focus" => self.menu_ui_sound_focus = val.clamp(0, UI_SOUND_MAX_INDEX),
            "re_menu_ui_sound_tab" => self.menu_ui_sound_tab = val.clamp(0, UI_SOUND_MAX_INDEX),
            "re_unpause_on_move" => self.unpause_on_move = i32::from(val != 0),
            "re_unpause_on_move_only_frozen" => {
                self.unpause_on_move_only_frozen = i32::from(val != 0);
            }
            "re_close_chat_on_move" => self.close_chat_on_move = i32::from(val != 0),
            "re_close_chat_on_move_only_frozen" => {
                self.close_chat_on_move_only_frozen = i32::from(val != 0);
            }
            "re_close_menu_on_move" => self.close_menu_on_move = i32::from(val != 0),
            "re_close_menu_on_move_only_frozen" => {
                self.close_menu_on_move_only_frozen = i32::from(val != 0);
            }
            "re_camera_drift" => self.camera_drift = i32::from(val != 0),
            "re_camera_drift_amount" => self.camera_drift_amount = val.clamp(0, 200),
            "re_camera_drift_smoothness" => self.camera_drift_smoothness = val.clamp(0, 100),
            "re_camera_drift_reverse" => self.camera_drift_reverse = i32::from(val != 0),
            "re_dynamic_fov" => self.dynamic_fov = i32::from(val != 0),
            "re_dynamic_fov_amount" => self.dynamic_fov_amount = val.clamp(0, 200),
            "re_dynamic_fov_smoothness" => self.dynamic_fov_smoothness = val.clamp(0, 100),
            "re_cinematic_camera" => self.cinematic_camera = i32::from(val != 0),
            "re_cinematic_camera_smoothness" => {
                self.cinematic_camera_smoothness = val.clamp(0, 100);
            }
            "re_smooth_spec_transition" => {
                self.smooth_spec_transition = i32::from(val != 0);
            }
            "re_smooth_spec_transition_smoothness" => {
                self.smooth_spec_transition_smoothness = val.clamp(10, 100);
            }
            "re_smooth_death_transition" => {
                self.smooth_death_transition = i32::from(val != 0);
            }
            "re_smooth_death_transition_smoothness" => {
                self.smooth_death_transition_smoothness = val.clamp(10, 100);
            }
            "re_smooth_dummy_transition" => {
                self.smooth_dummy_transition = i32::from(val != 0);
            }
            "re_smooth_dummy_transition_smoothness" => {
                self.smooth_dummy_transition_smoothness = val.clamp(10, 100);
            }
            "re_smooth_zoom" => self.smooth_zoom = i32::from(val != 0),
            "re_smooth_zoom_smoothness" => {
                self.smooth_zoom_smoothness = val.clamp(0, 100);
            }
            "re_zoom_instant_reverse" => self.zoom_instant_reverse = i32::from(val != 0),
            "re_keep_failed_vote_reason" => {
                self.keep_failed_vote_reason = i32::from(val != 0);
            }
            "re_vote_queue" => self.vote_queue = i32::from(val != 0),
            "re_desktop_notify" => self.desktop_notify = i32::from(val != 0),
            "re_desktop_notify_mention" => self.desktop_notify_mention = i32::from(val != 0),
            "re_desktop_notify_vote" => self.desktop_notify_vote = i32::from(val != 0),
            "re_desktop_notify_alert" => self.desktop_notify_alert = i32::from(val != 0),
            "re_desktop_notify_hooked" => self.desktop_notify_hooked = i32::from(val != 0),
            "re_desktop_notify_moved" => self.desktop_notify_moved = i32::from(val != 0),
            "re_desktop_notify_finish" => self.desktop_notify_finish = i32::from(val != 0),
            "re_desktop_notify_friend_join" => {
                self.desktop_notify_friend_join = i32::from(val != 0);
            }
            "re_desktop_notify_freeze_alone" => {
                self.desktop_notify_freeze_alone = i32::from(val != 0);
            }
            "re_auto_reply_tabbed" => self.auto_reply_tabbed = i32::from(val != 0),
            "re_auto_reply_muted" => self.auto_reply_muted = i32::from(val != 0),
            "re_mention_bubbles" => self.mention_bubbles = i32::from(val != 0),
            "re_mention_bubbles_size" => self.mention_bubbles_size = val.clamp(6, 30),
            "re_mention_bubbles_x" => self.mention_bubbles_x = val.clamp(0, 100),
            "re_mention_bubbles_y" => self.mention_bubbles_y = val.clamp(0, 100),
            "re_mention_bubbles_duration" => self.mention_bubbles_duration = val.clamp(1, 15),
            "re_mention_bubbles_hide_in_floating_chat" => {
                self.mention_bubbles_hide_in_floating_chat = i32::from(val != 0);
            }
            "re_scoreboard_show_muted" => self.scoreboard_show_muted = i32::from(val != 0),
            "re_chat_log_muted" => self.chat_log_muted = i32::from(val != 0),
            "re_chat_filter" => self.chat_filter = i32::from(val != 0),
            "re_chat_filter_char" => self.chat_filter_char = val.clamp(0, 1),
            "re_chat_filter_whole_words" => {
                self.chat_filter_whole_words = i32::from(val != 0);
            }
            "re_chat_filter_console" => self.chat_filter_console = i32::from(val != 0),
            "re_chat_filter_server" => self.chat_filter_server = i32::from(val != 0),
            "re_chat_filter_names" => self.chat_filter_names = i32::from(val != 0),
            "re_bindwheel_mode" => self.bindwheel_mode = val.clamp(0, 1),
            "re_bindwheel_reset_mouse" => self.bindwheel_reset_mouse = i32::from(val != 0),
            "re_bindwheel_anim_mode" => self.bindwheel_anim_mode = val.clamp(0, 3),
            "re_bindwheel_anim_ms" => self.bindwheel_anim_ms = val.clamp(0, 1000),
            "re_bindwheel_hover_scale" => self.bindwheel_hover_scale = i32::from(val != 0),
            "re_bindwheel_hover_anim_ms" => self.bindwheel_hover_anim_ms = val.clamp(0, 1000),
            "re_bindwheel_smooth_highlight" => {
                self.bindwheel_smooth_highlight = i32::from(val != 0);
            }
            "re_bindwheel_outer_radius" => self.bindwheel_outer_radius = val.clamp(130, 280),
            "re_bindwheel_inner_radius" => self.bindwheel_inner_radius = val.clamp(35, 140),
            "re_bindwheel_sector_gap" => self.bindwheel_sector_gap = val.clamp(0, 12),
            "re_bindwheel_dividers" => self.bindwheel_dividers = i32::from(val != 0),
            "re_bindwheel_show_command" => self.bindwheel_show_command = i32::from(val != 0),
            "re_bindwheel_font_size" => self.bindwheel_font_size = val.clamp(8, 24),
            "re_bindwheel_bg_alpha" => self.bindwheel_bg_alpha = val.clamp(0, 100),
            "re_bindwheel_accent_alpha" => self.bindwheel_accent_alpha = val.clamp(0, 100),
            "re_bindwheel_border_alpha" => self.bindwheel_border_alpha = val.clamp(0, 100),
            "re_bindwheel_color_preset" => self.bindwheel_color_preset = val.clamp(0, 5),
            "re_bindwheel_color_fx" => self.bindwheel_color_fx = val.clamp(0, 3),
            "re_bindwheel_color_fx_speed" => self.bindwheel_color_fx_speed = val.clamp(10, 300),
            "re_block_pause_in_air" => self.block_pause_in_air = i32::from(val != 0),
            "re_block_pause_allow_wall_hook" => {
                self.block_pause_allow_wall_hook = i32::from(val != 0);
            }
            "re_block_pause_allow_solid_below" => {
                self.block_pause_allow_solid_below = i32::from(val != 0);
            }
            "re_block_pause_allow_frozen" => {
                self.block_pause_allow_frozen = i32::from(val != 0);
            }
            "re_block_pause_disallow_on_players" => {
                self.block_pause_disallow_on_players = i32::from(val != 0);
            }
            "re_block_pause_notify" => self.block_pause_notify = i32::from(val != 0),
            "re_block_chat_in_air" => self.block_chat_in_air = i32::from(val != 0),
            "re_block_chat_allow_wall_hook" => {
                self.block_chat_allow_wall_hook = i32::from(val != 0);
            }
            "re_block_chat_allow_solid_below" => {
                self.block_chat_allow_solid_below = i32::from(val != 0);
            }
            "re_block_chat_allow_frozen" => {
                self.block_chat_allow_frozen = i32::from(val != 0);
            }
            "re_block_chat_disallow_on_players" => {
                self.block_chat_disallow_on_players = i32::from(val != 0);
            }
            "re_block_chat_notify" => self.block_chat_notify = i32::from(val != 0),
            "re_frozen_hammer_icon" => self.frozen_hammer_icon = i32::from(val != 0),
            "re_frozen_hammer_scope" => self.frozen_hammer_scope = val.clamp(0, 2),
            "re_frozen_hammer_size" => self.frozen_hammer_size = val.clamp(40, 150),
            "re_frozen_hammer_alpha" => self.frozen_hammer_alpha = val.clamp(20, 100),
            "re_frozen_keep_skin" => self.frozen_keep_skin = i32::from(val != 0),
            "re_frozen_show_weapon" => self.frozen_show_weapon = i32::from(val != 0),
            "re_frozen_skin_filter" => self.frozen_skin_filter = val.clamp(0, 4),
            "re_frozen_skin_intensity" => self.frozen_skin_intensity = val.clamp(0, 100),
            "re_frozen_skin_feet" => self.frozen_skin_feet = i32::from(val != 0),
            "re_hook_wheel" => self.hook_wheel = i32::from(val != 0),
            "re_hook_wheel_others" => self.hook_wheel_others = i32::from(val != 0),
            "re_hook_wheel_smooth" => self.hook_wheel_smooth = i32::from(val != 0),
            "re_hook_wheel_smoothness" => self.hook_wheel_smoothness = val.clamp(10, 95),
            "re_hook_wheel_effects" => self.hook_wheel_effects = i32::from(val != 0),
            "re_hook_wheel_endless_style" => self.hook_wheel_endless_style = val.clamp(0, 1),
            "re_hook_wheel_size" => self.hook_wheel_size = val.clamp(50, 200),
            "re_freeze_timer" => self.freeze_timer = i32::from(val != 0),
            "re_freeze_timer_size" => self.freeze_timer_size = val.clamp(7, 22),
            "re_freeze_timer_colorize" => self.freeze_timer_colorize = i32::from(val != 0),
            "re_freeze_timer_green_tiles" => self.freeze_timer_green_tiles = val.clamp(1, 10),
            "re_freeze_timer_orange_tiles" => self.freeze_timer_orange_tiles = val.clamp(0, 5),
            "re_freeze_timer_safe_surface" => {
                self.freeze_timer_safe_surface = i32::from(val != 0);
            }
            "re_profile_skin" => self.profile_skin = i32::from(val != 0),
            "re_profile_colors" => self.profile_colors = i32::from(val != 0),
            "re_profile_emote" => self.profile_emote = i32::from(val != 0),
            "re_profile_name" => self.profile_name = i32::from(val != 0),
            "re_profile_clan" => self.profile_clan = i32::from(val != 0),
            "re_profile_flag" => self.profile_flag = i32::from(val != 0),
            "re_profile_overwrite_clan_empty" => {
                self.profile_overwrite_clan_with_empty = i32::from(val != 0);
            }
            "re_pet_show" => self.pet_show = i32::from(val != 0),
            "re_pet_size" => self.pet_size = val.clamp(10, 500),
            "re_pet_alpha" => self.pet_alpha = val.clamp(10, 100),
            "re_freeze_kill" => self.freeze_kill = i32::from(val != 0),
            "re_freeze_kill_on_ground" => self.freeze_kill_on_ground = i32::from(val != 0),
            "re_nameplate_finish_flag" => self.nameplate_finish_flag = i32::from(val != 0),
            "re_nameplate_spec_dim" => self.nameplate_spec_dim = i32::from(val != 0),
            "re_identity_hide" => self.identity_hide = i32::from(val != 0),
            "re_identity_hide_dummy" => self.identity_hide_dummy = i32::from(val != 0),
            "re_identity_hide_name" => self.identity_hide_name = i32::from(val != 0),
            "re_identity_hide_skin" => self.identity_hide_skin = i32::from(val != 0),
            "re_identity_hide_messages" => self.identity_hide_messages = i32::from(val != 0),
            "re_identity_hide_extras" => self.identity_hide_extras = i32::from(val != 0),
            "re_auto_vote_far" => self.auto_vote_far = i32::from(val != 0),
            "re_auto_vote_far_time" => self.auto_vote_far_time = val.clamp(1, 60),
            "re_auto_vote_far_tag" => self.auto_vote_far_tag = i32::from(val != 0),
            "re_nameplate_gradient" => self.nameplate_gradient = i32::from(val != 0),
            "re_nameplate_gradient_clan" => self.nameplate_gradient_clan = i32::from(val != 0),
            "re_nameplate_gradient_mode" => self.nameplate_gradient_mode = val.clamp(0, 2),
            "re_nameplate_gradient_target" => self.nameplate_gradient_target = val.clamp(0, 2),
            "re_nameplate_gradient_animate_speed" => {
                self.nameplate_gradient_animate_speed = val.clamp(0, 100);
            }
            "re_nameplate_gradient_color_count" => {
                self.nameplate_gradient_color_count = val.clamp(2, 4);
            }
            "re_3d_particles" => self.particles_3d = i32::from(val != 0),
            "re_3d_particles_only_entities" => {
                self.particles_3d_only_entities = i32::from(val != 0);
            }
            "re_3d_particles_in_menu" => self.particles_3d_in_menu = i32::from(val != 0),
            "re_3d_particles_type" => self.particles_3d_type = val.clamp(0, 3),
            "re_3d_particles_density" => self.particles_3d_density = val.clamp(1, 600),
            "re_3d_particles_size_max" => self.particles_3d_size_max = val.clamp(2, 200),
            "re_3d_particles_speed" => self.particles_3d_speed = val.clamp(1, 500),
            "re_3d_particles_depth" => self.particles_3d_depth = val.clamp(10, 1000),
            "re_3d_particles_alpha" => self.particles_3d_alpha = val.clamp(1, 100),
            "re_3d_particles_push_radius" => self.particles_3d_push_radius = val.clamp(0, 1000),
            "re_3d_particles_push_strength" => {
                self.particles_3d_push_strength = val.clamp(0, 2000);
            }
            "re_3d_particles_collide" => self.particles_3d_collide = i32::from(val != 0),
            "re_3d_particles_view_margin" => self.particles_3d_view_margin = val.clamp(0, 1000),
            "re_3d_particles_color_mode" => self.particles_3d_color_mode = val.clamp(0, 1),
            "re_3d_particles_glow" => self.particles_3d_glow = i32::from(val != 0),
            "re_3d_particles_target" => self.particles_3d_target = val.clamp(0, 3),
            "re_3d_particles_cursor_physics" => {
                self.particles_3d_cursor_physics = i32::from(val != 0);
            }
            "re_laser_glow" => self.laser_glow = i32::from(val != 0),
            "re_laser_glow_power" => self.laser_glow_power = val.clamp(0, 100),
            "re_laser_glow_mode" => self.laser_glow_mode = val.clamp(0, 3),
            "re_shotgun_glow" => self.shotgun_glow = i32::from(val != 0),
            "re_shotgun_glow_power" => self.shotgun_glow_power = val.clamp(0, 100),
            "re_shotgun_glow_mode" => self.shotgun_glow_mode = val.clamp(0, 3),
            "re_motion_blur" => self.motion_blur = i32::from(val != 0),
            "re_motion_blur_strength" => self.motion_blur_strength = val.clamp(0, 95),
            "re_color_correction" => self.color_correction = i32::from(val != 0),
            "re_color_preset" => self.color_preset = val.clamp(0, 10),
            "re_color_preset_strength" => self.color_preset_strength = val.clamp(0, 100),
            "re_color_brightness" => self.color_brightness = val.clamp(-50, 50),
            "re_color_contrast" => self.color_contrast = val.clamp(50, 200),
            "re_color_saturation" => self.color_saturation = val.clamp(0, 200),
            "re_color_vibrance" => self.color_vibrance = val.clamp(-100, 100),
            "re_color_temperature" => self.color_temperature = val.clamp(-100, 100),
            "re_color_tint" => self.color_tint = val.clamp(-100, 100),
            "re_color_gamma" => self.color_gamma = val.clamp(50, 200),
            "re_color_adaptive" => self.color_adaptive = i32::from(val != 0),
            "re_color_adaptive_strength" => self.color_adaptive_strength = val.clamp(0, 100),
            "re_cvd_enabled" => self.cvd_enabled = i32::from(val != 0),
            "re_cvd_protanomaly" => self.cvd_protanomaly = i32::from(val != 0),
            "re_cvd_protanomaly_sev" => self.cvd_protanomaly_sev = val.clamp(10, 100),
            "re_cvd_deuteranomaly" => self.cvd_deuteranomaly = i32::from(val != 0),
            "re_cvd_deuteranomaly_sev" => self.cvd_deuteranomaly_sev = val.clamp(10, 100),
            "re_cvd_tritanomaly" => self.cvd_tritanomaly = i32::from(val != 0),
            "re_cvd_tritanomaly_sev" => self.cvd_tritanomaly_sev = val.clamp(10, 100),
            "re_cvd_protanopia" => self.cvd_protanopia = i32::from(val != 0),
            "re_cvd_protanopia_sev" => self.cvd_protanopia_sev = val.clamp(10, 100),
            "re_cvd_deuteranopia" => self.cvd_deuteranopia = i32::from(val != 0),
            "re_cvd_deuteranopia_sev" => self.cvd_deuteranopia_sev = val.clamp(10, 100),
            "re_cvd_tritanopia" => self.cvd_tritanopia = i32::from(val != 0),
            "re_cvd_tritanopia_sev" => self.cvd_tritanopia_sev = val.clamp(10, 100),
            "re_cvd_rod_mono" => self.cvd_rod_mono = i32::from(val != 0),
            "re_cvd_rod_mono_sev" => self.cvd_rod_mono_sev = val.clamp(10, 100),
            "re_cvd_bcm" => self.cvd_bcm = i32::from(val != 0),
            "re_cvd_bcm_sev" => self.cvd_bcm_sev = val.clamp(10, 100),
            "re_cvd_verriest1" => self.cvd_verriest1 = i32::from(val != 0),
            "re_cvd_verriest1_sev" => self.cvd_verriest1_sev = val.clamp(10, 100),
            "re_cvd_verriest2" => self.cvd_verriest2 = i32::from(val != 0),
            "re_cvd_verriest2_sev" => self.cvd_verriest2_sev = val.clamp(10, 100),
            "re_cvd_verriest3" => self.cvd_verriest3 = i32::from(val != 0),
            "re_cvd_verriest3_sev" => self.cvd_verriest3_sev = val.clamp(10, 100),
            "re_pistol_recoil" => self.pistol_recoil = i32::from(val != 0),
            "re_pistol_recoil_strength" => self.pistol_recoil_strength = val.clamp(25, 250),
            "re_pistol_smoke" => self.pistol_smoke = i32::from(val != 0),
            "re_pistol_casings" => self.pistol_casings = i32::from(val != 0),
            "re_tee_elastic" => self.tee_elastic = i32::from(val != 0),
            "re_tee_elastic_strength" => self.tee_elastic_strength = val.clamp(20, 200),
            "re_jump_shockwave" => self.jump_shockwave = i32::from(val != 0),
            "re_jump_shockwave_others" => self.jump_shockwave_others = i32::from(val != 0),
            "re_jump_shockwave_radius" => self.jump_shockwave_radius = val.clamp(10, 45),
            "re_jump_shockwave_strength" => self.jump_shockwave_strength = val.clamp(10, 200),
            "re_hook_glow" => self.hook_glow = i32::from(val != 0),
            "re_hook_glow_target" => self.hook_glow_target = val.clamp(0, 1),
            "re_hook_glow_color_mode" => self.hook_glow_color_mode = val.clamp(0, 3),
            "re_hook_glow_rainbow_speed" => self.hook_glow_rainbow_speed = val.clamp(10, 200),
            "re_hook_glow_thickness" => self.hook_glow_thickness = val.clamp(2, 18),
            "re_hook_glow_intensity" => self.hook_glow_intensity = val.clamp(10, 200),
            "re_screen_stretch" => self.screen_stretch = val.clamp(0, 7),
            "re_screen_stretch_ratio" => self.screen_stretch_ratio = val.clamp(50, 300),
            "re_screen_stretch_world" => self.screen_stretch_world = i32::from(val != 0),
            "re_screen_stretch_hud" => self.screen_stretch_hud = i32::from(val != 0),
            "re_screen_stretch_menus" => self.screen_stretch_menus = i32::from(val != 0),
            _ => unreachable!(),
        }
        Ok(())
    }

    /// Returns the default integer value for a known `re_*` setting command.
    pub fn default_int_for_command(name: &str) -> Option<i32> {
        static DEFAULTS: std::sync::OnceLock<ExtentedConfig> = std::sync::OnceLock::new();
        DEFAULTS
            .get_or_init(ExtentedConfig::default)
            .get_value_string(name)?
            .parse::<i32>()
            .ok()
    }

    /// Formats the current value of `name` for console output.
    pub fn get_value_string(&self, name: &str) -> Option<String> {
        let val = match name {
            "re_custom_font" => return Some(self.custom_font.clone()),
            "re_font_size" => self.font_size,
            "re_hammer_mode" => self.hammer_mode,
            "re_emote_wheel_anim_ms" => self.emote_wheel_anim_ms,
            "re_emote_wheel_anim_mode" => self.emote_wheel_anim_mode,
            "re_emote_wheel_hover_scale" => self.emote_wheel_hover_scale,
            "re_emote_wheel_hover_anim_ms" => self.emote_wheel_hover_anim_ms,
            "re_nameplate_ping_circle" => self.nameplate_ping_circle,
            "re_nameplate_ping_position" => self.nameplate_ping_position,
            "re_nameplate_ping_style" => self.nameplate_ping_style,
            "re_nameplate_ping_hide_ms" => self.nameplate_ping_hide_ms,
            "re_nameplate_country" => self.nameplate_country,
            "re_white_feet" => self.white_feet,
            "re_fast_input" => self.fast_input,
            "re_fast_input_amount" => self.fast_input_amount,
            "re_fast_input_others" => self.fast_input_others,
            "re_fast_input_repredict_hook" => self.fast_input_repredict_hook,
            "re_input_pred_mode" => self.active_input_pred_mode(),
            "re_input_pred_amount_ticks" => self.input_pred_amount_ticks,
            "re_input_f_amount" => self.input_f_amount,
            "re_input_best_smoothing" => self.input_best_smoothing,
            "re_input_latency_comp" => self.input_latency_comp,
            "re_input_pred_interp" => self.input_pred_interp,
            "re_input_pred_interp_curve" => self.input_pred_interp_curve,
            "re_input_adaptive_jitter" => self.input_adaptive_jitter,
            "re_input_boundary_filter" => self.input_boundary_filter,
            "re_input_split_hook" => self.input_split_hook,
            "re_input_hook_amount_ms" => self.input_hook_amount_ms,
            "re_input_hook_amount_ticks" => self.input_hook_amount_ticks,
            "re_input_snow_hook_link" => self.input_snow_hook_link,
            "re_input_others_separate" => self.input_others_separate,
            "re_input_others_amount_ms" => self.input_others_amount_ms,
            "re_input_others_amount_ticks" => self.input_others_amount_ticks,
            "re_input_others_only_frozen" => self.input_others_only_frozen,
            "re_input_others_immediate" => self.input_others_immediate,
            "re_always_repredict" => self.always_repredict,
            "re_input_debounce" => self.input_debounce,
            "re_snap_tap" => self.snap_tap,
            "re_snap_tap_delay_ms" => self.snap_tap_delay_ms,
            "re_micro_tap" => self.micro_tap,
            "re_micro_tap_condition" => self.micro_tap_condition,
            "re_micro_tap_ticks" => self.micro_tap_ticks,
            "re_auto_margin" => self.auto_margin,
            "re_fast_map_download" => self.fast_map_download,
            "re_fast_map_download_window" => self.fast_map_download_window,
            "re_predict_ddnet_teleport" => self.predict_ddnet_teleport,
            "re_predict_tele_to_death" => self.predict_tele_to_death,
            "re_predict_death_tiles" => self.predict_death_tiles,
            "re_predict_others_effects" => self.predict_others_effects,
            "re_predict_grenade_gores_tele" => self.predict_grenade_gores_tele,
            "re_predict_vanilla_hammer_fix" => self.predict_vanilla_hammer_fix,
            "re_gores_mode" => self.gores_mode,
            "re_gores_return_delay_ms" => self.gores_return_delay_ms,
            "re_gores_buffer" => self.gores_buffer,
            "re_gores_hud_hammer" => self.gores_hud_hammer,
            "re_gores_notify_hammer" => self.gores_notify_hammer,
            "re_gores_notify_hammer_ms" => self.gores_notify_hammer_ms,
            "re_hud_weapon_anim" => self.hud_weapon_anim,
            "re_remove_anti" => self.remove_anti,
            "re_remove_anti_ticks" => self.remove_anti_ticks,
            "re_remove_anti_delay_ticks" => self.remove_anti_delay_ticks,
            "re_unpred_others_in_freeze" => self.unpred_others_in_freeze,
            "re_pred_margin_in_freeze" => self.pred_margin_in_freeze,
            "re_pred_margin_in_freeze_amount" => self.pred_margin_in_freeze_amount,
            "re_antiping_improved" => self.antiping_improved,
            "re_antiping_stable_direction" => self.antiping_stable_direction,
            "re_antiping_negative_buffer" => self.antiping_negative_buffer,
            "re_antiping_uncertainty_scale" => self.antiping_uncertainty_scale,
            "re_hide_join_motd" => self.hide_join_motd,
            "re_scoreboard_always_cursor" => self.scoreboard_always_cursor,
            "re_auto_select_hammer" => self.auto_select_hammer,
            "re_chat_strip_server_prefix" => self.chat_strip_server_prefix,
            "re_chat_strip_echo_dash" => self.chat_strip_echo_dash,
            "re_chat_hide_ids" => self.chat_hide_ids,
            "re_chat_bubble_gap" => self.chat_bubble_gap,
            "re_chat_bubble_rounding" => self.chat_bubble_rounding,
            "re_chat_bubble_custom_opacity" => self.chat_bubble_custom_opacity,
            "re_chat_bubble_opacity" => self.chat_bubble_opacity,
            "re_chat_accent_stripe" => self.chat_accent_stripe,
            "re_chat_actions" => self.chat_actions,
            "re_chat_text_select" => self.chat_text_select,
            "re_chat_multi_select" => self.chat_multi_select,
            "re_chat_player_picker" => self.chat_player_picker,
            "re_chat_command_hints" => self.chat_command_hints,
            "re_chat_fix_layout" => self.chat_fix_layout,
            "re_chat_show_layout" => self.chat_show_layout,
            "re_chat_save_draft" => self.chat_save_draft,
            "re_chat_draft_share_modes" => self.chat_draft_share_modes,
            "re_chat_draft_reset_secs" => self.chat_draft_reset_secs,
            "re_chat_draft_saved_notify" => self.chat_draft_saved_notify,
            "re_chat_draft_reset_notify" => self.chat_draft_reset_notify,
            "re_chat_scroll" => self.chat_scroll,
            "re_chat_scrollbar_side" => self.chat_scrollbar_side,
            "re_chat_anim_open" => self.chat_anim_open,
            "re_chat_anim_messages" => self.chat_anim_messages,
            "re_chat_anim_typing" => self.chat_anim_typing,
            "re_chat_anim_cursor" => self.chat_anim_cursor,
            "re_chat_translate_provider" => self.chat_translate_provider,
            "re_chat_translate_instant" => self.chat_translate_instant,
            "re_chat_translate_target" => return Some(self.chat_translate_target.clone()),
            "re_chat_translate_cmd" => return Some(self.chat_translate_cmd.clone()),
            "re_chat_translate_libre_url" => return Some(self.chat_translate_libre_url.clone()),
            "re_chat_translate_libre_key" => return Some(self.chat_translate_libre_key.clone()),
            "re_jump_height" => self.jump_height,
            "re_jump_height_color" => return Some(self.jump_height_color.to_string()),
            "re_jump_height_size" => self.jump_height_size,
            "re_jump_height_alpha" => self.jump_height_alpha,
            "re_jump_height_ceiling_stop" => self.jump_height_ceiling_stop,
            "re_jump_height_hide_no_jump" => self.jump_height_hide_no_jump,
            "re_info_panel" => self.info_panel,
            "re_info_panel_anchor" => self.info_panel_anchor,
            "re_info_panel_offset_y" => self.info_panel_offset_y,
            "re_info_panel_width" => self.info_panel_width,
            "re_info_panel_fit_width" => self.info_panel_fit_width,
            "re_info_panel_font_size" => self.info_panel_font_size,
            "re_info_panel_rounding" => self.info_panel_rounding,
            "re_info_panel_bg_color" => return Some(self.info_panel_bg_color.to_string()),
            "re_info_panel_bg_alpha" => self.info_panel_bg_alpha,
            "re_info_panel_text_color" => return Some(self.info_panel_text_color.to_string()),
            "re_info_panel_text_alpha" => self.info_panel_text_alpha,
            "re_info_panel_label_color" => return Some(self.info_panel_label_color.to_string()),
            "re_info_panel_accent" => self.info_panel_accent,
            "re_info_panel_accent_color" => return Some(self.info_panel_accent_color.to_string()),
            "re_info_panel_labels" => self.info_panel_labels,
            "re_info_panel_icons" => self.info_panel_icons,
            "re_info_panel_icons_position" => self.info_panel_icons_position,
            "re_info_panel_dividers" => self.info_panel_dividers,
            "re_info_panel_compact" => self.info_panel_compact,
            "re_info_panel_dynamic_colors" => self.info_panel_dynamic_colors,
            "re_info_panel_12h" => self.info_panel_12h,
            "re_info_panel_seconds" => self.info_panel_seconds,
            "re_info_panel_timezone" => self.info_panel_timezone,
            "re_info_panel_timezone_format" => self.info_panel_timezone_format,
            "re_info_panel_ping_ms" => self.info_panel_ping_ms,
            "re_info_panel_pred_ms" => self.info_panel_pred_ms,
            "re_info_panel_fps_cur" => self.info_panel_fps_cur,
            "re_info_panel_fps_avg" => self.info_panel_fps_avg,
            "re_info_panel_fps_max" => self.info_panel_fps_max,
            "re_info_panel_order" => {
                return Some(normalize_info_panel_order(&self.info_panel_order));
            }
            "re_info_panel_show_local_time" => self.info_panel_show_local_time,
            "re_info_panel_show_race_time" => self.info_panel_show_race_time,
            "re_info_panel_show_fps" => self.info_panel_show_fps,
            "re_info_panel_show_ping" => self.info_panel_show_ping,
            "re_info_panel_show_prediction" => self.info_panel_show_prediction,
            "re_info_panel_show_position" => self.info_panel_show_position,
            "re_info_panel_show_velocity" => self.info_panel_show_velocity,
            "re_info_panel_show_angle" => self.info_panel_show_angle,
            "re_info_panel_show_zoom" => self.info_panel_show_zoom,
            "re_frozen_tees" => self.frozen_tees,
            "re_frozen_tees_layout" => self.frozen_tees_layout,
            "re_frozen_tees_skins" => self.frozen_tees_skins,
            "re_frozen_tees_team_only" => self.frozen_tees_team_only,
            "re_frozen_tees_text" => self.frozen_tees_text,
            "re_frozen_tees_size" => self.frozen_tees_size,
            "re_frozen_tees_max_rows" => self.frozen_tees_max_rows,
            "re_outline" => self.outline,
            "re_outline_entities" => self.outline_entities,
            "re_outline_solid" => self.outline_solid,
            "re_outline_width_solid" => self.outline_width_solid,
            "re_outline_color_solid" => return Some(self.outline_color_solid.to_string()),
            "re_outline_freeze" => self.outline_freeze,
            "re_outline_width_freeze" => self.outline_width_freeze,
            "re_outline_color_freeze" => return Some(self.outline_color_freeze.to_string()),
            "re_outline_unfreeze" => self.outline_unfreeze,
            "re_outline_width_unfreeze" => self.outline_width_unfreeze,
            "re_outline_color_unfreeze" => return Some(self.outline_color_unfreeze.to_string()),
            "re_outline_kill" => self.outline_kill,
            "re_outline_width_kill" => self.outline_width_kill,
            "re_outline_color_kill" => return Some(self.outline_color_kill.to_string()),
            "re_outline_tele" => self.outline_tele,
            "re_outline_width_tele" => self.outline_width_tele,
            "re_outline_color_tele" => return Some(self.outline_color_tele.to_string()),
            "re_rgb_tees" => self.rgb_tees,
            "re_rgb_weapons" => self.rgb_weapons,
            "re_rgb_hook" => self.rgb_hook,
            "re_rgb_others" => self.rgb_others,
            "re_rgb_mode" => self.rgb_mode,
            "re_rgb_speed" => self.rgb_speed,
            "re_tee_tail" => self.tee_tail,
            "re_tee_tail_others" => self.tee_tail_others,
            "re_tee_tail_fade" => self.tee_tail_fade,
            "re_tee_tail_taper" => self.tee_tail_taper,
            "re_tee_tail_color_mode" => self.tee_tail_color_mode,
            "re_tee_tail_style" => self.tee_tail_style,
            "re_tee_tail_sparkle_density" => self.tee_tail_sparkle_density,
            "re_tee_tail_sparkle_size" => self.tee_tail_sparkle_size,
            "re_tee_tail_sparkle_spread" => self.tee_tail_sparkle_spread,
            "re_tee_tail_sparkle_speed" => self.tee_tail_sparkle_speed,
            "re_tee_tail_helix_count" => self.tee_tail_helix_count,
            "re_tee_tail_color" => return Some(self.tee_tail_color.to_string()),
            "re_tee_tail_width" => self.tee_tail_width,
            "re_tee_tail_length" => self.tee_tail_length,
            "re_tee_tail_alpha" => self.tee_tail_alpha,
            "re_bg_draw_color" => return Some(self.bg_draw_color.to_string()),
            "re_bg_draw_width" => self.bg_draw_width,
            "re_bg_draw_fade_time" => self.bg_draw_fade_time,
            "re_bg_draw_max_items" => self.bg_draw_max_items,
            "re_player_indicator" => self.player_indicator,
            "re_player_indicator_freeze_only" => self.player_indicator_freeze_only,
            "re_player_indicator_team_only" => self.player_indicator_team_only,
            "re_player_indicator_hide_visible" => self.player_indicator_hide_visible,
            "re_player_indicator_tees" => self.player_indicator_tees,
            "re_player_indicator_radius" => self.player_indicator_radius,
            "re_player_indicator_opacity" => self.player_indicator_opacity,
            "re_player_indicator_var_dist" => self.player_indicator_var_dist,
            "re_player_indicator_offset" => self.player_indicator_offset,
            "re_player_indicator_offset_max" => self.player_indicator_offset_max,
            "re_player_indicator_max_dist" => self.player_indicator_max_dist,
            "re_player_indicator_smooth" => self.player_indicator_smooth,
            "re_player_indicator_trail" => self.player_indicator_trail,
            "re_player_indicator_events" => self.player_indicator_events,
            "re_hammer_hit" => self.hammer_hit,
            "re_hammer_hit_style" => self.hammer_hit_style,
            "re_hammer_hit_color_mode" => self.hammer_hit_color_mode,
            "re_hammer_hit_color" => return Some(self.hammer_hit_color.to_string()),
            "re_hammer_hit_size" => self.hammer_hit_size,
            "re_detailed_votes_counts" => self.detailed_votes_counts,
            "re_detailed_votes_bar" => self.detailed_votes_bar,
            "re_notify_center" => self.notify_center,
            "re_notify_finish" => self.notify_finish,
            "re_notify_kill" => self.notify_kill,
            "re_notify_friend_join" => self.notify_friend_join,
            "re_notify_friend_leave" => self.notify_friend_leave,
            "re_notify_friend_death" => self.notify_friend_death,
            "re_notify_pause_move" => self.notify_pause_move,
            "re_notify_pause_pushed" => self.notify_pause_pushed,
            "re_notify_pause_delay_ms" => self.notify_pause_delay_ms,
            "re_notify_icons" => self.notify_icons,
            "re_notify_anim" => self.notify_anim,
            "re_notify_accent" => self.notify_accent,
            "re_notify_accent_side" => self.notify_accent_side,
            "re_notify_progress" => self.notify_progress,
            "re_notify_progress_pos" => self.notify_progress_pos,
            "re_notify_duration_ms" => self.notify_duration_ms,
            "re_notify_max_visible" => self.notify_max_visible,
            "re_notify_width" => self.notify_width,
            "re_notify_font_size" => self.notify_font_size,
            "re_notify_rounding" => self.notify_rounding,
            "re_notify_offset_y" => self.notify_offset_y,
            "re_notify_gap" => self.notify_gap,
            "re_notify_bg_color" => return Some(self.notify_bg_color.to_string()),
            "re_notify_bg_alpha" => self.notify_bg_alpha,
            "re_notify_text_color" => return Some(self.notify_text_color.to_string()),
            "re_notify_text_alpha" => self.notify_text_alpha,
            "re_hud_last_notify" => self.hud_last_notify,
            "re_hud_last_notify_others" => self.hud_last_notify_others,
            "re_hud_last_notify_team_only" => self.hud_last_notify_team_only,
            "re_hud_last_notify_ignore_dummy" => self.hud_last_notify_ignore_dummy,
            "re_hud_last_notify_text" => return Some(self.hud_last_notify_text.clone()),
            "re_hud_last_notify_size" => self.hud_last_notify_size,
            "re_hud_last_notify_text_color" => {
                return Some(self.hud_last_notify_text_color.to_string());
            }
            "re_hud_last_notify_bg_color" => {
                return Some(self.hud_last_notify_bg_color.to_string());
            }
            "re_hud_last_notify_bg_alpha" => self.hud_last_notify_bg_alpha,
            "re_hud_last_notify_offset_x" => self.hud_last_notify_offset_x,
            "re_hud_last_notify_offset_y" => self.hud_last_notify_offset_y,
            "re_notify_last_alive" => self.notify_last_alive,
            "re_notify_last_alive_others" => self.notify_last_alive_others,
            "re_notify_last_alive_team_only" => self.notify_last_alive_team_only,
            "re_notify_last_alive_ignore_dummy" => self.notify_last_alive_ignore_dummy,
            "re_floating_chat" => self.floating_chat,
            "re_floating_chat_self" => self.floating_chat_self,
            "re_floating_chat_replace_emote" => self.floating_chat_replace_emote,
            "re_floating_chat_status_dots_only" => self.floating_chat_status_dots_only,
            "re_floating_chat_duration" => self.floating_chat_duration,
            "re_floating_chat_max_count" => self.floating_chat_max_count,
            "re_floating_chat_anim" => self.floating_chat_anim,
            "re_floating_chat_width" => self.floating_chat_width,
            "re_floating_chat_font_size" => self.floating_chat_font_size,
            "re_floating_chat_padding" => self.floating_chat_padding,
            "re_floating_chat_rounding" => self.floating_chat_rounding,
            "re_floating_chat_gap" => self.floating_chat_gap,
            "re_floating_chat_offset_y" => self.floating_chat_offset_y,
            "re_floating_chat_bg_color" => return Some(self.floating_chat_bg_color.to_string()),
            "re_floating_chat_bg_alpha" => self.floating_chat_bg_alpha,
            "re_floating_chat_text_alpha" => self.floating_chat_text_alpha,
            "re_floating_chat_self_alpha" => self.floating_chat_self_alpha,
            "re_nameplate_menu_icon" => self.nameplate_menu_icon,
            "re_hide_menu_status" => self.hide_menu_status,
            "re_hide_chat_status" => self.hide_chat_status,
            "re_hide_chat_status_commands_only" => self.hide_chat_status_commands_only,
            "re_menu_tee_cursor" => self.menu_tee_cursor,
            "re_menu_anim_hover" => self.menu_anim_hover,
            "re_menu_anim_settings" => self.menu_anim_settings,
            "re_menu_anim_other" => self.menu_anim_other,
            "re_menu_ui_sounds" => self.menu_ui_sounds,
            "re_menu_ui_sound_hover" => self.menu_ui_sound_hover,
            "re_menu_ui_sound_button" => self.menu_ui_sound_button,
            "re_menu_ui_sound_checkbox" => self.menu_ui_sound_checkbox,
            "re_menu_ui_sound_slider" => self.menu_ui_sound_slider,
            "re_menu_ui_sound_open" => self.menu_ui_sound_open,
            "re_menu_ui_sound_close" => self.menu_ui_sound_close,
            "re_menu_ui_sound_focus" => self.menu_ui_sound_focus,
            "re_menu_ui_sound_tab" => self.menu_ui_sound_tab,
            "re_unpause_on_move" => self.unpause_on_move,
            "re_unpause_on_move_only_frozen" => self.unpause_on_move_only_frozen,
            "re_close_chat_on_move" => self.close_chat_on_move,
            "re_close_chat_on_move_only_frozen" => self.close_chat_on_move_only_frozen,
            "re_close_menu_on_move" => self.close_menu_on_move,
            "re_close_menu_on_move_only_frozen" => self.close_menu_on_move_only_frozen,
            "re_camera_drift" => self.camera_drift,
            "re_camera_drift_amount" => self.camera_drift_amount,
            "re_camera_drift_smoothness" => self.camera_drift_smoothness,
            "re_camera_drift_reverse" => self.camera_drift_reverse,
            "re_dynamic_fov" => self.dynamic_fov,
            "re_dynamic_fov_amount" => self.dynamic_fov_amount,
            "re_dynamic_fov_smoothness" => self.dynamic_fov_smoothness,
            "re_cinematic_camera" => self.cinematic_camera,
            "re_cinematic_camera_smoothness" => self.cinematic_camera_smoothness,
            "re_smooth_spec_transition" => self.smooth_spec_transition,
            "re_smooth_spec_transition_smoothness" => self.smooth_spec_transition_smoothness,
            "re_smooth_death_transition" => self.smooth_death_transition,
            "re_smooth_death_transition_smoothness" => self.smooth_death_transition_smoothness,
            "re_smooth_dummy_transition" => self.smooth_dummy_transition,
            "re_smooth_dummy_transition_smoothness" => self.smooth_dummy_transition_smoothness,
            "re_smooth_zoom" => self.smooth_zoom,
            "re_smooth_zoom_smoothness" => self.smooth_zoom_smoothness,
            "re_zoom_instant_reverse" => self.zoom_instant_reverse,
            "re_keep_failed_vote_reason" => self.keep_failed_vote_reason,
            "re_vote_queue" => self.vote_queue,
            "re_desktop_notify" => self.desktop_notify,
            "re_desktop_notify_mention" => self.desktop_notify_mention,
            "re_desktop_notify_vote" => self.desktop_notify_vote,
            "re_desktop_notify_alert" => self.desktop_notify_alert,
            "re_desktop_notify_hooked" => self.desktop_notify_hooked,
            "re_desktop_notify_moved" => self.desktop_notify_moved,
            "re_desktop_notify_finish" => self.desktop_notify_finish,
            "re_desktop_notify_friend_join" => self.desktop_notify_friend_join,
            "re_desktop_notify_freeze_alone" => self.desktop_notify_freeze_alone,
            "re_auto_reply_tabbed" => self.auto_reply_tabbed,
            "re_auto_reply_tabbed_text" => return Some(self.auto_reply_tabbed_text.clone()),
            "re_auto_reply_muted" => self.auto_reply_muted,
            "re_auto_reply_muted_text" => return Some(self.auto_reply_muted_text.clone()),
            "re_mention_bubbles" => self.mention_bubbles,
            "re_mention_bubbles_size" => self.mention_bubbles_size,
            "re_mention_bubbles_x" => self.mention_bubbles_x,
            "re_mention_bubbles_y" => self.mention_bubbles_y,
            "re_mention_bubbles_duration" => self.mention_bubbles_duration,
            "re_mention_bubbles_hide_in_floating_chat" => {
                self.mention_bubbles_hide_in_floating_chat
            }
            "re_scoreboard_show_muted" => self.scoreboard_show_muted,
            "re_chat_log_muted" => self.chat_log_muted,
            "re_chat_filter" => self.chat_filter,
            "re_chat_filter_char" => self.chat_filter_char,
            "re_chat_filter_whole_words" => self.chat_filter_whole_words,
            "re_chat_filter_console" => self.chat_filter_console,
            "re_chat_filter_server" => self.chat_filter_server,
            "re_chat_filter_names" => self.chat_filter_names,
            "re_bindwheel_mode" => self.bindwheel_mode,
            "re_bindwheel_reset_mouse" => self.bindwheel_reset_mouse,
            "re_bindwheel_anim_mode" => self.bindwheel_anim_mode,
            "re_bindwheel_anim_ms" => self.bindwheel_anim_ms,
            "re_bindwheel_hover_scale" => self.bindwheel_hover_scale,
            "re_bindwheel_hover_anim_ms" => self.bindwheel_hover_anim_ms,
            "re_bindwheel_smooth_highlight" => self.bindwheel_smooth_highlight,
            "re_bindwheel_outer_radius" => self.bindwheel_outer_radius,
            "re_bindwheel_inner_radius" => self.bindwheel_inner_radius,
            "re_bindwheel_sector_gap" => self.bindwheel_sector_gap,
            "re_bindwheel_dividers" => self.bindwheel_dividers,
            "re_bindwheel_show_command" => self.bindwheel_show_command,
            "re_bindwheel_font_size" => self.bindwheel_font_size,
            "re_bindwheel_bg_color" => return Some(self.bindwheel_bg_color.to_string()),
            "re_bindwheel_bg_alpha" => self.bindwheel_bg_alpha,
            "re_bindwheel_accent_color" => return Some(self.bindwheel_accent_color.to_string()),
            "re_bindwheel_accent_alpha" => self.bindwheel_accent_alpha,
            "re_bindwheel_border_color" => return Some(self.bindwheel_border_color.to_string()),
            "re_bindwheel_border_alpha" => self.bindwheel_border_alpha,
            "re_bindwheel_color_preset" => self.bindwheel_color_preset,
            "re_bindwheel_color_fx" => self.bindwheel_color_fx,
            "re_bindwheel_color_fx_speed" => self.bindwheel_color_fx_speed,
            "re_block_pause_in_air" => self.block_pause_in_air,
            "re_block_pause_allow_wall_hook" => self.block_pause_allow_wall_hook,
            "re_block_pause_allow_solid_below" => self.block_pause_allow_solid_below,
            "re_block_pause_allow_frozen" => self.block_pause_allow_frozen,
            "re_block_pause_disallow_on_players" => self.block_pause_disallow_on_players,
            "re_block_pause_notify" => self.block_pause_notify,
            "re_block_chat_in_air" => self.block_chat_in_air,
            "re_block_chat_allow_wall_hook" => self.block_chat_allow_wall_hook,
            "re_block_chat_allow_solid_below" => self.block_chat_allow_solid_below,
            "re_block_chat_allow_frozen" => self.block_chat_allow_frozen,
            "re_block_chat_disallow_on_players" => self.block_chat_disallow_on_players,
            "re_block_chat_notify" => self.block_chat_notify,
            "re_frozen_hammer_icon" => self.frozen_hammer_icon,
            "re_frozen_hammer_scope" => self.frozen_hammer_scope,
            "re_frozen_hammer_size" => self.frozen_hammer_size,
            "re_frozen_hammer_alpha" => self.frozen_hammer_alpha,
            "re_frozen_keep_skin" => self.frozen_keep_skin,
            "re_frozen_show_weapon" => self.frozen_show_weapon,
            "re_frozen_skin_filter" => self.frozen_skin_filter,
            "re_frozen_skin_intensity" => self.frozen_skin_intensity,
            "re_frozen_skin_color" => return Some(self.frozen_skin_color.to_string()),
            "re_frozen_skin_feet" => self.frozen_skin_feet,
            "re_hook_wheel" => self.hook_wheel,
            "re_hook_wheel_others" => self.hook_wheel_others,
            "re_hook_wheel_smooth" => self.hook_wheel_smooth,
            "re_hook_wheel_smoothness" => self.hook_wheel_smoothness,
            "re_hook_wheel_effects" => self.hook_wheel_effects,
            "re_hook_wheel_endless_style" => self.hook_wheel_endless_style,
            "re_hook_wheel_size" => self.hook_wheel_size,
            "re_hook_wheel_color" => return Some(self.hook_wheel_color.to_string()),
            "re_hook_wheel_warning_color" => return Some(self.hook_wheel_warning_color.to_string()),
            "re_hook_wheel_urgent_color" => return Some(self.hook_wheel_urgent_color.to_string()),
            "re_freeze_timer" => self.freeze_timer,
            "re_freeze_timer_size" => self.freeze_timer_size,
            "re_freeze_timer_colorize" => self.freeze_timer_colorize,
            "re_freeze_timer_green_tiles" => self.freeze_timer_green_tiles,
            "re_freeze_timer_orange_tiles" => self.freeze_timer_orange_tiles,
            "re_freeze_timer_safe_surface" => self.freeze_timer_safe_surface,
            "re_freeze_timer_safe_color" => return Some(self.freeze_timer_safe_color.to_string()),
            "re_freeze_timer_warn_color" => return Some(self.freeze_timer_warn_color.to_string()),
            "re_freeze_timer_danger_color" => {
                return Some(self.freeze_timer_danger_color.to_string());
            }
            "re_player_indicator_alive_color" => {
                return Some(self.player_indicator_alive_color.to_string());
            }
            "re_player_indicator_freeze_color" => {
                return Some(self.player_indicator_freeze_color.to_string());
            }
            "re_player_indicator_saved_color" => {
                return Some(self.player_indicator_saved_color.to_string());
            }
            "re_profile_skin" => self.profile_skin,
            "re_profile_colors" => self.profile_colors,
            "re_profile_emote" => self.profile_emote,
            "re_profile_name" => self.profile_name,
            "re_profile_clan" => self.profile_clan,
            "re_profile_flag" => self.profile_flag,
            "re_profile_overwrite_clan_empty" => self.profile_overwrite_clan_with_empty,
            "re_pet_show" => self.pet_show,
            "re_pet_skin" => return Some(self.pet_skin.clone()),
            "re_pet_size" => self.pet_size,
            "re_pet_alpha" => self.pet_alpha,
            "re_freeze_kill" => self.freeze_kill,
            "re_freeze_kill_on_ground" => self.freeze_kill_on_ground,
            "re_nameplate_finish_flag" => self.nameplate_finish_flag,
            "re_nameplate_spec_dim" => self.nameplate_spec_dim,
            "re_identity_hide" => self.identity_hide,
            "re_identity_hide_dummy" => self.identity_hide_dummy,
            "re_identity_hide_name" => self.identity_hide_name,
            "re_identity_hide_alias" => return Some(self.identity_hide_alias.clone()),
            "re_identity_hide_skin" => self.identity_hide_skin,
            "re_identity_hide_messages" => self.identity_hide_messages,
            "re_identity_hide_extras" => self.identity_hide_extras,
            "re_auto_vote_far" => self.auto_vote_far,
            "re_auto_vote_far_time" => self.auto_vote_far_time,
            "re_auto_vote_far_tag" => self.auto_vote_far_tag,
            "re_auto_vote_far_text" => return Some(self.auto_vote_far_text.clone()),
            "re_nameplate_gradient" => self.nameplate_gradient,
            "re_nameplate_gradient_clan" => self.nameplate_gradient_clan,
            "re_nameplate_gradient_mode" => self.nameplate_gradient_mode,
            "re_nameplate_gradient_target" => self.nameplate_gradient_target,
            "re_nameplate_gradient_animate_speed" => self.nameplate_gradient_animate_speed,
            "re_nameplate_gradient_color_count" => self.nameplate_gradient_color_count,
            "re_nameplate_gradient_color1" => {
                return Some(self.nameplate_gradient_color1.to_string());
            }
            "re_nameplate_gradient_color2" => {
                return Some(self.nameplate_gradient_color2.to_string());
            }
            "re_nameplate_gradient_color3" => {
                return Some(self.nameplate_gradient_color3.to_string());
            }
            "re_nameplate_gradient_color4" => {
                return Some(self.nameplate_gradient_color4.to_string());
            }
            "re_3d_particles" => self.particles_3d,
            "re_3d_particles_only_entities" => self.particles_3d_only_entities,
            "re_3d_particles_in_menu" => self.particles_3d_in_menu,
            "re_3d_particles_type" => self.particles_3d_type,
            "re_3d_particles_density" => self.particles_3d_density,
            "re_3d_particles_size_max" => self.particles_3d_size_max,
            "re_3d_particles_speed" => self.particles_3d_speed,
            "re_3d_particles_depth" => self.particles_3d_depth,
            "re_3d_particles_alpha" => self.particles_3d_alpha,
            "re_3d_particles_push_radius" => self.particles_3d_push_radius,
            "re_3d_particles_push_strength" => self.particles_3d_push_strength,
            "re_3d_particles_collide" => self.particles_3d_collide,
            "re_3d_particles_view_margin" => self.particles_3d_view_margin,
            "re_3d_particles_color_mode" => self.particles_3d_color_mode,
            "re_3d_particles_color" => return Some(self.particles_3d_color.to_string()),
            "re_3d_particles_glow" => self.particles_3d_glow,
            "re_3d_particles_target" => self.particles_3d_target,
            "re_3d_particles_cursor_physics" => self.particles_3d_cursor_physics,
            "re_laser_glow" => self.laser_glow,
            "re_laser_glow_power" => self.laser_glow_power,
            "re_laser_glow_mode" => self.laser_glow_mode,
            "re_laser_glow_color" => return Some(self.laser_glow_color.to_string()),
            "re_shotgun_glow" => self.shotgun_glow,
            "re_shotgun_glow_power" => self.shotgun_glow_power,
            "re_shotgun_glow_mode" => self.shotgun_glow_mode,
            "re_shotgun_glow_color" => return Some(self.shotgun_glow_color.to_string()),
            "re_motion_blur" => self.motion_blur,
            "re_motion_blur_strength" => self.motion_blur_strength,
            "re_color_correction" => self.color_correction,
            "re_color_preset" => self.color_preset,
            "re_color_preset_strength" => self.color_preset_strength,
            "re_color_brightness" => self.color_brightness,
            "re_color_contrast" => self.color_contrast,
            "re_color_saturation" => self.color_saturation,
            "re_color_vibrance" => self.color_vibrance,
            "re_color_temperature" => self.color_temperature,
            "re_color_tint" => self.color_tint,
            "re_color_gamma" => self.color_gamma,
            "re_color_adaptive" => self.color_adaptive,
            "re_color_adaptive_strength" => self.color_adaptive_strength,
            "re_cvd_enabled" => self.cvd_enabled,
            "re_cvd_protanomaly" => self.cvd_protanomaly,
            "re_cvd_protanomaly_sev" => self.cvd_protanomaly_sev,
            "re_cvd_deuteranomaly" => self.cvd_deuteranomaly,
            "re_cvd_deuteranomaly_sev" => self.cvd_deuteranomaly_sev,
            "re_cvd_tritanomaly" => self.cvd_tritanomaly,
            "re_cvd_tritanomaly_sev" => self.cvd_tritanomaly_sev,
            "re_cvd_protanopia" => self.cvd_protanopia,
            "re_cvd_protanopia_sev" => self.cvd_protanopia_sev,
            "re_cvd_deuteranopia" => self.cvd_deuteranopia,
            "re_cvd_deuteranopia_sev" => self.cvd_deuteranopia_sev,
            "re_cvd_tritanopia" => self.cvd_tritanopia,
            "re_cvd_tritanopia_sev" => self.cvd_tritanopia_sev,
            "re_cvd_rod_mono" => self.cvd_rod_mono,
            "re_cvd_rod_mono_sev" => self.cvd_rod_mono_sev,
            "re_cvd_bcm" => self.cvd_bcm,
            "re_cvd_bcm_sev" => self.cvd_bcm_sev,
            "re_cvd_verriest1" => self.cvd_verriest1,
            "re_cvd_verriest1_sev" => self.cvd_verriest1_sev,
            "re_cvd_verriest2" => self.cvd_verriest2,
            "re_cvd_verriest2_sev" => self.cvd_verriest2_sev,
            "re_cvd_verriest3" => self.cvd_verriest3,
            "re_cvd_verriest3_sev" => self.cvd_verriest3_sev,
            "re_pistol_recoil" => self.pistol_recoil,
            "re_pistol_recoil_strength" => self.pistol_recoil_strength,
            "re_pistol_smoke" => self.pistol_smoke,
            "re_pistol_casings" => self.pistol_casings,
            "re_tee_elastic" => self.tee_elastic,
            "re_tee_elastic_strength" => self.tee_elastic_strength,
            "re_jump_shockwave" => self.jump_shockwave,
            "re_jump_shockwave_others" => self.jump_shockwave_others,
            "re_jump_shockwave_radius" => self.jump_shockwave_radius,
            "re_jump_shockwave_strength" => self.jump_shockwave_strength,
            "re_hook_glow" => self.hook_glow,
            "re_hook_glow_target" => self.hook_glow_target,
            "re_hook_glow_color_mode" => self.hook_glow_color_mode,
            "re_hook_glow_color" => return Some(self.hook_glow_color.to_string()),
            "re_hook_glow_rainbow_speed" => self.hook_glow_rainbow_speed,
            "re_hook_glow_thickness" => self.hook_glow_thickness,
            "re_hook_glow_intensity" => self.hook_glow_intensity,
            "re_screen_stretch" => self.screen_stretch,
            "re_screen_stretch_ratio" => self.screen_stretch_ratio,
            "re_screen_stretch_world" => self.screen_stretch_world,
            "re_screen_stretch_hud" => self.screen_stretch_hud,
            "re_screen_stretch_menus" => self.screen_stretch_menus,
            _ => return None,
        };
        Some(val.to_string())
    }

    pub fn to_cfg_string(&self) -> String {
        let mut out = format!(
            "re_custom_font \"{}\"\n\
re_font_size {}\n\
re_hammer_mode {}\n\
re_emote_wheel_anim_ms {}\n\
re_emote_wheel_anim_mode {}\n\
re_emote_wheel_hover_scale {}\n\
re_emote_wheel_hover_anim_ms {}\n\
re_nameplate_ping_circle {}\n\
re_nameplate_ping_position {}\n\
re_nameplate_ping_style {}\n\
re_nameplate_ping_hide_ms {}\n\
re_nameplate_country {}\n\
re_white_feet {}\n\
re_fast_input {}\n\
re_fast_input_amount {}\n\
re_fast_input_others {}\n\
re_fast_input_repredict_hook {}\n\
re_input_pred_mode {}\n\
re_input_pred_amount_ticks {}\n\
re_input_f_amount {}\n\
re_input_best_smoothing {}\n\
re_input_latency_comp {}\n\
re_input_pred_interp {}\n\
re_input_pred_interp_curve {}\n\
re_input_adaptive_jitter {}\n\
re_input_boundary_filter {}\n\
re_input_split_hook {}\n\
re_input_hook_amount_ms {}\n\
re_input_hook_amount_ticks {}\n\
re_input_snow_hook_link {}\n\
re_input_others_separate {}\n\
re_input_others_amount_ms {}\n\
re_input_others_amount_ticks {}\n\
re_input_others_only_frozen {}\n\
re_input_others_immediate {}\n\
re_always_repredict {}\n\
re_input_debounce {}\n\
re_snap_tap {}\n\
re_snap_tap_delay_ms {}\n\
re_micro_tap {}\n\
re_micro_tap_condition {}\n\
re_micro_tap_ticks {}\n\
re_auto_margin {}\n\
re_fast_map_download {}\n\
re_fast_map_download_window {}\n\
re_predict_ddnet_teleport {}\n\
re_predict_tele_to_death {}\n\
re_predict_death_tiles {}\n\
re_predict_others_effects {}\n\
re_predict_grenade_gores_tele {}\n\
re_predict_vanilla_hammer_fix {}\n\
re_gores_mode {}\n\
re_gores_return_delay_ms {}\n\
re_gores_buffer {}\n\
re_gores_hud_hammer {}\n\
re_gores_notify_hammer {}\n\
re_gores_notify_hammer_ms {}\n\
re_hud_weapon_anim {}\n\
re_remove_anti {}\n\
re_remove_anti_ticks {}\n\
re_remove_anti_delay_ticks {}\n\
re_unpred_others_in_freeze {}\n\
re_pred_margin_in_freeze {}\n\
re_pred_margin_in_freeze_amount {}\n\
re_antiping_improved {}\n\
re_antiping_stable_direction {}\n\
re_antiping_negative_buffer {}\n\
re_antiping_uncertainty_scale {}\n\
re_hide_join_motd {}\n\
re_scoreboard_always_cursor {}\n\
re_auto_select_hammer {}\n\
re_chat_strip_server_prefix {}\n\
re_chat_strip_echo_dash {}\n\
re_chat_hide_ids {}\n\
re_chat_bubble_gap {}\n\
re_chat_bubble_rounding {}\n\
re_chat_bubble_custom_opacity {}\n\
re_chat_bubble_opacity {}\n\
re_chat_accent_stripe {}\n\
re_chat_actions {}\n\
re_chat_text_select {}\n\
re_chat_multi_select {}\n\
re_chat_player_picker {}\n\
re_chat_command_hints {}\n\
re_chat_fix_layout {}\n\
re_chat_show_layout {}\n\
re_chat_save_draft {}\n\
re_chat_draft_share_modes {}\n\
re_chat_draft_reset_secs {}\n\
re_chat_draft_saved_notify {}\n\
re_chat_draft_reset_notify {}\n\
re_chat_scroll {}\n\
re_chat_scrollbar_side {}\n\
re_chat_anim_open {}\n\
re_chat_anim_messages {}\n\
re_chat_anim_typing {}\n\
re_chat_anim_cursor {}\n\
re_chat_translate_provider {}\n\
re_chat_translate_target \"{}\"\n\
re_chat_translate_cmd \"{}\"\n\
re_chat_translate_instant {}\n\
re_chat_translate_libre_url \"{}\"\n\
re_chat_translate_libre_key \"{}\"\n\
re_jump_height {}\n\
re_jump_height_color {}\n\
re_jump_height_size {}\n\
re_jump_height_alpha {}\n\
re_jump_height_ceiling_stop {}\n\
re_jump_height_hide_no_jump {}\n\
re_info_panel {}\n\
re_info_panel_anchor {}\n\
re_info_panel_offset_y {}\n\
re_info_panel_width {}\n\
re_info_panel_fit_width {}\n\
re_info_panel_font_size {}\n\
re_info_panel_rounding {}\n\
re_info_panel_bg_color {}\n\
re_info_panel_bg_alpha {}\n\
re_info_panel_text_color {}\n\
re_info_panel_text_alpha {}\n\
re_info_panel_label_color {}\n\
re_info_panel_accent {}\n\
re_info_panel_accent_color {}\n\
re_info_panel_labels {}\n\
re_info_panel_icons {}\n\
re_info_panel_icons_position {}\n\
re_info_panel_dividers {}\n\
re_info_panel_compact {}\n\
re_info_panel_dynamic_colors {}\n\
re_info_panel_12h {}\n\
re_info_panel_seconds {}\n\
re_info_panel_timezone {}\n\
re_info_panel_timezone_format {}\n\
re_info_panel_ping_ms {}\n\
re_info_panel_pred_ms {}\n\
re_info_panel_fps_cur {}\n\
re_info_panel_fps_avg {}\n\
re_info_panel_fps_max {}\n\
re_info_panel_order \"{}\"\n\
re_info_panel_show_local_time {}\n\
re_info_panel_show_race_time {}\n\
re_info_panel_show_fps {}\n\
re_info_panel_show_ping {}\n\
re_info_panel_show_prediction {}\n\
re_info_panel_show_position {}\n\
re_info_panel_show_velocity {}\n\
re_info_panel_show_angle {}\n\
re_info_panel_show_zoom {}\n\
re_frozen_tees {}\n\
re_frozen_tees_layout {}\n\
re_frozen_tees_skins {}\n\
re_frozen_tees_team_only {}\n\
re_frozen_tees_text {}\n\
re_frozen_tees_size {}\n\
re_frozen_tees_max_rows {}\n\
re_outline {}\n\
re_outline_entities {}\n\
re_outline_solid {}\n\
re_outline_width_solid {}\n\
re_outline_color_solid {}\n\
re_outline_freeze {}\n\
re_outline_width_freeze {}\n\
re_outline_color_freeze {}\n\
re_outline_unfreeze {}\n\
re_outline_width_unfreeze {}\n\
re_outline_color_unfreeze {}\n\
re_outline_kill {}\n\
re_outline_width_kill {}\n\
re_outline_color_kill {}\n\
re_outline_tele {}\n\
re_outline_width_tele {}\n\
re_outline_color_tele {}\n\
re_rgb_tees {}\n\
re_rgb_weapons {}\n\
re_rgb_hook {}\n\
re_rgb_others {}\n\
re_rgb_mode {}\n\
re_rgb_speed {}\n\
re_tee_tail {}\n\
re_tee_tail_others {}\n\
re_tee_tail_fade {}\n\
re_tee_tail_taper {}\n\
re_tee_tail_color_mode {}\n\
re_tee_tail_style {}\n\
re_tee_tail_sparkle_density {}\n\
re_tee_tail_sparkle_size {}\n\
re_tee_tail_sparkle_spread {}\n\
re_tee_tail_sparkle_speed {}\n\
re_tee_tail_helix_count {}\n\
re_tee_tail_color {}\n\
re_tee_tail_width {}\n\
re_tee_tail_length {}\n\
re_tee_tail_alpha {}\n\
re_bg_draw_color {}\n\
re_bg_draw_width {}\n\
re_bg_draw_fade_time {}\n\
re_bg_draw_max_items {}\n\
re_player_indicator {}\n\
re_player_indicator_freeze_only {}\n\
re_player_indicator_team_only {}\n\
re_player_indicator_hide_visible {}\n\
re_player_indicator_tees {}\n\
re_player_indicator_radius {}\n\
re_player_indicator_opacity {}\n\
re_player_indicator_var_dist {}\n\
re_player_indicator_offset {}\n\
re_player_indicator_offset_max {}\n\
re_player_indicator_max_dist {}\n\
re_player_indicator_alive_color {}\n\
re_player_indicator_freeze_color {}\n\
re_player_indicator_saved_color {}\n\
re_player_indicator_smooth {}\n\
re_player_indicator_trail {}\n\
re_player_indicator_events {}\n\
re_hammer_hit {}\n\
re_hammer_hit_style {}\n\
re_hammer_hit_color_mode {}\n\
re_hammer_hit_color {}\n\
re_hammer_hit_size {}\n\
re_detailed_votes_counts {}\n\
re_detailed_votes_bar {}\n\
re_notify_center {}\n\
re_notify_finish {}\n\
re_notify_kill {}\n\
re_notify_friend_join {}\n\
re_notify_friend_leave {}\n\
re_notify_friend_death {}\n\
re_notify_pause_move {}\n\
re_notify_pause_pushed {}\n\
re_notify_pause_delay_ms {}\n\
re_notify_icons {}\n\
re_notify_anim {}\n\
re_notify_accent {}\n\
re_notify_accent_side {}\n\
re_notify_progress {}\n\
re_notify_progress_pos {}\n\
re_notify_duration_ms {}\n\
re_notify_max_visible {}\n\
re_notify_width {}\n\
re_notify_font_size {}\n\
re_notify_rounding {}\n\
re_notify_offset_y {}\n\
re_notify_gap {}\n\
re_notify_bg_color {}\n\
re_notify_bg_alpha {}\n\
re_notify_text_color {}\n\
re_notify_text_alpha {}\n\
re_hud_last_notify {}\n\
re_hud_last_notify_others {}\n\
re_hud_last_notify_team_only {}\n\
re_hud_last_notify_ignore_dummy {}\n\
re_hud_last_notify_text \"{}\"\n\
re_hud_last_notify_size {}\n\
re_hud_last_notify_text_color {}\n\
re_hud_last_notify_bg_color {}\n\
re_hud_last_notify_bg_alpha {}\n\
re_hud_last_notify_offset_x {}\n\
re_hud_last_notify_offset_y {}\n\
re_notify_last_alive {}\n\
re_notify_last_alive_others {}\n\
re_notify_last_alive_team_only {}\n\
re_notify_last_alive_ignore_dummy {}\n\
re_floating_chat {}\n\
re_floating_chat_self {}\n\
re_floating_chat_replace_emote {}\n\
re_floating_chat_status_dots_only {}\n\
re_floating_chat_duration {}\n\
re_floating_chat_max_count {}\n\
re_floating_chat_anim {}\n\
re_floating_chat_width {}\n\
re_floating_chat_font_size {}\n\
re_floating_chat_padding {}\n\
re_floating_chat_rounding {}\n\
re_floating_chat_gap {}\n\
re_floating_chat_offset_y {}\n\
re_floating_chat_bg_color {}\n\
re_floating_chat_bg_alpha {}\n\
re_floating_chat_text_alpha {}\n\
re_floating_chat_self_alpha {}\n\
re_nameplate_menu_icon {}\n\
re_hide_menu_status {}\n\
re_hide_chat_status {}\n\
re_hide_chat_status_commands_only {}\n\
re_menu_tee_cursor {}\n\
re_menu_anim_hover {}\n\
re_menu_anim_settings {}\n\
re_menu_anim_other {}\n\
re_menu_ui_sounds {}\n\
re_menu_ui_sound_hover {}\n\
re_menu_ui_sound_button {}\n\
re_menu_ui_sound_checkbox {}\n\
re_menu_ui_sound_slider {}\n\
re_menu_ui_sound_open {}\n\
re_menu_ui_sound_close {}\n\
re_menu_ui_sound_focus {}\n\
re_menu_ui_sound_tab {}\n\
re_unpause_on_move {}\n\
re_unpause_on_move_only_frozen {}\n\
re_close_chat_on_move {}\n\
re_close_chat_on_move_only_frozen {}\n\
re_close_menu_on_move {}\n\
re_close_menu_on_move_only_frozen {}\n\
re_camera_drift {}\n\
re_camera_drift_amount {}\n\
re_camera_drift_smoothness {}\n\
re_camera_drift_reverse {}\n\
re_dynamic_fov {}\n\
re_dynamic_fov_amount {}\n\
re_dynamic_fov_smoothness {}\n\
re_cinematic_camera {}\n\
re_cinematic_camera_smoothness {}\n\
re_smooth_spec_transition {}\n\
re_smooth_spec_transition_smoothness {}\n\
re_smooth_death_transition {}\n\
re_smooth_death_transition_smoothness {}\n\
re_smooth_dummy_transition {}\n\
re_smooth_dummy_transition_smoothness {}\n\
re_smooth_zoom {}\n\
re_smooth_zoom_smoothness {}\n\
re_zoom_instant_reverse {}\n\
re_keep_failed_vote_reason {}\n\
re_vote_queue {}\n\
re_desktop_notify {}\n\
re_desktop_notify_mention {}\n\
re_desktop_notify_vote {}\n\
re_desktop_notify_alert {}\n\
re_desktop_notify_hooked {}\n\
re_desktop_notify_moved {}\n\
re_desktop_notify_finish {}\n\
re_desktop_notify_friend_join {}\n\
re_desktop_notify_freeze_alone {}\n\
re_auto_reply_tabbed {}\n\
re_auto_reply_tabbed_text \"{}\"\n\
re_auto_reply_muted {}\n\
re_auto_reply_muted_text \"{}\"\n\
re_mention_bubbles {}\n\
re_mention_bubbles_size {}\n\
re_mention_bubbles_x {}\n\
re_mention_bubbles_y {}\n\
re_mention_bubbles_duration {}\n\
re_mention_bubbles_hide_in_floating_chat {}\n\
re_scoreboard_show_muted {}\n\
re_chat_log_muted {}\n\
re_chat_filter {}\n\
re_chat_filter_char {}\n\
re_chat_filter_whole_words {}\n\
re_chat_filter_console {}\n\
re_chat_filter_server {}\n\
re_chat_filter_names {}\n\
re_bindwheel_mode {}\n\
re_bindwheel_reset_mouse {}\n\
re_bindwheel_anim_mode {}\n\
re_bindwheel_anim_ms {}\n\
re_bindwheel_hover_scale {}\n\
re_bindwheel_hover_anim_ms {}\n\
re_bindwheel_smooth_highlight {}\n\
re_bindwheel_outer_radius {}\n\
re_bindwheel_inner_radius {}\n\
re_bindwheel_sector_gap {}\n\
re_bindwheel_dividers {}\n\
re_bindwheel_show_command {}\n\
re_bindwheel_font_size {}\n\
re_bindwheel_bg_color {}\n\
re_bindwheel_bg_alpha {}\n\
re_bindwheel_accent_color {}\n\
re_bindwheel_accent_alpha {}\n\
re_bindwheel_border_color {}\n\
re_bindwheel_border_alpha {}\n\
re_bindwheel_color_preset {}\n\
re_bindwheel_color_fx {}\n\
re_bindwheel_color_fx_speed {}\n\
re_block_pause_in_air {}\n\
re_block_pause_allow_wall_hook {}\n\
re_block_pause_allow_solid_below {}\n\
re_block_pause_allow_frozen {}\n\
re_block_pause_disallow_on_players {}\n\
re_block_pause_notify {}\n\
re_block_chat_in_air {}\n\
re_block_chat_allow_wall_hook {}\n\
re_block_chat_allow_solid_below {}\n\
re_block_chat_allow_frozen {}\n\
re_block_chat_disallow_on_players {}\n\
re_block_chat_notify {}\n\
re_frozen_hammer_icon {}\n\
re_frozen_hammer_scope {}\n\
re_frozen_hammer_size {}\n\
re_frozen_hammer_alpha {}\n\
re_frozen_keep_skin {}\n\
re_frozen_show_weapon {}\n\
re_frozen_skin_filter {}\n\
re_frozen_skin_intensity {}\n\
re_frozen_skin_color {}\n\
re_frozen_skin_feet {}\n\
re_hook_wheel {}\n\
re_hook_wheel_others {}\n\
re_hook_wheel_smooth {}\n\
re_hook_wheel_smoothness {}\n\
re_hook_wheel_effects {}\n\
re_hook_wheel_endless_style {}\n\
re_hook_wheel_size {}\n\
re_hook_wheel_color {}\n\
re_hook_wheel_warning_color {}\n\
re_hook_wheel_urgent_color {}\n\
re_freeze_timer {}\n\
re_freeze_timer_size {}\n\
re_freeze_timer_colorize {}\n\
re_freeze_timer_green_tiles {}\n\
re_freeze_timer_orange_tiles {}\n\
re_freeze_timer_safe_surface {}\n\
re_freeze_timer_safe_color {}\n\
re_freeze_timer_warn_color {}\n\
re_freeze_timer_danger_color {}\n\
re_profile_skin {}\n\
re_profile_colors {}\n\
re_profile_emote {}\n\
re_profile_name {}\n\
re_profile_clan {}\n\
re_profile_flag {}\n\
re_profile_overwrite_clan_empty {}\n\
re_pet_show {}\n\
re_pet_skin \"{}\"\n\
re_pet_size {}\n\
re_pet_alpha {}\n\
re_freeze_kill {}\n\
re_freeze_kill_on_ground {}\n\
re_nameplate_finish_flag {}\n\
re_nameplate_spec_dim {}\n\
re_identity_hide {}\n\
re_identity_hide_dummy {}\n\
re_identity_hide_name {}\n\
re_identity_hide_alias \"{}\"\n\
re_identity_hide_skin {}\n\
re_identity_hide_messages {}\n\
re_identity_hide_extras {}\n\
re_auto_vote_far {}\n\
re_auto_vote_far_time {}\n\
re_auto_vote_far_tag {}\n\
re_auto_vote_far_text \"{}\"\n\
re_nameplate_gradient {}\n\
re_nameplate_gradient_clan {}\n\
re_nameplate_gradient_mode {}\n\
re_nameplate_gradient_target {}\n\
re_nameplate_gradient_animate_speed {}\n\
re_nameplate_gradient_color_count {}\n\
re_nameplate_gradient_color1 {}\n\
re_nameplate_gradient_color2 {}\n\
re_nameplate_gradient_color3 {}\n\
re_nameplate_gradient_color4 {}\n\
re_3d_particles {}\n\
re_3d_particles_only_entities {}\n\
re_3d_particles_in_menu {}\n\
re_3d_particles_type {}\n\
re_3d_particles_density {}\n\
re_3d_particles_size_max {}\n\
re_3d_particles_speed {}\n\
re_3d_particles_depth {}\n\
re_3d_particles_alpha {}\n\
re_3d_particles_push_radius {}\n\
re_3d_particles_push_strength {}\n\
re_3d_particles_collide {}\n\
re_3d_particles_view_margin {}\n\
re_3d_particles_color_mode {}\n\
re_3d_particles_color {}\n\
re_3d_particles_glow {}\n\
re_3d_particles_target {}\n\
re_3d_particles_cursor_physics {}\n\
re_laser_glow {}\n\
re_laser_glow_power {}\n\
re_laser_glow_mode {}\n\
re_laser_glow_color {}\n\
re_shotgun_glow {}\n\
re_shotgun_glow_power {}\n\
re_shotgun_glow_mode {}\n\
re_shotgun_glow_color {}\n\
re_motion_blur {}\n\
re_motion_blur_strength {}\n\
re_color_correction {}\n\
re_color_preset {}\n\
re_color_preset_strength {}\n\
re_color_brightness {}\n\
re_color_contrast {}\n\
re_color_saturation {}\n\
re_color_vibrance {}\n\
re_color_temperature {}\n\
re_color_tint {}\n\
re_color_gamma {}\n\
re_color_adaptive {}\n\
re_color_adaptive_strength {}\n\
re_cvd_enabled {}\n\
re_cvd_protanomaly {}\n\
re_cvd_protanomaly_sev {}\n\
re_cvd_deuteranomaly {}\n\
re_cvd_deuteranomaly_sev {}\n\
re_cvd_tritanomaly {}\n\
re_cvd_tritanomaly_sev {}\n\
re_cvd_protanopia {}\n\
re_cvd_protanopia_sev {}\n\
re_cvd_deuteranopia {}\n\
re_cvd_deuteranopia_sev {}\n\
re_cvd_tritanopia {}\n\
re_cvd_tritanopia_sev {}\n\
re_cvd_rod_mono {}\n\
re_cvd_rod_mono_sev {}\n\
re_cvd_bcm {}\n\
re_cvd_bcm_sev {}\n\
re_cvd_verriest1 {}\n\
re_cvd_verriest1_sev {}\n\
re_cvd_verriest2 {}\n\
re_cvd_verriest2_sev {}\n\
re_cvd_verriest3 {}\n\
re_cvd_verriest3_sev {}\n\
re_pistol_recoil {}\n\
re_pistol_recoil_strength {}\n\
re_pistol_smoke {}\n\
re_pistol_casings {}\n\
re_tee_elastic {}\n\
re_tee_elastic_strength {}\n\
re_jump_shockwave {}\n\
re_jump_shockwave_others {}\n\
re_jump_shockwave_radius {}\n\
re_jump_shockwave_strength {}\n\
re_hook_glow {}\n\
re_hook_glow_target {}\n\
re_hook_glow_color_mode {}\n\
re_hook_glow_color {}\n\
re_hook_glow_rainbow_speed {}\n\
re_hook_glow_thickness {}\n\
re_hook_glow_intensity {}\n\
re_screen_stretch {}\n\
re_screen_stretch_ratio {}\n\
re_screen_stretch_world {}\n\
re_screen_stretch_hud {}\n\
re_screen_stretch_menus {}\n",
            escape_quotes(&self.custom_font),
            self.font_size.clamp(70, 150),
            self.hammer_mode.clamp(0, 2),
            self.emote_wheel_anim_ms.clamp(0, 1000),
            self.emote_wheel_anim_mode.clamp(0, 1),
            i32::from(self.emote_wheel_hover_scale != 0),
            self.emote_wheel_hover_anim_ms.clamp(0, 1000),
            i32::from(self.nameplate_ping_circle != 0),
            self.nameplate_ping_position.clamp(0, 1),
            self.nameplate_ping_style.clamp(0, 2),
            i32::from(self.nameplate_ping_hide_ms != 0),
            i32::from(self.nameplate_country != 0),
            i32::from(self.white_feet != 0),
            i32::from(self.fast_input != 0),
            self.fast_input_amount.clamp(1, 100),
            i32::from(self.fast_input_others != 0),
            i32::from(self.fast_input_repredict_hook != 0),
            self.input_pred_mode.clamp(0, 13),
            self.input_pred_amount_ticks.clamp(0, 1000),
            self.input_f_amount.clamp(0, 5000),
            self.input_best_smoothing.clamp(0, 100),
            self.input_latency_comp.clamp(0, 50),
            self.input_pred_interp.clamp(0, 6),
            self.input_pred_interp_curve.clamp(1, 3),
            self.input_adaptive_jitter.clamp(0, 4),
            self.input_boundary_filter.clamp(0, 4),
            i32::from(self.input_split_hook != 0),
            self.input_hook_amount_ms.clamp(1, 100),
            self.input_hook_amount_ticks.clamp(0, 3000),
            i32::from(self.input_snow_hook_link != 0),
            i32::from(self.input_others_separate != 0),
            self.input_others_amount_ms.clamp(1, 100),
            self.input_others_amount_ticks.clamp(0, 1000),
            i32::from(self.input_others_only_frozen != 0),
            self.input_others_immediate.clamp(0, 2),
            i32::from(self.always_repredict != 0),
            i32::from(self.input_debounce != 0),
            i32::from(self.snap_tap != 0),
            self.snap_tap_delay_ms.clamp(0, 200),
            i32::from(self.micro_tap != 0),
            self.micro_tap_condition.clamp(0, 2),
            self.micro_tap_ticks.clamp(1, 5),
            i32::from(self.auto_margin != 0),
            i32::from(self.fast_map_download != 0),
            self.fast_map_download_window.clamp(10, 500),
            i32::from(self.predict_ddnet_teleport != 0),
            i32::from(self.predict_tele_to_death != 0),
            i32::from(self.predict_death_tiles != 0),
            i32::from(self.predict_others_effects != 0),
            i32::from(self.predict_grenade_gores_tele != 0),
            i32::from(self.predict_vanilla_hammer_fix != 0),
            i32::from(self.gores_mode != 0),
            self.gores_return_delay_ms.clamp(0, 500),
            i32::from(self.gores_buffer != 0),
            i32::from(self.gores_hud_hammer != 0),
            i32::from(self.gores_notify_hammer != 0),
            self.gores_notify_hammer_ms.clamp(50, 2000),
            self.hud_weapon_anim.clamp(0, 2),
            i32::from(self.remove_anti != 0),
            self.remove_anti_ticks.clamp(0, 20),
            self.remove_anti_delay_ticks.clamp(5, 150),
            i32::from(self.unpred_others_in_freeze != 0),
            i32::from(self.pred_margin_in_freeze != 0),
            self.pred_margin_in_freeze_amount.clamp(0, 2000),
            i32::from(self.antiping_improved != 0),
            i32::from(self.antiping_stable_direction != 0),
            i32::from(self.antiping_negative_buffer != 0),
            self.antiping_uncertainty_scale.clamp(25, 400),
            i32::from(self.hide_join_motd != 0),
            i32::from(self.scoreboard_always_cursor != 0),
            i32::from(self.auto_select_hammer != 0),
            i32::from(self.chat_strip_server_prefix != 0),
            i32::from(self.chat_strip_echo_dash != 0),
            i32::from(self.chat_hide_ids != 0),
            self.chat_bubble_gap.clamp(0, 6),
            self.chat_bubble_rounding.clamp(0, 100),
            i32::from(self.chat_bubble_custom_opacity != 0),
            self.chat_bubble_opacity.clamp(0, 100),
            i32::from(self.chat_accent_stripe != 0),
            i32::from(self.chat_actions != 0),
            i32::from(self.chat_text_select != 0),
            i32::from(self.chat_multi_select != 0),
            i32::from(self.chat_player_picker != 0),
            i32::from(self.chat_command_hints != 0),
            i32::from(self.chat_fix_layout != 0),
            i32::from(self.chat_show_layout != 0),
            i32::from(self.chat_save_draft != 0),
            i32::from(self.chat_draft_share_modes != 0),
            self.chat_draft_reset_secs.clamp(0, 3600),
            i32::from(self.chat_draft_saved_notify != 0),
            i32::from(self.chat_draft_reset_notify != 0),
            i32::from(self.chat_scroll != 0),
            self.chat_scrollbar_side.clamp(0, 1),
            i32::from(self.chat_anim_open != 0),
            i32::from(self.chat_anim_messages != 0),
            i32::from(self.chat_anim_typing != 0),
            i32::from(self.chat_anim_cursor != 0),
            self.chat_translate_provider.clamp(0, 1),
            escape_quotes(if self.chat_translate_target.is_empty() {
                DEFAULT_TRANSLATE_TARGET
            } else {
                &self.chat_translate_target
            }),
            escape_quotes(&self.chat_translate_cmd),
            i32::from(self.chat_translate_instant != 0),
            escape_quotes(&self.chat_translate_libre_url),
            escape_quotes(&self.chat_translate_libre_key),
            i32::from(self.jump_height != 0),
            self.jump_height_color & 0x00FF_FFFF,
            self.jump_height_size.clamp(0, 20),
            self.jump_height_alpha.clamp(0, 100),
            i32::from(self.jump_height_ceiling_stop != 0),
            i32::from(self.jump_height_hide_no_jump != 0),
            i32::from(self.info_panel != 0),
            self.info_panel_anchor.clamp(0, 2),
            self.info_panel_offset_y.clamp(-150, 150),
            self.info_panel_width.clamp(55, 140),
            self.info_panel_fit_width.clamp(0, 2),
            self.info_panel_font_size.clamp(45, 100),
            self.info_panel_rounding.clamp(0, 10),
            self.info_panel_bg_color & 0x00FF_FFFF,
            self.info_panel_bg_alpha.clamp(0, 100),
            self.info_panel_text_color & 0x00FF_FFFF,
            self.info_panel_text_alpha.clamp(0, 100),
            self.info_panel_label_color & 0x00FF_FFFF,
            i32::from(self.info_panel_accent != 0),
            self.info_panel_accent_color & 0x00FF_FFFF,
            self.info_panel_labels.clamp(0, 2),
            i32::from(self.info_panel_icons != 0),
            self.info_panel_icons_position.clamp(0, 1),
            i32::from(self.info_panel_dividers != 0),
            self.info_panel_compact.clamp(0, 1),
            i32::from(self.info_panel_dynamic_colors != 0),
            i32::from(self.info_panel_12h != 0),
            i32::from(self.info_panel_seconds != 0),
            i32::from(self.info_panel_timezone != 0),
            self.info_panel_timezone_format.clamp(0, 1),
            i32::from(self.info_panel_ping_ms != 0),
            i32::from(self.info_panel_pred_ms != 0),
            i32::from(self.info_panel_fps_cur != 0),
            i32::from(self.info_panel_fps_avg != 0),
            i32::from(self.info_panel_fps_max != 0),
            escape_quotes(&normalize_info_panel_order(&self.info_panel_order)),
            i32::from(self.info_panel_show_local_time != 0),
            i32::from(self.info_panel_show_race_time != 0),
            i32::from(self.info_panel_show_fps != 0),
            i32::from(self.info_panel_show_ping != 0),
            i32::from(self.info_panel_show_prediction != 0),
            i32::from(self.info_panel_show_position != 0),
            i32::from(self.info_panel_show_velocity != 0),
            i32::from(self.info_panel_show_angle != 0),
            i32::from(self.info_panel_show_zoom != 0),
            i32::from(self.frozen_tees != 0),
            self.frozen_tees_layout.clamp(0, 2),
            i32::from(self.frozen_tees_skins != 0),
            i32::from(self.frozen_tees_team_only != 0),
            self.frozen_tees_text.clamp(0, 2),
            self.frozen_tees_size.clamp(8, 27),
            self.frozen_tees_max_rows.clamp(1, 6),
            i32::from(self.outline != 0),
            i32::from(self.outline_entities != 0),
            i32::from(self.outline_solid != 0),
            self.outline_width_solid.clamp(1, 16),
            self.outline_color_solid,
            i32::from(self.outline_freeze != 0),
            self.outline_width_freeze.clamp(1, 16),
            self.outline_color_freeze,
            i32::from(self.outline_unfreeze != 0),
            self.outline_width_unfreeze.clamp(1, 16),
            self.outline_color_unfreeze,
            i32::from(self.outline_kill != 0),
            self.outline_width_kill.clamp(1, 16),
            self.outline_color_kill,
            i32::from(self.outline_tele != 0),
            self.outline_width_tele.clamp(1, 16),
            self.outline_color_tele,
            i32::from(self.rgb_tees != 0),
            i32::from(self.rgb_weapons != 0),
            i32::from(self.rgb_hook != 0),
            i32::from(self.rgb_others != 0),
            self.rgb_mode.clamp(0, 3),
            self.rgb_speed.clamp(0, 1000),
            i32::from(self.tee_tail != 0),
            i32::from(self.tee_tail_others != 0),
            i32::from(self.tee_tail_fade != 0),
            i32::from(self.tee_tail_taper != 0),
            self.tee_tail_color_mode.clamp(0, 3),
            self.tee_tail_style.clamp(0, 6),
            self.tee_tail_sparkle_density.clamp(1, 8),
            self.tee_tail_sparkle_size.clamp(50, 250),
            self.tee_tail_sparkle_spread.clamp(20, 250),
            self.tee_tail_sparkle_speed.clamp(0, 300),
            self.tee_tail_helix_count.clamp(2, 4),
            self.tee_tail_color & 0x00FF_FFFF,
            self.tee_tail_width.clamp(0, 20),
            self.tee_tail_length.clamp(5, 200),
            self.tee_tail_alpha.clamp(1, 100),
            self.bg_draw_color & 0x00FF_FFFF,
            self.bg_draw_width.clamp(1, 50),
            self.bg_draw_fade_time.clamp(0, 600),
            self.bg_draw_max_items.clamp(0, 2048),
            i32::from(self.player_indicator != 0),
            i32::from(self.player_indicator_freeze_only != 0),
            i32::from(self.player_indicator_team_only != 0),
            i32::from(self.player_indicator_hide_visible != 0),
            i32::from(self.player_indicator_tees != 0),
            self.player_indicator_radius.clamp(1, 16),
            self.player_indicator_opacity.clamp(0, 100),
            i32::from(self.player_indicator_var_dist != 0),
            self.player_indicator_offset.clamp(16, 200),
            self.player_indicator_offset_max.clamp(16, 200),
            self.player_indicator_max_dist.clamp(500, 7000),
            self.player_indicator_alive_color & 0x00FF_FFFF,
            self.player_indicator_freeze_color & 0x00FF_FFFF,
            self.player_indicator_saved_color & 0x00FF_FFFF,
            i32::from(self.player_indicator_smooth != 0),
            i32::from(self.player_indicator_trail != 0),
            i32::from(self.player_indicator_events != 0),
            i32::from(self.hammer_hit != 0),
            self.hammer_hit_style.clamp(0, 5),
            self.hammer_hit_color_mode.clamp(0, 2),
            self.hammer_hit_color & 0x00FF_FFFF,
            self.hammer_hit_size.clamp(50, 200),
            i32::from(self.detailed_votes_counts != 0),
            i32::from(self.detailed_votes_bar != 0),
            i32::from(self.notify_center != 0),
            i32::from(self.notify_finish != 0),
            i32::from(self.notify_kill != 0),
            i32::from(self.notify_friend_join != 0),
            i32::from(self.notify_friend_leave != 0),
            i32::from(self.notify_friend_death != 0),
            i32::from(self.notify_pause_move != 0),
            i32::from(self.notify_pause_pushed != 0),
            self.notify_pause_delay_ms.clamp(0, 2000),
            i32::from(self.notify_icons != 0),
            self.notify_anim.clamp(0, 3),
            i32::from(self.notify_accent != 0),
            self.notify_accent_side.clamp(0, 1),
            i32::from(self.notify_progress != 0),
            self.notify_progress_pos.clamp(0, 1),
            self.notify_duration_ms.clamp(1500, 10000),
            self.notify_max_visible.clamp(1, 8),
            self.notify_width.clamp(80, 180),
            self.notify_font_size.clamp(45, 100),
            self.notify_rounding.clamp(0, 12),
            self.notify_offset_y.clamp(-20, 120),
            self.notify_gap.clamp(0, 10),
            self.notify_bg_color & 0x00FF_FFFF,
            self.notify_bg_alpha.clamp(0, 100),
            self.notify_text_color & 0x00FF_FFFF,
            self.notify_text_alpha.clamp(0, 100),
            i32::from(self.hud_last_notify != 0),
            i32::from(self.hud_last_notify_others != 0),
            i32::from(self.hud_last_notify_team_only != 0),
            i32::from(self.hud_last_notify_ignore_dummy != 0),
            escape_quotes(if self.hud_last_notify_text.trim().is_empty() {
                DEFAULT_LAST_NOTIFY_TEXT
            } else {
                &self.hud_last_notify_text
            }),
            self.hud_last_notify_size.clamp(5, 24),
            self.hud_last_notify_text_color & 0x00FF_FFFF,
            self.hud_last_notify_bg_color & 0x00FF_FFFF,
            self.hud_last_notify_bg_alpha.clamp(0, 100),
            self.hud_last_notify_offset_x.clamp(-250, 250),
            self.hud_last_notify_offset_y.clamp(-50, 250),
            i32::from(self.notify_last_alive != 0),
            i32::from(self.notify_last_alive_others != 0),
            i32::from(self.notify_last_alive_team_only != 0),
            i32::from(self.notify_last_alive_ignore_dummy != 0),
            i32::from(self.floating_chat != 0),
            i32::from(self.floating_chat_self != 0),
            i32::from(self.floating_chat_replace_emote != 0),
            i32::from(self.floating_chat_status_dots_only != 0),
            self.floating_chat_duration.clamp(1, 30),
            self.floating_chat_max_count.clamp(1, 6),
            self.floating_chat_anim.clamp(0, 3),
            self.floating_chat_width.clamp(120, 500),
            self.floating_chat_font_size.clamp(12, 40),
            self.floating_chat_padding.clamp(2, 16),
            self.floating_chat_rounding.clamp(0, 10),
            self.floating_chat_gap.clamp(0, 16),
            self.floating_chat_offset_y.clamp(0, 60),
            self.floating_chat_bg_color & 0x00FF_FFFF,
            self.floating_chat_bg_alpha.clamp(0, 100),
            self.floating_chat_text_alpha.clamp(10, 100),
            self.floating_chat_self_alpha.clamp(15, 95),
            i32::from(self.nameplate_menu_icon != 0),
            i32::from(self.hide_menu_status != 0),
            i32::from(self.hide_chat_status != 0),
            i32::from(self.hide_chat_status_commands_only != 0),
            i32::from(self.menu_tee_cursor != 0),
            i32::from(self.menu_anim_hover != 0),
            i32::from(self.menu_anim_settings != 0),
            i32::from(self.menu_anim_other != 0),
            i32::from(self.menu_ui_sounds != 0),
            self.menu_ui_sound_hover.clamp(0, UI_SOUND_MAX_INDEX),
            self.menu_ui_sound_button.clamp(0, UI_SOUND_MAX_INDEX),
            self.menu_ui_sound_checkbox.clamp(0, UI_SOUND_MAX_INDEX),
            self.menu_ui_sound_slider.clamp(0, UI_SOUND_MAX_INDEX),
            self.menu_ui_sound_open.clamp(0, UI_SOUND_MAX_INDEX),
            self.menu_ui_sound_close.clamp(0, UI_SOUND_MAX_INDEX),
            self.menu_ui_sound_focus.clamp(0, UI_SOUND_MAX_INDEX),
            self.menu_ui_sound_tab.clamp(0, UI_SOUND_MAX_INDEX),
            i32::from(self.unpause_on_move != 0),
            i32::from(self.unpause_on_move_only_frozen != 0),
            i32::from(self.close_chat_on_move != 0),
            i32::from(self.close_chat_on_move_only_frozen != 0),
            i32::from(self.close_menu_on_move != 0),
            i32::from(self.close_menu_on_move_only_frozen != 0),
            i32::from(self.camera_drift != 0),
            self.camera_drift_amount.clamp(0, 200),
            self.camera_drift_smoothness.clamp(0, 100),
            i32::from(self.camera_drift_reverse != 0),
            i32::from(self.dynamic_fov != 0),
            self.dynamic_fov_amount.clamp(0, 200),
            self.dynamic_fov_smoothness.clamp(0, 100),
            i32::from(self.cinematic_camera != 0),
            self.cinematic_camera_smoothness.clamp(0, 100),
            i32::from(self.smooth_spec_transition != 0),
            self.smooth_spec_transition_smoothness.clamp(10, 100),
            i32::from(self.smooth_death_transition != 0),
            self.smooth_death_transition_smoothness.clamp(10, 100),
            i32::from(self.smooth_dummy_transition != 0),
            self.smooth_dummy_transition_smoothness.clamp(10, 100),
            i32::from(self.smooth_zoom != 0),
            self.smooth_zoom_smoothness.clamp(0, 100),
            i32::from(self.zoom_instant_reverse != 0),
            i32::from(self.keep_failed_vote_reason != 0),
            i32::from(self.vote_queue != 0),
            i32::from(self.desktop_notify != 0),
            i32::from(self.desktop_notify_mention != 0),
            i32::from(self.desktop_notify_vote != 0),
            i32::from(self.desktop_notify_alert != 0),
            i32::from(self.desktop_notify_hooked != 0),
            i32::from(self.desktop_notify_moved != 0),
            i32::from(self.desktop_notify_finish != 0),
            i32::from(self.desktop_notify_friend_join != 0),
            i32::from(self.desktop_notify_freeze_alone != 0),
            i32::from(self.auto_reply_tabbed != 0),
            escape_quotes(if self.auto_reply_tabbed_text.trim().is_empty() {
                DEFAULT_AUTO_REPLY_TABBED_TEXT
            } else {
                &self.auto_reply_tabbed_text
            }),
            i32::from(self.auto_reply_muted != 0),
            escape_quotes(if self.auto_reply_muted_text.trim().is_empty() {
                DEFAULT_AUTO_REPLY_MUTED_TEXT
            } else {
                &self.auto_reply_muted_text
            }),
            i32::from(self.mention_bubbles != 0),
            self.mention_bubbles_size.clamp(6, 30),
            self.mention_bubbles_x.clamp(0, 100),
            self.mention_bubbles_y.clamp(0, 100),
            self.mention_bubbles_duration.clamp(1, 15),
            i32::from(self.mention_bubbles_hide_in_floating_chat != 0),
            i32::from(self.scoreboard_show_muted != 0),
            i32::from(self.chat_log_muted != 0),
            i32::from(self.chat_filter != 0),
            self.chat_filter_char.clamp(0, 1),
            i32::from(self.chat_filter_whole_words != 0),
            i32::from(self.chat_filter_console != 0),
            i32::from(self.chat_filter_server != 0),
            i32::from(self.chat_filter_names != 0),
            self.bindwheel_mode.clamp(0, 1),
            i32::from(self.bindwheel_reset_mouse != 0),
            self.bindwheel_anim_mode.clamp(0, 3),
            self.bindwheel_anim_ms.clamp(0, 1000),
            i32::from(self.bindwheel_hover_scale != 0),
            self.bindwheel_hover_anim_ms.clamp(0, 1000),
            i32::from(self.bindwheel_smooth_highlight != 0),
            self.bindwheel_outer_radius.clamp(130, 280),
            self.bindwheel_inner_radius.clamp(35, 140),
            self.bindwheel_sector_gap.clamp(0, 12),
            i32::from(self.bindwheel_dividers != 0),
            i32::from(self.bindwheel_show_command != 0),
            self.bindwheel_font_size.clamp(8, 24),
            self.bindwheel_bg_color & 0x00FF_FFFF,
            self.bindwheel_bg_alpha.clamp(0, 100),
            self.bindwheel_accent_color & 0x00FF_FFFF,
            self.bindwheel_accent_alpha.clamp(0, 100),
            self.bindwheel_border_color & 0x00FF_FFFF,
            self.bindwheel_border_alpha.clamp(0, 100),
            self.bindwheel_color_preset.clamp(0, 5),
            self.bindwheel_color_fx.clamp(0, 3),
            self.bindwheel_color_fx_speed.clamp(10, 300),
            i32::from(self.block_pause_in_air != 0),
            i32::from(self.block_pause_allow_wall_hook != 0),
            i32::from(self.block_pause_allow_solid_below != 0),
            i32::from(self.block_pause_allow_frozen != 0),
            i32::from(self.block_pause_disallow_on_players != 0),
            i32::from(self.block_pause_notify != 0),
            i32::from(self.block_chat_in_air != 0),
            i32::from(self.block_chat_allow_wall_hook != 0),
            i32::from(self.block_chat_allow_solid_below != 0),
            i32::from(self.block_chat_allow_frozen != 0),
            i32::from(self.block_chat_disallow_on_players != 0),
            i32::from(self.block_chat_notify != 0),
            i32::from(self.frozen_hammer_icon != 0),
            self.frozen_hammer_scope.clamp(0, 2),
            self.frozen_hammer_size.clamp(40, 150),
            self.frozen_hammer_alpha.clamp(20, 100),
            i32::from(self.frozen_keep_skin != 0),
            i32::from(self.frozen_show_weapon != 0),
            self.frozen_skin_filter.clamp(0, 4),
            self.frozen_skin_intensity.clamp(0, 100),
            self.frozen_skin_color & 0x00FF_FFFF,
            i32::from(self.frozen_skin_feet != 0),
            i32::from(self.hook_wheel != 0),
            i32::from(self.hook_wheel_others != 0),
            i32::from(self.hook_wheel_smooth != 0),
            self.hook_wheel_smoothness.clamp(10, 95),
            i32::from(self.hook_wheel_effects != 0),
            self.hook_wheel_endless_style.clamp(0, 1),
            self.hook_wheel_size.clamp(50, 200),
            self.hook_wheel_color & 0x00FF_FFFF,
            self.hook_wheel_warning_color & 0x00FF_FFFF,
            self.hook_wheel_urgent_color & 0x00FF_FFFF,
            i32::from(self.freeze_timer != 0),
            self.freeze_timer_size.clamp(7, 22),
            i32::from(self.freeze_timer_colorize != 0),
            self.freeze_timer_green_tiles.clamp(1, 10),
            self.freeze_timer_orange_tiles.clamp(0, 5),
            i32::from(self.freeze_timer_safe_surface != 0),
            self.freeze_timer_safe_color & 0x00FF_FFFF,
            self.freeze_timer_warn_color & 0x00FF_FFFF,
            self.freeze_timer_danger_color & 0x00FF_FFFF,
            i32::from(self.profile_skin != 0),
            i32::from(self.profile_colors != 0),
            i32::from(self.profile_emote != 0),
            i32::from(self.profile_name != 0),
            i32::from(self.profile_clan != 0),
            i32::from(self.profile_flag != 0),
            i32::from(self.profile_overwrite_clan_with_empty != 0),
            i32::from(self.pet_show != 0),
            escape_quotes(&self.pet_skin),
            self.pet_size.clamp(10, 500),
            self.pet_alpha.clamp(10, 100),
            i32::from(self.freeze_kill != 0),
            i32::from(self.freeze_kill_on_ground != 0),
            i32::from(self.nameplate_finish_flag != 0),
            i32::from(self.nameplate_spec_dim != 0),
            i32::from(self.identity_hide != 0),
            i32::from(self.identity_hide_dummy != 0),
            i32::from(self.identity_hide_name != 0),
            escape_quotes(&self.identity_hide_alias),
            i32::from(self.identity_hide_skin != 0),
            i32::from(self.identity_hide_messages != 0),
            i32::from(self.identity_hide_extras != 0),
            i32::from(self.auto_vote_far != 0),
            self.auto_vote_far_time.clamp(1, 60),
            i32::from(self.auto_vote_far_tag != 0),
            escape_quotes(&self.auto_vote_far_text),
            i32::from(self.nameplate_gradient != 0),
            i32::from(self.nameplate_gradient_clan != 0),
            self.nameplate_gradient_mode.clamp(0, 2),
            self.nameplate_gradient_target.clamp(0, 2),
            self.nameplate_gradient_animate_speed.clamp(0, 100),
            self.nameplate_gradient_color_count.clamp(2, 4),
            self.nameplate_gradient_color1 & 0x00FF_FFFF,
            self.nameplate_gradient_color2 & 0x00FF_FFFF,
            self.nameplate_gradient_color3 & 0x00FF_FFFF,
            self.nameplate_gradient_color4 & 0x00FF_FFFF,
            i32::from(self.particles_3d != 0),
            i32::from(self.particles_3d_only_entities != 0),
            i32::from(self.particles_3d_in_menu != 0),
            self.particles_3d_type.clamp(0, 3),
            self.particles_3d_density.clamp(1, 600),
            self.particles_3d_size_max.clamp(2, 200),
            self.particles_3d_speed.clamp(1, 500),
            self.particles_3d_depth.clamp(10, 1000),
            self.particles_3d_alpha.clamp(1, 100),
            self.particles_3d_push_radius.clamp(0, 1000),
            self.particles_3d_push_strength.clamp(0, 2000),
            i32::from(self.particles_3d_collide != 0),
            self.particles_3d_view_margin.clamp(0, 1000),
            self.particles_3d_color_mode.clamp(0, 1),
            self.particles_3d_color & 0x00FF_FFFF,
            i32::from(self.particles_3d_glow != 0),
            self.particles_3d_target.clamp(0, 3),
            i32::from(self.particles_3d_cursor_physics != 0),
            i32::from(self.laser_glow != 0),
            self.laser_glow_power.clamp(0, 100),
            self.laser_glow_mode.clamp(0, 3),
            self.laser_glow_color & 0x00FF_FFFF,
            i32::from(self.shotgun_glow != 0),
            self.shotgun_glow_power.clamp(0, 100),
            self.shotgun_glow_mode.clamp(0, 3),
            self.shotgun_glow_color & 0x00FF_FFFF,
            i32::from(self.motion_blur != 0),
            self.motion_blur_strength.clamp(0, 95),
            i32::from(self.color_correction != 0),
            self.color_preset.clamp(0, 10),
            self.color_preset_strength.clamp(0, 100),
            self.color_brightness.clamp(-50, 50),
            self.color_contrast.clamp(50, 200),
            self.color_saturation.clamp(0, 200),
            self.color_vibrance.clamp(-100, 100),
            self.color_temperature.clamp(-100, 100),
            self.color_tint.clamp(-100, 100),
            self.color_gamma.clamp(50, 200),
            i32::from(self.color_adaptive != 0),
            self.color_adaptive_strength.clamp(0, 100),
            i32::from(self.cvd_enabled != 0),
            i32::from(self.cvd_protanomaly != 0),
            self.cvd_protanomaly_sev.clamp(10, 100),
            i32::from(self.cvd_deuteranomaly != 0),
            self.cvd_deuteranomaly_sev.clamp(10, 100),
            i32::from(self.cvd_tritanomaly != 0),
            self.cvd_tritanomaly_sev.clamp(10, 100),
            i32::from(self.cvd_protanopia != 0),
            self.cvd_protanopia_sev.clamp(10, 100),
            i32::from(self.cvd_deuteranopia != 0),
            self.cvd_deuteranopia_sev.clamp(10, 100),
            i32::from(self.cvd_tritanopia != 0),
            self.cvd_tritanopia_sev.clamp(10, 100),
            i32::from(self.cvd_rod_mono != 0),
            self.cvd_rod_mono_sev.clamp(10, 100),
            i32::from(self.cvd_bcm != 0),
            self.cvd_bcm_sev.clamp(10, 100),
            i32::from(self.cvd_verriest1 != 0),
            self.cvd_verriest1_sev.clamp(10, 100),
            i32::from(self.cvd_verriest2 != 0),
            self.cvd_verriest2_sev.clamp(10, 100),
            i32::from(self.cvd_verriest3 != 0),
            self.cvd_verriest3_sev.clamp(10, 100),
            i32::from(self.pistol_recoil != 0),
            self.pistol_recoil_strength.clamp(25, 250),
            i32::from(self.pistol_smoke != 0),
            i32::from(self.pistol_casings != 0),
            i32::from(self.tee_elastic != 0),
            self.tee_elastic_strength.clamp(20, 200),
            i32::from(self.jump_shockwave != 0),
            i32::from(self.jump_shockwave_others != 0),
            self.jump_shockwave_radius.clamp(10, 45),
            self.jump_shockwave_strength.clamp(10, 200),
            i32::from(self.hook_glow != 0),
            self.hook_glow_target.clamp(0, 1),
            self.hook_glow_color_mode.clamp(0, 3),
            self.hook_glow_color & 0x00FF_FFFF,
            self.hook_glow_rainbow_speed.clamp(10, 200),
            self.hook_glow_thickness.clamp(2, 18),
            self.hook_glow_intensity.clamp(10, 200),
            self.screen_stretch.clamp(0, 7),
            self.screen_stretch_ratio.clamp(50, 300),
            i32::from(self.screen_stretch_world != 0),
            i32::from(self.screen_stretch_hud != 0),
            i32::from(self.screen_stretch_menus != 0),
        );
        for profile in self.profiles.iter().take(MAX_PROFILES) {
            out.push_str(&profile.to_cfg_line(escape_quotes));
            out.push('\n');
        }
        for (bind_key, bind_cmd) in &self.extented_binds {
            out.push_str("bind ");
            out.push_str(bind_key);
            out.push_str(" \"");
            out.push_str(&escape_quotes(bind_cmd));
            out.push_str("\"\n");
        }
        for entry in self.bindwheel_binds.iter().take(MAX_BINDWHEEL_BINDS) {
            out.push_str("bindwheel \"");
            out.push_str(&escape_quotes(&entry.name));
            out.push_str("\" \"");
            out.push_str(&escape_quotes(&entry.command));
            out.push('"');
            if let Some(color) = entry.color {
                out.push(' ');
                out.push_str(&(color & 0x00FF_FFFF).to_string());
            } else if entry.hide_command {
                out.push_str(" -");
            }
            if entry.hide_command {
                out.push_str(" 1");
            }
            out.push('\n');
        }
        out
    }

    fn translate_text_field_mut(&mut self, canonical: &str) -> Option<&mut String> {
        match canonical {
            "re_chat_translate_target" => Some(&mut self.chat_translate_target),
            "re_chat_translate_cmd" => Some(&mut self.chat_translate_cmd),
            "re_chat_translate_libre_url" => Some(&mut self.chat_translate_libre_url),
            "re_chat_translate_libre_key" => Some(&mut self.chat_translate_libre_key),
            "re_hud_last_notify_text" => Some(&mut self.hud_last_notify_text),
            "re_auto_reply_tabbed_text" => Some(&mut self.auto_reply_tabbed_text),
            "re_auto_reply_muted_text" => Some(&mut self.auto_reply_muted_text),
            "re_pet_skin" => Some(&mut self.pet_skin),
            "re_identity_hide_alias" => Some(&mut self.identity_hide_alias),
            "re_auto_vote_far_text" => Some(&mut self.auto_vote_far_text),
            _ => None,
        }
    }

    fn color_field_mut(&mut self, canonical: &str) -> Option<(&mut u32, bool)> {
        match canonical {
            "re_jump_height_color" => Some((&mut self.jump_height_color, false)),
            "re_info_panel_bg_color" => Some((&mut self.info_panel_bg_color, false)),
            "re_info_panel_text_color" => Some((&mut self.info_panel_text_color, false)),
            "re_info_panel_label_color" => Some((&mut self.info_panel_label_color, false)),
            "re_info_panel_accent_color" => Some((&mut self.info_panel_accent_color, false)),
            "re_notify_bg_color" => Some((&mut self.notify_bg_color, false)),
            "re_notify_text_color" => Some((&mut self.notify_text_color, false)),
            "re_hud_last_notify_text_color" => Some((&mut self.hud_last_notify_text_color, false)),
            "re_hud_last_notify_bg_color" => Some((&mut self.hud_last_notify_bg_color, false)),
            "re_floating_chat_bg_color" => Some((&mut self.floating_chat_bg_color, false)),
            "re_outline_color_solid" => Some((&mut self.outline_color_solid, true)),
            "re_outline_color_freeze" => Some((&mut self.outline_color_freeze, true)),
            "re_outline_color_unfreeze" => Some((&mut self.outline_color_unfreeze, true)),
            "re_outline_color_kill" => Some((&mut self.outline_color_kill, true)),
            "re_outline_color_tele" => Some((&mut self.outline_color_tele, true)),
            "re_tee_tail_color" => Some((&mut self.tee_tail_color, false)),
            "re_bg_draw_color" => Some((&mut self.bg_draw_color, false)),
            "re_hammer_hit_color" => Some((&mut self.hammer_hit_color, false)),
            "re_player_indicator_alive_color" => {
                Some((&mut self.player_indicator_alive_color, false))
            }
            "re_player_indicator_freeze_color" => {
                Some((&mut self.player_indicator_freeze_color, false))
            }
            "re_player_indicator_saved_color" => {
                Some((&mut self.player_indicator_saved_color, false))
            }
            "re_bindwheel_bg_color" => Some((&mut self.bindwheel_bg_color, false)),
            "re_bindwheel_accent_color" => Some((&mut self.bindwheel_accent_color, false)),
            "re_bindwheel_border_color" => Some((&mut self.bindwheel_border_color, false)),
            "re_frozen_skin_color" => Some((&mut self.frozen_skin_color, false)),
            "re_hook_wheel_color" => Some((&mut self.hook_wheel_color, false)),
            "re_hook_wheel_warning_color" => Some((&mut self.hook_wheel_warning_color, false)),
            "re_hook_wheel_urgent_color" => Some((&mut self.hook_wheel_urgent_color, false)),
            "re_freeze_timer_safe_color" => Some((&mut self.freeze_timer_safe_color, false)),
            "re_freeze_timer_warn_color" => Some((&mut self.freeze_timer_warn_color, false)),
            "re_freeze_timer_danger_color" => Some((&mut self.freeze_timer_danger_color, false)),
            "re_nameplate_gradient_color1" => Some((&mut self.nameplate_gradient_color1, false)),
            "re_nameplate_gradient_color2" => Some((&mut self.nameplate_gradient_color2, false)),
            "re_nameplate_gradient_color3" => Some((&mut self.nameplate_gradient_color3, false)),
            "re_nameplate_gradient_color4" => Some((&mut self.nameplate_gradient_color4, false)),
            "re_3d_particles_color" => Some((&mut self.particles_3d_color, false)),
            "re_laser_glow_color" => Some((&mut self.laser_glow_color, false)),
            "re_shotgun_glow_color" => Some((&mut self.shotgun_glow_color, false)),
            "re_hook_glow_color" => Some((&mut self.hook_glow_color, false)),
            _ => None,
        }
    }
}

fn parse_color_u32(raw_value: &str, canonical: &str, has_alpha: bool) -> Result<u32, String> {
    let trimmed = raw_value.trim();
    let parsed = trimmed
        .parse::<u32>()
        .or_else(|_| trimmed.parse::<i32>().map(|v| v as u32))
        .map_err(|_| format!("expected color integer for '{canonical}'"))?;
    Ok(if has_alpha {
        parsed
    } else {
        parsed & 0x00FF_FFFF
    })
}

/// Returns `true` when any command token in `cmd` belongs to `re_*` settings/actions.
pub fn is_extented_bind_command(cmd: &str) -> bool {
    cmd.split(|c: char| c == ';' || c.is_whitespace())
        .any(|tok| tok.trim_start_matches(['+', '-']).starts_with("re_"))
}

fn parse_bind_entry(rest: &str) -> Option<(String, String)> {
    let trimmed = rest.trim();
    let split_idx = trimmed.find(char::is_whitespace)?;
    let key = unquote(&trimmed[..split_idx]);
    let cmd = unquote(&trimmed[split_idx..]);
    (!key.is_empty() && !cmd.is_empty()).then_some((key, cmd))
}

fn parse_quoted_token(s: &str) -> Option<(String, &str)> {
    let trimmed = s.trim_start();
    if let Some(after_open) = trimmed.strip_prefix('"') {
        let mut out = String::new();
        let mut chars = after_open.char_indices();
        while let Some((idx, ch)) = chars.next() {
            if ch == '\\' {
                if let Some((_, esc)) = chars.next() {
                    out.push(esc);
                }
            } else if ch == '"' {
                return Some((out, &after_open[idx + 1..]));
            } else {
                out.push(ch);
            }
        }
        return None;
    }
    let end = trimmed.find(char::is_whitespace).unwrap_or(trimmed.len());
    if end == 0 {
        return None;
    }
    Some((trimmed[..end].to_owned(), &trimmed[end..]))
}

fn parse_bindwheel_entry(rest: &str) -> Option<BindWheelEntry> {
    let (name, rem) = parse_quoted_token(rest)?;
    let (command, rem) = parse_quoted_token(rem)?;
    if name.is_empty() && command.is_empty() {
        return None;
    }
    let mut parts = rem.split_whitespace();
    let color = parts
        .next()
        .and_then(|tok| {
            if tok == "-" {
                None
            } else {
                tok.parse::<u32>().ok().map(|c| c & 0x00FF_FFFF)
            }
        });
    let hide_command = parts
        .next()
        .and_then(|tok| tok.parse::<i32>().ok())
        .is_some_and(|v| v != 0);
    Some(BindWheelEntry {
        name,
        command,
        color,
        hide_command,
    })
}

fn split_key_value(line: &str) -> Option<(&str, &str)> {
    let idx = line.find(char::is_whitespace)?;
    let key = &line[..idx];
    let val = line[idx..].trim();
    if key.is_empty() || val.is_empty() {
        return None;
    }
    Some((key, val))
}

fn escape_quotes(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

fn unquote(raw: &str) -> String {
    let trimmed = raw.trim();
    let inner = trimmed
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(trimmed);
    let mut out = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == '\\'
            && let Some(next) = chars.next()
        {
            out.push(next);
            continue;
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gores_settings_have_expected_defaults() {
        let cfg = ExtentedConfig::default();
        let serialized = cfg.to_cfg_string();
        for i in [
            ("re_gores_mode", "0"),
            ("re_gores_return_delay_ms", "0"),
            ("re_gores_buffer", "1"),
            ("re_gores_hud_hammer", "1"),
            ("re_gores_notify_hammer", "0"),
            ("re_gores_notify_hammer_ms", "200"),
        ] {
            let (name, expected) = i;
            assert_eq!(cfg.get_value_string(name).as_deref(), Some(expected));
            let expected_line = format!("{name} {expected}");
            assert!(serialized.lines().any(|line| line == expected_line));
        }
    }

    #[test]
    fn gores_settings_save_and_load_round_trip() {
        let mut cfg = ExtentedConfig::default();
        for i in [
            ("re_gores_mode", "1"),
            ("re_gores_return_delay_ms", "237"),
            ("re_gores_buffer", "0"),
            ("re_gores_hud_hammer", "0"),
            ("re_gores_notify_hammer", "1"),
            ("re_gores_notify_hammer_ms", "450"),
        ] {
            let (name, value) = i;
            cfg.apply_key_value(name, value)
                .expect("valid gores setting");
            assert_eq!(cfg.get_value_string(name).as_deref(), Some(value));
        }
        let serialized = cfg.to_cfg_string();
        let mut parsed = ExtentedConfig::default();
        parsed.parse_str(&serialized);
        assert_eq!(parsed, cfg);

        let directory = std::env::temp_dir().join(format!(
            "renet-extented-gores-config-{}",
            std::process::id()
        ));
        std::fs::create_dir(&directory).expect("create config test directory");
        let mut storage = Storage::default();
        assert!(storage.add_path(directory.to_str().expect("utf8 test path")));
        assert_eq!(ExtentedConfig::load(&storage), ExtentedConfig::default());
        assert!(cfg.save(&storage));
        assert_eq!(ExtentedConfig::load(&storage), cfg);
        assert_eq!(
            std::fs::read_to_string(directory.join(EXTENTED_CONFIG_FILE))
                .expect("read saved config"),
            serialized,
        );
        std::fs::remove_file(directory.join(EXTENTED_CONFIG_FILE)).expect("remove test config");
        std::fs::remove_dir(directory).expect("remove config test directory");
    }

    #[test]
    fn gores_return_delay_clamps_both_bounds() {
        let mut cfg = ExtentedConfig::default();
        for i in [
            ("-2147483648", "0"),
            ("-1", "0"),
            ("0", "0"),
            ("250", "250"),
            ("500", "500"),
            ("501", "500"),
            ("2147483647", "500"),
        ] {
            let (raw, expected) = i;
            cfg.apply_key_value("re_gores_return_delay_ms", raw)
                .expect("integer delay");
            assert_eq!(
                cfg.get_value_string("re_gores_return_delay_ms").as_deref(),
                Some(expected),
            );
        }
    }

    #[test]
    fn gores_boolean_settings_normalize_integers() {
        let mut cfg = ExtentedConfig::default();
        for i in [
            "re_gores_mode",
            "re_gores_buffer",
            "re_gores_hud_hammer",
            "re_gores_notify_hammer",
        ] {
            let name = i;
            for i in [("0", "0"), ("1", "1"), ("-1", "1"), ("2", "1")] {
                let (raw, expected) = i;
                cfg.apply_key_value(name, raw).expect("integer boolean");
                assert_eq!(cfg.get_value_string(name).as_deref(), Some(expected));
            }
        }
    }

    #[test]
    fn gores_settings_reject_invalid_input_without_mutation() {
        let mut cfg = ExtentedConfig::default();
        for i in [
            "re_gores_mode",
            "re_gores_return_delay_ms",
            "re_gores_buffer",
            "re_gores_hud_hammer",
        ] {
            let name = i;
            cfg.apply_key_value(name, "1").expect("valid gores setting");
            let before = cfg.clone();
            for i in ["", "abc", "1.5", "2147483648", "-2147483649"] {
                let raw = i;
                assert!(cfg.apply_key_value(name, raw).is_err());
                assert_eq!(cfg, before);
                cfg.parse_str(&format!("{name} {raw}"));
                assert_eq!(cfg, before);
            }
        }
    }

    #[test]
    fn jump_height_defaults_disabled_and_round_trips() {
        assert_eq!(ExtentedConfig::default().jump_height, 0);
        for i in [0, 1] {
            let cfg = ExtentedConfig {
                jump_height: i,
                jump_height_color: 65407,
                jump_height_size: 4,
                jump_height_alpha: 60,
                jump_height_ceiling_stop: 1,
                jump_height_hide_no_jump: 0,
                ..ExtentedConfig::default()
            };
            let mut parsed = ExtentedConfig::default();
            parsed.parse_str(&cfg.to_cfg_string());
            assert_eq!(parsed, cfg);
        }
    }

    #[test]
    fn info_panel_defaults_disabled_and_round_trips() {
        let def = ExtentedConfig::default();
        assert_eq!(def.info_panel, 0);
        assert_eq!(def.info_panel_accent, 0);
        assert_eq!(def.info_panel_icons, 1);
        assert_eq!(def.info_panel_icons_position, 0);
        assert_eq!(def.info_panel_dividers, 0);
        assert_eq!(def.info_panel_compact, 1);
        assert_eq!(def.info_panel_fit_width, 1);
        assert_eq!(def.info_panel_timezone, 0);
        assert_eq!(def.info_panel_timezone_format, 0);
        assert_eq!(def.info_panel_ping_ms, 1);
        assert_eq!(def.info_panel_pred_ms, 1);
        assert_eq!(def.info_panel_fps_cur, 1);
        assert_eq!(def.info_panel_fps_avg, 0);
        assert_eq!(def.info_panel_fps_max, 0);
        assert_eq!(def.info_panel_order, DEFAULT_INFO_PANEL_ORDER);

        let cfg = ExtentedConfig {
            info_panel: 1,
            info_panel_anchor: 2,
            info_panel_offset_y: -35,
            info_panel_width: 96,
            info_panel_fit_width: 2,
            info_panel_font_size: 72,
            info_panel_rounding: 8,
            info_panel_bg_color: 123_456,
            info_panel_bg_alpha: 75,
            info_panel_text_color: 65_535,
            info_panel_text_alpha: 90,
            info_panel_label_color: 333_333,
            info_panel_accent: 1,
            info_panel_accent_color: 444_444,
            info_panel_labels: 2,
            info_panel_icons: 0,
            info_panel_icons_position: 1,
            info_panel_dividers: 0,
            info_panel_compact: 1,
            info_panel_dynamic_colors: 0,
            info_panel_12h: 1,
            info_panel_seconds: 1,
            info_panel_timezone: 1,
            info_panel_timezone_format: 1,
            info_panel_ping_ms: 0,
            info_panel_pred_ms: 0,
            info_panel_fps_cur: 0,
            info_panel_fps_avg: 1,
            info_panel_fps_max: 1,
            info_panel_order: "pfrlcvazd".to_owned(),
            info_panel_show_local_time: 0,
            info_panel_show_race_time: 1,
            info_panel_show_fps: 1,
            info_panel_show_ping: 1,
            info_panel_show_prediction: 1,
            info_panel_show_position: 0,
            info_panel_show_velocity: 1,
            info_panel_show_angle: 0,
            info_panel_show_zoom: 1,
            ..ExtentedConfig::default()
        };
        let mut parsed = ExtentedConfig::default();
        parsed.parse_str(&cfg.to_cfg_string());
        assert_eq!(parsed, cfg);

        let mut clamped = ExtentedConfig::default();
        clamped.parse_str(
            "re_info_panel_anchor 9\nre_info_panel_offset_y -999\nre_info_panel_width 10\nre_info_panel_font_size 500\nre_info_panel_icons_position 5\nre_info_panel_order \"z p ? z\"\n",
        );
        assert_eq!(clamped.info_panel_anchor, 2);
        assert_eq!(clamped.info_panel_offset_y, -150);
        assert_eq!(clamped.info_panel_width, 55);
        assert_eq!(clamped.info_panel_font_size, 100);
        assert_eq!(clamped.info_panel_icons_position, 1);
        assert_eq!(clamped.info_panel_order, "zplrfdcva");
    }

    #[test]
    fn round_trip_and_clamping() {
        let cfg = ExtentedConfig {
            custom_font: "Inter 24pt SemiBold".to_owned(),
            font_size: 115,
            hammer_mode: 2,
            emote_wheel_anim_ms: 150,
            emote_wheel_anim_mode: 1,
            emote_wheel_hover_scale: 0,
            emote_wheel_hover_anim_ms: 120,
            nameplate_ping_circle: 1,
            nameplate_ping_position: 1,
            nameplate_ping_style: 2,
            nameplate_ping_hide_ms: 1,
            nameplate_country: 1,
            white_feet: 1,
            fast_input: 1,
            input_pred_mode: 1,
            fast_input_amount: 32,
            fast_input_others: 1,
            fast_input_repredict_hook: 1,
            gores_mode: 1,
            gores_return_delay_ms: 250,
            gores_buffer: 0,
            gores_hud_hammer: 0,
            gores_notify_hammer: 1,
            gores_notify_hammer_ms: 350,
            hud_weapon_anim: 2,
            remove_anti: 1,
            remove_anti_ticks: 8,
            remove_anti_delay_ticks: 40,
            unpred_others_in_freeze: 1,
            pred_margin_in_freeze: 1,
            pred_margin_in_freeze_amount: 25,
            antiping_improved: 1,
            antiping_stable_direction: 0,
            antiping_negative_buffer: 1,
            antiping_uncertainty_scale: 210,
            hide_join_motd: 1,
            scoreboard_always_cursor: 1,
            auto_select_hammer: 1,
            chat_strip_server_prefix: 1,
            chat_strip_echo_dash: 1,
            chat_hide_ids: 1,
            chat_bubble_gap: 3,
            chat_bubble_rounding: 60,
            chat_bubble_custom_opacity: 1,
            chat_bubble_opacity: 80,
            chat_accent_stripe: 1,
            chat_actions: 1,
            chat_text_select: 1,
            chat_multi_select: 1,
            chat_player_picker: 1,
            chat_command_hints: 1,
            chat_fix_layout: 1,
            chat_show_layout: 1,
            chat_save_draft: 1,
            chat_draft_share_modes: 1,
            chat_draft_reset_secs: 180,
            chat_draft_saved_notify: 1,
            chat_draft_reset_notify: 1,
            chat_scroll: 1,
            chat_scrollbar_side: 0,
            chat_anim_open: 1,
            chat_anim_messages: 1,
            chat_anim_typing: 1,
            chat_anim_cursor: 1,
            chat_translate_provider: 1,
            chat_translate_target: "uk".to_owned(),
            chat_translate_cmd: "!tr".to_owned(),
            chat_translate_instant: 1,
            chat_translate_libre_url: "http://localhost:5000/translate".to_owned(),
            chat_translate_libre_key: "abc-key".to_owned(),
            jump_height: 1,
            jump_height_color: 65407,
            jump_height_size: 4,
            jump_height_alpha: 60,
            jump_height_ceiling_stop: 1,
            jump_height_hide_no_jump: 0,
            ..ExtentedConfig::default()
        };
        let serialized = cfg.to_cfg_string();
        let mut parsed = ExtentedConfig::default();
        parsed.parse_str(&serialized);
        assert_eq!(parsed, cfg);

        let mut clamped = ExtentedConfig::default();
        clamped.parse_str(
            "ext_font_size 250\nre_hammer_mode 99\nre_emote_wheel_anim_ms -5\next_emote_wheel_anim_mode 9\nre_emote_wheel_hover_scale 0\nre_emote_wheel_hover_anim_ms 2000\nre_nameplate_ping_position 9\nre_nameplate_ping_style -2\nre_white_feet 42\nunknown 1\n",
        );
        assert_eq!(clamped.font_size, 150);
        assert_eq!(clamped.hammer_mode, 2);
        assert_eq!(clamped.emote_wheel_anim_ms, 0);
        assert_eq!(clamped.emote_wheel_anim_mode, 1);
        assert_eq!(clamped.emote_wheel_hover_scale, 0);
        assert_eq!(clamped.emote_wheel_hover_anim_ms, 1000);
        assert_eq!(clamped.nameplate_ping_position, 1);
        assert_eq!(clamped.nameplate_ping_style, 0);
        assert_eq!(clamped.white_feet, 1);

        assert!(clamped.apply_key_value("re_fast_input_amount", "999").is_ok());
        assert_eq!(clamped.fast_input_amount, 100);
        assert!(clamped.apply_key_value("re_fast_input", "abc").is_err());
    }

    #[test]
    fn tclient_visuals_defaults_and_round_trip() {
        let def = ExtentedConfig::default();
        assert_eq!(def.frozen_tees, 0);
        assert_eq!(def.frozen_tees_layout, 0);
        assert_eq!(def.frozen_tees_skins, 1);
        assert_eq!(def.frozen_tees_team_only, 0);
        assert_eq!(def.frozen_tees_text, 0);
        assert_eq!(def.frozen_tees_size, 15);
        assert_eq!(def.frozen_tees_max_rows, 1);
        assert_eq!(def.outline, 0);
        assert_eq!(def.outline_color_solid, DEFAULT_OUTLINE_COLOR_PACKED);
        assert_eq!(def.rgb_tees, 0);
        assert_eq!(def.rgb_speed, 100);
        assert_eq!(def.tee_tail, 0);
        assert_eq!(def.bg_draw_width, 5);
        assert_eq!(def.player_indicator, 0);

        let cfg = ExtentedConfig {
            frozen_tees: 1,
            frozen_tees_layout: 2,
            frozen_tees_skins: 0,
            frozen_tees_team_only: 1,
            frozen_tees_text: 2,
            frozen_tees_size: 20,
            frozen_tees_max_rows: 4,
            outline: 1,
            outline_entities: 1,
            outline_solid: 1,
            outline_width_solid: 6,
            outline_color_solid: 0x8011_2233,
            outline_freeze: 1,
            outline_width_freeze: 4,
            outline_color_freeze: 0x4022_3344,
            outline_unfreeze: 1,
            outline_width_unfreeze: 3,
            outline_color_unfreeze: 0xAA33_4455,
            outline_kill: 1,
            outline_width_kill: 5,
            outline_color_kill: 0xCC44_5566,
            outline_tele: 1,
            outline_width_tele: 7,
            outline_color_tele: 0xFF55_6677,
            rgb_tees: 1,
            rgb_weapons: 1,
            rgb_hook: 1,
            rgb_others: 1,
            rgb_mode: 3,
            rgb_speed: 250,
            tee_tail: 1,
            tee_tail_others: 0,
            tee_tail_fade: 1,
            tee_tail_taper: 0,
            tee_tail_color_mode: 2,
            tee_tail_style: 3,
            tee_tail_sparkle_density: 6,
            tee_tail_sparkle_size: 140,
            tee_tail_sparkle_spread: 180,
            tee_tail_sparkle_speed: 150,
            tee_tail_helix_count: 4,
            tee_tail_color: 123_456,
            tee_tail_width: 18,
            tee_tail_length: 80,
            tee_tail_alpha: 65,
            bg_draw_color: 654_321,
            bg_draw_width: 12,
            bg_draw_fade_time: 15,
            bg_draw_max_items: 256,
            player_indicator: 1,
            player_indicator_freeze_only: 1,
            player_indicator_team_only: 1,
            player_indicator_hide_visible: 1,
            player_indicator_tees: 1,
            player_indicator_radius: 10,
            player_indicator_opacity: 75,
            player_indicator_var_dist: 1,
            player_indicator_offset: 60,
            player_indicator_offset_max: 150,
            player_indicator_max_dist: 3500,
            player_indicator_alive_color: 111_111,
            player_indicator_freeze_color: 222_222,
            player_indicator_saved_color: 333_333,
            player_indicator_smooth: 0,
            player_indicator_trail: 1,
            player_indicator_events: 0,
            hammer_hit: 1,
            hammer_hit_style: 3,
            hammer_hit_color_mode: 2,
            hammer_hit_color: 444_555,
            hammer_hit_size: 145,
            detailed_votes_counts: 1,
            detailed_votes_bar: 1,
            ..ExtentedConfig::default()
        };
        let mut parsed = ExtentedConfig::default();
        parsed.parse_str(&cfg.to_cfg_string());
        assert_eq!(parsed, cfg);

        let mut clamped = ExtentedConfig::default();
        clamped.parse_str(
            "re_frozen_tees_layout 9\nre_frozen_tees_size 2\nre_frozen_tees_max_rows 99\nre_outline_width_solid 50\nre_rgb_speed 9999\nre_tee_tail_length 0\nre_tee_tail_style 99\nre_tee_tail_sparkle_density 99\nre_tee_tail_helix_count 9\nre_bg_draw_max_items 99999\nre_player_indicator_max_dist 99999\nre_hammer_hit_style 99\nre_hammer_hit_color_mode 9\nre_hammer_hit_size 999\n",
        );
        assert_eq!(clamped.frozen_tees_layout, 2);
        assert_eq!(clamped.frozen_tees_size, 8);
        assert_eq!(clamped.frozen_tees_max_rows, 6);
        assert_eq!(clamped.outline_width_solid, 16);
        assert_eq!(clamped.rgb_speed, 1000);
        assert_eq!(clamped.tee_tail_length, 5);
        assert_eq!(clamped.tee_tail_style, 6);
        assert_eq!(clamped.tee_tail_sparkle_density, 8);
        assert_eq!(clamped.tee_tail_helix_count, 4);
        assert_eq!(clamped.bg_draw_max_items, 2048);
        assert_eq!(clamped.player_indicator_max_dist, 7000);
        assert_eq!(clamped.hammer_hit_style, 5);
        assert_eq!(clamped.hammer_hit_color_mode, 2);
        assert_eq!(clamped.hammer_hit_size, 200);
    }

    #[test]
    fn network_input_prediction_config_round_trip() {
        let mut legacy = ExtentedConfig::default();
        legacy.parse_str("re_fast_input 1\n");
        assert_eq!(legacy.active_input_pred_mode(), 1);
        assert_eq!(legacy.input_pred_mode, 1);

        let cfg = ExtentedConfig {
            fast_input: 1,
            input_pred_mode: 10,
            input_pred_amount_ticks: 245,
            input_f_amount: 1750,
            input_best_smoothing: 45,
            input_latency_comp: 25,
            input_pred_interp: 6,
            input_pred_interp_curve: 2,
            input_adaptive_jitter: 4,
            input_boundary_filter: 3,
            input_split_hook: 1,
            input_hook_amount_ms: 28,
            input_hook_amount_ticks: 1200,
            input_snow_hook_link: 1,
            input_others_separate: 1,
            input_others_amount_ms: 19,
            input_others_amount_ticks: 180,
            input_others_only_frozen: 1,
            input_others_immediate: 2,
            always_repredict: 1,
            input_debounce: 1,
            snap_tap: 1,
            snap_tap_delay_ms: 35,
            micro_tap: 1,
            micro_tap_condition: 2,
            micro_tap_ticks: 4,
            auto_margin: 1,
            fast_map_download: 1,
            fast_map_download_window: 250,
            predict_ddnet_teleport: 1,
            predict_tele_to_death: 1,
            predict_death_tiles: 1,
            predict_others_effects: 1,
            predict_grenade_gores_tele: 1,
            predict_vanilla_hammer_fix: 1,
            ..ExtentedConfig::default()
        };
        let mut parsed = ExtentedConfig::default();
        parsed.parse_str(&cfg.to_cfg_string());
        assert_eq!(parsed, cfg);

        let mut clamped = ExtentedConfig::default();
        clamped.parse_str(
            "re_input_pred_mode 99\nre_input_f_amount 99999\nre_input_latency_comp 99\nre_snap_tap_delay_ms 999\nre_micro_tap_ticks 99\nre_fast_map_download_window 1\n",
        );
        assert_eq!(clamped.input_pred_mode, 13);
        assert_eq!(clamped.input_f_amount, 5000);
        assert_eq!(clamped.input_latency_comp, 50);
        assert_eq!(clamped.snap_tap_delay_ms, 200);
        assert_eq!(clamped.micro_tap_ticks, 5);
        assert_eq!(clamped.fast_map_download_window, 10);
    }

    #[test]
    fn extented_binds_round_trip_in_settings_extented() {
        let mut cfg = ExtentedConfig::default();
        cfg.set_extented_bind("p", "+re_chat_player_picker");
        cfg.set_extented_bind("ctrl+m", "+re_chat_multi_select");
        cfg.set_extented_bind("k", "+show_chat; re_chat_translate");

        let serialized = cfg.to_cfg_string();
        assert!(serialized.lines().any(|l| l == "bind p \"+re_chat_player_picker\""));
        assert!(serialized.lines().any(|l| l == "bind k \"+show_chat; re_chat_translate\""));

        let mut parsed = ExtentedConfig::default();
        parsed.parse_str(&serialized);
        assert_eq!(parsed.extented_binds, cfg.extented_binds);
        assert!(is_extented_bind_command("+show_chat; re_chat_translate"));
        assert!(!is_extented_bind_command("say /rescue"));
    }

    #[test]
    fn notification_center_settings_round_trip_and_defaults() {
        let def = ExtentedConfig::default();
        assert_eq!(def.notify_center, 0);
        assert_eq!(def.notify_finish, 1);
        assert_eq!(def.notify_kill, 1);
        assert_eq!(def.notify_friend_join, 0);
        assert_eq!(def.notify_friend_leave, 0);
        assert_eq!(def.notify_friend_death, 0);
        assert_eq!(def.notify_pause_move, 0);
        assert_eq!(def.notify_pause_pushed, 0);
        assert_eq!(def.notify_pause_delay_ms, 500);

        let cfg = ExtentedConfig {
            notify_center: 1,
            notify_finish: 0,
            notify_kill: 0,
            notify_friend_join: 1,
            notify_friend_leave: 1,
            notify_friend_death: 1,
            notify_pause_move: 1,
            notify_pause_pushed: 1,
            notify_pause_delay_ms: 750,
            notify_icons: 0,
            notify_anim: 2,
            notify_accent: 0,
            notify_accent_side: 1,
            notify_progress: 0,
            notify_progress_pos: 0,
            notify_duration_ms: 5500,
            notify_max_visible: 6,
            notify_width: 150,
            notify_font_size: 72,
            notify_rounding: 9,
            notify_offset_y: 18,
            notify_gap: 5,
            notify_bg_color: 123_456,
            notify_bg_alpha: 85,
            notify_text_color: 654_321,
            notify_text_alpha: 90,
            ..ExtentedConfig::default()
        };
        let mut parsed = ExtentedConfig::default();
        parsed.parse_str(&cfg.to_cfg_string());
        assert_eq!(parsed, cfg);
    }

    #[test]
    fn last_notify_settings_round_trip_and_defaults() {
        let def = ExtentedConfig::default();
        assert_eq!(def.hud_last_notify, 0);
        assert_eq!(def.hud_last_notify_others, 1);
        assert_eq!(def.hud_last_notify_team_only, 0);
        assert_eq!(def.hud_last_notify_text, DEFAULT_LAST_NOTIFY_TEXT);
        assert_eq!(def.hud_last_notify_size, 8);
        assert_eq!(def.hud_last_notify_bg_alpha, 72);
        assert_eq!(def.notify_last_alive, 0);
        assert_eq!(def.notify_last_alive_others, 1);
        assert_eq!(def.notify_last_alive_team_only, 0);

        let cfg = ExtentedConfig {
            hud_last_notify: 1,
            hud_last_notify_others: 0,
            hud_last_notify_team_only: 1,
            hud_last_notify_ignore_dummy: 1,
            hud_last_notify_text: "Alone!".to_owned(),
            hud_last_notify_size: 12,
            hud_last_notify_text_color: 111_222,
            hud_last_notify_bg_color: 333_444,
            hud_last_notify_bg_alpha: 65,
            hud_last_notify_offset_x: -30,
            hud_last_notify_offset_y: 24,
            notify_last_alive: 1,
            notify_last_alive_others: 0,
            notify_last_alive_team_only: 1,
            notify_last_alive_ignore_dummy: 1,
            floating_chat: 0,
            floating_chat_self: 0,
            floating_chat_replace_emote: 1,
            floating_chat_status_dots_only: 1,
            floating_chat_duration: 10,
            floating_chat_max_count: 3,
            floating_chat_anim: 2,
            floating_chat_width: 320,
            floating_chat_font_size: 24,
            floating_chat_padding: 10,
            floating_chat_rounding: 6,
            floating_chat_gap: 6,
            floating_chat_offset_y: 16,
            floating_chat_bg_color: 44_556,
            floating_chat_bg_alpha: 75,
            floating_chat_text_alpha: 90,
            floating_chat_self_alpha: 55,
            nameplate_menu_icon: 1,
            hide_menu_status: 1,
            hide_chat_status: 1,
            hide_chat_status_commands_only: 1,
            menu_tee_cursor: 1,
            menu_anim_hover: 1,
            menu_anim_settings: 1,
            menu_anim_other: 1,
            menu_ui_sounds: 1,
            menu_ui_sound_hover: UI_SOUND_HOVER,
            menu_ui_sound_button: UI_SOUND_ACTIVATE,
            menu_ui_sound_checkbox: UI_SOUND_ACTIVATE,
            menu_ui_sound_slider: UI_SOUND_ADJUST,
            menu_ui_sound_open: UI_SOUND_OPEN,
            menu_ui_sound_close: UI_SOUND_CLOSE,
            menu_ui_sound_focus: UI_SOUND_FOCUS,
            menu_ui_sound_tab: UI_SOUND_TAB,
            unpause_on_move: 1,
            unpause_on_move_only_frozen: 1,
            close_chat_on_move: 1,
            close_chat_on_move_only_frozen: 1,
            close_menu_on_move: 1,
            close_menu_on_move_only_frozen: 1,
            camera_drift: 1,
            camera_drift_amount: 85,
            camera_drift_smoothness: 60,
            camera_drift_reverse: 1,
            dynamic_fov: 1,
            dynamic_fov_amount: 90,
            dynamic_fov_smoothness: 70,
            cinematic_camera: 1,
            cinematic_camera_smoothness: 65,
            smooth_spec_transition: 1,
            smooth_spec_transition_smoothness: 75,
            smooth_death_transition: 1,
            smooth_death_transition_smoothness: 75,
            smooth_dummy_transition: 1,
            smooth_dummy_transition_smoothness: 80,
            smooth_zoom: 1,
            smooth_zoom_smoothness: 75,
            zoom_instant_reverse: 0,
            keep_failed_vote_reason: 1,
            vote_queue: 1,
            desktop_notify: 0,
            desktop_notify_mention: 0,
            desktop_notify_vote: 0,
            desktop_notify_alert: 0,
            desktop_notify_hooked: 1,
            desktop_notify_moved: 1,
            desktop_notify_finish: 1,
            desktop_notify_friend_join: 1,
            desktop_notify_freeze_alone: 1,
            auto_reply_tabbed: 1,
            auto_reply_tabbed_text: "AFK right now".to_owned(),
            auto_reply_muted: 1,
            auto_reply_muted_text: "Muted you".to_owned(),
            mention_bubbles: 1,
            mention_bubbles_size: 14,
            mention_bubbles_x: 35,
            mention_bubbles_y: 60,
            mention_bubbles_duration: 7,
            mention_bubbles_hide_in_floating_chat: 0,
            scoreboard_show_muted: 1,
            chat_log_muted: 1,
            chat_filter: 1,
            chat_filter_char: 1,
            chat_filter_whole_words: 0,
            chat_filter_console: 1,
            chat_filter_server: 1,
            chat_filter_names: 1,
            bindwheel_mode: 1,
            bindwheel_reset_mouse: 1,
            bindwheel_anim_mode: 2,
            bindwheel_anim_ms: 250,
            bindwheel_hover_scale: 0,
            bindwheel_hover_anim_ms: 120,
            bindwheel_smooth_highlight: 0,
            bindwheel_outer_radius: 230,
            bindwheel_inner_radius: 90,
            bindwheel_sector_gap: 4,
            bindwheel_dividers: 0,
            bindwheel_show_command: 0,
            bindwheel_font_size: 16,
            bindwheel_bg_color: 123_456,
            bindwheel_bg_alpha: 70,
            bindwheel_accent_color: 654_321,
            bindwheel_accent_alpha: 55,
            bindwheel_border_color: 111_222,
            bindwheel_border_alpha: 65,
            bindwheel_color_preset: 3,
            bindwheel_color_fx: 2,
            bindwheel_color_fx_speed: 180,
            bindwheel_binds: vec![
                BindWheelEntry {
                    name: "Deep".to_owned(),
                    command: "say \"hi\"".to_owned(),
                    color: Some(77_889),
                    hide_command: true,
                },
                BindWheelEntry {
                    name: "Pause".to_owned(),
                    command: "say /pause".to_owned(),
                    color: None,
                    hide_command: true,
                },
            ],
            block_pause_in_air: 1,
            block_pause_allow_wall_hook: 1,
            block_pause_allow_solid_below: 1,
            block_pause_allow_frozen: 1,
            block_pause_disallow_on_players: 1,
            block_pause_notify: 1,
            block_chat_in_air: 1,
            block_chat_allow_wall_hook: 1,
            block_chat_allow_solid_below: 1,
            block_chat_allow_frozen: 1,
            block_chat_disallow_on_players: 1,
            block_chat_notify: 1,
            frozen_hammer_icon: 1,
            frozen_hammer_scope: 1,
            frozen_hammer_size: 95,
            frozen_hammer_alpha: 75,
            frozen_keep_skin: 1,
            frozen_show_weapon: 1,
            frozen_skin_filter: 2,
            frozen_skin_intensity: 70,
            frozen_skin_color: 445_566,
            frozen_skin_feet: 0,
            hook_wheel: 1,
            hook_wheel_others: 1,
            hook_wheel_smooth: 0,
            hook_wheel_smoothness: 45,
            hook_wheel_effects: 0,
            hook_wheel_endless_style: 1,
            hook_wheel_size: 135,
            hook_wheel_color: 123_456,
            hook_wheel_warning_color: 234_567,
            hook_wheel_urgent_color: 345_678,
            freeze_timer: 1,
            freeze_timer_size: 15,
            freeze_timer_colorize: 0,
            freeze_timer_green_tiles: 5,
            freeze_timer_orange_tiles: 2,
            freeze_timer_safe_surface: 0,
            freeze_timer_safe_color: 456_789,
            freeze_timer_warn_color: 567_890,
            freeze_timer_danger_color: 678_901,
            profile_skin: 0,
            profile_colors: 0,
            profile_emote: 0,
            profile_name: 1,
            profile_clan: 1,
            profile_flag: 1,
            profile_overwrite_clan_with_empty: 1,
            profiles: vec![
                ProfileEntry {
                    body_color: 111_222,
                    feet_color: 333_444,
                    country_flag: 840,
                    emote: 2,
                    skin_name: "twinbop".to_owned(),
                    name: "Alice".to_owned(),
                    clan: "Test".to_owned(),
                },
                ProfileEntry {
                    body_color: -1,
                    feet_color: -1,
                    country_flag: -2,
                    emote: -1,
                    skin_name: "".to_owned(),
                    name: "".to_owned(),
                    clan: "".to_owned(),
                },
            ],
            pet_show: 1,
            pet_skin: "kitty".to_owned(),
            pet_size: 120,
            pet_alpha: 75,
            freeze_kill: 1,
            freeze_kill_on_ground: 1,
            nameplate_finish_flag: 1,
            nameplate_spec_dim: 1,
            identity_hide: 1,
            identity_hide_dummy: 1,
            identity_hide_name: 1,
            identity_hide_alias: "Anon".to_owned(),
            identity_hide_skin: 1,
            identity_hide_messages: 1,
            identity_hide_extras: 1,
            auto_vote_far: 1,
            auto_vote_far_time: 15,
            auto_vote_far_tag: 0,
            auto_vote_far_text: "far %t min".to_owned(),
            nameplate_gradient: 1,
            nameplate_gradient_clan: 1,
            nameplate_gradient_mode: 1,
            nameplate_gradient_target: 1,
            nameplate_gradient_animate_speed: 65,
            nameplate_gradient_color_count: 4,
            nameplate_gradient_color1: (120 << 16) | (200 << 8) | 140,
            nameplate_gradient_color2: (40 << 16) | (220 << 8) | 150,
            nameplate_gradient_color3: (10 << 16) | (210 << 8) | 160,
            nameplate_gradient_color4: (200 << 16) | (180 << 8) | 130,
            particles_3d: 1,
            particles_3d_only_entities: 0,
            particles_3d_in_menu: 1,
            particles_3d_type: 2,
            particles_3d_density: 120,
            particles_3d_size_max: 16,
            particles_3d_speed: 45,
            particles_3d_depth: 450,
            particles_3d_alpha: 60,
            particles_3d_push_radius: 200,
            particles_3d_push_strength: 300,
            particles_3d_collide: 0,
            particles_3d_view_margin: 350,
            particles_3d_color_mode: 1,
            particles_3d_color: (90 << 16) | (200 << 8) | 150,
            particles_3d_glow: 1,
            particles_3d_target: 1,
            particles_3d_cursor_physics: 0,
            laser_glow: 1,
            laser_glow_power: 75,
            laser_glow_mode: 2,
            laser_glow_color: (50 << 16) | (220 << 8) | 140,
            shotgun_glow: 1,
            shotgun_glow_power: 80,
            shotgun_glow_mode: 3,
            shotgun_glow_color: (180 << 16) | (210 << 8) | 150,
            motion_blur: 1,
            motion_blur_strength: 25,
            color_correction: 1,
            color_preset: 10,
            color_preset_strength: 85,
            color_brightness: -15,
            color_contrast: 125,
            color_saturation: 140,
            color_vibrance: 35,
            color_temperature: -25,
            color_tint: 15,
            color_gamma: 115,
            color_adaptive: 1,
            color_adaptive_strength: 60,
            cvd_enabled: 1,
            cvd_protanomaly: 1,
            cvd_protanomaly_sev: 55,
            cvd_deuteranomaly: 1,
            cvd_deuteranomaly_sev: 65,
            cvd_tritanomaly: 1,
            cvd_tritanomaly_sev: 45,
            cvd_protanopia: 1,
            cvd_protanopia_sev: 90,
            cvd_deuteranopia: 1,
            cvd_deuteranopia_sev: 85,
            cvd_tritanopia: 1,
            cvd_tritanopia_sev: 80,
            cvd_rod_mono: 1,
            cvd_rod_mono_sev: 70,
            cvd_bcm: 1,
            cvd_bcm_sev: 60,
            cvd_verriest1: 1,
            cvd_verriest1_sev: 50,
            cvd_verriest2: 1,
            cvd_verriest2_sev: 40,
            cvd_verriest3: 1,
            cvd_verriest3_sev: 95,
            pistol_recoil: 1,
            pistol_recoil_strength: 145,
            pistol_smoke: 1,
            pistol_casings: 1,
            tee_elastic: 1,
            tee_elastic_strength: 135,
            jump_shockwave: 1,
            jump_shockwave_others: 0,
            jump_shockwave_radius: 32,
            jump_shockwave_strength: 125,
            hook_glow: 1,
            hook_glow_target: 1,
            hook_glow_color_mode: 2,
            hook_glow_color: (150 << 16) | (210 << 8) | 145,
            hook_glow_rainbow_speed: 120,
            hook_glow_thickness: 11,
            hook_glow_intensity: 140,
            screen_stretch: 3,
            screen_stretch_ratio: 150,
            screen_stretch_world: 1,
            screen_stretch_hud: 1,
            screen_stretch_menus: 1,
            ..ExtentedConfig::default()
        };
        let mut parsed = ExtentedConfig::default();
        parsed.parse_str(&cfg.to_cfg_string());
        assert_eq!(parsed, cfg);
    }
}
