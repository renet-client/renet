//! Enhanced chat state: prefix cleanup, accent stripe colors, animations, and bubble hitboxes.

use std::f32::consts::PI;

use renet_engine::renet_console::ColorHSLA;
use renet_graphics::ColorRgba;

pub const ENHANCED_CHAT_SERVER_MSG: i32 = -1;
pub const ENHANCED_CHAT_CLIENT_MSG: i32 = -2;
pub const ENHANCED_CHAT_MAX_LINES: usize = 64;

const OPEN_ANIM_RATE: f32 = 18.0;
const SHOW_ANIM_RATE: f32 = 14.0;
const LINE_MOVE_RATE: f32 = 22.0;
const LINE_ENTER_DURATION: f32 = 0.18;
const TYPING_ENTER_DURATION: f32 = 0.15;
const TYPING_ERASE_DURATION: f32 = 0.22;
const CARET_MOVE_RATE: f32 = 28.0;

fn ease_out_cubic(t: f32) -> f32 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

fn unpack_chat_hsla(packed: u32) -> ColorRgba {
    let c = ColorHSLA::from_packed(packed, false).to_rgba();
    ColorRgba::new(c.x, c.y, c.z, c.a)
}

/// Removes `"*** "` from server messages and/or `"— "` from client/echo messages when enabled.
pub fn strip_chat_prefixes<'a>(
    client_id: i32,
    strip_server: bool,
    strip_echo_dash: bool,
    name: &'a str,
    text: &'a str,
) -> (&'a str, &'a str) {
    if client_id == ENHANCED_CHAT_SERVER_MSG && strip_server {
        return (
            name.strip_prefix("*** ").unwrap_or(name),
            text.strip_prefix("*** ").unwrap_or(text),
        );
    }
    if client_id == ENHANCED_CHAT_CLIENT_MSG && strip_echo_dash {
        return (
            name.strip_prefix("— ").unwrap_or(name),
            text.strip_prefix("— ").unwrap_or(text),
        );
    }
    (name, text)
}

/// Removes the `"*** "` server prefix when enabled for server messages.
pub fn strip_server_prefix<'a>(
    is_server: bool,
    enabled: bool,
    name: &'a str,
    text: &'a str,
) -> (&'a str, &'a str) {
    let cid = if is_server {
        ENHANCED_CHAT_SERVER_MSG
    } else {
        0
    };
    strip_chat_prefixes(cid, enabled, false, name, text)
}

/// Message color inputs matching vanilla chat message type colors.
#[derive(Clone, Copy, Debug, Default)]
pub struct ChatAccentInput {
    pub client_id: i32,
    pub custom_color: Option<u32>,
    pub highlighted: bool,
    pub team: bool,
    pub cl_message_system_color: u32,
    pub cl_message_client_color: u32,
    pub cl_message_highlight_color: u32,
    pub cl_message_team_color: u32,
    pub cl_message_color: u32,
}

/// Resolves the stripe color matching the configured chat message text color.
pub fn chat_message_accent_color(input: &ChatAccentInput) -> ColorRgba {
    let packed = if let Some(c) = input.custom_color {
        c
    } else if input.client_id == ENHANCED_CHAT_SERVER_MSG {
        input.cl_message_system_color
    } else if input.client_id == ENHANCED_CHAT_CLIENT_MSG {
        input.cl_message_client_color
    } else if input.highlighted {
        input.cl_message_highlight_color
    } else if input.team {
        input.cl_message_team_color
    } else {
        input.cl_message_color
    };
    unpack_chat_hsla(packed)
}

/// Returns the thin left accent bar width for a given horizontal bubble padding.
pub fn chat_accent_bar_width(pad_x: f32) -> f32 {
    (pad_x * 0.25).clamp(0.85, 1.35)
}

/// Single message stripe candidate before adjacent same-color grouping.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChatAccentStripeItem {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub color: ColorRgba,
    pub blend: f32,
}

/// Visual vertical stripe spanning one or more consecutive same-color bubbles.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChatAccentStripeGroup {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub color: ColorRgba,
    pub blend: f32,
}

fn stripe_colors_match(a: ColorRgba, b: ColorRgba) -> bool {
    (a.r - b.r).abs() < 0.01 && (a.g - b.g).abs() < 0.01 && (a.b - b.b).abs() < 0.01
}

/// Merges vertically adjacent same-color chat stripes and trims outer ends slightly so
/// rounded top/bottom bubble corners remain visible above and below each colored stripe.
pub fn group_accent_stripes(
    items: &[ChatAccentStripeItem],
    max_gap: f32,
    rounding: f32,
) -> Vec<ChatAccentStripeGroup> {
    if items.is_empty() {
        return Vec::new();
    }
    let mut sorted = items.to_vec();
    sorted.sort_by(|a, b| a.y.total_cmp(&b.y));

    let trim = |g: &mut ChatAccentStripeGroup| {
        let inset = if rounding > 0.05 {
            (rounding * 0.62).min(g.h * 0.22)
        } else {
            0.0
        };
        g.y += inset;
        g.h = (g.h - inset * 2.0).max(1.0);
    };

    let mut groups = Vec::with_capacity(sorted.len());
    let mut cur = ChatAccentStripeGroup {
        x: sorted[0].x,
        y: sorted[0].y,
        w: sorted[0].w,
        h: sorted[0].h,
        color: sorted[0].color,
        blend: sorted[0].blend,
    };
    for item in &sorted[1..] {
        let gap = item.y - (cur.y + cur.h);
        let merge = stripe_colors_match(cur.color, item.color)
            && (cur.x - item.x).abs() < 0.5
            && (cur.w - item.w).abs() < 0.1
            && (cur.blend - item.blend).abs() < 0.05
            && (-0.5..=max_gap).contains(&gap);
        if merge {
            cur.h = (item.y + item.h - cur.y).max(cur.h);
        } else {
            trim(&mut cur);
            groups.push(cur);
            cur = ChatAccentStripeGroup {
                x: item.x,
                y: item.y,
                w: item.w,
                h: item.h,
                color: item.color,
                blend: item.blend,
            };
        }
    }
    trim(&mut cur);
    groups.push(cur);
    groups
}

