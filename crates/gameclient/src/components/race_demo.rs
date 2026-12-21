//! `CRaceDemo` (`components/race_demo.cpp`): automatic recording of race
//! demos (`cl_auto_race_record`).

use std::time::{Duration, Instant};

use renet_client::ClientState;
use renet_engine::storage::TYPE_SAVE;
use renet_game::vmath::Vec2;
use renet_protocol::game::*;
use renet_protocol::system::MAX_CLIENTS;

use crate::component::{Component, Ctx};
use crate::race::RaceHelper;
use crate::snapshot::MAX_NAME_LENGTH;
use crate::util::{str_copy, str_isnum, str_sanitize_filename};

/// `ms_pRaceDemoDir`.
pub const RACE_DEMO_DIR: &str = "demos/auto/race";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RaceState {
    None,
    Idle,
    Prepare,
    Started,
    Finished,
}

/// `CRaceDemo`.
pub struct RaceDemo {
    pub race_state: RaceState,
    pub race_start_tick: i32,
    pub record_stop_tick: i32,
    pub time: i32,
    pub allow_restart: bool,
    pub tmp_filename: String,
    /// The function-level `static int s_LastRaceTick` of `OnNewSnapshot`.
    last_race_tick: i32,
    race_demos_load_start_time: Option<Instant>,
}

impl Default for RaceDemo {
    fn default() -> Self {
        RaceDemo {
            race_state: RaceState::None,
            race_start_tick: -1,
            record_stop_tick: -1,
            time: 0,
            allow_restart: false,
            tmp_filename: String::new(),
            last_race_tick: -1,
            race_demos_load_start_time: None,
        }
    }
}

impl RaceDemo {
    /// `GetPath(pBuf, Size, Time)`.
    pub fn get_path(ctx: &Ctx<'_>, time: i32) -> String {
        let map = ctx.client.map().base_name().to_owned();
        let player_name = str_sanitize_filename(&str_copy(
            ctx.client.player_name(),
            MAX_NAME_LENGTH as usize,
        ));
        let s = if time < 0 {
            format!("{RACE_DEMO_DIR}/{map}_tmp_{}.demo", std::process::id())
        } else if ctx.config().cl_demo_name != 0 {
            format!(
                "{RACE_DEMO_DIR}/{map}_{}.{:03}_{player_name}.demo",
                time / 1000,
                time % 1000
            )
        } else {
            format!(
                "{RACE_DEMO_DIR}/{map}_{}.{:03}.demo",
                time / 1000,
                time % 1000
            )
        };
        str_copy(&s, 512)
    }

    /// `StopRecord(Time)`.
    pub fn stop_record(&mut self, ctx: &mut Ctx<'_>, time: i32) {
        if ctx.client.race_record_is_recording() {
            ctx.client.race_record_stop();
        }
        if !self.tmp_filename.is_empty() {
            let storage = ctx.client.storage.clone();
            if time > 0 && self.check_demo(ctx, time) {
                // save file
                let new_filename = Self::get_path(ctx, self.time);
                storage.rename_file(&self.tmp_filename, &new_filename, TYPE_SAVE);
            } else {
                // no new record
                storage.remove_file(&self.tmp_filename, TYPE_SAVE);
            }
            self.tmp_filename.clear();
        }
        self.time = 0;
        self.race_state = RaceState::None;
        self.race_start_tick = -1;
        self.record_stop_tick = -1;
    }

    /// `CheckDemo(Time)`: whether `time` beats every saved demo of the map
    /// (the slower ones are deleted).
    pub fn check_demo(&mut self, ctx: &mut Ctx<'_>, time: i32) -> bool {
        let map = ctx.client.map().base_name().to_owned();
        let demo_name = ctx.config().cl_demo_name != 0;
        let player_name = str_sanitize_filename(&str_copy(
            ctx.client.player_name(),
            MAX_NAME_LENGTH as usize,
        ));
        self.race_demos_load_start_time = Some(Instant::now());
        let mut demos: Vec<(String, i32)> = Vec::new();
        let storage = ctx.client.storage.clone();
        let mut render_loading = 0;
        storage.list_directory_info(TYPE_SAVE, RACE_DEMO_DIR, &mut |info, is_dir, _ty| {
            let name = info.name.as_bytes();
            let map_len = map.len();
            if is_dir
                || !info.name.ends_with(".demo")
                || !info.name.starts_with(&map)
                || name.get(map_len) != Some(&b'_')
            {
                return false;
            }
            // str_truncate(Item.m_aName, 128, pName, len - 5)
            let item_name = str_copy(&info.name[..info.name.len() - 5], 128);
            let ib = item_name.as_bytes();
            let t = (map_len + 1).min(ib.len());
            let mut tend = t;
            while tend < ib.len() && (str_isnum(ib[tend]) || matches!(ib[tend], b' ' | b'.' | b','))
            {
                tend += 1;
            }
            if demo_name {
                if ib.get(tend) != Some(&b'_') || ib[tend + 1..] != *player_name.as_bytes() {
                    return false;
                }
            } else if tend < ib.len() {
                return false;
            }
            let item_time = RaceHelper::time_from_seconds_str(&ib[t..]);
            if item_time > 0 {
                demos.push((item_name.clone(), item_time));
            }
            if self
                .race_demos_load_start_time
                .is_some_and(|s| s.elapsed() > Duration::from_millis(500))
            {
                render_loading += 1;
            }
            false
        });
        let caption = crate::localization::localize("Loading race demo files");
        for _ in 0..render_loading {
            crate::with_slot!(ctx, menus, |m, cx| m.render_loading(cx, &caption, "", 0));
        }

        // loop through demo files
        for (name, demo_time) in demos {
            if time >= demo_time {
                // found a better demo
                return false;
            }
            // delete old demo
            storage.remove_file(&format!("{RACE_DEMO_DIR}/{name}.demo"), TYPE_SAVE);
        }
        true
    }
}

