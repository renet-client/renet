//! Declarative `re_*` console command and setting registry for ReNet Extented.

use std::fmt::Write;

/// Allowed value domain for an extended setting or console command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandValueKind {
    Bool,
    Int {
        min: i32,
        max: i32,
        unit: &'static str,
    },
    Choice {
        choices: &'static [&'static str],
    },
    Color,
    Text,
}

/// Specification of a `re_*` extended setting exposed to console and UI tooltips.
#[derive(Clone, Copy, Debug)]
pub struct ExtCommandSpec {
    pub name: &'static str,
    pub legacy_name: &'static str,
    pub kind: CommandValueKind,
    pub help: &'static str,
}

/// Tooltip descriptor required by every UI widget in `renet-extented`.
#[derive(Clone, Copy, Debug)]
pub struct CommandHint<'a> {
    pub name: &'a str,
    pub kind: CommandValueKind,
}

impl<'a> CommandHint<'a> {
    /// Creates an explicit tooltip hint descriptor for a console command.
    pub const fn new(name: &'a str, kind: CommandValueKind) -> Self {
        Self { name, kind }
    }
}

impl From<&'static ExtCommandSpec> for CommandHint<'static> {
    fn from(spec: &'static ExtCommandSpec) -> Self {
        Self {
            name: spec.name,
            kind: spec.kind,
        }
    }
}

impl ExtCommandSpec {
    /// Returns the `Console::register` parameter format string.
    pub fn console_params(&self) -> &'static str {
        match self.kind {
            CommandValueKind::Bool => "?i[0|1]",
            CommandValueKind::Int { .. }
            | CommandValueKind::Choice { .. }
            | CommandValueKind::Color => "?i[value]",
            CommandValueKind::Text => "?r[value]",
        }
    }
}

/// Formats a localized hover tooltip showing the console command and valid input.
pub fn format_command_tooltip(hint: CommandHint<'_>, localize: impl Fn(&str) -> String) -> String {
    let mut out = format!("{}: {}", localize("Command"), hint.name);
    match hint.kind {
        CommandValueKind::Bool => {
            let _ = write!(out, "\n{}: 0 / 1", localize("Input"));
        }
        CommandValueKind::Int { min, max, unit } => {
            let _ = write!(out, "\n{}: {}..{}", localize("Range"), min, max);
            if !unit.is_empty() {
                let _ = write!(out, " {unit}");
            }
        }
        CommandValueKind::Choice { choices } => {
            let _ = write!(out, "\n{}: ", localize("Options"));
            for (i, label) in choices.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                let _ = write!(out, "{}: {}", i, localize(label));
            }
        }
        CommandValueKind::Color => {
            let _ = write!(out, "\n{}: <packed-hsl>", localize("Input"));
        }
        CommandValueKind::Text => {
            let _ = write!(out, "\n{}: <{}>", localize("Input"), localize("text"));
        }
    }
    out
}

/// Formats a short English domain summary for console output.
pub fn format_console_domain(kind: CommandValueKind) -> String {
    match kind {
        CommandValueKind::Bool => "0 / 1".to_owned(),
        CommandValueKind::Int { min, max, unit } => {
            if unit.is_empty() {
                format!("{min}..{max}")
            } else {
                format!("{min}..{max} {unit}")
            }
        }
        CommandValueKind::Choice { choices } => {
            let mut out = String::new();
            for (i, label) in choices.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                let _ = write!(out, "{i}: {label}");
            }
            out
        }
        CommandValueKind::Color => "<packed-hsl>".to_owned(),
        CommandValueKind::Text => "<text>".to_owned(),
    }
}