/// Rendered screen-space hitbox and text metadata of a chat message bubble on the `300px` canvas.
#[derive(Clone, Debug)]
pub struct ChatBubbleRect {
    pub slot: usize,
    pub client_id: i32,
    pub sender_name: String,
    pub text: String,
    pub copy_line: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub text_x: f32,
    pub text_y: f32,
    pub line_width: f32,
    pub first_line_indent: f32,
}

/// Tracks LMB text selection across chat messages for `Ctrl + C`.
#[derive(Clone, Debug, Default)]
pub struct ChatTextSelectionState {
    pub active: bool,
    pub dragging: bool,
    pub press_pos: (f32, f32),
    pub release_pos: (f32, f32),
    pub selected_text: String,
}

impl ChatTextSelectionState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Orders two drag endpoints `(top, bottom)` in vertical, then horizontal reading order.
pub fn order_selection_points(a: (f32, f32), b: (f32, f32)) -> ((f32, f32), (f32, f32)) {
    if b.1 + 1.5 < a.1 || ((b.1 - a.1).abs() <= 1.5 && b.0 < a.0) {
        (b, a)
    } else {
        (a, b)
    }
}

/// Tracks multi-message selection toggled or dragged while holding `+re_chat_multi_select`.
#[derive(Clone, Debug, Default)]
pub struct ChatMultiSelectState {
    pub hold_key: Option<i32>,
    pub selected_slots: Vec<usize>,
    pub drag_target_state: Option<bool>,
}

impl ChatMultiSelectState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn is_holding(&self) -> bool {
        self.hold_key.is_some()
    }

    pub fn contains(&self, slot: usize) -> bool {
        self.selected_slots.contains(&slot)
    }

    pub fn set_slot(&mut self, slot: usize, selected: bool) {
        if selected {
            if !self.selected_slots.contains(&slot) {
                self.selected_slots.push(slot);
            }
        } else {
            self.selected_slots.retain(|&s| s != slot);
        }
    }

    pub fn clear_selection(&mut self) {
        self.selected_slots.clear();
        self.drag_target_state = None;
    }
}

/// Collects combined copy text (top-to-bottom order) and unique player client IDs for selected bubbles.
pub fn build_multi_select_payload(
    selected_slots: &[usize],
    bubbles: &[ChatBubbleRect],
) -> (String, Vec<i32>) {
    let mut matched: Vec<&ChatBubbleRect> = bubbles
        .iter()
        .filter(|b| selected_slots.contains(&b.slot))
        .collect();
    matched.sort_by(|a, b| a.y.total_cmp(&b.y));

    let mut combined = String::new();
    let mut cids = Vec::new();
    for (idx, b) in matched.iter().enumerate() {
        if idx > 0 {
            combined.push('\n');
        }
        let line = if b.copy_line.is_empty() {
            &b.text
        } else {
            &b.copy_line
        };
        combined.push_str(line);
        if b.client_id >= 0 && !cids.contains(&b.client_id) {
            cids.push(b.client_id);
        }
    }
    (combined, cids)
}

/// Finds the topmost chat bubble containing `(chat_x, chat_y)`.
pub fn find_hovered_bubble<'a>(
    bubbles: &'a [ChatBubbleRect],
    chat_x: f32,
    chat_y: f32,
) -> Option<&'a ChatBubbleRect> {
    bubbles.iter().rev().find(|b| {
        chat_x >= b.x && chat_x <= b.x + b.w && chat_y >= b.y && chat_y <= b.y + b.h
    })
}

#[derive(Clone, Debug, Default, PartialEq)]
struct ChatDraftSlot {
    text: String,
    saved_at_s: f64,
}

impl ChatDraftSlot {
    fn clear(&mut self) {
        self.text.clear();
        self.saved_at_s = 0.0;
    }

    fn set(&mut self, text: String, now_s: f64) {
        if text.is_empty() {
            self.clear();
        } else {
            self.text = text;
            self.saved_at_s = now_s;
        }
    }

    fn is_expired(&self, now_s: f64, reset_secs: i32) -> bool {
        reset_secs > 0
            && !self.text.is_empty()
            && (now_s - self.saved_at_s) >= reset_secs as f64
    }
}

/// Stores unsent chat input drafts per mode (`all`/`team`) and as a shared cross-mode draft.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChatDraftStore {
    all: ChatDraftSlot,
    team: ChatDraftSlot,
    shared: ChatDraftSlot,
}

