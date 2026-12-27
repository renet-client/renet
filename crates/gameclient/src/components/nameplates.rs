//! `CNamePlates` (game/client/components/nameplates.cpp): the name, clan,
//! client id, friend mark, movement direction arrows and hook
//! strong/weak indicator above each tee.
//!
//! The class hierarchy of name plate parts is one [`Part`] struct whose
//! [`PartKind`] selects the behaviour of the original subclass.
//! `RenderNamePlatePreview` (used by the settings menu) comes with the
//! menus.

use renet_client::ClientState;
use renet_console::ColorHSLA;
use renet_game::vmath::{Vec2, distance};
use renet_graphics::{ColorRgba, Graphics, QuadItem, Vec2 as GVec2};
use renet_protocol::data::*;
use renet_protocol::game::{
    NetObjPlayerInfo, PLAYERFLAG_IN_MENU, SPEC_FREEVIEW, TEAM_BLUE, TEAM_RED,
};
use renet_text::TextRender;
use renet_text::{
    FontPreset, TEXT_RENDER_FLAG_NO_FIRST_CHARACTER_X_BEARING,
    TEXT_RENDER_FLAG_NO_LAST_CHARACTER_ADVANCE, TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT,
    TextContainerIndex, TextCursor,
};

use crate::component::{Component, Ctx};
use crate::gameclient::{get_dd_team_color, is_other_team, is_team_play};

const MAX_CLIENTS: usize = renet_protocol::system::MAX_CLIENTS as usize;
const DEFAULT_PADDING: f32 = 5.0;
const PI: f32 = std::f32::consts::PI;
/// `FontIcon::HEART`.
const ICON_HEART: &str = "\u{F004}";

/// `EHookStrongWeakState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HookStrongWeakState {
    Weak,
    Neutral,
    Strong,
}

