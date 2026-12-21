//! `CStatboard` (`components/statboard.cpp`): the stats of the round
//! (frags, deaths, sprees, weapons, flags), the automatic statboard
//! screenshot and CSV.

use std::io::Write;

use renet_client::ClientState;
use renet_console::CFGFLAG_CLIENT;
use renet_graphics::{ColorRgba, Corners, Graphics, Vec2 as GVec2};
use renet_protocol::data::{DATA, SPRITE_FLAG_RED};
use renet_protocol::game::*;
use renet_text::{TEXTFLAG_STOP_AT_END, TextCursor};

use crate::component::{Component, ComponentId, Ctx};
use crate::gameclient::is_team_play;
use crate::localization::localize;

const MAX_CLIENTS: usize = renet_protocol::system::MAX_CLIENTS as usize;
const VANILLA_MAX_CLIENTS: usize = 16;
const MAX_NAME_LENGTH: usize = renet_protocol::system::MAX_NAME_LENGTH as usize;

/// `printf("%.Nf", v)` for the cases where Rust's formatting differs
/// (glibc prints the sign of a NaN and lowercase `nan`/`inf`).
fn c_float(v: f32, precision: usize) -> String {
    if v.is_nan() {
        if v.is_sign_negative() {
            "-nan".to_owned()
        } else {
            "nan".to_owned()
        }
    } else if v.is_infinite() {
        if v < 0.0 {
            "-inf".to_owned()
        } else {
            "inf".to_owned()
        }
    } else {
        format!("{:.*}", precision, v as f64)
    }
}

/// `str_append` into a buffer of `size` bytes.
fn str_append(dst: &mut String, src: &str, size: usize) {
    let room = size.saturating_sub(dst.len());
    dst.push_str(&renet_console::cstr::copy_trunc_str(src, room));
}

/// `CStatboard`.
pub struct Statboard {
    active: bool,
    screenshot_taken: bool,
    screenshot_time: i64,
}

impl Default for Statboard {
    fn default() -> Self {
        Self::new()
    }
}

impl Statboard {
    pub fn new() -> Self {
        Statboard {
            active: false,
            screenshot_taken: false,
            screenshot_time: -1,
        }
    }

    /// `IsActive()`.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// The red/DM players, then the blue ones in team play, by score
    /// (`apPlayers` of `RenderGlobalStats` and `FormatStats`).
    fn sorted_players(ctx: &Ctx<'_>) -> Vec<NetObjPlayerInfo> {
        let mut players = Vec::new();
        // sort red or dm players by score
        for info in ctx.gs.snap.info_by_score.iter().flatten() {
            let cid = info.client_id as usize;
            if !ctx.gs.stats[cid].is_active() || ctx.gs.clients[cid].team != TEAM_RED {
                continue;
            }
            players.push(*info);
        }

        // sort blue players by score after
        if is_team_play(ctx.gs) {
            for info in ctx.gs.snap.info_by_score.iter().flatten() {
                let cid = info.client_id as usize;
                if !ctx.gs.stats[cid].is_active() || ctx.gs.clients[cid].team != TEAM_BLUE {
                    continue;
                }
                players.push(*info);
            }
        }
        players
    }

