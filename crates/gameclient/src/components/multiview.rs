//! `CMultiView` (`components/multiview.cpp`): spectating several players
//! at once (camera position and zoom over the viewed players), and the
//! `Spectate` helper of `CSpectator` it uses.

use renet_client::ClientState;
use renet_game::vmath::*;
use renet_protocol::game::*;
use renet_protocol::system::{MAX_CLIENTS, MSGFLAG_VITAL};

use super::camera::{Camera, CameraEnv};
use crate::component::{Component, Ctx};
use crate::state::MAX;

fn map_value(max_value: f32, min_value: f32, max_range: f32, min_range: f32, value: f32) -> f32 {
    (max_range - min_range) / (max_value - min_value) * (value - min_value) + min_range
}

/// `CSpectator::Spectate(SpectatorId)`.
pub fn spectate(ctx: &mut Ctx<'_>, spectator_id: i32) {
    assert!(
        spectator_id == SPEC_FREEVIEW
            || spectator_id == SPEC_FOLLOW
            || (0..MAX_CLIENTS).contains(&spectator_id),
        "Invalid SpectatorId: {spectator_id}"
    );
    if ctx.client.state() == ClientState::DemoPlayback {
        ctx.gs.demo_spec_id = spectator_id;
        // the original seeks to the current tick when the demo is paused
        // (`m_Menus.DemoSeekTick(TICK_CURRENT)`), which the demo menu does
        return;
    }
    if ctx.gs.snap.spec_info.spectator_id == spectator_id {
        return;
    }
    if ctx.client.is_sixup() {
        let msg = if spectator_id == SPEC_FREEVIEW {
            renet_protocol::game7::NetMsgClSetSpectatorMode {
                spec_mode: renet_protocol::game7::SPEC_FREEVIEW,
                spectator_id: -1,
            }
        } else {
            renet_protocol::game7::NetMsgClSetSpectatorMode {
                spec_mode: renet_protocol::game7::SPEC_PLAYER,
                spectator_id,
            }
        };
        ctx.client.send_pack_msg_active(&msg, MSGFLAG_VITAL, true);
        return;
    }
    let msg = NetMsgClSetSpectatorMode { spectator_id };
    ctx.client.send_pack_msg_active(&msg, MSGFLAG_VITAL, false);
}

/// `CMultiView::CViewedClient`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ViewedClient {
    pub is_viewed: bool,
    pub vanish: bool,
    pub last_freeze: f32,
}

impl ViewedClient {
    fn reset(&mut self) {
        self.is_viewed = false;
        self.last_freeze = 0.0;
        self.vanish = false;
    }
}

/// `CMultiView`.
pub struct MultiView {
    pub team: i32,
    pub personal_zoom: f32,
    pub show_hud: bool,
    pub activated: bool,
    pub viewed_clients: [ViewedClient; MAX],
    pub only_one_player: bool,
    pub is_init: bool,
    pub teleported: bool,
    pub old_pos: Vec2,
    pub old_personal_zoom: f32,
    pub second_chance: f32,
    pub old_camera_distance: f32,
}

impl Default for MultiView {
    fn default() -> Self {
        MultiView {
            team: 0,
            personal_zoom: 0.0,
            show_hud: false,
            activated: false,
            viewed_clients: [ViewedClient::default(); MAX],
            only_one_player: false,
            is_init: false,
            teleported: false,
            old_pos: Vec2::default(),
            old_personal_zoom: 0.0,
            second_chance: 0.0,
            old_camera_distance: 0.0,
        }
    }
}

fn set_camera_zoom(
    ctx: &mut Ctx<'_>,
    multi_view_active: bool,
    target: f32,
    smoothness: i32,
    is_user: bool,
) {
    let env = CameraEnv::from_ctx_with_multi_view(ctx, multi_view_active);
    let cfg = ctx.config().clone();
    ctx.comps
        .camera()
        .set_zoom(&cfg, &env, target, smoothness, is_user);
}