pub const CMD_CUSTOM_FONT: ExtCommandSpec = ExtCommandSpec {
    name: "re_custom_font",
    legacy_name: "ext_custom_font",
    kind: CommandValueKind::Text,
    help: "Custom UI font face name",
};
pub const CMD_FONT_SIZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_font_size",
    legacy_name: "ext_font_size",
    kind: CommandValueKind::Int {
        min: 70,
        max: 150,
        unit: "%",
    },
    help: "UI font scale percentage",
};
pub const CMD_HAMMER_MODE: ExtCommandSpec = ExtCommandSpec {
    name: "re_hammer_mode",
    legacy_name: "ext_hammer_mode",
    kind: CommandValueKind::Choice {
        choices: &["Normal", "Rotate with cursor", "Rotate with cursor like gun"],
    },
    help: "Hammer rendering mode",
};
pub const CMD_EMOTE_WHEEL_ANIM_MS: ExtCommandSpec = ExtCommandSpec {
    name: "re_emote_wheel_anim_ms",
    legacy_name: "ext_emote_wheel_anim_ms",
    kind: CommandValueKind::Int {
        min: 0,
        max: 1000,
        unit: "ms",
    },
    help: "Emote wheel animation duration in ms (0 disables)",
};
pub const CMD_EMOTE_WHEEL_ANIM_MODE: ExtCommandSpec = ExtCommandSpec {
    name: "re_emote_wheel_anim_mode",
    legacy_name: "ext_emote_wheel_anim_mode",
    kind: CommandValueKind::Choice {
        choices: &["Standard", "One by one"],
    },
    help: "Emote wheel opening animation style",
};
pub const CMD_EMOTE_WHEEL_HOVER_SCALE: ExtCommandSpec = ExtCommandSpec {
    name: "re_emote_wheel_hover_scale",
    legacy_name: "ext_emote_wheel_hover_scale",
    kind: CommandValueKind::Bool,
    help: "Enlarge hovered emote wheel icon",
};
pub const CMD_EMOTE_WHEEL_HOVER_ANIM_MS: ExtCommandSpec = ExtCommandSpec {
    name: "re_emote_wheel_hover_anim_ms",
    legacy_name: "re_emote_wheel_hover_anim_ms",
    kind: CommandValueKind::Int {
        min: 0,
        max: 1000,
        unit: "ms",
    },
    help: "Emote wheel hover animation duration in ms (0 disables)",
};
pub const CMD_NAMEPLATE_PING_CIRCLE: ExtCommandSpec = ExtCommandSpec {
    name: "re_nameplate_ping_circle",
    legacy_name: "ext_nameplate_ping_circle",
    kind: CommandValueKind::Bool,
    help: "Show ping indicator circle next to player names",
};
pub const CMD_NAMEPLATE_PING_POSITION: ExtCommandSpec = ExtCommandSpec {
    name: "re_nameplate_ping_position",
    legacy_name: "re_nameplate_ping_position",
    kind: CommandValueKind::Choice {
        choices: &["Left", "Right"],
    },
    help: "Position of the nameplate ping indicator relative to the name",
};
pub const CMD_NAMEPLATE_PING_STYLE: ExtCommandSpec = ExtCommandSpec {
    name: "re_nameplate_ping_style",
    legacy_name: "re_nameplate_ping_style",
    kind: CommandValueKind::Choice {
        choices: &["Circle", "Numbers", "Signal"],
    },
    help: "Visual style of the nameplate ping indicator",
};
pub const CMD_NAMEPLATE_PING_HIDE_MS: ExtCommandSpec = ExtCommandSpec {
    name: "re_nameplate_ping_hide_ms",
    legacy_name: "re_nameplate_ping_hide_ms",
    kind: CommandValueKind::Bool,
    help: "Hide the ms suffix when nameplate ping style is set to Numbers",
};
pub const CMD_NAMEPLATE_COUNTRY: ExtCommandSpec = ExtCommandSpec {
    name: "re_nameplate_country",
    legacy_name: "ext_nameplate_country",
    kind: CommandValueKind::Bool,
    help: "Show country flag next to player names",
};
pub const CMD_WHITE_FEET: ExtCommandSpec = ExtCommandSpec {
    name: "re_white_feet",
    legacy_name: "ext_white_feet",
    kind: CommandValueKind::Bool,
    help: "Use white feet texture variant for custom-colored tees",
};
pub const CMD_FAST_INPUT: ExtCommandSpec = ExtCommandSpec {
    name: "re_fast_input",
    legacy_name: "ext_fast_input",
    kind: CommandValueKind::Bool,
    help: "Enable fast input prediction to reduce visual delay",
};
pub const CMD_FAST_INPUT_AMOUNT: ExtCommandSpec = ExtCommandSpec {
    name: "re_fast_input_amount",
    legacy_name: "ext_fast_input_amount",
    kind: CommandValueKind::Int {
        min: 1,
        max: 100,
        unit: "ms",
    },
    help: "Fast input lookahead window in milliseconds",
};
pub const CMD_FAST_INPUT_OTHERS: ExtCommandSpec = ExtCommandSpec {
    name: "re_fast_input_others",
    legacy_name: "ext_fast_input_others",
    kind: CommandValueKind::Bool,
    help: "Apply fast input lookahead to other players",
};
pub const CMD_FAST_INPUT_REPREDICT_HOOK: ExtCommandSpec = ExtCommandSpec {
    name: "re_fast_input_repredict_hook",
    legacy_name: "ext_fast_input_repredict_hook",
    kind: CommandValueKind::Bool,
    help: "Repredict on mid-tick hook aim change (may lag)",
};
pub const CMD_INPUT_PRED_MODE: ExtCommandSpec = ExtCommandSpec {
    name: "re_input_pred_mode",
    legacy_name: "re_input_pred_mode",
    kind: CommandValueKind::Choice {
        choices: &[
            "Off",
            "TClient",
            "Best",
            "Saiko",
            "Delta",
            "F",
            "Cloud",
            "Meow",
            "Snow",
            "Next",
            "AClient",
            "aX30",
            "aXv2",
            "aXv3",
        ],
    },
    help: "Input prediction engine mode",
};
pub const CMD_INPUT_PRED_AMOUNT_TICKS: ExtCommandSpec = ExtCommandSpec {
    name: "re_input_pred_amount_ticks",
    legacy_name: "re_input_pred_amount_ticks",
    kind: CommandValueKind::Int {
        min: 0,
        max: 1000,
        unit: "0.01 ticks",
    },
    help: "Input prediction lookahead offset in 0.01 ticks",
};
pub const CMD_INPUT_F_AMOUNT: ExtCommandSpec = ExtCommandSpec {
    name: "re_input_f_amount",
    legacy_name: "re_input_f_amount",
    kind: CommandValueKind::Int {
        min: 0,
        max: 5000,
        unit: "0.001 ticks",
    },
    help: "Fine input prediction offset in 0.001 ticks for F mode",
};
pub const CMD_INPUT_BEST_SMOOTHING: ExtCommandSpec = ExtCommandSpec {
    name: "re_input_best_smoothing",
    legacy_name: "re_input_best_smoothing",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Best mode prediction offset attenuation percentage",
};
pub const CMD_INPUT_LATENCY_COMP: ExtCommandSpec = ExtCommandSpec {
    name: "re_input_latency_comp",
    legacy_name: "re_input_latency_comp",
    kind: CommandValueKind::Int {
        min: 0,
        max: 50,
        unit: "%",
    },
    help: "Extra latency compensation percentage for Best/AClient modes",
};
pub const CMD_INPUT_PRED_INTERP: ExtCommandSpec = ExtCommandSpec {
    name: "re_input_pred_interp",
    legacy_name: "re_input_pred_interp",
    kind: CommandValueKind::Choice {
        choices: &[
            "Auto",
            "Linear",
            "Cubic",
            "Smooth",
            "Catmull-Rom",
            "Monotone Hermite",
            "Harmonic PCHIP",
        ],
    },
    help: "Trajectory interpolation profile across predicted ticks",
};
pub const CMD_INPUT_PRED_INTERP_CURVE: ExtCommandSpec = ExtCommandSpec {
    name: "re_input_pred_interp_curve",
    legacy_name: "re_input_pred_interp_curve",
    kind: CommandValueKind::Int {
        min: 1,
        max: 3,
        unit: "",
    },
    help: "Default curve preset for Best/AClient modes (1=Linear, 2=Cubic, 3=Smooth)",
};
pub const CMD_INPUT_ADAPTIVE_JITTER: ExtCommandSpec = ExtCommandSpec {
    name: "re_input_adaptive_jitter",
    legacy_name: "re_input_adaptive_jitter",
    kind: CommandValueKind::Choice {
        choices: &[
            "Off",
            "Auto",
            "Ping variance",
            "RTT + Snap jitter",
            "EWMA + Loss",
        ],
    },
    help: "Dynamic network jitter compensation layered on top of input prediction",
};
pub const CMD_INPUT_BOUNDARY_FILTER: ExtCommandSpec = ExtCommandSpec {
    name: "re_input_boundary_filter",
    legacy_name: "re_input_boundary_filter",
    kind: CommandValueKind::Choice {
        choices: &["Off", "Auto", "Line clamp", "Binary probe", "Axis wall-slide"],
    },
    help: "Prevents extrapolated positions from visually entering walls or freeze",
};
pub const CMD_INPUT_SPLIT_HOOK: ExtCommandSpec = ExtCommandSpec {
    name: "re_input_split_hook",
    legacy_name: "re_input_split_hook",
    kind: CommandValueKind::Bool,
    help: "Use a separate prediction offset for hook rendering",
};
pub const CMD_INPUT_HOOK_AMOUNT_MS: ExtCommandSpec = ExtCommandSpec {
    name: "re_input_hook_amount_ms",
    legacy_name: "re_input_hook_amount_ms",
    kind: CommandValueKind::Int {
        min: 1,
        max: 100,
        unit: "ms",
    },
    help: "Separate hook prediction offset in milliseconds (TClient mode)",
};
pub const CMD_INPUT_HOOK_AMOUNT_TICKS: ExtCommandSpec = ExtCommandSpec {
    name: "re_input_hook_amount_ticks",
    legacy_name: "re_input_hook_amount_ticks",
    kind: CommandValueKind::Int {
        min: 0,
        max: 3000,
        unit: "0.01 ticks",
    },
    help: "Separate hook prediction offset in 0.01 ticks",
};
pub const CMD_INPUT_SNOW_HOOK_LINK: ExtCommandSpec = ExtCommandSpec {
    name: "re_input_snow_hook_link",
    legacy_name: "re_input_snow_hook_link",
    kind: CommandValueKind::Bool,
    help: "Apply hook prediction offset to hooked players (Snow hook link)",
};
pub const CMD_INPUT_OTHERS_SEPARATE: ExtCommandSpec = ExtCommandSpec {
    name: "re_input_others_separate",
    legacy_name: "re_input_others_separate",
    kind: CommandValueKind::Bool,
    help: "Use a separate prediction offset for other players",
};
pub const CMD_INPUT_OTHERS_AMOUNT_MS: ExtCommandSpec = ExtCommandSpec {
    name: "re_input_others_amount_ms",
    legacy_name: "re_input_others_amount_ms",
    kind: CommandValueKind::Int {
        min: 1,
        max: 100,
        unit: "ms",
    },
    help: "Prediction offset for other players in milliseconds (TClient mode)",
};
pub const CMD_INPUT_OTHERS_AMOUNT_TICKS: ExtCommandSpec = ExtCommandSpec {
    name: "re_input_others_amount_ticks",
    legacy_name: "re_input_others_amount_ticks",
    kind: CommandValueKind::Int {
        min: 0,
        max: 1000,
        unit: "0.01 ticks",
    },
    help: "Prediction offset for other players in 0.01 ticks",
};
pub const CMD_INPUT_OTHERS_ONLY_FROZEN: ExtCommandSpec = ExtCommandSpec {
    name: "re_input_others_only_frozen",
    legacy_name: "re_input_others_only_frozen",
    kind: CommandValueKind::Bool,
    help: "Only apply input prediction to other players while they are frozen",
};
pub const CMD_INPUT_OTHERS_IMMEDIATE: ExtCommandSpec = ExtCommandSpec {
    name: "re_input_others_immediate",
    legacy_name: "re_input_others_immediate",
    kind: CommandValueKind::Choice {
        choices: &["Auto", "Immediate", "Smoothed"],
    },
    help: "Whether predicted remote players bypass anti-ping correction smoothing",
};
pub const CMD_ALWAYS_REPREDICT: ExtCommandSpec = ExtCommandSpec {
    name: "re_always_repredict",
    legacy_name: "re_always_repredict",
    kind: CommandValueKind::Bool,
    help: "Re-run client physics prediction every frame",
};
pub const CMD_INPUT_DEBOUNCE: ExtCommandSpec = ExtCommandSpec {
    name: "re_input_debounce",
    legacy_name: "re_input_debounce",
    kind: CommandValueKind::Bool,
    help: "Preserve ultra-short (<1 tick) movement, jump, and hook presses",
};
pub const CMD_SNAP_TAP: ExtCommandSpec = ExtCommandSpec {
    name: "re_snap_tap",
    legacy_name: "re_snap_tap",
    kind: CommandValueKind::Bool,
    help: "Prioritize the most recently pressed Left/Right key when both are held",
};
pub const CMD_SNAP_TAP_DELAY_MS: ExtCommandSpec = ExtCommandSpec {
    name: "re_snap_tap_delay_ms",
    legacy_name: "re_snap_tap_delay_ms",
    kind: CommandValueKind::Int {
        min: 0,
        max: 200,
        unit: "ms",
    },
    help: "Delay in milliseconds before Snap Tap switches direction (0 = instant)",
};
pub const CMD_MICRO_TAP: ExtCommandSpec = ExtCommandSpec {
    name: "re_micro_tap",
    legacy_name: "re_micro_tap",
    kind: CommandValueKind::Bool,
    help: "Guarantee a short movement burst on brief Left/Right taps without blocking held movement",
};
pub const CMD_MICRO_TAP_CONDITION: ExtCommandSpec = ExtCommandSpec {
    name: "re_micro_tap_condition",
    legacy_name: "re_micro_tap_condition",
    kind: CommandValueKind::Choice {
        choices: &["Always", "Ground only", "Air only"],
    },
    help: "When A/D micro-tap limiting applies",
};
pub const CMD_MICRO_TAP_TICKS: ExtCommandSpec = ExtCommandSpec {
    name: "re_micro_tap_ticks",
    legacy_name: "re_micro_tap_ticks",
    kind: CommandValueKind::Int {
        min: 1,
        max: 5,
        unit: "ticks",
    },
    help: "Burst length in game ticks (1 tick = 20 ms) for A/D micro-tap",
};
pub const CMD_AUTO_MARGIN: ExtCommandSpec = ExtCommandSpec {
    name: "re_auto_margin",
    legacy_name: "re_auto_margin",
    kind: CommandValueKind::Bool,
    help: "Automatically adjust prediction margin based on ping and jitter",
};
pub const CMD_FAST_MAP_DOWNLOAD: ExtCommandSpec = ExtCommandSpec {
    name: "re_fast_map_download",
    legacy_name: "re_fast_map_download",
    kind: CommandValueKind::Bool,
    help: "Request map chunks in pipelined batches on 0.6 servers",
};
pub const CMD_FAST_MAP_DOWNLOAD_WINDOW: ExtCommandSpec = ExtCommandSpec {
    name: "re_fast_map_download_window",
    legacy_name: "re_fast_map_download_window",
    kind: CommandValueKind::Int {
        min: 10,
        max: 500,
        unit: "chunks",
    },
    help: "Batch size of map chunks requested during fast map download",
};
pub const CMD_PREDICT_DDNET_TELEPORT: ExtCommandSpec = ExtCommandSpec {
    name: "re_predict_ddnet_teleport",
    legacy_name: "re_predict_ddnet_teleport",
    kind: CommandValueKind::Bool,
    help: "Predict DDNet teleports locally when there is a single destination",
};
pub const CMD_PREDICT_TELE_TO_DEATH: ExtCommandSpec = ExtCommandSpec {
    name: "re_predict_tele_to_death",
    legacy_name: "re_predict_tele_to_death",
    kind: CommandValueKind::Bool,
    help: "Predict death effect for teleports whose exits all lead to death tiles",
};
pub const CMD_PREDICT_DEATH_TILES: ExtCommandSpec = ExtCommandSpec {
    name: "re_predict_death_tiles",
    legacy_name: "re_predict_death_tiles",
    kind: CommandValueKind::Bool,
    help: "Predict death particle effect immediately when touching death tiles",
};
pub const CMD_PREDICT_OTHERS_EFFECTS: ExtCommandSpec = ExtCommandSpec {
    name: "re_predict_others_effects",
    legacy_name: "re_predict_others_effects",
    kind: CommandValueKind::Bool,
    help: "Also show predicted death tile effects for other players",
};
pub const CMD_PREDICT_GRENADE_GORES_TELE: ExtCommandSpec = ExtCommandSpec {
    name: "re_predict_grenade_gores_tele",
    legacy_name: "re_predict_grenade_gores_tele",
    kind: CommandValueKind::Bool,
    help: "Predict Gores weapon-teleport tiles for grenade projectiles",
};
pub const CMD_PREDICT_VANILLA_HAMMER_FIX: ExtCommandSpec = ExtCommandSpec {
    name: "re_predict_vanilla_hammer_fix",
    legacy_name: "re_predict_vanilla_hammer_fix",
    kind: CommandValueKind::Bool,
    help: "Fix vanilla hammer hit prediction when aiming through solid walls",
};
pub const CMD_GORES_MODE: ExtCommandSpec = ExtCommandSpec {
    name: "re_gores_mode",
    legacy_name: "re_gores_mode",
    kind: CommandValueKind::Bool,
    help: "Enable Gores mode",
};
pub const CMD_GORES_RETURN_DELAY_MS: ExtCommandSpec = ExtCommandSpec {
    name: "re_gores_return_delay_ms",
    legacy_name: "re_gores_return_delay_ms",
    kind: CommandValueKind::Int {
        min: 0,
        max: 500,
        unit: "ms",
    },
    help: "Extra delay in milliseconds after the actual hammer reload completes before returning to the previous weapon",
};
pub const CMD_GORES_BUFFER: ExtCommandSpec = ExtCommandSpec {
    name: "re_gores_buffer",
    legacy_name: "re_gores_buffer",
    kind: CommandValueKind::Bool,
    help: "Buffer the next hammer hit during reload (0 discards extra clicks, but keeps the initial switch-and-hit click)",
};
pub const CMD_GORES_HUD_HAMMER: ExtCommandSpec = ExtCommandSpec {
    name: "re_gores_hud_hammer",
    legacy_name: "re_gores_hud_hammer",
    kind: CommandValueKind::Bool,
    help: "Keep the virtual hammer highlighted in the HUD (0 shows the actual weapon, including hammer during attack and reload)",
};
pub const CMD_GORES_NOTIFY_HAMMER: ExtCommandSpec = ExtCommandSpec {
    name: "re_gores_notify_hammer",
    legacy_name: "re_gores_notify_hammer",
    kind: CommandValueKind::Bool,
    help: "Show an animated top-center HUD notification when Gores hammer becomes active or inactive",
};
pub const CMD_GORES_NOTIFY_HAMMER_MS: ExtCommandSpec = ExtCommandSpec {
    name: "re_gores_notify_hammer_ms",
    legacy_name: "re_gores_notify_hammer_ms",
    kind: CommandValueKind::Int {
        min: 50,
        max: 2000,
        unit: "ms",
    },
    help: "Duration of the Gores hammer switch notification bubble in milliseconds",
};
pub const CMD_HUD_WEAPON_ANIM: ExtCommandSpec = ExtCommandSpec {
    name: "re_hud_weapon_anim",
    legacy_name: "re_hud_weapon_anim",
    kind: CommandValueKind::Choice {
        choices: &["Off", "Reduced", "Full"],
    },
    help: "HUD weapon bar switch spring animation (0 = Off, 1 = Reduced, 2 = Full)",
};
pub const CMD_REMOVE_ANTI: ExtCommandSpec = ExtCommandSpec {
    name: "re_remove_anti",
    legacy_name: "ext_remove_anti",
    kind: CommandValueKind::Bool,
    help: "Smoothly remove prediction and antiping while frozen",
};
pub const CMD_REMOVE_ANTI_TICKS: ExtCommandSpec = ExtCommandSpec {
    name: "re_remove_anti_ticks",
    legacy_name: "ext_remove_anti_ticks",
    kind: CommandValueKind::Int {
        min: 0,
        max: 20,
        unit: "ticks (20ms/tick)",
    },
    help: "Freeze ticks before disabling prediction",
};
pub const CMD_REMOVE_ANTI_DELAY_TICKS: ExtCommandSpec = ExtCommandSpec {
    name: "re_remove_anti_delay_ticks",
    legacy_name: "ext_remove_anti_delay_ticks",
    kind: CommandValueKind::Int {
        min: 5,
        max: 150,
        unit: "ticks (20ms/tick)",
    },
    help: "Freeze transition duration in ticks",
};
pub const CMD_UNPRED_OTHERS_IN_FREEZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_unpred_others_in_freeze",
    legacy_name: "ext_unpred_others_in_freeze",
    kind: CommandValueKind::Bool,
    help: "Render other players unpredicted while you are frozen",
};
pub const CMD_PRED_MARGIN_IN_FREEZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_pred_margin_in_freeze",
    legacy_name: "ext_pred_margin_in_freeze",
    kind: CommandValueKind::Bool,
    help: "Override prediction margin while frozen",
};
pub const CMD_PRED_MARGIN_IN_FREEZE_AMOUNT: ExtCommandSpec = ExtCommandSpec {
    name: "re_pred_margin_in_freeze_amount",
    legacy_name: "ext_pred_margin_in_freeze_amount",
    kind: CommandValueKind::Int {
        min: 0,
        max: 2000,
        unit: "ms",
    },
    help: "Prediction margin in milliseconds while frozen",
};
pub const CMD_ANTIPING_IMPROVED: ExtCommandSpec = ExtCommandSpec {
    name: "re_antiping_improved",
    legacy_name: "ext_antiping_improved",
    kind: CommandValueKind::Bool,
    help: "Use improved antiping directional smoothing algorithm",
};
pub const CMD_ANTIPING_STABLE_DIRECTION: ExtCommandSpec = ExtCommandSpec {
    name: "re_antiping_stable_direction",
    legacy_name: "ext_antiping_stable_direction",
    kind: CommandValueKind::Bool,
    help: "Trust stable movement direction in antiping smoothing",
};
pub const CMD_ANTIPING_NEGATIVE_BUFFER: ExtCommandSpec = ExtCommandSpec {
    name: "re_antiping_negative_buffer",
    legacy_name: "ext_antiping_negative_buffer",
    kind: CommandValueKind::Bool,
    help: "Remember movement instability for longer",
};
pub const CMD_ANTIPING_UNCERTAINTY_SCALE: ExtCommandSpec = ExtCommandSpec {
    name: "re_antiping_uncertainty_scale",
    legacy_name: "ext_antiping_uncertainty_scale",
    kind: CommandValueKind::Int {
        min: 25,
        max: 400,
        unit: "%",
    },
    help: "Uncertainty decay duration scale percentage",
};
pub const CMD_HIDE_JOIN_MOTD: ExtCommandSpec = ExtCommandSpec {
    name: "re_hide_join_motd",
    legacy_name: "re_hide_join_motd",
    kind: CommandValueKind::Bool,
    help: "Hide server MOTD popup on join",
};
pub const CMD_SCOREBOARD_ALWAYS_CURSOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_scoreboard_always_cursor",
    legacy_name: "re_scoreboard_always_cursor",
    kind: CommandValueKind::Bool,
    help: "Automatically unlock cursor when opening scoreboard",
};
pub const CMD_AUTO_SELECT_HAMMER: ExtCommandSpec = ExtCommandSpec {
    name: "re_auto_select_hammer",
    legacy_name: "re_auto_select_hammer",
    kind: CommandValueKind::Bool,
    help: "Automatically select hammer when connecting to a server",
};
pub const CMD_CHAT_STRIP_SERVER_PREFIX: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_strip_server_prefix",
    legacy_name: "re_chat_strip_server_prefix",
    kind: CommandValueKind::Bool,
    help: "Remove the '*** ' prefix from server chat messages",
};
pub const CMD_CHAT_STRIP_ECHO_DASH: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_strip_echo_dash",
    legacy_name: "re_chat_strip_echo_dash",
    kind: CommandValueKind::Bool,
    help: "Remove the '— ' dash prefix from echo/client chat messages",
};
pub const CMD_CHAT_HIDE_IDS: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_hide_ids",
    legacy_name: "re_chat_hide_ids",
    kind: CommandValueKind::Bool,
    help: "Hide client IDs in chat even when cl_show_ids is enabled elsewhere",
};
pub const CMD_CHAT_BUBBLE_GAP: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_bubble_gap",
    legacy_name: "re_chat_bubble_gap",
    kind: CommandValueKind::Int {
        min: 0,
        max: 6,
        unit: "px",
    },
    help: "Vertical gap between individual chat message bubbles",
};
pub const CMD_CHAT_BUBBLE_ROUNDING: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_bubble_rounding",
    legacy_name: "re_chat_bubble_rounding",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Chat message bubble corner rounding percentage (0 = sharp, 100 = full)",
};
pub const CMD_CHAT_BUBBLE_CUSTOM_OPACITY: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_bubble_custom_opacity",
    legacy_name: "re_chat_bubble_custom_opacity",
    kind: CommandValueKind::Bool,
    help: "Override chat message bubble background opacity",
};
pub const CMD_CHAT_BUBBLE_OPACITY: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_bubble_opacity",
    legacy_name: "re_chat_bubble_opacity",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Chat message bubble background opacity percentage",
};
pub const CMD_CHAT_TEXT_SELECT: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_text_select",
    legacy_name: "re_chat_text_select",
    kind: CommandValueKind::Bool,
    help: "Allow selecting chat message text (including names) with LMB and copying via Ctrl+C",
};
pub const CMD_CHAT_MULTI_SELECT: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_multi_select",
    legacy_name: "re_chat_multi_select",
    kind: CommandValueKind::Bool,
    help: "Allow holding the multi-select key bind in chat to pick multiple bubbles for Copy, Translate, or Mute",
};
pub const CMD_CHAT_ACCENT_STRIPE: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_accent_stripe",
    legacy_name: "re_chat_accent_stripe",
    kind: CommandValueKind::Bool,
    help: "Draw a message-type colored accent bar on the left edge of chat bubbles",
};
pub const CMD_CHAT_ACTIONS: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_actions",
    legacy_name: "re_chat_actions",
    kind: CommandValueKind::Bool,
    help: "Unlock cursor in chat and allow right-clicking bubbles for Copy, Translate, and Mute",
};
pub const CMD_CHAT_PLAYER_PICKER: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_player_picker",
    legacy_name: "re_chat_player_picker",
    kind: CommandValueKind::Bool,
    help: "Allow opening the spectator-style player mention overlay while chat is open",
};
pub const CMD_CHAT_COMMAND_HINTS: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_command_hints",
    legacy_name: "re_chat_command_hints",
    kind: CommandValueKind::Bool,
    help: "Show interactive /command suggestions above chat input navigable via Up/Down or mouse",
};
pub const CMD_CHAT_FIX_LAYOUT: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_fix_layout",
    legacy_name: "re_chat_fix_layout",
    kind: CommandValueKind::Bool,
    help: "Automatically convert mistyped keyboard layout in matching /commands (e.g. /еуфь 86 -> /team 86)",
};
pub const CMD_CHAT_SHOW_LAYOUT: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_show_layout",
    legacy_name: "re_chat_show_layout",
    kind: CommandValueKind::Bool,
    help: "Show the active keyboard layout code to the left of the chat input prefix",
};
pub const CMD_CHAT_SAVE_DRAFT: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_save_draft",
    legacy_name: "re_chat_save_draft",
    kind: CommandValueKind::Bool,
    help: "Keep unfinished chat text when closing and reopening chat",
};
pub const CMD_CHAT_DRAFT_SHARE_MODES: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_draft_share_modes",
    legacy_name: "re_chat_draft_share_modes",
    kind: CommandValueKind::Bool,
    help: "Share saved chat draft between all chat and team chat",
};
pub const CMD_CHAT_DRAFT_RESET_SECS: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_draft_reset_secs",
    legacy_name: "re_chat_draft_reset_secs",
    kind: CommandValueKind::Int {
        min: 0,
        max: 3600,
        unit: "s",
    },
    help: "Reset saved chat draft after this many seconds (0 = never)",
};
pub const CMD_CHAT_DRAFT_SAVED_NOTIFY: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_draft_saved_notify",
    legacy_name: "re_chat_draft_saved_notify",
    kind: CommandValueKind::Bool,
    help: "Show a notification center toast when a chat draft is saved",
};
pub const CMD_CHAT_DRAFT_RESET_NOTIFY: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_draft_reset_notify",
    legacy_name: "re_chat_draft_reset_notify",
    kind: CommandValueKind::Bool,
    help: "Show a notification center toast when a saved chat draft expires",
};
pub const CMD_CHAT_SCROLL: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_scroll",
    legacy_name: "re_chat_scroll",
    kind: CommandValueKind::Bool,
    help: "Allow scrolling chat history on hover with mouse wheel and scrollbar",
};
pub const CMD_CHAT_SCROLLBAR_SIDE: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_scrollbar_side",
    legacy_name: "re_chat_scrollbar_side",
    kind: CommandValueKind::Choice {
        choices: &["Left", "Right"],
    },
    help: "Side where the chat history scrollbar appears (0 = Left, 1 = Right)",
};
pub const CMD_CHAT_ANIM_OPEN: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_anim_open",
    legacy_name: "re_chat_anim_open",
    kind: CommandValueKind::Bool,
    help: "Smoothly animate opening, closing, and expanding chat",
};
pub const CMD_CHAT_ANIM_MESSAGES: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_anim_messages",
    legacy_name: "re_chat_anim_messages",
    kind: CommandValueKind::Bool,
    help: "Smoothly slide and fade incoming and shifted chat messages",
};
pub const CMD_CHAT_ANIM_TYPING: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_anim_typing",
    legacy_name: "re_chat_anim_typing",
    kind: CommandValueKind::Bool,
    help: "Smoothly animate typed and erased characters in the chat input line",
};
pub const CMD_CHAT_ANIM_CURSOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_anim_cursor",
    legacy_name: "re_chat_anim_cursor",
    kind: CommandValueKind::Bool,
    help: "Smoothly interpolate chat cursor movement and soft blinking",
};
pub const CMD_CHAT_TRANSLATE_PROVIDER: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_translate_provider",
    legacy_name: "re_chat_translate_provider",
    kind: CommandValueKind::Choice {
        choices: &["Google", "LibreTranslate"],
    },
    help: "Translation provider for chat messages (0 = Google, 1 = LibreTranslate)",
};
pub const CMD_CHAT_TRANSLATE_TARGET: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_translate_target",
    legacy_name: "re_chat_translate_target",
    kind: CommandValueKind::Text,
    help: "Target translation language code ('auto' = match client language)",
};
pub const CMD_CHAT_TRANSLATE_CMD: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_translate_cmd",
    legacy_name: "re_chat_translate_cmd",
    kind: CommandValueKind::Text,
    help: "Chat translate command prefix (default: !t)",
};
pub const CMD_CHAT_TRANSLATE_INSTANT: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_translate_instant",
    legacy_name: "re_chat_translate_instant",
    kind: CommandValueKind::Bool,
    help: "Send translated chat input automatically without editing (0 = off, 1 = on)",
};
pub const CMD_CHAT_TRANSLATE_LIBRE_URL: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_translate_libre_url",
    legacy_name: "re_chat_translate_libre_url",
    kind: CommandValueKind::Text,
    help: "LibreTranslate /translate HTTP endpoint URL",
};
pub const CMD_CHAT_TRANSLATE_LIBRE_KEY: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_translate_libre_key",
    legacy_name: "re_chat_translate_libre_key",
    kind: CommandValueKind::Text,
    help: "Optional API key for LibreTranslate",
};
pub const CMD_JUMP_HEIGHT: ExtCommandSpec = ExtCommandSpec {
    name: "re_jump_height",
    legacy_name: "re_jump_height",
    kind: CommandValueKind::Bool,
    help: "Draw a vertical line showing maximum jump height",
};
pub const CMD_JUMP_HEIGHT_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_jump_height_color",
    legacy_name: "re_jump_height_color",
    kind: CommandValueKind::Color,
    help: "Color of the jump height line (packed HSLA)",
};
pub const CMD_JUMP_HEIGHT_SIZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_jump_height_size",
    legacy_name: "re_jump_height_size",
    kind: CommandValueKind::Int {
        min: 0,
        max: 20,
        unit: "",
    },
    help: "Thickness of the jump height line",
};
pub const CMD_JUMP_HEIGHT_ALPHA: ExtCommandSpec = ExtCommandSpec {
    name: "re_jump_height_alpha",
    legacy_name: "re_jump_height_alpha",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Opacity of the jump height line",
};
pub const CMD_JUMP_HEIGHT_CEILING_STOP: ExtCommandSpec = ExtCommandSpec {
    name: "re_jump_height_ceiling_stop",
    legacy_name: "re_jump_height_ceiling_stop",
    kind: CommandValueKind::Bool,
    help: "Stop jump height indicator at solid ceilings",
};
pub const CMD_JUMP_HEIGHT_HIDE_NO_JUMP: ExtCommandSpec = ExtCommandSpec {
    name: "re_jump_height_hide_no_jump",
    legacy_name: "re_jump_height_hide_no_jump",
    kind: CommandValueKind::Bool,
    help: "Hide jump height indicator when air jump is unavailable",
};
pub const CMD_INFO_PANEL: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel",
    legacy_name: "re_info_panel",
    kind: CommandValueKind::Bool,
    help: "Replace right-side movement info box with customizable info panel",
};
pub const CMD_INFO_PANEL_ANCHOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_anchor",
    legacy_name: "re_info_panel_anchor",
    kind: CommandValueKind::Choice {
        choices: &["Bottom", "Center", "Top"],
    },
    help: "Vertical anchor of the right-side info panel",
};
pub const CMD_INFO_PANEL_OFFSET_Y: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_offset_y",
    legacy_name: "re_info_panel_offset_y",
    kind: CommandValueKind::Int {
        min: -150,
        max: 150,
        unit: "",
    },
    help: "Vertical offset of the info panel",
};
pub const CMD_INFO_PANEL_WIDTH: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_width",
    legacy_name: "re_info_panel_width",
    kind: CommandValueKind::Int {
        min: 55,
        max: 140,
        unit: "",
    },
    help: "Minimum width of the info panel",
};
pub const CMD_INFO_PANEL_FIT_WIDTH: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_fit_width",
    legacy_name: "re_info_panel_fit_width",
    kind: CommandValueKind::Choice {
        choices: &["Off", "When labels hidden", "Always"],
    },
    help: "Collapse empty horizontal space in the info panel",
};
pub const CMD_INFO_PANEL_FONT_SIZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_font_size",
    legacy_name: "re_info_panel_font_size",
    kind: CommandValueKind::Int {
        min: 45,
        max: 100,
        unit: "",
    },
    help: "Info panel font size (in tenths of HUD units, 60 = 6.0)",
};
pub const CMD_INFO_PANEL_ROUNDING: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_rounding",
    legacy_name: "re_info_panel_rounding",
    kind: CommandValueKind::Int {
        min: 0,
        max: 10,
        unit: "",
    },
    help: "Corner rounding radius of the info panel",
};
pub const CMD_INFO_PANEL_BG_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_bg_color",
    legacy_name: "re_info_panel_bg_color",
    kind: CommandValueKind::Color,
    help: "Background color of the info panel (packed HSLA)",
};
pub const CMD_INFO_PANEL_BG_ALPHA: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_bg_alpha",
    legacy_name: "re_info_panel_bg_alpha",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Background opacity of the info panel",
};
pub const CMD_INFO_PANEL_TEXT_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_text_color",
    legacy_name: "re_info_panel_text_color",
    kind: CommandValueKind::Color,
    help: "Value text color of the info panel (packed HSLA)",
};
pub const CMD_INFO_PANEL_TEXT_ALPHA: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_text_alpha",
    legacy_name: "re_info_panel_text_alpha",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Text opacity of the info panel",
};
pub const CMD_INFO_PANEL_LABEL_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_label_color",
    legacy_name: "re_info_panel_label_color",
    kind: CommandValueKind::Color,
    help: "Label color of the info panel (packed HSLA)",
};
pub const CMD_INFO_PANEL_ACCENT: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_accent",
    legacy_name: "re_info_panel_accent",
    kind: CommandValueKind::Bool,
    help: "Show accent bar on the left edge of the info panel",
};
pub const CMD_INFO_PANEL_ACCENT_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_accent_color",
    legacy_name: "re_info_panel_accent_color",
    kind: CommandValueKind::Color,
    help: "Accent color of the info panel (packed HSLA)",
};
pub const CMD_INFO_PANEL_LABELS: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_labels",
    legacy_name: "re_info_panel_labels",
    kind: CommandValueKind::Choice {
        choices: &["Short", "Full", "Hidden"],
    },
    help: "Label text mode in the info panel",
};
pub const CMD_INFO_PANEL_ICONS: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_icons",
    legacy_name: "re_info_panel_icons",
    kind: CommandValueKind::Bool,
    help: "Show item icons in the info panel",
};
pub const CMD_INFO_PANEL_ICONS_POSITION: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_icons_position",
    legacy_name: "re_info_panel_icons_position",
    kind: CommandValueKind::Choice {
        choices: &["Left", "Right"],
    },
    help: "Position of item icons in the info panel",
};
pub const CMD_INFO_PANEL_DIVIDERS: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_dividers",
    legacy_name: "re_info_panel_dividers",
    kind: CommandValueKind::Bool,
    help: "Show subtle dividers between logical item groups in the info panel",
};
pub const CMD_INFO_PANEL_COMPACT: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_compact",
    legacy_name: "re_info_panel_compact",
    kind: CommandValueKind::Choice {
        choices: &["Separate X/Y", "Single line"],
    },
    help: "Coordinate and velocity layout in the info panel",
};
pub const CMD_INFO_PANEL_DYNAMIC_COLORS: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_dynamic_colors",
    legacy_name: "re_info_panel_dynamic_colors",
    kind: CommandValueKind::Bool,
    help: "Colorize ping, velocity changes, and low race time dynamically",
};
pub const CMD_INFO_PANEL_12H: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_12h",
    legacy_name: "re_info_panel_12h",
    kind: CommandValueKind::Bool,
    help: "Use 12-hour clock format for local time in the info panel",
};
pub const CMD_INFO_PANEL_SECONDS: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_seconds",
    legacy_name: "re_info_panel_seconds",
    kind: CommandValueKind::Bool,
    help: "Show seconds for local time in the info panel",
};
pub const CMD_INFO_PANEL_TIMEZONE: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_timezone",
    legacy_name: "re_info_panel_timezone",
    kind: CommandValueKind::Bool,
    help: "Show local timezone in parentheses next to local time",
};
pub const CMD_INFO_PANEL_TIMEZONE_FORMAT: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_timezone_format",
    legacy_name: "re_info_panel_timezone_format",
    kind: CommandValueKind::Choice {
        choices: &["UTC+X", "+XX:XX"],
    },
    help: "Timezone format for local time in the info panel",
};
pub const CMD_INFO_PANEL_PING_MS: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_ping_ms",
    legacy_name: "re_info_panel_ping_ms",
    kind: CommandValueKind::Bool,
    help: "Show 'ms' suffix next to ping value",
};
pub const CMD_INFO_PANEL_PRED_MS: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_pred_ms",
    legacy_name: "re_info_panel_pred_ms",
    kind: CommandValueKind::Bool,
    help: "Show 'ms' suffix next to prediction value",
};
pub const CMD_INFO_PANEL_FPS_CUR: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_fps_cur",
    legacy_name: "re_info_panel_fps_cur",
    kind: CommandValueKind::Bool,
    help: "Show current FPS in the info panel",
};
pub const CMD_INFO_PANEL_FPS_AVG: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_fps_avg",
    legacy_name: "re_info_panel_fps_avg",
    kind: CommandValueKind::Bool,
    help: "Show rolling average FPS in the info panel",
};
pub const CMD_INFO_PANEL_FPS_MAX: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_fps_max",
    legacy_name: "re_info_panel_fps_max",
    kind: CommandValueKind::Bool,
    help: "Show rolling max FPS in the info panel",
};
pub const CMD_FROZEN_TEES: ExtCommandSpec = ExtCommandSpec {
    name: "re_frozen_tees",
    legacy_name: "re_frozen_tees",
    kind: CommandValueKind::Bool,
    help: "Show frozen teammates HUD display",
};
pub const CMD_FROZEN_TEES_LAYOUT: ExtCommandSpec = ExtCommandSpec {
    name: "re_frozen_tees_layout",
    legacy_name: "re_frozen_tees_layout",
    kind: CommandValueKind::Choice {
        choices: &["Horizontal", "Vertical left", "Vertical right"],
    },
    help: "Layout orientation of frozen tees display",
};
pub const CMD_FROZEN_TEES_SKINS: ExtCommandSpec = ExtCommandSpec {
    name: "re_frozen_tees_skins",
    legacy_name: "re_frozen_tees_skins",
    kind: CommandValueKind::Bool,
    help: "Use darkened player skins instead of ninja for frozen tees",
};
pub const CMD_FROZEN_TEES_TEAM_ONLY: ExtCommandSpec = ExtCommandSpec {
    name: "re_frozen_tees_team_only",
    legacy_name: "re_frozen_tees_team_only",
    kind: CommandValueKind::Bool,
    help: "Only show frozen tees display when inside a team",
};
pub const CMD_FROZEN_TEES_TEXT: ExtCommandSpec = ExtCommandSpec {
    name: "re_frozen_tees_text",
    legacy_name: "re_frozen_tees_text",
    kind: CommandValueKind::Choice {
        choices: &["Off", "Alive / Total", "Frozen / Total"],
    },
    help: "Show frozen/alive teammate counter text",
};
pub const CMD_FROZEN_TEES_SIZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_frozen_tees_size",
    legacy_name: "re_frozen_tees_size",
    kind: CommandValueKind::Int {
        min: 8,
        max: 27,
        unit: "",
    },
    help: "Tee size in frozen tees display",
};
pub const CMD_FROZEN_TEES_MAX_ROWS: ExtCommandSpec = ExtCommandSpec {
    name: "re_frozen_tees_max_rows",
    legacy_name: "re_frozen_tees_max_rows",
    kind: CommandValueKind::Int {
        min: 1,
        max: 6,
        unit: "",
    },
    help: "Maximum rows (horizontal) or columns (vertical) in frozen tees display",
};
pub const CMD_OUTLINE: ExtCommandSpec = ExtCommandSpec {
    name: "re_outline",
    legacy_name: "re_outline",
    kind: CommandValueKind::Bool,
    help: "Enable tile outlines",
};
pub const CMD_OUTLINE_ENTITIES: ExtCommandSpec = ExtCommandSpec {
    name: "re_outline_entities",
    legacy_name: "re_outline_entities",
    kind: CommandValueKind::Bool,
    help: "Only show tile outlines when entities overlay is active",
};
pub const CMD_OUTLINE_SOLID: ExtCommandSpec = ExtCommandSpec {
    name: "re_outline_solid",
    legacy_name: "re_outline_solid",
    kind: CommandValueKind::Bool,
    help: "Outline solid and unhookable tiles",
};
pub const CMD_OUTLINE_WIDTH_SOLID: ExtCommandSpec = ExtCommandSpec {
    name: "re_outline_width_solid",
    legacy_name: "re_outline_width_solid",
    kind: CommandValueKind::Int {
        min: 1,
        max: 16,
        unit: "",
    },
    help: "Outline width for solid tiles",
};
pub const CMD_OUTLINE_COLOR_SOLID: ExtCommandSpec = ExtCommandSpec {
    name: "re_outline_color_solid",
    legacy_name: "re_outline_color_solid",
    kind: CommandValueKind::Color,
    help: "Outline color for solid tiles (packed HSLA with alpha)",
};
pub const CMD_OUTLINE_FREEZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_outline_freeze",
    legacy_name: "re_outline_freeze",
    kind: CommandValueKind::Bool,
    help: "Outline freeze and deep freeze tiles",
};
pub const CMD_OUTLINE_WIDTH_FREEZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_outline_width_freeze",
    legacy_name: "re_outline_width_freeze",
    kind: CommandValueKind::Int {
        min: 1,
        max: 16,
        unit: "",
    },
    help: "Outline width for freeze tiles",
};
pub const CMD_OUTLINE_COLOR_FREEZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_outline_color_freeze",
    legacy_name: "re_outline_color_freeze",
    kind: CommandValueKind::Color,
    help: "Outline color for freeze tiles (packed HSLA with alpha)",
};
pub const CMD_OUTLINE_UNFREEZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_outline_unfreeze",
    legacy_name: "re_outline_unfreeze",
    kind: CommandValueKind::Bool,
    help: "Outline unfreeze and undeep tiles",
};
pub const CMD_OUTLINE_WIDTH_UNFREEZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_outline_width_unfreeze",
    legacy_name: "re_outline_width_unfreeze",
    kind: CommandValueKind::Int {
        min: 1,
        max: 16,
        unit: "",
    },
    help: "Outline width for unfreeze tiles",
};
pub const CMD_OUTLINE_COLOR_UNFREEZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_outline_color_unfreeze",
    legacy_name: "re_outline_color_unfreeze",
    kind: CommandValueKind::Color,
    help: "Outline color for unfreeze tiles (packed HSLA with alpha)",
};
pub const CMD_OUTLINE_KILL: ExtCommandSpec = ExtCommandSpec {
    name: "re_outline_kill",
    legacy_name: "re_outline_kill",
    kind: CommandValueKind::Bool,
    help: "Outline kill tiles",
};
pub const CMD_OUTLINE_WIDTH_KILL: ExtCommandSpec = ExtCommandSpec {
    name: "re_outline_width_kill",
    legacy_name: "re_outline_width_kill",
    kind: CommandValueKind::Int {
        min: 1,
        max: 16,
        unit: "",
    },
    help: "Outline width for kill tiles",
};
pub const CMD_OUTLINE_COLOR_KILL: ExtCommandSpec = ExtCommandSpec {
    name: "re_outline_color_kill",
    legacy_name: "re_outline_color_kill",
    kind: CommandValueKind::Color,
    help: "Outline color for kill tiles (packed HSLA with alpha)",
};
pub const CMD_OUTLINE_TELE: ExtCommandSpec = ExtCommandSpec {
    name: "re_outline_tele",
    legacy_name: "re_outline_tele",
    kind: CommandValueKind::Bool,
    help: "Outline teleporter tiles",
};
pub const CMD_OUTLINE_WIDTH_TELE: ExtCommandSpec = ExtCommandSpec {
    name: "re_outline_width_tele",
    legacy_name: "re_outline_width_tele",
    kind: CommandValueKind::Int {
        min: 1,
        max: 16,
        unit: "",
    },
    help: "Outline width for teleporter tiles",
};
pub const CMD_OUTLINE_COLOR_TELE: ExtCommandSpec = ExtCommandSpec {
    name: "re_outline_color_tele",
    legacy_name: "re_outline_color_tele",
    kind: CommandValueKind::Color,
    help: "Outline color for teleporter tiles (packed HSLA with alpha)",
};
pub const CMD_RGB_TEES: ExtCommandSpec = ExtCommandSpec {
    name: "re_rgb_tees",
    legacy_name: "re_rgb_tees",
    kind: CommandValueKind::Bool,
    help: "Apply RGB color animation to your tee",
};
pub const CMD_RGB_WEAPONS: ExtCommandSpec = ExtCommandSpec {
    name: "re_rgb_weapons",
    legacy_name: "re_rgb_weapons",
    kind: CommandValueKind::Bool,
    help: "Apply RGB color animation to weapons",
};
pub const CMD_RGB_HOOK: ExtCommandSpec = ExtCommandSpec {
    name: "re_rgb_hook",
    legacy_name: "re_rgb_hook",
    kind: CommandValueKind::Bool,
    help: "Apply RGB color animation to hook",
};
pub const CMD_RGB_OTHERS: ExtCommandSpec = ExtCommandSpec {
    name: "re_rgb_others",
    legacy_name: "re_rgb_others",
    kind: CommandValueKind::Bool,
    help: "Apply RGB color animation to other players",
};
pub const CMD_RGB_MODE: ExtCommandSpec = ExtCommandSpec {
    name: "re_rgb_mode",
    legacy_name: "re_rgb_mode",
    kind: CommandValueKind::Choice {
        choices: &["Rainbow", "Pulse", "Darkness", "Random"],
    },
    help: "RGB color cycle mode",
};
pub const CMD_RGB_SPEED: ExtCommandSpec = ExtCommandSpec {
    name: "re_rgb_speed",
    legacy_name: "re_rgb_speed",
    kind: CommandValueKind::Int {
        min: 0,
        max: 1000,
        unit: "%",
    },
    help: "RGB color animation speed percentage",
};
pub const CMD_TEE_TAIL: ExtCommandSpec = ExtCommandSpec {
    name: "re_tee_tail",
    legacy_name: "re_tee_tail",
    kind: CommandValueKind::Bool,
    help: "Enable motion trail behind tees",
};
pub const CMD_TEE_TAIL_OTHERS: ExtCommandSpec = ExtCommandSpec {
    name: "re_tee_tail_others",
    legacy_name: "re_tee_tail_others",
    kind: CommandValueKind::Bool,
    help: "Show tee tails for other players",
};
pub const CMD_TEE_TAIL_FADE: ExtCommandSpec = ExtCommandSpec {
    name: "re_tee_tail_fade",
    legacy_name: "re_tee_tail_fade",
    kind: CommandValueKind::Bool,
    help: "Fade tee tail opacity along its length",
};
pub const CMD_TEE_TAIL_TAPER: ExtCommandSpec = ExtCommandSpec {
    name: "re_tee_tail_taper",
    legacy_name: "re_tee_tail_taper",
    kind: CommandValueKind::Bool,
    help: "Taper tee tail width along its length",
};
pub const CMD_TEE_TAIL_COLOR_MODE: ExtCommandSpec = ExtCommandSpec {
    name: "re_tee_tail_color_mode",
    legacy_name: "re_tee_tail_color_mode",
    kind: CommandValueKind::Choice {
        choices: &["Solid", "Tee color", "RGB", "Speed"],
    },
    help: "Tee tail coloring mode",
};
pub const CMD_TEE_TAIL_STYLE: ExtCommandSpec = ExtCommandSpec {
    name: "re_tee_tail_style",
    legacy_name: "re_tee_tail_style",
    kind: CommandValueKind::Choice {
        choices: &[
            "Simple",
            "Sparkle pixels",
            "Neon glow",
            "Helix",
            "Plasma orbs",
            "New Year",
            "Constellation",
        ],
    },
    help: "Visual rendering style of tee tail",
};
pub const CMD_TEE_TAIL_SPARKLE_DENSITY: ExtCommandSpec = ExtCommandSpec {
    name: "re_tee_tail_sparkle_density",
    legacy_name: "re_tee_tail_sparkle_density",
    kind: CommandValueKind::Int {
        min: 1,
        max: 8,
        unit: "",
    },
    help: "Number of sparkle particles emitted per tick",
};
pub const CMD_TEE_TAIL_SPARKLE_SIZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_tee_tail_sparkle_size",
    legacy_name: "re_tee_tail_sparkle_size",
    kind: CommandValueKind::Int {
        min: 50,
        max: 250,
        unit: "%",
    },
    help: "Sparkle pixel and glint size percentage",
};
pub const CMD_TEE_TAIL_SPARKLE_SPREAD: ExtCommandSpec = ExtCommandSpec {
    name: "re_tee_tail_sparkle_spread",
    legacy_name: "re_tee_tail_sparkle_spread",
    kind: CommandValueKind::Int {
        min: 20,
        max: 250,
        unit: "%",
    },
    help: "Sparkle trail scatter radius percentage",
};
pub const CMD_TEE_TAIL_SPARKLE_SPEED: ExtCommandSpec = ExtCommandSpec {
    name: "re_tee_tail_sparkle_speed",
    legacy_name: "re_tee_tail_sparkle_speed",
    kind: CommandValueKind::Int {
        min: 0,
        max: 300,
        unit: "%",
    },
    help: "Sparkle twinkle and drift speed percentage",
};
pub const CMD_TEE_TAIL_HELIX_COUNT: ExtCommandSpec = ExtCommandSpec {
    name: "re_tee_tail_helix_count",
    legacy_name: "re_tee_tail_helix_count",
    kind: CommandValueKind::Int {
        min: 2,
        max: 4,
        unit: "",
    },
    help: "Number of strands in Helix tee tail style (2, 3, or 4)",
};
pub const CMD_TEE_TAIL_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_tee_tail_color",
    legacy_name: "re_tee_tail_color",
    kind: CommandValueKind::Color,
    help: "Solid tee tail color (packed HSLA)",
};
pub const CMD_TEE_TAIL_WIDTH: ExtCommandSpec = ExtCommandSpec {
    name: "re_tee_tail_width",
    legacy_name: "re_tee_tail_width",
    kind: CommandValueKind::Int {
        min: 0,
        max: 20,
        unit: "",
    },
    help: "Tee tail width (0 = thin line)",
};
pub const CMD_TEE_TAIL_LENGTH: ExtCommandSpec = ExtCommandSpec {
    name: "re_tee_tail_length",
    legacy_name: "re_tee_tail_length",
    kind: CommandValueKind::Int {
        min: 5,
        max: 200,
        unit: "",
    },
    help: "Tee tail history length in ticks",
};
pub const CMD_TEE_TAIL_ALPHA: ExtCommandSpec = ExtCommandSpec {
    name: "re_tee_tail_alpha",
    legacy_name: "re_tee_tail_alpha",
    kind: CommandValueKind::Int {
        min: 1,
        max: 100,
        unit: "%",
    },
    help: "Tee tail opacity percentage",
};
pub const CMD_BG_DRAW_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_bg_draw_color",
    legacy_name: "re_bg_draw_color",
    kind: CommandValueKind::Color,
    help: "Cursor draw stroke color (packed HSLA)",
};
pub const CMD_BG_DRAW_WIDTH: ExtCommandSpec = ExtCommandSpec {
    name: "re_bg_draw_width",
    legacy_name: "re_bg_draw_width",
    kind: CommandValueKind::Int {
        min: 1,
        max: 50,
        unit: "",
    },
    help: "Cursor draw stroke width",
};
pub const CMD_BG_DRAW_FADE_TIME: ExtCommandSpec = ExtCommandSpec {
    name: "re_bg_draw_fade_time",
    legacy_name: "re_bg_draw_fade_time",
    kind: CommandValueKind::Int {
        min: 0,
        max: 600,
        unit: "s",
    },
    help: "Seconds until cursor draw strokes fade out (0 = never)",
};
pub const CMD_BG_DRAW_MAX_ITEMS: ExtCommandSpec = ExtCommandSpec {
    name: "re_bg_draw_max_items",
    legacy_name: "re_bg_draw_max_items",
    kind: CommandValueKind::Int {
        min: 0,
        max: 2048,
        unit: "",
    },
    help: "Maximum number of cursor draw strokes kept in world",
};
pub const CMD_PLAYER_INDICATOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_player_indicator",
    legacy_name: "re_player_indicator",
    kind: CommandValueKind::Bool,
    help: "Show radial direction indicators toward other players",
};
pub const CMD_PLAYER_INDICATOR_FREEZE_ONLY: ExtCommandSpec = ExtCommandSpec {
    name: "re_player_indicator_freeze_only",
    legacy_name: "re_player_indicator_freeze_only",
    kind: CommandValueKind::Bool,
    help: "Only show indicators for frozen players",
};
pub const CMD_PLAYER_INDICATOR_TEAM_ONLY: ExtCommandSpec = ExtCommandSpec {
    name: "re_player_indicator_team_only",
    legacy_name: "re_player_indicator_team_only",
    kind: CommandValueKind::Bool,
    help: "Only show indicators when inside a team",
};
pub const CMD_PLAYER_INDICATOR_HIDE_VISIBLE: ExtCommandSpec = ExtCommandSpec {
    name: "re_player_indicator_hide_visible",
    legacy_name: "re_player_indicator_hide_visible",
    kind: CommandValueKind::Bool,
    help: "Hide indicators for players currently visible on screen",
};
pub const CMD_PLAYER_INDICATOR_TEES: ExtCommandSpec = ExtCommandSpec {
    name: "re_player_indicator_tees",
    legacy_name: "re_player_indicator_tees",
    kind: CommandValueKind::Bool,
    help: "Render mini tees instead of circles for player indicators",
};
pub const CMD_PLAYER_INDICATOR_RADIUS: ExtCommandSpec = ExtCommandSpec {
    name: "re_player_indicator_radius",
    legacy_name: "re_player_indicator_radius",
    kind: CommandValueKind::Int {
        min: 1,
        max: 16,
        unit: "",
    },
    help: "Indicator marker size",
};
pub const CMD_PLAYER_INDICATOR_OPACITY: ExtCommandSpec = ExtCommandSpec {
    name: "re_player_indicator_opacity",
    legacy_name: "re_player_indicator_opacity",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Indicator opacity percentage",
};
pub const CMD_PLAYER_INDICATOR_VAR_DIST: ExtCommandSpec = ExtCommandSpec {
    name: "re_player_indicator_var_dist",
    legacy_name: "re_player_indicator_var_dist",
    kind: CommandValueKind::Bool,
    help: "Scale indicator offset dynamically with player distance",
};
pub const CMD_PLAYER_INDICATOR_OFFSET: ExtCommandSpec = ExtCommandSpec {
    name: "re_player_indicator_offset",
    legacy_name: "re_player_indicator_offset",
    kind: CommandValueKind::Int {
        min: 16,
        max: 200,
        unit: "",
    },
    help: "Indicator orbit offset (or minimum offset when dynamic)",
};
pub const CMD_PLAYER_INDICATOR_OFFSET_MAX: ExtCommandSpec = ExtCommandSpec {
    name: "re_player_indicator_offset_max",
    legacy_name: "re_player_indicator_offset_max",
    kind: CommandValueKind::Int {
        min: 16,
        max: 200,
        unit: "",
    },
    help: "Maximum indicator orbit offset when dynamic distance is enabled",
};
pub const CMD_PLAYER_INDICATOR_MAX_DIST: ExtCommandSpec = ExtCommandSpec {
    name: "re_player_indicator_max_dist",
    legacy_name: "re_player_indicator_max_dist",
    kind: CommandValueKind::Int {
        min: 500,
        max: 7000,
        unit: "",
    },
    help: "Distance at which indicator reaches maximum offset",
};
pub const CMD_PLAYER_INDICATOR_ALIVE_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_player_indicator_alive_color",
    legacy_name: "re_player_indicator_alive_color",
    kind: CommandValueKind::Color,
    help: "Indicator color for alive players (packed HSLA)",
};
pub const CMD_PLAYER_INDICATOR_FREEZE_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_player_indicator_freeze_color",
    legacy_name: "re_player_indicator_freeze_color",
    kind: CommandValueKind::Color,
    help: "Indicator color for frozen players (packed HSLA)",
};
pub const CMD_PLAYER_INDICATOR_SAVED_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_player_indicator_saved_color",
    legacy_name: "re_player_indicator_saved_color",
    kind: CommandValueKind::Color,
    help: "Indicator color for frozen players being saved (packed HSLA)",
};
pub const CMD_PLAYER_INDICATOR_SMOOTH: ExtCommandSpec = ExtCommandSpec {
    name: "re_player_indicator_smooth",
    legacy_name: "re_player_indicator_smooth",
    kind: CommandValueKind::Bool,
    help: "Smooth indicator fade, orbit motion, and color transitions",
};
pub const CMD_PLAYER_INDICATOR_TRAIL: ExtCommandSpec = ExtCommandSpec {
    name: "re_player_indicator_trail",
    legacy_name: "re_player_indicator_trail",
    kind: CommandValueKind::Bool,
    help: "Render orbital motion trail behind player indicators",
};
pub const CMD_PLAYER_INDICATOR_EVENTS: ExtCommandSpec = ExtCommandSpec {
    name: "re_player_indicator_events",
    legacy_name: "re_player_indicator_events",
    kind: CommandValueKind::Bool,
    help: "Show pulse reactions on unfreeze, hits, and saving state",
};
pub const CMD_HAMMER_HIT: ExtCommandSpec = ExtCommandSpec {
    name: "re_hammer_hit",
    legacy_name: "re_hammer_hit",
    kind: CommandValueKind::Bool,
    help: "Replace default hammer hit sprite with procedural animations",
};
pub const CMD_HAMMER_HIT_STYLE: ExtCommandSpec = ExtCommandSpec {
    name: "re_hammer_hit_style",
    legacy_name: "re_hammer_hit_style",
    kind: CommandValueKind::Choice {
        choices: &[
            "Shockwave Nova",
            "Magic Circle",
            "Particle Burst",
            "Blackhole Implosion",
            "Directional Slash",
            "New Year",
        ],
    },
    help: "Visual animation style for successful hammer hits",
};
pub const CMD_HAMMER_HIT_COLOR_MODE: ExtCommandSpec = ExtCommandSpec {
    name: "re_hammer_hit_color_mode",
    legacy_name: "re_hammer_hit_color_mode",
    kind: CommandValueKind::Choice {
        choices: &["Tee color", "Victim color", "Custom color"],
    },
    help: "Color source for procedural hammer hit effects",
};
pub const CMD_HAMMER_HIT_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_hammer_hit_color",
    legacy_name: "re_hammer_hit_color",
    kind: CommandValueKind::Color,
    help: "Accent color for procedural hammer hit effects (packed HSLA)",
};
pub const CMD_HAMMER_HIT_SIZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_hammer_hit_size",
    legacy_name: "re_hammer_hit_size",
    kind: CommandValueKind::Int {
        min: 50,
        max: 200,
        unit: "%",
    },
    help: "Scale percentage of procedural hammer hit effects",
};
pub const CMD_DETAILED_VOTES_COUNTS: ExtCommandSpec = ExtCommandSpec {
    name: "re_detailed_votes_counts",
    legacy_name: "re_detailed_votes_counts",
    kind: CommandValueKind::Bool,
    help: "Show yes, unvoted/total, and no counts below the HUD vote panel",
};
pub const CMD_DETAILED_VOTES_BAR: ExtCommandSpec = ExtCommandSpec {
    name: "re_detailed_votes_bar",
    legacy_name: "re_detailed_votes_bar",
    kind: CommandValueKind::Bool,
    help: "Show enhanced HUD vote progress bar with yes and no percentages",
};