impl Component for RaceDemo {
    crate::component_any!();

    fn on_state_change(&mut self, ctx: &mut Ctx<'_>, _new: ClientState, old: ClientState) {
        if old == ClientState::Online {
            self.stop_record(ctx, -1);
        }
    }

    fn on_new_snapshot(&mut self, ctx: &mut Ctx<'_>) {
        if !ctx.gs.game_info.race
            || ctx.config().cl_auto_race_record == 0
            || ctx.client.state() != ClientState::Online
        {
            return;
        }
        let Some(game_info) = ctx.gs.snap.game_info_obj else {
            return;
        };
        if ctx.gs.snap.spec_info.active {
            return;
        }
        let (Some(cur), Some(prev)) = (
            ctx.gs.snap.local_character().copied(),
            ctx.gs.snap.local_prev_character().copied(),
        ) else {
            return;
        };

        let d = ctx.dummy();
        let game_tick = ctx.client.game_tick(d);
        let tick_speed = ctx.client.game_tick_speed();
        let race_flag = game_info.game_state_flags & GAMESTATEFLAG_RACETIME != 0;
        let server_control = race_flag && ctx.config().cl_race_record_server_control != 0;
        let race_tick = game_info.warmup_timer.wrapping_neg();

        // start the demo
        let force_start = server_control
            && self.last_race_tick != race_tick
            && game_tick - race_tick < tick_speed;
        let allow_restart = (self.allow_restart || force_start)
            && self.race_start_tick + 10 * tick_speed < game_tick;
        if self.race_state == RaceState::Idle
            || self.race_state == RaceState::Prepare
            || (self.race_state == RaceState::Started && allow_restart)
        {
            let prev_pos = Vec2::new(prev.character_core.x as f32, prev.character_core.y as f32);
            let pos = Vec2::new(cur.character_core.x as f32, cur.character_core.y as f32);
            let local = ctx.gs.snap.local_client_id;
            let local_team = if local >= 0 {
                ctx.gs.clients[local as usize].team
            } else {
                0
            };
            if force_start
                || (!server_control
                    && ctx.gs.race_helper.is_start(
                        &ctx.gs.collision,
                        ctx.gs.game_info.flag_starts_race,
                        local_team,
                        prev_pos,
                        pos,
                    ))
            {
                if self.race_state == RaceState::Started {
                    ctx.client.race_record_stop();
                }
                if self.race_state != RaceState::Prepare {
                    // start recording again
                    self.tmp_filename = Self::get_path(ctx, -1);
                    let f = self.tmp_filename.clone();
                    ctx.client.race_record_start(&f);
                }
                self.race_start_tick = game_tick;
                self.race_state = RaceState::Started;
            }
        }

        // start recording before the player passes the start line, so we
        // can see some preparation steps
        if self.race_state == RaceState::None {
            self.tmp_filename = Self::get_path(ctx, -1);
            let f = self.tmp_filename.clone();
            ctx.client.race_record_start(&f);
            self.race_start_tick = game_tick;
            self.race_state = RaceState::Prepare;
        }

        // stop recording if the player did not pass the start line after 20
        // seconds
        if self.race_state == RaceState::Prepare
            && game_tick - self.race_start_tick >= tick_speed * 20
        {
            self.stop_record(ctx, -1);
            self.race_state = RaceState::Idle;
        }

        // stop the demo
        if self.race_state == RaceState::Finished && self.record_stop_tick <= game_tick {
            let t = self.time;
            self.stop_record(ctx, t);
        }

        self.last_race_tick = if race_flag { race_tick } else { -1 };
    }

    fn on_reset(&mut self, ctx: &mut Ctx<'_>) {
        self.stop_record(ctx, -1);
    }

    fn on_shutdown(&mut self, ctx: &mut Ctx<'_>) {
        self.stop_record(ctx, -1);
    }

    fn on_message(&mut self, ctx: &mut Ctx<'_>, msg: &NetMsg) {
        let local = ctx.gs.snap.local_client_id;
        match msg {
            NetMsg::SvKillMsg(m) => {
                if m.victim == local {
                    let t = self.time;
                    self.stop_record(ctx, t);
                }
            }
            NetMsg::SvKillMsgTeam(m) => {
                for i in 0..MAX_CLIENTS {
                    if ctx.gs.teams.team(i) == m.team && i == local {
                        let t = self.time;
                        self.stop_record(ctx, t);
                    }
                }
            }
            NetMsg::SvChat(m) => {
                if m.client_id == -1 && self.race_state == RaceState::Started {
                    let (time, name) = RaceHelper::time_from_finish_message(
                        m.message.as_bytes(),
                        MAX_NAME_LENGTH as usize,
                    );
                    if time > 0
                        && local >= 0
                        && name == ctx.gs.clients[local as usize].name.as_bytes()
                    {
                        self.race_state = RaceState::Finished;
                        self.record_stop_tick =
                            ctx.client.game_tick(ctx.dummy()) + ctx.client.game_tick_speed();
                        self.time = time;
                    }
                }
            }
            NetMsg::SvRaceFinish(m) => {
                if self.race_state == RaceState::Started && m.client_id == local {
                    self.race_state = RaceState::Finished;
                    self.record_stop_tick =
                        ctx.client.game_tick(ctx.dummy()) + ctx.client.game_tick_speed();
                    self.time = m.time;
                }
            }
            _ => {}
        }
    }

    fn on_map_load(&mut self, _ctx: &mut Ctx<'_>) {
        self.allow_restart = false;
    }
}