impl ChatDraftStore {
    pub fn reset(&mut self) {
        self.all.clear();
        self.team.clear();
        self.shared.clear();
    }

    /// Saves unfinished input on chat close; mirrors into the shared slot so toggling sharing works immediately.
    pub fn save(&mut self, is_team: bool, _share_modes: bool, text: String, now_s: f64) {
        if is_team {
            self.team.set(text.clone(), now_s);
        } else {
            self.all.set(text.clone(), now_s);
        }
        self.shared.set(text, now_s);
    }

    /// Clears any drafts whose age reached `reset_secs` and returns a preview of the first non-empty expired text.
    pub fn prune_expired(&mut self, now_s: f64, reset_secs: i32) -> Option<String> {
        if reset_secs <= 0 {
            return None;
        }
        let mut expired_preview = None;
        for slot in [&mut self.shared, &mut self.all, &mut self.team] {
            if slot.is_expired(now_s, reset_secs) {
                if expired_preview.is_none() && !slot.text.trim().is_empty() {
                    expired_preview = Some(slot.text.clone());
                }
                slot.clear();
            }
        }
        expired_preview
    }

    /// Returns the draft to restore when opening all or team chat, discarding expired drafts first.
    pub fn load(&mut self, is_team: bool, share_modes: bool, now_s: f64, reset_secs: i32) -> &str {
        self.prune_expired(now_s, reset_secs);
        if share_modes {
            &self.shared.text
        } else if is_team {
            &self.team.text
        } else {
            &self.all.text
        }
    }

    /// Clears the draft after sending a message.
    pub fn clear(&mut self, is_team: bool, share_modes: bool) {
        if share_modes {
            self.reset();
            return;
        }
        if is_team {
            self.team.clear();
        } else {
            self.all.clear();
        }
        self.shared.clear();
    }
}

/// Parsed `/` chat command input state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChatSlashQuery<'a> {
    Prefix(&'a str),
    Args { name: &'a str },
}

/// Parses chat input text starting with `/` into prefix completion vs argument hint mode.
pub fn parse_chat_slash_query(input: &str) -> Option<ChatSlashQuery<'_>> {
    let rest = input.strip_prefix('/')?;
    if let Some(space) = rest.find(' ') {
        let name = &rest[..space];
        if name.is_empty() {
            return None;
        }
        return Some(ChatSlashQuery::Args { name });
    }
    Some(ChatSlashQuery::Prefix(rest))
}

/// Returns indices of matching commands ordered by ASCII case-insensitive prefix first, then substring.
pub fn filter_command_indices<'a>(
    prefix: &str,
    names: impl Iterator<Item = &'a str>,
) -> Vec<usize> {
    let q = prefix.to_ascii_lowercase();
    let mut prefix_matches = Vec::new();
    let mut sub_matches = Vec::new();
    for (idx, name) in names.enumerate() {
        if q.is_empty() {
            prefix_matches.push(idx);
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if lower.starts_with(&q) {
            prefix_matches.push(idx);
        } else if lower.contains(&q) {
            sub_matches.push(idx);
        }
    }
    prefix_matches.extend(sub_matches);
    prefix_matches
}

/// Maps a typed command token from the current or non-Latin keyboard layout to US QWERTY.
pub fn map_token_from_layout(token: &str, runtime_map: &[(char, char)]) -> String {
    let mut out = String::with_capacity(token.len());
    for ch in token.chars() {
        let low = ch.to_lowercase().next().unwrap_or(ch);
        if let Some(&(_, mapped)) = runtime_map.iter().find(|&&(k, _)| k == ch || k == low) {
            out.push(mapped);
        } else if let Some(fb) = unicode_layout_to_qwerty(low) {
            out.push(fb);
        } else if ch.is_ascii() {
            out.push(ch.to_ascii_lowercase());
        } else {
            out.push(low);
        }
    }
    out
}

/// Resolves a `/` prefix for completion/suggestions, falling back to layout conversion on match.
pub fn resolve_slash_prefix<'a>(
    query_prefix: &str,
    cmd_names: impl Iterator<Item = &'a str>,
    runtime_map: &[(char, char)],
    fix_layout: bool,
) -> String {
    if !fix_layout || query_prefix.is_empty() {
        return query_prefix.to_owned();
    }
    let names: Vec<&str> = cmd_names.collect();
    if !filter_command_indices(query_prefix, names.iter().copied()).is_empty() {
        return query_prefix.to_owned();
    }
    let mapped = map_token_from_layout(query_prefix, runtime_map);
    if !mapped.is_empty()
        && !filter_command_indices(&mapped, names.iter().copied()).is_empty()
    {
        mapped
    } else {
        query_prefix.to_owned()
    }
}

/// Converts a mistyped `/command ...` to its matching ASCII command while preserving arguments.
pub fn fix_slash_command_layout<'a>(
    input: &str,
    cmd_names: impl Iterator<Item = &'a str>,
    runtime_map: &[(char, char)],
) -> Option<String> {
    let rest = input.strip_prefix('/')?;
    let split_idx = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let raw_cmd = &rest[..split_idx];
    let suffix = &rest[split_idx..];
    if raw_cmd.is_empty() {
        return None;
    }
    let names: Vec<&str> = cmd_names.collect();
    if names.iter().any(|n| n.eq_ignore_ascii_case(raw_cmd)) {
        return None;
    }
    let converted = map_token_from_layout(raw_cmd, runtime_map);
    let canonical = names.iter().find(|n| n.eq_ignore_ascii_case(&converted))?;
    Some(format!("/{canonical}{suffix}"))
}