    /// `RenderGlobalStats()`.
    fn render_global_stats(&mut self, ctx: &mut Ctx<'_>) {
        let screen_aspect = ctx.media.graphics.borrow().screen_aspect();
        let statboard_width = 400.0 * 3.0 * screen_aspect;
        let statboard_height = 400.0 * 3.0;
        let mut statboard_content_width = 260.0;
        let statboard_content_height = 750.0;

        let players = Self::sorted_players(ctx);
        let num_players = players.len();

        // Dirty hack. Do not show scoreboard if there are more than 32 players
        // remove as soon as support of more than 32 players is required
        if num_players > 32 {
            return;
        }

        //clear motd if it is active
        if ctx.comps.motd().is_active() {
            ctx.with_component(ComponentId::Motd, |c, ctx| {
                c.as_any_mut()
                    .downcast_mut::<crate::components::motd::Motd>()
                    .expect("motd")
                    .clear(ctx);
            });
        }

        let game_with_flags = ctx
            .gs
            .snap
            .game_info_obj
            .is_some_and(|g| g.game_flags & GAMEFLAG_FLAGS != 0);

        statboard_content_width += (7 * 85 + 95) as f32; // Suicides 95; other labels 85

        if game_with_flags {
            statboard_content_width += 150.0; // Grabs & Flags
        }

        let mut display_weapon = [false; NUM_WEAPONS as usize];
        for p in &players {
            let stats = &ctx.gs.stats[p.client_id as usize];
            for j in 0..NUM_WEAPONS as usize {
                display_weapon[j] =
                    display_weapon[j] || stats.frags_with[j] != 0 || stats.deaths_from[j] != 0;
            }
        }
        for &d in &display_weapon {
            if d {
                statboard_content_width += 80.0;
            }
        }

        let x = statboard_width / 2.0 - statboard_content_width / 2.0;
        let mut y = 200.0;

        let Some(text_rc) = ctx.media.text.clone() else {
            return;
        };
        let gfx_rc = ctx.media.graphics.clone();
        let mut gfx = gfx_rc.borrow_mut();
        let mut text = text_rc.borrow_mut();
        let gfx: &mut Graphics = &mut gfx;

        gfx.map_screen_to_size(statboard_width, statboard_height);

        gfx.draw_rect(
            x - 10.0,
            y - 10.0,
            statboard_content_width,
            statboard_content_height,
            ColorRgba::new(0.0, 0.0, 0.0, 0.5),
            Corners::ALL,
            17.0,
        );

        let mut px: i32 = 325;

        text.text(gfx, x + 10.0, y - 5.0, 22.0, &localize("Name"), -1.0);
        let headers = [
            localize("Frags"),
            localize("Deaths"),
            localize("Suicides"),
            localize("Ratio"),
            localize("Net"),
            localize("FPM"),
            localize("Spree"),
            localize("Best"),
            localize("Grabs"),
        ];
        for (i, header) in headers.iter().enumerate() {
            if i == 2 {
                px += 10; // Suicides
            }
            if i == 8 && !game_with_flags {
                // Don't draw "Grabs" in game with no flag
                continue;
            }
            let text_width = text.text_width(gfx, 22.0, header, None, -1.0, 0);
            text.text(gfx, x + px as f32 - text_width, y - 5.0, 22.0, header, -1.0);
            px += 85;
        }

        px -= 40;
        for i in 0..NUM_WEAPONS as usize {
            if !display_weapon[i] {
                continue;
            }
            let spec = &DATA.weapons.id[i];
            let scale = Graphics::sprite_scale_of(spec.sprite_body);
            gfx.texture_set(ctx.gs.game_skin.sprite_weapons[i]);
            gfx.quads_begin();
            if i == 0 {
                gfx.draw_sprite_scaled(
                    x + px as f32,
                    y + 10.0,
                    spec.visual_size as f32 * 0.8 * scale.x,
                    spec.visual_size as f32 * 0.8 * scale.y,
                );
            } else {
                gfx.draw_sprite_scaled(
                    x + px as f32,
                    y + 10.0,
                    spec.visual_size as f32 * scale.x,
                    spec.visual_size as f32 * scale.y,
                );
            }
            px += 80;
            gfx.quads_end();
        }

        if game_with_flags {
            gfx.texture_set(ctx.gs.game_skin.sprite_flag_red);
            let scale = Graphics::sprite_scale(SPRITE_FLAG_RED);
            gfx.quads_begin();
            gfx.quads_set_rotation(0.78);
            gfx.draw_sprite_scaled(x + px as f32, y + 15.0, 48.0 * scale.x, 48.0 * scale.y);
            gfx.quads_end();
        }

        y += 29.0;

        let mut font_size = 24.0;
        let mut line_height = 50.0;
        let mut tee_sizemod = 0.8;
        let mut content_line_offset = line_height * 0.05;

        if num_players > 16 {
            font_size = 20.0;
            line_height = 22.0;
            tee_sizemod = 0.34;
            content_line_offset = 0.0;
        } else if num_players > 14 {
            font_size = 24.0;
            line_height = 40.0;
            tee_sizemod = 0.7;
        }

        let render_config = crate::components::map_layers::render_config(ctx);
        let game_tick = ctx.client.game_tick(ctx.dummy());
        let tick_speed = ctx.client.game_tick_speed();

        for info in &players {
            let stats = ctx.gs.stats[info.client_id as usize];

            if ctx.gs.snap.local_client_id == info.client_id
                || (ctx.gs.snap.spec_info.active
                    && info.client_id == ctx.gs.snap.spec_info.spectator_id)
            {
                // background so it's easy to find the local player
                gfx.draw_rect(
                    x - 10.0,
                    y + content_line_offset / 2.0,
                    statboard_content_width,
                    line_height - content_line_offset,
                    ColorRgba::new(1.0, 1.0, 1.0, 0.25),
                    Corners::NONE,
                    0.0,
                );
            }

            let mut tee_info = ctx.gs.clients[info.client_id as usize].render_info.clone();
            tee_info.size *= tee_sizemod;

            {
                let rt = ctx.media.render_tools.borrow();
                let rt = rt.as_ref().expect("render tools not initialized");
                rt.render_idle_tee_at_center(
                    gfx,
                    &render_config,
                    &tee_info,
                    GVec2::new(x + tee_info.size / 2.0, y + line_height / 2.0),
                    EMOTE_NORMAL,
                    GVec2::new(1.0, 0.0),
                    1.0,
                );
            }

            let mut cursor = TextCursor::default();
            cursor.set_position(GVec2::new(
                x + 64.0,
                y + (line_height * 0.95 - font_size) / 2.0,
            ));
            cursor.font_size = font_size;
            cursor.flags |= TEXTFLAG_STOP_AT_END;
            cursor.line_width = 220.0;
            text.text_ex(
                gfx,
                &mut cursor,
                &ctx.gs.clients[info.client_id as usize].name,
                None,
            );

            let text_y = y + (line_height * 0.95 - font_size) / 2.0;
            let right =
                |text: &mut renet_text::TextRender, gfx: &mut Graphics, s: &str, px: i32| {
                    let text_width = text.text_width(gfx, font_size, s, None, -1.0, 0);
                    text.text(gfx, x - text_width + px as f32, text_y, font_size, s, -1.0);
                };

            px = 325;

            // FRAGS
            right(&mut text, gfx, &stats.frags.to_string(), px);
            px += 85;
            // DEATHS
            right(&mut text, gfx, &stats.deaths.to_string(), px);
            px += 85;
            // SUICIDES
            px += 10;
            right(&mut text, gfx, &stats.suicides.to_string(), px);
            px += 85;
            // RATIO
            let ratio = if stats.deaths == 0 {
                "--".to_owned()
            } else {
                c_float(stats.frags as f32 / stats.deaths as f32, 2)
            };
            right(&mut text, gfx, &ratio, px);
            px += 85;
            // NET
            right(
                &mut text,
                gfx,
                &format!("{:+}", stats.frags - stats.deaths),
                px,
            );
            px += 85;
            // FPM
            let fpm = stats.get_fpm(game_tick, tick_speed);
            right(&mut text, gfx, &c_float(fpm, 1), px);
            px += 85;
            // SPREE
            right(&mut text, gfx, &stats.current_spree.to_string(), px);
            px += 85;
            // BEST SPREE
            right(&mut text, gfx, &stats.best_spree.to_string(), px);
            px += 85;
            // GRABS
            if game_with_flags {
                right(&mut text, gfx, &stats.flag_grabs.to_string(), px);
                px += 85;
            }
            // WEAPONS
            px -= 40;
            for i in 0..NUM_WEAPONS as usize {
                if !display_weapon[i] {
                    continue;
                }

                let s = format!("{}/{}", stats.frags_with[i], stats.deaths_from[i]);
                let text_width = text.text_width(gfx, font_size, &s, None, -1.0, 0);
                text.text(
                    gfx,
                    x + px as f32 - text_width / 2.0,
                    text_y,
                    font_size,
                    &s,
                    -1.0,
                );
                px += 80;
            }
            // FLAGS
            if game_with_flags {
                right(&mut text, gfx, &stats.flag_captures.to_string(), px);
            }
            y += line_height;
        }
    }

