//! `CGhost` (`components/ghost.cpp`): recording the local player's race
//! as a ghost file and playing ghosts back.
//!
//! The ghost list of the menus (`CMenus::m_vGhosts` with `GhostlistPopulate`,
//! `GetOwnGhost`, `UpdateOwnGhost`, `DeleteGhostItem` and `SortGhostlist`)
//! lives here, because the ghost component and the ghost page both use it
//! and the component cannot reach the menus while it runs. The "Loading
//! ghost files" screen after 500 ms of listing is not drawn.

use renet_client::ClientState;
use renet_engine::storage::{TYPE_ALL, TYPE_SAVE};
use renet_game::vmath::{Vec2, mix};
use renet_graphics::ColorRgba;
use renet_protocol::game::*;
use renet_protocol::system::MAX_CLIENTS;
use renet_render::render_tools::{SkinDescriptor, TeeRenderInfo};

use crate::component::{Component, Ctx};
use crate::race::RaceHelper;
use crate::snapshot::MAX_NAME_LENGTH;
use crate::state::SharedTeeRenderInfo;
use crate::util::{str_copy, str_sanitize_filename};

/// `ms_pGhostDir`.
pub const GHOST_DIR: &str = "ghosts";

const GHOSTDATA_TYPE_SKIN: i32 = 0;
const GHOSTDATA_TYPE_CHARACTER_NO_TICK: i32 = 1;
const GHOSTDATA_TYPE_CHARACTER: i32 = 2;
const GHOSTDATA_TYPE_START_TICK: i32 = 3;

const MAX_ACTIVE_GHOSTS: usize = 256;

/// `GHOST_SORT_*`.
pub const GHOST_SORT_NONE: i32 = -1;
pub const GHOST_SORT_NAME: i32 = 0;
pub const GHOST_SORT_TIME: i32 = 1;
pub const GHOST_SORT_DATE: i32 = 2;

fn log_ghost(level: &str, msg: &str) {
    if level == "error" {
        log::error!(target: "ghost|color=a59999", "{msg}");
    } else {
        log::info!(target: "ghost|color=a59999", "{msg}");
    }
}

/// `CGhostSkin`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GhostSkin {
    skin: [i32; 6],
    use_custom_color: i32,
    color_body: i32,
    color_feet: i32,
}

impl GhostSkin {
    fn to_bytes(self) -> Vec<u8> {
        let mut ints = self.skin.to_vec();
        ints.extend([self.use_custom_color, self.color_body, self.color_feet]);
        ints_to_bytes(&ints)
    }

    fn from_bytes(b: &[u8]) -> Self {
        let i = bytes_to_ints(b);
        GhostSkin {
            skin: [i[0], i[1], i[2], i[3], i[4], i[5]],
            use_custom_color: i[6],
            color_body: i[7],
            color_feet: i[8],
        }
    }
}

/// `CGhostCharacter` (with `CGhostCharacter_NoTick` as its first 11 ints).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GhostCharacter {
    x: i32,
    y: i32,
    vel_x: i32,
    vel_y: i32,
    angle: i32,
    direction: i32,
    weapon: i32,
    hook_state: i32,
    hook_x: i32,
    hook_y: i32,
    attack_tick: i32,
    tick: i32,
}

impl GhostCharacter {
    fn to_ints(self) -> [i32; 12] {
        [
            self.x,
            self.y,
            self.vel_x,
            self.vel_y,
            self.angle,
            self.direction,
            self.weapon,
            self.hook_state,
            self.hook_x,
            self.hook_y,
            self.attack_tick,
            self.tick,
        ]
    }

    fn to_bytes(self) -> Vec<u8> {
        ints_to_bytes(&self.to_ints())
    }

    /// Reads the first `bytes.len() / 4` fields, keeping the others.
    fn read_bytes(&mut self, bytes: &[u8]) {
        let mut ints = self.to_ints();
        for (i, v) in bytes_to_ints(bytes).into_iter().enumerate() {
            ints[i] = v;
        }
        *self = GhostCharacter {
            x: ints[0],
            y: ints[1],
            vel_x: ints[2],
            vel_y: ints[3],
            angle: ints[4],
            direction: ints[5],
            weapon: ints[6],
            hook_state: ints[7],
            hook_x: ints[8],
            hook_y: ints[9],
            attack_tick: ints[10],
            tick: ints[11],
        };
    }
}

fn ints_to_bytes(ints: &[i32]) -> Vec<u8> {
    ints.iter().flat_map(|i| i.to_ne_bytes()).collect()
}

fn bytes_to_ints(b: &[u8]) -> Vec<i32> {
    b.chunks_exact(4)
        .map(|c| i32::from_ne_bytes([c[0], c[1], c[2], c[3]]))
        .collect()
}

