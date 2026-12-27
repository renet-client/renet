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

pub fn is_identity_hidden_client(ctx: &Ctx<'_>, client_id: i32) -> bool {
    renet_extented::is_identity_hidden_client(
        &ctx.gs.extented,
        client_id,
        ctx.gs.local_ids,
        ctx.dummy(),
    )
}

pub(crate) fn client_skin_gradient_colors(
    gs: &GameState,
    cid: usize,
) -> (renet_graphics::ColorRgba, renet_graphics::ColorRgba) {
    let info = &gs.clients[cid].render_info;
    if info.custom_colored_skin {
        (info.color_body, info.color_feet)
    } else {
        (
            info.blood_color,
            renet_graphics::ColorRgba::new(1.0, 1.0, 1.0, 1.0),
        )
    }
}

pub(crate) fn gradient_sig(
    ext: &renet_extented::ExtentedConfig,
    body: renet_graphics::ColorRgba,
    feet: renet_graphics::ColorRgba,
) -> (i32, i32, [u32; 4], [u8; 8]) {
    let pack = |c: renet_graphics::ColorRgba| -> u32 {
        (((c.r * 255.0) as u32) << 16) | (((c.g * 255.0) as u32) << 8) | ((c.b * 255.0) as u32)
    };
    (
        ext.nameplate_gradient_mode,
        ext.nameplate_gradient_color_count,
        [
            ext.nameplate_gradient_color1,
            ext.nameplate_gradient_color2,
            ext.nameplate_gradient_color3,
            ext.nameplate_gradient_color4,
        ],
        [
            (pack(body) >> 16) as u8,
            (pack(body) >> 8) as u8,
            pack(body) as u8,
            (pack(feet) >> 16) as u8,
            (pack(feet) >> 8) as u8,
            pack(feet) as u8,
            ext.nameplate_gradient_target as u8,
            ext.nameplate_gradient_animate_speed as u8,
        ],
    )
}

pub(crate) fn gradient_splits_for_client(
    ctx: &Ctx<'_>,
    cid: i32,
    text: &str,
    for_clan: bool,
) -> Option<(Vec<renet_text::TextColorSplit>, f32)> {
    let ext = &ctx.gs.extented;
    let enabled = if for_clan {
        ext.nameplate_gradient_clan != 0
    } else {
        ext.nameplate_gradient != 0
    };
    if !enabled || text.is_empty() {
        return None;
    }
    let is_demo = ctx.client.state() == ClientState::DemoPlayback;
    if !renet_extented::applies_to_client(
        cid,
        &ctx.gs.local_ids,
        ctx.gs.snap.spec_info.active,
        ctx.gs.snap.spec_info.spectator_id,
        ctx.gs.snap.local_client_id,
        is_demo,
        ext.nameplate_gradient_target,
    ) {
        return None;
    }
    let (body, feet) = usize::try_from(cid)
        .ok()
        .filter(|&i| i < ctx.gs.clients.len())
        .map(|i| client_skin_gradient_colors(ctx.gs, i))
        .unwrap_or((
            renet_graphics::ColorRgba::new(1.0, 1.0, 1.0, 1.0),
            renet_graphics::ColorRgba::new(1.0, 1.0, 1.0, 1.0),
        ));
    let phase = renet_extented::animate_phase(
        ctx.client.global_time() as f64,
        ext.nameplate_gradient_animate_speed,
    );
    let splits = renet_extented::build_animated_text_splits(text, body, feet, ext, phase);
    Some((splits, phase))
}

pub fn mask_identity_str(ctx: &Ctx<'_>, text: &str) -> String {
    if ctx.gs.extented.identity_hide == 0 || ctx.gs.extented.identity_hide_name == 0 {
        return text.to_owned();
    }
    let dummy = ctx.dummy();
    let main_id = ctx.gs.local_ids[dummy];
    let dummy_id = ctx.gs.local_ids[1 - dummy];
    let main_ingame = usize::try_from(main_id)
        .ok()
        .and_then(|i| ctx.gs.clients.get(i))
        .map(|c| c.name.as_str())
        .unwrap_or("");
    let dummy_ingame = usize::try_from(dummy_id)
        .ok()
        .and_then(|i| ctx.gs.clients.get(i))
        .map(|c| c.name.as_str())
        .unwrap_or("");
    let dummy_cfg_name = ctx.config().dummy_name.as_str();
    let mut s = renet_extented::mask_identity_text(
        text,
        &ctx.gs.extented,
        ctx.client.player_name(),
        dummy_cfg_name,
    );
    if !main_ingame.is_empty() || !dummy_ingame.is_empty() {
        s = renet_extented::mask_identity_text(&s, &ctx.gs.extented, main_ingame, dummy_ingame);
    }
    s
}

