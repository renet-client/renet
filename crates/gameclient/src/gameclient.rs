//! `CGameClient` (`gameclient.{h,cpp}`): the game client the engine drives
//! through [`renet_client::GameClient`].
//!
//! [`GameClient`] owns the game state ([`GameState`]), the components
//! ([`Components`]) and the media handles ([`Media`]). Every engine
//! callback builds a [`Ctx`] over them and runs the original's code; the
//! functions of `CGameClient` that components call are free functions over
//! [`Ctx`] in this module (`send_info`, `is_other_team`, `predict`, ...).

use renet_client::input::{FLAG_RELEASE, InputEvent};
use renet_client::{
    CONN_DUMMY, CONN_MAIN, Client, ClientState, GameClient as EngineGameClient, LoadingStateDetail,
};
use renet_console::{CFGFLAG_CLIENT, CFGFLAG_GAME, CLIENT_ID_GAME};
use renet_game::gamecore::SHOW_OTHERS_NOT_SET;
use renet_game::vmath::*;
use renet_net::time::{time_freq, time_get};
use renet_protocol::game::*;
use renet_protocol::message::MsgPacker;
use renet_protocol::system::{
    MAX_CLIENTS, MSGFLAG_FLUSH, MSGFLAG_VITAL, VANILLA_MAX_CLIENTS, finish_time,
};
use renet_shared::packer::Unpacker;
use renet_snapshot::Snapshot;

use crate::component::{CmdQueue, Components, Ctx, CursorType, Deferred, Media, RENDER_ORDER};
use crate::components::local_server::LocalServer;
use crate::localization::localize;
use crate::state::*;

/// `CGameClient`.
pub struct GameClient {
    pub gs: GameState,
    pub comps: Components,
    pub media: Media,
    pub cmds: CmdQueue,
    /// `IEditor` (`CreateEditor()`), created in `OnInit` once the data
    /// images are loaded.
    pub editor: Option<Box<renet_editor::Editor>>,
}

impl GameClient {
    /// `CreateGameClient()`.
    pub fn new(media: Media) -> Self {
        GameClient {
            gs: GameState::new(),
            comps: Components::new(),
            media,
            cmds: CmdQueue::default(),
            editor: None,
        }
    }

    /// The context the hooks of this game client run with.
    pub fn ctx<'a>(&'a mut self, client: &'a mut Client) -> Ctx<'a> {
        Ctx {
            client,
            gs: &mut self.gs,
            comps: &mut self.comps,
            media: &self.media,
            cmds: &self.cmds,
        }
    }