/// `SetGhostSkinData`.
fn set_ghost_skin_data(
    skin: &mut GhostSkin,
    skin_name: &str,
    use_custom_color: i32,
    color_body: i32,
    color_feet: i32,
) {
    renet_map::mapitems::str_to_ints(&mut skin.skin, skin_name.as_bytes());
    skin.use_custom_color = use_custom_color;
    skin.color_body = color_body;
    skin.color_feet = color_feet;
}

/// `GetGhostCharacter`.
fn get_ghost_character(
    ch: &NetObjCharacter,
    ddnet_char: Option<&NetObjDDNetCharacter>,
) -> GhostCharacter {
    let c = &ch.character_core;
    let mut weapon = ch.weapon;
    if let Some(d) = ddnet_char
        && d.freeze_end != 0
    {
        weapon = WEAPON_NINJA;
    }
    GhostCharacter {
        x: c.x,
        y: c.y,
        vel_x: c.vel_x,
        vel_y: 0,
        angle: c.angle,
        direction: c.direction,
        weapon,
        hook_state: c.hook_state,
        hook_x: c.hook_x,
        hook_y: c.hook_y,
        attack_tick: ch.attack_tick,
        tick: c.tick,
    }
}

/// `GetNetObjCharacter`.
fn get_net_obj_character(g: &GhostCharacter) -> NetObjCharacter {
    let mut ch = NetObjCharacter::default();
    ch.character_core.x = g.x;
    ch.character_core.y = g.y;
    ch.character_core.vel_x = g.vel_x;
    ch.character_core.vel_y = 0;
    ch.character_core.angle = g.angle;
    ch.character_core.direction = g.direction;
    ch.weapon = g.weapon;
    ch.character_core.hook_state = g.hook_state;
    ch.character_core.hook_x = g.hook_x;
    ch.character_core.hook_y = g.hook_y;
    ch.attack_tick = g.attack_tick;
    ch.character_core.hooked_player = -1;
    ch.character_core.tick = g.tick;
    ch
}

/// `CGhost::CGhostItem`.
#[derive(Default)]
struct ActiveGhost {
    managed_tee_render_info: Option<SharedTeeRenderInfo>,
    skin: GhostSkin,
    /// `m_Path` (`CGhostPath`).
    path: Vec<GhostCharacter>,
    start_tick: i32,
    player: String,
    playback_pos: i32,
}

impl ActiveGhost {
    fn new() -> Self {
        ActiveGhost {
            start_tick: -1,
            playback_pos: -1,
            ..Default::default()
        }
    }

    fn empty(&self) -> bool {
        self.path.is_empty()
    }

    fn reset(&mut self) {
        self.managed_tee_render_info = None;
        self.path.clear();
        self.start_tick = -1;
        self.playback_pos = -1;
    }
}

/// `CMenus::CGhostItem`.
#[derive(Clone, Debug)]
pub struct GhostListItem {
    pub filename: String,
    pub player: String,
    pub failed: bool,
    pub time: i32,
    pub slot: i32,
    pub own: bool,
    pub date: i64,
    /// The list box item id (the item's address in the original).
    pub id: renet_ui::UiId,
}

impl Default for GhostListItem {
    fn default() -> Self {
        GhostListItem {
            filename: String::new(),
            player: String::new(),
            failed: false,
            time: 0,
            slot: -1,
            own: false,
            date: 0,
            id: renet_ui::UiId::new_unique(),
        }
    }
}

impl GhostListItem {
    pub fn active(&self) -> bool {
        self.slot != -1
    }

    pub fn has_file(&self) -> bool {
        !self.filename.is_empty()
    }
}

/// `CGhost`.
pub struct Ghost {
    active_ghosts: Vec<ActiveGhost>,
    cur_ghost: ActiveGhost,
    tmp_filename: String,
    new_render_tick: i32,
    start_render_tick: i32,
    last_death_tick: i32,
    recording: bool,
    rendering: bool,
    rendering_started_by_server: bool,
    /// `m_AllowRestart`.
    pub allow_restart: bool,
    /// `CMenus::m_vGhosts`.
    pub list: Vec<GhostListItem>,
}

impl Default for Ghost {
    fn default() -> Self {
        Ghost {
            active_ghosts: (0..MAX_ACTIVE_GHOSTS).map(|_| ActiveGhost::new()).collect(),
            cur_ghost: ActiveGhost::new(),
            tmp_filename: String::new(),
            new_render_tick: -1,
            start_render_tick: -1,
            last_death_tick: -1,
            recording: false,
            rendering: false,
            rendering_started_by_server: false,
            allow_restart: false,
            list: Vec::new(),
        }
    }
}

impl Ghost {
    /// `GetPath(pBuf, Size, pPlayerName, Time)`.
    fn get_path(ctx: &Ctx<'_>, player_name: &str, time: i32) -> String {
        let map = ctx.client.map().base_name().to_owned();
        let sha256 = renet_client::util::sha256_str(&ctx.client.map().sha256());
        let player_name = str_sanitize_filename(&str_copy(player_name, MAX_NAME_LENGTH as usize));
        let timestamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
        let s = if time < 0 {
            format!(
                "{GHOST_DIR}/{map}_{player_name}_{sha256}_tmp_{}.gho",
                std::process::id()
            )
        } else {
            format!(
                "{GHOST_DIR}/{map}_{player_name}_{}.{:03}_{timestamp}_{sha256}.gho",
                time / 1000,
                time % 1000
            )
        };
        str_copy(&s, 512)
    }

