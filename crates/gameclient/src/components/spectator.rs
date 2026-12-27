//! `CSpectator` (`components/spectator.cpp`): the spectator commands, the
//! spectator selector (free view, multi view, follow, players) and mouse
//! clicks while spectating.

use renet_client::ClientState;
use renet_client::input::{FLAG_PRESS, InputEvent};
use renet_console::keys::{KEY_ESCAPE, KEY_MOUSE_1, KEY_MOUSE_2};
use renet_console::{CFGFLAG_CLIENT, ColorHSLA};
use renet_game::teams::TEAM_FLOCK;
use renet_game::vmath::Vec2;
use renet_graphics::{ColorRgba, Corners, QuadItem, Vec2 as GVec2};
use renet_protocol::game::*;
use renet_protocol::system::MSGFLAG_VITAL;
use renet_text::{TEXTFLAG_ELLIPSIS_AT_END, TextCursor};
use renet_ui::UiRect;

use crate::component::{ActiveApi, Component, ComponentId, Ctx, CursorType};
use crate::components::camera::CameraEnv;
use crate::gameclient::{ClientIdFormat, format_client_id, get_dd_team_color};
use crate::localization::localize;

const MULTI_VIEW: i32 = -4;
const NO_SELECTION: i32 = -3;

const MAX_CLIENTS: i32 = renet_protocol::system::MAX_CLIENTS as i32;