fn unicode_layout_to_qwerty(ch: char) -> Option<char> {
    // fallback for pasted text or when layout switched before pressing enter
    Some(match ch {
        // Russian / Ukrainian / Belarusian / Kazakh JCUKEN
        'й' => 'q', 'ц' => 'w', 'у' => 'e', 'к' => 'r', 'е' => 't', 'н' => 'y', 'г' => 'u',
        'ш' => 'i', 'щ' => 'o', 'з' => 'p', 'х' => '[', 'ъ' => ']', 'ф' => 'a', 'ы' => 's',
        'і' => 's', 'в' => 'd', 'а' => 'f', 'п' => 'g', 'р' => 'h', 'о' => 'j', 'л' => 'k',
        'д' => 'l', 'ж' => ';', 'э' => '\'', 'є' => '\'', 'я' => 'z', 'ч' => 'x', 'с' => 'c',
        'м' => 'v', 'и' => 'b', 'т' => 'n', 'ь' => 'm', 'б' => ',', 'ю' => '.', 'ё' => '`',
        'ї' => ']', 'ў' => '[', 'ґ' => '\\',
        // Greek
        'ς' => 'w', 'ε' => 'e', 'ρ' => 'r', 'τ' => 't', 'υ' => 'y', 'θ' => 'u', 'ι' => 'i',
        'ο' => 'o', 'π' => 'p', 'α' => 'a', 'σ' => 's', 'δ' => 'd', 'φ' => 'f', 'γ' => 'g',
        'η' => 'h', 'ξ' => 'j', 'κ' => 'k', 'λ' => 'l', 'ζ' => 'z', 'χ' => 'x', 'ψ' => 'c',
        'ω' => 'v', 'β' => 'b', 'ν' => 'n', 'μ' => 'm',
        // Hebrew
        'ק' => 'e', 'ר' => 'r', 'א' => 't', 'ט' => 'y', 'ו' => 'u', 'ן' => 'i', 'ם' => 'o',
        'פ' => 'p', 'ש' => 'a', 'ד' => 's', 'ג' => 'd', 'כ' => 'f', 'ע' => 'g', 'י' => 'h',
        'ח' => 'j', 'ל' => 'k', 'ך' => 'l', 'ז' => 'z', 'ס' => 'x', 'ב' => 'c', 'ה' => 'v',
        'נ' => 'b', 'מ' => 'n', 'צ' => 'm',
        // Arabic
        'ض' => 'q', 'ص' => 'w', 'ث' => 'e', 'ق' => 'r', 'ف' => 't', 'غ' => 'y', 'ع' => 'u',
        'ه' => 'i', 'خ' => 'o', 'ح' => 'p', 'ش' => 'a', 'س' => 's', 'ي' => 'd', 'ب' => 'f',
        'ل' => 'g', 'ا' => 'h', 'ت' => 'j', 'ن' => 'k', 'م' => 'l', 'ئ' => 'z', 'ء' => 'x',
        'ؤ' => 'c', 'ر' => 'v', 'ى' => 'n', 'ة' => 'm',
        _ => return None,
    })
}

/// Formats the `/command` insertion string (appending space when command accepts arguments).
pub fn format_chat_command_insertion(name: &str, has_params: bool) -> String {
    if has_params {
        format!("/{name} ")
    } else {
        format!("/{name}")
    }
}

/// Tracks selection, scroll window, and keyboard vs mouse focus for `/` command suggestions.
#[derive(Clone, Debug, Default)]
pub struct ChatCommandSuggestState {
    pub selected: usize,
    pub scroll: usize,
    pub keyboard_chosen: bool,
    pub visible: bool,
    last_query: String,
    last_hover: Option<usize>,
}

impl ChatCommandSuggestState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn sync(&mut self, query: &str, count: usize, max_visible: usize) {
        if query != self.last_query {
            self.last_query.clear();
            self.last_query.push_str(query);
            self.selected = 0;
            self.scroll = 0;
            self.keyboard_chosen = false;
            self.last_hover = None;
        }
        if count == 0 {
            self.selected = 0;
            self.scroll = 0;
            self.keyboard_chosen = false;
            self.visible = false;
            return;
        }
        self.visible = true;
        if self.selected >= count {
            self.selected = count - 1;
        }
        self.clamp_scroll(count, max_visible);
    }

    pub fn step(&mut self, delta: i32, count: usize, max_visible: usize) {
        if count == 0 {
            return;
        }
        let next = (self.selected as isize + delta as isize).rem_euclid(count as isize) as usize;
        self.selected = next;
        self.keyboard_chosen = true;
        self.clamp_scroll(count, max_visible);
    }

    pub fn scroll_by(&mut self, delta: i32, count: usize, max_visible: usize) {
        let max_scroll = count.saturating_sub(max_visible);
        let next = (self.scroll as isize + delta as isize).clamp(0, max_scroll as isize) as usize;
        self.scroll = next;
    }

    pub fn update_hover(&mut self, hovered: Option<usize>) {
        if hovered != self.last_hover {
            self.last_hover = hovered;
            if let Some(idx) = hovered {
                self.selected = idx;
            }
        }
    }

    fn clamp_scroll(&mut self, count: usize, max_visible: usize) {
        let vis = max_visible.max(1);
        if self.selected < self.scroll {
            self.scroll = self.selected;
        } else if self.selected >= self.scroll + vis {
            self.scroll = self.selected + 1 - vis;
        }
        let max_scroll = count.saturating_sub(vis);
        if self.scroll > max_scroll {
            self.scroll = max_scroll;
        }
    }
}

