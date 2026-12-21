//! `CInfoMessages` (game/client/components/infomessages.cpp): the kill
//! feed and the race finish messages in the top right corner.

use renet_client::ClientState;
use renet_console::ColorHSLA;
use renet_graphics::{ColorRgba, Graphics, Vec2 as GVec2};
use renet_protocol::data::{DATA, IMAGE_RACEFLAG};
use renet_protocol::game::*;
use renet_text::{
    DEFAULT_TEXT_COLOR, DEFAULT_TEXT_OUTLINE_COLOR, TextContainerIndex, TextCursor, TextRender,
};

use crate::component::{Component, Ctx};
use crate::localization::localize;
use crate::state::SharedTeeRenderInfo;
use crate::util::{TimeFormat, str_time_float};

const MAX_CLIENTS: i32 = renet_protocol::system::MAX_CLIENTS;
const ROW_HEIGHT: f32 = 46.0;
const FONT_SIZE: f32 = 36.0;
const RACE_FLAG_SIZE: f32 = 52.0;
const MAX_INFOMSGS: usize = 5;
const MAX_KILLMSG_TEAM_MEMBERS: usize = 4;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Type {
    #[default]
    Kill,
    Finish,
}

/// `CInfoMsg`.
#[derive(Clone, Default)]
struct InfoMsg {
    ty: Type,
    tick: i32,

    victim_ids: [i32; MAX_KILLMSG_TEAM_MEMBERS],
    victim_dd_team: i32,
    victim_name: String,
    victim_text_container_index: TextContainerIndex,
    victim_managed_tee_render_infos: [Option<SharedTeeRenderInfo>; MAX_KILLMSG_TEAM_MEMBERS],
    killer_id: i32,
    killer_name: String,
    killer_text_container_index: TextContainerIndex,
    killer_managed_tee_render_info: Option<SharedTeeRenderInfo>,

    // kill msg
    weapon: i32,
    mode_special: i32, // for CTF, if the guy is carrying a flag for example
    flag_carrier_blue: i32,
    team_size: usize,

    // finish msg
    diff: i32,
    time_text: String,
    diff_text: String,
    time_text_container_index: TextContainerIndex,
    diff_text_container_index: TextContainerIndex,
    record_personal: bool,
}

/// `CInfoMessages`.
pub struct InfoMessages {
    sprite_quad_container_index: i32,
    quad_offset_race_flag: i32,
    info_msgs: Vec<InfoMsg>,
    info_msg_current: usize,
}

impl Default for InfoMessages {
    fn default() -> Self {
        Self::new()
    }
}

fn hsla(col: u32) -> ColorRgba {
    let c = ColorHSLA::from_packed(col, false).to_rgba();
    ColorRgba::new(c.x, c.y, c.z, c.a)
}

impl InfoMessages {
    pub fn new() -> Self {
        InfoMessages {
            sprite_quad_container_index: -1,
            quad_offset_race_flag: -1,
            info_msgs: vec![
                InfoMsg {
                    tick: -1,
                    ..Default::default()
                };
                MAX_INFOMSGS
            ],
            info_msg_current: 0,
        }
    }

    /// `DeleteTextContainers`.
    fn delete_text_containers(text: Option<&mut TextRender>, gfx: &mut Graphics, m: &mut InfoMsg) {
        if let Some(text) = text {
            text.delete_text_container(gfx, &mut m.victim_text_container_index);
            text.delete_text_container(gfx, &mut m.killer_text_container_index);
            text.delete_text_container(gfx, &mut m.diff_text_container_index);
            text.delete_text_container(gfx, &mut m.time_text_container_index);
        }
    }

    /// `ResetMessage`.
    fn reset_message(text: Option<&mut TextRender>, gfx: &mut Graphics, m: &mut InfoMsg) {
        m.tick = -1;
        m.victim_managed_tee_render_infos = Default::default();
        m.killer_managed_tee_render_info = None;
        Self::delete_text_containers(text, gfx, m);
    }

    /// `CreateInfoMsg`.
    fn create_info_msg(ctx: &Ctx<'_>, ty: Type) -> InfoMsg {
        InfoMsg {
            ty,
            tick: ctx.client.game_tick(ctx.dummy()),
            victim_ids: [-1; MAX_KILLMSG_TEAM_MEMBERS],
            killer_id: -1,
            weapon: -1,
            flag_carrier_blue: -1,
            ..Default::default()
        }
    }