pub fn apply_identity_hide_tee(
    ctx: &Ctx<'_>,
    client_id: i32,
    ri: &mut renet_render::render_tools::TeeRenderInfo,
) {
    if ctx.gs.extented.identity_hide == 0
        || ctx.gs.extented.identity_hide_skin == 0
        || !is_identity_hidden_client(ctx, client_id)
    {
        return;
    }
    let Some(def) = &ctx.gs.default_tee_render_info else {
        return;
    };
    let dummy = ctx.dummy();
    let default_tri = def.borrow().tee_render_info;
    if !default_tri.colorable_render_skin.body.is_valid() {
        return;
    }
    ri.sixup[dummy].reset();
    ri.apply_skin(&default_tri);
    ri.custom_colored_skin = true;
    ri.color_body = renet_graphics::ColorRgba::new(1.0, 1.0, 1.0, 1.0);
    ri.color_feet = renet_graphics::ColorRgba::new(1.0, 1.0, 1.0, 1.0);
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
    gs.received_pre_input = false;
    gs.snow_render_hook_logic = false;
    gs.network_timing.reset();
    gs.auto_margin.reset_samples();
    gs.predicted_death.reset();

    gs.local_tune_zone = [-1; NUM_DUMMIES];
    gs.received_tuning = [false; NUM_DUMMIES];
    gs.expecting_tuning_for_zone = [-1; NUM_DUMMIES];
    gs.expecting_tuning_since = [0; NUM_DUMMIES];
    gs.tuning = [renet_game::TuningParams::default(); NUM_DUMMIES];

    gs.active_recordings = 0;

    gs.outline_grid.clear();
    gs.tee_tail.reset();
    gs.particles_3d.world.reset();
    gs.cursor_draw.reset();
    gs.hammer_hit_fx.reset();
    gs.pistol_fx.reset();
    gs.tee_elastic.reset();
    gs.shockwaves.reset();
    gs.notifications.reset();
    gs.notifications_last_friend_time = None;
    gs.vote_ext.reset();
    gs.desktop_moved_tracker.reset();
    gs.unpause_move_tracker.reset();
    gs.close_chat_move_tracker.reset();
    gs.close_menu_move_tracker.reset();
    gs.hooked_tracker.reset();
    gs.freeze_alone_tracker.reset();
    gs.auto_reply_tracker.reset();
    gs.mention_bubbles.reset();
    gs.hook_wheel.reset();
    gs.pet_state.reset();
    gs.freeze_kill_tracker.reset();

    for c in &mut gs.clients {
        c.reset_fields();
    }
    for s in gs.stats.iter_mut() {
        s.reset();
    }

    gs.next_change_info = [-1; NUM_DUMMIES];
    gs.local_ids = [-1; NUM_DUMMIES];
    gs.local_death_seq = [0; NUM_DUMMIES];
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
    gs.regular_predicted_world.copy_world_clean(&gs.game_world);
    gs.extra_predicted_world.copy_world_clean(&gs.game_world);
    gs.pred_smoothing_world.copy_world_clean(&gs.game_world);
    gs.is_local_frozen = false;
    gs.antiping_prev_game_tick = 0;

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

fn update_floating_chat(ctx: &mut Ctx<'_>) {
    let st = ctx.client.state();
    if st != ClientState::Online && st != ClientState::DemoPlayback {
        ctx.gs.floating_chat.reset();
        return;
    }

    let enabled = ctx.gs.extented.floating_chat != 0;
    let dt_s = ctx.client.render_frame_time().max(0.0);
    ctx.gs.floating_chat.update(dt_s, enabled);
    if !enabled {
        return;
    }

    let (active, is_team, raw_text) = ctx
        .comps
        .chat()
        .as_any()
        .downcast_ref::<crate::components::chat::Chat>()
        .map_or((false, false, String::new()), |c| c.floating_typing_state());

    let local_cid = usize::try_from(ctx.gs.snap.local_client_id).ok();
    let hide_self_fc =
        ctx.gs.extented.identity_hide != 0 && ctx.gs.extented.identity_hide_messages != 0;
    let show_self =
        ctx.gs.extented.floating_chat_self != 0 && !hide_self_fc && st == ClientState::Online;
    let replace_emote = ctx.gs.extented.floating_chat_replace_emote != 0;
    let anim_mode = ctx.gs.extented.floating_chat_anim;

    let cfg = ctx.client.config();
    let packed = if is_team {
        cfg.cl_message_team_color
    } else {
        cfg.cl_message_color
    };
    let rgba = renet_console::ColorHSLA::from_packed(packed, false).to_rgba();
    let local_color = renet_graphics::ColorRgba::new(rgba.x, rgba.y, rgba.z, 1.0);
    let remote_status_color = renet_graphics::ColorRgba::new(0.88, 0.90, 0.94, 1.0);
    let preview = if active {
        renet_extented::format_typing_preview(
            &raw_text,
            is_team,
            &localize("All"),
            &localize("Team"),
        )
    } else {
        String::new()
    };
    let typing_label = if ctx.gs.extented.floating_chat_status_dots_only != 0 {
        String::new()
    } else {
        localize("Typing")
    };

    for cid in 0..MAX_CLIENTS as usize {
        let info = ctx.gs.snap.player_infos[cid];
        let active_char = ctx.gs.snap.characters[cid].active;
        let cd = &ctx.gs.clients[cid];
        let remote_chatting = active_char
            && ctx.gs.snap.characters[cid].cur.player_flags & PLAYERFLAG_CHATTING != 0
            && !cd.afk;
        let is_local = info.is_some_and(|p| p.local != 0) || local_cid == Some(cid);

        let wanted = if show_self && active && local_cid == Some(cid) {
            Some((
                renet_extented::FloatingStatusKind::LocalTyping,
                preview.clone(),
                local_color,
            ))
        } else if replace_emote && !is_local && remote_chatting {
            Some((
                renet_extented::FloatingStatusKind::RemoteTypingDots,
                typing_label.clone(),
                remote_status_color,
            ))
        } else {
            None
        };
        ctx.gs.floating_chat.sync_client_status(
            cid,
            dt_s,
            wanted,
            remote_chatting,
            anim_mode,
        );
    }
}

fn update_notification_center(ctx: &mut Ctx<'_>) {
    if ctx.client.state() != ClientState::Online {
        ctx.gs.notifications.reset();
        ctx.gs.notifications_last_friend_time = None;
        return;
    }

    ctx.gs.notifications.clear_occupied_rects();
    let dt_s = ctx.client.render_frame_time().max(0.0);
    ctx.gs.notifications.update(dt_s);

    update_last_alive_notification(ctx);
    update_pause_move_notification(ctx, dt_s);
    update_pause_moved_notification(ctx, dt_s);
}

fn local_pause_or_spec(ctx: &Ctx<'_>) -> Option<(usize, bool, bool)> {
    let local_id = ctx.gs.snap.local_client_id;
    let id = usize::try_from(local_id).ok()?;
    let client = ctx.gs.clients.get(id)?;
    if !client.paused && !client.spec {
        return None;
    }
    Some((id, client.paused, client.spec))
}

fn update_pause_move_notification(ctx: &mut Ctx<'_>, dt_s: f32) {
    if ctx.gs.extented.notify_center == 0 || ctx.gs.extented.notify_pause_move == 0 {
        ctx.gs.notifications.pause_tracker.reset();
        return;
    }

    let state = local_pause_or_spec(ctx);
    let can_notify = state.is_some()
        && !ctx.comps.chat().is_active()
        && !ctx.comps.menus().is_active();
    let d = ctx.dummy();
    let moving = ctx.comps.controls().is_movement_held(d);
    let delay_ms = ctx.gs.extented.notify_pause_delay_ms;
    if ctx
        .gs
        .notifications
        .pause_tracker
        .update(dt_s, can_notify, moving, delay_ms)
        && let Some((_, _paused, spec)) = state
    {
        let (title, body) = if spec {
            (
                localize("You are spectating"),
                localize("Your tee cannot move while spectating"),
            )
        } else {
            (
                localize("You are paused"),
                localize("Your tee cannot move while paused"),
            )
        };
        let ext = ctx.gs.extented.clone();
        ctx.gs.notifications.push(
            &ext,
            renet_extented::NotificationRequest {
                category: renet_extented::NotificationCategory::PauseMove,
                title,
                body,
                visual: renet_extented::NotificationVisual::Icon(
                    renet_extented::NotificationIcon::Font(renet_ui::font_icon::PAUSE),
                ),
                accent_override: None,
                dedup_key: Some("pause_move".to_owned()),
                duration_ms_override: None,
            },
        );
    }
}

fn local_server_coords(ctx: &Ctx<'_>, id: usize) -> Option<[f32; 2]> {
    let client = ctx.gs.clients.get(id)?;
    if (client.paused || client.spec) && client.spec_char_present {
        return Some([client.spec_char.x, client.spec_char.y]);
    }
    let ch = ctx.gs.snap.characters.get(id)?;
    ch.active.then(|| {
        [
            ch.cur.character_core.x as f32,
            ch.cur.character_core.y as f32,
        ]
    })
}

fn update_pause_moved_notification(ctx: &mut Ctx<'_>, dt_s: f32) {
    if ctx.gs.extented.notify_center == 0 || ctx.gs.extented.notify_pause_pushed == 0 {
        ctx.gs.notifications.pause_pushed_tracker.reset();
        return;
    }

    let state = local_pause_or_spec(ctx);
    let pos = state.and_then(|(id, _, _)| local_server_coords(ctx, id));

    if ctx
        .gs
        .notifications
        .pause_pushed_tracker
        .update(dt_s, state.is_some(), pos)
        && let Some((id, _, spec)) = state
    {
        let body = if spec {
            localize("Your tee moved while spectating")
        } else {
            localize("Your tee moved while paused")
        };
        let tee = ctx.gs.clients[id].render_info;
        let ext = ctx.gs.extented.clone();
        ctx.gs.notifications.push(
            &ext,
            renet_extented::NotificationRequest {
                category: renet_extented::NotificationCategory::PauseMove,
                title: localize("You are being moved!"),
                body,
                visual: renet_extented::NotificationVisual::Tee {
                    tee: renet_extented::NotificationTee {
                        payload: tee,
                        emote: EMOTE_SURPRISE,
                        facing_x: 0.0,
                    },
                    badge: Some(renet_extented::NotificationIcon::Font(
                        renet_ui::font_icon::TRIANGLE_EXCLAMATION,
                    )),
                },
                accent_override: None,
                dedup_key: Some("pause_moved".to_owned()),
                duration_ms_override: None,
            },
        );
    }
}

pub(crate) fn active_dummy_client_id(ctx: &Ctx<'_>, target_id: i32) -> Option<usize> {
    if target_id >= 0
        && target_id == ctx.gs.snap.local_client_id
        && ctx.client.dummy_connected()
    {
        usize::try_from(ctx.gs.local_ids[1 - ctx.dummy()])
            .ok()
            .filter(|&did| did != target_id as usize)
    } else {
        None
    }
}

fn update_last_alive_notification(ctx: &mut Ctx<'_>) {
    if ctx.gs.extented.notify_center == 0 || ctx.gs.extented.notify_last_alive == 0 {
        ctx.gs.notifications.last_alive_tracker.reset();
        return;
    }

    let gi = ctx.gs.snap.game_info_obj;
    let spec = ctx.gs.snap.spec_info;
    let target_id = if spec.active && spec.spectator_id != SPEC_FREEVIEW {
        spec.spectator_id
    } else {
        ctx.gs.snap.local_client_id
    };
    let can_check = ctx.gs.game_info.entities_ddrace
        && gi.is_some_and(|g| g.game_state_flags & GAMESTATEFLAG_GAMEOVER == 0)
        && target_id >= 0
        && ctx.gs.snap.characters.get(target_id as usize).is_some_and(|c| c.active);
    let (active, last_id) = if can_check {
        let local_team = ctx.gs.teams.team(target_id);
        let team_ok = ctx.gs.extented.notify_last_alive_team_only == 0 || local_team != 0;
        if team_ok {
            let (entries, _) = crate::components::hud::collect_team_freeze_entries(ctx.gs, local_team);
            let dummy_id = active_dummy_client_id(ctx, target_id);
            let found = renet_extented::find_last_unfrozen_in_team_filtered(
                &entries,
                ctx.gs.extented.notify_last_alive_others != 0,
                Some(target_id as usize),
                ctx.gs.extented.notify_last_alive_ignore_dummy != 0,
                dummy_id,
            );
            (true, found)
        } else {
            (false, None)
        }
    } else {
        (false, None)
    };

    if let Some(unfrozen_cid) = ctx.gs.notifications.last_alive_tracker.update(active, last_id)
        && let Some(client) = ctx.gs.clients.get(unfrozen_cid)
    {
        let body = if unfrozen_cid == target_id as usize {
            localize("You are the last unfrozen player in your team")
        } else {
            localize("%s is the last unfrozen player").replacen("%s", &client.name, 1)
        };
        let tee = client.render_info;
        let ext = ctx.gs.extented.clone();
        ctx.gs.notifications.push(
            &ext,
            renet_extented::NotificationRequest {
                category: renet_extented::NotificationCategory::LastAlive,
                title: localize("Last alive!"),
                body,
                visual: renet_extented::NotificationVisual::Tee {
                    tee: renet_extented::NotificationTee {
                        payload: tee,
                        emote: EMOTE_SURPRISE,
                        facing_x: 1.0,
                    },
                    badge: Some(renet_extented::NotificationIcon::Font(
                        renet_ui::font_icon::TRIANGLE_EXCLAMATION,
                    )),
                },
                accent_override: None,
                dedup_key: Some("last_alive".to_owned()),
                duration_ms_override: None,
            },
        );
    }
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

fn stretch_scope_for_component(id: crate::component::ComponentId) -> renet_extented::StretchScope {
    use crate::component::ComponentId::*;
    match id {
        Menus | MenuBackground => renet_extented::StretchScope::Menu,
        Hud | Spectator | InfoMessages | Chat | Broadcast | DebugHud | TouchControls
        | Scoreboard | Statboard | Motd | ImportantAlert => renet_extented::StretchScope::Hud,
        Background | MapLayersBackground | ParticlesTrail | ParticlesTrailExtra | Items
        | Players | MapLayersForeground | ParticlesExplosions | NamePlates | ParticlesExtra
        | ParticlesGeneral | FreezeBars | DamageInd | Ghost | Emoticon | BindWheel => {
            renet_extented::StretchScope::World
        }
        _ => renet_extented::StretchScope::Native,
    }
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
    let (cc_active, cc_ver, cc_lut) = ctx.gs.color_lut_cache.update(&ctx.gs.extented);
    {
        let mut gfx = ctx.media.graphics.borrow_mut();
        gfx.set_motion_blur(
            ctx.gs.extented.motion_blur != 0,
            ctx.gs.extented.motion_blur_strength,
        );
        gfx.set_color_lut(cc_active, cc_ver, cc_lut);
        gfx.clear(clear.x, clear.y, clear.z, false);
    }

    // check if multi view got activated
    let mut mv = ctx.comps.multi_view.take().expect("multiview busy");
    mv.update_activation(ctx);
    ctx.comps.multi_view = Some(mv);

    // update the local character and spectate position
    update_positions(ctx);
    update_notification_center(ctx);
    update_floating_chat(ctx);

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

    {
        let dt = if is_world_paused(ctx.gs) {
            0.0
        } else {
            ctx.client.render_frame_time() * get_animation_playback_speed(ctx)
        };
        if dt > 0.0 {
            ctx.gs.tee_elastic.step_all(dt);
            ctx.gs.pistol_fx.step(dt, &ctx.gs.outline_grid);
        }
        let cam_center = ctx.comps.camera().center;
        let cam_zoom = ctx.comps.camera().zoom;
        let raw_aspect = ctx.media.graphics.borrow().raw_screen_aspect();
        let world_aspect = renet_extented::stretch_aspect_for_scope(
            &ctx.gs.extented,
            renet_extented::StretchScope::World,
        )
        .unwrap_or(raw_aspect);
        let (sw_aspect, sw_waves) = ctx.gs.shockwaves.step_and_pack(
            dt,
            cam_center,
            cam_zoom,
            world_aspect,
            ctx.gs.extented.jump_shockwave != 0,
        );
        ctx.media
            .graphics
            .borrow_mut()
            .set_shockwaves(sw_aspect, &sw_waves);
    }

    // render all systems with per-scope aspect stretch overrides
    ctx.for_all_with_id(|id, c, ctx| {
        let scope = stretch_scope_for_component(id);
        let aspect = renet_extented::stretch_aspect_for_scope(&ctx.gs.extented, scope);
        ctx.media.graphics.borrow_mut().set_aspect_override(aspect);
        c.on_render(ctx);
    });
    {
        let menu_aspect = renet_extented::stretch_aspect_for_scope(
            &ctx.gs.extented,
            renet_extented::StretchScope::Menu,
        );
        ctx.media
            .graphics
            .borrow_mut()
            .set_aspect_override(menu_aspect);
        crate::ui_glue::with_ui(ctx, |ui, _| ui.on_render_tooltip());
        ctx.media.graphics.borrow_mut().set_aspect_override(None);
    }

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

    let online = ctx.client.state() == ClientState::Online;
    let local_ping = usize::try_from(ctx.gs.snap.local_client_id)
        .ok()
        .and_then(|id| ctx.gs.snap.player_infos.get(id).copied().flatten())
        .map(|info| info.latency);
    let dt = ctx.client.render_frame_time();
    update_vote_queue_and_pending(ctx, dt);
    update_freeze_kill(ctx, dt);
    update_coordinate_triggers(ctx, dt);
    update_hooked_desktop_notify(ctx, dt);
    update_freeze_alone_desktop_notify(ctx, dt);
    let cur_margin = ctx.client.config().cl_prediction_margin;
    if let Some(next_margin) = ctx.gs.auto_margin.update(
        ctx.gs.extented.auto_margin != 0,
        online,
        local_ping,
        dt,
        cur_margin,
    ) {
        ctx.client.config_mut().cl_prediction_margin = next_margin;
    }

    with_local_server(ctx, |ls, ctx| ls.update(ctx));
}

fn update_vote_queue_and_pending(ctx: &mut Ctx<'_>, dt_s: f32) {
    if ctx.client.state() != ClientState::Online {
        ctx.gs.vote_ext.reset();
        return;
    }
    let voting_active = ctx.comps.voting().is_voting();
    let keep_failed = ctx.gs.extented.keep_failed_vote_reason != 0;
    let queue_enabled = ctx.gs.extented.vote_queue != 0;
    if let Some(queued) = ctx
        .gs
        .vote_ext
        .update(dt_s, voting_active, keep_failed, queue_enabled)
    {
        crate::components::voting::Voting::dispatch_queued(ctx, &queued);
    }
}

fn is_local_player_frozen(ctx: &Ctx<'_>) -> bool {
    let Ok(id) = usize::try_from(ctx.gs.snap.local_client_id) else {
        return false;
    };
    let Some(c) = ctx.gs.clients.get(id) else {
        return false;
    };
    let Some(ch) = ctx.gs.snap.characters.get(id) else {
        return false;
    };
    if predict(ctx) {
        c.predicted.freeze_end != 0 || c.deep_frozen
    } else {
        c.freeze_end != 0
            || c.deep_frozen
            || (ch.has_extended_data && ch.extended_data.freeze_end != 0)
    }
}

fn update_freeze_kill(ctx: &mut Ctx<'_>, dt_s: f32) {
    let enabled = ctx.gs.extented.freeze_kill != 0;
    let only_on_ground = ctx.gs.extented.freeze_kill_on_ground != 0;
    let online = ctx.client.state() == ClientState::Online;
    let not_spec = !ctx.gs.snap.spec_info.active;
    let local_idx = usize::try_from(ctx.gs.snap.local_client_id).ok();
    let active_alive = online
        && not_spec
        && local_idx.is_some_and(|idx| {
            ctx.gs.snap.characters.get(idx).is_some_and(|ch| ch.active)
                && ctx
                    .gs
                    .clients
                    .get(idx)
                    .is_some_and(|c| c.active && !c.spec && !c.paused)
        });
    let is_frozen = active_alive && is_local_player_frozen(ctx);
    let on_ground = if active_alive && only_on_ground {
        let idx = local_idx.expect("active_alive checks local_idx");
        let pos = if predict(ctx) {
            ctx.gs.clients[idx].predicted.pos
        } else {
            let cur = &ctx.gs.snap.characters[idx].cur.character_core;
            Vec2::new(cur.x as f32, cur.y as f32)
        };
        ctx.gs
            .collision
            .is_on_ground(pos, renet_game::gamecore::PHYSICAL_SIZE)
    } else {
        false
    };
    if ctx.gs.freeze_kill_tracker.update(
        dt_s,
        enabled,
        only_on_ground,
        active_alive,
        is_frozen,
        on_ground,
    ) {
        send_kill(ctx.client);
    }
}

fn update_coordinate_triggers(ctx: &mut Ctx<'_>, dt_s: f32) {
    if ctx.client.state() != ClientState::Online {
        ctx.gs.unpause_move_tracker.reset();
        ctx.gs.close_chat_move_tracker.reset();
        ctx.gs.close_menu_move_tracker.reset();
        ctx.gs.desktop_moved_tracker.reset();
        return;
    }
    let pos = usize::try_from(ctx.gs.snap.local_client_id)
        .ok()
        .and_then(|id| local_server_coords(ctx, id));
    let is_frozen = is_local_player_frozen(ctx);

    if ctx.gs.extented.unpause_on_move != 0 {
        let pause_state = local_pause_or_spec(ctx);
        let frozen_ok = ctx.gs.extented.unpause_on_move_only_frozen == 0 || is_frozen;
        if ctx
            .gs
            .unpause_move_tracker
            .update(dt_s, pause_state.is_some() && frozen_ok, pos)
            && let Some((_, _paused, spec)) = pause_state
        {
            let cmd = if spec { "/spec" } else { "/pause" };
            let mut chat = ctx.comps.chat.take().expect("chat busy");
            chat.send_chat(ctx, 0, cmd);
            ctx.comps.chat = Some(chat);
        }
    } else {
        ctx.gs.unpause_move_tracker.reset();
    }

    if ctx.gs.extented.close_chat_on_move != 0 {
        let chat_open = ctx.comps.chat().is_active();
        let frozen_ok = ctx.gs.extented.close_chat_on_move_only_frozen == 0 || is_frozen;
        if ctx
            .gs
            .close_chat_move_tracker
            .update(dt_s, chat_open && frozen_ok, pos)
        {
            let mut chat = ctx.comps.chat.take().expect("chat busy");
            chat.close_from_move(ctx);
            ctx.comps.chat = Some(chat);
        }
    } else {
        ctx.gs.close_chat_move_tracker.reset();
    }

    if ctx.gs.extented.close_menu_on_move != 0 {
        let menu_open = {
            let menus = ctx.comps.menus();
            menus.is_active() && menus.can_display_warning()
        };
        let frozen_ok = ctx.gs.extented.close_menu_on_move_only_frozen == 0 || is_frozen;
        if ctx
            .gs
            .close_menu_move_tracker
            .update(dt_s, menu_open && frozen_ok, pos)
        {
            let mut menus = ctx.comps.menus.take().expect("menus busy");
            menus.set_active(ctx, false);
            ctx.comps.menus = Some(menus);
            ctx.media.ui.borrow_mut().close_popup_menus();
        }
    } else {
        ctx.gs.close_menu_move_tracker.reset();
    }

    let desktop_active = ctx.gs.extented.desktop_notify != 0
        && ctx.gs.extented.desktop_notify_moved != 0
        && !ctx.client.graphics.window_active();
    if ctx
        .gs
        .desktop_moved_tracker
        .update(dt_s, desktop_active, pos)
    {
        ctx.client.notify_desktop_event(
            &localize("Position changed"),
            &localize("Your tee moved while the window was inactive"),
        );
    }
}

fn update_hooked_desktop_notify(ctx: &mut Ctx<'_>, dt_s: f32) {
    let active = ctx.client.state() == ClientState::Online
        && ctx.gs.extented.desktop_notify != 0
        && ctx.gs.extented.desktop_notify_hooked != 0
        && !ctx.client.graphics.window_active();
    if !active {
        ctx.gs.hooked_tracker.reset();
        return;
    }
    let local_id = ctx.gs.snap.local_client_id;
    let Ok(local_idx) = usize::try_from(local_id) else {
        ctx.gs.hooked_tracker.reset();
        return;
    };
    let hooker = ctx.gs.snap.characters.iter().enumerate().find_map(|(i, ch)| {
        (i != local_idx
            && ch.active
            && ch.cur.character_core.hook_state == renet_game::gamecore::HOOK_GRABBED
            && ch.cur.character_core.hooked_player == local_id)
            .then_some(i)
    });
    if let Some(hid) = ctx.gs.hooked_tracker.update(dt_s, hooker) {
        let name = ctx.gs.clients[hid].name.clone();
        let body = if name.is_empty() {
            localize("A player hooked your tee")
        } else {
            localize("%s hooked your tee").replacen("%s", &name, 1)
        };
        ctx.client.notify_desktop_event(&localize("Hooked"), &body);
    }
}

fn update_freeze_alone_desktop_notify(ctx: &mut Ctx<'_>, dt_s: f32) {
    let active = ctx.client.state() == ClientState::Online
        && ctx.gs.extented.desktop_notify != 0
        && ctx.gs.extented.desktop_notify_freeze_alone != 0
        && !ctx.client.graphics.window_active();
    if !active {
        ctx.gs.freeze_alone_tracker.reset();
        return;
    }

    let spec = ctx.gs.snap.spec_info;
    let local_id = if spec.active && spec.spectator_id != SPEC_FREEVIEW {
        spec.spectator_id
    } else {
        ctx.gs.snap.local_client_id
    };
    if local_id < 0 {
        ctx.gs.freeze_alone_tracker.reset();
        return;
    }

    let (cam_center, cam_zoom) = {
        let cam = ctx.comps.camera();
        (cam.center, cam.zoom)
    };
    let aspect = ctx.media.graphics.borrow().screen_aspect();
    let world_screen = renet_graphics::screen::map_screen_to_world(
        cam_center.x,
        cam_center.y,
        100.0,
        100.0,
        100.0,
        0.0,
        0.0,
        aspect,
        cam_zoom,
    );

    let mut players = Vec::new();
    for cid in 0..MAX_CLIENTS as i32 {
        if cid == local_id {
            continue;
        }
        let idx = cid as usize;
        let c = &ctx.gs.clients[idx];
        let ch = &ctx.gs.snap.characters[idx];
        if !ch.active || ctx.gs.snap.player_infos[idx].is_none() || c.spec {
            continue;
        }
        let frozen = if cid == ctx.gs.local_ids[0] || cid == ctx.gs.local_ids[1] {
            c.predicted.freeze_end != 0
        } else {
            c.freeze_end != 0 || (ch.has_extended_data && ch.extended_data.freeze_end != 0)
        };
        let on_screen =
            world_screen.inside(renet_graphics::Vec2::new(c.render_pos.x, c.render_pos.y));
        players.push(renet_extented::ScreenTeeFreezeState {
            client_id: idx,
            on_screen,
            frozen,
        });
    }

    if let Some(fid) = ctx.gs.freeze_alone_tracker.update(dt_s, true, &players) {
        let name = ctx.gs.clients[fid].name.clone();
        let body = if name.is_empty() {
            localize("A tee froze with no other alive tees on screen")
        } else {
            localize("%s froze with no other alive tees on screen").replacen("%s", &name, 1)
        };
        ctx.client.notify_desktop_event(&localize("Tee froze"), &body);
    }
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
    let previous_dummy_input = ctx.gs.dummy_input;
    let controls = ctx.comps.controls();
    ctx.gs.dummy_input = controls.input_data[1 - cl_dummy];
    controls.input_data[cl_dummy].fire = prev_dummy_fire;
    ctx.gs.dummy_input = controls.gores[1 - cl_dummy].suspend(&ctx.gs.dummy_input);
    controls.gores[cl_dummy].resume(&controls.input_data[cl_dummy], &previous_dummy_input);
    controls.fast_input.inputs[1 - cl_dummy] = ctx.gs.dummy_input;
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
        let gores_return = ctx.comps.controls().gores[1 - d].take_suspended_send();
        if gs.dummy_fire != 0 {
            gs.dummy_input.fire = (gs.hammer_input.fire.wrapping_add(1)) & !1;
            gs.dummy_fire = 0;
        }

        if !force
            && !gores_return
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
    ctx.gs.outline_grid = renet_extented::OutlineMapGrid::from_collision(&ctx.gs.collision);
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
            ctx.gs.received_pre_input = true;
            if (0..MAX_CLIENTS).contains(&m.owner) {
                let c = &mut ctx.gs.clients[m.owner as usize];
                c.pre_inputs[m.intended_tick.rem_euclid(200) as usize] = m.clone();
                c.latest_pre_input = Some(m.clone());
            }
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

fn register_extented_commands(ctx: &mut Ctx<'_>) {
    ctx.register(
        renet_extented::CMD_JUMP_HEIGHT_HOLD_NAME,
        "",
        CFGFLAG_CLIENT,
        "Show jump height indicator while held",
        |_, r| {
            let on = r.get_integer(0) != 0;
            Some(Box::new(move |ctx: &mut Ctx<'_>| {
                ctx.gs.jump_height_hold = on;
            }))
        },
    );
    ctx.register(
        renet_extented::CMD_BG_DRAW_HOLD_NAME,
        "",
        CFGFLAG_CLIENT,
        "Draw in world background at cursor while held",
        |_, r| {
            let on = r.get_integer(0) != 0;
            Some(Box::new(move |ctx: &mut Ctx<'_>| {
                let slot = usize::from(ctx.config().cl_dummy != 0);
                ctx.gs
                    .cursor_draw
                    .set_input_mode(slot, renet_extented::CursorDrawMode::Draw, on);
            }))
        },
    );
    ctx.register(
        renet_extented::CMD_BG_DRAW_ERASE_NAME,
        "",
        CFGFLAG_CLIENT,
        "Erase cursor drawings near cursor while held",
        |_, r| {
            let on = r.get_integer(0) != 0;
            Some(Box::new(move |ctx: &mut Ctx<'_>| {
                let slot = usize::from(ctx.config().cl_dummy != 0);
                ctx.gs
                    .cursor_draw
                    .set_input_mode(slot, renet_extented::CursorDrawMode::Erase, on);
            }))
        },
    );
    ctx.register(
        renet_extented::CMD_BG_DRAW_CLEAR_NAME,
        "",
        CFGFLAG_CLIENT,
        "Clear all cursor drawings",
        |_, _| {
            Some(Box::new(|ctx: &mut Ctx<'_>| {
                ctx.gs.cursor_draw.reset();
            }))
        },
    );
    ctx.register(
        renet_extented::CMD_CHAT_FILTER_RELOAD_NAME,
        "",
        CFGFLAG_CLIENT,
        "Reload banned words from renet_bannedwords.txt",
        |_, _| {
            Some(Box::new(|ctx: &mut Ctx<'_>| {
                ctx.gs.chat_filter.reload(&ctx.client.storage);
            }))
        },
    );
    ctx.register(
        "add_profile",
        "i[body] i[feet] i[flag] i[emote] s[skin] s[name] s[clan]",
        CFGFLAG_CLIENT,
        "Add a tee profile",
        |_, r| {
            let entry = renet_extented::ProfileEntry {
                body_color: r.get_integer(0),
                feet_color: r.get_integer(1),
                country_flag: r.get_integer(2),
                emote: r.get_integer(3),
                skin_name: r.get_string(4).to_owned(),
                name: r.get_string(5).to_owned(),
                clan: r.get_string(6).to_owned(),
            };
            Some(Box::new(move |ctx: &mut Ctx<'_>| {
                if ctx.gs.extented.profiles.len() < renet_extented::MAX_PROFILES {
                    ctx.gs.extented.profiles.push(entry);
                    ctx.gs.extented.save(&ctx.client.storage);
                }
            }))
        },
    );

    for spec in renet_extented::EXTENTED_COMMANDS {
        let name = spec.name;
        let kind = spec.kind;
        ctx.register(name, spec.console_params(), CFGFLAG_CLIENT, spec.help, move |_, r| {
            let arg = if r.num_arguments() > 0 {
                Some(match kind {
                    renet_extented::CommandValueKind::Text => r.get_string(0).to_owned(),
                    _ => r.get_integer(0).to_string(),
                })
            } else {
                None
            };
            Some(Box::new(move |ctx: &mut Ctx<'_>| {
                apply_extented_console_command(ctx, name, kind, arg.as_deref());
            }))
        });
    }
}