/// Tracks open/close fade, history expansion, and smooth per-line transitions in chat.
#[derive(Clone, Debug)]
pub struct ChatAnimState {
    pub open_anim: f32,
    pub last_open_mode: i32,
    pub show_expand_anim: f32,
    line_y: [f32; ENHANCED_CHAT_MAX_LINES],
    line_has_y: [bool; ENHANCED_CHAT_MAX_LINES],
    line_enter: [f32; ENHANCED_CHAT_MAX_LINES],
    line_time: [i64; ENHANCED_CHAT_MAX_LINES],
}

impl Default for ChatAnimState {
    fn default() -> Self {
        Self {
            open_anim: 0.0,
            last_open_mode: 0,
            show_expand_anim: 0.0,
            line_y: [0.0; ENHANCED_CHAT_MAX_LINES],
            line_has_y: [false; ENHANCED_CHAT_MAX_LINES],
            line_enter: [1.0; ENHANCED_CHAT_MAX_LINES],
            line_time: [0; ENHANCED_CHAT_MAX_LINES],
        }
    }
}

impl ChatAnimState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Updates open/close and expand/collapse animations, returning
    /// `(should_render_input, open_eased, expand_eased)`.
    pub fn update_open(
        &mut self,
        is_open: bool,
        cur_mode: i32,
        show_large_area: bool,
        anim_open: bool,
        dt: f32,
    ) -> (bool, f32, f32) {
        let dt = dt.clamp(0.0, 0.05);
        if is_open && cur_mode != 0 {
            self.last_open_mode = cur_mode;
        }
        let target_open = if is_open { 1.0 } else { 0.0 };
        let target_expand = if show_large_area { 1.0 } else { 0.0 };
        if !anim_open {
            self.open_anim = target_open;
            self.show_expand_anim = target_expand;
            if !is_open {
                self.last_open_mode = 0;
            }
            return (is_open, target_open, target_expand);
        }
        let k_open = 1.0 - (-OPEN_ANIM_RATE * dt).exp();
        let k_show = 1.0 - (-SHOW_ANIM_RATE * dt).exp();
        self.open_anim += (target_open - self.open_anim) * k_open;
        self.show_expand_anim += (target_expand - self.show_expand_anim) * k_show;
        if !is_open && self.open_anim < 0.01 {
            self.open_anim = 0.0;
            self.last_open_mode = 0;
        }
        if is_open && self.open_anim > 0.995 {
            self.open_anim = 1.0;
        }
        let render_input = is_open || self.open_anim > 0.01;
        (
            render_input,
            ease_out_cubic(self.open_anim),
            ease_out_cubic(self.show_expand_anim),
        )
    }

    /// Updates vertical sliding and entrance fade for chat line slot `slot`.
    /// Returns `(draw_y, enter_alpha, x_slide_offset)`.
    pub fn update_line(
        &mut self,
        slot: usize,
        msg_time: i64,
        target_y: f32,
        anim_messages: bool,
        dt: f32,
    ) -> (f32, f32, f32) {
        let s = slot % ENHANCED_CHAT_MAX_LINES;
        if self.line_time[s] != msg_time {
            self.line_time[s] = msg_time;
            self.line_has_y[s] = false;
            self.line_enter[s] = if anim_messages { 0.0 } else { 1.0 };
        }
        if !anim_messages {
            self.line_y[s] = target_y;
            self.line_has_y[s] = true;
            self.line_enter[s] = 1.0;
            return (target_y, 1.0, 0.0);
        }

        let dt = dt.clamp(0.0, 0.05);
        if !self.line_has_y[s] {
            self.line_y[s] = target_y + 6.0;
            self.line_has_y[s] = true;
        } else {
            let k = 1.0 - (-LINE_MOVE_RATE * dt).exp();
            self.line_y[s] += (target_y - self.line_y[s]) * k;
        }
        self.line_enter[s] = (self.line_enter[s] + dt / LINE_ENTER_DURATION).min(1.0);
        let ease = ease_out_cubic(self.line_enter[s]);
        (self.line_y[s], ease, (1.0 - ease) * -8.0)
    }
}

/// Fading ghost glyph spawned when a character is deleted from the chat input line.
#[derive(Clone, Copy, Debug)]
pub struct DyingGlyph {
    pub ch: char,
    pub x: f32,
    pub y: f32,
    pub font_size: f32,
    pub progress: f32,
}

/// Tracks per-character insert/erase animations and smooth caret interpolation.
#[derive(Clone, Debug, Default)]
pub struct ChatInputAnimState {
    prev_chars: Vec<char>,
    prev_positions: Vec<(f32, f32)>,
    char_progress: Vec<f32>,
    dying: Vec<DyingGlyph>,
    caret_x: f32,
    caret_y: f32,
    caret_init: bool,
    blink_time: f32,
}