/// `Spectate(SpectatorId)`.
///
/// # Panics
/// For an invalid id, like the original's assertion.
pub fn spectate(ctx: &mut Ctx<'_>, spectator_id: i32) {
    assert!(
        spectator_id == SPEC_FREEVIEW
            || spectator_id == SPEC_FOLLOW
            || (0..MAX_CLIENTS).contains(&spectator_id),
        "Invalid SpectatorId: {spectator_id}"
    );

    if ctx.client.state() == ClientState::DemoPlayback {
        ctx.gs.demo_spec_id = spectator_id;
        // The tick must be rendered for the spectator mode to be updated, so we do it manually when demo playback is paused
        if ctx.client.demo_player().info().info.paused {
            // `m_Menus.DemoSeekTick(IDemoPlayer::TICK_CURRENT)`
            ctx.gs.suppress_events = true;
            ctx.client
                .demo_player_mut()
                .seek_tick(renet_demo::player::TickOffset::Current);
            ctx.gs.suppress_events = false;
            ctx.client.demo_player_mut().pause();
        }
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

/// `CanChangeSpectatorId()`.
fn can_change_spectator_id(ctx: &Ctx<'_>) -> bool {
    // don't change SpectatorId when not spectating
    if !ctx.gs.snap.spec_info.active {
        return false;
    }

    // stop follow mode from changing SpectatorId
    if ctx.client.state() == ClientState::DemoPlayback && ctx.gs.demo_spec_id == SPEC_FOLLOW {
        return false;
    }

    true
}

/// `SpectateNext(Reverse)`.
fn spectate_next(ctx: &mut Ctx<'_>, reverse: bool) {
    let mut cur_index: i32 = -1;
    let infos = ctx.gs.snap.info_by_dd_team_name;

    // m_SpectatorId may be uninitialized if m_Active is false
    if ctx.gs.snap.spec_info.active {
        for (i, info) in infos.iter().enumerate() {
            if info.is_some_and(|p| p.client_id == ctx.gs.snap.spec_info.spectator_id) {
                cur_index = i as i32;
                break;
            }
        }
    }

    let start = if cur_index != -1 {
        if reverse {
            cur_index - 1
        } else {
            cur_index + 1
        }
    } else if reverse {
        -1
    } else {
        0
    };

    let increment = if reverse { -1 } else { 1 };

    for i in 0..MAX_CLIENTS {
        let mut player_index = (start + i * increment) % MAX_CLIENTS;
        // % in C++ takes the sign of the dividend, not divisor
        if player_index < 0 {
            player_index += MAX_CLIENTS;
        }

        if let Some(info) = infos[player_index as usize] {
            if info.team != TEAM_SPECTATORS {
                spectate(ctx, info.client_id);
                break;
            }
        }
    }
}

/// `SpectateClosest()`.
pub fn spectate_closest(ctx: &mut Ctx<'_>) {
    if !can_change_spectator_id(ctx) {
        return;
    }

    let spectator_id = ctx.gs.snap.spec_info.spectator_id;

    let mut new_spectator_id = -1;

    let mut cur_position = ctx.comps.camera().center;
    if spectator_id != SPEC_FREEVIEW && ctx.gs.snap.characters[spectator_id as usize].active {
        let cur = &ctx.gs.snap.characters[spectator_id as usize].cur;
        cur_position = Vec2::new(cur.character_core.x as f32, cur.character_core.y as f32);
    }

    let mut closest_distance = i32::MAX;
    for client_id in 0..MAX_CLIENTS {
        let snap = &ctx.gs.snap;
        if client_id == spectator_id
            || !snap.characters[client_id as usize].active
            || snap.player_infos[client_id as usize].is_none_or(|p| p.team == TEAM_SPECTATORS)
        {
            continue;
        }

        if ctx.client.state() != ClientState::DemoPlayback && client_id == snap.local_client_id {
            continue;
        }

        let c = &snap.characters[client_id as usize].cur;
        let distance = renet_game::vmath::distance(
            cur_position,
            Vec2::new(c.character_core.x as f32, c.character_core.y as f32),
        ) as i32;
        if new_spectator_id == -1 || distance < closest_distance {
            new_spectator_id = client_id;
            closest_distance = distance;
        }
    }
    if new_spectator_id > -1 {
        spectate(ctx, new_spectator_id);
    }
}

/// `CSpectator`.
pub struct Spectator {
    active: bool,
    was_active: bool,

    selected_spectator_id: i32,
    selector_mouse: Vec2,

    touch_state: renet_ui::TouchState,

    multi_view_activate_delay: f32,
}

impl Default for Spectator {
    fn default() -> Self {
        Self::new()
    }
}

impl Spectator {
    pub fn new() -> Self {
        let mut s = Spectator {
            active: false,
            was_active: false,
            selected_spectator_id: NO_SELECTION,
            selector_mouse: Vec2::new(0.0, 0.0),
            touch_state: renet_ui::TouchState::default(),
            multi_view_activate_delay: 0.0,
        };
        s.reset();
        s
    }

    /// `OnReset()`.
    fn reset(&mut self) {
        self.was_active = false;
        self.active = false;
        self.selected_spectator_id = NO_SELECTION;
        self.touch_state = renet_ui::TouchState::default();
        self.multi_view_activate_delay = 0.0;
    }

    fn with_self(ctx: &mut Ctx<'_>, f: impl FnOnce(&mut Spectator, &mut Ctx<'_>)) {
        ctx.with_component(ComponentId::Spectator, |c, ctx| {
            f(
                c.as_any_mut()
                    .downcast_mut::<Spectator>()
                    .expect("spectator"),
                ctx,
            )
        });
    }
}

impl ActiveApi for Spectator {
    fn is_active(&self) -> bool {
        self.active
    }
}

impl Component for Spectator {
    crate::component_any!();

    fn on_console_init(&mut self, ctx: &mut Ctx<'_>) {
        ctx.register(
            "+spectate",
            "",
            CFGFLAG_CLIENT,
            "Open spectator mode selector",
            |_c, r| {
                let on = r.get_integer(0) != 0;
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    if crate::components::scoreboard::is_active(ctx) {
                        return;
                    }
                    let can = ctx.gs.snap.spec_info.active
                        || ctx.client.state() == ClientState::DemoPlayback;
                    Spectator::with_self(ctx, |s, _| s.active = can && on);
                }))
            },
        );
        ctx.register(
            "spectate",
            "i[spectator-id]",
            CFGFLAG_CLIENT,
            "Switch spectator mode",
            |_c, r| {
                let spectator_id = r.get_integer(0);
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    if !can_change_spectator_id(ctx) {
                        return;
                    }
                    if spectator_id != SPEC_FREEVIEW
                        && spectator_id != SPEC_FOLLOW
                        && !(0..MAX_CLIENTS).contains(&spectator_id)
                    {
                        renet_client::logger::error(
                            "spectator",
                            &format!("Invalid spectator ID: {spectator_id}"),
                        );
                        return;
                    }
                    spectate(ctx, spectator_id);
                }))
            },
        );
        ctx.register(
            "spectate_next",
            "",
            CFGFLAG_CLIENT,
            "Spectate the next player",
            |_c, _r| {
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    if !can_change_spectator_id(ctx) {
                        return;
                    }
                    spectate_next(ctx, false);
                }))
            },
        );
        ctx.register(
            "spectate_previous",
            "",
            CFGFLAG_CLIENT,
            "Spectate the previous player",
            |_c, _r| {
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    if !can_change_spectator_id(ctx) {
                        return;
                    }
                    spectate_next(ctx, true);
                }))
            },
        );
        ctx.register(
            "spectate_closest",
            "",
            CFGFLAG_CLIENT,
            "Spectate the closest player",
            |_c, _r| Some(Box::new(move |ctx: &mut Ctx<'_>| spectate_closest(ctx))),
        );
        ctx.register(
            "spectate_multiview",
            "i[id]",
            CFGFLAG_CLIENT,
            "Add/remove Client-IDs to spectate them exclusively (-1 to reset)",
            |_c, r| {
                let input = r.get_integer(0);
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    if input == -1 {
                        ctx.comps.multi_view().clear_views(); // remove everyone from multiview
                    } else if (0..MAX_CLIENTS).contains(&input) {
                        ctx.comps.multi_view().toggle_view(input); // activate or deactivate one player from multiview
                    }
                }))
            },
        );
    }

    fn on_cursor_move(&mut self, ctx: &mut Ctx<'_>, x: f32, y: f32, ty: CursorType) -> bool {
        if !self.active {
            return false;
        }
        let (mut x, mut y) = (x, y);
        let ty = match ty {
            CursorType::None => renet_ui::CursorType::None,
            CursorType::Mouse => renet_ui::CursorType::Mouse,
            CursorType::Joystick => renet_ui::CursorType::Joystick,
        };
        ctx.media.ui.borrow().convert_mouse_move(&mut x, &mut y, ty);
        self.selector_mouse += Vec2::new(x, y);
        true
    }

    fn on_input(&mut self, ctx: &mut Ctx<'_>, event: &InputEvent) -> bool {
        if self.active && event.flags & FLAG_PRESS != 0 && event.key == KEY_ESCAPE {
            self.reset();
            return true;
        }

        if ctx.config().cl_spectator_mouseclicks != 0
            && ctx.gs.snap.spec_info.active
            && !self.active
            && !ctx.comps.multi_view().is_activated()
            && !ctx.media.ui.borrow().is_popup_open()
            && !ctx.comps.game_console().is_active()
            && !ctx.comps.menus().is_active()
            && event.flags & FLAG_PRESS != 0
            && event.key == KEY_MOUSE_1
        {
            if ctx.gs.snap.spec_info.spectator_id != SPEC_FREEVIEW {
                spectate(ctx, SPEC_FREEVIEW);
            } else {
                spectate_closest(ctx);
            }
            return true;
        }

        let env = CameraEnv::from_ctx(ctx);
        let cfg = ctx.client.config();
        let camera = ctx.comps.camera();
        if camera.spectating_player()
            && camera.can_use_auto_spec_camera(cfg, &env)
            && event.flags & FLAG_PRESS != 0
            && event.key == KEY_MOUSE_2
        {
            camera.reset_auto_spec_camera();
            return true;
        }

        false
    }

    fn on_release(&mut self, _ctx: &mut Ctx<'_>) {
        self.reset();
    }

    fn on_reset(&mut self, _ctx: &mut Ctx<'_>) {
        self.reset();
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let state = ctx.client.state();
        if state != ClientState::Online && state != ClientState::DemoPlayback {
            return;
        }
        let demo = state == ClientState::DemoPlayback;

        if !ctx.comps.multi_view().is_activated()
            && self.multi_view_activate_delay != 0.0
            && self.multi_view_activate_delay <= ctx.client.local_time()
        {
            self.multi_view_activate_delay = 0.0;
            ctx.comps.multi_view().set_activated(true);
        }

        if !self.active {
            // closing the spectator menu
            if self.was_active {
                if self.selected_spectator_id != NO_SELECTION {
                    if self.selected_spectator_id == MULTI_VIEW {
                        ctx.comps.multi_view().set_activated(true);
                    } else if self.selected_spectator_id == SPEC_FREEVIEW
                        || self.selected_spectator_id == SPEC_FOLLOW
                    {
                        ctx.comps.multi_view().set_activated(false);
                    }

                    if !ctx.comps.multi_view().is_activated() {
                        spectate(ctx, self.selected_spectator_id);
                    }

                    if ctx.comps.multi_view().is_activated()
                        && self.selected_spectator_id != MULTI_VIEW
                        && ctx.gs.teams.team(self.selected_spectator_id)
                            != ctx.comps.multi_view().team()
                    {
                        let mut mv = ctx.comps.multi_view.take().expect("multi_view is busy");
                        mv.reset(ctx);
                        ctx.comps.multi_view = Some(mv);
                        spectate(ctx, self.selected_spectator_id);
                        self.multi_view_activate_delay = ctx.client.local_time() + 0.3;
                    }
                }
                self.was_active = false;
            }
            return;
        }

        if (!ctx.gs.snap.spec_info.active && !demo) || crate::components::scoreboard::is_active(ctx)
        {
            self.reset();
            return;
        }

        self.was_active = true;
        self.selected_spectator_id = NO_SELECTION;

        // draw background
        let screen_aspect = ctx.media.graphics.borrow().screen_aspect();
        let width = 400.0 * 3.0 * screen_aspect;
        let height = 400.0 * 3.0;
        let mut obj_width = 300.0;
        let mut font_size = 20.0;
        let big_font_size = 20.0;
        let start_y = -190.0;
        let mut line_height = 60.0;
        let mut tee_size_mod = 1.0;
        let mut round_radius = 30.0;
        let mut multi_view_selected = false;
        let mut per_line = 8;
        let mut box_move = -10.0;
        let mut box_offset = 0.0;

        let total_players = ctx
            .gs
            .snap
            .info_by_dd_team_name
            .iter()
            .flatten()
            .filter(|p| p.team != TEAM_SPECTATORS)
            .count();

        if total_players > 96 {
            font_size = 15.0;
            line_height = 15.0;
            tee_size_mod = 0.3;
            per_line = 32;
            round_radius = 5.0;
            box_move = 3.0;
            box_offset = 6.0;
        } else if total_players > 64 {
            font_size = 16.0;
            line_height = 19.0;
            tee_size_mod = 0.45;
            per_line = 24;
            round_radius = 6.0;
            box_move = 3.0;
            box_offset = 6.0;
        } else if total_players > 32 {
            font_size = 18.0;
            line_height = 30.0;
            tee_size_mod = 0.7;
            per_line = 16;
            round_radius = 10.0;
            box_move = 3.0;
            box_offset = 6.0;
        }
        if total_players > 16 {
            obj_width = 600.0;
        }

        let screen_size = Vec2::new(width, height);
        let screen_center = Vec2::new(screen_size.x / 2.0, screen_size.y / 2.0);
        let spectator_rect = UiRect::new(
            width / 2.0 - obj_width,
            height / 2.0 - 300.0,
            obj_width * 2.0,
            600.0,
        );
        let spectator_mouse_rect = spectator_rect.margin(20.0);

        let was_touch_pressed = self.touch_state.any_pressed;
        crate::ui_glue::with_ui(ctx, |ui, _| ui.update_touch_state(&mut self.touch_state));
        if self.touch_state.any_pressed {
            let p = self.touch_state.primary_position;
            let touch_pos = Vec2::new((p.x - 0.5) * screen_size.x, (p.y - 0.5) * screen_size.y);
            let tp = screen_center + touch_pos;
            if spectator_mouse_rect.inside(GVec2::new(tp.x, tp.y)) {
                self.selector_mouse = touch_pos;
            }
        } else if was_touch_pressed {
            let p = self.touch_state.primary_position;
            let touch_pos = Vec2::new((p.x - 0.5) * screen_size.x, (p.y - 0.5) * screen_size.y);
            let tp = screen_center + touch_pos;
            if !spectator_rect.inside(GVec2::new(tp.x, tp.y)) {
                self.reset();
                return;
            }
        }

        let gfx_rc = ctx.media.graphics.clone();
        let Some(text_rc) = ctx.media.text.clone() else {
            return;
        };
        let mut gfx = gfx_rc.borrow_mut();
        let mut text = text_rc.borrow_mut();

        gfx.map_screen_to_size(width, height);

        spectator_rect.draw(
            &mut gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.3),
            Corners::ALL,
            20.0,
        );

        // clamp mouse position to selector area
        self.selector_mouse.x = self
            .selector_mouse
            .x
            .clamp(-(obj_width - 20.0), obj_width - 20.0);
        self.selector_mouse.y = self.selector_mouse.y.clamp(-280.0, 280.0);

        let mouse_pressed =
            ctx.client.input.state().key_press(KEY_MOUSE_1) || self.touch_state.primary_pressed;

        let highlight = ColorRgba::new(1.0, 1.0, 1.0, 0.25);
        // draw selections
        if (demo && ctx.gs.demo_spec_id == SPEC_FREEVIEW)
            || (!demo && ctx.gs.snap.spec_info.spectator_id == SPEC_FREEVIEW)
        {
            gfx.draw_rect(
                width / 2.0 - (obj_width - 20.0),
                height / 2.0 - 280.0,
                ((obj_width * 2.0) / 3.0) - 40.0,
                60.0,
                highlight,
                Corners::ALL,
                20.0,
            );
        }

        if ctx.comps.multi_view().is_activated() {
            gfx.draw_rect(
                width / 2.0 - (obj_width - 20.0) + (obj_width * 2.0 / 3.0),
                height / 2.0 - 280.0,
                ((obj_width * 2.0) / 3.0) - 40.0,
                60.0,
                highlight,
                Corners::ALL,
                20.0,
            );
        }

        if demo && ctx.gs.snap.local_client_id >= 0 && ctx.gs.demo_spec_id == SPEC_FOLLOW {
            gfx.draw_rect(
                width / 2.0 - (obj_width - 20.0) + (obj_width * 2.0 * 2.0 / 3.0),
                height / 2.0 - 280.0,
                ((obj_width * 2.0) / 3.0) - 40.0,
                60.0,
                highlight,
                Corners::ALL,
                20.0,
            );
        }

        // the original calls Spectate() and multi view changes in the
        // middle of drawing; they need the game client, so they wait
        // until this frame's drawing is done, in the same order
        enum Deferred {
            SetMultiView(bool),
            Spectate(i32),
            ToggleMultiView { selected: i32 },
            ResetMultiViewAndSpectate(i32),
        }
        let mut deferred: Vec<Deferred> = Vec::new();

        let sm = self.selector_mouse;
        let mut free_view_selected = false;
        if sm.x >= -(obj_width - 20.0)
            && sm.x <= -(obj_width - 20.0) + ((obj_width * 2.0) / 3.0) - 40.0
            && sm.y >= -280.0
            && sm.y <= -220.0
        {
            self.selected_spectator_id = SPEC_FREEVIEW;
            free_view_selected = true;
            if mouse_pressed {
                deferred.push(Deferred::SetMultiView(false));
                deferred.push(Deferred::Spectate(self.selected_spectator_id));
            }
        }
        text.set_text_color(ColorRgba::new(
            1.0,
            1.0,
            1.0,
            if free_view_selected { 1.0 } else { 0.5 },
        ));
        text.text(
            &mut gfx,
            width / 2.0 - (obj_width - 40.0),
            height / 2.0 - 280.0 + (60.0 - big_font_size) / 2.0,
            big_font_size,
            &localize("Free-View"),
            -1.0,
        );

        if sm.x >= -(obj_width - 20.0) + (obj_width * 2.0 / 3.0)
            && sm.x
                <= -(obj_width - 20.0) + (obj_width * 2.0 / 3.0) + ((obj_width * 2.0) / 3.0) - 40.0
            && sm.y >= -280.0
            && sm.y <= -220.0
        {
            self.selected_spectator_id = MULTI_VIEW;
            multi_view_selected = true;
            if mouse_pressed {
                deferred.push(Deferred::SetMultiView(true));
            }
        }
        text.set_text_color(ColorRgba::new(
            1.0,
            1.0,
            1.0,
            if multi_view_selected { 1.0 } else { 0.5 },
        ));
        text.text(
            &mut gfx,
            width / 2.0 - (obj_width - 40.0) + (obj_width * 2.0 / 3.0),
            height / 2.0 - 280.0 + (60.0 - big_font_size) / 2.0,
            big_font_size,
            &localize("Multi-View"),
            -1.0,
        );

        if demo && ctx.gs.snap.local_client_id >= 0 {
            let mut follow_selected = false;
            if sm.x >= -(obj_width - 20.0) + (obj_width * 2.0 * 2.0 / 3.0)
                && sm.x
                    <= -(obj_width - 20.0)
                        + (obj_width * 2.0 * 2.0 / 3.0)
                        + ((obj_width * 2.0) / 3.0)
                        - 40.0
                && sm.y >= -280.0
                && sm.y <= -220.0
            {
                self.selected_spectator_id = SPEC_FOLLOW;
                follow_selected = true;
                if mouse_pressed {
                    deferred.push(Deferred::SetMultiView(false));
                    deferred.push(Deferred::Spectate(self.selected_spectator_id));
                }
            }
            text.set_text_color(ColorRgba::new(
                1.0,
                1.0,
                1.0,
                if follow_selected { 1.0 } else { 0.5 },
            ));
            text.text(
                &mut gfx,
                width / 2.0 - (obj_width - 40.0) + (obj_width * 2.0 * 2.0 / 3.0),
                height / 2.0 - 280.0 + (60.0 - big_font_size) / 2.0,
                big_font_size,
                &localize("Follow"),
                -1.0,
            );
        }

        let mut x = -(obj_width - 35.0);
        let mut y = start_y;

        let mut old_dd_team = -1;
        let infos = ctx.gs.snap.info_by_dd_team_name;
        let render_config = crate::components::map_layers::render_config(ctx);
        let multi_view_activated = ctx.comps.multi_view().is_activated();
        let multi_view_team = ctx.comps.multi_view().team();
        let friend_color = {
            let c = ColorHSLA::from_packed(ctx.config().cl_message_friend_color, false).to_rgba();
            ColorRgba::new(c.x, c.y, c.z, c.a)
        };
        let show_ids = ctx.config().cl_show_ids != 0;

        let mut count = 0;
        for i in 0..MAX_CLIENTS as usize {
            let Some(info) = infos[i] else {
                continue;
            };
            if info.team == TEAM_SPECTATORS {
                continue;
            }

            count += 1;

            if count == per_line + 1 || (count > per_line + 1 && (count - 1) % per_line == 0) {
                x += 290.0;
                y = start_y;
            }

            let dd_team = ctx.gs.teams.team(info.client_id);
            let mut next_dd_team = 0;

            for info2 in infos.iter().skip(i + 1).flatten() {
                if info2.team == TEAM_SPECTATORS {
                    continue;
                }
                next_dd_team = ctx.gs.teams.team(info2.client_id);
                break;
            }

            if old_dd_team == -1 {
                for info2 in infos[..i].iter().rev().flatten() {
                    if info2.team == TEAM_SPECTATORS {
                        continue;
                    }
                    old_dd_team = ctx.gs.teams.team(info2.client_id);
                    break;
                }
            }

            if dd_team != TEAM_FLOCK {
                let c = get_dd_team_color(dd_team, 0.5);
                let color = ColorRgba::new(c.x, c.y, c.z, 0.5);
                let mut corners = 0;
                if old_dd_team != dd_team {
                    corners |= Corners::TL | Corners::TR;
                }
                if next_dd_team != dd_team {
                    corners |= Corners::BL | Corners::BR;
                }
                gfx.draw_rect(
                    width / 2.0 + x - 10.0 + box_offset,
                    height / 2.0 + y + box_move,
                    270.0 - box_offset,
                    line_height,
                    color,
                    corners,
                    round_radius,
                );
            }

            old_dd_team = dd_team;

            if (demo && ctx.gs.demo_spec_id == info.client_id)
                || (!demo && ctx.gs.snap.spec_info.spectator_id == info.client_id)
            {
                gfx.draw_rect(
                    width / 2.0 + x - 10.0 + box_offset,
                    height / 2.0 + y + box_move,
                    270.0 - box_offset,
                    line_height,
                    highlight,
                    Corners::ALL,
                    round_radius,
                );
            }

            let mut player_selected = false;
            if sm.x >= x - 10.0
                && sm.x < x + 260.0
                && sm.y >= y - (line_height / 6.0)
                && sm.y < y + (line_height * 5.0 / 6.0)
            {
                self.selected_spectator_id = info.client_id;
                player_selected = true;
                if mouse_pressed {
                    if multi_view_activated {
                        if multi_view_team == dd_team {
                            deferred.push(Deferred::ToggleMultiView {
                                selected: self.selected_spectator_id,
                            });
                        } else {
                            deferred.push(Deferred::ResetMultiViewAndSpectate(
                                self.selected_spectator_id,
                            ));
                        }
                    } else {
                        deferred.push(Deferred::Spectate(self.selected_spectator_id));
                    }
                }
            }
            let tee_alpha;
            if demo && !ctx.gs.snap.characters[info.client_id as usize].active {
                text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, 0.25));
                tee_alpha = 0.5;
            } else {
                text.set_text_color(ColorRgba::new(
                    1.0,
                    1.0,
                    1.0,
                    if player_selected { 1.0 } else { 0.5 },
                ));
                tee_alpha = 1.0;
            }
            let mut name_cursor = TextCursor::default();
            name_cursor.set_position(GVec2::new(
                width / 2.0 + x + 50.0,
                height / 2.0 + y + box_move + (line_height - font_size) / 2.0,
            ));
            name_cursor.font_size = font_size;
            name_cursor.flags |= TEXTFLAG_ELLIPSIS_AT_END;
            name_cursor.line_width = 180.0;
            if show_ids {
                let id = format_client_id(
                    ctx.gs.snap.highest_client_id,
                    info.client_id,
                    ClientIdFormat::IndentAuto,
                );
                text.text_ex(&mut gfx, &mut name_cursor, &id, None);
            }
            let masked_name = crate::gameclient::mask_identity_str(
                ctx,
                &ctx.gs.clients[info.client_id as usize].name,
            );
            text.text_ex(&mut gfx, &mut name_cursor, &masked_name, None);

            if multi_view_activated {
                let mv = ctx.comps.multi_view();
                if mv.is_viewed(info.client_id) {
                    text.set_text_color(ColorRgba::new(
                        0.1,
                        1.0,
                        0.1,
                        if player_selected { 1.0 } else { 0.5 },
                    ));
                    text.text(
                        &mut gfx,
                        width / 2.0 + x + 50.0 + 180.0,
                        height / 2.0 + y + box_move + (line_height - font_size) / 2.0,
                        font_size - 3.0,
                        "⬤",
                        220.0,
                    );
                } else if mv.team() == dd_team {
                    text.set_text_color(ColorRgba::new(
                        1.0,
                        0.1,
                        0.1,
                        if player_selected { 1.0 } else { 0.5 },
                    ));
                    text.text(
                        &mut gfx,
                        width / 2.0 + x + 50.0 + 180.0,
                        height / 2.0 + y + box_move + (line_height - font_size) / 2.0,
                        font_size - 3.0,
                        "◯",
                        220.0,
                    );
                }
            }

            // flag
            if let (Some(gi), Some(gd)) = (ctx.gs.snap.game_info_obj, ctx.gs.snap.game_data_obj) {
                if gi.game_flags & GAMEFLAG_FLAGS != 0
                    && (gd.flag_carrier_red == info.client_id
                        || gd.flag_carrier_blue == info.client_id)
                {
                    if gd.flag_carrier_blue == info.client_id {
                        gfx.texture_set(ctx.gs.game_skin.sprite_flag_blue);
                    } else {
                        gfx.texture_set(ctx.gs.game_skin.sprite_flag_red);
                    }

                    gfx.quads_begin();
                    gfx.quads_set_subset(1.0, 0.0, 0.0, 1.0);

                    let size = line_height;
                    gfx.quads_draw_tl(&[QuadItem::new(
                        width / 2.0 + x - line_height / 5.0,
                        height / 2.0 + y - line_height / 3.0,
                        size / 2.0,
                        size,
                    )]);
                    gfx.quads_end();
                }
            }

            let client = &ctx.gs.clients[info.client_id as usize];
            let mut tee_info = client.render_info.clone();
            crate::gameclient::apply_identity_hide_tee(ctx, info.client_id, &mut tee_info);
            tee_info.size *= tee_size_mod;

            {
                let rt = ctx.media.render_tools.borrow();
                let rt = rt.as_ref().expect("render tools not initialized");
                rt.render_idle_tee_at_center(
                    &mut gfx,
                    &render_config,
                    &tee_info,
                    GVec2::new(
                        width / 2.0 + x + 20.0,
                        height / 2.0 + y + box_move + line_height / 2.0,
                    ),
                    EMOTE_NORMAL,
                    GVec2::new(1.0, 0.0),
                    tee_alpha,
                );
            }

            if client.friend {
                text.set_text_color(friend_color);
                text.text(
                    &mut gfx,
                    width / 2.0 + x - tee_info.size / 2.0,
                    height / 2.0 + y + box_move + (line_height - font_size) / 2.0,
                    font_size,
                    "♥",
                    220.0,
                );
                text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));
            }

            y += line_height;
        }
        text.set_text_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));

        if !cfg!(any(target_os = "android", target_os = "ios")) {
            let cursor = ctx
                .gs
                .image_textures
                .get(renet_protocol::data::IMAGE_CURSOR as usize)
                .copied()
                .unwrap_or_default();
            let p = screen_center + self.selector_mouse;
            let rt = ctx.media.render_tools.borrow();
            let rt = rt.as_ref().expect("render tools not initialized");
            rt.render_cursor(&mut gfx, cursor, GVec2::new(p.x, p.y), 48.0);
        }
        drop(text);
        drop(gfx);

        for d in deferred {
            match d {
                Deferred::SetMultiView(a) => ctx.comps.multi_view().set_activated(a),
                Deferred::Spectate(id) => spectate(ctx, id),
                Deferred::ToggleMultiView { selected } => {
                    ctx.comps.multi_view().toggle_view(selected);
                    let spectator_id = ctx.gs.snap.spec_info.spectator_id;

                    if spectator_id < 0 || !ctx.comps.multi_view().is_viewed(spectator_id) {
                        let new_client_id = ctx.comps.multi_view().find_first_viewed();
                        if new_client_id != SPEC_FREEVIEW {
                            ctx.comps.multi_view().clear_view(new_client_id);
                            ctx.comps.multi_view().view_player(new_client_id);
                            spectate(ctx, new_client_id);
                        }
                    }
                }
                Deferred::ResetMultiViewAndSpectate(id) => {
                    let mut mv = ctx.comps.multi_view.take().expect("multi_view is busy");
                    mv.reset(ctx);
                    ctx.comps.multi_view = Some(mv);
                    spectate(ctx, id);
                    self.multi_view_activate_delay = ctx.client.local_time() + 0.3;
                }
            }
        }
    }
}