/// `CNamePlateData`.
#[derive(Clone, Debug)]
struct NamePlateData {
    in_game: bool,
    color: ColorRgba,
    show_menu_icon: bool,
    show_name: bool,
    name: String,
    show_friend_mark: bool,
    show_client_id: bool,
    client_id: i32,
    font_size_client_id: f32,
    client_id_separate_line: bool,
    font_size: f32,
    show_clan: bool,
    clan: String,
    font_size_clan: f32,
    show_direction: bool,
    dir_left: bool,
    dir_jump: bool,
    dir_right: bool,
    font_size_direction: f32,
    show_hook_strong_weak: bool,
    hook_strong_weak_state: HookStrongWeakState,
    show_hook_strong_weak_id: bool,
    hook_strong_weak_id: i32,
    font_size_hook_strong_weak: f32,
    show_country_flag: bool,
    country_flag_texture: renet_graphics::TextureHandle,
    show_finish_flag: bool,
    show_ping_circle: bool,
    ping: i32,
    ping_position: i32,
    ping_style: i32,
    ping_hide_ms: bool,
    name_gradient_splits: Vec<renet_text::TextColorSplit>,
    clan_gradient_splits: Vec<renet_text::TextColorSplit>,
    gradient_phase: f32,
    gradient_animate_speed: i32,
    gradient_sig: (i32, i32, [u32; 4], [u8; 8]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PingSide {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Left,
    Up,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PartKind {
    MenuIcon,
    CountryFlag,
    Ping(PingSide),
    NewLine,
    Direction(Direction),
    ClientId { separate_line: bool },
    FriendMark,
    Name,
    FinishFlag,
    Clan,
    HookStrongWeak,
    HookStrongWeakId,
}

/// `CNamePlatePart` and its subclasses.
struct Part {
    kind: PartKind,
    size: Vec2,
    padding: Vec2,
    new_line: bool,
    visible: bool,
    shift_on_invis: bool,
    color: ColorRgba,
    // text parts
    container: TextContainerIndex,
    text: String,
    font_size: f32,
    id: i32,
    // icon and sprite parts
    texture: renet_graphics::TextureHandle,
    rotation: f32,
    sprite: i32,
    sprite_flags: i32,
    // ping indicator state
    ping_style: i32,
    ping: i32,
    // gradient state
    has_gradient: bool,
    gradient_phase: f32,
    gradient_sig: (i32, i32, [u32; 4], [u8; 8]),
}

fn hsl(col: u32) -> ColorRgba {
    let c = ColorHSLA::from_packed(col, false).to_rgba();
    ColorRgba::new(c.x, c.y, c.z, c.a)
}

impl Part {
    fn new(gs: &crate::state::GameState, kind: PartKind) -> Part {
        let mut p = Part {
            kind,
            size: Vec2::new(0.0, 0.0),
            padding: Vec2::new(DEFAULT_PADDING, DEFAULT_PADDING),
            new_line: false,
            visible: true,
            shift_on_invis: false,
            color: ColorRgba::new(1.0, 1.0, 1.0, 1.0),
            container: TextContainerIndex::default(),
            text: String::new(),
            font_size: f32::NEG_INFINITY,
            id: -1,
            texture: Default::default(),
            rotation: 0.0,
            sprite: -1,
            sprite_flags: 0,
            ping_style: renet_extented::NAMEPLATE_PING_STYLE_CIRCLE,
            ping: 0,
            has_gradient: false,
            gradient_phase: -1.0,
            gradient_sig: (0, 0, [0; 4], [0; 8]),
        };
        match kind {
            PartKind::NewLine => p.new_line = true,
            PartKind::Direction(dir) => {
                p.texture = gs
                    .image_textures
                    .get(IMAGE_ARROW as usize)
                    .copied()
                    .unwrap_or_default();
                p.rotation = match dir {
                    Direction::Left => PI,
                    Direction::Up => PI / -2.0,
                    Direction::Right => 0.0,
                };
            }
            PartKind::FriendMark => p.color = ColorRgba::new(1.0, 0.0, 0.0, 1.0),
            PartKind::FinishFlag => p.color = ColorRgba::new(0.30, 0.92, 0.42, 1.0),
            PartKind::HookStrongWeak => {
                p.texture = gs
                    .image_textures
                    .get(IMAGE_STRONGWEAK as usize)
                    .copied()
                    .unwrap_or_default();
                p.padding = Vec2::new(0.0, 0.0);
            }
            _ => {}
        }
        p
    }

    fn is_text(&self) -> bool {
        matches!(
            self.kind,
            PartKind::MenuIcon
                | PartKind::ClientId { .. }
                | PartKind::FriendMark
                | PartKind::Name
                | PartKind::FinishFlag
                | PartKind::Clan
                | PartKind::HookStrongWeakId
        )
    }

    fn strong_weak_color(state: HookStrongWeakState) -> ColorRgba {
        match state {
            HookStrongWeakState::Strong => hsl(6401973),
            HookStrongWeakState::Neutral => ColorRgba::new(1.0, 1.0, 1.0, 1.0),
            HookStrongWeakState::Weak => hsl(41131),
        }
    }

    /// `UpdateNeeded` of the text parts.
    fn update_needed(&mut self, d: &NamePlateData) -> bool {
        match self.kind {
            PartKind::MenuIcon => {
                self.visible = d.show_menu_icon;
                if !self.visible {
                    return false;
                }
                self.color = ColorRgba::new(1.0, 1.0, 1.0, d.color.a);
                let wanted = d.font_size * 0.9;
                (self.font_size - wanted).abs() > f32::EPSILON
            }
            PartKind::ClientId { separate_line } => {
                self.visible = d.show_client_id && (d.client_id_separate_line == separate_line);
                if !self.visible {
                    return false;
                }
                self.color = d.color;
                self.font_size != d.font_size_client_id || self.id != d.client_id
            }
            PartKind::FriendMark => {
                self.visible = d.show_friend_mark;
                if !self.visible {
                    return false;
                }
                self.color.a = d.color.a;
                self.font_size != d.font_size
            }
            PartKind::Name => {
                self.visible = d.show_name;
                if !self.visible {
                    return false;
                }
                let grad_dirty =
                    self.check_gradient_dirty(d.color, d, !d.name_gradient_splits.is_empty());
                self.font_size != d.font_size || self.text != d.name || grad_dirty
            }
            PartKind::FinishFlag => {
                self.visible = d.show_finish_flag;
                if !self.visible {
                    return false;
                }
                self.color.a = d.color.a;
                let wanted = d.font_size * 0.85;
                (self.font_size - wanted).abs() > f32::EPSILON
            }
            PartKind::Clan => {
                self.visible = d.show_clan;
                if !self.visible && !d.clan.is_empty() {
                    return false;
                }
                let grad_dirty =
                    self.check_gradient_dirty(d.color, d, !d.clan_gradient_splits.is_empty());
                self.font_size != d.font_size_clan || self.text != d.clan || grad_dirty
            }
            PartKind::HookStrongWeakId => {
                self.visible = d.show_hook_strong_weak_id;
                if !self.visible {
                    return false;
                }
                self.color = Self::strong_weak_color(d.hook_strong_weak_state);
                self.color.a = d.color.a;
                self.font_size != d.font_size_hook_strong_weak || self.id != d.hook_strong_weak_id
            }
            _ => false,
        }
    }

    /// `UpdateText` of the text parts.
    fn update_text(&mut self, text: &mut TextRender, gfx: &mut Graphics, d: &NamePlateData) {
        let mut cursor = TextCursor::default();
        match self.kind {
            PartKind::MenuIcon => {
                self.font_size = d.font_size * 0.9;
                text.set_font_preset(FontPreset::IconFont);
                cursor.font_size = self.font_size;
                text.create_or_append_text_container(
                    gfx,
                    &mut self.container,
                    &mut cursor,
                    renet_ui::font_icon::GEAR,
                    None,
                );
                text.set_font_preset(FontPreset::DefaultFont);
            }
            PartKind::ClientId { separate_line } => {
                self.font_size = d.font_size_client_id;
                self.id = d.client_id;
                self.text = if separate_line {
                    format!("{}", self.id)
                } else {
                    format!("{}:", self.id)
                };
                cursor.font_size = self.font_size;
                text.create_or_append_text_container(
                    gfx,
                    &mut self.container,
                    &mut cursor,
                    &self.text,
                    None,
                );
            }
            PartKind::FriendMark => {
                self.font_size = d.font_size;
                text.set_font_preset(FontPreset::IconFont);
                cursor.font_size = self.font_size;
                text.create_or_append_text_container(
                    gfx,
                    &mut self.container,
                    &mut cursor,
                    ICON_HEART,
                    None,
                );
                text.set_font_preset(FontPreset::DefaultFont);
            }
            PartKind::Name => {
                self.font_size = d.font_size;
                self.text = d.name.clone();
                cursor.font_size = self.font_size;
                cursor.color_splits = d.name_gradient_splits.clone();
                self.has_gradient = !d.name_gradient_splits.is_empty();
                self.gradient_phase = if self.has_gradient { d.gradient_phase } else { -1.0 };
                self.gradient_sig = d.gradient_sig;
                text.create_or_append_text_container(
                    gfx,
                    &mut self.container,
                    &mut cursor,
                    &self.text,
                    None,
                );
            }
            PartKind::FinishFlag => {
                self.font_size = d.font_size * 0.85;
                text.set_font_preset(FontPreset::IconFont);
                cursor.font_size = self.font_size;
                text.create_or_append_text_container(
                    gfx,
                    &mut self.container,
                    &mut cursor,
                    renet_ui::font_icon::FLAG_CHECKERED,
                    None,
                );
                text.set_font_preset(FontPreset::DefaultFont);
            }
            PartKind::Clan => {
                self.font_size = d.font_size_clan;
                self.text = d.clan.clone();
                cursor.font_size = self.font_size;
                cursor.color_splits = d.clan_gradient_splits.clone();
                self.has_gradient = !d.clan_gradient_splits.is_empty();
                self.gradient_phase = if self.has_gradient { d.gradient_phase } else { -1.0 };
                self.gradient_sig = d.gradient_sig;
                text.create_or_append_text_container(
                    gfx,
                    &mut self.container,
                    &mut cursor,
                    &self.text,
                    None,
                );
            }
            PartKind::HookStrongWeakId => {
                self.font_size = d.font_size_hook_strong_weak;
                self.id = d.hook_strong_weak_id;
                self.text = format!("{}", self.id);
                cursor.font_size = self.font_size;
                text.create_or_append_text_container(
                    gfx,
                    &mut self.container,
                    &mut cursor,
                    &self.text,
                    None,
                );
            }
            _ => {}
        }
    }

    /// `Update`.
    fn update(
        &mut self,
        text: &mut TextRender,
        gfx: &mut Graphics,
        camera_center: Vec2,
        d: &NamePlateData,
    ) {
        if self.is_text() {
            if !self.update_needed(d) && self.container.valid() {
                return;
            }

            // Set flags
            let mut flags = TEXT_RENDER_FLAG_NO_FIRST_CHARACTER_X_BEARING
                | TEXT_RENDER_FLAG_NO_LAST_CHARACTER_ADVANCE;
            if d.in_game {
                flags |= TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT; // Prevent jittering from rounding
            }
            text.set_render_flags(flags);

            if d.in_game {
                // Create text at standard zoom
                let screen = gfx.screen();
                gfx.map_screen_to_interface(camera_center.x, camera_center.y, 1.0);
                text.delete_text_container(gfx, &mut self.container);
                self.update_text(text, gfx, d);
                gfx.map_screen(screen);
            } else {
                text.delete_text_container(gfx, &mut self.container);
                self.update_text(text, gfx, d);
            }

            text.set_render_flags(0);

            if !self.container.valid() {
                self.visible = false;
                return;
            }

            let bb = text.bounding_box_text_container(&self.container);
            self.size = Vec2::new(bb.w, bb.h);
            return;
        }

        match self.kind {
            PartKind::Direction(dir) => {
                if !d.show_direction {
                    self.shift_on_invis = false;
                    self.visible = false;
                    return;
                }
                self.shift_on_invis = true; // Only shift (horizontally) the other parts if directions as a whole is visible
                self.size = Vec2::new(d.font_size_direction, d.font_size_direction);
                self.padding.y = self.size.y / 2.0;
                self.visible = match dir {
                    Direction::Left => d.dir_left,
                    Direction::Up => d.dir_jump,
                    Direction::Right => d.dir_right,
                };
                self.color.a = d.color.a;
            }
            PartKind::HookStrongWeak => {
                self.visible = d.show_hook_strong_weak;
                if !self.visible {
                    return;
                }
                self.size = Vec2::new(
                    d.font_size_hook_strong_weak + DEFAULT_PADDING,
                    d.font_size_hook_strong_weak + DEFAULT_PADDING,
                );
                self.sprite = match d.hook_strong_weak_state {
                    HookStrongWeakState::Strong => SPRITE_HOOK_STRONG,
                    HookStrongWeakState::Neutral => SPRITE_HOOK_ICON,
                    HookStrongWeakState::Weak => SPRITE_HOOK_WEAK,
                };
                self.color = Self::strong_weak_color(d.hook_strong_weak_state);
                self.color.a = d.color.a;
            }
            PartKind::CountryFlag => {
                self.visible = d.show_country_flag && d.country_flag_texture.is_valid();
                if !self.visible {
                    return;
                }
                self.texture = d.country_flag_texture;
                self.color = ColorRgba::new(1.0, 1.0, 1.0, d.color.a);
                // standard country flag aspect ratio is 128x64 (2:1)
                self.size = Vec2::new(d.font_size * 2.0, d.font_size);
            }
            PartKind::Ping(side) => {
                let wanted = if d.ping_position == renet_extented::NAMEPLATE_PING_POS_RIGHT {
                    PingSide::Right
                } else {
                    PingSide::Left
                };
                self.visible = d.show_ping_circle && side == wanted;
                if !self.visible {
                    return;
                }
                self.ping_style = d.ping_style;
                self.ping = d.ping;
                let mut color = renet_render::render_tools::RenderTools::ping_text_color(d.ping);
                color.a = d.color.a;
                self.color = color;

                match d.ping_style {
                    renet_extented::NAMEPLATE_PING_STYLE_NUMBERS => {
                        let formatted =
                            renet_extented::format_nameplate_ping_ms(d.ping, d.ping_hide_ms);
                        if self.container.valid() && self.font_size == d.font_size && self.text == formatted {
                            return;
                        }
                        self.font_size = d.font_size;
                        self.text = formatted;
                        let mut flags = TEXT_RENDER_FLAG_NO_FIRST_CHARACTER_X_BEARING
                            | TEXT_RENDER_FLAG_NO_LAST_CHARACTER_ADVANCE;
                        if d.in_game {
                            flags |= TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT;
                        }
                        text.set_render_flags(flags);
                        let prev_screen = d.in_game.then(|| {
                            let s = gfx.screen();
                            gfx.map_screen_to_interface(camera_center.x, camera_center.y, 1.0);
                            s
                        });
                        text.delete_text_container(gfx, &mut self.container);
                        let mut cursor = TextCursor {
                            font_size: self.font_size,
                            ..TextCursor::default()
                        };
                        text.create_or_append_text_container(
                            gfx,
                            &mut self.container,
                            &mut cursor,
                            &self.text,
                            None,
                        );
                        if let Some(screen) = prev_screen {
                            gfx.map_screen(screen);
                        }
                        text.set_render_flags(0);
                        if !self.container.valid() {
                            self.visible = false;
                            return;
                        }
                        let bb = text.bounding_box_text_container(&self.container);
                        self.size = Vec2::new(bb.w, bb.h);
                    }
                    renet_extented::NAMEPLATE_PING_STYLE_SIGNAL => {
                        self.size = Vec2::new(d.font_size * 0.9, d.font_size * 0.72);
                    }
                    _ => {
                        let radius = d.font_size / 3.0;
                        self.size = Vec2::new(radius, radius) * 1.5;
                    }
                }
            }
            _ => {}
        }
    }

    fn check_gradient_dirty(
        &mut self,
        base_color: ColorRgba,
        d: &NamePlateData,
        want_grad: bool,
    ) -> bool {
        self.color = if want_grad {
            ColorRgba::new(1.0, 1.0, 1.0, base_color.a)
        } else {
            base_color
        };
        self.has_gradient != want_grad
            || (want_grad
                && (self.gradient_sig != d.gradient_sig
                    || renet_extented::phase_changed_enough(
                        self.gradient_phase,
                        d.gradient_phase,
                        d.gradient_animate_speed,
                    )))
    }

    /// `Reset`.
    fn reset(&mut self, text: &mut TextRender, gfx: &mut Graphics) {
        if self.is_text() || matches!(self.kind, PartKind::Ping(_)) {
            text.delete_text_container(gfx, &mut self.container);
        }
    }

    /// `Render`.
    fn render(&self, text: &mut TextRender, gfx: &mut Graphics, pos: Vec2, alpha_mul: f32) {
        let mut part_color = self.color;
        part_color.a *= alpha_mul;
        if self.is_text() {
            if !self.container.valid() {
                return;
            }
            let outline = ColorRgba::new(0.0, 0.0, 0.0, 0.5 * part_color.a);
            text.render_text_container_at(
                gfx,
                &self.container,
                part_color,
                outline,
                pos.x - self.size.x / 2.0,
                pos.y - self.size.y / 2.0,
            );
            return;
        }
        match self.kind {
            PartKind::Direction(_) => {
                let item = [QuadItem::new(
                    pos.x - self.size.x / 2.0,
                    pos.y - self.size.y / 2.0,
                    self.size.x,
                    self.size.y,
                )];
                gfx.texture_set(self.texture);
                gfx.quads_begin();
                gfx.set_color(part_color);
                gfx.quads_set_rotation(self.rotation);
                gfx.quads_draw_tl(&item);
                gfx.quads_end();
                gfx.quads_set_rotation(0.0);
            }
            PartKind::HookStrongWeak => {
                gfx.texture_set(self.texture);
                gfx.quads_set_rotation(self.rotation);
                gfx.quads_begin();
                gfx.set_color(part_color);
                gfx.select_sprite(self.sprite, self.sprite_flags);
                gfx.draw_sprite_scaled(pos.x, pos.y, self.size.x, self.size.y);
                gfx.quads_end();
                gfx.quads_set_rotation(0.0);
            }
            PartKind::CountryFlag => {
                if self.texture.is_valid() {
                    let item = [QuadItem::new(
                        pos.x - self.size.x / 2.0,
                        pos.y - self.size.y / 2.0,
                        self.size.x,
                        self.size.y,
                    )];
                    gfx.texture_set(self.texture);
                    gfx.quads_set_rotation(0.0);
                    gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
                    gfx.quads_begin();
                    gfx.set_color(part_color);
                    gfx.quads_draw_tl(&item);
                    gfx.quads_end();
                }
            }
            PartKind::Ping(_) => match self.ping_style {
                renet_extented::NAMEPLATE_PING_STYLE_NUMBERS => {
                    if !self.container.valid() {
                        return;
                    }
                    let outline = ColorRgba::new(0.0, 0.0, 0.0, 0.5 * part_color.a);
                    text.render_text_container_at(
                        gfx,
                        &self.container,
                        part_color,
                        outline,
                        pos.x - self.size.x / 2.0,
                        pos.y - self.size.y / 2.0,
                    );
                }
                renet_extented::NAMEPLATE_PING_STYLE_SIGNAL => {
                    let bars = renet_extented::NAMEPLATE_PING_SIGNAL_BARS;
                    let active_bars = renet_extented::nameplate_ping_signal_bars(self.ping);
                    let gap = (self.size.x * 0.12).max(1.0);
                    let bar_w = (self.size.x - gap * (bars - 1) as f32) / bars as f32;
                    let left = pos.x - self.size.x / 2.0;
                    let bottom = pos.y + self.size.y / 2.0;
                    let inactive = ColorRgba::new(0.6, 0.6, 0.6, 0.3 * part_color.a);
                    gfx.texture_clear();
                    gfx.quads_begin();
                    for i in 0..bars {
                        let bar_h = self.size.y * ((i + 1) as f32 / bars as f32);
                        let x = left + i as f32 * (bar_w + gap);
                        let y = bottom - bar_h;
                        gfx.set_color(if i < active_bars { part_color } else { inactive });
                        gfx.quads_draw_tl(&[QuadItem::new(x, y, bar_w, bar_h)]);
                    }
                    gfx.quads_end();
                }
                _ => {
                    gfx.texture_clear();
                    gfx.quads_begin();
                    gfx.set_color(part_color);
                    gfx.draw_circle(pos.x, pos.y, self.size.x / 1.5, 24);
                    gfx.quads_end();
                }
            },
            _ => {}
        }
    }
}

/// `CNamePlate`.
#[derive(Default)]
struct NamePlate {
    inited: bool,
    in_game: bool,
    parts: Vec<Part>,
}

impl NamePlate {
    fn init(&mut self, gs: &crate::state::GameState) {
        if self.inited {
            return;
        }
        self.inited = true;
        use PartKind::*;
        for kind in [
            Direction(self::Direction::Left),
            Direction(self::Direction::Up),
            Direction(self::Direction::Right),
            NewLine,
            MenuIcon,
            NewLine,
            CountryFlag,
            Ping(PingSide::Left),
            FriendMark,
            ClientId {
                separate_line: false,
            },
            Name,
            FinishFlag,
            Ping(PingSide::Right),
            NewLine,
            Clan,
            NewLine,
            ClientId {
                separate_line: true,
            },
            NewLine,
            HookStrongWeak,
            HookStrongWeakId,
        ] {
            self.parts.push(Part::new(gs, kind));
        }
    }

    fn reset(&mut self, text: &mut TextRender, gfx: &mut Graphics) {
        for p in &mut self.parts {
            p.reset(text, gfx);
        }
    }

    fn update(
        &mut self,
        gs: &crate::state::GameState,
        text: &mut TextRender,
        gfx: &mut Graphics,
        camera_center: Vec2,
        d: &NamePlateData,
    ) {
        self.init(gs);
        self.in_game = d.in_game;
        for p in &mut self.parts {
            p.update(text, gfx, camera_center, d);
        }
    }

    fn render_line(
        &self,
        text: &mut TextRender,
        gfx: &mut Graphics,
        mut pos: Vec2,
        size: Vec2,
        start: usize,
        end: usize,
        alpha_mul: f32,
    ) {
        pos.x -= size.x / 2.0;
        for part in &self.parts[start..end] {
            if part.visible {
                part.render(
                    text,
                    gfx,
                    Vec2::new(
                        pos.x + (part.padding.x + part.size.x) / 2.0,
                        pos.y - size.y.max(part.padding.y + part.size.y) / 2.0,
                    ),
                    alpha_mul,
                );
            }
            if part.visible || part.shift_on_invis {
                pos.x += part.size.x + part.padding.x;
            }
        }
    }

    fn render(
        &self,
        text: &mut TextRender,
        gfx: &mut Graphics,
        position_bottom_middle: Vec2,
        alpha_mul: f32,
    ) {
        assert!(self.inited, "Tried to render uninited nameplate");
        let mut position = position_bottom_middle;
        // X: Total width including padding of line, Y: Max height of line parts
        let mut line_size = Vec2::new(0.0, 0.0);
        let mut empty = true;
        let mut start = 0;
        for (i, part) in self.parts.iter().enumerate() {
            if part.new_line {
                if !empty {
                    self.render_line(text, gfx, position, line_size, start, i + 1, alpha_mul);
                    position.y -= line_size.y;
                }
                start = i + 1;
                line_size = Vec2::new(0.0, 0.0);
            } else if part.visible || part.shift_on_invis {
                empty = false;
                line_size.x += part.size.x + part.padding.x;
                line_size.y = line_size.y.max(part.size.y + part.padding.y);
            }
        }
        self.render_line(
            text,
            gfx,
            position,
            line_size,
            start,
            self.parts.len(),
            alpha_mul,
        );
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
    }
}

/// `CNamePlates`.
pub struct NamePlates {
    name_plates: Vec<NamePlate>,
    floating_chat: crate::components::floating_chat::FloatingChatRenderer,
    spec_dim: renet_extented::SpecNameplateDimState,
}

impl Default for NamePlates {
    fn default() -> Self {
        Self::new()
    }
}

struct PreparedPlate {
    cid: usize,
    position: Vec2,
    offset: f32,
    local: bool,
    allow_typing: bool,
    chat_alpha: f32,
    plate_height: f32,
    bounds: Option<renet_extented::NameplateBounds>,
}

fn player_has_map_record(ctx: &Ctx<'_>, info: &NetObjPlayerInfo) -> bool {
    let cid = info.client_id as usize;
    let client_data = &ctx.gs.clients[cid];
    if ctx.client.is_sixup()
        && ctx
            .gs
            .snap
            .game_info_obj
            .is_some_and(|g| g.game_flags & renet_protocol::game7::GAMEFLAG_RACE != 0)
    {
        return info.score != renet_protocol::system7::finish_time::NOT_FINISHED && info.score >= 0;
    }
    if ctx.gs.received_ddnet_player_finish_times {
        return client_data.finish_time_seconds
            != renet_protocol::system::finish_time::NOT_FINISHED_MILLIS
            && client_data.finish_time_seconds >= 0;
    }
    if ctx.gs.game_info.time_score {
        return info.score != renet_protocol::system::finish_time::NOT_FINISHED_TIMESCORE
            && info.score >= 0;
    }
    false
}

impl NamePlates {
    pub fn new() -> Self {
        NamePlates {
            name_plates: (0..MAX_CLIENTS).map(|_| NamePlate::default()).collect(),
            floating_chat: Default::default(),
            spec_dim: Default::default(),
        }
    }

    /// `PrepareNamePlateGame`.
    fn prepare_name_plate_game(
        &mut self,
        ctx: &mut Ctx<'_>,
        position: Vec2,
        info: &NetObjPlayerInfo,
        mut alpha: f32,
        draw_nameplate: bool,
        allow_typing: bool,
    ) -> Option<PreparedPlate> {
        let text = ctx.media.text.clone()?;
        let cid = info.client_id;
        let scoreboard_active = crate::components::scoreboard::is_active(ctx);
        let ext_country = ctx.gs.extented.nameplate_country != 0;
        let ext_ping = ctx.gs.extented.nameplate_ping_circle != 0;
        let is_local_id = ctx.gs.local_ids.contains(&cid);
        let client_country = ctx.gs.clients[cid as usize].country;
        let country_flag_texture = if ext_country
            && !is_local_id
            && client_country != renet_protocol::system::country_code::DEFAULT
        {
            let flag = ctx
                .comps
                .country_flags()
                .get_by_country_code(client_country);
            if flag.country_code != renet_protocol::system::country_code::DEFAULT {
                flag.texture
            } else {
                Default::default()
            }
        } else {
            Default::default()
        };

        let mut text = text.borrow_mut();
        let mut gfx = ctx.media.graphics.borrow_mut();

        // Get screen edges to avoid rendering offscreen
        let mut screen_rect = gfx.screen();
        // Assume that the name plate fits into a 800x800 box placed directly above the tee
        screen_rect.top_left.x -= 400.0;
        screen_rect.bottom_right.x += 400.0;
        screen_rect.bottom_right.y += 800.0;
        if !screen_rect.inside(GVec2::new(position.x, position.y)) {
            return None;
        }

        let cfg = ctx.client.config();
        let client_data = &ctx.gs.clients[cid as usize];
        let other_team = is_other_team(ctx.gs, cid);
        let local = info.local != 0;
        let hide_identity = crate::gameclient::is_identity_hidden_client(ctx, cid);
        let hide_extras = hide_identity && ctx.gs.extented.identity_hide_extras != 0;
        let show_finish_flag =
            ctx.gs.extented.nameplate_finish_flag != 0 && player_has_map_record(ctx, info);

        let show_name = (if local {
            cfg.cl_nameplates_own
        } else {
            cfg.cl_nameplates
        }) != 0;
        let font_size = 18.0 + 20.0 * cfg.cl_nameplates_size as f32 / 100.0;
        let client_id_separate_line = cfg.cl_nameplates_ids_seperate_line != 0;
        let in_menu = !hide_extras
            && ctx.gs.extented.nameplate_menu_icon != 0
            && ctx.gs.snap.characters.get(cid as usize).is_some_and(|ch| {
                ch.active && ch.cur.player_flags & PLAYERFLAG_IN_MENU != 0
            });
        let display_name = crate::gameclient::mask_identity_str(ctx, &client_data.name);
        let display_clan = if hide_extras {
            String::new()
        } else {
            client_data.clan.clone()
        };
        let (skin_body, skin_feet) = crate::gameclient::client_skin_gradient_colors(ctx.gs, cid as usize);
        let grad_sig = crate::gameclient::gradient_sig(&ctx.gs.extented, skin_body, skin_feet);
        let name_grad =
            crate::gameclient::gradient_splits_for_client(ctx, cid, &display_name, false);
        let clan_grad =
            crate::gameclient::gradient_splits_for_client(ctx, cid, &display_clan, true);
        let grad_phase = name_grad
            .as_ref()
            .or(clan_grad.as_ref())
            .map(|(_, p)| *p)
            .unwrap_or(-1.0);
        let mut d = NamePlateData {
            in_game: true,
            color: ColorRgba::new(1.0, 1.0, 1.0, 1.0),
            show_menu_icon: show_name && in_menu,
            show_name,
            name: display_name,
            show_friend_mark: show_name && cfg.cl_nameplates_friendmark != 0 && client_data.friend,
            show_client_id: show_name && (cfg.debug != 0 || cfg.cl_nameplates_ids != 0),
            client_id: cid,
            font_size_client_id: if client_id_separate_line {
                18.0 + 20.0 * cfg.cl_nameplates_ids_size as f32 / 100.0
            } else {
                font_size
            },
            client_id_separate_line,
            font_size,
            show_clan: show_name && cfg.cl_nameplates_clan != 0 && !hide_extras,
            clan: display_clan,
            font_size_clan: 18.0 + 20.0 * cfg.cl_nameplates_clan_size as f32 / 100.0,
            show_direction: false,
            dir_left: false,
            dir_jump: false,
            dir_right: false,
            font_size_direction: 18.0 + 20.0 * cfg.cl_direction_size as f32 / 100.0,
            show_hook_strong_weak: false,
            hook_strong_weak_state: HookStrongWeakState::Neutral,
            show_hook_strong_weak_id: false,
            hook_strong_weak_id: 0,
            font_size_hook_strong_weak: 18.0 + 20.0 * cfg.cl_nameplates_strong_size as f32 / 100.0,
            show_country_flag: !hide_extras
                && ext_country
                && !is_local_id
                && country_flag_texture.is_valid(),
            country_flag_texture,
            show_finish_flag: show_name && show_finish_flag,
            show_ping_circle: (show_name && ext_ping) || (scoreboard_active && !local),
            ping: info.latency,
            ping_position: ctx.gs.extented.nameplate_ping_position,
            ping_style: ctx.gs.extented.nameplate_ping_style,
            ping_hide_ms: ctx.gs.extented.nameplate_ping_hide_ms != 0,
            name_gradient_splits: name_grad.map(|(s, _)| s).unwrap_or_default(),
            clan_gradient_splits: clan_grad.map(|(s, _)| s).unwrap_or_default(),
            gradient_phase: grad_phase,
            gradient_animate_speed: ctx.gs.extented.nameplate_gradient_animate_speed,
            gradient_sig: grad_sig,
        };

        let chat_alpha = alpha * if other_team { cfg.cl_show_others_alpha as f32 / 100.0 } else { 1.0 };

        let dummy = ctx.client.cl_dummy();
        if cfg.cl_nameplates_always == 0 {
            let target = ctx.comps.controls().target_pos[dummy];
            alpha *= (1.0 - (distance(target, position) / 200.0).powf(16.0)).clamp(0.0, 1.0);
        }
        if other_team {
            alpha *= cfg.cl_show_others_alpha as f32 / 100.0;
        }

        if cfg.cl_nameplates_teamcolors != 0 {
            if is_team_play(ctx.gs) {
                if client_data.team == TEAM_RED {
                    d.color = ColorRgba::new(1.0, 0.5, 0.5, 1.0);
                } else if client_data.team == TEAM_BLUE {
                    d.color = ColorRgba::new(0.7, 0.7, 1.0, 1.0);
                }
            } else {
                let team = ctx.gs.teams.team(cid);
                if team != 0 {
                    let c = get_dd_team_color(team, 0.75);
                    d.color = ColorRgba::new(c.x, c.y, c.z, c.a);
                }
            }
        }
        d.color.a = alpha;

        let mut show_direction_config = cfg.cl_show_direction;
        if renet_video::is_current() {
            show_direction_config = cfg.cl_video_show_direction;
        }
        d.show_direction = match show_direction_config {
            0 => false,  // Off
            1 => !local, // Others
            2 => true,   // Everyone
            3 => local,  // Only self
            _ => panic!("ShowDirectionConfig invalid"),
        };
        let demo = ctx.client.state() == ClientState::DemoPlayback;
        if d.show_direction {
            if !demo && cid == ctx.gs.local_ids[1 - dummy] {
                let input = ctx.comps.controls().input_data[1 - dummy];
                d.dir_left = input.direction == -1;
                d.dir_jump = input.jump == 1;
                d.dir_right = input.direction == 1;
            } else if !demo && local {
                // Always render local input when not in demo playback
                let input = ctx.comps.controls().input_data[dummy];
                d.dir_left = input.direction == -1;
                d.dir_jump = input.jump == 1;
                d.dir_right = input.direction == 1;
            } else {
                let ch = &ctx.gs.snap.characters[cid as usize].cur.character_core;
                d.dir_left = ch.direction == -1;
                d.dir_jump = ch.jumped & 1 != 0;
                d.dir_right = ch.direction == 1;
            }
        }

        let spec = ctx.gs.snap.spec_info;
        let following = spec.active
            && !ctx.comps.multi_view().is_activated()
            && spec.spectator_id != SPEC_FREEVIEW;
        if ctx.gs.snap.local_client_id != -1 || following {
            let selected_id = if following {
                spec.spectator_id
            } else {
                ctx.gs.snap.local_client_id
            };
            let selected = &ctx.gs.snap.characters[selected_id as usize];
            let other = &ctx.gs.snap.characters[cid as usize];

            if (selected.has_extended_data
                || ctx.gs.clients[selected_id as usize].spec_char_present)
                && other.has_extended_data
            {
                let selected_strong_weak_id = if selected.has_extended_data {
                    selected.extended_data.strong_weak_id
                } else {
                    0
                };
                d.hook_strong_weak_id = other.extended_data.strong_weak_id;
                d.show_hook_strong_weak_id = cfg.debug != 0 || cfg.cl_nameplates_strong == 2;
                if selected_id == cid {
                    d.show_hook_strong_weak = d.show_hook_strong_weak_id;
                } else {
                    d.hook_strong_weak_state =
                        if selected_strong_weak_id > other.extended_data.strong_weak_id {
                            HookStrongWeakState::Strong
                        } else {
                            HookStrongWeakState::Weak
                        };
                    d.show_hook_strong_weak = cfg.debug != 0 || cfg.cl_nameplates_strong > 0;
                }
            }
        }

        let offset = cfg.cl_nameplates_offset as f32;
        let camera_center = ctx.comps.camera().center;
        let (plate_height, bounds) = if draw_nameplate {
            let plate = &mut self.name_plates[cid as usize];
            plate.update(ctx.gs, &mut text, &mut gfx, camera_center, &d);
            let sz = plate.size();
            let b = renet_extented::NameplateBounds {
                client_id: cid as usize,
                x: position.x - sz.x * 0.5,
                y: position.y - offset - sz.y,
                w: sz.x,
                h: sz.y,
                anchor_x: position.x,
                anchor_y: position.y,
            };
            (sz.y, Some(b))
        } else {
            (0.0, None)
        };

        Some(PreparedPlate {
            cid: cid as usize,
            position,
            offset,
            local,
            allow_typing,
            chat_alpha,
            plate_height,
            bounds,
        })
    }

    fn render_prepared_plate(&mut self, ctx: &mut Ctx<'_>, p: &PreparedPlate, alpha_mul: f32) {
        let Some(text) = ctx.media.text.clone() else {
            return;
        };
        let mut text = text.borrow_mut();
        let mut gfx = ctx.media.graphics.borrow_mut();
        if p.bounds.is_some() {
            self.name_plates[p.cid].render(
                &mut text,
                &mut gfx,
                p.position - Vec2::new(0.0, p.offset),
                alpha_mul,
            );
        }
        if ctx.gs.extented.floating_chat != 0 {
            let anchor_y = if p.plate_height > 0.0 {
                p.position.y - p.offset - p.plate_height
            } else {
                p.position.y - p.offset.max(40.0)
            };
            self.floating_chat.render_for_client(
                ctx,
                &mut text,
                &mut gfx,
                p.cid,
                p.local,
                p.allow_typing,
                p.position.x,
                anchor_y,
                p.chat_alpha,
            );
        }
    }

    /// `ResetNamePlates`.
    pub fn reset_name_plates(&mut self, ctx: &mut Ctx<'_>) {
        let Some(text) = ctx.media.text.clone() else {
            return;
        };
        let mut text = text.borrow_mut();
        let mut gfx = ctx.media.graphics.borrow_mut();
        for plate in &mut self.name_plates {
            plate.reset(&mut text, &mut gfx);
        }
        self.floating_chat.reset(&mut text, &mut gfx);
    }

    /// Updates cached direction arrow textures on all active nameplates after
    /// `IMAGE_ARROW` is reloaded in-game.
    pub fn refresh_arrow_texture(&mut self, gs: &crate::state::GameState) {
        let arrow = gs
            .image_textures
            .get(IMAGE_ARROW as usize)
            .copied()
            .unwrap_or_default();
        for plate in &mut self.name_plates {
            for part in &mut plate.parts {
                if matches!(part.kind, PartKind::Direction(_)) {
                    part.texture = arrow;
                }
            }
        }
    }
}

impl Component for NamePlates {
    crate::component_any!();

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let st = ctx.client.state();
        if st != ClientState::Online && st != ClientState::DemoPlayback {
            self.spec_dim.reset();
            return;
        }
        let scoreboard_active = crate::components::scoreboard::is_active(ctx);
        let cfg = ctx.config();
        let mut show_direction = cfg.cl_show_direction;
        if renet_video::is_current() {
            show_direction = cfg.cl_video_show_direction;
        }
        let draw_nameplate = cfg.cl_nameplates != 0
            || cfg.cl_nameplates_own != 0
            || show_direction != 0
            || scoreboard_active;
        let floating_enabled = ctx.gs.extented.floating_chat != 0;
        if !draw_nameplate && !floating_enabled {
            self.spec_dim.reset();
            if let Some(text_rc) = ctx.media.text.clone() {
                let mut text = text_rc.borrow_mut();
                let mut gfx = ctx.media.graphics.borrow_mut();
                self.floating_chat.cleanup_stale(&ctx.gs.floating_chat, false, &mut text, &mut gfx);
            }
            return;
        }

        let mut prepared = Vec::with_capacity(MAX_CLIENTS);
        for i in 0..MAX_CLIENTS {
            let Some(info) = ctx.gs.snap.player_infos[i] else {
                continue;
            };
            let active_char = ctx.gs.snap.characters[i].active;

            if ctx.gs.clients[i].spec_char_present {
                let render_pos = ctx.gs.clients[i].spec_char;
                if let Some(p) = self.prepare_name_plate_game(
                    ctx,
                    render_pos,
                    &info,
                    0.4,
                    draw_nameplate,
                    !active_char,
                ) {
                    if active_char {
                        self.render_prepared_plate(ctx, &p, 1.0);
                    } else {
                        prepared.push(p);
                    }
                }
            }
            if active_char {
                let render_pos = ctx.gs.clients[i].render_pos;
                if let Some(p) = self.prepare_name_plate_game(
                    ctx,
                    render_pos,
                    &info,
                    1.0,
                    draw_nameplate,
                    true,
                ) {
                    prepared.push(p);
                }
            }
        }

        let dummy = ctx.client.cl_dummy();
        let spec = ctx.gs.snap.spec_info;
        let spec_active = spec.active || st == ClientState::DemoPlayback;
        let cursor_world = if spec.active && spec.spectator_id < 0 {
            ctx.comps.controls().mouse_pos[dummy]
        } else {
            ctx.comps.camera().center + ctx.comps.controls().mouse_pos[dummy]
        };
        let bounds: Vec<renet_extented::NameplateBounds> =
            prepared.iter().filter_map(|p| p.bounds).collect();
        let dim = self.spec_dim.solve(
            ctx.client.render_frame_time(),
            ctx.gs.extented.nameplate_spec_dim != 0,
            spec_active,
            cursor_world.x,
            cursor_world.y,
            &bounds,
        );

        for p in &prepared {
            if dim.focused_client == Some(p.cid) {
                continue;
            }
            let alpha_mul = dim.alphas.get(p.cid).copied().unwrap_or(1.0);
            self.render_prepared_plate(ctx, p, alpha_mul);
        }
        if let Some(focus_cid) = dim.focused_client {
            for p in &prepared {
                if p.cid == focus_cid {
                    self.render_prepared_plate(ctx, p, 1.0);
                }
            }
        }

        if let Some(text_rc) = ctx.media.text.clone() {
            let mut text = text_rc.borrow_mut();
            let mut gfx = ctx.media.graphics.borrow_mut();
            self.floating_chat
                .cleanup_stale(&ctx.gs.floating_chat, floating_enabled, &mut text, &mut gfx);
        }
    }

    fn on_window_resize(&mut self, ctx: &mut Ctx<'_>) {
        self.reset_name_plates(ctx);
    }
}

impl NamePlate {
    /// `Size()`: the total width (with padding) of the widest line and the
    /// summed height of the lines.
    fn size(&self) -> Vec2 {
        assert!(self.inited, "Tried to get size of uninited nameplate");
        let mut line_size = Vec2::new(0.0, 0.0);
        let mut w_max = 0.0f32;
        let mut h_total = 0.0f32;
        let mut empty = true;
        for part in &self.parts {
            if part.new_line {
                if !empty {
                    if line_size.x > w_max {
                        w_max = line_size.x;
                    }
                    h_total += line_size.y;
                }
                line_size = Vec2::new(0.0, 0.0);
            } else if part.visible || part.shift_on_invis {
                empty = false;
                line_size.x += part.size.x + part.padding.x;
                line_size.y = line_size.y.max(part.size.y + part.padding.y);
            }
        }
        if line_size.x > w_max {
            w_max = line_size.x;
        }
        h_total += line_size.y;
        Vec2::new(w_max, h_total)
    }
}

/// `str_utf8_skip_whitespaces` plus `str_utf8_trim_right`.
fn trim_utf8(s: &str) -> String {
    use renet_engine::strutil::{utf8_skip_whitespaces, utf8_trim_right};
    let start = utf8_skip_whitespaces(s.as_bytes());
    let rest = &s.as_bytes()[start..];
    let end = utf8_trim_right(rest);
    String::from_utf8_lossy(&rest[..end]).into_owned()
}

/// `CNamePlates::RenderNamePlatePreview(Position, Dummy)`, drawn with the
/// UI's graphics and text renderer.
pub fn render_name_plate_preview(
    ui: &mut renet_ui::UiCtx<'_>,
    ctx: &mut Ctx<'_>,
    mut position: Vec2,
    dummy: i32,
) {
    let cfg = ctx.client.config().clone();
    let font_size = 18.0 + 20.0 * cfg.cl_nameplates_size as f32 / 100.0;
    let font_size_clan = 18.0 + 20.0 * cfg.cl_nameplates_clan_size as f32 / 100.0;

    let font_size_direction = 18.0 + 20.0 * cfg.cl_direction_size as f32 / 100.0;
    let font_size_hook_strong_weak = 18.0 + 20.0 * cfg.cl_nameplates_strong_size as f32 / 100.0;

    let mut color = if cfg.cl_nameplates_teamcolors != 0 {
        let c = get_dd_team_color(13, 0.75);
        ColorRgba::new(c.x, c.y, c.z, c.a)
    } else {
        renet_text::DEFAULT_TEXT_COLOR
    };
    color.a = 1.0;

    let show_name = cfg.cl_nameplates != 0 || cfg.cl_nameplates_own != 0;
    let hide_preview =
        ctx.gs.extented.identity_hide != 0 && (dummy == 0 || ctx.gs.extented.identity_hide_dummy != 0);
    let raw_name = trim_utf8(if dummy == 0 {
        ctx.client.player_name()
    } else {
        ctx.client.dummy_name()
    });
    let name = if hide_preview && ctx.gs.extented.identity_hide_name != 0 {
        renet_extented::resolve_identity_alias(&ctx.gs.extented).to_owned()
    } else {
        raw_name
    };
    let client_id_separate_line = cfg.cl_nameplates_ids_seperate_line != 0;
    let hide_preview_extras = hide_preview && ctx.gs.extented.identity_hide_extras != 0;
    let mut clan = if hide_preview_extras {
        String::new()
    } else {
        trim_utf8(if dummy == 0 {
            &cfg.player_clan
        } else {
            &cfg.dummy_clan
        })
    };
    if clan.is_empty() && !hide_preview_extras {
        clan = "Clan Name".to_owned();
    }

    let ext_country = ctx.gs.extented.nameplate_country != 0;
    let ext_ping = ctx.gs.extented.nameplate_ping_circle != 0;
    let preview_country = if dummy == 0 {
        cfg.player_country
    } else {
        cfg.dummy_country
    };
    let country_flag_texture = if ext_country
        && preview_country != renet_protocol::system::country_code::DEFAULT
    {
        let flag = ctx
            .comps
            .country_flags()
            .get_by_country_code(preview_country);
        if flag.country_code != renet_protocol::system::country_code::DEFAULT {
            flag.texture
        } else {
            Default::default()
        }
    } else {
        Default::default()
    };

    let mut d = NamePlateData {
        in_game: false,
        color,
        show_menu_icon: false,
        show_name,
        name,
        show_friend_mark: show_name && cfg.cl_nameplates_friendmark != 0,
        show_client_id: show_name && (cfg.debug != 0 || cfg.cl_nameplates_ids != 0),
        client_id: dummy,
        font_size_client_id: if client_id_separate_line {
            18.0 + 20.0 * cfg.cl_nameplates_ids_size as f32 / 100.0
        } else {
            font_size
        },
        client_id_separate_line,
        font_size,
        show_clan: show_name && cfg.cl_nameplates_clan != 0 && !hide_preview_extras,
        clan,
        font_size_clan,
        show_direction: cfg.cl_show_direction != 0,
        dir_left: true,
        dir_jump: true,
        dir_right: true,
        font_size_direction,
        show_hook_strong_weak: false,
        hook_strong_weak_state: HookStrongWeakState::Neutral,
        show_hook_strong_weak_id: cfg.cl_nameplates_strong == 2,
        hook_strong_weak_id: dummy,
        font_size_hook_strong_weak,
        show_country_flag: !hide_preview_extras && ext_country && country_flag_texture.is_valid(),
        country_flag_texture,
        show_finish_flag: show_name && ctx.gs.extented.nameplate_finish_flag != 0,
        show_ping_circle: show_name && ext_ping,
        ping: (1 + dummy) * 25,
        ping_position: ctx.gs.extented.nameplate_ping_position,
        ping_style: ctx.gs.extented.nameplate_ping_style,
        ping_hide_ms: ctx.gs.extented.nameplate_ping_hide_ms != 0,
        name_gradient_splits: Vec::new(),
        clan_gradient_splits: Vec::new(),
        gradient_phase: -1.0,
        gradient_animate_speed: ctx.gs.extented.nameplate_gradient_animate_speed,
        gradient_sig: (0, 0, [0; 4], [0; 8]),
    };
    if dummy == cfg.cl_dummy {
        d.hook_strong_weak_state = HookStrongWeakState::Neutral;
        d.show_hook_strong_weak = d.show_hook_strong_weak_id;
    } else {
        d.hook_strong_weak_state = if d.hook_strong_weak_id == 2 {
            HookStrongWeakState::Strong
        } else {
            HookStrongWeakState::Weak
        };
        d.show_hook_strong_weak = cfg.cl_nameplates_strong > 0;
    }

    let mut tee_render_info = renet_render::render_tools::TeeRenderInfo::default();
    let hide_preview_skin = hide_preview && ctx.gs.extented.identity_hide_skin != 0;
    let skin = if hide_preview_skin {
        ctx.comps.skins().find(&cfg, "default")
    } else if dummy == 0 {
        ctx.comps.skins().find(&cfg, &cfg.player_skin)
    } else {
        ctx.comps.skins().find(&cfg, &cfg.dummy_skin)
    };
    tee_render_info.apply(&skin);
    if hide_preview_skin {
        tee_render_info.custom_colored_skin = true;
        tee_render_info.color_body = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
        tee_render_info.color_feet = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
    } else if dummy == 0 {
        tee_render_info.apply_colors(
            cfg.player_use_custom_color != 0,
            cfg.player_color_body as i32,
            cfg.player_color_feet as i32,
        );
    } else {
        tee_render_info.apply_colors(
            cfg.dummy_use_custom_color != 0,
            cfg.dummy_color_body as i32,
            cfg.dummy_color_feet as i32,
        );
    }
    tee_render_info.size = 64.0;

    let ext = &ctx.gs.extented;
    if ext.nameplate_gradient_target != renet_extented::GRADIENT_TARGET_OTHERS {
        let phase = renet_extented::animate_phase(
            ctx.client.global_time() as f64,
            ext.nameplate_gradient_animate_speed,
        );
        d.gradient_phase = phase;
        d.gradient_sig = crate::gameclient::gradient_sig(
            ext,
            tee_render_info.color_body,
            tee_render_info.color_feet,
        );
        if ext.nameplate_gradient != 0 && !d.name.is_empty() {
            d.name_gradient_splits = renet_extented::build_animated_text_splits(
                &d.name,
                tee_render_info.color_body,
                tee_render_info.color_feet,
                ext,
                phase,
            );
        }
        if ext.nameplate_gradient_clan != 0 && !d.clan.is_empty() {
            d.clan_gradient_splits = renet_extented::build_animated_text_splits(
                &d.clan,
                tee_render_info.color_body,
                tee_render_info.color_feet,
                ext,
                phase,
            );
        }
    }

    let mut name_plate = NamePlate::default();
    name_plate.update(ctx.gs, ui.text, ui.gfx, Vec2::new(0.0, 0.0), &d);
    position.y += name_plate.size().y / 2.0;
    position.y += cfg.cl_nameplates_offset as f32 / 2.0;
    // tee looking towards cursor, and it is happy when you touch it
    let mouse = ui.ui.mouse_pos();
    let delta_position = Vec2::new(mouse.x - position.x, mouse.y - position.y);
    let distance =
        (delta_position.x * delta_position.x + delta_position.y * delta_position.y).sqrt();
    const INTERACTION_DISTANCE: f32 = 20.0;
    let normalize = |v: Vec2| {
        let l = (v.x * v.x + v.y * v.y).sqrt();
        if l == 0.0 {
            Vec2::new(0.0, 0.0)
        } else {
            Vec2::new(v.x / l, v.y / l)
        }
    };
    let tee_direction = if distance < INTERACTION_DISTANCE {
        normalize(Vec2::new(delta_position.x, delta_position.y.max(0.5)))
    } else {
        normalize(delta_position)
    };
    let tee_emote = if hide_preview_extras {
        renet_protocol::game::EMOTE_NORMAL
    } else if distance < INTERACTION_DISTANCE {
        renet_protocol::game::EMOTE_HAPPY
    } else if dummy != 0 {
        cfg.dummy_default_eyes
    } else {
        cfg.player_default_eyes
    };
    let render_config = crate::components::map_layers::render_config(ctx);
    if let Some(rt) = ctx.media.render_tools.borrow().as_ref() {
        rt.render_tee(
            ui.gfx,
            &render_config,
            &renet_render::render_tools::AnimState::idle(),
            &tee_render_info,
            tee_emote,
            GVec2::new(tee_direction.x, tee_direction.y),
            GVec2::new(position.x, position.y),
            1.0,
        );
    }
    position.y -= cfg.cl_nameplates_offset as f32;
    name_plate.render(ui.text, ui.gfx, position, 1.0);
    name_plate.reset(ui.text, ui.gfx);
}