impl MultiView {
    pub fn is_activated(&self) -> bool {
        self.activated
    }
    pub fn set_activated(&mut self, a: bool) {
        self.activated = a;
    }
    pub fn show_hud(&self) -> bool {
        self.show_hud
    }
    pub fn team(&self) -> i32 {
        self.team
    }
    pub fn is_viewed(&self, client_id: i32) -> bool {
        (0..MAX_CLIENTS).contains(&client_id) && self.viewed_clients[client_id as usize].is_viewed
    }
    pub fn view_player(&mut self, client_id: i32) {
        if (0..MAX_CLIENTS).contains(&client_id) {
            self.viewed_clients[client_id as usize].is_viewed = true;
        }
    }
    pub fn toggle_view(&mut self, client_id: i32) {
        if (0..MAX_CLIENTS).contains(&client_id) {
            let v = &mut self.viewed_clients[client_id as usize].is_viewed;
            *v = !*v;
        }
    }
    pub fn clear_views(&mut self) {
        for v in &mut self.viewed_clients {
            v.is_viewed = false;
        }
    }
    pub fn add_personal_zoom(&mut self, amount: f32) {
        self.personal_zoom += amount;
    }
    pub fn set_personal_zoom(&mut self, zoom: f32) {
        self.personal_zoom = zoom;
    }
    fn is_any_viewed(&self) -> bool {
        self.viewed_clients.iter().any(|v| v.is_viewed)
    }
    /// `FindFirstViewed()` (may return `SPEC_FREEVIEW`).
    pub fn find_first_viewed(&self) -> i32 {
        self.viewed_clients
            .iter()
            .position(|v| v.is_viewed && !v.vanish)
            .map_or(SPEC_FREEVIEW, |i| i as i32)
    }
    pub fn clear_view(&mut self, client_id: i32) {
        if (0..MAX_CLIENTS).contains(&client_id) {
            self.viewed_clients[client_id as usize].reset();
        }
    }
    fn clear_all(&mut self) {
        for v in &mut self.viewed_clients {
            v.reset();
        }
    }

    fn reset_state(&mut self) {
        self.personal_zoom = 0.0;
        self.activated = false;
        self.is_init = false;
    }

    /// `Reset()`: full reset, restoring the camera zoom as well.
    pub fn reset(&mut self, ctx: &mut Ctx<'_>) {
        let cfg = ctx.client.config();
        let (z, s) = (
            Camera::zoom_steps_to_value((cfg.cl_default_zoom - 10) as f32),
            cfg.cl_smooth_zoom_time,
        );
        set_camera_zoom(ctx, self.activated, z, s, true);
        self.personal_zoom = 0.0;
        self.teleported = false;
        self.old_camera_distance = 0.0;
        self.reset_state();
    }

    fn on_kill_message(&mut self, ctx: &mut Ctx<'_>, m: &NetMsgSvKillMsg) {
        let victim = m.victim as usize;
        if ctx.config().sv_solo_server != 0
            || ctx.gs.game_info.pvp
            || !self.is_any_viewed()
            || self.team != 0
            || victim >= MAX
            || !self.viewed_clients[victim].is_viewed
            || ctx.gs.clients[victim].spec
            || self.only_one_player
        {
            return;
        }
        self.viewed_clients[victim].is_viewed = false;

        // if everyone of a team killed, we have no ids to spectate anymore,
        // so we disable multi view
        if !self.is_any_viewed() {
            self.reset(ctx);
            return;
        }

        // the "main" tee killed, search a new one
        if ctx.gs.snap.spec_info.spectator_id != m.victim {
            return;
        }
        let new_id = self.find_first_viewed();
        if new_id == SPEC_FREEVIEW {
            return;
        }
        let c = &mut self.viewed_clients[new_id as usize];
        c.reset();
        c.is_viewed = true;
        spectate(ctx, new_id);
    }

    /// `UpdateActivation()`.
    pub fn update_activation(&mut self, ctx: &mut Ctx<'_>) {
        // check if multi view got activated
        if self.is_init || !self.activated {
            return;
        }
        let mut team_id = 0;
        if ctx.gs.snap.spec_info.spectator_id >= 0 {
            team_id = ctx.gs.teams.team(ctx.gs.snap.spec_info.spectator_id);
        }
        if team_id > MAX_CLIENTS || team_id < 0 {
            team_id = 0;
        }
        if !self.init(ctx, team_id) {
            self.reset(ctx);
        }
    }