    fn managed_info(ctx: &mut Ctx<'_>, client_id: i32) -> SharedTeeRenderInfo {
        let tee = ctx.gs.clients[client_id as usize].render_info.clone();
        let desc = crate::skins_glue::to_skin_descriptor(ctx.gs, client_id as usize);
        crate::skins_glue::create_managed_tee_render_info(ctx, tee, desc, None)
    }

    /// `AddInfoMsg`.
    fn add_info_msg(&mut self, ctx: &mut Ctx<'_>, msg: InfoMsg) {
        assert!(
            msg.team_size <= MAX_KILLMSG_TEAM_MEMBERS,
            "Info message team size invalid"
        );
        assert!(
            msg.killer_id < 0 || msg.killer_managed_tee_render_info.is_some(),
            "Info message killer invalid"
        );
        for i in 0..msg.team_size {
            assert!(
                msg.victim_ids[i] >= 0 && msg.victim_managed_tee_render_infos[i].is_some(),
                "Info message victim invalid"
            );
        }

        let gfx_rc = ctx.media.graphics.clone();
        let mut gfx = gfx_rc.borrow_mut();
        let text_rc = ctx.media.text.clone();
        let mut text = text_rc.as_ref().map(|t| t.borrow_mut());

        let height = 1.5 * 400.0 * 3.0;
        let width = height * gfx.screen_aspect();

        let screen_rect = gfx.screen();
        gfx.map_screen_to_size(width, height);

        self.info_msg_current = (self.info_msg_current + 1) % MAX_INFOMSGS;
        Self::delete_text_containers(
            text.as_deref_mut(),
            &mut gfx,
            &mut self.info_msgs[self.info_msg_current],
        );
        self.info_msgs[self.info_msg_current] = msg;
        if let Some(text) = text.as_deref_mut() {
            Self::create_text_containers_if_not_created(
                ctx,
                text,
                &mut gfx,
                &mut self.info_msgs[self.info_msg_current],
            );
        }

        gfx.map_screen(screen_rect);
    }

    /// `CreateTextContainersIfNotCreated`.
    fn create_text_containers_if_not_created(
        ctx: &Ctx<'_>,
        text: &mut TextRender,
        gfx: &mut Graphics,
        m: &mut InfoMsg,
    ) {
        let cfg = ctx.config();
        let name_color = |client_id: i32| {
            if client_id == ctx.gs.snap.local_client_id {
                hsla(cfg.cl_kill_message_highlight_color)
            } else {
                hsla(cfg.cl_kill_message_normal_color)
            }
        };

        if !m.victim_text_container_index.valid() && !m.victim_name.is_empty() {
            let mut cursor = TextCursor::default();
            cursor.font_size = FONT_SIZE;
            text.set_text_color(name_color(m.victim_ids[0]));
            text.create_text_container(
                gfx,
                &mut m.victim_text_container_index,
                &mut cursor,
                &m.victim_name,
                None,
            );
        }

        if !m.killer_text_container_index.valid() && !m.killer_name.is_empty() {
            let mut cursor = TextCursor::default();
            cursor.font_size = FONT_SIZE;
            text.set_text_color(name_color(m.killer_id));
            text.create_text_container(
                gfx,
                &mut m.killer_text_container_index,
                &mut cursor,
                &m.killer_name,
                None,
            );
        }

        if !m.diff_text_container_index.valid() && !m.diff_text.is_empty() {
            let mut cursor = TextCursor::default();
            cursor.font_size = FONT_SIZE;

            if m.diff > 0 {
                text.set_text_color(ColorRgba::new(1.0, 0.5, 0.5, 1.0)); // red
            } else if m.diff < 0 {
                text.set_text_color(ColorRgba::new(0.5, 1.0, 0.5, 1.0)); // green
            } else {
                text.set_text_color(DEFAULT_TEXT_COLOR);
            }

            text.create_text_container(
                gfx,
                &mut m.diff_text_container_index,
                &mut cursor,
                &m.diff_text,
                None,
            );
        }

        if !m.time_text_container_index.valid() && !m.time_text.is_empty() {
            let mut cursor = TextCursor::default();
            cursor.font_size = FONT_SIZE;
            text.set_text_color(DEFAULT_TEXT_COLOR);
            text.create_text_container(
                gfx,
                &mut m.time_text_container_index,
                &mut cursor,
                &m.time_text,
                None,
            );
        }

        text.set_text_color(DEFAULT_TEXT_COLOR);
    }