    /// Runs the work console callbacks queued (see [`Deferred`]). Call it
    /// after executing console lines from outside the game client.
    pub fn process_pending(&mut self, client: &mut Client) {
        while let Some(d) = self.cmds.pop() {
            match d {
                Deferred::Ctx(f) => f(&mut self.ctx(client)),
                Deferred::Top(f) => f(self, client),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// CGameClient functions used by components (free functions over Ctx)
// ---------------------------------------------------------------------------

/// `Echo(pString)`.
pub fn echo(ctx: &mut Ctx<'_>, line: &str) {
    crate::with_slot!(ctx, chat, |c, cx| c.echo(cx, line));
}

/// `LastRaceTick()`.
pub fn last_race_tick(gs: &GameState) -> i32 {
    gs.last_race_tick
}

/// `CurrentRaceTime()`.
pub fn current_race_time(ctx: &Ctx<'_>) -> i32 {
    if ctx.gs.last_race_tick < 0 {
        return 0;
    }
    ctx.client
        .game_tick(ctx.dummy())
        .wrapping_sub(ctx.gs.last_race_tick)
        / ctx.client.game_tick_speed()
}

/// `IsTeamPlay()`.
pub fn is_team_play(gs: &GameState) -> bool {
    gs.snap
        .game_info_obj
        .is_some_and(|g| g.game_flags & GAMEFLAG_TEAMS != 0)
}

/// `MinTeamSize()`.
pub fn min_team_size(ctx: &Ctx<'_>) -> i32 {
    // old servers only expose it if the map settings happen to contain it
    if ctx.gs.game_info.min_team_size != 0 {
        ctx.gs.game_info.min_team_size
    } else {
        ctx.config().sv_min_team_size
    }
}

/// `MaxTeamSize()`.
pub fn max_team_size(ctx: &Ctx<'_>) -> i32 {
    if ctx.gs.game_info.max_team_size != 0 {
        ctx.gs.game_info.max_team_size
    } else {
        ctx.config().sv_max_team_size
    }
}

/// `IsWorldPaused()`.
pub fn is_world_paused(gs: &GameState) -> bool {
    gs.snap
        .game_info_obj
        .is_some_and(|g| g.game_state_flags & (GAMESTATEFLAG_GAMEOVER | GAMESTATEFLAG_PAUSED) != 0)
}

/// `IsDemoPlaybackPaused()`.
pub fn is_demo_playback_paused(ctx: &Ctx<'_>) -> bool {
    ctx.client.state() == ClientState::DemoPlayback && ctx.client.demo_player().info().info.paused
}

/// `GetAnimationPlaybackSpeed()`.
pub fn get_animation_playback_speed(ctx: &Ctx<'_>) -> f32 {
    if is_world_paused(ctx.gs) || is_demo_playback_paused(ctx) {
        return 0.0;
    }
    if ctx.client.state() == ClientState::DemoPlayback {
        return ctx.client.demo_player().info().info.speed;
    }
    1.0
}

/// The inputs of the anti-ping/prediction predicates.
#[derive(Clone, Copy, Debug)]
pub struct PredictEnv {
    pub cl_antiping: i32,
    pub cl_antiping_players: i32,
    pub cl_antiping_grenade: i32,
    pub cl_antiping_weapons: i32,
    pub cl_antiping_gunfire: i32,
    pub cl_predict: i32,
    pub cl_predict_dummy: i32,
    pub cl_dummy: usize,
    pub demo: bool,
    pub dummy_connected: bool,
}

impl PredictEnv {
    pub fn from_client(client: &Client) -> Self {
        let c = client.config();
        PredictEnv {
            cl_antiping: c.cl_antiping,
            cl_antiping_players: c.cl_antiping_players,
            cl_antiping_grenade: c.cl_antiping_grenade,
            cl_antiping_weapons: c.cl_antiping_weapons,
            cl_antiping_gunfire: c.cl_antiping_gunfire,
            cl_predict: c.cl_predict,
            cl_predict_dummy: c.cl_predict_dummy,
            cl_dummy: client.cl_dummy(),
            demo: client.state() == ClientState::DemoPlayback,
            dummy_connected: client.dummy_connected(),
        }
    }

    /// `AntiPingPlayers()`.
    pub fn anti_ping_players(&self, gs: &GameState) -> i32 {
        if self.cl_antiping != 0
            && self.cl_antiping_players != 0
            && !gs.snap.spec_info.active
            && !self.demo
        {
            return self.cl_antiping_players;
        }
        0
    }
    /// `AntiPingGrenade()`.
    pub fn anti_ping_grenade(&self, gs: &GameState) -> bool {
        self.cl_antiping != 0
            && self.cl_antiping_grenade != 0
            && !gs.snap.spec_info.active
            && !self.demo
    }
    /// `AntiPingWeapons()`.
    pub fn anti_ping_weapons(&self, gs: &GameState) -> bool {
        self.cl_antiping != 0
            && self.cl_antiping_weapons != 0
            && !gs.snap.spec_info.active
            && !self.demo
    }
    /// `AntiPingGunfire()`.
    pub fn anti_ping_gunfire(&self, gs: &GameState) -> bool {
        self.anti_ping_grenade(gs) && self.anti_ping_weapons(gs) && self.cl_antiping_gunfire != 0
    }
    /// `Predict()`.
    pub fn predict(&self, gs: &GameState) -> bool {
        self.cl_predict != 0
            && !is_world_paused(gs)
            && !self.demo
            && !gs.snap.spec_info.active
            && gs.snap.local_character_id.is_some()
    }
    /// `PredictDummy()`.
    pub fn predict_dummy(&self, gs: &GameState) -> bool {
        let other = gs.local_ids[1 - self.cl_dummy];
        self.cl_predict_dummy != 0
            && self.dummy_connected
            && gs.snap.local_client_id >= 0
            && other >= 0
            && !gs.clients[other as usize].paused
    }
}

/// `Predict()`.
pub fn predict(ctx: &Ctx<'_>) -> bool {
    PredictEnv::from_client(ctx.client).predict(ctx.gs)
}

/// `GetDDTeamColor(DDTeam, Lightness)`.
pub fn get_dd_team_color(dd_team: i32, lightness: f32) -> renet_console::ColorRGBA {
    // Use golden angle to generate unique colors with distinct adjacent
    // colors. The first DDTeam (team 1) gets angle 0°, i.e. red hue.
    const NORMALIZED_GOLDEN_ANGLE: f32 = 0.381966;
    let hue = ((dd_team - 1) as f32 * NORMALIZED_GOLDEN_ANGLE) % 1.0;
    renet_console::ColorHSLA::new(hue, 1.0, lightness, 1.0).to_rgba()
}

/// `EClientIdFormat`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClientIdFormat {
    NoIndent,
    IndentAuto,
    /// for rendering settings preview
    IndentForce,
}

/// `FormatClientId(ClientId, aClientId, Format)`.
pub fn format_client_id(highest_client_id: i32, client_id: i32, format: ClientIdFormat) -> String {
    let mut out = String::new();
    if format == ClientIdFormat::NoIndent {
        out = client_id.to_string();
    } else {
        let highest = if format == ClientIdFormat::IndentAuto {
            highest_client_id
        } else {
            64
        };
        const FIGURE_SPACE: &str = "\u{2007}";
        if client_id < 100 && highest >= 100 {
            out.push_str(FIGURE_SPACE);
        }
        if client_id < 10 && highest >= 10 {
            out.push_str(FIGURE_SPACE);
        }
        out.push_str(&client_id.to_string());
    }
    // aClientId is char[16]
    out.push_str(": ");
    crate::util::str_copy(&out, 16)
}

/// `IsOtherTeam(ClientId)`.
pub fn is_other_team(gs: &GameState, client_id: i32) -> bool {
    let local = gs.snap.local_client_id == client_id;
    let spec = &gs.snap.spec_info;
    let teams = &gs.teams;

    if gs.snap.local_client_id < 0 {
        return false;
    } else if (spec.active && spec.spectator_id == SPEC_FREEVIEW) || client_id < 0 {
        return false;
    } else if spec.active && spec.spectator_id != SPEC_FREEVIEW {
        if teams.team(client_id) == teams.team_super()
            || teams.team(spec.spectator_id) == teams.team_super()
        {
            return false;
        }
        return teams.team(client_id) != teams.team(spec.spectator_id);
    } else if (gs.clients[gs.snap.local_client_id as usize].solo
        || gs.clients[client_id as usize].solo)
        && !local
    {
        return true;
    }

    if teams.team(client_id) == teams.team_super()
        || teams.team(gs.snap.local_client_id) == teams.team_super()
    {
        return false;
    }

    teams.team(client_id) != teams.team(gs.snap.local_client_id)
}

/// `SwitchStateTeam()`.
pub fn switch_state_team(gs: &GameState, dummy: usize) -> i32 {
    if gs.switch_state_team[dummy] >= 0 {
        gs.switch_state_team[dummy]
    } else if gs.snap.local_client_id < 0 {
        0
    } else if gs.snap.spec_info.active && gs.snap.spec_info.spectator_id != SPEC_FREEVIEW {
        gs.teams.team(gs.snap.spec_info.spectator_id)
    } else {
        gs.teams.team(gs.snap.local_client_id)
    }
}

/// `IsLocalCharSuper()`.
pub fn is_local_char_super(gs: &GameState) -> bool {
    if gs.snap.local_client_id < 0 {
        return false;
    }
    gs.clients[gs.snap.local_client_id as usize].super_
}

/// `IntersectCharacter(HookPos, NewPos, NewPos2, OwnId, pPlayerPosition)`:
/// the closest character the line touches, its id and the touch point.
pub fn intersect_character(
    gs: &GameState,
    intra_game_tick: f32,
    hook_pos: Vec2,
    new_pos: Vec2,
    own_id: i32,
) -> Option<(i32, Vec2, Vec2)> {
    let mut dist = 0.0f32;
    let mut closest: Option<(i32, Vec2, Vec2)> = None;

    let own = &gs.clients[own_id as usize];

    for i in 0..MAX {
        if i as i32 == own_id {
            continue;
        }
        let data = &gs.clients[i];
        if !data.active || !gs.snap.characters[i].active {
            continue;
        }

        let prev = gs.snap.characters[i].prev.character_core;
        let player = gs.snap.characters[i].cur.character_core;

        let position = mix(
            Vec2::new(prev.x as f32, prev.y as f32),
            Vec2::new(player.x as f32, player.y as f32),
            intra_game_tick,
        );

        let is_one_super = data.super_ || own.super_;
        let is_one_solo = data.solo || own.solo;

        if !is_one_super
            && (!gs.teams.same_team(i as i32, own_id) || is_one_solo || own.hook_hit_disabled)
        {
            continue;
        }

        if let Some(closest_point) = closest_point_on_line(hook_pos, new_pos, position)
            && distance(position, closest_point) < renet_game::gamecore::PHYSICAL_SIZE + 2.0
            && (closest.is_none() || distance(hook_pos, position) < dist)
        {
            dist = distance(hook_pos, position);
            closest = Some((i as i32, closest_point, position));
        }
    }

    closest
}

/// `CalculateNameColor(TextColorHSL)`.
pub fn calculate_name_color(c: renet_console::ColorHSLA) -> renet_console::ColorRGBA {
    renet_console::ColorHSLA::new(c.x, c.y * 0.68, c.z * 0.81, c.a).to_rgba()
}

/// `SendSwitchTeam(Team)`.
pub fn send_switch_team(client: &mut Client, team: i32) {
    let msg = NetMsgClSetTeam { team };
    client.send_pack_msg_active(&msg, MSGFLAG_VITAL, false);
}

/// The `player7_*`/`dummy7_*` skin settings (`CSkins7::ms_apSkinVariables`
/// etc.) of the player (`dummy = false`) or the dummy.
pub fn skin7_settings(
    cfg: &renet_console::Config,
    dummy: bool,
) -> (
    [String; NUM_SKINPARTS],
    [i32; NUM_SKINPARTS],
    [i32; NUM_SKINPARTS],
) {
    if !dummy {
        (
            [
                cfg.player7_skin_body.clone(),
                cfg.player7_skin_marking.clone(),
                cfg.player7_skin_decoration.clone(),
                cfg.player7_skin_hands.clone(),
                cfg.player7_skin_feet.clone(),
                cfg.player7_skin_eyes.clone(),
            ],
            [
                cfg.player7_use_custom_color_body,
                cfg.player7_use_custom_color_marking,
                cfg.player7_use_custom_color_decoration,
                cfg.player7_use_custom_color_hands,
                cfg.player7_use_custom_color_feet,
                cfg.player7_use_custom_color_eyes,
            ],
            [
                cfg.player7_color_body as i32,
                cfg.player7_color_marking as i32,
                cfg.player7_color_decoration as i32,
                cfg.player7_color_hands as i32,
                cfg.player7_color_feet as i32,
                cfg.player7_color_eyes as i32,
            ],
        )
    } else {
        (
            [
                cfg.dummy7_skin_body.clone(),
                cfg.dummy7_skin_marking.clone(),
                cfg.dummy7_skin_decoration.clone(),
                cfg.dummy7_skin_hands.clone(),
                cfg.dummy7_skin_feet.clone(),
                cfg.dummy7_skin_eyes.clone(),
            ],
            [
                cfg.dummy7_use_custom_color_body,
                cfg.dummy7_use_custom_color_marking,
                cfg.dummy7_use_custom_color_decoration,
                cfg.dummy7_use_custom_color_hands,
                cfg.dummy7_use_custom_color_feet,
                cfg.dummy7_use_custom_color_eyes,
            ],
            [
                cfg.dummy7_color_body as i32,
                cfg.dummy7_color_marking as i32,
                cfg.dummy7_color_decoration as i32,
                cfg.dummy7_color_hands as i32,
                cfg.dummy7_color_feet as i32,
                cfg.dummy7_color_eyes as i32,
            ],
        )
    }
}

/// `SendStartInfo7(Dummy)`.
pub fn send_start_info7(ctx: &mut Ctx<'_>, dummy: bool) {
    let cfg = ctx.config().clone();
    let (names, uccs, colors) = skin7_settings(&cfg, dummy);
    let name = if dummy {
        ctx.client.dummy_name().to_owned()
    } else {
        ctx.client.player_name().to_owned()
    };
    let msg = renet_protocol::game7::NetMsgClStartInfo {
        name,
        clan: if dummy {
            cfg.dummy_clan.clone()
        } else {
            cfg.player_clan.clone()
        },
        country: if dummy {
            cfg.dummy_country
        } else {
            cfg.player_country
        },
        skin_part_names: names,
        use_custom_colors: uccs,
        skin_part_colors: colors,
    };
    if ctx
        .client
        .send_pack_msg(dummy as usize, &msg, MSGFLAG_VITAL | MSGFLAG_FLUSH, true)
        < 0
    {
        return;
    }
    ctx.gs.check_info[dummy as usize] = -1;
}

/// `SendSkinChange7(Dummy)`.
pub fn send_skin_change7(ctx: &mut Ctx<'_>, dummy: bool) {
    let cfg = ctx.config().clone();
    let (names, uccs, colors) = skin7_settings(&cfg, dummy);
    let msg = renet_protocol::game7::NetMsgClSkinChange {
        skin_part_names: names,
        use_custom_colors: uccs,
        skin_part_colors: colors,
    };
    if ctx
        .client
        .send_pack_msg(dummy as usize, &msg, MSGFLAG_VITAL | MSGFLAG_FLUSH, true)
        < 0
    {
        return;
    }
    ctx.gs.check_info[dummy as usize] = ctx.client.game_tick_speed();
}

/// `GotWantedSkin7(Dummy)`.
pub fn got_wanted_skin7(ctx: &mut Ctx<'_>, dummy: bool) -> bool {
    // validate the wanted skinparts before comparison because the skin
    // parts we compare against are also validated
    let cfg = ctx.config().clone();
    let (mut names, mut uccs, mut colors) = skin7_settings(&cfg, dummy);
    for n in &mut names {
        *n = crate::util::str_copy(n, renet_protocol::system7::MAX_SKIN_ARRAY_SIZE as usize);
    }
    let game_flags = ctx.gs.translation_context.game_flags;
    ctx.comps
        .skins7()
        .validate_skin_parts(&mut names, &mut uccs, &mut colors, game_flags);

    let local = ctx.gs.local_ids[dummy as usize];
    let sixup = &ctx.gs.clients[local as usize].sixup[ctx.dummy()];
    for part in 0..NUM_SKINPARTS {
        if sixup.skin_part_names[part] != names[part] {
            return false;
        }
        if sixup.use_custom_colors[part] != uccs[part] {
            return false;
        }
        if sixup.skin_part_colors[part] != colors[part] {
            return false;
        }
    }
    true
}

/// `SendInfo(Start)`.
pub fn send_info(ctx: &mut Ctx<'_>, start: bool) {
    if ctx.client.is_sixup() {
        if start {
            send_start_info7(ctx, false);
        } else {
            send_skin_change7(ctx, false);
        }
        return;
    }
    let cfg = ctx.client.config();
    let name = ctx.client.player_name().to_owned();
    if start {
        let msg = NetMsgClStartInfo {
            name,
            clan: cfg.player_clan.clone(),
            country: cfg.player_country,
            skin: cfg.player_skin.clone(),
            use_custom_color: cfg.player_use_custom_color,
            color_body: cfg.player_color_body as i32,
            color_feet: cfg.player_color_feet as i32,
        };
        ctx.client
            .send_pack_msg(CONN_MAIN, &msg, MSGFLAG_VITAL | MSGFLAG_FLUSH, false);
        ctx.gs.check_info[0] = -1;
    } else {
        let msg = NetMsgClChangeInfo {
            name,
            clan: cfg.player_clan.clone(),
            country: cfg.player_country,
            skin: cfg.player_skin.clone(),
            use_custom_color: cfg.player_use_custom_color,
            color_body: cfg.player_color_body as i32,
            color_feet: cfg.player_color_feet as i32,
        };
        ctx.client
            .send_pack_msg(CONN_MAIN, &msg, MSGFLAG_VITAL, false);
        ctx.gs.check_info[0] = ctx.client.game_tick_speed();
    }
}

/// `SendDummyInfo(Start)`.
pub fn send_dummy_info(ctx: &mut Ctx<'_>, start: bool) {
    if ctx.client.is_sixup() {
        if start {
            send_start_info7(ctx, true);
        } else {
            send_skin_change7(ctx, true);
        }
        return;
    }
    let name = ctx.client.dummy_name().to_owned();
    let cfg = ctx.client.config();
    if start {
        let msg = NetMsgClStartInfo {
            name,
            clan: cfg.dummy_clan.clone(),
            country: cfg.dummy_country,
            skin: cfg.dummy_skin.clone(),
            use_custom_color: cfg.dummy_use_custom_color,
            color_body: cfg.dummy_color_body as i32,
            color_feet: cfg.dummy_color_feet as i32,
        };
        ctx.client
            .send_pack_msg(CONN_DUMMY, &msg, MSGFLAG_VITAL, false);
        ctx.gs.check_info[1] = -1;
    } else {
        let msg = NetMsgClChangeInfo {
            name,
            clan: cfg.dummy_clan.clone(),
            country: cfg.dummy_country,
            skin: cfg.dummy_skin.clone(),
            use_custom_color: cfg.dummy_use_custom_color,
            color_body: cfg.dummy_color_body as i32,
            color_feet: cfg.dummy_color_feet as i32,
        };
        ctx.client
            .send_pack_msg(CONN_DUMMY, &msg, MSGFLAG_VITAL, false);
        ctx.gs.check_info[1] = ctx.client.game_tick_speed();
    }
}

/// `SendKill()`.
pub fn send_kill(client: &mut Client) {
    let msg = NetMsgClKill {};
    client.send_pack_msg_active(&msg, MSGFLAG_VITAL, false);

    if client.config().cl_dummy_copy_moves != 0 {
        let msg = MsgPacker::new(NETMSGTYPE_CL_KILL, false, false);
        let other = 1 - client.cl_dummy();
        client.send_msg(other, &msg, MSGFLAG_VITAL);
    }
}

/// `SendReadyChange7()`.
pub fn send_ready_change7(client: &mut Client) {
    if !client.is_sixup() {
        renet_client::logger::error(
            "client",
            "You have to be connected to a 0.7 server to use 'ready_change'",
        );
        return;
    }
    let msg = renet_protocol::game7::NetMsgClReadyChange {};
    client.send_pack_msg_active(&msg, MSGFLAG_VITAL, true);
}

// ---------------------------------------------------------------------------
// Hooks
// ---------------------------------------------------------------------------

/// `OnReset()`.
pub fn on_reset(ctx: &mut Ctx<'_>) {
    crate::snapshot::invalidate_snapshot(ctx);
    let gs = &mut *ctx.gs;

    gs.editor_movement_delay = 5;

    gs.predicted_tick = -1;
    gs.last_new_predicted_tick = [-1; NUM_DUMMIES];

    gs.last_round_start_tick = -1;
    gs.last_race_tick = -1;
    gs.last_flag_carrier_red = -4;
    gs.last_flag_carrier_blue = -4;

    gs.check_info = [-1; NUM_DUMMIES];

    gs.last_pos = [Vec2::default(); MAX];
    gs.last_active = [false; MAX];

    gs.game_over = false;
    gs.game_paused = false;

    gs.suppress_events = false;
    gs.new_tick = false;
    gs.new_predicted_tick = false;

    gs.flag_drop_tick = [0; 2];

    gs.server_mode = SERVERMODE_PURE;
    gs.game_info = GameInfo::default();

    gs.demo_spec_id = SPEC_FOLLOW;
    gs.local_character_pos = Vec2::new(0.0, 0.0);

    gs.predicted_prev_char.reset(None);
    gs.predicted_char.reset(None);

    gs.local_tune_zone = [-1; NUM_DUMMIES];
    gs.received_tuning = [false; NUM_DUMMIES];
    gs.expecting_tuning_for_zone = [-1; NUM_DUMMIES];
    gs.expecting_tuning_since = [0; NUM_DUMMIES];
    gs.tuning = [renet_game::TuningParams::default(); NUM_DUMMIES];

    gs.active_recordings = 0;

    for c in &mut gs.clients {
        c.reset_fields();
    }
    for s in gs.stats.iter_mut() {
        s.reset();
    }

    gs.next_change_info = [-1; NUM_DUMMIES];
    gs.local_ids = [-1; NUM_DUMMIES];
    gs.dummy_input = NetObjPlayerInput::default();
    gs.hammer_input = NetObjPlayerInput::default();
    gs.dummy_fire = 0;
    gs.received_ddnet_player = false;
    gs.received_ddnet_player_finish_times = false;
    gs.received_ddnet_player_finish_times_millis = false;

    let sv_team = ctx.client.config().sv_team;
    gs.teams.reset(sv_team);
    gs.game_world.clear();
    gs.game_world.world_config.infinite_ammo = true;
    gs.predicted_world.copy_world(&mut gs.game_world);
    gs.prev_predicted_world.copy_world(&mut gs.predicted_world);

    gs.snap_entities.clear();

    gs.ddrace_msg_sent = [false; NUM_DUMMIES];
    gs.show_others = [SHOW_OTHERS_NOT_SET; NUM_DUMMIES];
    gs.enable_spectator_count = [-1; NUM_DUMMIES];
    gs.last_update_tick = [0; MAX];

    gs.is_dummy_swapping = 0;
    gs.char_order.reset();
    gs.switch_state_team = [-1; NUM_DUMMIES];

    gs.map_best_time_seconds = finish_time::UNSET;
    gs.map_best_time_millis = 0;
    gs.map_description.clear();

    // m_MapBugs and m_aTuningList are reset in LoadMapSettings

    gs.last_show_distance_zoom = 0.0;
    gs.last_zoom = 0.0;
    gs.last_screen_aspect = 0.0;
    gs.last_deadzone = 0.0;
    gs.last_follow_factor = 0.0;
    gs.last_dummy_connected = false;

    gs.cursor_info.cursor_owner_id = -1;
    gs.cursor_info.num_samples = 0;

    ctx.for_all(|c, ctx| c.on_reset(ctx));

    // Editor()->ResetMentions(), ResetIngameMoved(): no editor

    ctx.gs.collision = renet_map::collision::Collision::default();
    ctx.gs.layers = None;
}

/// `UpdatePositions()`.
fn update_positions(ctx: &mut Ctx<'_>) {
    let d = ctx.dummy();
    let intra = ctx.client.intra_game_tick(d);
    // local character position
    if !predict(ctx)
        && let Some(id) = ctx.gs.snap.local_character_id
    {
        let ch = &ctx.gs.snap.characters[id];
        ctx.gs.local_character_pos = mix(
            Vec2::new(
                ch.prev.character_core.x as f32,
                ch.prev.character_core.y as f32,
            ),
            Vec2::new(
                ch.cur.character_core.x as f32,
                ch.cur.character_core.y as f32,
            ),
            intra,
        );
    }

    // spectator position
    if ctx.gs.snap.spec_info.active {
        let demo = ctx.client.state() == ClientState::DemoPlayback;
        if ctx.comps.multi_view().is_activated() {
            let mut mv = ctx.comps.multi_view.take().expect("multiview busy");
            mv.update_view(ctx);
            ctx.comps.multi_view = Some(mv);
        } else if demo
            && ctx.gs.demo_spec_id != SPEC_FOLLOW
            && ctx.gs.snap.spec_info.spectator_id != SPEC_FREEVIEW
        {
            let ch = &ctx.gs.snap.characters[ctx.gs.snap.spec_info.spectator_id as usize];
            ctx.gs.snap.spec_info.position = mix(
                Vec2::new(
                    ch.prev.character_core.x as f32,
                    ch.prev.character_core.y as f32,
                ),
                Vec2::new(
                    ch.cur.character_core.x as f32,
                    ch.cur.character_core.y as f32,
                ),
                intra,
            );
            ctx.gs.snap.spec_info.use_position = true;
        } else if let Some(si) = ctx.gs.snap.spectator_info
            && ((demo && ctx.gs.demo_spec_id == SPEC_FOLLOW)
                || (!demo && ctx.gs.snap.spec_info.spectator_id != SPEC_FREEVIEW))
        {
            if let Some(prev) = ctx.gs.snap.prev_spectator_info
                && prev.spectator_id == si.spectator_id
            {
                ctx.gs.snap.spec_info.position = mix(
                    Vec2::new(prev.x as f32, prev.y as f32),
                    Vec2::new(si.x as f32, si.y as f32),
                    intra,
                );
            } else {
                ctx.gs.snap.spec_info.position = Vec2::new(si.x as f32, si.y as f32);
            }
            ctx.gs.snap.spec_info.use_position = true;
        }
    }

    let mut mv = ctx.comps.multi_view.take().expect("multiview busy");
    mv.check_reset(ctx);
    ctx.comps.multi_view = Some(mv);

    crate::prediction::update_rendered_characters(ctx);
}

/// `OnRender()`.
pub fn on_render(ctx: &mut Ctx<'_>) {
    let cfg = ctx.client.config();
    let clear = renet_console::ColorHSLA::from_packed(
        if cfg.cl_overlay_entities != 0 {
            cfg.cl_background_entities_color
        } else {
            cfg.cl_background_color
        },
        false,
    )
    .to_rgba();
    ctx.media
        .graphics
        .borrow_mut()
        .clear(clear.x, clear.y, clear.z, false);

    // check if multi view got activated
    let mut mv = ctx.comps.multi_view.take().expect("multiview busy");
    mv.update_activation(ctx);
    ctx.comps.multi_view = Some(mv);

    // update the local character and spectate position
    update_positions(ctx);

    // display warnings
    if ctx.comps.menus().can_display_warning() {
        let warning = ctx
            .media
            .graphics
            .borrow()
            .current_warning()
            .map(|w| (w.title, w.msg, w.auto_hide))
            .or_else(|| {
                ctx.client
                    .current_warning()
                    .map(|w| (w.title, w.message, w.auto_hide))
            });
        if let Some((title, message, auto_hide)) = warning {
            let title = if title.is_empty() {
                localize("Warning")
            } else {
                title
            };
            let ok = localize("Ok");
            let dur = if auto_hide { 10_000_000_000 } else { 0 };
            crate::with_slot!(ctx, menus, |m, cx| m
                .popup_warning(cx, &title, &message, &ok, dur));
        }
    }

    // update camera data prior to CControls::OnRender to allow
    // CControls::m_aTargetPos to compensate using camera data
    let mut cam = ctx.comps.camera.take().expect("camera busy");
    cam.update_camera_ctx(ctx);
    ctx.comps.camera = Some(cam);

    crate::prediction::update_spectator_cursor(ctx);

    // render all systems
    ctx.for_all(|c, ctx| c.on_render(ctx));
    crate::ui_glue::with_ui(ctx, |ui, _| ui.on_render_tooltip());

    // clear all events/input for this frame
    ctx.client.input.state_mut().clear();

    let was_new_tick = ctx.gs.new_tick;

    // clear new tick flags
    ctx.gs.new_tick = false;
    ctx.gs.new_predicted_tick = false;

    if ctx.config().cl_dummy != 0 && !ctx.client.dummy_connected() {
        ctx.client.config_mut().cl_dummy = 0;
    }

    // resend player and dummy info if it was filtered by server
    if ctx.gs.local_ids[0] >= 0
        && ctx.client.state() == ClientState::Online
        && !ctx.comps.menus().is_active()
        && was_new_tick
    {
        if ctx.gs.check_info[0] == 0 {
            if ctx.client.is_sixup() {
                if !got_wanted_skin7(ctx, false) {
                    send_skin_change7(ctx, false);
                } else {
                    ctx.gs.check_info[0] = -1;
                }
            } else {
                let c = &ctx.gs.clients[ctx.gs.local_ids[0] as usize];
                let cfg = ctx.client.config();
                if c.name != ctx.client.player_name()
                    || c.clan != cfg.player_clan
                    || c.country != cfg.player_country
                    || c.skin_name != cfg.player_skin
                    || c.use_custom_color != cfg.player_use_custom_color
                    || c.color_body != cfg.player_color_body as i32
                    || c.color_feet != cfg.player_color_feet as i32
                {
                    send_info(ctx, false);
                } else {
                    ctx.gs.check_info[0] = -1;
                }
            }
        }

        if ctx.gs.check_info[0] > 0 {
            let diff = ctx
                .client
                .game_tick(0)
                .wrapping_sub(ctx.client.prev_game_tick(0));
            ctx.gs.check_info[0] -= diff.min(ctx.gs.check_info[0]);
        }

        if ctx.gs.local_ids[1] >= 0 {
            if ctx.gs.check_info[1] == 0 {
                if ctx.client.is_sixup() {
                    if !got_wanted_skin7(ctx, true) {
                        send_skin_change7(ctx, true);
                    } else {
                        ctx.gs.check_info[1] = -1;
                    }
                } else {
                    let dummy_name = ctx.client.dummy_name().to_owned();
                    let c = &ctx.gs.clients[ctx.gs.local_ids[1] as usize];
                    let cfg = ctx.client.config();
                    if c.name != dummy_name
                        || c.clan != cfg.dummy_clan
                        || c.country != cfg.dummy_country
                        || c.skin_name != cfg.dummy_skin
                        || c.use_custom_color != cfg.dummy_use_custom_color
                        || c.color_body != cfg.dummy_color_body as i32
                        || c.color_feet != cfg.dummy_color_feet as i32
                    {
                        send_dummy_info(ctx, false);
                    } else {
                        ctx.gs.check_info[1] = -1;
                    }
                }
            }

            if ctx.gs.check_info[1] > 0 {
                let diff = ctx
                    .client
                    .game_tick(1)
                    .wrapping_sub(ctx.client.prev_game_tick(1));
                ctx.gs.check_info[1] -= diff.min(ctx.gs.check_info[1]);
            }
        }
    }

    crate::skins_glue::update_managed_tee_render_infos(ctx.gs);
}

/// `OnInput(Event)`: the input chain.
pub fn on_input(ctx: &mut Ctx<'_>, event: &InputEvent) {
    for id in crate::component::INPUT_ORDER {
        // Events with flag `FLAG_RELEASE` must always be forwarded to all
        // components so keys being released can be handled in all
        // components also after some components have been disabled.
        let handled = ctx.with_component(id, |c, ctx| c.on_input(ctx, event));
        ctx.run_pending();
        if handled && (event.flags & !FLAG_RELEASE) != 0 {
            break;
        }
    }
}

/// `OnUpdate()`.
pub fn on_update(ctx: &mut Ctx<'_>) {
    handle_language_changed(ctx);

    // handle mouse movement (`Input()->CursorRelative`: the mouse, then the
    // active joystick)
    let cursor = match ctx.client.input.cursor_relative() {
        Some((x, y, renet_client::CursorType::Mouse)) => (x, y, CursorType::Mouse),
        Some((x, y, renet_client::CursorType::Joystick)) => (x, y, CursorType::Joystick),
        None => (0.0f32, 0.0f32, CursorType::None),
    };
    if cursor.2 != CursorType::None {
        for id in crate::component::INPUT_ORDER {
            if ctx.with_component(id, |c, ctx| {
                c.on_cursor_move(ctx, cursor.0, cursor.1, cursor.2)
            }) {
                break;
            }
        }
    }

    // handle touch events
    let mut touch: Vec<crate::component::TouchFingerState> = ctx
        .client
        .input
        .state()
        .touch_finger_states()
        .iter()
        .map(Into::into)
        .collect();
    for id in crate::component::INPUT_ORDER {
        if ctx.with_component(id, |c, ctx| c.on_touch_state(ctx, &mut touch)) {
            ctx.client.input.state_mut().clear_touch_deltas();
        }
    }

    ctx.comps.controls().mouse_on_action = [false; NUM_DUMMIES];

    // handle key presses
    let mut events = Vec::new();
    ctx.client
        .input
        .state()
        .consume_events(|e| events.push(e.clone()));
    for e in &events {
        on_input(ctx, e);
    }

    if ctx.config().cl_sub_tick_aiming != 0 {
        let controls = ctx.comps.controls();
        for dummy in 0..NUM_DUMMIES {
            if controls.mouse_on_action[dummy] {
                controls.mouse_pos_on_action[dummy] = controls.mouse_pos[dummy];
            }
        }
    }

    ctx.for_all(|c, ctx| c.on_update(ctx));

    with_local_server(ctx, |ls, ctx| ls.update(ctx));
}

/// `GameClient()->m_LocalServer` (kept in the game state, outside the
/// component list).
pub fn with_local_server<R>(
    ctx: &mut Ctx<'_>,
    f: impl FnOnce(&mut LocalServer, &mut Ctx<'_>) -> R,
) -> R {
    let mut ls = std::mem::take(&mut ctx.gs.local_server);
    let r = f(&mut ls, ctx);
    ctx.gs.local_server = ls;
    r
}

/// `HandleLanguageChanged()`.
pub fn handle_language_changed(ctx: &mut Ctx<'_>) {
    if !ctx.gs.language_changed {
        return;
    }
    ctx.gs.language_changed = false;

    let file = ctx.config().cl_languagefile.clone();
    let storage = ctx.client.storage.clone();
    crate::localization::with_localization(|l| l.load(&file, &storage));
    if let Some(text) = &ctx.media.text {
        let lang = ctx.config().cl_languagefile.clone();
        let mut g = ctx.media.graphics.borrow_mut();
        text.borrow_mut().set_font_language_variant(&mut g, &lang);
    }
    // Clear all text containers
    ctx.cmds.push_top(|gc, client| client.on_window_resize(gc));
}

/// `OnDummySwap()`.
pub fn on_dummy_swap(ctx: &mut Ctx<'_>) {
    let cfg = ctx.client.config();
    let cl_dummy = ctx.dummy();
    if cfg.cl_dummy_resetonswitch != 0 {
        let player_or_dummy = if cfg.cl_dummy_resetonswitch == 2 {
            cl_dummy
        } else {
            1 - cl_dummy
        };
        let controls = ctx.comps.controls();
        controls.reset_input(player_or_dummy);
        controls.input_data[player_or_dummy].hook = 0;
    }
    let prev_dummy_fire = ctx.gs.dummy_input.fire;
    let controls = ctx.comps.controls();
    ctx.gs.dummy_input = controls.input_data[1 - cl_dummy];
    controls.input_data[cl_dummy].fire = prev_dummy_fire;
    ctx.gs.is_dummy_swapping = 1;
}

/// `OnSnapInput(pData, Dummy, Force)`.
pub fn on_snap_input(ctx: &mut Ctx<'_>, data: &mut [i32], dummy: bool, force: bool) -> i32 {
    if !dummy {
        let mut controls = ctx.comps.controls.take().expect("controls busy");
        let r = controls.snap_input(ctx, data);
        ctx.comps.controls = Some(controls);
        return r;
    }
    let d = ctx.dummy();
    if ctx.gs.local_ids[1 - d] < 0 {
        return 0;
    }

    let cfg = ctx.client.config();
    let gs = &mut *ctx.gs;
    if cfg.cl_dummy_hammer == 0 {
        if gs.dummy_fire != 0 {
            gs.dummy_input.fire = (gs.hammer_input.fire.wrapping_add(1)) & !1;
            gs.dummy_fire = 0;
        }

        if !force
            && (gs.dummy_input.direction == 0
                && gs.dummy_input.jump == 0
                && gs.dummy_input.hook == 0)
        {
            return 0;
        }

        let ints = obj_ints(&gs.dummy_input);
        data[..ints.len()].copy_from_slice(ints);
        std::mem::size_of::<NetObjPlayerInput>() as i32
    } else {
        if !gs.dummy_fire.is_multiple_of(25) {
            gs.dummy_fire = gs.dummy_fire.wrapping_add(1);
            return 0;
        }
        gs.dummy_fire = gs.dummy_fire.wrapping_add(1);

        gs.hammer_input.fire = (gs.hammer_input.fire.wrapping_add(1)) | 1;
        gs.hammer_input.wanted_weapon = WEAPON_HAMMER + 1;
        if cfg.cl_dummy_restore_weapon == 0 {
            gs.dummy_input.wanted_weapon = WEAPON_HAMMER + 1;
        }

        let dir = gs.local_character_pos - gs.clients[gs.local_ids[1 - d] as usize].predicted.pos;
        gs.hammer_input.target_x = dir.x as i32;
        gs.hammer_input.target_y = dir.y as i32;

        let ints = obj_ints(&gs.hammer_input);
        data[..ints.len()].copy_from_slice(ints);
        std::mem::size_of::<NetObjPlayerInput>() as i32
    }
}

/// `LoadMapSettings()`.
fn load_map_settings(ctx: &mut Ctx<'_>) {
    let map = ctx.client.map();
    let (name, size, sha) = (map.base_name().to_owned(), map.size(), map.sha256());
    ctx.gs.map_bugs = renet_map::mapbugs::MapBugs::create(&name, size, sha);

    // Reset Tunezones
    for t in ctx.gs.tuning_list.iter_mut() {
        *t = renet_game::TuningParams::default();
        t.set_by_name("gun_curvature", 0.0);
        t.set_by_name("gun_speed", 1400.0);
        t.set_by_name("shotgun_curvature", 0.0);
        t.set_by_name("shotgun_speed", 500.0);
        t.set_by_name("shotgun_speeddiff", 0.0);
    }

    // Load map tunings
    let mut lines: Vec<String> = Vec::new();
    if let Some(map) = ctx.client.map_mut().get_mut() {
        let (start, num) = map.get_type(renet_map::mapitems::MAPITEMTYPE_INFO);
        for i in start..start + num {
            let item = map.item(i);
            let item_id = item.id;
            let item_size = map.item_size(i);
            if item_id != 0 {
                continue;
            }
            let info_size = std::mem::size_of::<renet_map::mapitems::MapItemInfoSettings>() as i32;
            if item_size < info_size {
                break;
            }
            let info: renet_map::mapitems::MapItemInfoSettings = map.item_as(i);
            if info.settings <= -1 {
                break;
            }
            let data_size = map.data_size(info.settings).max(0) as usize;
            if let Some(data) = map.data(info.settings) {
                let data = &data[..data_size.min(data.len())];
                let mut pos = 0;
                while pos < data.len() {
                    let end = data[pos..]
                        .iter()
                        .position(|&b| b == 0)
                        .map_or(data.len(), |e| pos + e);
                    lines.push(String::from_utf8_lossy(&data[pos..end]).into_owned());
                    pos = end + 1;
                }
            }
            map.unload_data(info.settings);
            break;
        }
    }
    if !lines.is_empty() {
        ctx.client
            .console
            .set_unknown_command_callback(Some(std::rc::Rc::new(|_, _| true)));
        for line in &lines {
            ctx.client.console.execute_line(line, CLIENT_ID_GAME, true);
            ctx.run_pending();
        }
        ctx.client.console.set_unknown_command_callback(None);
    }
}

/// `OnConnected()`.
pub fn on_connected(ctx: &mut Ctx<'_>) {
    let caption = if ctx.client.state() == ClientState::DemoPlayback {
        localize("Preparing demo playback")
    } else {
        localize("Connected")
    };
    let load_map_content = localize("Initializing map logic");
    // render loading before skip is calculated
    crate::with_slot!(ctx, menus, |m, cx| m.render_loading(
        cx,
        &caption,
        &load_map_content,
        0
    ));
    if let Some(map) = ctx.client.map_mut().get_mut() {
        let layers = renet_map::layers::Layers::new(map, false, true);
        ctx.gs.collision = renet_map::collision::Collision::new(map, &layers);
        ctx.gs.layers = Some(layers);
    }
    let highest = ctx.gs.collision.highest_switch_number;
    ctx.gs.game_world.core.init_switchers(highest);
    ctx.gs.game_world.predicted_events.clear();
    ctx.gs.race_helper.init(&ctx.gs.collision);

    // render loading before going through all components
    crate::with_slot!(ctx, menus, |m, cx| m.render_loading(
        cx,
        &caption,
        &load_map_content,
        0
    ));
    for id in RENDER_ORDER {
        ctx.with_component(id, |c, ctx| {
            c.on_map_load(ctx);
            c.on_reset(ctx);
        });
        ctx.run_pending();
    }
    // Ui()->OnReset(): the UI port resets itself

    let cm = ctx.client.config_manager.clone();
    cm.borrow().reset_game_settings(&mut ctx.client.console);
    load_map_settings(ctx);

    if ctx.client.state() != ClientState::DemoPlayback {
        ctx.client
            .set_loading_state_detail(LoadingStateDetail::GettingReady);
        let msg = localize("Sending initial client info");
        crate::with_slot!(ctx, menus, |m, cx| m.render_loading(cx, &caption, &msg, 0));

        // send the initial info
        send_info(ctx, true);
        // we should keep this in for now, because otherwise you can't
        // spectate people at start as the other info 64 packet is only
        // sent after the first snap
        ctx.client.rcon("crashmeplx");

        crate::components::local_server::rcon_auth_if_possible(ctx);
    }
}

/// The part of `OnMessage` after translation, for a message of the main
/// connection or the dummy (`dummy`).
fn on_game_message(
    ctx: &mut Ctx<'_>,
    msg: &NetMsg,
    unpacker: &mut Unpacker<'_>,
    conn: usize,
    dummy: bool,
) -> bool {
    let msg_id = msg.msg_id();
    if let NetMsg::SvChangeInfoCooldown(m) = msg {
        ctx.gs.next_change_info[conn] = m.wait_until;
        return false;
    }

    if dummy {
        match msg {
            NetMsg::SvReadyToEnter(_) => return true,
            NetMsg::SvChat(m) if ctx.gs.local_ids[0] >= 0 && ctx.gs.local_ids[1] >= 0 => {
                let l0 = ctx.gs.local_ids[0];
                let l1 = ctx.gs.local_ids[1];
                if (m.team == 1
                    && (ctx.gs.clients[l0 as usize].team != ctx.gs.clients[l1 as usize].team
                        || ctx.gs.teams.team(l0) != ctx.gs.teams.team(l1)))
                    || m.team > 1
                {
                    ctx.with_component(crate::component::ComponentId::Chat, |c, ctx| {
                        c.on_message(ctx, msg)
                    });
                }
            }
            NetMsg::SvModeratorAlert(_) => {
                ctx.with_component(crate::component::ComponentId::ImportantAlert, |c, ctx| {
                    c.on_message(ctx, msg)
                });
            }
            _ => {}
        }
        return false; // no need of all that stuff for the dummy
    }

    // TODO: this should be done smarter
    ctx.for_all(|c, ctx| c.on_message(ctx, msg));

    match msg {
        NetMsg::SvReadyToEnter(_) => return true,
        NetMsg::SvEmoticon(m) => {
            let tick = ctx.client.game_tick(conn);
            let frac = ctx.client.intra_game_tick_since_prev(conn);
            let c = &mut ctx.gs.clients[m.client_id as usize];
            c.emoticon = m.emoticon;
            c.emoticon_start_tick = tick;
            c.emoticon_start_fraction = frac;
        }
        NetMsg::SvSoundGlobal(m) => {
            if ctx.gs.suppress_events {
                return false;
            }
            // don't enqueue pseudo-global sounds from demos (created by PlayAndRecord)
            let snd_game = ctx.config().snd_game != 0;
            if m.sound_id == SOUND_CTF_DROP
                || m.sound_id == SOUND_CTF_RETURN
                || m.sound_id == SOUND_CTF_CAPTURE
                || m.sound_id == SOUND_CTF_GRAB_EN
                || m.sound_id == SOUND_CTF_GRAB_PL
            {
                if snd_game {
                    let mut s = ctx.comps.sounds.take().expect("sounds busy");
                    s.enqueue(ctx, renet_sound::components::CHN_GLOBAL, m.sound_id);
                    ctx.comps.sounds = Some(s);
                }
            } else if snd_game {
                let mut s = ctx.comps.sounds.take().expect("sounds busy");
                s.play(ctx, renet_sound::components::CHN_GLOBAL, m.sound_id, 1.0);
                ctx.comps.sounds = Some(s);
            }
        }
        NetMsg::SvTeamsState(_) | NetMsg::SvTeamsStateLegacy(_) => {
            let mut i = 0;
            while i < MAX_CLIENTS {
                let team = unpacker.get_int();
                if !unpacker.error()
                    && (renet_game::teams::TEAM_FLOCK..renet_game::teams::NUM_DDRACE_TEAMS)
                        .contains(&team)
                {
                    ctx.gs.teams.set_team(i, team);
                } else {
                    ctx.gs.teams.set_team(i, 0);
                    break;
                }
                i += 1;
            }

            if i <= VANILLA_MAX_CLIENTS {
                ctx.gs.teams.num_ddrace_teams = VANILLA_MAX_CLIENTS + 1;
            }

            ctx.comps.ghost().allow_restart = true;
            ctx.comps.race_demo().allow_restart = true;
        }
        NetMsg::SvKillMsg(m) => {
            // reset character prediction
            if !(ctx.gs.game_world.world_config.is_fng && m.weapon == WEAPON_LASER) {
                ctx.gs.char_order.give_weak(m.victim);
                crate::prediction::reset_prediction(ctx, m.victim);
                crate::prediction::release_hooked(ctx, m.victim);
            }
        }
        NetMsg::SvKillMsgTeam(m) => {
            // reset prediction
            let mut strong_weak_sorted: Vec<(i32, i32)> = Vec::new();
            for i in 0..MAX_CLIENTS {
                if ctx.gs.teams.team(i) == m.team {
                    if let Some(e) = ctx.gs.game_world.character_by_id(i) {
                        crate::prediction::reset_prediction(ctx, i);
                        let swid = match &ctx.gs.game_world.entity(e).kind {
                            renet_game::prediction::EntityKind::Character(c) => c.strong_weak_id,
                            _ => 0,
                        };
                        strong_weak_sorted.push((i, if m.first == i { MAX_CLIENTS } else { swid }));
                    }
                    crate::prediction::release_hooked(ctx, i);
                }
            }
            // std::stable_sort descending by .second
            strong_weak_sorted.sort_by_key(|p| std::cmp::Reverse(p.1));
            for (id, _) in strong_weak_sorted {
                ctx.gs.char_order.give_weak(id);
            }
        }
        NetMsg::SvMapSoundGlobal(m) => {
            if ctx.gs.suppress_events {
                return false;
            }
            let mut ms = ctx.comps.map_sounds.take().expect("mapsounds busy");
            ms.play(ctx, renet_sound::components::CHN_GLOBAL, m.sound_id);
            ctx.comps.map_sounds = Some(ms);
        }
        NetMsg::SvPreInput(m) => {
            ctx.gs.clients[m.owner as usize].pre_inputs[m.intended_tick.rem_euclid(200) as usize] =
                m.clone();
        }
        NetMsg::SvSaveCode(m) => on_save_code_net_message(ctx, m),
        NetMsg::SvRecord(NetMsgSvRecord {
            server_time_best, ..
        })
        | NetMsg::SvRecordLegacy(NetMsgSvRecordLegacy {
            server_time_best, ..
        }) => {
            if *server_time_best > 0 {
                ctx.gs.map_best_time_seconds = server_time_best / 100;
                ctx.gs.map_best_time_millis = (server_time_best % 100) * 10;
            }
            // some PvP mods based on DDNet accidentally send a best time
            // of 0, despite having no finished races
        }
        NetMsg::SvMapInfo(m) => {
            ctx.gs.map_description = crate::util::str_copy(&m.description, 512);
        }
        _ => {}
    }
    let _ = msg_id;
    false
}

/// `OnSaveCodeNetMessage(pMsg)`.
fn on_save_code_net_message(ctx: &mut Ctx<'_>, msg: &NetMsgSvSaveCode) {
    let add = |ctx: &mut Ctx<'_>, line: &str| {
        crate::with_slot!(ctx, chat, |c, cx| c.add_line(cx, -1, TEAM_ALL, line));
    };
    if !msg.error.is_empty() {
        add(ctx, &msg.error);
    }

    let state = msg.state;
    let code_or_generated = if !msg.code.is_empty() {
        &msg.code
    } else {
        &msg.generated_code
    };
    if state == SAVESTATE_PENDING {
        let line = if msg.code.is_empty() {
            localize("Team save in progress. You'll be able to load with '/load %s'").replacen(
                "%s",
                &msg.generated_code,
                1,
            )
        } else {
            localize("Team save in progress. You'll be able to load with '/load %s' if save is successful or with '/load %s' if it fails")
                .replacen("%s", &msg.code, 1)
                .replacen("%s", &msg.generated_code, 1)
        };
        add(ctx, &line);
    } else if state == SAVESTATE_DONE {
        let line = if msg.server_name.is_empty() {
            format!(
                "Team successfully saved by {}. Use '/load {}' to continue",
                msg.save_requester, code_or_generated
            )
        } else {
            format!(
                "Team successfully saved by {}. Use '/load {}' on {} to continue",
                msg.save_requester, code_or_generated, msg.server_name
            )
        };
        add(ctx, &line);
    } else if state == SAVESTATE_FALLBACKFILE {
        let line = if msg.server_name.is_empty() {
            localize("Team successfully saved by %s. The database connection failed, using generated save code instead to avoid collisions. Use '/load %s' to continue")
                .replacen("%s", &msg.save_requester, 1)
                .replacen("%s", &msg.generated_code, 1)
        } else {
            localize("Team successfully saved by %s. The database connection failed, using generated save code instead to avoid collisions. Use '/load %s' on %s to continue")
                .replacen("%s", &msg.save_requester, 1)
                .replacen("%s", &msg.generated_code, 1)
                .replacen("%s", &msg.server_name, 1)
        };
        add(ctx, &line);
    } else if state == SAVESTATE_ERROR {
        add(ctx, &localize("Save failed!"));
    }

    if state != SAVESTATE_PENDING
        && state != SAVESTATE_ERROR
        && ctx.client.state() != ClientState::DemoPlayback
    {
        let code = code_or_generated.clone();
        store_save(ctx, &msg.team_members, &code);
    }
}

/// `StoreSave(pTeamMembers, pGeneratedCode)`.
fn store_save(ctx: &mut Ctx<'_>, team_members: &str, generated_code: &str) {
    const SAVES_FILE: &str = "ddnet-saves.txt";
    const SAVES_HEADER: [&str; 4] = ["Time", "Players", "Map", "Code"];

    let timestamp = chrono_like_timestamp();
    let storage = ctx.client.storage.clone();
    let saves_file_exists = storage.file_exists(SAVES_FILE, renet_engine::storage::TYPE_SAVE);
    let Some((mut file, _)) = storage.open_file(
        SAVES_FILE,
        renet_engine::storage::IOFLAG_APPEND,
        renet_engine::storage::TYPE_SAVE,
    ) else {
        renet_client::logger::error(
            "saves",
            &format!("Failed to open the saves file '{SAVES_FILE}'"),
        );
        return;
    };

    let map_name = ctx.client.map().base_name().to_owned();
    let columns = [
        timestamp.as_str(),
        team_members,
        map_name.as_str(),
        generated_code,
    ];

    use std::io::Write;
    if !saves_file_exists {
        let _ = file.write_all(csv_line(&SAVES_HEADER).as_bytes());
    }
    let _ = file.write_all(csv_line(&columns).as_bytes());
}

/// `CsvWrite`: quotes columns that contain `"`, `,` or a newline.
pub fn csv_line(columns: &[&str]) -> String {
    let mut out = String::new();
    for (i, c) in columns.iter().enumerate() {
        if i != 0 {
            out.push(',');
        }
        if c.contains(['"', ',', '\n']) {
            out.push('"');
            out.push_str(&c.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(c);
        }
    }
    out.push('\n');
    out
}

/// `str_timestamp_format(TimestampFormat::SPACE)`: `%Y-%m-%d %H:%M:%S`.
fn chrono_like_timestamp() -> String {
    crate::util::timestamp_space()
}

/// `CChat::StoreSave(pText)` (the deprecated chat-based save store).
pub fn chat_store_save(ctx: &mut Ctx<'_>, text: &str) {
    const SAVES_FILE: &str = "ddnet-saves.txt";
    const SAVES_HEADER: [&str; 4] = ["Time", "Player", "Map", "Code"];
    use crate::util::str_find;
    let t = text.as_bytes();
    let start = str_find(t, b"Team successfully saved by ");
    let mid = str_find(t, b". Use '/load ");
    let on = str_find(t, b"' on ");
    let end = str_find(
        t,
        if on.is_some() {
            b" to continue" as &[u8]
        } else {
            b"' to continue"
        },
    );
    let (Some(start), Some(mid), Some(end)) = (start, mid, end) else {
        return;
    };
    if mid < start || end < mid || on.is_some_and(|on| on < mid || end < on) {
        return;
    }
    // str_truncate(aName, 16, pStart + 27, pMid - pStart - 27)
    let trunc = |from: usize, len: isize, size: usize| -> String {
        let len = len.max(0) as usize;
        let to = (from + len).min(t.len());
        let bytes = &t[from.min(to)..to];
        crate::util::str_copy(&String::from_utf8_lossy(bytes), size.min(len + 1))
    };
    let name = trunc(start + 27, mid as isize - start as isize - 27, 16);
    let code = trunc(mid + 13, on.unwrap_or(end) as isize - mid as isize - 13, 64);
    let timestamp = chrono_like_timestamp();
    let storage = ctx.client.storage.clone();
    let saves_file_exists = storage.file_exists(SAVES_FILE, renet_engine::storage::TYPE_SAVE);
    let Some((mut file, _)) = storage.open_file(
        SAVES_FILE,
        renet_engine::storage::IOFLAG_APPEND,
        renet_engine::storage::TYPE_SAVE,
    ) else {
        return;
    };
    let map_name = ctx.client.map().base_name().to_owned();
    let columns = [
        timestamp.as_str(),
        name.as_str(),
        map_name.as_str(),
        code.as_str(),
    ];
    use std::io::Write;
    if !saves_file_exists {
        let _ = file.write_all(csv_line(&SAVES_HEADER).as_bytes());
    }
    let _ = file.write_all(csv_line(&columns).as_bytes());
}

impl EngineGameClient for GameClient {
    fn on_console_init(&mut self, client: &mut Client) {
        let mut ctx = self.ctx(client);

        // add basic console commands
        ctx.register(
            "team",
            "i[team-id]",
            CFGFLAG_CLIENT,
            "Switch team",
            |_, r| {
                let team = r.get_integer(0);
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    send_switch_team(ctx.client, team)
                }))
            },
        );
        ctx.register(
            "kill",
            "",
            CFGFLAG_CLIENT,
            "Kill yourself to restart",
            |_, _| Some(Box::new(|ctx: &mut Ctx<'_>| send_kill(ctx.client))),
        );
        ctx.register(
            "ready_change",
            "",
            CFGFLAG_CLIENT,
            "Change ready state (0.7 only)",
            |_, _| {
                Some(Box::new(|ctx: &mut Ctx<'_>| {
                    if ctx.client.state() == ClientState::Online {
                        send_ready_change7(ctx.client);
                    }
                }))
            },
        );

        // register game commands to allow the client prediction to load
        // settings from the map
        ctx.register(
            "tune",
            "s[tuning] ?f[value]",
            CFGFLAG_GAME,
            "Tune variable to value",
            |_, r| {
                let name = r.get_string(0).to_owned();
                if r.num_arguments() == 2 {
                    let value = r.get_float(1);
                    Some(Box::new(move |ctx: &mut Ctx<'_>| {
                        ctx.gs.tuning_list[0].set_by_name(&name, value);
                    }))
                } else {
                    None
                }
            },
        );
        ctx.register(
            "tune_zone",
            "i[zone] s[tuning] f[value]",
            CFGFLAG_GAME,
            "Tune in zone a variable to value",
            |_, r| {
                let list = r.get_integer(0);
                let name = r.get_string(1).to_owned();
                let value = r.get_float(2);
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    if (0..NUM_TUNEZONES as i32).contains(&list) {
                        ctx.gs.tuning_list[list as usize].set_by_name(&name, value);
                    }
                }))
            },
        );
        ctx.register(
            "mapbug",
            "s[mapbug]",
            CFGFLAG_GAME,
            "Enable map compatibility mode using the specified bug (example: grenade-doubleexplosion@ddnet.tw)",
            |_, r| {
                let name = r.get_string(0).to_owned();
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    use renet_map::mapbugs::MapBugUpdate;
                    match ctx.gs.map_bugs.update(&name) {
                        MapBugUpdate::Ok => {}
                        MapBugUpdate::Overridden => {
                            renet_client::logger::debug("mapbugs", "map-internal setting overridden by database")
                        }
                        MapBugUpdate::NotFound => {
                            renet_client::logger::debug("mapbugs", &format!("unknown map bug '{name}', ignoring"))
                        }
                    }
                }))
            },
        );

        // OnInterfacesInit of every component is the construction here.

        // let all the other components register their console commands
        for id in RENDER_ORDER {
            ctx.with_component(id, |c, ctx| c.on_console_init(ctx));
        }

        ctx.chain("cl_languagefile", |_, r| {
            // the language changes when the value changes after start
            (r.num_arguments() > 0).then(|| {
                Box::new(|ctx: &mut Ctx<'_>| {
                    ctx.gs.language_changed = true;
                }) as _
            })
        });

        for name in [
            "player_name",
            "player_clan",
            "player_country",
            "player_use_custom_color",
            "player_color_body",
            "player_color_feet",
            "player_skin",
            "player7_skin",
            "player7_skin_body",
            "player7_skin_marking",
            "player7_skin_decoration",
            "player7_skin_hands",
            "player7_skin_feet",
            "player7_skin_eyes",
            "player7_color_body",
            "player7_color_marking",
            "player7_color_decoration",
            "player7_color_hands",
            "player7_color_feet",
            "player7_color_eyes",
            "player7_use_custom_color_body",
            "player7_use_custom_color_marking",
            "player7_use_custom_color_decoration",
            "player7_use_custom_color_hands",
            "player7_use_custom_color_feet",
            "player7_use_custom_color_eyes",
        ] {
            ctx.chain(name, |_, r| {
                (r.num_arguments() > 0)
                    .then(|| Box::new(|ctx: &mut Ctx<'_>| send_info(ctx, false)) as _)
            });
        }

        for name in [
            "dummy_name",
            "dummy_clan",
            "dummy_country",
            "dummy_use_custom_color",
            "dummy_color_body",
            "dummy_color_feet",
            "dummy_skin",
            "dummy7_skin",
            "dummy7_skin_body",
            "dummy7_skin_marking",
            "dummy7_skin_decoration",
            "dummy7_skin_hands",
            "dummy7_skin_feet",
            "dummy7_skin_eyes",
            "dummy7_color_body",
            "dummy7_color_marking",
            "dummy7_color_decoration",
            "dummy7_color_hands",
            "dummy7_color_feet",
            "dummy7_color_eyes",
            "dummy7_use_custom_color_body",
            "dummy7_use_custom_color_marking",
            "dummy7_use_custom_color_decoration",
            "dummy7_use_custom_color_hands",
            "dummy7_use_custom_color_feet",
            "dummy7_use_custom_color_eyes",
        ] {
            ctx.chain(name, |_, r| {
                (r.num_arguments() > 0)
                    .then(|| Box::new(|ctx: &mut Ctx<'_>| send_dummy_info(ctx, false)) as _)
            });
        }

        for name in [
            "cl_skin_download_url",
            "cl_skin_community_download_url",
            "cl_skin_prefix",
            "cl_download_skins",
            "cl_download_community_skins",
            "cl_vanilla_skins_only",
        ] {
            ctx.chain(name, |_, r| {
                (r.num_arguments() > 0).then(|| {
                    Box::new(|ctx: &mut Ctx<'_>| {
                        if ctx.comps.menus().is_init() {
                            crate::skins_glue::refresh_skins(
                                ctx,
                                renet_render::render_tools::SkinDescriptor::FLAG_SIX,
                            );
                        }
                    }) as _
                })
            });
        }
        ctx.chain("events", |_, r| {
            (r.num_arguments() > 0).then(|| {
                Box::new(|ctx: &mut Ctx<'_>| {
                    if ctx.comps.menus().is_init() {
                        let mut skins = ctx.comps.skins.take().expect("skins busy");
                        skins.refresh_event_skins(ctx);
                        ctx.comps.skins = Some(skins);
                        crate::skins_glue::refresh_skins(
                            ctx,
                            renet_render::render_tools::SkinDescriptor::FLAG_SIX,
                        );
                    }
                }) as _
            })
        });

        ctx.chain("cl_dummy", |_, r| {
            (r.num_arguments() > 0).then(|| {
                Box::new(|ctx: &mut Ctx<'_>| {
                    if ctx.config().cl_dummy != 0 && !ctx.client.dummy_connected() {
                        ctx.client.config_mut().cl_dummy = 0;
                    }
                }) as _
            })
        });

        // cl_menu_map: ConchainMenuMap replaces the setter; the menu
        // background reloads when the value changes.
        let q = ctx.cmds.clone();
        ctx.client.console.chain(
            "cl_menu_map",
            std::rc::Rc::new(move |c, r, next| {
                if r.num_arguments() > 0 {
                    let v = r.get_string(0).to_owned();
                    if c.config.cl_menu_map != v {
                        c.config.cl_menu_map = v;
                        q.push_ctx(|ctx| {
                            crate::with_slot!(ctx, menu_background, |m, cx| m
                                .load_menu_background(cx));
                        });
                    }
                } else {
                    next(c, r);
                }
            }),
        );

        // what the console callbacks queued while registering
        ctx.run_pending();
    }

    fn initialize_language(&mut self, client: &mut Client) {
        // set the language
        let storage = client.storage.clone();
        crate::localization::with_localization(|l| {
            l.load_index_file(&storage);
            if client.config().cl_show_welcome != 0
                && let Some(f) = l.select_default_language()
            {
                client.config_mut().cl_languagefile = renet_console::cstr::copy_trunc_str(&f, 255);
            }
            let file = client.config().cl_languagefile.clone();
            l.load(&file, &storage);
        });

        // The text renderer needs the initialized graphics (the engine
        // initializes graphics right before this call).
        if self.media.text.is_none() && self.media.create_text {
            match renet_text::TextRender::new(&mut self.media.graphics.borrow_mut()) {
                Ok(t) => {
                    self.media.text = Some(std::rc::Rc::new(std::cell::RefCell::new(t)));
                    *self.media.engine_text.borrow_mut() = self.media.text.clone();
                }
                Err(e) => renet_client::logger::error(
                    "textrender",
                    &format!("could not create the text renderer: {e:?}"),
                ),
            }
        }
    }

    fn force_update_console_remote_completion_suggestions(&mut self, client: &mut Client) {
        let mut ctx = self.ctx(client);
        crate::with_slot!(&mut ctx, game_console, |g, cx| g
            .force_update_remote_completion_suggestions(cx));
    }

    fn on_init(&mut self, client: &mut Client) {
        self.process_pending(client);
        let on_init_start = time_get();
        crate::init::on_init(self, client);
        // `m_pEditor->Init()`
        if let Some(text) = &self.media.text {
            let mut editor = renet_editor::Editor::new(
                self.media.graphics.clone(),
                text.clone(),
                self.media.sound.clone(),
                client.storage.clone(),
                self.gs.image_textures.clone(),
            );
            editor.localize = Box::new(crate::localization::localize);
            self.editor = Some(editor);
        }
        renet_client::logger::trace(
            "gameclient",
            &format!(
                "initialization finished after {:.2}ms",
                (time_get() - on_init_start) as f32 * 1000.0 / time_freq() as f32
            ),
        );
    }

    fn on_update(&mut self, client: &mut Client) {
        self.process_pending(client);
        let GameClient {
            gs,
            comps,
            media,
            cmds,
            ..
        } = self;
        let mut ctx = Ctx {
            client,
            gs,
            comps,
            media,
            cmds,
        };
        on_update(&mut ctx);
        drop(ctx);
        self.process_pending(client);
    }

    fn on_dummy_swap(&mut self, client: &mut Client) {
        self.process_pending(client);
        on_dummy_swap(&mut self.ctx(client));
    }

    fn on_snap_input(
        &mut self,
        client: &mut Client,
        data: &mut [i32],
        dummy: bool,
        force: bool,
    ) -> i32 {
        self.process_pending(client);
        on_snap_input(&mut self.ctx(client), data, dummy, force)
    }

    fn on_connected(&mut self, client: &mut Client) {
        self.process_pending(client);
        on_connected(&mut self.ctx(client));
        self.process_pending(client);
    }

    fn on_render(&mut self, client: &mut Client) {
        self.process_pending(client);
        on_render(&mut self.ctx(client));
        self.process_pending(client);
    }

    fn on_dummy_disconnect(&mut self, client: &mut Client) {
        let gs = &mut self.gs;
        gs.local_ids[1] = -1;
        gs.ddrace_msg_sent[1] = false;
        gs.show_others[1] = SHOW_OTHERS_NOT_SET;
        gs.enable_spectator_count[1] = -1;
        gs.last_new_predicted_tick[1] = -1;
        let _ = client;
    }

    fn on_message(
        &mut self,
        client: &mut Client,
        msg_id: i32,
        unpacker: &mut Unpacker<'_>,
        conn: usize,
        dummy: bool,
    ) {
        self.process_pending(client);
        // special messages
        if msg_id == NETMSGTYPE_SV_TUNEPARAMS {
            // unpack the new tuning
            let mut new_tuning = renet_game::TuningParams::default();

            // No jetpack on DDNet incompatible servers, jetpack strength
            // will be received by tune params
            new_tuning.jetpack_strength = renet_game::TuneParam::from_raw(0);

            let sixup = client.is_sixup();
            let params = new_tuning.network_array_mut();
            for (i, p) in params.iter_mut().enumerate() {
                if i == 30 && sixup {
                    // laser_damage was removed in 0.7
                    continue;
                }
                let value = unpacker.get_int();
                // check for unpacking errors
                if unpacker.error() {
                    break;
                }
                *p = value;
            }

            self.gs.server_mode = SERVERMODE_PURE;

            self.gs.received_tuning[conn] = true;
            // apply new tuning
            self.gs.tuning[conn] = new_tuning;
            return;
        }

        let mut ctx = self.ctx(client);
        let raw = crate::sixup::translate_game_msg(&mut ctx, msg_id, unpacker, conn);
        let Some(msg) = raw else {
            // the 0.7 version of this error message is printed on
            // translation in sixup/translate_game.cpp
            if !ctx.client.is_sixup() {
                renet_client::logger::debug(
                    "client",
                    &format!(
                        "dropped weird message '{}' ({}), failed on '{}'",
                        NetObjHandler::get_msg_name(msg_id),
                        msg_id,
                        ctx.gs.net_obj_handler.failed_msg_on()
                    ),
                );
            }
            ctx.run_pending();
            drop(ctx);
            self.process_pending(client);
            return;
        };

        let enter = on_game_message(&mut ctx, &msg, unpacker, conn, dummy);
        drop(ctx);
        if enter {
            client.enter_game(self, conn);
        }
        self.process_pending(client);
    }

    fn on_state_change(&mut self, client: &mut Client, new: ClientState, old: ClientState) {
        self.process_pending(client);
        let mut ctx = self.ctx(client);
        // reset everything when not already connected (to keep gathered stuff)
        if new < ClientState::Online {
            on_reset(&mut ctx);
        }

        // then change the state
        ctx.for_all(|c, ctx| c.on_state_change(ctx, new, old));
        drop(ctx);
        self.process_pending(client);
    }

    fn on_shutdown(&mut self, client: &mut Client) {
        let GameClient {
            gs,
            comps,
            media,
            cmds,
            ..
        } = self;
        let mut ctx = Ctx {
            client,
            gs,
            comps,
            media,
            cmds,
        };
        ctx.for_all(|c, ctx| c.on_shutdown(ctx));
        with_local_server(&mut ctx, |ls, ctx| ls.kill_server(ctx.client));
    }

    fn on_enter_game(&mut self, _client: &mut Client) {}

    fn on_rcon_type(&mut self, client: &mut Client, username_req: bool) {
        let mut ctx = self.ctx(client);
        crate::with_slot!(&mut ctx, game_console, |g, cx| g
            .require_username(cx, username_req));
    }

    fn on_rcon_line(&mut self, client: &mut Client, line: &str) {
        let mut ctx = self.ctx(client);
        crate::with_slot!(&mut ctx, game_console, |g, cx| g
            .print_remote_line(cx, line));
    }

    fn on_window_resize(&mut self, client: &mut Client) {
        let mut ctx = self.ctx(client);
        ctx.for_all(|c, ctx| c.on_window_resize(ctx));
        // Ui()->OnWindowResize(): the UI port handles its own resize
    }

    fn invalidate_snapshot(&mut self, client: &mut Client) {
        crate::snapshot::invalidate_snapshot(&mut self.ctx(client));
    }

    fn on_new_snapshot(&mut self, client: &mut Client, dummy_swapped: bool) {
        self.process_pending(client);
        crate::snapshot::on_new_snapshot(&mut self.ctx(client), dummy_swapped);
        self.process_pending(client);
    }

    fn on_predict(&mut self, client: &mut Client) {
        self.process_pending(client);
        crate::prediction::on_predict(&mut self.ctx(client));
    }

    fn on_activate_editor(&mut self, client: &mut Client) {
        // OnRelease
        let mut ctx = self.ctx(client);
        ctx.for_all(|c, ctx| c.on_release(ctx));
    }

    fn editor_on_update(&mut self, client: &mut Client) {
        if let Some(editor) = &mut self.editor {
            let ls = &mut self.gs.local_server;
            editor.with_local_server(ls, |editor| editor.on_update(client));
        }
    }

    fn editor_on_render(&mut self, client: &mut Client) {
        if let Some(editor) = &mut self.editor {
            // what `CEditor::RenderIngameEntities` reads from `CGameClient`
            let skin = &self.gs.game_skin;
            let (items_quad_container_index, door_head_offset) = self
                .comps
                .items
                .as_ref()
                .and_then(|i| i.as_any().downcast_ref::<crate::components::items::Items>())
                .map_or((-1, 0), |i| {
                    (i.items_quad_container_index, i.door_head_offset)
                });
            editor.ingame_entities_assets =
                Some(renet_editor::ingame_entities::IngameEntitiesAssets {
                    flag_red: skin.sprite_flag_red,
                    flag_blue: skin.sprite_flag_blue,
                    pickup_armor: skin.sprite_pickup_armor,
                    pickup_freeze: skin.sprite_pickup_freeze,
                    pickup_health: skin.sprite_pickup_health,
                    pickup_weapons: skin.sprite_pickup_weapons,
                    pickup_armor_shotgun: skin.sprite_pickup_armor_shotgun,
                    pickup_armor_grenade: skin.sprite_pickup_armor_grenade,
                    pickup_armor_ninja: skin.sprite_pickup_armor_ninja,
                    pickup_armor_laser: skin.sprite_pickup_armor_laser,
                    items_quad_container_index,
                    door_head_offset,
                });
            // `m_Camera.m_Center`, read by `CEditor::LoadIngameMap`
            let center = self
                .comps
                .camera
                .as_ref()
                .map_or_else(Default::default, |c| c.center);
            editor.ingame_camera_center = renet_graphics::Vec2::new(center.x, center.y);
            let ls = &mut self.gs.local_server;
            editor.with_local_server(ls, |editor| editor.on_render(client));
        }
    }

    fn editor_on_activate(&mut self, _client: &mut Client) {
        if let Some(editor) = &mut self.editor {
            editor.on_activate();
        }
    }

    fn editor_on_close(&mut self, _client: &mut Client) {
        if let Some(editor) = &mut self.editor {
            editor.on_close();
        }
    }

    fn editor_on_window_resize(&mut self, client: &mut Client) {
        if let Some(editor) = &mut self.editor {
            editor.on_window_resize(client);
        }
    }

    fn editor_handle_map_drop(
        &mut self,
        client: &mut Client,
        filename: &str,
        storage_type: i32,
    ) -> bool {
        match &mut self.editor {
            Some(editor) => editor.handle_map_drop(client, filename, storage_type),
            None => false,
        }
    }

    fn send_dummy_info(&mut self, client: &mut Client, start: bool) {
        send_dummy_info(&mut self.ctx(client), start);
    }

    fn dummy_reset_input(&mut self, client: &mut Client) {
        if !client.dummy_connected() {
            return;
        }
        let d = client.cl_dummy();
        let gs = &mut self.gs;
        if (gs.dummy_input.fire & 1) != 0 {
            gs.dummy_input.fire = gs.dummy_input.fire.wrapping_add(1);
        }
        let controls = self.comps.controls();
        controls.reset_input(1 - d);
        controls.input_data[1 - d].hook = 0;
        controls.input_data[1 - d].fire = gs.dummy_input.fire;
        gs.dummy_input = controls.input_data[1 - d];
    }

    fn echo(&mut self, client: &mut Client, line: &str) {
        echo(&mut self.ctx(client), line);
    }

    fn can_display_warning(&self) -> bool {
        self.comps
            .menus
            .as_deref()
            .is_none_or(|m| m.can_display_warning())
    }

    fn render_shutdown_message(&mut self, client: &mut Client) {
        // This function only gets called after the render loop has already
        // terminated, so we have to call Swap manually.
        let state = client.state();
        let message = if state == ClientState::Quitting {
            localize("Quitting. Please wait…")
        } else if state == ClientState::Restarting {
            localize("Restarting. Please wait…")
        } else {
            panic!("Invalid client state for quitting message");
        };
        let mut gfx = self.media.graphics.borrow_mut();
        gfx.clear(0.0, 0.0, 0.0, false);
        // The UI label of the original is drawn by the UI port when present.
        let _ = message;
        gfx.swap();
        gfx.clear(0.0, 0.0, 0.0, false);
    }

    fn process_demo_snapshot(&mut self, client: &mut Client, snap: &mut Snapshot) {
        let camera = self.comps.camera();
        let zoom = if camera.zooming {
            camera.zoom_smoothing_target
        } else {
            camera.zoom
        };
        let cfg = client.config();
        let deadzone = camera.deadzone(cfg);
        let follow = camera.follow_factor(cfg);
        crate::snapshot::process_demo_snapshot(snap, zoom, deadzone, follow);
    }

    fn get_item_name(&self, ty: i32) -> String {
        NetObjHandler::get_obj_name(ty).to_owned()
    }

    fn ddnet_version_str(&self) -> String {
        self.gs.ddnet_version_str.clone()
    }

    fn translate_snap(
        &mut self,
        client: &mut Client,
        src7: &mut Snapshot,
        conn: usize,
        dummy: bool,
    ) -> Result<Snapshot, i32> {
        crate::sixup::translate_snap(&mut self.ctx(client), src7, conn, dummy)
    }

    fn on_demo_rec_snap7(
        &mut self,
        client: &mut Client,
        from: &Snapshot,
        conn: usize,
    ) -> Result<Snapshot, i32> {
        crate::sixup_snapshot::on_demo_rec_snap7(&mut self.ctx(client), from, conn)
    }
}