    /// `CheckReset()`.
    pub fn check_reset(&mut self, ctx: &mut Ctx<'_>) {
        if !self.activated && self.is_init {
            self.reset(ctx);
        }
    }

    fn player_pos_snap(ctx: &Ctx<'_>, id: usize) -> Option<Vec2> {
        if ctx.gs.snap.characters[id].active {
            let c = &ctx.gs.snap.characters[id].cur.character_core;
            Some(Vec2::new(c.x as f32, c.y as f32))
        } else if ctx.gs.clients[id].spec {
            Some(ctx.gs.clients[id].spec_char)
        } else {
            None
        }
    }

    fn player_pos_render(ctx: &Ctx<'_>, id: usize) -> Option<Vec2> {
        if ctx.gs.snap.characters[id].active {
            Some(ctx.gs.clients[id].render_pos)
        } else if ctx.gs.clients[id].spec {
            Some(ctx.gs.clients[id].spec_char)
        } else {
            None
        }
    }

    fn init(&mut self, ctx: &mut Ctx<'_>, team: i32) -> bool {
        self.clear_all();
        self.is_init = true;

        // get the current view coordinates
        let aspect = ctx.media.graphics.borrow().screen_aspect();
        let (cam_center, cam_zoom) = {
            let c = ctx.comps.camera();
            (c.center, c.zoom)
        };
        let (width, height) = renet_graphics::screen::calc_screen_params(aspect, cam_zoom);
        let axis_x = Vec2::new(cam_center.x - width / 2.0, cam_center.x + width / 2.0);
        let axis_y = Vec2::new(cam_center.y - height / 2.0, cam_center.y + height / 2.0);

        if team > 0 {
            self.team = team;
            for id in 0..MAX_CLIENTS {
                if ctx.gs.teams.team(id) == team {
                    self.view_player(id);
                }
            }
        } else {
            // -1 is used temporarily for "we don't know which team to
            // spectate yet"
            self.team = -1;
            let mut count = 0;
            for id in 0..MAX_CLIENTS {
                let Some(p) = Self::player_pos_snap(ctx, id as usize) else {
                    continue;
                };
                // skip players that aren't in view
                if p.x <= axis_x.x || p.x >= axis_x.y || p.y <= axis_y.x || p.y >= axis_y.y {
                    continue;
                }
                if self.team == -1 {
                    self.team = ctx.gs.teams.team(id);
                } else if self.team != 0 && ctx.gs.teams.team(id) != self.team {
                    // mismatched teams; remove all previously added players
                    // again and switch to team 0 instead
                    for prev in 0..id as usize {
                        self.viewed_clients[prev].is_viewed = false;
                    }
                    self.team = 0;
                }
                self.view_player(id);
                count += 1;
            }
            if self.team == -1 {
                self.team = 0;
            }
            // we are spectating only one player
            self.only_one_player = count == 1;
        }

        if self.is_any_viewed() {
            let spectator_id = ctx.gs.snap.spec_info.spectator_id;
            let mut new_spectator_id = SPEC_FREEVIEW;
            let mut cur_position = cam_center;
            if spectator_id != SPEC_FREEVIEW
                && spectator_id >= 0
                && ctx.gs.snap.characters[spectator_id as usize].active
            {
                let c = &ctx.gs.snap.characters[spectator_id as usize]
                    .cur
                    .character_core;
                cur_position = Vec2::new(c.x as f32, c.y as f32);
            }
            let mut closest = i32::MAX;
            for id in 0..MAX {
                let Some(info) = ctx.gs.snap.player_infos[id] else {
                    continue;
                };
                if info.team == TEAM_SPECTATORS || ctx.gs.teams.team(id as i32) != self.team {
                    continue;
                }
                let Some(p) = Self::player_pos_render(ctx, id) else {
                    continue;
                };
                let dist = distance(cur_position, p) as i32;
                if new_spectator_id == SPEC_FREEVIEW || dist < closest {
                    new_spectator_id = id as i32;
                    closest = dist;
                }
            }
            if new_spectator_id != SPEC_FREEVIEW {
                spectate(ctx, new_spectator_id);
            }
            return true;
        }
        false
    }

