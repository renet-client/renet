//! Custom visual and gameplay feature modules for ReNet Extented.

pub mod accidental_press;
pub mod anti_latency;
pub mod antiping_smoothing;
pub mod auto_margin;
pub mod auto_reply;
pub mod bind_wheel;
pub mod camera;
pub mod chat_filter;
pub mod chat_session;
pub mod chat_translate;
pub mod cursor_draw;
pub mod desktop_notify;
pub mod detailed_votes;
pub mod emote_wheel;
pub mod enhanced_chat;
pub mod fast_input;
pub mod floating_chat;
pub mod fonts;
pub mod freeze_kill;
pub mod freeze_timer;
pub mod frozen_hammer;
pub mod frozen_tees;
pub mod gores;
mod gores_prediction;
pub mod hammer;
pub mod hammer_hit;
pub mod hook_wheel;
pub mod hud_weapon_anim;
pub mod identity_hide;
pub mod info_panel;
pub mod input_enhancements;
pub mod input_prediction;
pub mod jump_height;
pub mod last_notify;
pub mod mention_bubbles;
pub mod nameplates;
pub mod notifications;
pub mod outlines;
pub mod pet;
pub mod player_indicator;
pub mod profiles;
pub mod rgb;
pub mod tee_tail;
pub mod voting_ext;
pub mod world_prediction;