    /// `OnTeamKillMessage`.
    fn on_team_kill_message(&mut self, ctx: &mut Ctx<'_>, msg: &NetMsgSvKillMsgTeam) {
        let mut strong_weak_sorted: Vec<(i32, i32)> = Vec::with_capacity(MAX_CLIENTS as usize);
        for client_id in 0..MAX_CLIENTS {
            if ctx.gs.clients[client_id as usize].active && ctx.gs.teams.team(client_id) == msg.team
            {
                let chr = ctx.gs.game_world.character(client_id);
                strong_weak_sorted.push((
                    client_id,
                    if msg.first == client_id {
                        MAX_CLIENTS
                    } else {
                        chr.map(|c| c.strong_weak_id).unwrap_or(0)
                    },
                ));
            }
        }
        // std::stable_sort with Left.second > Right.second
        strong_weak_sorted.sort_by(|l, r| r.1.cmp(&l.1));

        let mut kill = Self::create_info_msg(ctx, Type::Kill);
        kill.team_size = strong_weak_sorted.len().min(MAX_KILLMSG_TEAM_MEMBERS);

        kill.victim_dd_team = msg.team;
        for i in 0..kill.team_size {
            let victim_id = strong_weak_sorted[i].0;
            kill.victim_ids[i] = victim_id;
            kill.victim_managed_tee_render_infos[i] = Some(Self::managed_info(ctx, victim_id));
        }
        kill.victim_name = crate::util::str_copy(
            &localize("Team %d").replacen("%d", &msg.team.to_string(), 1),
            64,
        );

        self.add_info_msg(ctx, kill);
    }

    /// `OnKillMessage`.
    fn on_kill_message(&mut self, ctx: &mut Ctx<'_>, msg: &NetMsgSvKillMsg) {
        let mut kill = Self::create_info_msg(ctx, Type::Kill);

        if ctx.gs.clients[msg.victim as usize].active {
            kill.team_size = 1;
            kill.victim_ids[0] = msg.victim;
            kill.victim_dd_team = ctx.gs.teams.team(kill.victim_ids[0]);
            kill.victim_name = crate::util::str_copy(&ctx.gs.clients[msg.victim as usize].name, 64);
            kill.victim_managed_tee_render_infos[0] = Some(Self::managed_info(ctx, msg.victim));
        }

        if ctx.gs.clients[msg.killer as usize].active {
            kill.killer_id = msg.killer;
            kill.killer_name = crate::util::str_copy(&ctx.gs.clients[msg.killer as usize].name, 64);
            kill.killer_managed_tee_render_info = Some(Self::managed_info(ctx, msg.killer));
        }

        kill.weapon = msg.weapon;
        kill.mode_special = msg.mode_special;
        kill.flag_carrier_blue = ctx
            .gs
            .snap
            .game_data_obj
            .map_or(-1, |g| g.flag_carrier_blue);

        if kill.team_size == 0 && kill.killer_id == -1 && kill.weapon < 0 {
            return; // message would be empty
        }

        self.add_info_msg(ctx, kill);
    }

    /// `OnRaceFinishMessage`.
    fn on_race_finish_message(&mut self, ctx: &mut Ctx<'_>, msg: &NetMsgSvRaceFinish) {
        if !ctx.gs.clients[msg.client_id as usize].active {
            return;
        }

        let mut finish = Self::create_info_msg(ctx, Type::Finish);

        finish.team_size = 1;
        finish.victim_ids[0] = msg.client_id;
        finish.victim_dd_team = ctx.gs.teams.team(finish.victim_ids[0]);
        finish.victim_name =
            crate::util::str_copy(&ctx.gs.clients[msg.client_id as usize].name, 64);
        finish.victim_managed_tee_render_infos[0] = Some(Self::managed_info(ctx, msg.client_id));

        finish.diff = msg.diff;
        finish.record_personal = msg.record_personal != 0 || msg.record_server != 0;
        if finish.diff != 0 {
            let buf = str_time_float(
                finish.diff.abs() as f32 / 1000.0,
                TimeFormat::HoursCentisecs,
            );
            finish.diff_text = crate::util::str_copy(
                &format!("({}{})", if finish.diff < 0 { '-' } else { '+' }, buf),
                32,
            );
        }
        finish.time_text = crate::util::str_copy(
            &str_time_float(msg.time as f32 / 1000.0, TimeFormat::HoursCentisecs),
            32,
        );

        self.add_info_msg(ctx, finish);
    }