fn apply_extented_console_command(
    ctx: &mut Ctx<'_>,
    name: &'static str,
    kind: renet_extented::CommandValueKind,
    arg: Option<&str>,
) {
    let Some(raw) = arg else {
        let val = ctx.gs.extented.get_value_string(name).unwrap_or_default();
        let line = format!(
            "{name}: {val} ({})",
            renet_extented::format_console_domain(kind)
        );
        ctx.client.console.print(
            renet_console::OUTPUT_LEVEL_STANDARD,
            "extented",
            &crate::util::str_copy(&line, 256),
            renet_console::CONSOLE_DEFAULT_COLOR,
        );
        return;
    };
    if let Err(err) = ctx.gs.extented.apply_key_value(name, raw) {
        ctx.client.console.print(
            renet_console::OUTPUT_LEVEL_STANDARD,
            "extented",
            &crate::util::str_copy(&err, 256),
            renet_console::CONSOLE_DEFAULT_COLOR,
        );
        return;
    }
    ctx.gs.extented.save(&ctx.client.storage);
    if name == "re_chat_filter" && ctx.gs.extented.chat_filter != 0 {
        ctx.gs.chat_filter.reload(&ctx.client.storage);
    }
    if (name == "re_custom_font" || name == "re_font_size")
        && let Some(text) = ctx.media.text.clone()
    {
        let mut g = ctx.media.graphics.borrow_mut();
        let mut tr = text.borrow_mut();
        if name == "re_custom_font" {
            tr.set_custom_face(&mut g, &ctx.gs.extented.custom_font);
        } else {
            tr.set_font_scale(&mut g, ctx.gs.extented.font_size as f32 / 100.0);
        }
        ctx.cmds.push_top(|gc, client| client.on_window_resize(gc));
    } else if name.starts_with("re_identity_hide") {
        ctx.cmds.push_top(|gc, client| client.on_window_resize(gc));
    }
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

        register_extented_commands(&mut ctx);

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
        if let Some(controls) = &mut self.comps.controls {
            controls.gores[1].reset(&controls.input_data[1]);
            controls.pending_auto_hammer[1] = true;
        }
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
        crate::components::menus::sync_extented_binds(&mut ctx);
        ctx.gs.extented.save(&ctx.client.storage);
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

    fn check_fast_input(&mut self, client: &mut Client) -> bool {
        if self.gs.extented.active_input_pred_mode() == renet_extented::INPUT_PRED_OFF {
            return false;
        }
        let ctx = self.ctx(client);
        let mut controls = ctx.comps.controls.take().expect("controls busy");
        let changed = controls.check_new_input(&ctx);
        ctx.gs.fast_inputs = controls.fast_input.inputs;
        ctx.comps.controls = Some(controls);
        changed
    }

    fn on_network_timing_sample(&mut self, rtt_ms: f32, input_margin_ms: f32) {
        self.gs
            .network_timing
            .update_input_timing(rtt_ms, input_margin_ms);
    }

    fn on_snapshot_arrival(
        &mut self,
        now_ticks: i64,
        freq: i64,
        tick_delta: i32,
        tick_speed: i32,
        dummy: usize,
    ) {
        self.gs
            .network_timing
            .update_snapshot_arrival(now_ticks, freq, tick_delta, tick_speed, dummy as i32);
        if let Ok(lid) = usize::try_from(self.gs.snap.local_client_id)
            && let Some(Some(info)) = self.gs.snap.player_infos.get(lid)
        {
            self.gs.network_timing.update_ping_sample(info.latency);
        }
    }

    fn always_repredict(&self) -> bool {
        self.gs.extented.always_repredict != 0
    }

    fn fast_map_download_window(&self) -> Option<i32> {
        (self.gs.extented.fast_map_download != 0)
            .then_some(self.gs.extented.fast_map_download_window)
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
            camera.base_zoom()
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

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::Arc;

    use renet_client::{Client, GameClient as EngineGameClient, HeadlessInput};
    use renet_console::config::ConfigManager;
    use renet_console::{CFGFLAG_CLIENT, CLIENT_ID_UNSPECIFIED, Console};
    use renet_engine::storage::Storage;

    use super::GameClient;
    use crate::headless::{NullBackend, SharedGraphics, SharedSound};
    use crate::text_storage::TextStorage;

    #[test]
    fn re_console_commands_update_extented_config_and_save() {
        let tmp = std::env::temp_dir().join(format!(
            "renet_ext_cmd_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).expect("mkdir temp");
        let tmp_str = tmp.to_str().expect("utf8 path");
        let mut raw_storage = Storage::default();
        assert!(raw_storage.add_path(tmp_str));
        let storage = Arc::new(raw_storage);
        let mut console = Console::new(CFGFLAG_CLIENT);
        let config_manager = ConfigManager::init(&mut console);
        let graphics = Rc::new(RefCell::new(renet_graphics::Graphics::new(
            renet_graphics::GfxConfig::default(),
            Box::new(NullBackend),
            Some(Box::new(TextStorage(storage.clone()))),
        )));
        let sound = Rc::new(RefCell::new(renet_sound::Sound::new(
            Box::new(renet_sound::device::NullBackend),
            None,
        )));
        let engine_text = Rc::new(RefCell::new(None));
        let mut client = Client::new(
            console,
            config_manager,
            storage,
            Box::new(SharedGraphics::new(graphics.clone(), engine_text.clone())),
            Box::new(SharedSound {
                sound,
                device: false,
            }),
            Box::new(HeadlessInput::default()),
        );
        let media = crate::Media {
            graphics,
            text: None,
            create_text: false,
            sound: Rc::new(RefCell::new(renet_sound::Sound::new(
                Box::new(renet_sound::device::NullBackend),
                None,
            ))),
            render_tools: RefCell::new(None),
            ui: RefCell::new(renet_ui::Ui::new()),
            engine_text,
        };
        let mut game = GameClient::new(media);
        client.register_commands();
        GameClient::on_console_init(&mut game, &mut client);

        client.console.execute_line("re_fast_input 1", CLIENT_ID_UNSPECIFIED, false);
        client.console.execute_line("re_fast_input_amount 35", CLIENT_ID_UNSPECIFIED, false);
        client.console.execute_line("re_hammer_mode 2", CLIENT_ID_UNSPECIFIED, false);
        client.console.execute_line("re_custom_font Inter", CLIENT_ID_UNSPECIFIED, false);
        client.console.execute_line_stroked(true, "+re_jump_height", CLIENT_ID_UNSPECIFIED, false);
        game.process_pending(&mut client);

        assert_eq!(game.gs.extented.fast_input, 1);
        assert_eq!(game.gs.extented.fast_input_amount, 35);
        assert_eq!(game.gs.extented.hammer_mode, 2);
        assert_eq!(game.gs.extented.custom_font, "Inter");
        assert!(game.gs.jump_height_hold);

        client.console.execute_line_stroked(false, "+re_jump_height", CLIENT_ID_UNSPECIFIED, false);
        game.process_pending(&mut client);
        assert!(!game.gs.jump_height_hold);

        client.console.execute_line("re_frozen_tees 1", CLIENT_ID_UNSPECIFIED, false);
        client.console.execute_line("re_frozen_tees_layout 2", CLIENT_ID_UNSPECIFIED, false);
        client.console.execute_line_stroked(true, "+re_bg_draw", CLIENT_ID_UNSPECIFIED, false);
        game.process_pending(&mut client);
        assert_eq!(game.gs.extented.frozen_tees, 1);
        assert_eq!(game.gs.extented.frozen_tees_layout, 2);
        client.console.execute_line_stroked(false, "+re_bg_draw", CLIENT_ID_UNSPECIFIED, false);
        client.console.execute_line("re_bg_draw_clear", CLIENT_ID_UNSPECIFIED, false);
        game.process_pending(&mut client);
        assert_eq!(game.gs.cursor_draw.stroke_count(), 0);

        // Verify toggling cursor off while scoreboard is active and always-cursor is enabled.
        client.console.execute_line("bind lalt toggle_scoreboard_cursor", CLIENT_ID_UNSPECIFIED, false);
        client.console.execute_line("re_scoreboard_always_cursor 1", CLIENT_ID_UNSPECIFIED, false);
        client.console.execute_line_stroked(true, "+scoreboard", CLIENT_ID_UNSPECIFIED, false);
        game.process_pending(&mut client);
        {
            let mut ctx = game.ctx(&mut client);
            ctx.with_component(crate::component::ComponentId::Menus, |c, _ctx| {
                let m = c
                    .as_any_mut()
                    .downcast_mut::<crate::components::menus::Menus>()
                    .expect("menus");
                m.menu_active = false;
            });
            ctx.with_component(crate::component::ComponentId::Scoreboard, |c, ctx| {
                let sb = c
                    .as_any_mut()
                    .downcast_mut::<crate::components::scoreboard::Scoreboard>()
                    .expect("scoreboard");
                sb.force_auto_unlock_for_test(ctx);
            });
            assert!(ctx.comps.scoreboard().is_mouse_unlocked());
            let event = renet_client::input::InputEvent {
                key: renet_console::keys::KEY_LALT,
                flags: renet_client::input::FLAG_PRESS,
                input_count: 0,
                text: String::new(),
            };
            super::on_input(&mut ctx, &event);
            assert!(!ctx.comps.scoreboard().is_mouse_unlocked());
        }

        let saved = std::fs::read_to_string(tmp.join(renet_extented::EXTENTED_CONFIG_FILE))
            .expect("saved cfg");
        assert!(saved.contains("re_fast_input 1"));
        assert!(saved.contains("re_hammer_mode 2"));
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