    /// `AddInfos(pChar, pDDnetChar)`.
    fn add_infos(
        &mut self,
        ctx: &mut Ctx<'_>,
        ch: &NetObjCharacter,
        ddnet_char: Option<&NetObjDDNetCharacter>,
    ) {
        let num_ticks = self.cur_ghost.path.len();

        // do not start writing to file as long as we still touch the start line
        if ctx.config().cl_race_save_ghost != 0
            && !ctx.client.ghost_recorder.is_recording()
            && num_ticks > 0
        {
            self.tmp_filename = Self::get_path(ctx, &self.cur_ghost.player, -1);
            let map = ctx.client.map().base_name().to_owned();
            let sha = ctx.client.map().sha256();
            let player = self.cur_ghost.player.clone();
            let tmp = self.tmp_filename.clone();
            if ctx.client.ghost_recorder.start(&tmp, &map, &sha, &player) {
                let rec = &mut ctx.client.ghost_recorder;
                rec.write_data(
                    GHOSTDATA_TYPE_START_TICK,
                    &self.cur_ghost.start_tick.to_ne_bytes(),
                );
                rec.write_data(GHOSTDATA_TYPE_SKIN, &self.cur_ghost.skin.to_bytes());
                for g in &self.cur_ghost.path {
                    rec.write_data(GHOSTDATA_TYPE_CHARACTER, &g.to_bytes());
                }
            }
        }

        let ghost_char = get_ghost_character(ch, ddnet_char);
        self.cur_ghost.path.push(ghost_char);
        if ctx.client.ghost_recorder.is_recording() {
            ctx.client
                .ghost_recorder
                .write_data(GHOSTDATA_TYPE_CHARACTER, &ghost_char.to_bytes());
        }
    }

    /// `GetSlot`.
    fn get_slot(&self) -> i32 {
        self.active_ghosts
            .iter()
            .position(|g| g.empty())
            .map_or(-1, |i| i as i32)
    }

    /// `FreeSlots`.
    pub fn free_slots(&self) -> i32 {
        self.active_ghosts.iter().filter(|g| g.empty()).count() as i32
    }

    /// `CheckStart`.
    fn check_start(&mut self, ctx: &mut Ctx<'_>) {
        let Some(game_info) = ctx.gs.snap.game_info_obj else {
            return;
        };
        let race_tick = game_info.warmup_timer.wrapping_neg();
        let mut render_tick = self.new_render_tick;

        let last_race_tick = ctx.gs.last_race_tick;
        let d = ctx.dummy();
        if last_race_tick != race_tick
            && ctx.client.game_tick(d) - race_tick < ctx.client.game_tick_speed()
        {
            if self.rendering && self.rendering_started_by_server {
                // race restarted: stop rendering
                self.stop_render();
            }
            if self.recording && last_race_tick != -1 {
                // race restarted: activate restarting for local start detection so we have a smooth transition
                self.allow_restart = true;
            }
            if last_race_tick == -1 {
                // no restart: reset rendering preparations
                self.new_render_tick = -1;
            }
            if ctx.client.ghost_recorder.is_recording() {
                // race restarted: stop recording
                ctx.client.ghost_recorder.stop(0, -1);
            }
            let mut start_tick = race_tick;

            if ctx.gs.game_info.bug_ddrace_ghost {
                // the client recognizes the start one tick earlier than ddrace servers
                start_tick -= 1;
            }
            self.start_record(ctx, start_tick);
            render_tick = start_tick;
        }

        self.try_render_start(render_tick, true);
    }

    fn local_team(ctx: &Ctx<'_>) -> i32 {
        let local = ctx.gs.snap.local_client_id;
        if local >= 0 {
            ctx.gs.clients[local as usize].team
        } else {
            0
        }
    }