    fn render_tee(
        ctx: &Ctx<'_>,
        gfx: &mut Graphics,
        info: &Option<SharedTeeRenderInfo>,
        pos: GVec2,
        emote: i32,
        dir: GVec2,
    ) {
        let rt = ctx.media.render_tools.borrow();
        if let (Some(rt), Some(info)) = (rt.as_ref(), info) {
            let config = crate::components::map_layers::render_config(ctx);
            let tee = info.borrow().tee_render_info.clone();
            rt.render_idle_tee_at_center(gfx, &config, &tee, pos, emote, dir, 1.0);
        }
    }

    /// `RenderKillMsg`.
    fn render_kill_msg(
        &self,
        ctx: &Ctx<'_>,
        gfx: &mut Graphics,
        text: &mut TextRender,
        m: &InfoMsg,
        mut x: f32,
        y: f32,
    ) {
        let text_color = if m.victim_dd_team != 0 {
            let c = crate::gameclient::get_dd_team_color(m.victim_dd_team, 0.75);
            ColorRgba::new(c.x, c.y, c.z, c.a)
        } else {
            DEFAULT_TEXT_COLOR
        };
        let gi = ctx.gs.snap.game_info_obj;
        let flags_game = gi.is_some_and(|g| g.game_flags & GAMEFLAG_FLAGS != 0);
        let skin = &ctx.gs.game_skin;

        // render victim name
        if m.victim_text_container_index.valid() {
            x -= text
                .bounding_box_text_container(&m.victim_text_container_index)
                .w;
            text.render_text_container_at(
                gfx,
                &m.victim_text_container_index,
                text_color,
                DEFAULT_TEXT_OUTLINE_COLOR,
                x,
                y + (ROW_HEIGHT - FONT_SIZE) / 2.0,
            );
        }

        // render victim flag
        x -= 24.0;
        if flags_game && (m.mode_special & 1) != 0 {
            let quad_offset;
            if m.victim_ids[0] == m.flag_carrier_blue {
                gfx.texture_set(skin.sprite_flag_blue);
                quad_offset = 0;
            } else {
                gfx.texture_set(skin.sprite_flag_red);
                quad_offset = 1;
            }
            gfx.render_quad_container_as_sprite(
                self.sprite_quad_container_index,
                quad_offset,
                x,
                y - 16.0,
                1.0,
                1.0,
            );
        }

        // render victim tees
        for j in (0..m.team_size).rev() {
            Self::render_tee(
                ctx,
                gfx,
                &m.victim_managed_tee_render_infos[j],
                GVec2::new(x, y + ROW_HEIGHT / 2.0),
                EMOTE_PAIN,
                GVec2::new(-1.0, 0.0),
            );
            x -= 44.0;
        }

        // render weapon
        x -= 32.0;
        if m.weapon >= 0 {
            gfx.texture_set(skin.sprite_weapons[m.weapon as usize]);
            gfx.render_quad_container_as_sprite(
                self.sprite_quad_container_index,
                4 + m.weapon,
                x,
                y + 28.0,
                1.0,
                1.0,
            );
        }
        x -= 52.0;

        // render killer (only if different from victim)
        if m.victim_ids[0] != m.killer_id {
            // render killer flag
            if flags_game && (m.mode_special & 2) != 0 {
                let quad_offset;
                if m.killer_id == m.flag_carrier_blue {
                    gfx.texture_set(skin.sprite_flag_blue);
                    quad_offset = 2;
                } else {
                    gfx.texture_set(skin.sprite_flag_red);
                    quad_offset = 3;
                }
                gfx.render_quad_container_as_sprite(
                    self.sprite_quad_container_index,
                    quad_offset,
                    x - 56.0,
                    y - 16.0,
                    1.0,
                    1.0,
                );
            }

            // render killer tee
            x -= 24.0;
            if m.killer_managed_tee_render_info.is_some() {
                Self::render_tee(
                    ctx,
                    gfx,
                    &m.killer_managed_tee_render_info,
                    GVec2::new(x, y + ROW_HEIGHT / 2.0),
                    EMOTE_ANGRY,
                    GVec2::new(1.0, 0.0),
                );
            }
            x -= 32.0;

            // render killer name
            if m.killer_text_container_index.valid() {
                x -= text
                    .bounding_box_text_container(&m.killer_text_container_index)
                    .w;
                text.render_text_container_at(
                    gfx,
                    &m.killer_text_container_index,
                    text_color,
                    DEFAULT_TEXT_OUTLINE_COLOR,
                    x,
                    y + (ROW_HEIGHT - FONT_SIZE) / 2.0,
                );
            }
        }
    }