pub use anti_latency::{
    compute_freeze_pos, effective_prediction_margin, freeze_mix_amount, smooth_freeze_tick,
    smooth_freeze_tick_at_freq,
};
pub use antiping_smoothing::{ImprovedAntiPingClientState, update_improved_antiping_client};
pub use auto_margin::AutoMarginTracker;
pub use auto_reply::{
    AutoReplyTracker, DEFAULT_AUTO_REPLY_MUTED_TEXT, DEFAULT_AUTO_REPLY_TABBED_TEXT,
    build_auto_reply,
};
pub use bind_wheel::{
    BINDWHEEL_ANIM_ELASTIC, BINDWHEEL_ANIM_EXPAND, BINDWHEEL_ANIM_ONE_BY_ONE,
    BINDWHEEL_ANIM_STANDARD, BINDWHEEL_COLOR_FX_OFF, BINDWHEEL_COLOR_FX_PULSE,
    BINDWHEEL_COLOR_FX_SHIFTING_RAINBOW, BINDWHEEL_COLOR_FX_WAVE, BINDWHEEL_COLOR_PRESET_NEON,
    BINDWHEEL_COLOR_PRESET_OCEAN, BINDWHEEL_COLOR_PRESET_OFF, BINDWHEEL_COLOR_PRESET_PASTEL,
    BINDWHEEL_COLOR_PRESET_RAINBOW, BINDWHEEL_COLOR_PRESET_SUNSET, BINDWHEEL_ICONS,
    BINDWHEEL_MODE_HOLD, BINDWHEEL_MODE_TOGGLE, BindWheelAnimator, BindWheelFrame, BindWheelIcon,
    BindWheelLabelSegment, hovered_sector_index, parse_bindwheel_label_segments,
    render_bind_wheel_visual, resolve_bindwheel_icon, resolve_sector_auto_color,
    sector_angle_bounds, sector_center_angle,
};
pub use camera::{
    CameraDriftState, DeathTransitionSnapshot, DeathTransitionState, DynamicFovZoom,
    FreeviewCameraSmoothing, FreeviewSnapshot, SpectatorCameraMode, SpectatorTransitionSnapshot,
    SpectatorTransitionState, smooth_log_zoom_step, transition_progress,
    zoom_derivative_on_retarget, zoom_target_base_on_retarget,
};
pub use desktop_notify::{FreezeAloneTracker, HookedByPlayerTracker, PositionChangeTracker, ScreenTeeFreezeState};
pub use chat_filter::{
    CHAT_FILTER_CHAR_ASTERISK, CHAT_FILTER_CHAR_HASH, CHAT_FILTER_FILENAME, ChatFilterState,
    chat_filter_replacement_char, filter_banned_words, parse_banned_words,
};
pub use chat_session::{
    CHAT_SCROLLBAR_LEFT, CHAT_SCROLLBAR_LEFT_SHIFT, CHAT_SCROLLBAR_RIGHT,
    CHAT_SCROLLBAR_WIDTH, ChatScrollState, ChatSessionRecord, ChatSessionStore,
    compute_chat_scrollbar_thumb,
};
pub use chat_translate::{
    ChatLanguageOption, ChatTranslationState, DEFAULT_GOOGLE_TRANSLATE_URL,
    DEFAULT_LIBRE_TRANSLATE_URL, DEFAULT_TRANSLATE_CMD, DEFAULT_TRANSLATE_TARGET,
    TRANSLATE_PROVIDER_GOOGLE, TRANSLATE_PROVIDER_LIBRE, TranslatedMessage,
    build_google_translate_post, build_libre_translate_post, format_iso_lang_short,
    normalize_provider_lang_code, parse_google_translate_response, parse_libre_translate_response,
    parse_translate_input_command, resolve_translate_target, TranslateInputCommand,
};
pub use cursor_draw::{CursorDrawMode, CursorDrawState};
pub use detailed_votes::{
    DetailedVoteBreakdown, VOTE_BAR_BASE_HEIGHT, VOTE_BAR_ENHANCED_HEIGHT,
    render_enhanced_vote_bar, render_vote_counts_panel, vote_counts_panel_rect,
    vote_panel_height,
};
pub use emote_wheel::{
    EMOTE_WHEEL_ANIM_ONE_BY_ONE, EMOTE_WHEEL_ANIM_STANDARD, EMOTE_WHEEL_NUM_EMOTICONS,
    EMOTE_WHEEL_NUM_EYES, EmoteWheelAnimator, EmoteWheelFrame,
};
pub use enhanced_chat::{
    ChatAccentInput, ChatAccentStripeGroup, ChatAccentStripeItem, ChatAnimState, ChatBubbleRect,
    ChatCommandSuggestState, ChatDraftStore, ChatInputAnimState, ChatMultiSelectState,
    ChatSlashQuery,
    ChatTextSelectionState, DyingGlyph, ENHANCED_CHAT_CLIENT_MSG, ENHANCED_CHAT_MAX_LINES,
    ENHANCED_CHAT_SERVER_MSG, build_multi_select_payload, chat_accent_bar_width,
    chat_message_accent_color, filter_command_indices, find_hovered_bubble,
    fix_slash_command_layout, format_chat_command_insertion, group_accent_stripes,
    map_token_from_layout, order_selection_points, parse_chat_slash_query, resolve_slash_prefix,
    strip_chat_prefixes, strip_server_prefix,
};
pub use fast_input::{
    FastInputState, compute_fast_input_pos, dummy_fast_input, fast_input_subtick,
    fast_input_ticks_ceil,
};
pub use floating_chat::{
    DEFAULT_FLOATING_CHAT_BG_COLOR, FLOATING_CHAT_ANIM_FADE, FLOATING_CHAT_ANIM_OFF,
    FLOATING_CHAT_ANIM_POP_SLIDE, FLOATING_CHAT_ANIM_SLIDE_FADE,
    FLOATING_CHAT_DEFAULT_DURATION_S, FloatingChatMessage, FloatingChatTracker,
    FloatingClientStatus, FloatingStatusKind, clamp_floating_box_rounding, format_typing_preview,
};
pub use input_enhancements::{
    DebounceAction, InputDebounceState, MICRO_TAP_AIR_ONLY, MICRO_TAP_ALWAYS,
    MICRO_TAP_GROUND_ONLY, MicroTapState, SnapTapState,
};
pub use input_prediction::{
    BOUNDARY_AUTO, BOUNDARY_AXIS_SLIDE, BOUNDARY_BINARY, BOUNDARY_LINE, BOUNDARY_OFF,
    ClientPredRing, FModeSmoother, FastHookSample, INPUT_PRED_ACLIENT, INPUT_PRED_AX30,
    INPUT_PRED_AXV2, INPUT_PRED_AXV3, INPUT_PRED_BEST, INPUT_PRED_CLOUD, INPUT_PRED_DELTA,
    INPUT_PRED_F, INPUT_PRED_MEOW, INPUT_PRED_NEXT, INPUT_PRED_OFF, INPUT_PRED_SAIKO,
    INPUT_PRED_SNOW, INPUT_PRED_TCLIENT, INTERP_AUTO, INTERP_CATMULL_ROM, INTERP_CUBIC,
    INTERP_HARMONIC_PCHIP, INTERP_LINEAR, INTERP_MONOTONE_HERMITE, INTERP_SMOOTH, JITTER_AUTO,
    JITTER_EWMA_LOSS, JITTER_OFF, JITTER_PING_VAR, JITTER_RTT_SNAP, NetworkTimingTracker,
    OTHERS_IMMEDIATE_ALWAYS, OTHERS_IMMEDIATE_AUTO, OTHERS_IMMEDIATE_NEVER,
    allows_dummy_fast_input, apply_tick_offset, base_move_offset_ticks,
    effective_hook_offset_ticks, effective_move_offset_ticks, eval_trajectory, filter_boundary,
    immediate_others, is_client_hook_active, is_hook_linked_client, prediction_ticks_ceil,
    resolve_boundary_mode, resolve_interp, resolve_jitter_mode, sample_fast_input_hook,
    sample_predicted_pos, self_lookahead_ticks, snow_hook_link_enabled,
};
pub use world_prediction::PredictedDeathTracker;
pub use fonts::{discover_extra_font_files, font_preview_sample};
pub use frozen_tees::{
    FROZEN_LAYOUT_HORIZONTAL, FROZEN_LAYOUT_VERTICAL_LEFT, FROZEN_LAYOUT_VERTICAL_RIGHT,
    FROZEN_TEXT_ALIVE, FROZEN_TEXT_FROZEN, FROZEN_TEXT_OFF, FrozenHudLayout, FrozenTeeEntry,
    FrozenTeeSlot, compute_frozen_tees_layout, format_frozen_counter,
};
pub use hammer::{HammerPose, HammerPoseInput, compute_hammer_pose};
pub use hud_weapon_anim::{
    HUD_WEAPON_ANIM_FULL, HUD_WEAPON_ANIM_OFF, HUD_WEAPON_ANIM_REDUCED, HudWeaponBarAnim,
    HudWeaponSlot, HudWeaponTarget,
};
pub use hammer_hit::{
    HAMMER_HIT_COLOR_ATTACKER, HAMMER_HIT_COLOR_CUSTOM, HAMMER_HIT_COLOR_VICTIM,
    HAMMER_HIT_STYLE_BLACKHOLE, HAMMER_HIT_STYLE_MAGIC_CIRCLE, HAMMER_HIT_STYLE_NOVA,
    HAMMER_HIT_STYLE_PARTICLES, HAMMER_HIT_STYLE_SLASH, HammerHitFxTracker,
};
pub use info_panel::{
    ALL_INFO_PANEL_ITEMS, DEFAULT_INFO_PANEL_ACCENT_COLOR, DEFAULT_INFO_PANEL_BG_COLOR,
    DEFAULT_INFO_PANEL_BG_RGBA, DEFAULT_INFO_PANEL_LABEL_COLOR, DEFAULT_INFO_PANEL_ORDER,
    DEFAULT_INFO_PANEL_TEXT_COLOR, DEFAULT_INFO_PANEL_TEXT_RGBA, INFO_PANEL_ANCHOR_BOTTOM,
    INFO_PANEL_ANCHOR_CENTER, INFO_PANEL_ANCHOR_TOP, INFO_PANEL_COORDS_SEPARATE,
    INFO_PANEL_COORDS_SINGLE_LINE, INFO_PANEL_FIT_ALWAYS, INFO_PANEL_FIT_OFF,
    INFO_PANEL_FIT_WHEN_HIDDEN, INFO_PANEL_ICONS_LEFT, INFO_PANEL_ICONS_RIGHT,
    INFO_PANEL_LABELS_FULL, INFO_PANEL_LABELS_HIDDEN, INFO_PANEL_LABELS_SHORT,
    INFO_PANEL_TZ_OFFSET, INFO_PANEL_TZ_UTC, InfoPanelGroup, InfoPanelIcon, InfoPanelItem, InfoPanelRow, InfoPanelRowLayout, InfoPanelSample,
    build_info_panel_rows, camera_zoom_to_console_units, compute_info_panel_row_layout,
    decode_info_panel_order, default_info_panel_accent_rgba, default_info_panel_label_rgba,
    format_fps_value, format_utc_offset, measure_info_panel_card, move_info_panel_item,
    normalize_info_panel_order, render_info_panel_backdrop, render_info_panel_card,
    render_info_panel_row, unpack_hsla_color,
};
pub use jump_height::{
    DEFAULT_JUMP_HEIGHT_COLOR, DEFAULT_JUMP_HEIGHT_RGBA, compute_jump_apex_y, jump_line_width,
};
pub use last_notify::{
    DEFAULT_LAST_NOTIFY_BG_COLOR, DEFAULT_LAST_NOTIFY_TEXT, DEFAULT_LAST_NOTIFY_TEXT_COLOR,
    LastNotifyAnimator, default_last_notify_bg_rgba, find_last_unfrozen_in_team,
    render_last_notify_bubble, should_show_last_notify,
};
pub use mention_bubbles::{
    MentionBubble, MentionBubbleFrame, MentionBubblesState,
    should_suppress_mention_for_floating_chat,
};
pub use nameplates::{
    NAMEPLATE_PING_POS_LEFT, NAMEPLATE_PING_POS_RIGHT, NAMEPLATE_PING_SIGNAL_BARS,
    NAMEPLATE_PING_STYLE_CIRCLE, NAMEPLATE_PING_STYLE_NUMBERS, NAMEPLATE_PING_STYLE_SIGNAL,
    NameplateBounds, SpecNameplateDimResult, SpecNameplateDimState, format_nameplate_ping_ms,
    nameplate_ping_signal_bars,
};
pub use pet::{DEFAULT_PET_SKIN, PetInput, PetRenderFrame, PetState};
pub use profiles::{MAX_PROFILES, ProfileApplyMask, ProfileEntry, parse_profile_entry};
pub use notifications::{
    DEFAULT_NOTIFY_BG_COLOR, DEFAULT_NOTIFY_TEXT_COLOR, FriendPresenceEvent, FriendPresenceTracker,
    KillNotificationRoute, LastAliveTracker, NOTIFY_ANIM_FADE, NOTIFY_ANIM_OFF,
    NOTIFY_ANIM_POP_SLIDE, NOTIFY_ANIM_SLIDE_FADE, NotificationCategory, NotificationCenter,
    NotificationIcon, NotificationItem, NotificationOccupiedRect, NotificationRenderHost,
    NotificationRequest, NotificationTee, NotificationVisual, PauseMoveTracker, PauseMovedTracker,
    TrackedClientSnapshot, notifications_override_finish, notifications_override_friend_death,
    notifications_override_kill, render_notifications, route_kill_notification,
};
pub use outlines::{
    OutlineMapGrid, OutlineTileKind, render_tile_outlines, unpack_hsla_alpha_color,
};
pub use player_indicator::{
    PlayerIndicatorFrame, PlayerIndicatorSample, PlayerIndicatorTracker, compute_indicator_marker,
    compute_indicator_offset, draw_indicator_ring, draw_indicator_trail,
};
pub use rgb::{
    RGB_MODE_DARKNESS, RGB_MODE_PULSE, RGB_MODE_RAINBOW, RGB_MODE_RANDOM, RgbColorAnimator,
};
pub use tee_tail::{
    TEE_TAIL_COLOR_RGB, TEE_TAIL_COLOR_SOLID, TEE_TAIL_COLOR_SPEED, TEE_TAIL_COLOR_TEE,
    TEE_TAIL_STYLE_HELIX, TEE_TAIL_STYLE_NEON_GLOW, TEE_TAIL_STYLE_PLASMA_ORBS,
    TEE_TAIL_STYLE_SIMPLE, TEE_TAIL_STYLE_SPARKLE_PIXELS, TeeTailInput, TeeTailTracker, TrailNode,
};
pub use accidental_press::{
    AirPauseCommandKind, has_solid_surface_below, is_pause_or_spec_chat_command,
    is_standing_on_players, parse_pause_or_spec_chat_command, should_block_midair_action,
};
pub use freeze_kill::FreezeKillTracker;
pub use freeze_timer::{
    FreezeLandingSafety, classify_freeze_outcome, evaluate_freeze_landing_safety,
    format_freeze_seconds, freeze_timer_color, render_freeze_timer_text,
};
pub use frozen_hammer::{
    FROZEN_FILTER_DARKEN, FROZEN_FILTER_DESATURATE, FROZEN_FILTER_ICE, FROZEN_FILTER_OFF,
    FROZEN_FILTER_PULSE, FROZEN_HAMMER_SCOPE_ALL, FROZEN_HAMMER_SCOPE_OWN,
    FROZEN_HAMMER_SCOPE_TEAMMATES, apply_frozen_skin_filter, resolve_frozen_selected_weapon,
    should_show_frozen_hammer_icon,
};
pub use hook_wheel::{
    HOOK_WHEEL_ENDLESS_INFINITY, HOOK_WHEEL_ENDLESS_RING, HookWheelInput, HookWheelTracker,
    hook_countdown_color, hook_countdown_progress, interpolate_hook_tick,
};
pub use identity_hide::{
    DEFAULT_IDENTITY_HIDE_ALIAS, is_identity_hidden_client, mask_identity_text,
    resolve_identity_alias,
};
pub use voting_ext::{
    DEFAULT_AUTO_VOTE_FAR_TEXT, QueuedVote, ServerVoteNotice, VoteCallKind, VoteExtTracker,
    find_vote_caller_id, format_auto_vote_far_message, is_map_change_vote,
    is_option_change_vote, parse_server_vote_chat,
};