    /// `CheckStartLocal(Predicted)`.
    fn check_start_local(&mut self, ctx: &mut Ctx<'_>, predicted: bool) {
        let local_team = Self::local_team(ctx);
        if predicted {
            // rendering
            let mut render_tick = self.new_render_tick;

            let prev_pos = ctx.gs.predicted_prev_char.pos;
            let pos = ctx.gs.predicted_char.pos;
            if ((!self.rendering && render_tick == -1) || self.allow_restart)
                && ctx.gs.race_helper.is_start(
                    &ctx.gs.collision,
                    ctx.gs.game_info.flag_starts_race,
                    local_team,
                    prev_pos,
                    pos,
                )
            {
                if self.rendering && !self.rendering_started_by_server {
                    // race restarted: stop rendering
                    self.stop_render();
                }
                render_tick = ctx.client.pred_game_tick(ctx.dummy());
            }

            self.try_render_start(render_tick, false);
        } else {
            // recording
            let (Some(cur), Some(prev)) = (
                ctx.gs.snap.local_character().copied(),
                ctx.gs.snap.local_prev_character().copied(),
            ) else {
                return;
            };
            let prev_tick = prev.character_core.tick;
            let cur_tick = cur.character_core.tick;
            let prev_pos = Vec2::new(prev.character_core.x as f32, prev.character_core.y as f32);
            let pos = Vec2::new(cur.character_core.x as f32, cur.character_core.y as f32);

            // detecting death, needed because race allows immediate respawning
            if (!self.recording || self.allow_restart) && self.last_death_tick < prev_tick {
                // estimate the exact start tick
                let mut record_tick = -1;
                let tick_diff = cur_tick - prev_tick;
                for i in 0..tick_diff {
                    if ctx.gs.race_helper.is_start(
                        &ctx.gs.collision,
                        ctx.gs.game_info.flag_starts_race,
                        local_team,
                        mix(prev_pos, pos, i as f32 / tick_diff as f32),
                        mix(prev_pos, pos, (i + 1) as f32 / tick_diff as f32),
                    ) {
                        record_tick = prev_tick + i + 1;
                        if !self.allow_restart {
                            break;
                        }
                    }
                }
                if record_tick != -1 {
                    if ctx.client.ghost_recorder.is_recording() {
                        // race restarted: stop recording
                        ctx.client.ghost_recorder.stop(0, -1);
                    }
                    self.start_record(ctx, record_tick);
                }
            }
        }
    }

    /// `TryRenderStart(Tick, ServerControl)`.
    fn try_render_start(&mut self, mut tick: i32, server_control: bool) {
        // only restart rendering if it did not change since last tick to prevent stuttering
        if self.new_render_tick != -1 && self.new_render_tick == tick {
            self.start_render(tick);
            tick = -1;
            self.rendering_started_by_server = server_control;
        }
        self.new_render_tick = tick;
    }

    /// Whether `OnNewSnapshot`/`OnNewPredictedSnapshot` run.
    fn active_for_snapshot(ctx: &Ctx<'_>) -> bool {
        ctx.gs.game_info.race
            && ctx.config().cl_race_ghost != 0
            && ctx.client.state() == ClientState::Online
            && ctx.gs.snap.game_info_obj.is_some()
            && !ctx.gs.snap.spec_info.active
            && ctx.gs.snap.local_character().is_some()
            && ctx.gs.snap.local_prev_character().is_some()
    }

    fn server_control(ctx: &Ctx<'_>) -> bool {
        let race_flag = ctx
            .gs
            .snap
            .game_info_obj
            .is_some_and(|g| g.game_state_flags & GAMESTATEFLAG_RACETIME != 0);
        race_flag && ctx.config().cl_race_ghost_server_control != 0
    }

    /// `OnNewPredictedSnapshot()`.
    pub fn on_new_predicted_snapshot(&mut self, ctx: &mut Ctx<'_>) {
        if !Self::active_for_snapshot(ctx) {
            return;
        }
        if !Self::server_control(ctx) {
            self.check_start_local(ctx, true);
        }
    }

    /// `UpdateTeeRenderInfo(Ghost)`.
    fn update_tee_render_info(ctx: &mut Ctx<'_>, ghost: &mut ActiveGhost) {
        let mut desc = SkinDescriptor {
            flags: SkinDescriptor::FLAG_SIX,
            ..SkinDescriptor::default()
        };
        desc.skin_name = renet_map::mapitems::ints_to_str(&ghost.skin.skin)
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        if !crate::components::skins::is_valid_name(&desc.skin_name) {
            desc.skin_name = "default".to_owned();
        }

        let mut tee = TeeRenderInfo::default();
        tee.apply_colors(
            ghost.skin.use_custom_color != 0,
            ghost.skin.color_body,
            ghost.skin.color_feet,
        );
        tee.size = 64.0;

        ghost.managed_tee_render_info = Some(crate::skins_glue::create_managed_tee_render_info(
            ctx, tee, desc, None,
        ));
    }

    /// `StartRecord(Tick)`.
    fn start_record(&mut self, ctx: &mut Ctx<'_>, tick: i32) {
        self.recording = true;
        self.cur_ghost.reset();
        self.cur_ghost.start_tick = tick;

        let local = ctx.gs.snap.local_client_id.max(0) as usize;
        let data = &ctx.gs.clients[local];
        let (skin_name, use_custom_color, color_body, color_feet) = (
            data.skin_name.clone(),
            data.use_custom_color,
            data.color_body,
            data.color_feet,
        );
        self.cur_ghost.player = str_copy(ctx.client.player_name(), MAX_NAME_LENGTH as usize);
        set_ghost_skin_data(
            &mut self.cur_ghost.skin,
            &skin_name,
            use_custom_color,
            color_body,
            color_feet,
        );
        let mut cur = std::mem::take(&mut self.cur_ghost);
        Self::update_tee_render_info(ctx, &mut cur);
        self.cur_ghost = cur;
    }

