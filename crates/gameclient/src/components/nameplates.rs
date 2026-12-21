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
use renet_protocol::game::{NetObjPlayerInfo, SPEC_FREEVIEW, TEAM_BLUE, TEAM_RED};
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Left,
    Up,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PartKind {
    NewLine,
    Direction(Direction),
    ClientId { separate_line: bool },
    FriendMark,
    Name,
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
            PartKind::ClientId { .. }
                | PartKind::FriendMark
                | PartKind::Name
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
                self.color = d.color;
                self.font_size != d.font_size || self.text != d.name
            }
            PartKind::Clan => {
                self.visible = d.show_clan;
                if !self.visible && !d.clan.is_empty() {
                    return false;
                }
                self.color = d.color;
                self.font_size != d.font_size_clan || self.text != d.clan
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
                text.create_or_append_text_container(
                    gfx,
                    &mut self.container,
                    &mut cursor,
                    &self.text,
                    None,
                );
            }
            PartKind::Clan => {
                self.font_size = d.font_size_clan;
                self.text = d.clan.clone();
                cursor.font_size = self.font_size;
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
            _ => {}
        }
    }

    /// `Reset`.
    fn reset(&mut self, text: &mut TextRender, gfx: &mut Graphics) {
        if self.is_text() {
            text.delete_text_container(gfx, &mut self.container);
        }
    }

    /// `Render`.
    fn render(&self, text: &mut TextRender, gfx: &mut Graphics, pos: Vec2) {
        if self.is_text() {
            if !self.container.valid() {
                return;
            }
            let color = self.color;
            let outline = ColorRgba::new(0.0, 0.0, 0.0, 0.5 * self.color.a);
            text.render_text_container_at(
                gfx,
                &self.container,
                color,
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
                gfx.set_color(self.color);
                gfx.quads_set_rotation(self.rotation);
                gfx.quads_draw_tl(&item);
                gfx.quads_end();
                gfx.quads_set_rotation(0.0);
            }
            PartKind::HookStrongWeak => {
                gfx.texture_set(self.texture);
                gfx.quads_set_rotation(self.rotation);
                gfx.quads_begin();
                gfx.set_color(self.color);
                gfx.select_sprite(self.sprite, self.sprite_flags);
                gfx.draw_sprite_scaled(pos.x, pos.y, self.size.x, self.size.y);
                gfx.quads_end();
                gfx.quads_set_rotation(0.0);
            }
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
            FriendMark,
            ClientId {
                separate_line: false,
            },
            Name,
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
                );
            }
            if part.visible || part.shift_on_invis {
                pos.x += part.size.x + part.padding.x;
            }
        }
    }

    fn render(&self, text: &mut TextRender, gfx: &mut Graphics, position_bottom_middle: Vec2) {
        assert!(self.inited, "Tried to render uninited nameplate");
        let mut position = position_bottom_middle;
        // X: Total width including padding of line, Y: Max height of line parts
        let mut line_size = Vec2::new(0.0, 0.0);
        let mut empty = true;
        let mut start = 0;
        for (i, part) in self.parts.iter().enumerate() {
            if part.new_line {
                if !empty {
                    self.render_line(text, gfx, position, line_size, start, i + 1);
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
        self.render_line(text, gfx, position, line_size, start, self.parts.len());
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
    }
}

/// `CNamePlates`.
pub struct NamePlates {
    name_plates: Vec<NamePlate>,
}

impl Default for NamePlates {
    fn default() -> Self {
        Self::new()
    }
}

impl NamePlates {
    pub fn new() -> Self {
        NamePlates {
            name_plates: (0..MAX_CLIENTS).map(|_| NamePlate::default()).collect(),
        }
    }

    /// `RenderNamePlateGame`.
    fn render_name_plate_game(
        &mut self,
        ctx: &mut Ctx<'_>,
        position: Vec2,
        info: &NetObjPlayerInfo,
        mut alpha: f32,
    ) {
        let Some(text) = ctx.media.text.clone() else {
            return;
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
            return;
        }

        let cfg = ctx.client.config();
        let cid = info.client_id;
        let client_data = &ctx.gs.clients[cid as usize];
        let other_team = is_other_team(ctx.gs, cid);
        let local = info.local != 0;

        let show_name = (if local {
            cfg.cl_nameplates_own
        } else {
            cfg.cl_nameplates
        }) != 0;
        let font_size = 18.0 + 20.0 * cfg.cl_nameplates_size as f32 / 100.0;
        let client_id_separate_line = cfg.cl_nameplates_ids_seperate_line != 0;
        let mut d = NamePlateData {
            in_game: true,
            color: ColorRgba::new(1.0, 1.0, 1.0, 1.0),
            show_name,
            name: client_data.name.clone(),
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
            show_clan: show_name && cfg.cl_nameplates_clan != 0,
            clan: client_data.clan.clone(),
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
        };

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
        let plate = &mut self.name_plates[cid as usize];
        plate.update(ctx.gs, &mut text, &mut gfx, camera_center, &d);
        plate.render(&mut text, &mut gfx, position - Vec2::new(0.0, offset));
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
            return;
        }
        let cfg = ctx.config();
        let mut show_direction = cfg.cl_show_direction;
        if renet_video::is_current() {
            show_direction = cfg.cl_video_show_direction;
        }
        if cfg.cl_nameplates == 0 && cfg.cl_nameplates_own == 0 && show_direction == 0 {
            return;
        }

        for i in 0..MAX_CLIENTS {
            let Some(info) = ctx.gs.snap.player_infos[i] else {
                continue;
            };

            // Each player can also have a spectator char whose name plate is displayed independently
            if ctx.gs.clients[i].spec_char_present {
                let render_pos = ctx.gs.clients[i].spec_char;
                self.render_name_plate_game(ctx, render_pos, &info, 0.4);
            }
            // Only render name plates for active characters
            if ctx.gs.snap.characters[i].active {
                let render_pos = ctx.gs.clients[i].render_pos;
                self.render_name_plate_game(ctx, render_pos, &info, 1.0);
            }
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
    let name = trim_utf8(if dummy == 0 {
        ctx.client.player_name()
    } else {
        ctx.client.dummy_name()
    });
    let client_id_separate_line = cfg.cl_nameplates_ids_seperate_line != 0;
    let mut clan = trim_utf8(if dummy == 0 {
        &cfg.player_clan
    } else {
        &cfg.dummy_clan
    });
    if clan.is_empty() {
        clan = "Clan Name".to_owned();
    }

    let mut d = NamePlateData {
        in_game: false,
        color,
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
        show_clan: show_name && cfg.cl_nameplates_clan != 0,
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
    let skin = if dummy == 0 {
        ctx.comps.skins().find(&cfg, &cfg.player_skin)
    } else {
        ctx.comps.skins().find(&cfg, &cfg.dummy_skin)
    };
    tee_render_info.apply(&skin);
    if dummy == 0 {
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
    let tee_emote = if distance < INTERACTION_DISTANCE {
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
    name_plate.render(ui.text, ui.gfx, position);
    name_plate.reset(ui.text, ui.gfx);
}