    /// `RenderFinishMsg`.
    fn render_finish_msg(
        &self,
        ctx: &Ctx<'_>,
        gfx: &mut Graphics,
        text: &mut TextRender,
        m: &InfoMsg,
        mut x: f32,
        y: f32,
    ) {
        // render time diff
        if m.diff_text_container_index.valid() {
            x -= text
                .bounding_box_text_container(&m.diff_text_container_index)
                .w;
            text.render_text_container_at(
                gfx,
                &m.diff_text_container_index,
                DEFAULT_TEXT_COLOR,
                DEFAULT_TEXT_OUTLINE_COLOR,
                x,
                y + (ROW_HEIGHT - FONT_SIZE) / 2.0,
            );
        }

        // render time
        if m.time_text_container_index.valid() {
            x -= text
                .bounding_box_text_container(&m.time_text_container_index)
                .w;
            text.render_text_container_at(
                gfx,
                &m.time_text_container_index,
                DEFAULT_TEXT_COLOR,
                DEFAULT_TEXT_OUTLINE_COLOR,
                x,
                y + (ROW_HEIGHT - FONT_SIZE) / 2.0,
            );
        }

        // render flag
        x -= RACE_FLAG_SIZE;
        let race_flag = ctx
            .gs
            .image_textures
            .get(IMAGE_RACEFLAG as usize)
            .copied()
            .unwrap_or_default();
        gfx.texture_set(race_flag);
        gfx.render_quad_container_as_sprite(
            self.sprite_quad_container_index,
            self.quad_offset_race_flag,
            x,
            y,
            1.0,
            1.0,
        );

        // render victim name
        if m.victim_text_container_index.valid() {
            x -= text
                .bounding_box_text_container(&m.victim_text_container_index)
                .w;
            let text_color = if m.victim_dd_team != 0 {
                let c = crate::gameclient::get_dd_team_color(m.victim_dd_team, 0.75);
                ColorRgba::new(c.x, c.y, c.z, c.a)
            } else {
                DEFAULT_TEXT_COLOR
            };
            text.render_text_container_at(
                gfx,
                &m.victim_text_container_index,
                text_color,
                DEFAULT_TEXT_OUTLINE_COLOR,
                x,
                y + (ROW_HEIGHT - FONT_SIZE) / 2.0,
            );
        }

        // render victim tee
        x -= 24.0;
        let emote = if m.record_personal {
            EMOTE_HAPPY
        } else {
            EMOTE_NORMAL
        };
        Self::render_tee(
            ctx,
            gfx,
            &m.victim_managed_tee_render_infos[0],
            GVec2::new(x, y + ROW_HEIGHT / 2.0),
            emote,
            GVec2::new(-1.0, 0.0),
        );
    }
}

impl Component for InfoMessages {
    crate::component_any!();

    fn on_window_resize(&mut self, ctx: &mut Ctx<'_>) {
        let mut gfx = ctx.media.graphics.borrow_mut();
        let text_rc = ctx.media.text.clone();
        let mut text = text_rc.as_ref().map(|t| t.borrow_mut());
        for m in &mut self.info_msgs {
            Self::delete_text_containers(text.as_deref_mut(), &mut gfx, m);
        }
    }