    /// `StopRecord(Time)`.
    fn stop_record(&mut self, ctx: &mut Ctx<'_>, time: i32) {
        self.recording = false;
        let recording_to_file = ctx.client.ghost_recorder.is_recording();

        let own = self.own_ghost();
        let own_time = own.map(|i| self.list[i].time);
        let store_ghost = time > 0
            && (own_time.is_none_or(|t| time < t) || ctx.config().cl_race_ghost_save_best == 0);

        if recording_to_file {
            let n = self.cur_ghost.path.len() as i32;
            ctx.client
                .ghost_recorder
                .stop(n, if store_ghost { time } else { -1 });
        }

        if store_ghost {
            // add to active ghosts
            let slot = self.get_slot();
            if slot != -1 && own_time.is_none_or(|t| time < t) {
                let cur = std::mem::replace(&mut self.cur_ghost, ActiveGhost::new());
                // the moved-from item keeps its name for the item below
                self.cur_ghost.player = cur.player.clone();
                self.active_ghosts[slot as usize] = cur;
            }

            if let Some(own) = own
                && self.list[own].active()
                && own_time.is_some_and(|t| time < t)
            {
                let s = self.list[own].slot;
                self.unload(s);
            }

            // create ghost item
            let mut item = GhostListItem::default();
            if recording_to_file {
                item.filename = Self::get_path(ctx, &self.cur_ghost.player, time);
            }
            item.player = self.cur_ghost.player.clone();
            item.time = time;
            item.slot = slot;

            // save new ghost file
            if item.has_file() {
                ctx.client
                    .storage
                    .rename_file(&self.tmp_filename, &item.filename, TYPE_SAVE);
            }

            // add item to menu list
            self.update_own_ghost(ctx, item);
        }

        self.tmp_filename.clear();
        self.cur_ghost.reset();
    }

    /// `StartRender(Tick)`.
    fn start_render(&mut self, tick: i32) {
        self.rendering = true;
        self.start_render_tick = tick;
        for g in &mut self.active_ghosts {
            g.playback_pos = 0;
        }
    }

    /// `StopRender()`.
    fn stop_render(&mut self) {
        self.rendering = false;
        self.new_render_tick = -1;
    }

    /// `Load(pFilename)`: the slot, or -1.
    pub fn load(&mut self, ctx: &mut Ctx<'_>, filename: &str) -> i32 {
        let slot = self.get_slot();
        if slot == -1 {
            return -1;
        }

        let map = ctx.client.map().base_name().to_owned();
        let sha = ctx.client.map().sha256();
        let crc = ctx.client.map().crc();
        if !ctx.client.ghost_loader.load(filename, &map, &sha, crc) {
            return -1;
        }

        let info = ctx.client.ghost_loader.info().clone();
        let num_ticks = info.num_ticks.max(0) as usize;

        // select ghost
        let mut ghost = ActiveGhost::new();
        ghost.path = vec![GhostCharacter::default(); num_ticks];
        ghost.player = info.owner.clone();

        let mut index = 0usize;
        let mut found_skin = false;
        let mut found_character_no_tick = false;
        let mut found_character_tick = false;
        let mut error = false;

        let loader = &mut ctx.client.ghost_loader;
        while let Some(ty) = loader.read_next_type() {
            if index == num_ticks
                && (ty == GHOSTDATA_TYPE_CHARACTER || ty == GHOSTDATA_TYPE_CHARACTER_NO_TICK)
            {
                log_ghost(
                    "error",
                    "Failed to read ghost data: too many ghost characters",
                );
                error = true;
                break;
            }

            if ty == GHOSTDATA_TYPE_SKIN && !found_skin {
                let mut buf = [0u8; 9 * 4];
                if !loader.read_data(ty, &mut buf) {
                    log_ghost("error", "Failed to read ghost data: failed to read skin");
                    error = true;
                    break;
                }
                ghost.skin = GhostSkin::from_bytes(&buf);
                found_skin = true;
            } else if ty == GHOSTDATA_TYPE_CHARACTER_NO_TICK {
                if found_character_tick {
                    log_ghost(
                        "error",
                        "Failed to read ghost data: ghost character with and without tick cannot be mixed",
                    );
                    error = true;
                    break;
                }
                let mut buf = [0u8; 11 * 4];
                if !loader.read_data(ty, &mut buf) {
                    log_ghost(
                        "error",
                        "Failed to read ghost data: failed to read ghost character (without tick)",
                    );
                    error = true;
                    break;
                }
                ghost.path[index].read_bytes(&buf);
                index += 1;
                found_character_no_tick = true;
            } else if ty == GHOSTDATA_TYPE_CHARACTER {
                if found_character_no_tick {
                    log_ghost(
                        "error",
                        "Failed to read ghost data: ghost character with and without tick cannot be mixed",
                    );
                    error = true;
                    break;
                }
                let mut buf = [0u8; 12 * 4];
                if !loader.read_data(ty, &mut buf) {
                    log_ghost(
                        "error",
                        "Failed to read ghost data: failed to read ghost character (with tick)",
                    );
                    error = true;
                    break;
                }
                ghost.path[index].read_bytes(&buf);
                index += 1;
                found_character_tick = true;
            } else if ty == GHOSTDATA_TYPE_START_TICK {
                let mut buf = [0u8; 4];
                if !loader.read_data(ty, &mut buf) {
                    log_ghost(
                        "error",
                        "Failed to read ghost data: failed to read start tick",
                    );
                    error = true;
                    break;
                }
                ghost.start_tick = i32::from_ne_bytes(buf);
            }
        }

        loader.close();

        if !error && index != num_ticks {
            log_ghost(
                "error",
                &format!(
                    "Failed to read all ghost data (got '{index}' ticks, wanted '{num_ticks}' ticks)"
                ),
            );
            error = true;
        }

        if error {
            self.active_ghosts[slot as usize].reset();
            return -1;
        }

        if found_character_no_tick {
            let mut start_tick = 0;
            for i in 1..num_ticks {
                // estimate start tick
                if ghost.path[i].attack_tick != ghost.path[i - 1].attack_tick {
                    start_tick = ghost.path[i].attack_tick - i as i32;
                }
            }
            for (i, g) in ghost.path.iter_mut().enumerate() {
                g.tick = start_tick + i as i32;
            }
        }

        if ghost.start_tick == -1 {
            ghost.start_tick = ghost.path[0].tick;
        }

        if !found_skin {
            set_ghost_skin_data(&mut ghost.skin, "default", 0, 0, 0);
        }
        Self::update_tee_render_info(ctx, &mut ghost);
        self.active_ghosts[slot as usize] = ghost;

        slot
    }