impl ChatInputAnimState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Synchronizes tracked glyphs against the current text and measured per-char positions.
    pub fn sync_text(
        &mut self,
        text: &str,
        positions: &[(f32, f32)],
        font_size: f32,
        animate_typing: bool,
    ) {
        let cur: Vec<char> = text.chars().collect();
        if !animate_typing {
            self.prev_chars = cur;
            self.prev_positions = positions.to_vec();
            self.char_progress.fill(1.0);
            self.char_progress.resize(self.prev_chars.len(), 1.0);
            self.dying.clear();
            return;
        }

        if cur == self.prev_chars {
            self.prev_positions = positions.to_vec();
            return;
        }

        let (prefix, suffix) = common_prefix_suffix(&self.prev_chars, &cur);
        let mut next_progress = Vec::with_capacity(cur.len());
        for i in 0..cur.len() {
            if i < prefix {
                next_progress.push(*self.char_progress.get(i).unwrap_or(&1.0));
            } else if i >= cur.len() - suffix {
                let tail = cur.len() - 1 - i;
                let prev_i = self.prev_chars.len() - 1 - tail;
                next_progress.push(*self.char_progress.get(prev_i).unwrap_or(&1.0));
            } else {
                next_progress.push(0.0);
            }
        }

        let del_end = self.prev_chars.len() - suffix;
        for i in prefix..del_end {
            if let Some(&(gx, gy)) = self.prev_positions.get(i) {
                self.dying.push(DyingGlyph {
                    ch: self.prev_chars[i],
                    x: gx,
                    y: gy,
                    font_size,
                    progress: 0.0,
                });
            }
        }
        if self.dying.len() > 64 {
            let extra = self.dying.len() - 64;
            self.dying.drain(0..extra);
        }

        self.prev_chars = cur;
        self.prev_positions = positions.to_vec();
        self.char_progress = next_progress;
    }

    /// Advances character pop-in, dying glyph fade-out, and caret smoothing.
    pub fn tick(
        &mut self,
        dt: f32,
        target_caret: (f32, f32),
        animate_typing: bool,
        animate_cursor: bool,
        input_changed: bool,
    ) {
        let dt = dt.clamp(0.0, 0.05);
        if animate_typing {
            for p in &mut self.char_progress {
                *p = (*p + dt / TYPING_ENTER_DURATION).min(1.0);
            }
            for g in &mut self.dying {
                g.progress += dt / TYPING_ERASE_DURATION;
            }
            self.dying.retain(|g| g.progress < 1.0);
        } else {
            self.char_progress.fill(1.0);
            self.dying.clear();
        }

        if input_changed {
            self.blink_time = 0.0;
        } else {
            self.blink_time = (self.blink_time + dt) % 1.0;
        }

        if !animate_cursor || !self.caret_init {
            self.caret_x = target_caret.0;
            self.caret_y = target_caret.1;
            self.caret_init = true;
        } else {
            let k = 1.0 - (-CARET_MOVE_RATE * dt).exp();
            self.caret_x += (target_caret.0 - self.caret_x) * k;
            self.caret_y += (target_caret.1 - self.caret_y) * k;
        }
    }

    pub fn clear_caret(&mut self) {
        self.caret_init = false;
    }

    /// Returns `(y_offset, font_scale, alpha)` for character `idx`.
    pub fn char_transform(&self, idx: usize) -> (f32, f32, f32) {
        let p = *self.char_progress.get(idx).unwrap_or(&1.0);
        let ease = ease_out_cubic(p);
        ((1.0 - ease) * 2.5, 0.80 + 0.20 * ease, ease)
    }

    pub fn dying_glyphs(&self) -> &[DyingGlyph] {
        &self.dying
    }

    pub fn caret_pos(&self) -> (f32, f32) {
        (self.caret_x, self.caret_y)
    }

    pub fn caret_alpha(&self) -> f32 {
        0.35 + 0.65 * (0.5 + 0.5 * (self.blink_time * 2.0 * PI).cos())
    }
}