    /// `UpdateView()`.
    pub fn update_view(&mut self, ctx: &mut Ctx<'_>) {
        let any_viewed = self.is_any_viewed();
        let mut min_pos = Vec2::default();
        let mut max_pos = Vec2::default();
        let mut sum_vel = 0.0f32;
        let mut amount_players = 0;
        let local_time = ctx.client.local_time();

        for id in 0..MAX {
            // look at players who are vanished
            if self.viewed_clients[id].vanish
                && self.viewed_clients[id].last_freeze + 6.0 <= local_time
                && ctx.gs.clients[id].freeze_end == 0
            {
                // not in freeze anymore and the delay is over
                self.viewed_clients[id].vanish = false;
                self.viewed_clients[id].last_freeze = 0.0;
            }
            let vc = self.viewed_clients[id];
            // we look at team 0 and the player is not in the spec list
            if any_viewed && !vc.is_viewed {
                continue;
            }
            // player is vanished
            if vc.vanish {
                continue;
            }
            // the player is not in the team we are spectating
            if ctx.gs.teams.team(id as i32) != self.team {
                continue;
            }
            let Some(player_pos) = Self::player_pos_render(ctx, id) else {
                continue;
            };

            // player is far away and frozen
            if distance(self.old_pos, player_pos) > 1100.0 && ctx.gs.clients[id].freeze_end != 0 {
                // check if the player is frozen for more than 3 seconds, if
                // so vanish them
                if self.viewed_clients[id].last_freeze == 0.0 {
                    self.viewed_clients[id].last_freeze = local_time;
                } else if self.viewed_clients[id].last_freeze + 3.0 <= local_time {
                    self.viewed_clients[id].vanish = true;
                    // player we want to be vanished is our "main" tee, so
                    // lets switch the tee
                    if id as i32 == ctx.gs.snap.spec_info.spectator_id {
                        let first = self.find_first_viewed();
                        spectate(ctx, first);
                    }
                }
            } else if self.viewed_clients[id].last_freeze != 0.0 {
                self.viewed_clients[id].last_freeze = 0.0;
            }

            // set the minimum and maximum position
            if amount_players == 0 {
                min_pos = player_pos;
                max_pos = player_pos;
            } else {
                min_pos.x = min_pos.x.min(player_pos.x);
                max_pos.x = max_pos.x.max(player_pos.x);
                min_pos.y = min_pos.y.min(player_pos.y);
                max_pos.y = max_pos.y.max(player_pos.y);
            }

            // sum up the velocity of all players we are spectating
            let c = &ctx.gs.snap.characters[id].cur.character_core;
            sum_vel +=
                length(Vec2::new(c.vel_x as f32 / 256.0, c.vel_y as f32 / 256.0)) * 50.0 / 32.0;
            amount_players += 1;
        }

        // if we have found no players, we disable multi view
        if amount_players == 0 {
            if self.second_chance == 0.0 {
                self.second_chance = local_time + 0.3;
            } else if self.second_chance < local_time {
                self.reset(ctx);
            }
            return;
        } else if self.second_chance != 0.0 {
            self.second_chance = 0.0;
        }

        // if we only have one tee that's in the list, we activate solo-mode
        self.only_one_player = false;
        for vc in &self.viewed_clients {
            if vc.is_viewed {
                if !self.only_one_player {
                    self.only_one_player = true;
                } else {
                    // we found a second view, so we can stop searching
                    self.only_one_player = false;
                    break;
                }
            }
        }

        let target_pos = Vec2::new((min_pos.x + max_pos.x) / 2.0, (min_pos.y + max_pos.y) / 2.0);
        // dont hide the position hud if its only one player
        self.show_hud = amount_players == 1;
        // get the average velocity
        let avg_vel = (sum_vel / amount_players as f32).clamp(0.0, 1000.0);

        let zoom = self.calculate_zoom(ctx, min_pos, max_pos, avg_vel);
        if self.old_personal_zoom == self.personal_zoom {
            let s = ctx.config().cl_multiview_zoom_smoothness;
            set_camera_zoom(ctx, self.activated, zoom, s, false);
        } else {
            set_camera_zoom(ctx, self.activated, zoom, 50, false);
        }

        let m = self.calculate_multiplier(ctx, target_pos);
        ctx.gs.snap.spec_info.position = self.old_pos + (target_pos - self.old_pos) * m;
        self.old_pos = ctx.gs.snap.spec_info.position;
        ctx.gs.snap.spec_info.use_position = true;
    }