    /// `Unload(Slot)`.
    pub fn unload(&mut self, slot: i32) {
        self.active_ghosts[slot as usize].reset();
    }

    /// `UnloadAll()`.
    pub fn unload_all(&mut self) {
        for i in 0..MAX_ACTIVE_GHOSTS {
            self.unload(i as i32);
        }
    }

    /// `SaveGhost(pItem)`: the item at `index` of the list.
    pub fn save_ghost(&mut self, ctx: &mut Ctx<'_>, index: usize) {
        let slot = self.list[index].slot;
        if !self.list[index].active()
            || self.list[index].has_file()
            || self.active_ghosts[slot as usize].empty()
            || ctx.client.ghost_recorder.is_recording()
        {
            return;
        }

        let filename = Self::get_path(ctx, &self.list[index].player, self.list[index].time);
        self.list[index].filename = filename.clone();
        let ghost = &self.active_ghosts[slot as usize];
        let num_ticks = ghost.path.len();
        let map = ctx.client.map().base_name().to_owned();
        let sha = ctx.client.map().sha256();
        let player = self.list[index].player.clone();
        let rec = &mut ctx.client.ghost_recorder;
        if !rec.start(&filename, &map, &sha, &player) {
            return;
        }

        rec.write_data(GHOSTDATA_TYPE_START_TICK, &ghost.start_tick.to_ne_bytes());
        rec.write_data(GHOSTDATA_TYPE_SKIN, &ghost.skin.to_bytes());
        for g in &ghost.path {
            rec.write_data(GHOSTDATA_TYPE_CHARACTER, &g.to_bytes());
        }

        rec.stop(num_ticks as i32, self.list[index].time);
    }

    /// Whether the ghost recorder is recording (`GhostRecorder()->IsRecording()`).
    pub fn is_recording_file(ctx: &Ctx<'_>) -> bool {
        ctx.client.ghost_recorder.is_recording()
    }

    // ---- the menus' ghost list -------------------------------------------

    /// `CMenus::GhostlistPopulate()`.
    pub fn ghostlist_populate(&mut self, ctx: &mut Ctx<'_>) {
        self.list.clear();
        let map = ctx.client.map().base_name().to_owned();
        let sha = ctx.client.map().sha256();
        let crc = ctx.client.map().crc();
        let storage = ctx.client.storage.clone();
        let mut files = Vec::new();
        storage.list_directory_info(TYPE_ALL, GHOST_DIR, &mut |info, is_dir, _ty| {
            if !is_dir && info.name.ends_with(".gho") && info.name.starts_with(map.as_str()) {
                files.push((info.name.clone(), info.time_modified));
            }
            false
        });
        for (name, modified) in files {
            let filename = format!("{GHOST_DIR}/{name}");
            let Some(info) = ctx
                .client
                .ghost_loader
                .get_ghost_info(&filename, &map, &sha, crc)
            else {
                continue;
            };

            let item = GhostListItem {
                filename,
                player: info.owner.clone(),
                date: modified,
                time: info.time,
                ..GhostListItem::default()
            };
            if item.time > 0 {
                self.list.push(item);
            }
        }
        self.sort_ghostlist(ctx);

        let player_name = ctx.client.player_name().to_owned();
        let mut own: Option<usize> = None;
        for i in 0..self.list.len() {
            self.list[i].failed = false;
            if self.list[i].player == player_name
                && own.is_none_or(|o| self.list[i].time < self.list[o].time)
            {
                own = Some(i);
            }
        }

        if let Some(o) = own {
            self.list[o].own = true;
            let filename = self.list[o].filename.clone();
            self.list[o].slot = self.load(ctx, &filename);
        }
    }