    /// `AutoStatScreenshot()`.
    fn auto_stat_screenshot(ctx: &mut Ctx<'_>) {
        if ctx.client.state() != ClientState::DemoPlayback {
            ctx.client.auto_stat_screenshot_start();
        }
    }

    /// `AutoStatCSV()`.
    fn auto_stat_csv(ctx: &mut Ctx<'_>) {
        if ctx.client.state() != ClientState::DemoPlayback {
            let date = renet_client::util::str_timestamp();
            let filename = format!("screenshots/auto/stats_{date}.csv");
            let storage = ctx.client.storage.clone();
            if let Some((mut file, _)) = storage.open_file(
                &filename,
                renet_engine::storage::IOFLAG_WRITE,
                renet_engine::storage::TYPE_SAVE,
            ) {
                let stats = Self::format_stats(ctx, 1024 * (VANILLA_MAX_CLIENTS + 1));
                let _ = file.write_all(stats.as_bytes());
            }

            ctx.client.auto_csv_start();
        }
    }

    /// `ReplaceCommata(pStr)`.
    fn replace_commata(s: &str) -> String {
        if !s.contains(',') {
            return s.to_owned();
        }
        // the original walks the first 64 bytes; every string passed here
        // is shorter (names, clans, server info fields)
        let s = &s.as_bytes()[..s.len().min(64)];
        let mut out = Vec::with_capacity(s.len() + 8);
        for &c in s {
            if c == b',' {
                out.extend_from_slice(b"%2C");
            } else {
                out.push(c);
            }
        }
        String::from_utf8_lossy(&out).into_owned()
    }