/// Hold/clear console command names for cursor drawing.
pub const CMD_BG_DRAW_HOLD_NAME: &str = "+re_bg_draw";
pub const CMD_BG_DRAW_ERASE_NAME: &str = "+re_bg_draw_erase";
pub const CMD_BG_DRAW_CLEAR_NAME: &str = "re_bg_draw_clear";
pub const CMD_CHAT_FILTER_RELOAD_NAME: &str = "re_chat_filter_reload";
pub const CMD_BINDWHEEL_HOLD_NAME: &str = "+re_bindwheel";
pub const CMD_BINDWHEEL_HOLD_KEY_NAME: &str = "+re_bindwheel_hold";
pub const CMD_BINDWHEEL_TOGGLE_KEY_NAME: &str = "re_bindwheel_toggle";
pub const CMD_BINDWHEEL_EXEC_NAME: &str = "re_bindwheel_execute";
pub const CMD_BINDWHEEL_ADD_NAME: &str = "re_add_bindwheel";
pub const CMD_BINDWHEEL_REMOVE_NAME: &str = "re_remove_bindwheel";
pub const CMD_BINDWHEEL_CLEAR_NAME: &str = "re_clear_bindwheel";
pub const CMD_VOTE_CANCEL_QUEUE_NAME: &str = "re_vote_cancel_queue";
pub const CMD_INFO_PANEL_ORDER: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_order",
    legacy_name: "re_info_panel_order",
    kind: CommandValueKind::Text,
    help: "Item order codes for the info panel (l,r,f,p,d,c,v,a,z)",
};
pub const CMD_INFO_PANEL_SHOW_LOCAL_TIME: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_show_local_time",
    legacy_name: "re_info_panel_show_local_time",
    kind: CommandValueKind::Bool,
    help: "Show local time in the info panel",
};
pub const CMD_INFO_PANEL_SHOW_RACE_TIME: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_show_race_time",
    legacy_name: "re_info_panel_show_race_time",
    kind: CommandValueKind::Bool,
    help: "Show race time in the info panel",
};
pub const CMD_INFO_PANEL_SHOW_FPS: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_show_fps",
    legacy_name: "re_info_panel_show_fps",
    kind: CommandValueKind::Bool,
    help: "Show FPS in the info panel",
};
pub const CMD_INFO_PANEL_SHOW_PING: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_show_ping",
    legacy_name: "re_info_panel_show_ping",
    kind: CommandValueKind::Bool,
    help: "Show ping in the info panel",
};
pub const CMD_INFO_PANEL_SHOW_PREDICTION: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_show_prediction",
    legacy_name: "re_info_panel_show_prediction",
    kind: CommandValueKind::Bool,
    help: "Show prediction margin in the info panel",
};
pub const CMD_INFO_PANEL_SHOW_POSITION: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_show_position",
    legacy_name: "re_info_panel_show_position",
    kind: CommandValueKind::Bool,
    help: "Show player position in the info panel",
};
pub const CMD_INFO_PANEL_SHOW_VELOCITY: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_show_velocity",
    legacy_name: "re_info_panel_show_velocity",
    kind: CommandValueKind::Bool,
    help: "Show player velocity in the info panel",
};
pub const CMD_INFO_PANEL_SHOW_ANGLE: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_show_angle",
    legacy_name: "re_info_panel_show_angle",
    kind: CommandValueKind::Bool,
    help: "Show player target angle in the info panel",
};
pub const CMD_INFO_PANEL_SHOW_ZOOM: ExtCommandSpec = ExtCommandSpec {
    name: "re_info_panel_show_zoom",
    legacy_name: "re_info_panel_show_zoom",
    kind: CommandValueKind::Bool,
    help: "Show camera zoom in the info panel",
};
pub const CMD_NOTIFY_CENTER: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_center",
    legacy_name: "re_notify_center",
    kind: CommandValueKind::Bool,
    help: "Enable top-right notification center while connected to a server",
};
pub const CMD_NOTIFY_FINISH: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_finish",
    legacy_name: "re_notify_finish",
    kind: CommandValueKind::Bool,
    help: "Show finish notifications in notification center instead of default finish messages",
};
pub const CMD_NOTIFY_KILL: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_kill",
    legacy_name: "re_notify_kill",
    kind: CommandValueKind::Bool,
    help: "Show death and kill notifications instead of default kill messages",
};
pub const CMD_NOTIFY_FRIEND_JOIN: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_friend_join",
    legacy_name: "re_notify_friend_join",
    kind: CommandValueKind::Bool,
    help: "Notify when a friend joins the server",
};
pub const CMD_NOTIFY_FRIEND_LEAVE: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_friend_leave",
    legacy_name: "re_notify_friend_leave",
    kind: CommandValueKind::Bool,
    help: "Notify when a friend leaves the server",
};
pub const CMD_NOTIFY_FRIEND_DEATH: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_friend_death",
    legacy_name: "re_notify_friend_death",
    kind: CommandValueKind::Bool,
    help: "Notify separately when a friend dies and hide their deaths from the default kill feed",
};
pub const CMD_NOTIFY_PAUSE_MOVE: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_pause_move",
    legacy_name: "re_notify_pause_move",
    kind: CommandValueKind::Bool,
    help: "Notify when pressing movement keys while paused or spectating",
};
pub const CMD_NOTIFY_PAUSE_PUSHED: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_pause_pushed",
    legacy_name: "re_notify_pause_pushed",
    kind: CommandValueKind::Bool,
    help: "Notify when your tee's position changes while paused or spectating",
};
pub const CMD_NOTIFY_PAUSE_DELAY_MS: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_pause_delay_ms",
    legacy_name: "re_notify_pause_delay_ms",
    kind: CommandValueKind::Int {
        min: 0,
        max: 2000,
        unit: "ms",
    },
    help: "Hold duration before showing paused movement notification",
};
pub const CMD_NOTIFY_ICONS: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_icons",
    legacy_name: "re_notify_icons",
    kind: CommandValueKind::Bool,
    help: "Show icons and tee skins on notifications",
};
pub const CMD_NOTIFY_ANIM: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_anim",
    legacy_name: "re_notify_anim",
    kind: CommandValueKind::Choice {
        choices: &["Slide & fade", "Fade", "Pop & slide", "Off"],
    },
    help: "Notification animation style",
};
pub const CMD_NOTIFY_ACCENT: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_accent",
    legacy_name: "re_notify_accent",
    kind: CommandValueKind::Bool,
    help: "Show colored category accent stripe on notifications",
};
pub const CMD_NOTIFY_ACCENT_SIDE: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_accent_side",
    legacy_name: "re_notify_accent_side",
    kind: CommandValueKind::Choice {
        choices: &["Left", "Right"],
    },
    help: "Side of the notification card where the accent stripe is shown (0 = Left, 1 = Right)",
};
pub const CMD_NOTIFY_PROGRESS: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_progress",
    legacy_name: "re_notify_progress",
    kind: CommandValueKind::Bool,
    help: "Show remaining time progress bar on notifications",
};
pub const CMD_NOTIFY_PROGRESS_POS: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_progress_pos",
    legacy_name: "re_notify_progress_pos",
    kind: CommandValueKind::Choice {
        choices: &["Top", "Bottom"],
    },
    help: "Edge of the notification card where the progress bar is shown (0 = Top, 1 = Bottom)",
};
pub const CMD_NOTIFY_DURATION_MS: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_duration_ms",
    legacy_name: "re_notify_duration_ms",
    kind: CommandValueKind::Int {
        min: 1500,
        max: 10000,
        unit: "ms",
    },
    help: "How long each notification stays on screen",
};
pub const CMD_NOTIFY_MAX_VISIBLE: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_max_visible",
    legacy_name: "re_notify_max_visible",
    kind: CommandValueKind::Int {
        min: 1,
        max: 8,
        unit: "",
    },
    help: "Maximum number of visible notifications at once",
};
pub const CMD_NOTIFY_WIDTH: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_width",
    legacy_name: "re_notify_width",
    kind: CommandValueKind::Int {
        min: 80,
        max: 180,
        unit: "",
    },
    help: "Notification card width",
};
pub const CMD_NOTIFY_FONT_SIZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_font_size",
    legacy_name: "re_notify_font_size",
    kind: CommandValueKind::Int {
        min: 45,
        max: 100,
        unit: "",
    },
    help: "Notification text size",
};
pub const CMD_NOTIFY_ROUNDING: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_rounding",
    legacy_name: "re_notify_rounding",
    kind: CommandValueKind::Int {
        min: 0,
        max: 12,
        unit: "",
    },
    help: "Notification card corner rounding",
};
pub const CMD_NOTIFY_OFFSET_Y: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_offset_y",
    legacy_name: "re_notify_offset_y",
    kind: CommandValueKind::Int {
        min: -20,
        max: 120,
        unit: "",
    },
    help: "Vertical offset from the top-right anchor",
};
pub const CMD_NOTIFY_GAP: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_gap",
    legacy_name: "re_notify_gap",
    kind: CommandValueKind::Int {
        min: 0,
        max: 10,
        unit: "",
    },
    help: "Spacing between notification cards",
};
pub const CMD_NOTIFY_BG_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_bg_color",
    legacy_name: "re_notify_bg_color",
    kind: CommandValueKind::Color,
    help: "Notification background color",
};
pub const CMD_NOTIFY_BG_ALPHA: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_bg_alpha",
    legacy_name: "re_notify_bg_alpha",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Notification background opacity",
};
pub const CMD_NOTIFY_TEXT_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_text_color",
    legacy_name: "re_notify_text_color",
    kind: CommandValueKind::Color,
    help: "Notification text color",
};
pub const CMD_NOTIFY_TEXT_ALPHA: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_text_alpha",
    legacy_name: "re_notify_text_alpha",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Notification text opacity",
};
pub const CMD_HUD_LAST_NOTIFY: ExtCommandSpec = ExtCommandSpec {
    name: "re_hud_last_notify",
    legacy_name: "re_hud_last_notify",
    kind: CommandValueKind::Bool,
    help: "Show HUD bubble when only one unfrozen player remains in team",
};
pub const CMD_HUD_LAST_NOTIFY_OTHERS: ExtCommandSpec = ExtCommandSpec {
    name: "re_hud_last_notify_others",
    legacy_name: "re_hud_last_notify_others",
    kind: CommandValueKind::Bool,
    help: "Also show last-alive bubble when another teammate is the unfrozen player",
};
pub const CMD_HUD_LAST_NOTIFY_TEAM_ONLY: ExtCommandSpec = ExtCommandSpec {
    name: "re_hud_last_notify_team_only",
    legacy_name: "re_hud_last_notify_team_only",
    kind: CommandValueKind::Bool,
    help: "Show last-alive HUD bubble only when inside a DDRace team",
};
pub const CMD_HUD_LAST_NOTIFY_IGNORE_DUMMY: ExtCommandSpec = ExtCommandSpec {
    name: "re_hud_last_notify_ignore_dummy",
    legacy_name: "re_hud_last_notify_ignore_dummy",
    kind: CommandValueKind::Bool,
    help: "Ignore your connected dummy in team last-alive HUD bubble checks",
};
pub const CMD_NOTIFY_LAST_ALIVE: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_last_alive",
    legacy_name: "re_notify_last_alive",
    kind: CommandValueKind::Bool,
    help: "Notify when only one unfrozen player remains in team",
};
pub const CMD_NOTIFY_LAST_ALIVE_OTHERS: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_last_alive_others",
    legacy_name: "re_notify_last_alive_others",
    kind: CommandValueKind::Bool,
    help: "Also notify when another teammate is the last unfrozen player",
};
pub const CMD_NOTIFY_LAST_ALIVE_TEAM_ONLY: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_last_alive_team_only",
    legacy_name: "re_notify_last_alive_team_only",
    kind: CommandValueKind::Bool,
    help: "Notify about last alive player only when inside a DDRace team",
};
pub const CMD_NOTIFY_LAST_ALIVE_IGNORE_DUMMY: ExtCommandSpec = ExtCommandSpec {
    name: "re_notify_last_alive_ignore_dummy",
    legacy_name: "re_notify_last_alive_ignore_dummy",
    kind: CommandValueKind::Bool,
    help: "Ignore your connected dummy in team last-alive notification checks",
};
pub const CMD_HUD_LAST_NOTIFY_TEXT: ExtCommandSpec = ExtCommandSpec {
    name: "re_hud_last_notify_text",
    legacy_name: "re_hud_last_notify_text",
    kind: CommandValueKind::Text,
    help: "Text shown inside the last-alive HUD bubble",
};
pub const CMD_HUD_LAST_NOTIFY_SIZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_hud_last_notify_size",
    legacy_name: "re_hud_last_notify_size",
    kind: CommandValueKind::Int {
        min: 5,
        max: 24,
        unit: "",
    },
    help: "Font size of the last-alive HUD bubble",
};
pub const CMD_HUD_LAST_NOTIFY_TEXT_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_hud_last_notify_text_color",
    legacy_name: "re_hud_last_notify_text_color",
    kind: CommandValueKind::Color,
    help: "Text color of the last-alive HUD bubble",
};
pub const CMD_HUD_LAST_NOTIFY_BG_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_hud_last_notify_bg_color",
    legacy_name: "re_hud_last_notify_bg_color",
    kind: CommandValueKind::Color,
    help: "Background color of the last-alive HUD bubble",
};
pub const CMD_FLOATING_CHAT: ExtCommandSpec = ExtCommandSpec {
    name: "re_floating_chat",
    legacy_name: "re_floating_chat",
    kind: CommandValueKind::Bool,
    help: "Show sent chat messages as floating bubbles above players",
};
pub const CMD_FLOATING_CHAT_SELF: ExtCommandSpec = ExtCommandSpec {
    name: "re_floating_chat_self",
    legacy_name: "re_floating_chat_self",
    kind: CommandValueKind::Bool,
    help: "Show floating chat bubbles and live typing preview above your own tee",
};
pub const CMD_FLOATING_CHAT_REPLACE_EMOTE: ExtCommandSpec = ExtCommandSpec {
    name: "re_floating_chat_replace_emote",
    legacy_name: "re_floating_chat_replace_emote",
    kind: CommandValueKind::Bool,
    help: "Hide the vanilla chatting emoticon and show a Typing... status bubble above chatting players",
};
pub const CMD_FLOATING_CHAT_STATUS_DOTS_ONLY: ExtCommandSpec = ExtCommandSpec {
    name: "re_floating_chat_status_dots_only",
    legacy_name: "re_floating_chat_status_dots_only",
    kind: CommandValueKind::Bool,
    help: "Show only the animated three dots without the Typing text in the status bubble",
};
pub const CMD_FLOATING_CHAT_DURATION: ExtCommandSpec = ExtCommandSpec {
    name: "re_floating_chat_duration",
    legacy_name: "re_floating_chat_duration",
    kind: CommandValueKind::Int {
        min: 1,
        max: 30,
        unit: "s",
    },
    help: "Seconds before floating chat bubbles disappear",
};
pub const CMD_FLOATING_CHAT_MAX_COUNT: ExtCommandSpec = ExtCommandSpec {
    name: "re_floating_chat_max_count",
    legacy_name: "re_floating_chat_max_count",
    kind: CommandValueKind::Int {
        min: 1,
        max: 6,
        unit: "",
    },
    help: "Maximum simultaneous floating chat bubbles per player",
};
pub const CMD_FLOATING_CHAT_ANIM: ExtCommandSpec = ExtCommandSpec {
    name: "re_floating_chat_anim",
    legacy_name: "re_floating_chat_anim",
    kind: CommandValueKind::Choice {
        choices: &["Slide & fade", "Fade", "Pop & slide", "Off"],
    },
    help: "Floating chat bubble enter/exit animation",
};
pub const CMD_FLOATING_CHAT_WIDTH: ExtCommandSpec = ExtCommandSpec {
    name: "re_floating_chat_width",
    legacy_name: "re_floating_chat_width",
    kind: CommandValueKind::Int {
        min: 120,
        max: 500,
        unit: "",
    },
    help: "Maximum width of floating chat bubbles",
};
pub const CMD_FLOATING_CHAT_FONT_SIZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_floating_chat_font_size",
    legacy_name: "re_floating_chat_font_size",
    kind: CommandValueKind::Int {
        min: 12,
        max: 40,
        unit: "",
    },
    help: "Font size of floating chat bubbles",
};
pub const CMD_FLOATING_CHAT_PADDING: ExtCommandSpec = ExtCommandSpec {
    name: "re_floating_chat_padding",
    legacy_name: "re_floating_chat_padding",
    kind: CommandValueKind::Int {
        min: 2,
        max: 16,
        unit: "",
    },
    help: "Inner padding of floating chat bubbles",
};
pub const CMD_FLOATING_CHAT_ROUNDING: ExtCommandSpec = ExtCommandSpec {
    name: "re_floating_chat_rounding",
    legacy_name: "re_floating_chat_rounding",
    kind: CommandValueKind::Int {
        min: 0,
        max: 10,
        unit: "",
    },
    help: "Corner rounding of floating chat bubbles",
};
pub const CMD_FLOATING_CHAT_GAP: ExtCommandSpec = ExtCommandSpec {
    name: "re_floating_chat_gap",
    legacy_name: "re_floating_chat_gap",
    kind: CommandValueKind::Int {
        min: 0,
        max: 16,
        unit: "",
    },
    help: "Vertical gap between stacked floating chat bubbles",
};
pub const CMD_FLOATING_CHAT_OFFSET_Y: ExtCommandSpec = ExtCommandSpec {
    name: "re_floating_chat_offset_y",
    legacy_name: "re_floating_chat_offset_y",
    kind: CommandValueKind::Int {
        min: 0,
        max: 60,
        unit: "",
    },
    help: "Vertical offset of floating chat bubbles above nameplate/tee",
};
pub const CMD_FLOATING_CHAT_BG_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_floating_chat_bg_color",
    legacy_name: "re_floating_chat_bg_color",
    kind: CommandValueKind::Color,
    help: "Background color of floating chat bubbles",
};
pub const CMD_FLOATING_CHAT_BG_ALPHA: ExtCommandSpec = ExtCommandSpec {
    name: "re_floating_chat_bg_alpha",
    legacy_name: "re_floating_chat_bg_alpha",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Background opacity of floating chat bubbles",
};
pub const CMD_FLOATING_CHAT_TEXT_ALPHA: ExtCommandSpec = ExtCommandSpec {
    name: "re_floating_chat_text_alpha",
    legacy_name: "re_floating_chat_text_alpha",
    kind: CommandValueKind::Int {
        min: 10,
        max: 100,
        unit: "%",
    },
    help: "Text opacity of floating chat bubbles",
};
pub const CMD_FLOATING_CHAT_SELF_ALPHA: ExtCommandSpec = ExtCommandSpec {
    name: "re_floating_chat_self_alpha",
    legacy_name: "re_floating_chat_self_alpha",
    kind: CommandValueKind::Int {
        min: 15,
        max: 95,
        unit: "%",
    },
    help: "Opacity of your live typing preview bubble above self",
};
pub const CMD_NAMEPLATE_MENU_ICON: ExtCommandSpec = ExtCommandSpec {
    name: "re_nameplate_menu_icon",
    legacy_name: "re_nameplate_menu_icon",
    kind: CommandValueKind::Bool,
    help: "Show a white settings icon above player names while they have the menu open",
};
pub const CMD_HIDE_MENU_STATUS: ExtCommandSpec = ExtCommandSpec {
    name: "re_hide_menu_status",
    legacy_name: "re_hide_menu_status",
    kind: CommandValueKind::Bool,
    help: "Hide your in-menu status flag from other players while keeping menu controls locked",
};
pub const CMD_HIDE_CHAT_STATUS: ExtCommandSpec = ExtCommandSpec {
    name: "re_hide_chat_status",
    legacy_name: "re_hide_chat_status",
    kind: CommandValueKind::Bool,
    help: "Hide your chatting status flag from other players while typing in chat",
};
pub const CMD_HIDE_CHAT_STATUS_COMMANDS_ONLY: ExtCommandSpec = ExtCommandSpec {
    name: "re_hide_chat_status_commands_only",
    legacy_name: "re_hide_chat_status_commands_only",
    kind: CommandValueKind::Bool,
    help: "Hide chatting status only while typing /c or /w commands in chat",
};
pub const CMD_MENU_TEE_CURSOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_menu_tee_cursor",
    legacy_name: "re_menu_tee_cursor",
    kind: CommandValueKind::Bool,
    help: "Replace the menu cursor with your main tee skin",
};
pub const CMD_MENU_ANIM_HOVER: ExtCommandSpec = ExtCommandSpec {
    name: "re_menu_anim_hover",
    legacy_name: "re_menu_anim_hover",
    kind: CommandValueKind::Bool,
    help: "Animate hover and press transitions on menu buttons",
};
pub const CMD_MENU_ANIM_SETTINGS: ExtCommandSpec = ExtCommandSpec {
    name: "re_menu_anim_settings",
    legacy_name: "re_menu_anim_settings",
    kind: CommandValueKind::Bool,
    help: "Animate settings tab hover, press, and page switches",
};
pub const CMD_MENU_ANIM_OTHER: ExtCommandSpec = ExtCommandSpec {
    name: "re_menu_anim_other",
    legacy_name: "re_menu_anim_other",
    kind: CommandValueKind::Bool,
    help: "Animate start menu opening, dialogs, dropdowns, checkboxes, and inputs",
};
pub const CMD_MENU_UI_SOUNDS: ExtCommandSpec = ExtCommandSpec {
    name: "re_menu_ui_sounds",
    legacy_name: "re_menu_ui_sounds",
    kind: CommandValueKind::Bool,
    help: "Play subtle audio feedback for menu and interface interactions",
};
pub const CMD_MENU_UI_SOUND_HOVER: ExtCommandSpec = ExtCommandSpec {
    name: "re_menu_ui_sound_hover",
    legacy_name: "re_menu_ui_sound_hover",
    kind: CommandValueKind::Choice {
        choices: &crate::config::UI_SOUND_CHOICE_NAMES,
    },
    help: "Sound played when hovering a UI element",
};
pub const CMD_MENU_UI_SOUND_BUTTON: ExtCommandSpec = ExtCommandSpec {
    name: "re_menu_ui_sound_button",
    legacy_name: "re_menu_ui_sound_button",
    kind: CommandValueKind::Choice {
        choices: &crate::config::UI_SOUND_CHOICE_NAMES,
    },
    help: "Sound played when clicking a button",
};
pub const CMD_MENU_UI_SOUND_CHECKBOX: ExtCommandSpec = ExtCommandSpec {
    name: "re_menu_ui_sound_checkbox",
    legacy_name: "re_menu_ui_sound_checkbox",
    kind: CommandValueKind::Choice {
        choices: &crate::config::UI_SOUND_CHOICE_NAMES,
    },
    help: "Sound played when toggling a checkbox",
};
pub const CMD_MENU_UI_SOUND_SLIDER: ExtCommandSpec = ExtCommandSpec {
    name: "re_menu_ui_sound_slider",
    legacy_name: "re_menu_ui_sound_slider",
    kind: CommandValueKind::Choice {
        choices: &crate::config::UI_SOUND_CHOICE_NAMES,
    },
    help: "Sound played when adjusting a slider or value selector",
};
pub const CMD_MENU_UI_SOUND_OPEN: ExtCommandSpec = ExtCommandSpec {
    name: "re_menu_ui_sound_open",
    legacy_name: "re_menu_ui_sound_open",
    kind: CommandValueKind::Choice {
        choices: &crate::config::UI_SOUND_CHOICE_NAMES,
    },
    help: "Sound played when opening a menu or popup",
};
pub const CMD_MENU_UI_SOUND_CLOSE: ExtCommandSpec = ExtCommandSpec {
    name: "re_menu_ui_sound_close",
    legacy_name: "re_menu_ui_sound_close",
    kind: CommandValueKind::Choice {
        choices: &crate::config::UI_SOUND_CHOICE_NAMES,
    },
    help: "Sound played when closing a menu or popup",
};
pub const CMD_MENU_UI_SOUND_FOCUS: ExtCommandSpec = ExtCommandSpec {
    name: "re_menu_ui_sound_focus",
    legacy_name: "re_menu_ui_sound_focus",
    kind: CommandValueKind::Choice {
        choices: &crate::config::UI_SOUND_CHOICE_NAMES,
    },
    help: "Sound played when focusing a text input field",
};
pub const CMD_MENU_UI_SOUND_TAB: ExtCommandSpec = ExtCommandSpec {
    name: "re_menu_ui_sound_tab",
    legacy_name: "re_menu_ui_sound_tab",
    kind: CommandValueKind::Choice {
        choices: &crate::config::UI_SOUND_CHOICE_NAMES,
    },
    help: "Sound played when switching menu or settings tabs",
};
pub const CMD_FROZEN_HAMMER_ICON: ExtCommandSpec = ExtCommandSpec {
    name: "re_frozen_hammer_icon",
    legacy_name: "re_frozen_hammer_icon",
    kind: CommandValueKind::Bool,
    help: "Show a small hammer icon when a frozen player holds hammer fire",
};
pub const CMD_FROZEN_HAMMER_SCOPE: ExtCommandSpec = ExtCommandSpec {
    name: "re_frozen_hammer_scope",
    legacy_name: "re_frozen_hammer_scope",
    kind: CommandValueKind::Choice {
        choices: &["All", "Teammates", "Own"],
    },
    help: "Players eligible for frozen hammer hold icon",
};
pub const CMD_FROZEN_HAMMER_SIZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_frozen_hammer_size",
    legacy_name: "re_frozen_hammer_size",
    kind: CommandValueKind::Int {
        min: 40,
        max: 150,
        unit: "%",
    },
    help: "Scale of the frozen hammer hold icon",
};
pub const CMD_FROZEN_HAMMER_ALPHA: ExtCommandSpec = ExtCommandSpec {
    name: "re_frozen_hammer_alpha",
    legacy_name: "re_frozen_hammer_alpha",
    kind: CommandValueKind::Int {
        min: 20,
        max: 100,
        unit: "%",
    },
    help: "Opacity of the frozen hammer hold icon",
};
pub const CMD_FROZEN_KEEP_SKIN: ExtCommandSpec = ExtCommandSpec {
    name: "re_frozen_keep_skin",
    legacy_name: "re_frozen_keep_skin",
    kind: CommandValueKind::Bool,
    help: "Keep player skins instead of forcing ninja skin when frozen",
};
pub const CMD_FROZEN_SHOW_WEAPON: ExtCommandSpec = ExtCommandSpec {
    name: "re_frozen_show_weapon",
    legacy_name: "re_frozen_show_weapon",
    kind: CommandValueKind::Bool,
    help: "Show the player's selected weapon while frozen instead of hiding weapons",
};
pub const CMD_FROZEN_SKIN_FILTER: ExtCommandSpec = ExtCommandSpec {
    name: "re_frozen_skin_filter",
    legacy_name: "re_frozen_skin_filter",
    kind: CommandValueKind::Choice {
        choices: &["Off", "Darken", "Ice tint", "Desaturate", "Pulse"],
    },
    help: "Visual filter applied to player skins while frozen",
};
pub const CMD_FROZEN_SKIN_INTENSITY: ExtCommandSpec = ExtCommandSpec {
    name: "re_frozen_skin_intensity",
    legacy_name: "re_frozen_skin_intensity",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Strength of the frozen skin filter",
};
pub const CMD_FROZEN_SKIN_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_frozen_skin_color",
    legacy_name: "re_frozen_skin_color",
    kind: CommandValueKind::Color,
    help: "Tint color for frozen skin Ice tint and Pulse filters",
};
pub const CMD_FROZEN_SKIN_FEET: ExtCommandSpec = ExtCommandSpec {
    name: "re_frozen_skin_feet",
    legacy_name: "re_frozen_skin_feet",
    kind: CommandValueKind::Bool,
    help: "Apply the frozen skin filter to tee feet as well",
};
pub const CMD_HOOK_WHEEL: ExtCommandSpec = ExtCommandSpec {
    name: "re_hook_wheel",
    legacy_name: "re_hook_wheel",
    kind: CommandValueKind::Bool,
    help: "Show remaining hook duration ring while hooking a tee",
};
pub const CMD_HOOK_WHEEL_OTHERS: ExtCommandSpec = ExtCommandSpec {
    name: "re_hook_wheel_others",
    legacy_name: "re_hook_wheel_others",
    kind: CommandValueKind::Bool,
    help: "Show hook wheel for other players as well",
};
pub const CMD_HOOK_WHEEL_SMOOTH: ExtCommandSpec = ExtCommandSpec {
    name: "re_hook_wheel_smooth",
    legacy_name: "re_hook_wheel_smooth",
    kind: CommandValueKind::Bool,
    help: "Smoothly trail the hook wheel position instead of snapping rigidly",
};
pub const CMD_HOOK_WHEEL_SMOOTHNESS: ExtCommandSpec = ExtCommandSpec {
    name: "re_hook_wheel_smoothness",
    legacy_name: "re_hook_wheel_smoothness",
    kind: CommandValueKind::Int {
        min: 10,
        max: 95,
        unit: "%",
    },
    help: "Smooth position lag amount for the hook wheel",
};
pub const CMD_HOOK_WHEEL_EFFECTS: ExtCommandSpec = ExtCommandSpec {
    name: "re_hook_wheel_effects",
    legacy_name: "re_hook_wheel_effects",
    kind: CommandValueKind::Bool,
    help: "Enable glow halo, urgent pulse, and grab/release ripple effects",
};
pub const CMD_HOOK_WHEEL_ENDLESS_STYLE: ExtCommandSpec = ExtCommandSpec {
    name: "re_hook_wheel_endless_style",
    legacy_name: "re_hook_wheel_endless_style",
    kind: CommandValueKind::Choice {
        choices: &["Infinity", "Rainbow ring"],
    },
    help: "Indicator style when endless hook is active",
};
pub const CMD_HOOK_WHEEL_SIZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_hook_wheel_size",
    legacy_name: "re_hook_wheel_size",
    kind: CommandValueKind::Int {
        min: 50,
        max: 200,
        unit: "%",
    },
    help: "Size scale of the hook countdown wheel",
};
pub const CMD_HOOK_WHEEL_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_hook_wheel_color",
    legacy_name: "re_hook_wheel_color",
    kind: CommandValueKind::Color,
    help: "Normal hook wheel color above 45% remaining time",
};
pub const CMD_HOOK_WHEEL_WARNING_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_hook_wheel_warning_color",
    legacy_name: "re_hook_wheel_warning_color",
    kind: CommandValueKind::Color,
    help: "Warning hook wheel color between 20% and 45% remaining time",
};
pub const CMD_HOOK_WHEEL_URGENT_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_hook_wheel_urgent_color",
    legacy_name: "re_hook_wheel_urgent_color",
    kind: CommandValueKind::Color,
    help: "Urgent hook wheel color below 20% remaining time",
};
pub const CMD_FREEZE_TIMER: ExtCommandSpec = ExtCommandSpec {
    name: "re_freeze_timer",
    legacy_name: "re_freeze_timer",
    kind: CommandValueKind::Bool,
    help: "Show remaining freeze seconds (0.00) under the freeze bar",
};
pub const CMD_FREEZE_TIMER_SIZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_freeze_timer_size",
    legacy_name: "re_freeze_timer_size",
    kind: CommandValueKind::Int {
        min: 7,
        max: 22,
        unit: "",
    },
    help: "Font size of the freeze countdown timer",
};
pub const CMD_FREEZE_TIMER_COLORIZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_freeze_timer_colorize",
    legacy_name: "re_freeze_timer_colorize",
    kind: CommandValueKind::Bool,
    help: "Color freeze timer by simulated landing safety if released now",
};
pub const CMD_FREEZE_TIMER_GREEN_TILES: ExtCommandSpec = ExtCommandSpec {
    name: "re_freeze_timer_green_tiles",
    legacy_name: "re_freeze_timer_green_tiles",
    kind: CommandValueKind::Int {
        min: 1,
        max: 10,
        unit: "",
    },
    help: "Minimum clearance tiles above floor at unfreeze for green status",
};
pub const CMD_FREEZE_TIMER_ORANGE_TILES: ExtCommandSpec = ExtCommandSpec {
    name: "re_freeze_timer_orange_tiles",
    legacy_name: "re_freeze_timer_orange_tiles",
    kind: CommandValueKind::Int {
        min: 0,
        max: 5,
        unit: "",
    },
    help: "Minimum clearance tiles above floor at unfreeze for orange status",
};
pub const CMD_FREEZE_TIMER_SAFE_SURFACE: ExtCommandSpec = ExtCommandSpec {
    name: "re_freeze_timer_safe_surface",
    legacy_name: "re_freeze_timer_safe_surface",
    kind: CommandValueKind::Bool,
    help: "Show green when a safe solid floor lies directly below",
};
pub const CMD_FREEZE_TIMER_SAFE_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_freeze_timer_safe_color",
    legacy_name: "re_freeze_timer_safe_color",
    kind: CommandValueKind::Color,
    help: "Safe / green freeze timer text color",
};
pub const CMD_FREEZE_TIMER_WARN_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_freeze_timer_warn_color",
    legacy_name: "re_freeze_timer_warn_color",
    kind: CommandValueKind::Color,
    help: "Caution / orange freeze timer text color",
};
pub const CMD_FREEZE_TIMER_DANGER_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_freeze_timer_danger_color",
    legacy_name: "re_freeze_timer_danger_color",
    kind: CommandValueKind::Color,
    help: "Danger / red freeze timer text color",
};
pub const CMD_SMOOTH_SPEC_TRANSITION: ExtCommandSpec = ExtCommandSpec {
    name: "re_smooth_spec_transition",
    legacy_name: "re_smooth_spec_transition",
    kind: CommandValueKind::Bool,
    help: "Smoothly transition camera when switching spectator targets or modes (freeview, follow, multiview)",
};
pub const CMD_SMOOTH_SPEC_TRANSITION_SMOOTHNESS: ExtCommandSpec = ExtCommandSpec {
    name: "re_smooth_spec_transition_smoothness",
    legacy_name: "re_smooth_spec_transition_smoothness",
    kind: CommandValueKind::Int {
        min: 10,
        max: 100,
        unit: "%",
    },
    help: "Transition smoothness when switching spectator targets or modes",
};
pub const CMD_SMOOTH_DEATH_TRANSITION: ExtCommandSpec = ExtCommandSpec {
    name: "re_smooth_death_transition",
    legacy_name: "re_smooth_death_transition",
    kind: CommandValueKind::Bool,
    help: "Smoothly glide the camera from your death position to spawn on respawn",
};
pub const CMD_SMOOTH_DEATH_TRANSITION_SMOOTHNESS: ExtCommandSpec = ExtCommandSpec {
    name: "re_smooth_death_transition_smoothness",
    legacy_name: "re_smooth_death_transition_smoothness",
    kind: CommandValueKind::Int {
        min: 10,
        max: 100,
        unit: "%",
    },
    help: "Smoothness of the death-to-spawn camera transition",
};
pub const CMD_SMOOTH_DUMMY_TRANSITION: ExtCommandSpec = ExtCommandSpec {
    name: "re_smooth_dummy_transition",
    legacy_name: "re_smooth_dummy_transition",
    kind: CommandValueKind::Bool,
    help: "Smoothly glide the camera when switching between your main tee and dummy",
};
pub const CMD_SMOOTH_DUMMY_TRANSITION_SMOOTHNESS: ExtCommandSpec = ExtCommandSpec {
    name: "re_smooth_dummy_transition_smoothness",
    legacy_name: "re_smooth_dummy_transition_smoothness",
    kind: CommandValueKind::Int {
        min: 10,
        max: 100,
        unit: "%",
    },
    help: "Smoothness of the camera transition when switching dummies",
};
pub const CMD_UNPAUSE_ON_MOVE: ExtCommandSpec = ExtCommandSpec {
    name: "re_unpause_on_move",
    legacy_name: "re_unpause_on_move",
    kind: CommandValueKind::Bool,
    help: "Leave /pause or /spec automatically when your tee coordinates change",
};
pub const CMD_UNPAUSE_ON_MOVE_ONLY_FROZEN: ExtCommandSpec = ExtCommandSpec {
    name: "re_unpause_on_move_only_frozen",
    legacy_name: "re_unpause_on_move_only_frozen",
    kind: CommandValueKind::Bool,
    help: "Only trigger Unpause/unspec on position change while your tee is frozen",
};
pub const CMD_CLOSE_CHAT_ON_MOVE: ExtCommandSpec = ExtCommandSpec {
    name: "re_close_chat_on_move",
    legacy_name: "re_close_chat_on_move",
    kind: CommandValueKind::Bool,
    help: "Close open chat automatically when your tee coordinates change",
};
pub const CMD_CLOSE_CHAT_ON_MOVE_ONLY_FROZEN: ExtCommandSpec = ExtCommandSpec {
    name: "re_close_chat_on_move_only_frozen",
    legacy_name: "re_close_chat_on_move_only_frozen",
    kind: CommandValueKind::Bool,
    help: "Only trigger Close chat on position change while your tee is frozen",
};
pub const CMD_CLOSE_MENU_ON_MOVE: ExtCommandSpec = ExtCommandSpec {
    name: "re_close_menu_on_move",
    legacy_name: "re_close_menu_on_move",
    kind: CommandValueKind::Bool,
    help: "Close the pause menu automatically when your tee coordinates change",
};
pub const CMD_CLOSE_MENU_ON_MOVE_ONLY_FROZEN: ExtCommandSpec = ExtCommandSpec {
    name: "re_close_menu_on_move_only_frozen",
    legacy_name: "re_close_menu_on_move_only_frozen",
    kind: CommandValueKind::Bool,
    help: "Only trigger Close pause menu on position change while your tee is frozen",
};
pub const CMD_CAMERA_DRIFT: ExtCommandSpec = ExtCommandSpec {
    name: "re_camera_drift",
    legacy_name: "re_camera_drift",
    kind: CommandValueKind::Bool,
    help: "Lead camera horizontally in your tee movement direction",
};
pub const CMD_CAMERA_DRIFT_AMOUNT: ExtCommandSpec = ExtCommandSpec {
    name: "re_camera_drift_amount",
    legacy_name: "re_camera_drift_amount",
    kind: CommandValueKind::Int {
        min: 0,
        max: 200,
        unit: "",
    },
    help: "Horizontal camera drift intensity",
};
pub const CMD_CAMERA_DRIFT_SMOOTHNESS: ExtCommandSpec = ExtCommandSpec {
    name: "re_camera_drift_smoothness",
    legacy_name: "re_camera_drift_smoothness",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Horizontal camera drift transition smoothness",
};
pub const CMD_CAMERA_DRIFT_REVERSE: ExtCommandSpec = ExtCommandSpec {
    name: "re_camera_drift_reverse",
    legacy_name: "re_camera_drift_reverse",
    kind: CommandValueKind::Bool,
    help: "Invert horizontal camera drift direction",
};
pub const CMD_DYNAMIC_FOV: ExtCommandSpec = ExtCommandSpec {
    name: "re_dynamic_fov",
    legacy_name: "re_dynamic_fov",
    kind: CommandValueKind::Bool,
    help: "Widen camera FOV dynamically based on tee speed",
};
pub const CMD_DYNAMIC_FOV_AMOUNT: ExtCommandSpec = ExtCommandSpec {
    name: "re_dynamic_fov_amount",
    legacy_name: "re_dynamic_fov_amount",
    kind: CommandValueKind::Int {
        min: 0,
        max: 200,
        unit: "",
    },
    help: "Dynamic FOV scaling intensity",
};
pub const CMD_DYNAMIC_FOV_SMOOTHNESS: ExtCommandSpec = ExtCommandSpec {
    name: "re_dynamic_fov_smoothness",
    legacy_name: "re_dynamic_fov_smoothness",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Dynamic FOV transition smoothness",
};
pub const CMD_CINEMATIC_CAMERA: ExtCommandSpec = ExtCommandSpec {
    name: "re_cinematic_camera",
    legacy_name: "re_cinematic_camera",
    kind: CommandValueKind::Bool,
    help: "Smooth freeview camera movement when spectating or watching demos",
};
pub const CMD_CINEMATIC_CAMERA_SMOOTHNESS: ExtCommandSpec = ExtCommandSpec {
    name: "re_cinematic_camera_smoothness",
    legacy_name: "re_cinematic_camera_smoothness",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Freeview camera smoothing amount",
};
pub const CMD_SMOOTH_ZOOM: ExtCommandSpec = ExtCommandSpec {
    name: "re_smooth_zoom",
    legacy_name: "re_smooth_zoom",
    kind: CommandValueKind::Bool,
    help: "Smoothly interpolate camera zoom changes without reducing zoom step size",
};
pub const CMD_SMOOTH_ZOOM_SMOOTHNESS: ExtCommandSpec = ExtCommandSpec {
    name: "re_smooth_zoom_smoothness",
    legacy_name: "re_smooth_zoom_smoothness",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Smooth zoom interpolation damping amount",
};
pub const CMD_ZOOM_INSTANT_REVERSE: ExtCommandSpec = ExtCommandSpec {
    name: "re_zoom_instant_reverse",
    legacy_name: "re_zoom_instant_reverse",
    kind: CommandValueKind::Bool,
    help: "Immediately reverse zoom direction when pressing opposite zoom bind",
};
pub const CMD_KEEP_FAILED_VOTE_REASON: ExtCommandSpec = ExtCommandSpec {
    name: "re_keep_failed_vote_reason",
    legacy_name: "re_keep_failed_vote_reason",
    kind: CommandValueKind::Bool,
    help: "Keep the entered vote reason if calling the vote fails",
};
pub const CMD_VOTE_QUEUE: ExtCommandSpec = ExtCommandSpec {
    name: "re_vote_queue",
    legacy_name: "re_vote_queue",
    kind: CommandValueKind::Bool,
    help: "Queue your called vote when another vote is active and send it once it finishes",
};
pub const CMD_DESKTOP_NOTIFY: ExtCommandSpec = ExtCommandSpec {
    name: "re_desktop_notify",
    legacy_name: "re_desktop_notify",
    kind: CommandValueKind::Bool,
    help: "Send desktop OS notifications when the game window is inactive",
};
pub const CMD_DESKTOP_NOTIFY_MENTION: ExtCommandSpec = ExtCommandSpec {
    name: "re_desktop_notify_mention",
    legacy_name: "re_desktop_notify_mention",
    kind: CommandValueKind::Bool,
    help: "Desktop notify on chat mention or incoming whisper",
};
pub const CMD_DESKTOP_NOTIFY_VOTE: ExtCommandSpec = ExtCommandSpec {
    name: "re_desktop_notify_vote",
    legacy_name: "re_desktop_notify_vote",
    kind: CommandValueKind::Bool,
    help: "Desktop notify when a vote starts while RCON authed",
};
pub const CMD_DESKTOP_NOTIFY_ALERT: ExtCommandSpec = ExtCommandSpec {
    name: "re_desktop_notify_alert",
    legacy_name: "re_desktop_notify_alert",
    kind: CommandValueKind::Bool,
    help: "Desktop notify on server or moderator important alerts",
};
pub const CMD_DESKTOP_NOTIFY_HOOKED: ExtCommandSpec = ExtCommandSpec {
    name: "re_desktop_notify_hooked",
    legacy_name: "re_desktop_notify_hooked",
    kind: CommandValueKind::Bool,
    help: "Desktop notify when another player hooks your tee",
};
pub const CMD_DESKTOP_NOTIFY_MOVED: ExtCommandSpec = ExtCommandSpec {
    name: "re_desktop_notify_moved",
    legacy_name: "re_desktop_notify_moved",
    kind: CommandValueKind::Bool,
    help: "Desktop notify when your tee coordinates change while the window is inactive",
};
pub const CMD_DESKTOP_NOTIFY_FINISH: ExtCommandSpec = ExtCommandSpec {
    name: "re_desktop_notify_finish",
    legacy_name: "re_desktop_notify_finish",
    kind: CommandValueKind::Bool,
    help: "Desktop notify when your tee finishes a race",
};
pub const CMD_DESKTOP_NOTIFY_FRIEND_JOIN: ExtCommandSpec = ExtCommandSpec {
    name: "re_desktop_notify_friend_join",
    legacy_name: "re_desktop_notify_friend_join",
    kind: CommandValueKind::Bool,
    help: "Desktop notify when a friend connects to the server",
};
pub const CMD_DESKTOP_NOTIFY_FREEZE_ALONE: ExtCommandSpec = ExtCommandSpec {
    name: "re_desktop_notify_freeze_alone",
    legacy_name: "re_desktop_notify_freeze_alone",
    kind: CommandValueKind::Bool,
    help: "Desktop notify when a visible tee freezes and no other unfrozen tees remain on screen",
};
pub const CMD_AUTO_REPLY_TABBED: ExtCommandSpec = ExtCommandSpec {
    name: "re_auto_reply_tabbed",
    legacy_name: "re_auto_reply_tabbed",
    kind: CommandValueKind::Bool,
    help: "Automatically reply with their tag when a player mentions you while the window is minimized",
};
pub const CMD_AUTO_REPLY_TABBED_TEXT: ExtCommandSpec = ExtCommandSpec {
    name: "re_auto_reply_tabbed_text",
    legacy_name: "re_auto_reply_tabbed_text",
    kind: CommandValueKind::Text,
    help: "Auto-reply text sent when tagged while the window is minimized",
};
pub const CMD_AUTO_REPLY_MUTED: ExtCommandSpec = ExtCommandSpec {
    name: "re_auto_reply_muted",
    legacy_name: "re_auto_reply_muted",
    kind: CommandValueKind::Bool,
    help: "Automatically reply with their tag when a muted player mentions you",
};
pub const CMD_AUTO_REPLY_MUTED_TEXT: ExtCommandSpec = ExtCommandSpec {
    name: "re_auto_reply_muted_text",
    legacy_name: "re_auto_reply_muted_text",
    kind: CommandValueKind::Text,
    help: "Auto-reply text sent when a muted player mentions you",
};
pub const CMD_MENTION_BUBBLES: ExtCommandSpec = ExtCommandSpec {
    name: "re_mention_bubbles",
    legacy_name: "re_mention_bubbles",
    kind: CommandValueKind::Bool,
    help: "Show chat mentions as on-screen bubbles",
};
pub const CMD_MENTION_BUBBLES_SIZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_mention_bubbles_size",
    legacy_name: "re_mention_bubbles_size",
    kind: CommandValueKind::Int {
        min: 6,
        max: 30,
        unit: "",
    },
    help: "Font size of chat mention bubbles",
};
pub const CMD_MENTION_BUBBLES_X: ExtCommandSpec = ExtCommandSpec {
    name: "re_mention_bubbles_x",
    legacy_name: "re_mention_bubbles_x",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Horizontal position of chat mention bubbles as percentage of screen width",
};
pub const CMD_MENTION_BUBBLES_Y: ExtCommandSpec = ExtCommandSpec {
    name: "re_mention_bubbles_y",
    legacy_name: "re_mention_bubbles_y",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Vertical position of chat mention bubbles as percentage of screen height",
};
pub const CMD_MENTION_BUBBLES_DURATION: ExtCommandSpec = ExtCommandSpec {
    name: "re_mention_bubbles_duration",
    legacy_name: "re_mention_bubbles_duration",
    kind: CommandValueKind::Int {
        min: 1,
        max: 15,
        unit: "s",
    },
    help: "Duration of chat mention bubbles in seconds",
};
pub const CMD_MENTION_BUBBLES_HIDE_IN_FLOATING_CHAT: ExtCommandSpec = ExtCommandSpec {
    name: "re_mention_bubbles_hide_in_floating_chat",
    legacy_name: "re_mention_bubbles_hide_in_floating_chat",
    kind: CommandValueKind::Bool,
    help: "Hide on-screen mention bubbles when floating chat is enabled and the sender bubble is visible on screen",
};
pub const CMD_SCOREBOARD_SHOW_MUTED: ExtCommandSpec = ExtCommandSpec {
    name: "re_scoreboard_show_muted",
    legacy_name: "re_scoreboard_show_muted",
    kind: CommandValueKind::Bool,
    help: "Show a red muted icon next to muted players' nicknames in the scoreboard (TAB)",
};
pub const CMD_CHAT_LOG_MUTED: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_log_muted",
    legacy_name: "re_chat_log_muted",
    kind: CommandValueKind::Bool,
    help: "Print messages from muted players to the client console",
};
pub const CMD_CHAT_FILTER: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_filter",
    legacy_name: "re_chat_filter",
    kind: CommandValueKind::Bool,
    help: "Replace banned words from renet_bannedwords.txt in incoming chat messages",
};
pub const CMD_CHAT_FILTER_CHAR: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_filter_char",
    legacy_name: "re_chat_filter_char",
    kind: CommandValueKind::Choice {
        choices: &["*", "#"],
    },
    help: "Replacement character used by the chat word filter",
};
pub const CMD_CHAT_FILTER_WHOLE_WORDS: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_filter_whole_words",
    legacy_name: "re_chat_filter_whole_words",
    kind: CommandValueKind::Bool,
    help: "Only censor whole word matches instead of substrings",
};
pub const CMD_CHAT_FILTER_CONSOLE: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_filter_console",
    legacy_name: "re_chat_filter_console",
    kind: CommandValueKind::Bool,
    help: "Also apply chat word filter when logging chat lines to the console",
};
pub const CMD_CHAT_FILTER_SERVER: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_filter_server",
    legacy_name: "re_chat_filter_server",
    kind: CommandValueKind::Bool,
    help: "Also apply chat word filter to server system messages",
};
pub const CMD_CHAT_FILTER_NAMES: ExtCommandSpec = ExtCommandSpec {
    name: "re_chat_filter_names",
    legacy_name: "re_chat_filter_names",
    kind: CommandValueKind::Bool,
    help: "Also apply chat word filter to sender nicknames in chat",
};
pub const CMD_BINDWHEEL_MODE: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_mode",
    legacy_name: "re_bindwheel_mode",
    kind: CommandValueKind::Choice {
        choices: &["Hold", "Toggle"],
    },
    help: "Activation mode: hold key and release to run, or toggle open and click/press to confirm",
};
pub const CMD_BINDWHEEL_RESET_MOUSE: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_reset_mouse",
    legacy_name: "re_bindwheel_reset_mouse",
    kind: CommandValueKind::Bool,
    help: "Reset bind wheel cursor position to center when opening",
};
pub const CMD_BINDWHEEL_ANIM_MODE: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_anim_mode",
    legacy_name: "re_bindwheel_anim_mode",
    kind: CommandValueKind::Choice {
        choices: &["Standard", "One by one", "Expand", "Elastic"],
    },
    help: "Opening animation style of the bind wheel",
};
pub const CMD_BINDWHEEL_ANIM_MS: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_anim_ms",
    legacy_name: "re_bindwheel_anim_ms",
    kind: CommandValueKind::Int {
        min: 0,
        max: 1000,
        unit: "ms",
    },
    help: "Opening animation duration of the bind wheel in milliseconds (0 = off)",
};
pub const CMD_BINDWHEEL_HOVER_SCALE: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_hover_scale",
    legacy_name: "re_bindwheel_hover_scale",
    kind: CommandValueKind::Bool,
    help: "Scale up and nudge the hovered bind label outward",
};
pub const CMD_BINDWHEEL_HOVER_ANIM_MS: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_hover_anim_ms",
    legacy_name: "re_bindwheel_hover_anim_ms",
    kind: CommandValueKind::Int {
        min: 0,
        max: 1000,
        unit: "ms",
    },
    help: "Hover scale transition duration in milliseconds",
};
pub const CMD_BINDWHEEL_SMOOTH_HIGHLIGHT: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_smooth_highlight",
    legacy_name: "re_bindwheel_smooth_highlight",
    kind: CommandValueKind::Bool,
    help: "Smoothly glide the active sector highlight around the wheel",
};
pub const CMD_BINDWHEEL_OUTER_RADIUS: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_outer_radius",
    legacy_name: "re_bindwheel_outer_radius",
    kind: CommandValueKind::Int {
        min: 130,
        max: 280,
        unit: "",
    },
    help: "Outer radius of the bind wheel ring",
};
pub const CMD_BINDWHEEL_INNER_RADIUS: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_inner_radius",
    legacy_name: "re_bindwheel_inner_radius",
    kind: CommandValueKind::Int {
        min: 35,
        max: 140,
        unit: "",
    },
    help: "Inner deadzone radius of the bind wheel ring",
};
pub const CMD_BINDWHEEL_SECTOR_GAP: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_sector_gap",
    legacy_name: "re_bindwheel_sector_gap",
    kind: CommandValueKind::Int {
        min: 0,
        max: 12,
        unit: "",
    },
    help: "Visual angular gap between bind wheel sectors",
};
pub const CMD_BINDWHEEL_DIVIDERS: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_dividers",
    legacy_name: "re_bindwheel_dividers",
    kind: CommandValueKind::Bool,
    help: "Draw crisp boundary divider lines between bind wheel sectors",
};
pub const CMD_BINDWHEEL_SHOW_COMMAND: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_show_command",
    legacy_name: "re_bindwheel_show_command",
    kind: CommandValueKind::Bool,
    help: "Show the hovered bind name and console command inside the center deadzone",
};
pub const CMD_BINDWHEEL_FONT_SIZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_font_size",
    legacy_name: "re_bindwheel_font_size",
    kind: CommandValueKind::Int {
        min: 8,
        max: 24,
        unit: "",
    },
    help: "Base font size for bind labels on the wheel",
};
pub const CMD_BINDWHEEL_BG_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_bg_color",
    legacy_name: "re_bindwheel_bg_color",
    kind: CommandValueKind::Color,
    help: "Background ring color of the bind wheel (packed HSLA)",
};
pub const CMD_BINDWHEEL_BG_ALPHA: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_bg_alpha",
    legacy_name: "re_bindwheel_bg_alpha",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Background opacity of the bind wheel",
};
pub const CMD_BINDWHEEL_ACCENT_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_accent_color",
    legacy_name: "re_bindwheel_accent_color",
    kind: CommandValueKind::Color,
    help: "Default highlight color for the active bind sector (packed HSLA)",
};
pub const CMD_BINDWHEEL_ACCENT_ALPHA: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_accent_alpha",
    legacy_name: "re_bindwheel_accent_alpha",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Opacity of the active sector highlight",
};
pub const CMD_BINDWHEEL_BORDER_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_border_color",
    legacy_name: "re_bindwheel_border_color",
    kind: CommandValueKind::Color,
    help: "Sector divider and ring outline color (packed HSLA)",
};
pub const CMD_BINDWHEEL_BORDER_ALPHA: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_border_alpha",
    legacy_name: "re_bindwheel_border_alpha",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Opacity of sector dividers and ring outlines",
};
pub const CMD_BINDWHEEL_COLOR_PRESET: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_color_preset",
    legacy_name: "re_bindwheel_color_preset",
    kind: CommandValueKind::Choice {
        choices: &["Off", "Rainbow", "Pastel", "Ocean", "Sunset", "Neon"],
    },
    help: "Automatic color palette applied to bind wheel sectors",
};
pub const CMD_BINDWHEEL_COLOR_FX: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_color_fx",
    legacy_name: "re_bindwheel_color_fx",
    kind: CommandValueKind::Choice {
        choices: &["Off", "Shifting rainbow", "Wave", "Pulse"],
    },
    help: "Dynamic animated color effect for bind wheel sectors and highlights",
};
pub const CMD_BINDWHEEL_COLOR_FX_SPEED: ExtCommandSpec = ExtCommandSpec {
    name: "re_bindwheel_color_fx_speed",
    legacy_name: "re_bindwheel_color_fx_speed",
    kind: CommandValueKind::Int {
        min: 10,
        max: 300,
        unit: "%",
    },
    help: "Speed of dynamic bind wheel color effects",
};
pub const CMD_BLOCK_PAUSE_IN_AIR: ExtCommandSpec = ExtCommandSpec {
    name: "re_block_pause_in_air",
    legacy_name: "re_block_pause_in_air",
    kind: CommandValueKind::Bool,
    help: "Block /pause and /spec commands while your tee is in midair",
};
pub const CMD_BLOCK_PAUSE_ALLOW_WALL_HOOK: ExtCommandSpec = ExtCommandSpec {
    name: "re_block_pause_allow_wall_hook",
    legacy_name: "re_block_pause_allow_wall_hook",
    kind: CommandValueKind::Bool,
    help: "Allow /pause and /spec in midair while hooked onto a wall tile",
};
pub const CMD_BLOCK_PAUSE_ALLOW_SOLID_BELOW: ExtCommandSpec = ExtCommandSpec {
    name: "re_block_pause_allow_solid_below",
    legacy_name: "re_block_pause_allow_solid_below",
    kind: CommandValueKind::Bool,
    help: "Allow /pause and /spec in midair when a clean solid block lies straight below your tee",
};
pub const CMD_BLOCK_PAUSE_ALLOW_FROZEN: ExtCommandSpec = ExtCommandSpec {
    name: "re_block_pause_allow_frozen",
    legacy_name: "re_block_pause_allow_frozen",
    kind: CommandValueKind::Bool,
    help: "Allow /pause and /spec in midair while your tee is frozen",
};
pub const CMD_BLOCK_PAUSE_DISALLOW_ON_PLAYERS: ExtCommandSpec = ExtCommandSpec {
    name: "re_block_pause_disallow_on_players",
    legacy_name: "re_block_pause_disallow_on_players",
    kind: CommandValueKind::Bool,
    help: "Disallow /pause and /spec when standing on other players instead of treating players as a surface",
};
pub const CMD_BLOCK_PAUSE_NOTIFY: ExtCommandSpec = ExtCommandSpec {
    name: "re_block_pause_notify",
    legacy_name: "re_block_pause_notify",
    kind: CommandValueKind::Bool,
    help: "Show a notification center alert when /pause or /spec is blocked in midair",
};
pub const CMD_BLOCK_CHAT_IN_AIR: ExtCommandSpec = ExtCommandSpec {
    name: "re_block_chat_in_air",
    legacy_name: "re_block_chat_in_air",
    kind: CommandValueKind::Bool,
    help: "Block opening chat while your tee is in midair",
};
pub const CMD_BLOCK_CHAT_ALLOW_WALL_HOOK: ExtCommandSpec = ExtCommandSpec {
    name: "re_block_chat_allow_wall_hook",
    legacy_name: "re_block_chat_allow_wall_hook",
    kind: CommandValueKind::Bool,
    help: "Allow opening chat in midair while hooked onto a wall tile",
};
pub const CMD_BLOCK_CHAT_ALLOW_SOLID_BELOW: ExtCommandSpec = ExtCommandSpec {
    name: "re_block_chat_allow_solid_below",
    legacy_name: "re_block_chat_allow_solid_below",
    kind: CommandValueKind::Bool,
    help: "Allow opening chat in midair when a clean solid block lies straight below your tee",
};
pub const CMD_BLOCK_CHAT_ALLOW_FROZEN: ExtCommandSpec = ExtCommandSpec {
    name: "re_block_chat_allow_frozen",
    legacy_name: "re_block_chat_allow_frozen",
    kind: CommandValueKind::Bool,
    help: "Allow opening chat in midair while your tee is frozen",
};
pub const CMD_BLOCK_CHAT_DISALLOW_ON_PLAYERS: ExtCommandSpec = ExtCommandSpec {
    name: "re_block_chat_disallow_on_players",
    legacy_name: "re_block_chat_disallow_on_players",
    kind: CommandValueKind::Bool,
    help: "Disallow opening chat when standing on other players instead of treating players as a surface",
};
pub const CMD_BLOCK_CHAT_NOTIFY: ExtCommandSpec = ExtCommandSpec {
    name: "re_block_chat_notify",
    legacy_name: "re_block_chat_notify",
    kind: CommandValueKind::Bool,
    help: "Show a notification center alert when opening chat is blocked in midair",
};
pub const CMD_HUD_LAST_NOTIFY_BG_ALPHA: ExtCommandSpec = ExtCommandSpec {
    name: "re_hud_last_notify_bg_alpha",
    legacy_name: "re_hud_last_notify_bg_alpha",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Background opacity of the last-alive HUD bubble",
};
pub const CMD_HUD_LAST_NOTIFY_OFFSET_X: ExtCommandSpec = ExtCommandSpec {
    name: "re_hud_last_notify_offset_x",
    legacy_name: "re_hud_last_notify_offset_x",
    kind: CommandValueKind::Int {
        min: -250,
        max: 250,
        unit: "",
    },
    help: "Horizontal offset of the last-alive HUD bubble",
};
pub const CMD_HUD_LAST_NOTIFY_OFFSET_Y: ExtCommandSpec = ExtCommandSpec {
    name: "re_hud_last_notify_offset_y",
    legacy_name: "re_hud_last_notify_offset_y",
    kind: CommandValueKind::Int {
        min: -50,
        max: 250,
        unit: "",
    },
    help: "Vertical offset of the last-alive HUD bubble",
};
pub const CMD_PROFILE_SKIN: ExtCommandSpec = ExtCommandSpec {
    name: "re_profile_skin",
    legacy_name: "re_profile_skin",
    kind: CommandValueKind::Bool,
    help: "Save and load skin in profiles",
};
pub const CMD_PROFILE_COLORS: ExtCommandSpec = ExtCommandSpec {
    name: "re_profile_colors",
    legacy_name: "re_profile_colors",
    kind: CommandValueKind::Bool,
    help: "Save and load colors in profiles",
};
pub const CMD_PROFILE_EMOTE: ExtCommandSpec = ExtCommandSpec {
    name: "re_profile_emote",
    legacy_name: "re_profile_emote",
    kind: CommandValueKind::Bool,
    help: "Save and load default eyes in profiles",
};
pub const CMD_PROFILE_NAME: ExtCommandSpec = ExtCommandSpec {
    name: "re_profile_name",
    legacy_name: "re_profile_name",
    kind: CommandValueKind::Bool,
    help: "Save and load name in profiles",
};
pub const CMD_PROFILE_CLAN: ExtCommandSpec = ExtCommandSpec {
    name: "re_profile_clan",
    legacy_name: "re_profile_clan",
    kind: CommandValueKind::Bool,
    help: "Save and load clan in profiles",
};
pub const CMD_PROFILE_FLAG: ExtCommandSpec = ExtCommandSpec {
    name: "re_profile_flag",
    legacy_name: "re_profile_flag",
    kind: CommandValueKind::Bool,
    help: "Save and load country flag in profiles",
};
pub const CMD_PROFILE_OVERWRITE_CLAN_EMPTY: ExtCommandSpec = ExtCommandSpec {
    name: "re_profile_overwrite_clan_empty",
    legacy_name: "re_profile_overwrite_clan_empty",
    kind: CommandValueKind::Bool,
    help: "Overwrite clan even when saved profile clan is empty",
};
pub const CMD_PET_SHOW: ExtCommandSpec = ExtCommandSpec {
    name: "re_pet_show",
    legacy_name: "re_pet_show",
    kind: CommandValueKind::Bool,
    help: "Show floating companion pet tee",
};
pub const CMD_PET_SKIN: ExtCommandSpec = ExtCommandSpec {
    name: "re_pet_skin",
    legacy_name: "re_pet_skin",
    kind: CommandValueKind::Text,
    help: "Skin name used for companion pet",
};
pub const CMD_PET_SIZE: ExtCommandSpec = ExtCommandSpec {
    name: "re_pet_size",
    legacy_name: "re_pet_size",
    kind: CommandValueKind::Int {
        min: 10,
        max: 500,
        unit: "%",
    },
    help: "Pet size percentage relative to a tee",
};
pub const CMD_PET_ALPHA: ExtCommandSpec = ExtCommandSpec {
    name: "re_pet_alpha",
    legacy_name: "re_pet_alpha",
    kind: CommandValueKind::Int {
        min: 10,
        max: 100,
        unit: "%",
    },
    help: "Pet opacity percentage",
};
pub const CMD_FREEZE_KILL: ExtCommandSpec = ExtCommandSpec {
    name: "re_freeze_kill",
    legacy_name: "re_freeze_kill",
    kind: CommandValueKind::Bool,
    help: "Automatically kill when touching freeze",
};
pub const CMD_FREEZE_KILL_ON_GROUND: ExtCommandSpec = ExtCommandSpec {
    name: "re_freeze_kill_on_ground",
    legacy_name: "re_freeze_kill_on_ground",
    kind: CommandValueKind::Bool,
    help: "Only trigger freeze auto-kill when frozen on ground",
};
pub const CMD_NAMEPLATE_FINISH_FLAG: ExtCommandSpec = ExtCommandSpec {
    name: "re_nameplate_finish_flag",
    legacy_name: "re_nameplate_finish_flag",
    kind: CommandValueKind::Bool,
    help: "Show map finish flag to the right of player name",
};
pub const CMD_NAMEPLATE_SPEC_DIM: ExtCommandSpec = ExtCommandSpec {
    name: "re_nameplate_spec_dim",
    legacy_name: "re_nameplate_spec_dim",
    kind: CommandValueKind::Bool,
    help: "Dim overlapping nameplates around hovered player while spectating",
};
pub const CMD_IDENTITY_HIDE: ExtCommandSpec = ExtCommandSpec {
    name: "re_identity_hide",
    legacy_name: "re_identity_hide",
    kind: CommandValueKind::Bool,
    help: "Hide player identity on screen",
};
pub const CMD_IDENTITY_HIDE_DUMMY: ExtCommandSpec = ExtCommandSpec {
    name: "re_identity_hide_dummy",
    legacy_name: "re_identity_hide_dummy",
    kind: CommandValueKind::Bool,
    help: "Apply identity hiding to dummy as well",
};
pub const CMD_IDENTITY_HIDE_NAME: ExtCommandSpec = ExtCommandSpec {
    name: "re_identity_hide_name",
    legacy_name: "re_identity_hide_name",
    kind: CommandValueKind::Bool,
    help: "Replace nickname mentions on screen with configured alias",
};
pub const CMD_IDENTITY_HIDE_ALIAS: ExtCommandSpec = ExtCommandSpec {
    name: "re_identity_hide_alias",
    legacy_name: "re_identity_hide_alias",
    kind: CommandValueKind::Text,
    help: "Alias shown in place of hidden nickname",
};
pub const CMD_IDENTITY_HIDE_SKIN: ExtCommandSpec = ExtCommandSpec {
    name: "re_identity_hide_skin",
    legacy_name: "re_identity_hide_skin",
    kind: CommandValueKind::Bool,
    help: "Force uncolored default skin for hidden player",
};
pub const CMD_IDENTITY_HIDE_MESSAGES: ExtCommandSpec = ExtCommandSpec {
    name: "re_identity_hide_messages",
    legacy_name: "re_identity_hide_messages",
    kind: CommandValueKind::Bool,
    help: "Hide own sent messages locally in chat",
};
pub const CMD_IDENTITY_HIDE_EXTRAS: ExtCommandSpec = ExtCommandSpec {
    name: "re_identity_hide_extras",
    legacy_name: "re_identity_hide_extras",
    kind: CommandValueKind::Bool,
    help: "Hide clan, country flag and reset eyes for hidden player",
};
pub const CMD_AUTO_VOTE_FAR: ExtCommandSpec = ExtCommandSpec {
    name: "re_auto_vote_far",
    legacy_name: "re_auto_vote_far",
    kind: CommandValueKind::Bool,
    help: "Automatically vote no on map change votes when far in race",
};
pub const CMD_AUTO_VOTE_FAR_TIME: ExtCommandSpec = ExtCommandSpec {
    name: "re_auto_vote_far_time",
    legacy_name: "re_auto_vote_far_time",
    kind: CommandValueKind::Int {
        min: 1,
        max: 60,
        unit: "min",
    },
    help: "Minimum race time in minutes for auto F4 vote",
};
pub const CMD_AUTO_VOTE_FAR_TAG: ExtCommandSpec = ExtCommandSpec {
    name: "re_auto_vote_far_tag",
    legacy_name: "re_auto_vote_far_tag",
    kind: CommandValueKind::Bool,
    help: "Tag vote caller in chat when auto F4 triggers",
};
pub const CMD_AUTO_VOTE_FAR_TEXT: ExtCommandSpec = ExtCommandSpec {
    name: "re_auto_vote_far_text",
    legacy_name: "re_auto_vote_far_text",
    kind: CommandValueKind::Text,
    help: "Chat message sent on auto F4 vote (%t = race time in hh:mm:ss)",
};
pub const CMD_NAMEPLATE_GRADIENT: ExtCommandSpec = ExtCommandSpec {
    name: "re_nameplate_gradient",
    legacy_name: "re_nameplate_gradient",
    kind: CommandValueKind::Bool,
    help: "Render animated gradient on player nicknames",
};
pub const CMD_NAMEPLATE_GRADIENT_CLAN: ExtCommandSpec = ExtCommandSpec {
    name: "re_nameplate_gradient_clan",
    legacy_name: "re_nameplate_gradient_clan",
    kind: CommandValueKind::Bool,
    help: "Render animated gradient on player clan tags",
};
pub const CMD_NAMEPLATE_GRADIENT_MODE: ExtCommandSpec = ExtCommandSpec {
    name: "re_nameplate_gradient_mode",
    legacy_name: "re_nameplate_gradient_mode",
    kind: CommandValueKind::Choice {
        choices: &["Skin", "Custom", "Rainbow"],
    },
    help: "Gradient color source mode",
};
pub const CMD_NAMEPLATE_GRADIENT_TARGET: ExtCommandSpec = ExtCommandSpec {
    name: "re_nameplate_gradient_target",
    legacy_name: "re_nameplate_gradient_target",
    kind: CommandValueKind::Choice {
        choices: &["Own", "Others", "All"],
    },
    help: "Which players receive text gradient",
};
pub const CMD_NAMEPLATE_GRADIENT_ANIMATE_SPEED: ExtCommandSpec = ExtCommandSpec {
    name: "re_nameplate_gradient_animate_speed",
    legacy_name: "re_nameplate_gradient_animate_speed",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Gradient animation sweep speed",
};
pub const CMD_NAMEPLATE_GRADIENT_COLOR_COUNT: ExtCommandSpec = ExtCommandSpec {
    name: "re_nameplate_gradient_color_count",
    legacy_name: "re_nameplate_gradient_color_count",
    kind: CommandValueKind::Int {
        min: 2,
        max: 4,
        unit: "",
    },
    help: "Number of custom gradient color stops",
};
pub const CMD_NAMEPLATE_GRADIENT_COLOR1: ExtCommandSpec = ExtCommandSpec {
    name: "re_nameplate_gradient_color1",
    legacy_name: "re_nameplate_gradient_color1",
    kind: CommandValueKind::Color,
    help: "Custom gradient color stop 1",
};
pub const CMD_NAMEPLATE_GRADIENT_COLOR2: ExtCommandSpec = ExtCommandSpec {
    name: "re_nameplate_gradient_color2",
    legacy_name: "re_nameplate_gradient_color2",
    kind: CommandValueKind::Color,
    help: "Custom gradient color stop 2",
};
pub const CMD_NAMEPLATE_GRADIENT_COLOR3: ExtCommandSpec = ExtCommandSpec {
    name: "re_nameplate_gradient_color3",
    legacy_name: "re_nameplate_gradient_color3",
    kind: CommandValueKind::Color,
    help: "Custom gradient color stop 3",
};
pub const CMD_NAMEPLATE_GRADIENT_COLOR4: ExtCommandSpec = ExtCommandSpec {
    name: "re_nameplate_gradient_color4",
    legacy_name: "re_nameplate_gradient_color4",
    kind: CommandValueKind::Color,
    help: "Custom gradient color stop 4",
};
pub const CMD_PARTICLES_3D: ExtCommandSpec = ExtCommandSpec {
    name: "re_3d_particles",
    legacy_name: "re_3d_particles",
    kind: CommandValueKind::Bool,
    help: "Enable floating 3D wireframe particles",
};
pub const CMD_PARTICLES_3D_ONLY_ENTITIES: ExtCommandSpec = ExtCommandSpec {
    name: "re_3d_particles_only_entities",
    legacy_name: "re_3d_particles_only_entities",
    kind: CommandValueKind::Bool,
    help: "Show 3D particles in game only when entities/tiles are enabled",
};
pub const CMD_PARTICLES_3D_IN_MENU: ExtCommandSpec = ExtCommandSpec {
    name: "re_3d_particles_in_menu",
    legacy_name: "re_3d_particles_in_menu",
    kind: CommandValueKind::Bool,
    help: "Render 3D particles in main and in-game menus",
};
pub const CMD_PARTICLES_3D_TYPE: ExtCommandSpec = ExtCommandSpec {
    name: "re_3d_particles_type",
    legacy_name: "re_3d_particles_type",
    kind: CommandValueKind::Choice {
        choices: &["Cube", "Heart", "Snowflake", "Mixed"],
    },
    help: "3D particle shape",
};
pub const CMD_PARTICLES_3D_DENSITY: ExtCommandSpec = ExtCommandSpec {
    name: "re_3d_particles_density",
    legacy_name: "re_3d_particles_density",
    kind: CommandValueKind::Int {
        min: 1,
        max: 600,
        unit: "",
    },
    help: "3D particle density",
};
pub const CMD_PARTICLES_3D_SIZE_MAX: ExtCommandSpec = ExtCommandSpec {
    name: "re_3d_particles_size_max",
    legacy_name: "re_3d_particles_size_max",
    kind: CommandValueKind::Int {
        min: 2,
        max: 200,
        unit: "",
    },
    help: "Maximum size of 3D particles",
};
pub const CMD_PARTICLES_3D_SPEED: ExtCommandSpec = ExtCommandSpec {
    name: "re_3d_particles_speed",
    legacy_name: "re_3d_particles_speed",
    kind: CommandValueKind::Int {
        min: 1,
        max: 500,
        unit: "",
    },
    help: "Base speed of 3D particles",
};
pub const CMD_PARTICLES_3D_DEPTH: ExtCommandSpec = ExtCommandSpec {
    name: "re_3d_particles_depth",
    legacy_name: "re_3d_particles_depth",
    kind: CommandValueKind::Int {
        min: 10,
        max: 1000,
        unit: "",
    },
    help: "Depth range of 3D particles",
};
pub const CMD_PARTICLES_3D_ALPHA: ExtCommandSpec = ExtCommandSpec {
    name: "re_3d_particles_alpha",
    legacy_name: "re_3d_particles_alpha",
    kind: CommandValueKind::Int {
        min: 1,
        max: 100,
        unit: "%",
    },
    help: "Opacity of 3D particles",
};
pub const CMD_PARTICLES_3D_PUSH_RADIUS: ExtCommandSpec = ExtCommandSpec {
    name: "re_3d_particles_push_radius",
    legacy_name: "re_3d_particles_push_radius",
    kind: CommandValueKind::Int {
        min: 0,
        max: 1000,
        unit: "",
    },
    help: "Repulsion radius around player or cursor",
};
pub const CMD_PARTICLES_3D_PUSH_STRENGTH: ExtCommandSpec = ExtCommandSpec {
    name: "re_3d_particles_push_strength",
    legacy_name: "re_3d_particles_push_strength",
    kind: CommandValueKind::Int {
        min: 0,
        max: 2000,
        unit: "",
    },
    help: "Repulsion strength around player or cursor",
};
pub const CMD_PARTICLES_3D_COLLIDE: ExtCommandSpec = ExtCommandSpec {
    name: "re_3d_particles_collide",
    legacy_name: "re_3d_particles_collide",
    kind: CommandValueKind::Bool,
    help: "Enable collisions between 3D particles",
};
pub const CMD_PARTICLES_3D_VIEW_MARGIN: ExtCommandSpec = ExtCommandSpec {
    name: "re_3d_particles_view_margin",
    legacy_name: "re_3d_particles_view_margin",
    kind: CommandValueKind::Int {
        min: 0,
        max: 1000,
        unit: "",
    },
    help: "Extra view margin around screen for 3D particles",
};
pub const CMD_PARTICLES_3D_COLOR_MODE: ExtCommandSpec = ExtCommandSpec {
    name: "re_3d_particles_color_mode",
    legacy_name: "re_3d_particles_color_mode",
    kind: CommandValueKind::Choice {
        choices: &["Custom", "Random"],
    },
    help: "3D particle color mode",
};
pub const CMD_PARTICLES_3D_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_3d_particles_color",
    legacy_name: "re_3d_particles_color",
    kind: CommandValueKind::Color,
    help: "Custom color for 3D particles",
};
pub const CMD_PARTICLES_3D_GLOW: ExtCommandSpec = ExtCommandSpec {
    name: "re_3d_particles_glow",
    legacy_name: "re_3d_particles_glow",
    kind: CommandValueKind::Bool,
    help: "Enable glow shadow pass for 3D particles",
};
pub const CMD_PARTICLES_3D_TARGET: ExtCommandSpec = ExtCommandSpec {
    name: "re_3d_particles_target",
    legacy_name: "re_3d_particles_target",
    kind: CommandValueKind::Choice {
        choices: &["Tee", "Cursor", "Tee & Cursor", "Off"],
    },
    help: "In-game physics interaction target for 3D particles",
};
pub const CMD_PARTICLES_3D_CURSOR_PHYSICS: ExtCommandSpec = ExtCommandSpec {
    name: "re_3d_particles_cursor_physics",
    legacy_name: "re_3d_particles_cursor_physics",
    kind: CommandValueKind::Bool,
    help: "Allow pushing 3D particles with the cursor in menu and game",
};
pub const CMD_LASER_GLOW: ExtCommandSpec = ExtCommandSpec {
    name: "re_laser_glow",
    legacy_name: "re_laser_glow",
    kind: CommandValueKind::Bool,
    help: "Enable custom visual style for rifle laser",
};
pub const CMD_LASER_GLOW_POWER: ExtCommandSpec = ExtCommandSpec {
    name: "re_laser_glow_power",
    legacy_name: "re_laser_glow_power",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Rifle laser glow intensity",
};
pub const CMD_LASER_GLOW_MODE: ExtCommandSpec = ExtCommandSpec {
    name: "re_laser_glow_mode",
    legacy_name: "re_laser_glow_mode",
    kind: CommandValueKind::Choice {
        choices: &["Classic", "Prism", "Pulse", "Crystal"],
    },
    help: "Rifle laser visual style",
};
pub const CMD_LASER_GLOW_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_laser_glow_color",
    legacy_name: "re_laser_glow_color",
    kind: CommandValueKind::Color,
    help: "Custom color for rifle laser (0 uses default)",
};
pub const CMD_SHOTGUN_GLOW: ExtCommandSpec = ExtCommandSpec {
    name: "re_shotgun_glow",
    legacy_name: "re_shotgun_glow",
    kind: CommandValueKind::Bool,
    help: "Enable custom visual style for shotgun laser",
};
pub const CMD_SHOTGUN_GLOW_POWER: ExtCommandSpec = ExtCommandSpec {
    name: "re_shotgun_glow_power",
    legacy_name: "re_shotgun_glow_power",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Shotgun laser glow intensity",
};
pub const CMD_SHOTGUN_GLOW_MODE: ExtCommandSpec = ExtCommandSpec {
    name: "re_shotgun_glow_mode",
    legacy_name: "re_shotgun_glow_mode",
    kind: CommandValueKind::Choice {
        choices: &["Classic", "Prism", "Pulse", "Crystal"],
    },
    help: "Shotgun laser visual style",
};
pub const CMD_SHOTGUN_GLOW_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_shotgun_glow_color",
    legacy_name: "re_shotgun_glow_color",
    kind: CommandValueKind::Color,
    help: "Custom color for shotgun laser (0 uses default)",
};
pub const CMD_MOTION_BLUR: ExtCommandSpec = ExtCommandSpec {
    name: "re_motion_blur",
    legacy_name: "re_motion_blur",
    kind: CommandValueKind::Bool,
    help: "Enable motion blur via previous-frame blending",
};
pub const CMD_MOTION_BLUR_STRENGTH: ExtCommandSpec = ExtCommandSpec {
    name: "re_motion_blur_strength",
    legacy_name: "re_motion_blur_strength",
    kind: CommandValueKind::Int {
        min: 0,
        max: 95,
        unit: "%",
    },
    help: "Motion blur frame blending strength",
};
pub const CMD_COLOR_CORRECTION: ExtCommandSpec = ExtCommandSpec {
    name: "re_color_correction",
    legacy_name: "re_color_correction",
    kind: CommandValueKind::Bool,
    help: "Enable screen color grading and presets",
};
pub const CMD_COLOR_PRESET: ExtCommandSpec = ExtCommandSpec {
    name: "re_color_preset",
    legacy_name: "re_color_preset",
    kind: CommandValueKind::Choice {
        choices: &[
            "Standard",
            "Night",
            "Cinema",
            "Monochrome",
            "Noir",
            "High Contrast",
            "Vibrant",
            "Gloomy",
            "Warm",
            "Cool",
            "Manual",
        ],
    },
    help: "Color grading preset or manual adjustment",
};
pub const CMD_COLOR_PRESET_STRENGTH: ExtCommandSpec = ExtCommandSpec {
    name: "re_color_preset_strength",
    legacy_name: "re_color_preset_strength",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Color grading intensity",
};
pub const CMD_COLOR_BRIGHTNESS: ExtCommandSpec = ExtCommandSpec {
    name: "re_color_brightness",
    legacy_name: "re_color_brightness",
    kind: CommandValueKind::Int {
        min: -50,
        max: 50,
        unit: "%",
    },
    help: "Manual brightness offset",
};
pub const CMD_COLOR_CONTRAST: ExtCommandSpec = ExtCommandSpec {
    name: "re_color_contrast",
    legacy_name: "re_color_contrast",
    kind: CommandValueKind::Int {
        min: 50,
        max: 200,
        unit: "%",
    },
    help: "Manual contrast scale",
};
pub const CMD_COLOR_SATURATION: ExtCommandSpec = ExtCommandSpec {
    name: "re_color_saturation",
    legacy_name: "re_color_saturation",
    kind: CommandValueKind::Int {
        min: 0,
        max: 200,
        unit: "%",
    },
    help: "Manual color saturation",
};
pub const CMD_COLOR_VIBRANCE: ExtCommandSpec = ExtCommandSpec {
    name: "re_color_vibrance",
    legacy_name: "re_color_vibrance",
    kind: CommandValueKind::Int {
        min: -100,
        max: 100,
        unit: "%",
    },
    help: "Manual vibrance adjustment",
};
pub const CMD_COLOR_TEMPERATURE: ExtCommandSpec = ExtCommandSpec {
    name: "re_color_temperature",
    legacy_name: "re_color_temperature",
    kind: CommandValueKind::Int {
        min: -100,
        max: 100,
        unit: "",
    },
    help: "Manual color temperature (-cool to +warm)",
};
pub const CMD_COLOR_TINT: ExtCommandSpec = ExtCommandSpec {
    name: "re_color_tint",
    legacy_name: "re_color_tint",
    kind: CommandValueKind::Int {
        min: -100,
        max: 100,
        unit: "",
    },
    help: "Manual green-magenta tint",
};
pub const CMD_COLOR_GAMMA: ExtCommandSpec = ExtCommandSpec {
    name: "re_color_gamma",
    legacy_name: "re_color_gamma",
    kind: CommandValueKind::Int {
        min: 50,
        max: 200,
        unit: "%",
    },
    help: "Manual gamma curve",
};
pub const CMD_COLOR_ADAPTIVE: ExtCommandSpec = ExtCommandSpec {
    name: "re_color_adaptive",
    legacy_name: "re_color_adaptive",
    kind: CommandValueKind::Bool,
    help: "Adapt color warmth and brightness based on time of day",
};
pub const CMD_COLOR_ADAPTIVE_STRENGTH: ExtCommandSpec = ExtCommandSpec {
    name: "re_color_adaptive_strength",
    legacy_name: "re_color_adaptive_strength",
    kind: CommandValueKind::Int {
        min: 0,
        max: 100,
        unit: "%",
    },
    help: "Strength of time-of-day adaptive color adjustment",
};
pub const CMD_CVD_ENABLED: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_enabled",
    legacy_name: "re_cvd_enabled",
    kind: CommandValueKind::Bool,
    help: "Enable multi-condition color blindness compensation",
};
pub const CMD_CVD_PROTANOMALY: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_protanomaly",
    legacy_name: "re_cvd_protanomaly",
    kind: CommandValueKind::Bool,
    help: "Enable Protanomaly compensation",
};
pub const CMD_CVD_PROTANOMALY_SEV: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_protanomaly_sev",
    legacy_name: "re_cvd_protanomaly_sev",
    kind: CommandValueKind::Int {
        min: 10,
        max: 100,
        unit: "%",
    },
    help: "Protanomaly compensation strength",
};
pub const CMD_CVD_DEUTERANOMALY: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_deuteranomaly",
    legacy_name: "re_cvd_deuteranomaly",
    kind: CommandValueKind::Bool,
    help: "Enable Deuteranomaly compensation",
};
pub const CMD_CVD_DEUTERANOMALY_SEV: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_deuteranomaly_sev",
    legacy_name: "re_cvd_deuteranomaly_sev",
    kind: CommandValueKind::Int {
        min: 10,
        max: 100,
        unit: "%",
    },
    help: "Deuteranomaly compensation strength",
};
pub const CMD_CVD_TRITANOMALY: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_tritanomaly",
    legacy_name: "re_cvd_tritanomaly",
    kind: CommandValueKind::Bool,
    help: "Enable Tritanomaly compensation",
};
pub const CMD_CVD_TRITANOMALY_SEV: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_tritanomaly_sev",
    legacy_name: "re_cvd_tritanomaly_sev",
    kind: CommandValueKind::Int {
        min: 10,
        max: 100,
        unit: "%",
    },
    help: "Tritanomaly compensation strength",
};
pub const CMD_CVD_PROTANOPIA: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_protanopia",
    legacy_name: "re_cvd_protanopia",
    kind: CommandValueKind::Bool,
    help: "Enable Protanopia compensation",
};
pub const CMD_CVD_PROTANOPIA_SEV: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_protanopia_sev",
    legacy_name: "re_cvd_protanopia_sev",
    kind: CommandValueKind::Int {
        min: 10,
        max: 100,
        unit: "%",
    },
    help: "Protanopia compensation strength",
};
pub const CMD_CVD_DEUTERANOPIA: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_deuteranopia",
    legacy_name: "re_cvd_deuteranopia",
    kind: CommandValueKind::Bool,
    help: "Enable Deuteranopia compensation",
};
pub const CMD_CVD_DEUTERANOPIA_SEV: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_deuteranopia_sev",
    legacy_name: "re_cvd_deuteranopia_sev",
    kind: CommandValueKind::Int {
        min: 10,
        max: 100,
        unit: "%",
    },
    help: "Deuteranopia compensation strength",
};
pub const CMD_CVD_TRITANOPIA: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_tritanopia",
    legacy_name: "re_cvd_tritanopia",
    kind: CommandValueKind::Bool,
    help: "Enable Tritanopia compensation",
};
pub const CMD_CVD_TRITANOPIA_SEV: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_tritanopia_sev",
    legacy_name: "re_cvd_tritanopia_sev",
    kind: CommandValueKind::Int {
        min: 10,
        max: 100,
        unit: "%",
    },
    help: "Tritanopia compensation strength",
};
pub const CMD_CVD_ROD_MONO: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_rod_mono",
    legacy_name: "re_cvd_rod_mono",
    kind: CommandValueKind::Bool,
    help: "Enable Rod monochromacy luminance-encoded compensation",
};
pub const CMD_CVD_ROD_MONO_SEV: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_rod_mono_sev",
    legacy_name: "re_cvd_rod_mono_sev",
    kind: CommandValueKind::Int {
        min: 10,
        max: 100,
        unit: "%",
    },
    help: "Rod monochromacy compensation strength",
};
pub const CMD_CVD_BCM: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_bcm",
    legacy_name: "re_cvd_bcm",
    kind: CommandValueKind::Bool,
    help: "Enable Blue cone monochromacy S-cone/rod compensation",
};
pub const CMD_CVD_BCM_SEV: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_bcm_sev",
    legacy_name: "re_cvd_bcm_sev",
    kind: CommandValueKind::Int {
        min: 10,
        max: 100,
        unit: "%",
    },
    help: "Blue cone monochromacy compensation strength",
};
pub const CMD_CVD_VERRIEST1: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_verriest1",
    legacy_name: "re_cvd_verriest1",
    kind: CommandValueKind::Bool,
    help: "Enable acquired Verriest type I compensation",
};
pub const CMD_CVD_VERRIEST1_SEV: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_verriest1_sev",
    legacy_name: "re_cvd_verriest1_sev",
    kind: CommandValueKind::Int {
        min: 10,
        max: 100,
        unit: "%",
    },
    help: "Verriest type I compensation strength",
};
pub const CMD_CVD_VERRIEST2: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_verriest2",
    legacy_name: "re_cvd_verriest2",
    kind: CommandValueKind::Bool,
    help: "Enable acquired Verriest type II compensation",
};
pub const CMD_CVD_VERRIEST2_SEV: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_verriest2_sev",
    legacy_name: "re_cvd_verriest2_sev",
    kind: CommandValueKind::Int {
        min: 10,
        max: 100,
        unit: "%",
    },
    help: "Verriest type II compensation strength",
};
pub const CMD_CVD_VERRIEST3: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_verriest3",
    legacy_name: "re_cvd_verriest3",
    kind: CommandValueKind::Bool,
    help: "Enable acquired Verriest type III compensation",
};
pub const CMD_CVD_VERRIEST3_SEV: ExtCommandSpec = ExtCommandSpec {
    name: "re_cvd_verriest3_sev",
    legacy_name: "re_cvd_verriest3_sev",
    kind: CommandValueKind::Int {
        min: 10,
        max: 100,
        unit: "%",
    },
    help: "Verriest type III compensation strength",
};
pub const CMD_PISTOL_RECOIL: ExtCommandSpec = ExtCommandSpec {
    name: "re_pistol_recoil",
    legacy_name: "re_pistol_recoil",
    kind: CommandValueKind::Bool,
    help: "Enable enhanced visual pistol recoil animation",
};
pub const CMD_PISTOL_RECOIL_STRENGTH: ExtCommandSpec = ExtCommandSpec {
    name: "re_pistol_recoil_strength",
    legacy_name: "re_pistol_recoil_strength",
    kind: CommandValueKind::Int {
        min: 25,
        max: 250,
        unit: "%",
    },
    help: "Pistol visual recoil kick strength",
};
pub const CMD_PISTOL_SMOKE: ExtCommandSpec = ExtCommandSpec {
    name: "re_pistol_smoke",
    legacy_name: "re_pistol_smoke",
    kind: CommandValueKind::Bool,
    help: "Emit muzzle smoke puffs when firing pistol",
};
pub const CMD_PISTOL_CASINGS: ExtCommandSpec = ExtCommandSpec {
    name: "re_pistol_casings",
    legacy_name: "re_pistol_casings",
    kind: CommandValueKind::Bool,
    help: "Eject spinning brass shell casings when firing pistol",
};
pub const CMD_TEE_ELASTIC: ExtCommandSpec = ExtCommandSpec {
    name: "re_tee_elastic",
    legacy_name: "re_tee_elastic",
    kind: CommandValueKind::Bool,
    help: "Apply elastic squash-and-stretch deformation when hit by hammer",
};
pub const CMD_TEE_ELASTIC_STRENGTH: ExtCommandSpec = ExtCommandSpec {
    name: "re_tee_elastic_strength",
    legacy_name: "re_tee_elastic_strength",
    kind: CommandValueKind::Int {
        min: 20,
        max: 200,
        unit: "%",
    },
    help: "Elastic tee deformation intensity",
};
pub const CMD_JUMP_SHOCKWAVE: ExtCommandSpec = ExtCommandSpec {
    name: "re_jump_shockwave",
    legacy_name: "re_jump_shockwave",
    kind: CommandValueKind::Bool,
    help: "Render refractive shockwave ring when jumping from ground",
};
pub const CMD_JUMP_SHOCKWAVE_OTHERS: ExtCommandSpec = ExtCommandSpec {
    name: "re_jump_shockwave_others",
    legacy_name: "re_jump_shockwave_others",
    kind: CommandValueKind::Bool,
    help: "Show jump shockwaves for other players",
};
pub const CMD_JUMP_SHOCKWAVE_RADIUS: ExtCommandSpec = ExtCommandSpec {
    name: "re_jump_shockwave_radius",
    legacy_name: "re_jump_shockwave_radius",
    kind: CommandValueKind::Int {
        min: 10,
        max: 45,
        unit: "",
    },
    help: "Shockwave expansion radius in tenths of a tile",
};
pub const CMD_JUMP_SHOCKWAVE_STRENGTH: ExtCommandSpec = ExtCommandSpec {
    name: "re_jump_shockwave_strength",
    legacy_name: "re_jump_shockwave_strength",
    kind: CommandValueKind::Int {
        min: 10,
        max: 200,
        unit: "%",
    },
    help: "Shockwave space distortion strength",
};
pub const CMD_HOOK_GLOW: ExtCommandSpec = ExtCommandSpec {
    name: "re_hook_glow",
    legacy_name: "re_hook_glow",
    kind: CommandValueKind::Bool,
    help: "Render soft luminous glow around hooks",
};
pub const CMD_HOOK_GLOW_TARGET: ExtCommandSpec = ExtCommandSpec {
    name: "re_hook_glow_target",
    legacy_name: "re_hook_glow_target",
    kind: CommandValueKind::Choice {
        choices: &["Own", "All"],
    },
    help: "Which players receive hook glow",
};
pub const CMD_HOOK_GLOW_COLOR_MODE: ExtCommandSpec = ExtCommandSpec {
    name: "re_hook_glow_color_mode",
    legacy_name: "re_hook_glow_color_mode",
    kind: CommandValueKind::Choice {
        choices: &["Solid", "Tee color", "RGB", "Speed"],
    },
    help: "Hook glow coloring mode",
};
pub const CMD_HOOK_GLOW_COLOR: ExtCommandSpec = ExtCommandSpec {
    name: "re_hook_glow_color",
    legacy_name: "re_hook_glow_color",
    kind: CommandValueKind::Color,
    help: "Solid hook glow color (packed HSLA)",
};
pub const CMD_HOOK_GLOW_RAINBOW_SPEED: ExtCommandSpec = ExtCommandSpec {
    name: "re_hook_glow_rainbow_speed",
    legacy_name: "re_hook_glow_rainbow_speed",
    kind: CommandValueKind::Int {
        min: 10,
        max: 200,
        unit: "%",
    },
    help: "RGB cycle speed percentage for hook glow",
};
pub const CMD_HOOK_GLOW_THICKNESS: ExtCommandSpec = ExtCommandSpec {
    name: "re_hook_glow_thickness",
    legacy_name: "re_hook_glow_thickness",
    kind: CommandValueKind::Int {
        min: 2,
        max: 18,
        unit: "",
    },
    help: "Hook glow width in world units",
};
pub const CMD_HOOK_GLOW_INTENSITY: ExtCommandSpec = ExtCommandSpec {
    name: "re_hook_glow_intensity",
    legacy_name: "re_hook_glow_intensity",
    kind: CommandValueKind::Int {
        min: 10,
        max: 200,
        unit: "%",
    },
    help: "Hook glow brightness percentage",
};
pub const CMD_SCREEN_STRETCH: ExtCommandSpec = ExtCommandSpec {
    name: "re_screen_stretch",
    legacy_name: "re_screen_stretch",
    kind: CommandValueKind::Choice {
        choices: &["Off", "16:9", "16:10", "4:3", "5:4", "21:9", "1:1", "Custom"],
    },
    help: "Resolution-preserving aspect ratio stretch preset",
};
pub const CMD_SCREEN_STRETCH_RATIO: ExtCommandSpec = ExtCommandSpec {
    name: "re_screen_stretch_ratio",
    legacy_name: "re_screen_stretch_ratio",
    kind: CommandValueKind::Int {
        min: 50,
        max: 300,
        unit: "%",
    },
    help: "Custom aspect ratio percentage (133 = 4:3, 178 = 16:9)",
};
pub const CMD_SCREEN_STRETCH_WORLD: ExtCommandSpec = ExtCommandSpec {
    name: "re_screen_stretch_world",
    legacy_name: "re_screen_stretch_world",
    kind: CommandValueKind::Bool,
    help: "Apply aspect stretch to world camera and gameplay",
};
pub const CMD_SCREEN_STRETCH_HUD: ExtCommandSpec = ExtCommandSpec {
    name: "re_screen_stretch_hud",
    legacy_name: "re_screen_stretch_hud",
    kind: CommandValueKind::Bool,
    help: "Apply aspect stretch to HUD overlay",
};
pub const CMD_SCREEN_STRETCH_MENUS: ExtCommandSpec = ExtCommandSpec {
    name: "re_screen_stretch_menus",
    legacy_name: "re_screen_stretch_menus",
    kind: CommandValueKind::Bool,
    help: "Apply aspect stretch to menus and UI panels",
};