    /// `CMenus::GetOwnGhost()`: the index of the own ghost.
    pub fn own_ghost(&self) -> Option<usize> {
        self.list.iter().position(|g| g.own)
    }

    /// `CMenus::UpdateOwnGhost(Item)`.
    fn update_own_ghost(&mut self, ctx: &mut Ctx<'_>, mut item: GhostListItem) {
        let own = self.list.iter().rposition(|g| g.own);

        match own {
            None => item.own = true,
            Some(o)
                if ctx.config().cl_race_ghost_save_best != 0
                    && (item.has_file() || !self.list[o].has_file()) =>
            {
                item.own = true;
                self.delete_ghost_item(ctx, o);
            }
            Some(o) if self.list[o].time > item.time => {
                item.own = true;
                self.list[o].own = false;
                self.list[o].slot = -1;
            }
            Some(_) => {
                item.own = false;
                item.slot = -1;
            }
        }

        item.date = chrono::Utc::now().timestamp();
        item.failed = false;
        self.list.push(item);
        self.sort_ghostlist(ctx);
    }

    /// `CMenus::DeleteGhostItem(Index)`.
    pub fn delete_ghost_item(&mut self, ctx: &mut Ctx<'_>, index: usize) {
        if self.list[index].has_file() {
            ctx.client
                .storage
                .remove_file(&self.list[index].filename, TYPE_SAVE);
        }
        self.list.remove(index);
    }

    /// `CMenus::SortGhostlist()`.
    pub fn sort_ghostlist(&mut self, ctx: &Ctx<'_>) {
        let order = ctx.config().gh_sort_order != 0;
        let cmp_str = |a: &str, b: &str| a.as_bytes().cmp(b.as_bytes());
        match ctx.config().gh_sort {
            GHOST_SORT_NAME => self.list.sort_by(|l, r| {
                if order {
                    cmp_str(&r.player, &l.player)
                } else {
                    cmp_str(&l.player, &r.player)
                }
            }),
            GHOST_SORT_TIME => self.list.sort_by(|l, r| {
                if order {
                    r.time.cmp(&l.time)
                } else {
                    l.time.cmp(&r.time)
                }
            }),
            GHOST_SORT_DATE => self.list.sort_by(|l, r| {
                if order {
                    r.date.cmp(&l.date)
                } else {
                    l.date.cmp(&r.date)
                }
            }),
            _ => {}
        }
    }

    /// `OnReset()`.
    fn reset(&mut self, ctx: &mut Ctx<'_>) {
        self.stop_record(ctx, -1);
        self.stop_render();
        self.last_death_tick = -1;
    }

    /// The local player died or finished: stops recording and rendering.
    fn local_stopped(&mut self, ctx: &mut Ctx<'_>, time: i32) {
        if self.recording {
            self.stop_record(ctx, time);
        }
        self.stop_render();
    }
}

impl Component for Ghost {
    crate::component_any!();