    fn on_reset(&mut self, ctx: &mut Ctx<'_>) {
        self.info_msg_current = 0;
        let mut gfx = ctx.media.graphics.borrow_mut();
        let text_rc = ctx.media.text.clone();
        let mut text = text_rc.as_ref().map(|t| t.borrow_mut());
        for m in &mut self.info_msgs {
            Self::reset_message(text.as_deref_mut(), &mut gfx, m);
        }
    }

    fn on_init(&mut self, ctx: &mut Ctx<'_>) {
        let mut gfx = ctx.media.graphics.borrow_mut();
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
        let idx = gfx.create_quad_container(false);
        self.sprite_quad_container_index = idx;

        gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
        gfx.quad_container_add_sprite_rect(idx, 0.0, 0.0, 28.0, 56.0);
        gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
        gfx.quad_container_add_sprite_rect(idx, 0.0, 0.0, 28.0, 56.0);

        gfx.quads_set_subset(1.0, 0.0, 0.0, 1.0);
        gfx.quad_container_add_sprite_rect(idx, 0.0, 0.0, 28.0, 56.0);
        gfx.quads_set_subset(1.0, 0.0, 0.0, 1.0);
        gfx.quad_container_add_sprite_rect(idx, 0.0, 0.0, 28.0, 56.0);

        for i in 0..NUM_WEAPONS as usize {
            gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
            let s = Graphics::sprite_scale_of(DATA.weapons.id[i].sprite_body);
            gfx.quad_container_add_sprite_wh(idx, 96.0 * s.x, 96.0 * s.y);
        }

        gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
        self.quad_offset_race_flag =
            gfx.quad_container_add_sprite_rect(idx, 0.0, 0.0, RACE_FLAG_SIZE, RACE_FLAG_SIZE);

        gfx.quad_container_upload(idx);
    }

    fn on_message(&mut self, ctx: &mut Ctx<'_>, msg: &NetMsg) {
        if ctx.gs.suppress_events {
            return;
        }
        match msg {
            NetMsg::SvKillMsgTeam(m) => self.on_team_kill_message(ctx, m),
            NetMsg::SvKillMsg(m) => self.on_kill_message(ctx, m),
            NetMsg::SvRaceFinish(m) => self.on_race_finish_message(ctx, m),
            _ => {}
        }
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let st = ctx.client.state();
        if st != ClientState::Online && st != ClientState::DemoPlayback {
            return;
        }
        let Some(text_rc) = ctx.media.text.clone() else {
            return;
        };
        let gfx_rc = ctx.media.graphics.clone();
        let mut gfx = gfx_rc.borrow_mut();
        let mut text = text_rc.borrow_mut();
        let (gfx, text) = (&mut *gfx, &mut *text);

        let height = 1.5 * 400.0 * 3.0;
        let width = height * gfx.screen_aspect();

        gfx.map_screen_to_size(width, height);
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);

        let cfg = ctx.config();
        let mut show_fps = cfg.cl_showfps;
        if renet_video::is_current() {
            show_fps = 0;
        }
        let start_x = width - 10.0;
        let start_y = 30.0
            + if show_fps != 0 { 100.0 } else { 0.0 }
            + if cfg.cl_showpred != 0 && st != ClientState::DemoPlayback {
                100.0
            } else {
                0.0
            };

        let tick = ctx.client.game_tick(ctx.dummy());
        let tick_speed = ctx.client.game_tick_speed();
        let mut y = start_y;
        for i in 1..=MAX_INFOMSGS {
            let idx = (self.info_msg_current + i) % MAX_INFOMSGS;
            if self.info_msgs[idx].tick == -1 {
                continue;
            }
            if tick > self.info_msgs[idx].tick + tick_speed * 10 {
                Self::reset_message(Some(text), gfx, &mut self.info_msgs[idx]);
                continue;
            }

            Self::create_text_containers_if_not_created(ctx, text, gfx, &mut self.info_msgs[idx]);

            let m = self.info_msgs[idx].clone();
            if m.ty == Type::Kill && cfg.cl_showkillmessages != 0 {
                self.render_kill_msg(ctx, gfx, text, &m, start_x, y);
                y += ROW_HEIGHT;
            } else if m.ty == Type::Finish && cfg.cl_show_finish_messages != 0 {
                self.render_finish_msg(ctx, gfx, text, &m, start_x, y);
                y += ROW_HEIGHT;
            }
        }
    }
}