    /// `FormatStats(pDest, DestSize)`.
    fn format_stats(ctx: &Ctx<'_>, dest_size: usize) -> String {
        // server stats
        let info = ctx.client.server_info();
        let server_stats = renet_console::cstr::copy_trunc_str(
            &format!(
                "Servername,Game-type,Map\n{},{},{}",
                Self::replace_commata(&info.name),
                Self::replace_commata(&info.game_type),
                Self::replace_commata(&info.map)
            ),
            1024,
        );

        // player stats

        // sort players
        let players = Self::sorted_players(ctx);

        const PLAYER_STATS_SIZE: usize = 1024 * VANILLA_MAX_CLIENTS;
        let mut player_stats = String::from(
            "Local-player,Team,Name,Clan,Score,Frags,Deaths,Suicides,F/D-ratio,Net,FPM,Spree,Best,Hammer-F/D,Gun-F/D,Shotgun-F/D,Grenade-F/D,Laser-F/D,Ninja-F/D,GameWithFlags,Flag-grabs,Flag-captures\n",
        );
        let game_tick = ctx.client.game_tick(ctx.dummy());
        let tick_speed = ctx.client.game_tick_speed();
        for info in &players {
            let stats = &ctx.gs.stats[info.client_id as usize];

            // Pre-formatting

            // Weapons frags/deaths
            let weapon_fd = (0..NUM_WEAPONS as usize)
                .map(|j| format!("{}/{}", stats.frags_with[j], stats.deaths_from[j]))
                .collect::<Vec<_>>()
                .join(",");

            // Frag/Death ratio
            let kill_ratio = if stats.deaths != 0 {
                stats.frags as f32 / stats.deaths as f32
            } else {
                0.0
            };

            // Local player
            let local_player = ctx.gs.snap.local_client_id == info.client_id
                || (ctx.gs.snap.spec_info.active
                    && info.client_id == ctx.gs.snap.spec_info.spectator_id);

            // Game with flags
            let game_with_flags = ctx
                .gs
                .snap
                .game_info_obj
                .is_some_and(|g| g.game_flags & GAMEFLAG_FLAGS != 0);

            let client = &ctx.gs.clients[info.client_id as usize];
            let buf = format!(
                "{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}\n",
                local_player as i32,
                client.team,
                Self::replace_commata(&client.name),
                Self::replace_commata(&client.clan),
                info.score.clamp(-999, 999),
                stats.frags,
                stats.deaths,
                stats.suicides,
                c_float(kill_ratio, 2),
                stats.frags - stats.deaths,
                c_float(stats.get_fpm(game_tick, tick_speed), 1),
                stats.current_spree,
                stats.best_spree,
                weapon_fd,
                game_with_flags as i32,
                stats.flag_grabs,
                stats.flag_captures
            );
            let buf = renet_console::cstr::copy_trunc_str(&buf, 1024);

            str_append(&mut player_stats, &buf, PLAYER_STATS_SIZE - 1);
        }

        renet_console::cstr::copy_trunc_str(&format!("{server_stats}\n\n{player_stats}"), dest_size)
    }
}