fn common_prefix_suffix(a: &[char], b: &[char]) -> (usize, usize) {
    let min_len = a.len().min(b.len());
    let mut prefix = 0;
    while prefix < min_len && a[prefix] == b[prefix] {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix + prefix < min_len && a[a.len() - 1 - suffix] == b[b.len() - 1 - suffix] {
        suffix += 1;
    }
    (prefix, suffix)
}

/// Returns true when the chat input starts with `/c` or `/w` (whisper/converse command).
pub fn chat_input_is_whisper_cmd(text: &str) -> bool {
    let trimmed = text.trim_start();
    let bytes = trimmed.as_bytes();
    if bytes.len() < 2 || bytes[0] != b'/' {
        return false;
    }
    let cmd = bytes[1].to_ascii_lowercase();
    if cmd != b'c' && cmd != b'w' {
        return false;
    }
    trimmed[2..]
        .chars()
        .next()
        .is_none_or(char::is_whitespace)
}

/// Returns whether the outgoing `PLAYERFLAG_CHATTING` flag should be suppressed.
pub fn should_hide_chat_status(
    hide_enabled: bool,
    commands_only: bool,
    input_text: &str,
) -> bool {
    hide_enabled && (!commands_only || chat_input_is_whisper_cmd(input_text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_server_prefix_handles_server_and_player_messages() {
        assert_eq!(
            strip_server_prefix(true, true, "*** ", "*** Player joined"),
            ("", "Player joined")
        );
        assert_eq!(
            strip_server_prefix(true, false, "*** ", "*** Player joined"),
            ("*** ", "*** Player joined")
        );
        assert_eq!(
            strip_server_prefix(false, true, "*** ", "*** keep me"),
            ("*** ", "*** keep me")
        );
        assert_eq!(
            strip_chat_prefixes(ENHANCED_CHAT_CLIENT_MSG, false, true, "— ", "— hi"),
            ("", "hi")
        );
    }

    #[test]
    fn whisper_command_detection_and_hide_chat_status_work() {
        assert!(!chat_input_is_whisper_cmd(""));
        assert!(!chat_input_is_whisper_cmd("hello /c"));
        assert!(!chat_input_is_whisper_cmd("/clear"));
        assert!(!chat_input_is_whisper_cmd("/who"));
        assert!(chat_input_is_whisper_cmd("/c"));
        assert!(chat_input_is_whisper_cmd("/c "));
        assert!(chat_input_is_whisper_cmd("/c player hi"));
        assert!(chat_input_is_whisper_cmd("  /w "));
        assert!(chat_input_is_whisper_cmd("/W player msg"));

        assert!(!should_hide_chat_status(false, false, "/w nick"));
        assert!(should_hide_chat_status(true, false, "hello"));
        assert!(!should_hide_chat_status(true, true, "hello"));
        assert!(!should_hide_chat_status(true, true, ""));
        assert!(should_hide_chat_status(true, true, "/c hello"));
        assert!(should_hide_chat_status(true, true, "/w"));
    }

    #[test]
    fn chat_accent_color_follows_message_priority() {
        let base = ChatAccentInput {
            client_id: 2,
            custom_color: None,
            highlighted: false,
            team: false,
            cl_message_system_color: 0x002B_FF80,
            cl_message_client_color: 0x005E_FF80,
            cl_message_highlight_color: 0x00FF_FF80,
            cl_message_team_color: 0x0085_FF80,
            cl_message_color: 0x0010_FF80,
        };
        let regular = chat_message_accent_color(&base);
        let team = chat_message_accent_color(&ChatAccentInput { team: true, ..base });
        let highlight = chat_message_accent_color(&ChatAccentInput {
            highlighted: true,
            team: true,
            ..base
        });
        assert_ne!(regular, team);
        assert_ne!(team, highlight);
    }

    #[test]
    fn input_anim_diffs_insertions_and_erases_without_resetting_existing() {
        let mut anim = ChatInputAnimState::default();
        let pos3 = vec![(0.0, 0.0), (5.0, 0.0), (10.0, 0.0)];
        anim.sync_text("abc", &pos3, 10.0, true);
        for _ in 0..4 {
            anim.tick(0.05, (15.0, 0.0), true, true, true);
        }
        assert!((anim.char_transform(0).2 - 1.0).abs() < 1e-4);

        let pos4 = vec![(0.0, 0.0), (5.0, 0.0), (10.0, 0.0), (15.0, 0.0)];
        anim.sync_text("abXc", &pos4, 10.0, true);
        assert!((anim.char_transform(0).2 - 1.0).abs() < 1e-4);
        assert!((anim.char_transform(1).2 - 1.0).abs() < 1e-4);
        assert!(anim.char_transform(2).2 < 0.01);
        assert!((anim.char_transform(3).2 - 1.0).abs() < 1e-4);

        anim.sync_text("abc", &pos3, 10.0, true);
        assert_eq!(anim.dying_glyphs().len(), 1);
        assert_eq!(anim.dying_glyphs()[0].ch, 'X');
    }

    #[test]
    fn open_and_bubble_hit_testing_work() {
        let mut st = ChatAnimState::default();
        let (render, open_f, _) = st.update_open(true, 1, true, true, 0.05);
        assert!(render && open_f > 0.0 && open_f <= 1.0);

        let bubbles = [ChatBubbleRect {
            slot: 0,
            client_id: 4,
            sender_name: "Alice".to_owned(),
            text: "hi".to_owned(),
            copy_line: "Alice: hi".to_owned(),
            x: 5.0,
            y: 120.0,
            w: 80.0,
            h: 14.0,
            text_x: 8.0,
            text_y: 121.0,
            line_width: 150.0,
            first_line_indent: 0.0,
        }];
        assert_eq!(
            find_hovered_bubble(&bubbles, 20.0, 125.0).map(|b| b.client_id),
            Some(4)
        );
        assert!(find_hovered_bubble(&bubbles, 2.0, 125.0).is_none());

        let (combined, cids) = build_multi_select_payload(&[0], &bubbles);
        assert_eq!(combined, "Alice: hi");
        assert_eq!(cids, vec![4]);
    }

    #[test]
    fn command_suggestions_filter_and_navigate_cleanly() {
        assert_eq!(parse_chat_slash_query("/"), Some(ChatSlashQuery::Prefix("")));
        assert_eq!(
            parse_chat_slash_query("/sp"),
            Some(ChatSlashQuery::Prefix("sp"))
        );
        assert_eq!(
            parse_chat_slash_query("/swap alice"),
            Some(ChatSlashQuery::Args { name: "swap" })
        );
        assert_eq!(parse_chat_slash_query("hello"), None);

        let names = ["help", "pause", "spec", "swap", "team"];
        assert_eq!(filter_command_indices("s", names.iter().copied()), vec![2, 3, 1]);
        assert_eq!(filter_command_indices("", names.iter().copied()).len(), 5);
        assert_eq!(format_chat_command_insertion("spec", true), "/spec ");
        assert_eq!(format_chat_command_insertion("pause", false), "/pause");

        let mut st = ChatCommandSuggestState::default();
        st.sync("s", 10, 4);
        st.step(-1, 10, 4);
        assert_eq!(st.selected, 9);
        assert_eq!(st.scroll, 6);
        assert!(st.keyboard_chosen);
        st.sync("sp", 3, 4);
        assert_eq!(st.selected, 0);
        assert_eq!(st.scroll, 0);
        assert!(!st.keyboard_chosen);
    }

    #[test]
    fn accent_stripe_groups_merge_same_color_neighbors_only() {
        let purple = ColorRgba::new(0.65, 0.55, 1.0, 1.0);
        let yellow = ColorRgba::new(1.0, 1.0, 0.45, 1.0);
        let w = chat_accent_bar_width(5.0);
        assert!((w - 1.25).abs() < 0.01);

        let items = [
            ChatAccentStripeItem { x: 5.0, y: 123.0, w, h: 10.0, color: yellow, blend: 1.0 },
            ChatAccentStripeItem { x: 5.0, y: 112.0, w, h: 10.0, color: purple, blend: 1.0 },
            ChatAccentStripeItem { x: 5.0, y: 101.0, w, h: 10.0, color: purple, blend: 1.0 },
        ];
        let groups = group_accent_stripes(&items, 2.5, 0.0);
        assert_eq!(groups.len(), 2);
        assert!((groups[0].y - 101.0).abs() < 0.01);
        assert!((groups[0].h - 21.0).abs() < 0.01);
        assert_eq!(groups[1].color, yellow);

        let rounded = group_accent_stripes(&items, 2.5, 1.0);
        assert!(rounded[0].y > 101.0 && rounded[0].h < 21.0);
    }

    #[test]
    fn converts_mistyped_slash_commands_only_on_match_preserving_args() {
        let cmds = ["team", "pause", "whisper", "yes"];
        assert_eq!(
            fix_slash_command_layout("/еуфь 86", cmds.iter().copied(), &[]),
            Some("/team 86".to_owned())
        );
        assert_eq!(
            fix_slash_command_layout("/Зфгыу", cmds.iter().copied(), &[]),
            Some("/pause".to_owned())
        );
        // non-matching slash text or normal chat stays untouched
        assert_eq!(
            fix_slash_command_layout("/неизвестно 86", cmds.iter().copied(), &[]),
            None
        );
        assert_eq!(
            fix_slash_command_layout("еуфь 86", cmds.iter().copied(), &[]),
            None
        );
        // runtime SDL keymap supports non-cyrillic layouts (e.g. German QWERTZ z<->y)
        let qwertz = [('z', 'y'), ('y', 'z')];
        assert_eq!(
            fix_slash_command_layout("/zes", cmds.iter().copied(), &qwertz),
            Some("/yes".to_owned())
        );
        assert_eq!(
            resolve_slash_prefix("еуф", cmds.iter().copied(), &[], true),
            "team".chars().take(3).collect::<String>()
        );
    }

    #[test]
    fn draft_store_keeps_separate_or_shared_drafts_and_clears_on_send() {
        let mut store = ChatDraftStore::default();
        store.save(false, false, "hi all".to_owned(), 10.0);
        store.save(true, false, "hi team".to_owned(), 12.0);
        assert_eq!(store.load(false, false, 15.0, 300), "hi all");
        assert_eq!(store.load(true, false, 15.0, 300), "hi team");

        store.clear(false, false);
        assert_eq!(store.load(false, false, 15.0, 300), "");
        assert_eq!(store.load(true, false, 15.0, 300), "hi team");

        store.save(false, true, "shared msg".to_owned(), 20.0);
        assert_eq!(store.load(true, true, 25.0, 300), "shared msg");
        assert_eq!(store.load(false, true, 25.0, 300), "shared msg");

        store.clear(true, true);
        assert_eq!(store.load(false, true, 25.0, 300), "");
        assert_eq!(store.load(true, false, 25.0, 300), "");
    }

    #[test]
    fn draft_store_expires_after_timeout_and_never_expires_when_zero() {
        let mut store = ChatDraftStore::default();
        store.save(false, false, "keep me".to_owned(), 100.0);
        assert_eq!(store.prune_expired(1000.0, 0), None);
        assert_eq!(store.load(false, false, 1000.0, 0), "keep me");

        assert_eq!(store.prune_expired(399.9, 300), None);
        assert_eq!(store.load(false, false, 399.9, 300), "keep me");

        assert_eq!(
            store.prune_expired(400.0, 300),
            Some("keep me".to_owned())
        );
        assert_eq!(store.prune_expired(401.0, 300), None);
        assert_eq!(store.load(false, false, 401.0, 300), "");
    }
}