/// Hold-to-show stroke console command name for the jump height indicator.
pub const CMD_JUMP_HEIGHT_HOLD_NAME: &str = "+re_jump_height";

/// All extended commands registered into `Console` during client startup.
pub const EXTENTED_COMMANDS: &[ExtCommandSpec] = &[
    CMD_CUSTOM_FONT,
    CMD_FONT_SIZE,
    CMD_HAMMER_MODE,
    CMD_EMOTE_WHEEL_ANIM_MS,
    CMD_EMOTE_WHEEL_ANIM_MODE,
    CMD_EMOTE_WHEEL_HOVER_SCALE,
    CMD_EMOTE_WHEEL_HOVER_ANIM_MS,
    CMD_NAMEPLATE_PING_CIRCLE,
    CMD_NAMEPLATE_PING_POSITION,
    CMD_NAMEPLATE_PING_STYLE,
    CMD_NAMEPLATE_PING_HIDE_MS,
    CMD_NAMEPLATE_COUNTRY,
    CMD_WHITE_FEET,
    CMD_FAST_INPUT,
    CMD_FAST_INPUT_AMOUNT,
    CMD_FAST_INPUT_OTHERS,
    CMD_FAST_INPUT_REPREDICT_HOOK,
    CMD_INPUT_PRED_MODE,
    CMD_INPUT_PRED_AMOUNT_TICKS,
    CMD_INPUT_F_AMOUNT,
    CMD_INPUT_BEST_SMOOTHING,
    CMD_INPUT_LATENCY_COMP,
    CMD_INPUT_PRED_INTERP,
    CMD_INPUT_PRED_INTERP_CURVE,
    CMD_INPUT_ADAPTIVE_JITTER,
    CMD_INPUT_BOUNDARY_FILTER,
    CMD_INPUT_SPLIT_HOOK,
    CMD_INPUT_HOOK_AMOUNT_MS,
    CMD_INPUT_HOOK_AMOUNT_TICKS,
    CMD_INPUT_SNOW_HOOK_LINK,
    CMD_INPUT_OTHERS_SEPARATE,
    CMD_INPUT_OTHERS_AMOUNT_MS,
    CMD_INPUT_OTHERS_AMOUNT_TICKS,
    CMD_INPUT_OTHERS_ONLY_FROZEN,
    CMD_INPUT_OTHERS_IMMEDIATE,
    CMD_ALWAYS_REPREDICT,
    CMD_INPUT_DEBOUNCE,
    CMD_SNAP_TAP,
    CMD_SNAP_TAP_DELAY_MS,
    CMD_MICRO_TAP,
    CMD_MICRO_TAP_CONDITION,
    CMD_MICRO_TAP_TICKS,
    CMD_AUTO_MARGIN,
    CMD_FAST_MAP_DOWNLOAD,
    CMD_FAST_MAP_DOWNLOAD_WINDOW,
    CMD_PREDICT_DDNET_TELEPORT,
    CMD_PREDICT_TELE_TO_DEATH,
    CMD_PREDICT_DEATH_TILES,
    CMD_PREDICT_OTHERS_EFFECTS,
    CMD_PREDICT_GRENADE_GORES_TELE,
    CMD_PREDICT_VANILLA_HAMMER_FIX,
    CMD_GORES_MODE,
    CMD_GORES_RETURN_DELAY_MS,
    CMD_GORES_BUFFER,
    CMD_GORES_HUD_HAMMER,
    CMD_GORES_NOTIFY_HAMMER,
    CMD_GORES_NOTIFY_HAMMER_MS,
    CMD_HUD_WEAPON_ANIM,
    CMD_REMOVE_ANTI,
    CMD_REMOVE_ANTI_TICKS,
    CMD_REMOVE_ANTI_DELAY_TICKS,
    CMD_UNPRED_OTHERS_IN_FREEZE,
    CMD_PRED_MARGIN_IN_FREEZE,
    CMD_PRED_MARGIN_IN_FREEZE_AMOUNT,
    CMD_ANTIPING_IMPROVED,
    CMD_ANTIPING_STABLE_DIRECTION,
    CMD_ANTIPING_NEGATIVE_BUFFER,
    CMD_ANTIPING_UNCERTAINTY_SCALE,
    CMD_HIDE_JOIN_MOTD,
    CMD_SCOREBOARD_ALWAYS_CURSOR,
    CMD_AUTO_SELECT_HAMMER,
    CMD_CHAT_STRIP_SERVER_PREFIX,
    CMD_CHAT_STRIP_ECHO_DASH,
    CMD_CHAT_HIDE_IDS,
    CMD_CHAT_BUBBLE_GAP,
    CMD_CHAT_BUBBLE_ROUNDING,
    CMD_CHAT_BUBBLE_CUSTOM_OPACITY,
    CMD_CHAT_BUBBLE_OPACITY,
    CMD_CHAT_ACCENT_STRIPE,
    CMD_CHAT_ACTIONS,
    CMD_CHAT_TEXT_SELECT,
    CMD_CHAT_MULTI_SELECT,
    CMD_CHAT_PLAYER_PICKER,
    CMD_CHAT_COMMAND_HINTS,
    CMD_CHAT_FIX_LAYOUT,
    CMD_CHAT_SHOW_LAYOUT,
    CMD_CHAT_SAVE_DRAFT,
    CMD_CHAT_DRAFT_SHARE_MODES,
    CMD_CHAT_SCROLL,
    CMD_CHAT_SCROLLBAR_SIDE,
    CMD_CHAT_ANIM_OPEN,
    CMD_CHAT_ANIM_MESSAGES,
    CMD_CHAT_ANIM_TYPING,
    CMD_CHAT_ANIM_CURSOR,
    CMD_CHAT_TRANSLATE_PROVIDER,
    CMD_CHAT_TRANSLATE_TARGET,
    CMD_CHAT_TRANSLATE_CMD,
    CMD_CHAT_TRANSLATE_INSTANT,
    CMD_CHAT_TRANSLATE_LIBRE_URL,
    CMD_CHAT_TRANSLATE_LIBRE_KEY,
    CMD_JUMP_HEIGHT,
    CMD_JUMP_HEIGHT_COLOR,
    CMD_JUMP_HEIGHT_SIZE,
    CMD_JUMP_HEIGHT_ALPHA,
    CMD_JUMP_HEIGHT_CEILING_STOP,
    CMD_JUMP_HEIGHT_HIDE_NO_JUMP,
    CMD_INFO_PANEL,
    CMD_INFO_PANEL_ANCHOR,
    CMD_INFO_PANEL_OFFSET_Y,
    CMD_INFO_PANEL_WIDTH,
    CMD_INFO_PANEL_FIT_WIDTH,
    CMD_INFO_PANEL_FONT_SIZE,
    CMD_INFO_PANEL_ROUNDING,
    CMD_INFO_PANEL_BG_COLOR,
    CMD_INFO_PANEL_BG_ALPHA,
    CMD_INFO_PANEL_TEXT_COLOR,
    CMD_INFO_PANEL_TEXT_ALPHA,
    CMD_INFO_PANEL_LABEL_COLOR,
    CMD_INFO_PANEL_ACCENT,
    CMD_INFO_PANEL_ACCENT_COLOR,
    CMD_INFO_PANEL_LABELS,
    CMD_INFO_PANEL_ICONS,
    CMD_INFO_PANEL_ICONS_POSITION,
    CMD_INFO_PANEL_DIVIDERS,
    CMD_INFO_PANEL_COMPACT,
    CMD_INFO_PANEL_DYNAMIC_COLORS,
    CMD_INFO_PANEL_12H,
    CMD_INFO_PANEL_SECONDS,
    CMD_INFO_PANEL_TIMEZONE,
    CMD_INFO_PANEL_TIMEZONE_FORMAT,
    CMD_INFO_PANEL_PING_MS,
    CMD_INFO_PANEL_PRED_MS,
    CMD_INFO_PANEL_FPS_CUR,
    CMD_INFO_PANEL_FPS_AVG,
    CMD_INFO_PANEL_FPS_MAX,
    CMD_INFO_PANEL_ORDER,
    CMD_INFO_PANEL_SHOW_LOCAL_TIME,
    CMD_INFO_PANEL_SHOW_RACE_TIME,
    CMD_INFO_PANEL_SHOW_FPS,
    CMD_INFO_PANEL_SHOW_PING,
    CMD_INFO_PANEL_SHOW_PREDICTION,
    CMD_INFO_PANEL_SHOW_POSITION,
    CMD_INFO_PANEL_SHOW_VELOCITY,
    CMD_INFO_PANEL_SHOW_ANGLE,
    CMD_INFO_PANEL_SHOW_ZOOM,
    CMD_FROZEN_TEES,
    CMD_FROZEN_TEES_LAYOUT,
    CMD_FROZEN_TEES_SKINS,
    CMD_FROZEN_TEES_TEAM_ONLY,
    CMD_FROZEN_TEES_TEXT,
    CMD_FROZEN_TEES_SIZE,
    CMD_FROZEN_TEES_MAX_ROWS,
    CMD_OUTLINE,
    CMD_OUTLINE_ENTITIES,
    CMD_OUTLINE_SOLID,
    CMD_OUTLINE_WIDTH_SOLID,
    CMD_OUTLINE_COLOR_SOLID,
    CMD_OUTLINE_FREEZE,
    CMD_OUTLINE_WIDTH_FREEZE,
    CMD_OUTLINE_COLOR_FREEZE,
    CMD_OUTLINE_UNFREEZE,
    CMD_OUTLINE_WIDTH_UNFREEZE,
    CMD_OUTLINE_COLOR_UNFREEZE,
    CMD_OUTLINE_KILL,
    CMD_OUTLINE_WIDTH_KILL,
    CMD_OUTLINE_COLOR_KILL,
    CMD_OUTLINE_TELE,
    CMD_OUTLINE_WIDTH_TELE,
    CMD_OUTLINE_COLOR_TELE,
    CMD_RGB_TEES,
    CMD_RGB_WEAPONS,
    CMD_RGB_HOOK,
    CMD_RGB_OTHERS,
    CMD_RGB_MODE,
    CMD_RGB_SPEED,
    CMD_TEE_TAIL,
    CMD_TEE_TAIL_OTHERS,
    CMD_TEE_TAIL_FADE,
    CMD_TEE_TAIL_TAPER,
    CMD_TEE_TAIL_COLOR_MODE,
    CMD_TEE_TAIL_STYLE,
    CMD_TEE_TAIL_SPARKLE_DENSITY,
    CMD_TEE_TAIL_SPARKLE_SIZE,
    CMD_TEE_TAIL_SPARKLE_SPREAD,
    CMD_TEE_TAIL_SPARKLE_SPEED,
    CMD_TEE_TAIL_HELIX_COUNT,
    CMD_TEE_TAIL_COLOR,
    CMD_TEE_TAIL_WIDTH,
    CMD_TEE_TAIL_LENGTH,
    CMD_TEE_TAIL_ALPHA,
    CMD_BG_DRAW_COLOR,
    CMD_BG_DRAW_WIDTH,
    CMD_BG_DRAW_FADE_TIME,
    CMD_BG_DRAW_MAX_ITEMS,
    CMD_PLAYER_INDICATOR,
    CMD_PLAYER_INDICATOR_FREEZE_ONLY,
    CMD_PLAYER_INDICATOR_TEAM_ONLY,
    CMD_PLAYER_INDICATOR_HIDE_VISIBLE,
    CMD_PLAYER_INDICATOR_TEES,
    CMD_PLAYER_INDICATOR_RADIUS,
    CMD_PLAYER_INDICATOR_OPACITY,
    CMD_PLAYER_INDICATOR_VAR_DIST,
    CMD_PLAYER_INDICATOR_OFFSET,
    CMD_PLAYER_INDICATOR_OFFSET_MAX,
    CMD_PLAYER_INDICATOR_MAX_DIST,
    CMD_PLAYER_INDICATOR_ALIVE_COLOR,
    CMD_PLAYER_INDICATOR_FREEZE_COLOR,
    CMD_PLAYER_INDICATOR_SAVED_COLOR,
    CMD_PLAYER_INDICATOR_SMOOTH,
    CMD_PLAYER_INDICATOR_TRAIL,
    CMD_PLAYER_INDICATOR_EVENTS,
    CMD_HAMMER_HIT,
    CMD_HAMMER_HIT_STYLE,
    CMD_HAMMER_HIT_COLOR_MODE,
    CMD_HAMMER_HIT_COLOR,
    CMD_HAMMER_HIT_SIZE,
    CMD_DETAILED_VOTES_COUNTS,
    CMD_DETAILED_VOTES_BAR,
    CMD_NOTIFY_CENTER,
    CMD_NOTIFY_FINISH,
    CMD_NOTIFY_KILL,
    CMD_NOTIFY_FRIEND_JOIN,
    CMD_NOTIFY_FRIEND_LEAVE,
    CMD_NOTIFY_FRIEND_DEATH,
    CMD_NOTIFY_PAUSE_MOVE,
    CMD_NOTIFY_PAUSE_PUSHED,
    CMD_NOTIFY_PAUSE_DELAY_MS,
    CMD_NOTIFY_ICONS,
    CMD_NOTIFY_ANIM,
    CMD_NOTIFY_ACCENT,
    CMD_NOTIFY_ACCENT_SIDE,
    CMD_NOTIFY_PROGRESS,
    CMD_NOTIFY_PROGRESS_POS,
    CMD_NOTIFY_DURATION_MS,
    CMD_NOTIFY_MAX_VISIBLE,
    CMD_NOTIFY_WIDTH,
    CMD_NOTIFY_FONT_SIZE,
    CMD_NOTIFY_ROUNDING,
    CMD_NOTIFY_OFFSET_Y,
    CMD_NOTIFY_GAP,
    CMD_NOTIFY_BG_COLOR,
    CMD_NOTIFY_BG_ALPHA,
    CMD_NOTIFY_TEXT_COLOR,
    CMD_NOTIFY_TEXT_ALPHA,
    CMD_HUD_LAST_NOTIFY,
    CMD_HUD_LAST_NOTIFY_OTHERS,
    CMD_HUD_LAST_NOTIFY_TEAM_ONLY,
    CMD_HUD_LAST_NOTIFY_IGNORE_DUMMY,
    CMD_HUD_LAST_NOTIFY_TEXT,
    CMD_HUD_LAST_NOTIFY_SIZE,
    CMD_HUD_LAST_NOTIFY_TEXT_COLOR,
    CMD_HUD_LAST_NOTIFY_BG_COLOR,
    CMD_HUD_LAST_NOTIFY_BG_ALPHA,
    CMD_HUD_LAST_NOTIFY_OFFSET_X,
    CMD_HUD_LAST_NOTIFY_OFFSET_Y,
    CMD_NOTIFY_LAST_ALIVE,
    CMD_NOTIFY_LAST_ALIVE_OTHERS,
    CMD_NOTIFY_LAST_ALIVE_TEAM_ONLY,
    CMD_NOTIFY_LAST_ALIVE_IGNORE_DUMMY,
    CMD_FLOATING_CHAT,
    CMD_FLOATING_CHAT_SELF,
    CMD_FLOATING_CHAT_REPLACE_EMOTE,
    CMD_FLOATING_CHAT_STATUS_DOTS_ONLY,
    CMD_FLOATING_CHAT_DURATION,
    CMD_FLOATING_CHAT_MAX_COUNT,
    CMD_FLOATING_CHAT_ANIM,
    CMD_FLOATING_CHAT_WIDTH,
    CMD_FLOATING_CHAT_FONT_SIZE,
    CMD_FLOATING_CHAT_PADDING,
    CMD_FLOATING_CHAT_ROUNDING,
    CMD_FLOATING_CHAT_GAP,
    CMD_FLOATING_CHAT_OFFSET_Y,
    CMD_FLOATING_CHAT_BG_COLOR,
    CMD_FLOATING_CHAT_BG_ALPHA,
    CMD_FLOATING_CHAT_TEXT_ALPHA,
    CMD_FLOATING_CHAT_SELF_ALPHA,
    CMD_NAMEPLATE_MENU_ICON,
    CMD_HIDE_MENU_STATUS,
    CMD_HIDE_CHAT_STATUS,
    CMD_HIDE_CHAT_STATUS_COMMANDS_ONLY,
    CMD_MENU_TEE_CURSOR,
    CMD_MENU_ANIM_HOVER,
    CMD_MENU_ANIM_SETTINGS,
    CMD_MENU_ANIM_OTHER,
    CMD_MENU_UI_SOUNDS,
    CMD_MENU_UI_SOUND_HOVER,
    CMD_MENU_UI_SOUND_BUTTON,
    CMD_MENU_UI_SOUND_CHECKBOX,
    CMD_MENU_UI_SOUND_SLIDER,
    CMD_MENU_UI_SOUND_OPEN,
    CMD_MENU_UI_SOUND_CLOSE,
    CMD_MENU_UI_SOUND_FOCUS,
    CMD_MENU_UI_SOUND_TAB,
    CMD_UNPAUSE_ON_MOVE,
    CMD_CLOSE_CHAT_ON_MOVE,
    CMD_CAMERA_DRIFT,
    CMD_CAMERA_DRIFT_AMOUNT,
    CMD_CAMERA_DRIFT_SMOOTHNESS,
    CMD_CAMERA_DRIFT_REVERSE,
    CMD_DYNAMIC_FOV,
    CMD_DYNAMIC_FOV_AMOUNT,
    CMD_DYNAMIC_FOV_SMOOTHNESS,
    CMD_CINEMATIC_CAMERA,
    CMD_CINEMATIC_CAMERA_SMOOTHNESS,
    CMD_SMOOTH_ZOOM,
    CMD_SMOOTH_ZOOM_SMOOTHNESS,
    CMD_ZOOM_INSTANT_REVERSE,
    CMD_KEEP_FAILED_VOTE_REASON,
    CMD_VOTE_QUEUE,
    CMD_DESKTOP_NOTIFY,
    CMD_DESKTOP_NOTIFY_MENTION,
    CMD_DESKTOP_NOTIFY_VOTE,
    CMD_DESKTOP_NOTIFY_ALERT,
    CMD_DESKTOP_NOTIFY_HOOKED,
    CMD_DESKTOP_NOTIFY_MOVED,
    CMD_DESKTOP_NOTIFY_FINISH,
    CMD_DESKTOP_NOTIFY_FRIEND_JOIN,
    CMD_DESKTOP_NOTIFY_FREEZE_ALONE,
    CMD_AUTO_REPLY_TABBED,
    CMD_AUTO_REPLY_TABBED_TEXT,
    CMD_AUTO_REPLY_MUTED,
    CMD_AUTO_REPLY_MUTED_TEXT,
    CMD_MENTION_BUBBLES,
    CMD_MENTION_BUBBLES_SIZE,
    CMD_MENTION_BUBBLES_X,
    CMD_MENTION_BUBBLES_Y,
    CMD_MENTION_BUBBLES_DURATION,
    CMD_SCOREBOARD_SHOW_MUTED,
    CMD_CHAT_LOG_MUTED,
    CMD_CHAT_FILTER,
    CMD_CHAT_FILTER_CHAR,
    CMD_CHAT_FILTER_WHOLE_WORDS,
    CMD_CHAT_FILTER_CONSOLE,
    CMD_CHAT_FILTER_SERVER,
    CMD_CHAT_FILTER_NAMES,
    CMD_BINDWHEEL_MODE,
    CMD_BINDWHEEL_RESET_MOUSE,
    CMD_BINDWHEEL_ANIM_MODE,
    CMD_BINDWHEEL_ANIM_MS,
    CMD_BINDWHEEL_HOVER_SCALE,
    CMD_BINDWHEEL_HOVER_ANIM_MS,
    CMD_BINDWHEEL_SMOOTH_HIGHLIGHT,
    CMD_BINDWHEEL_OUTER_RADIUS,
    CMD_BINDWHEEL_INNER_RADIUS,
    CMD_BINDWHEEL_SECTOR_GAP,
    CMD_BINDWHEEL_DIVIDERS,
    CMD_BINDWHEEL_SHOW_COMMAND,
    CMD_BINDWHEEL_FONT_SIZE,
    CMD_BINDWHEEL_BG_COLOR,
    CMD_BINDWHEEL_BG_ALPHA,
    CMD_BINDWHEEL_ACCENT_COLOR,
    CMD_BINDWHEEL_ACCENT_ALPHA,
    CMD_BINDWHEEL_BORDER_COLOR,
    CMD_BINDWHEEL_BORDER_ALPHA,
    CMD_BINDWHEEL_COLOR_PRESET,
    CMD_BINDWHEEL_COLOR_FX,
    CMD_BINDWHEEL_COLOR_FX_SPEED,
    CMD_BLOCK_PAUSE_IN_AIR,
    CMD_BLOCK_PAUSE_ALLOW_WALL_HOOK,
    CMD_BLOCK_PAUSE_ALLOW_SOLID_BELOW,
    CMD_BLOCK_PAUSE_NOTIFY,
    CMD_BLOCK_CHAT_IN_AIR,
    CMD_BLOCK_CHAT_ALLOW_WALL_HOOK,
    CMD_BLOCK_CHAT_ALLOW_SOLID_BELOW,
    CMD_BLOCK_CHAT_NOTIFY,
    CMD_FROZEN_HAMMER_ICON,
    CMD_FROZEN_HAMMER_SCOPE,
    CMD_FROZEN_HAMMER_SIZE,
    CMD_FROZEN_HAMMER_ALPHA,
    CMD_FROZEN_KEEP_SKIN,
    CMD_FROZEN_SHOW_WEAPON,
    CMD_FROZEN_SKIN_FILTER,
    CMD_FROZEN_SKIN_INTENSITY,
    CMD_FROZEN_SKIN_COLOR,
    CMD_FROZEN_SKIN_FEET,
    CMD_HOOK_WHEEL,
    CMD_HOOK_WHEEL_OTHERS,
    CMD_HOOK_WHEEL_SMOOTH,
    CMD_HOOK_WHEEL_SMOOTHNESS,
    CMD_HOOK_WHEEL_EFFECTS,
    CMD_HOOK_WHEEL_ENDLESS_STYLE,
    CMD_HOOK_WHEEL_SIZE,
    CMD_HOOK_WHEEL_COLOR,
    CMD_HOOK_WHEEL_WARNING_COLOR,
    CMD_HOOK_WHEEL_URGENT_COLOR,
    CMD_FREEZE_TIMER,
    CMD_FREEZE_TIMER_SIZE,
    CMD_FREEZE_TIMER_COLORIZE,
    CMD_FREEZE_TIMER_GREEN_TILES,
    CMD_FREEZE_TIMER_ORANGE_TILES,
    CMD_FREEZE_TIMER_SAFE_SURFACE,
    CMD_FREEZE_TIMER_SAFE_COLOR,
    CMD_FREEZE_TIMER_WARN_COLOR,
    CMD_FREEZE_TIMER_DANGER_COLOR,
    CMD_SMOOTH_SPEC_TRANSITION,
    CMD_SMOOTH_SPEC_TRANSITION_SMOOTHNESS,
    CMD_SMOOTH_DEATH_TRANSITION,
    CMD_SMOOTH_DEATH_TRANSITION_SMOOTHNESS,
    CMD_SMOOTH_DUMMY_TRANSITION,
    CMD_SMOOTH_DUMMY_TRANSITION_SMOOTHNESS,
    CMD_CHAT_DRAFT_RESET_SECS,
    CMD_CHAT_DRAFT_SAVED_NOTIFY,
    CMD_CHAT_DRAFT_RESET_NOTIFY,
    CMD_MENTION_BUBBLES_HIDE_IN_FLOATING_CHAT,
    CMD_BLOCK_PAUSE_ALLOW_FROZEN,
    CMD_BLOCK_CHAT_ALLOW_FROZEN,
    CMD_BLOCK_PAUSE_DISALLOW_ON_PLAYERS,
    CMD_BLOCK_CHAT_DISALLOW_ON_PLAYERS,
    CMD_UNPAUSE_ON_MOVE_ONLY_FROZEN,
    CMD_CLOSE_CHAT_ON_MOVE_ONLY_FROZEN,
    CMD_CLOSE_MENU_ON_MOVE,
    CMD_CLOSE_MENU_ON_MOVE_ONLY_FROZEN,
    CMD_PROFILE_SKIN,
    CMD_PROFILE_COLORS,
    CMD_PROFILE_EMOTE,
    CMD_PROFILE_NAME,
    CMD_PROFILE_CLAN,
    CMD_PROFILE_FLAG,
    CMD_PROFILE_OVERWRITE_CLAN_EMPTY,
    CMD_PET_SHOW,
    CMD_PET_SKIN,
    CMD_PET_SIZE,
    CMD_PET_ALPHA,
    CMD_FREEZE_KILL,
    CMD_FREEZE_KILL_ON_GROUND,
    CMD_NAMEPLATE_FINISH_FLAG,
    CMD_NAMEPLATE_SPEC_DIM,
    CMD_IDENTITY_HIDE,
    CMD_IDENTITY_HIDE_DUMMY,
    CMD_IDENTITY_HIDE_NAME,
    CMD_IDENTITY_HIDE_ALIAS,
    CMD_IDENTITY_HIDE_SKIN,
    CMD_IDENTITY_HIDE_MESSAGES,
    CMD_IDENTITY_HIDE_EXTRAS,
    CMD_AUTO_VOTE_FAR,
    CMD_AUTO_VOTE_FAR_TIME,
    CMD_AUTO_VOTE_FAR_TAG,
    CMD_AUTO_VOTE_FAR_TEXT,
    CMD_NAMEPLATE_GRADIENT,
    CMD_NAMEPLATE_GRADIENT_CLAN,
    CMD_NAMEPLATE_GRADIENT_MODE,
    CMD_NAMEPLATE_GRADIENT_TARGET,
    CMD_NAMEPLATE_GRADIENT_ANIMATE_SPEED,
    CMD_NAMEPLATE_GRADIENT_COLOR_COUNT,
    CMD_NAMEPLATE_GRADIENT_COLOR1,
    CMD_NAMEPLATE_GRADIENT_COLOR2,
    CMD_NAMEPLATE_GRADIENT_COLOR3,
    CMD_NAMEPLATE_GRADIENT_COLOR4,
    CMD_PARTICLES_3D,
    CMD_PARTICLES_3D_ONLY_ENTITIES,
    CMD_PARTICLES_3D_IN_MENU,
    CMD_PARTICLES_3D_TYPE,
    CMD_PARTICLES_3D_DENSITY,
    CMD_PARTICLES_3D_SIZE_MAX,
    CMD_PARTICLES_3D_SPEED,
    CMD_PARTICLES_3D_DEPTH,
    CMD_PARTICLES_3D_ALPHA,
    CMD_PARTICLES_3D_PUSH_RADIUS,
    CMD_PARTICLES_3D_PUSH_STRENGTH,
    CMD_PARTICLES_3D_COLLIDE,
    CMD_PARTICLES_3D_VIEW_MARGIN,
    CMD_PARTICLES_3D_COLOR_MODE,
    CMD_PARTICLES_3D_COLOR,
    CMD_PARTICLES_3D_GLOW,
    CMD_PARTICLES_3D_TARGET,
    CMD_PARTICLES_3D_CURSOR_PHYSICS,
    CMD_LASER_GLOW,
    CMD_LASER_GLOW_POWER,
    CMD_LASER_GLOW_MODE,
    CMD_LASER_GLOW_COLOR,
    CMD_SHOTGUN_GLOW,
    CMD_SHOTGUN_GLOW_POWER,
    CMD_SHOTGUN_GLOW_MODE,
    CMD_SHOTGUN_GLOW_COLOR,
    CMD_MOTION_BLUR,
    CMD_MOTION_BLUR_STRENGTH,
    CMD_COLOR_CORRECTION,
    CMD_COLOR_PRESET,
    CMD_COLOR_PRESET_STRENGTH,
    CMD_COLOR_BRIGHTNESS,
    CMD_COLOR_CONTRAST,
    CMD_COLOR_SATURATION,
    CMD_COLOR_VIBRANCE,
    CMD_COLOR_TEMPERATURE,
    CMD_COLOR_TINT,
    CMD_COLOR_GAMMA,
    CMD_COLOR_ADAPTIVE,
    CMD_COLOR_ADAPTIVE_STRENGTH,
    CMD_CVD_ENABLED,
    CMD_CVD_PROTANOMALY,
    CMD_CVD_PROTANOMALY_SEV,
    CMD_CVD_DEUTERANOMALY,
    CMD_CVD_DEUTERANOMALY_SEV,
    CMD_CVD_TRITANOMALY,
    CMD_CVD_TRITANOMALY_SEV,
    CMD_CVD_PROTANOPIA,
    CMD_CVD_PROTANOPIA_SEV,
    CMD_CVD_DEUTERANOPIA,
    CMD_CVD_DEUTERANOPIA_SEV,
    CMD_CVD_TRITANOPIA,
    CMD_CVD_TRITANOPIA_SEV,
    CMD_CVD_ROD_MONO,
    CMD_CVD_ROD_MONO_SEV,
    CMD_CVD_BCM,
    CMD_CVD_BCM_SEV,
    CMD_CVD_VERRIEST1,
    CMD_CVD_VERRIEST1_SEV,
    CMD_CVD_VERRIEST2,
    CMD_CVD_VERRIEST2_SEV,
    CMD_CVD_VERRIEST3,
    CMD_CVD_VERRIEST3_SEV,
    CMD_PISTOL_RECOIL,
    CMD_PISTOL_RECOIL_STRENGTH,
    CMD_PISTOL_SMOKE,
    CMD_PISTOL_CASINGS,
    CMD_TEE_ELASTIC,
    CMD_TEE_ELASTIC_STRENGTH,
    CMD_JUMP_SHOCKWAVE,
    CMD_JUMP_SHOCKWAVE_OTHERS,
    CMD_JUMP_SHOCKWAVE_RADIUS,
    CMD_JUMP_SHOCKWAVE_STRENGTH,
    CMD_HOOK_GLOW,
    CMD_HOOK_GLOW_TARGET,
    CMD_HOOK_GLOW_COLOR_MODE,
    CMD_HOOK_GLOW_COLOR,
    CMD_HOOK_GLOW_RAINBOW_SPEED,
    CMD_HOOK_GLOW_THICKNESS,
    CMD_HOOK_GLOW_INTENSITY,
    CMD_SCREEN_STRETCH,
    CMD_SCREEN_STRETCH_RATIO,
    CMD_SCREEN_STRETCH_WORLD,
    CMD_SCREEN_STRETCH_HUD,
    CMD_SCREEN_STRETCH_MENUS,
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gores_commands_have_expected_domains() {
        for i in [
            ("re_gores_mode", CommandValueKind::Bool, "?i[0|1]", "0 / 1"),
            (
                "re_gores_return_delay_ms",
                CommandValueKind::Int {
                    min: 0,
                    max: 500,
                    unit: "ms",
                },
                "?i[value]",
                "0..500 ms",
            ),
            (
                "re_gores_buffer",
                CommandValueKind::Bool,
                "?i[0|1]",
                "0 / 1",
            ),
            (
                "re_gores_hud_hammer",
                CommandValueKind::Bool,
                "?i[0|1]",
                "0 / 1",
            ),
            (
                "re_gores_notify_hammer",
                CommandValueKind::Bool,
                "?i[0|1]",
                "0 / 1",
            ),
            (
                "re_gores_notify_hammer_ms",
                CommandValueKind::Int {
                    min: 50,
                    max: 2000,
                    unit: "ms",
                },
                "?i[value]",
                "50..2000 ms",
            ),
        ] {
            let (name, kind, params, domain) = i;
            let command = EXTENTED_COMMANDS
                .iter()
                .find(|command| command.name == name)
                .expect("registered gores setting");
            assert_eq!(command.legacy_name, name);
            assert_eq!(command.kind, kind);
            assert_eq!(command.console_params(), params);
            assert_eq!(format_console_domain(command.kind), domain);
            let tooltip = format_command_tooltip(command.into(), str::to_owned);
            assert!(tooltip.contains(name));
            assert!(tooltip.contains(domain));
        }
    }

    #[test]
    fn all_extended_commands_enforce_re_prefix_and_unique_names() {
        let mut seen = std::collections::HashSet::new();
        for cmd in EXTENTED_COMMANDS {
            assert!(
                cmd.name.starts_with("re_"),
                "command '{}' must start with re_",
                cmd.name
            );
            assert!(seen.insert(cmd.name), "duplicate command '{}'", cmd.name);
        }
    }

    #[test]
    fn tooltip_formats_all_widget_kinds() {
        let loc = |s: &str| s.to_owned();
        let bool_tip = format_command_tooltip((&CMD_FAST_INPUT).into(), loc);
        assert!(bool_tip.contains("re_fast_input"));
        assert!(bool_tip.contains("0 / 1"));

        let range_tip = format_command_tooltip((&CMD_FAST_INPUT_AMOUNT).into(), loc);
        assert!(range_tip.contains("1..100 ms"));

        let choice_tip = format_command_tooltip((&CMD_HAMMER_MODE).into(), loc);
        assert!(choice_tip.contains("0: Normal"));
        assert!(choice_tip.contains("2: Rotate with cursor like gun"));

        let text_tip = format_command_tooltip((&CMD_CUSTOM_FONT).into(), loc);
        assert!(text_tip.contains("<text>"));
    }
}