impl Component for Statboard {
    crate::component_any!();

    fn on_reset(&mut self, ctx: &mut Ctx<'_>) {
        for stat in ctx.gs.stats.iter_mut() {
            stat.reset();
        }
        self.active = false;
        self.screenshot_taken = false;
        self.screenshot_time = -1;
    }

    fn on_release(&mut self, _ctx: &mut Ctx<'_>) {
        self.active = false;
    }

    fn on_console_init(&mut self, ctx: &mut Ctx<'_>) {
        ctx.register("+statboard", "", CFGFLAG_CLIENT, "Show stats", |_c, r| {
            let on = r.get_integer(0) != 0;
            Some(Box::new(move |ctx: &mut Ctx<'_>| {
                ctx.comps.statboard().active = on;
            }))
        });
    }

    fn on_message(&mut self, ctx: &mut Ctx<'_>, msg: &NetMsg) {
        if ctx.gs.suppress_events {
            return;
        }

        match msg {
            NetMsg::SvKillMsg(m) => {
                let stats = &mut ctx.gs.stats;
                let victim = m.victim as usize;
                let killer = m.killer as usize;

                stats[victim].deaths += 1;
                stats[victim].current_spree = 0;
                if m.weapon >= 0 {
                    stats[victim].deaths_from[m.weapon as usize] += 1;
                }
                if m.victim != m.killer {
                    stats[killer].frags += 1;
                    stats[killer].current_spree += 1;

                    if stats[killer].current_spree > stats[killer].best_spree {
                        stats[killer].best_spree = stats[killer].current_spree;
                    }
                    if m.weapon >= 0 {
                        stats[killer].frags_with[m.weapon as usize] += 1;
                    }
                } else {
                    stats[victim].suicides += 1;
                }
            }
            NetMsg::SvKillMsgTeam(m) => {
                for i in 0..MAX_CLIENTS {
                    if ctx.gs.teams.team(i as i32) == m.team {
                        ctx.gs.stats[i].deaths += 1;
                        ctx.gs.stats[i].suicides += 1;
                    }
                }
            }
            NetMsg::SvChat(m) => {
                if m.client_id < 0 {
                    let look_for = "flag was captured by '";
                    if let Some(pos) = m.message.find(look_for) {
                        let p = &m.message[pos + look_for.len()..];
                        let Some(t) = p.rfind('\'') else {
                            return;
                        };
                        if t == 0 {
                            return;
                        }
                        let name = renet_console::cstr::copy_trunc_str(
                            &p[..t],
                            MAX_NAME_LENGTH.min(t + 1),
                        );

                        for i in 0..MAX_CLIENTS {
                            if !ctx.gs.stats[i].is_active() {
                                continue;
                            }

                            if ctx.gs.clients[i].name == name {
                                ctx.gs.stats[i].flag_captures += 1;
                                break;
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let state = ctx.client.state();
        if state != ClientState::Online && state != ClientState::DemoPlayback {
            return;
        }

        let cfg = ctx.config();
        if (cfg.cl_auto_statboard_screenshot != 0 || cfg.cl_auto_csv != 0)
            && state != ClientState::DemoPlayback
        {
            let now = renet_net::time::time_get();
            let freq = renet_net::time::time_freq();
            if self.screenshot_time < 0
                && ctx
                    .gs
                    .snap
                    .game_info_obj
                    .is_some_and(|g| g.game_state_flags & GAMESTATEFLAG_GAMEOVER != 0)
            {
                self.screenshot_time = now + freq * 3;
            }
            if self.screenshot_time > -1 && self.screenshot_time < now {
                self.active = true;
            }
            if !self.screenshot_taken
                && self.screenshot_time > -1
                && self.screenshot_time + freq / 5 < now
            {
                if ctx.config().cl_auto_statboard_screenshot != 0 {
                    Self::auto_stat_screenshot(ctx);
                }
                if ctx.config().cl_auto_csv != 0 {
                    Self::auto_stat_csv(ctx);
                }
                self.screenshot_taken = true;
            }
        }

        if self.is_active() {
            self.render_global_stats(ctx);
        }
    }
}