    fn on_console_init(&mut self, ctx: &mut Ctx<'_>) {
        ctx.register(
            "gplay",
            "",
            renet_console::flags::CFGFLAG_CLIENT,
            "Start playback of ghosts",
            |_c, _r| {
                Some(Box::new(|ctx: &mut Ctx<'_>| {
                    let tick = ctx.client.pred_game_tick(ctx.dummy());
                    ctx.comps.ghost().start_render(tick);
                }) as Box<dyn FnOnce(&mut Ctx<'_>)>)
            },
        );
    }

    fn on_reset(&mut self, ctx: &mut Ctx<'_>) {
        self.reset(ctx);
    }

    fn on_shutdown(&mut self, ctx: &mut Ctx<'_>) {
        self.reset(ctx);
    }

    fn on_map_load(&mut self, ctx: &mut Ctx<'_>) {
        self.reset(ctx);
        self.unload_all();
        self.ghostlist_populate(ctx);
        self.allow_restart = false;
    }

    fn on_new_snapshot(&mut self, ctx: &mut Ctx<'_>) {
        if !Self::active_for_snapshot(ctx) {
            return;
        }

        if !Self::server_control(ctx) {
            self.check_start_local(ctx, false);
        } else {
            self.check_start(ctx);
        }

        if self.recording
            && let Some(ch) = ctx.gs.snap.local_character().copied()
        {
            let local = ctx.gs.snap.local_client_id;
            let ddnet = (local != -1 && ctx.gs.snap.characters[local as usize].has_extended_data)
                .then(|| ctx.gs.snap.characters[local as usize].extended_data);
            self.add_infos(ctx, &ch, ddnet.as_ref());
        }
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let st = ctx.client.state();
        if st != ClientState::Online && st != ClientState::DemoPlayback {
            return;
        }

        // Play the ghost
        if !self.rendering || ctx.config().cl_race_show_ghost == 0 {
            return;
        }

        let d = ctx.dummy();
        let playback_tick = ctx.client.pred_game_tick(d) - self.start_render_tick;

        let mut screen_rect = ctx.media.graphics.borrow().screen();

        // 200x200 box around the player
        screen_rect.expand(100.0, 100.0);

        let show_ninja = ctx.config().cl_show_ninja != 0;
        let team_play = crate::gameclient::is_team_play(ctx.gs);
        let mut players = ctx.comps.players.take().expect("players busy");
        for ghost in &mut self.active_ghosts {
            if ghost.empty() {
                continue;
            }

            let ghost_tick = ghost.start_tick + playback_tick;
            while ghost.playback_pos >= 0
                && ghost.path[ghost.playback_pos as usize].tick < ghost_tick
            {
                if (ghost.playback_pos as usize) < ghost.path.len() - 1 {
                    ghost.playback_pos += 1;
                } else {
                    ghost.playback_pos = -1;
                }
            }

            if ghost.playback_pos < 0 {
                continue;
            }

            let cur_pos = ghost.playback_pos as usize;
            let prev_pos = cur_pos.saturating_sub(1);
            if ghost.path[prev_pos].tick > ghost_tick {
                continue;
            }

            let mut player = get_net_obj_character(&ghost.path[cur_pos]);
            let prev = get_net_obj_character(&ghost.path[prev_pos]);

            let tick_diff = player.character_core.tick - prev.character_core.tick;
            let mut intra_tick = 0.0;
            if tick_diff > 0 {
                intra_tick = (ghost_tick - prev.character_core.tick - 1) as f32
                    + ctx.client.pred_intra_game_tick(d);
                intra_tick /= tick_diff as f32;
            }

            player.attack_tick += ctx.client.game_tick(d) - ghost_tick;

            let Some(managed) = &ghost.managed_tee_render_info else {
                continue;
            };
            let mut render_info = managed.borrow().tee_render_info;
            if player.weapon == WEAPON_NINJA && show_ninja {
                // change the skin for the ghost to the ninja
                let p = players
                    .as_any_mut()
                    .downcast_mut::<crate::components::players::Players>()
                    .expect("players");
                if let Some(ninja) = p.ninja_tee_render_info() {
                    render_info.apply_skin(&ninja.borrow().tee_render_info);
                }
                render_info.custom_colored_skin = team_play;
                if !render_info.custom_colored_skin {
                    render_info.color_body = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
                    render_info.color_feet = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
                }
            }

            let p = players
                .as_any_mut()
                .downcast_mut::<crate::components::players::Players>()
                .expect("players");
            p.render_hook(
                ctx,
                &screen_rect,
                &prev,
                &player,
                &render_info,
                -2,
                intra_tick,
            );
            p.render_player(
                ctx,
                &screen_rect,
                &prev,
                &player,
                &render_info,
                -2,
                intra_tick,
            );
        }
        ctx.comps.players = Some(players);
    }

    fn on_message(&mut self, ctx: &mut Ctx<'_>, msg: &NetMsg) {
        let local = ctx.gs.snap.local_client_id;
        // check for messages from server
        match msg {
            NetMsg::SvKillMsg(m) => {
                if m.victim == local {
                    self.local_stopped(ctx, -1);
                    self.last_death_tick = ctx.client.game_tick(ctx.dummy());
                }
            }
            NetMsg::SvKillMsgTeam(m) => {
                for i in 0..MAX_CLIENTS {
                    if ctx.gs.teams.team(i) == m.team && i == local {
                        self.local_stopped(ctx, -1);
                        self.last_death_tick = ctx.client.game_tick(ctx.dummy());
                    }
                }
            }
            NetMsg::SvChat(m) => {
                if m.client_id == -1 && self.recording {
                    let (time, name) = RaceHelper::time_from_finish_message(
                        m.message.as_bytes(),
                        MAX_NAME_LENGTH as usize,
                    );
                    if time > 0
                        && local >= 0
                        && name == ctx.gs.clients[local as usize].name.as_bytes()
                    {
                        self.local_stopped(ctx, time);
                    }
                }
            }
            NetMsg::SvRaceFinish(m) => {
                if self.recording && m.client_id == local {
                    self.local_stopped(ctx, m.time);
                }
            }
            _ => {}
        }
    }
}