    fn calculate_multiplier(&mut self, ctx: &Ctx<'_>, target_pos: Vec2) -> f32 {
        self.calculate_multiplier_with(ctx.config().cl_multiview_sensitivity, target_pos)
    }

    /// `CalculateMultiplier(TargetPos)` with `cl_multiview_sensitivity`.
    pub fn calculate_multiplier_with(&mut self, sensitivity: i32, target_pos: Vec2) -> f32 {
        let max_camera_dist = 200.0;
        let min_camera_dist = 20.0;
        let max_vel = sensitivity as f32 / 150.0;
        let min_vel = 0.007;
        let current_camera_distance = distance(self.old_pos, target_pos);
        let mut upper_limit = 1.0;

        if self.teleported && current_camera_distance <= 100.0 {
            self.teleported = false;
        }

        // somebody got teleported very likely
        if (self.teleported || current_camera_distance - self.old_camera_distance > 100.0)
            && self.old_camera_distance != 0.0
        {
            upper_limit = 0.1; // dont try to compensate it by flickering
            self.teleported = true;
        }
        self.old_camera_distance = current_camera_distance;

        map_value(
            max_camera_dist,
            min_camera_dist,
            max_vel,
            min_vel,
            current_camera_distance,
        )
        .clamp(min_vel, upper_limit)
    }

    fn calculate_zoom(&mut self, ctx: &Ctx<'_>, min_pos: Vec2, max_pos: Vec2, vel: f32) -> f32 {
        let ratio = ctx.media.graphics.borrow().screen_aspect();
        self.calculate_zoom_with(ratio, ctx.config().cl_default_zoom, min_pos, max_pos, vel)
    }

    /// `CalculateZoom(MinPos, MaxPos, Vel)` with the screen aspect and
    /// `cl_default_zoom`.
    pub fn calculate_zoom_with(
        &mut self,
        ratio: f32,
        default_zoom: i32,
        min_pos: Vec2,
        max_pos: Vec2,
        vel: f32,
    ) -> f32 {
        let mut zoom_x = 0.0f32;

        // only calc two axis if the aspect ratio is not 1:1
        if ratio != 1.0 {
            zoom_x = (0.001309 - 0.000328 * ratio) * (max_pos.x - min_pos.x)
                + (0.741413 - 0.032959 * ratio);
        }

        // calculate the according zoom with linear function
        let zoom_y = 0.001309 * (max_pos.y - min_pos.y) + 0.741413;
        // choose the highest zoom
        let mut zoom = zoom_x.max(zoom_y);
        // zoom out to maximum 10 percent of the current zoom for 70 velocity
        let diff = map_value(70.0, 15.0, zoom * 0.10, 0.0, vel).clamp(0.0, zoom * 0.10);
        // zoom should stay between 1.1 and 20.0
        zoom = (zoom + diff).clamp(1.1, 20.0);
        // dont go below default zoom
        zoom = Camera::zoom_steps_to_value((default_zoom - 10) as f32).max(zoom);
        // add the user preference
        zoom -= zoom * 0.1 * self.personal_zoom;
        self.old_personal_zoom = self.personal_zoom;
        zoom
    }
}

impl Component for MultiView {
    crate::component_any!();

    fn on_reset(&mut self, _ctx: &mut Ctx<'_>) {
        self.reset_state();
    }

    fn on_message(&mut self, ctx: &mut Ctx<'_>, msg: &NetMsg) {
        if let NetMsg::SvKillMsg(m) = msg {
            self.on_kill_message(ctx, m);
        }
    }
}
