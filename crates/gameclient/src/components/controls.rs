//! `CControls` (`components/controls.{h,cpp}`): the local input state, the
//! console commands that change it (`+left`, `+fire`, ...) and `SnapInput`.

use renet_client::{CONN_DUMMY, CONN_MAIN, ClientState};
use renet_console::{CFGFLAG_CLIENT, Config};
use renet_game::vmath::*;
use renet_net::time::{time_freq, time_get};
use renet_protocol::game::*;
use renet_protocol::system::MSGFLAG_VITAL;

use crate::component::{Component, Ctx, CursorType};
use crate::component_any;
use crate::state::NUM_DUMMIES;

/// `CControls::EMouseInputType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseInputType {
    Absolute,
    Relative,
    Automated,
}

/// `CControls`.
#[derive(Clone, Debug)]
pub struct Controls {
    pub mouse_on_action: [bool; NUM_DUMMIES],
    pub mouse_pos: [Vec2; NUM_DUMMIES],
    pub mouse_pos_on_action: [Vec2; NUM_DUMMIES],
    pub target_pos: [Vec2; NUM_DUMMIES],

    pub mouse_input_type: [MouseInputType; NUM_DUMMIES],

    pub ammo_count: [i32; NUM_WEAPONS as usize],

    pub last_send_time: i64,
    pub input_data: [NetObjPlayerInput; NUM_DUMMIES],
    pub last_data: [NetObjPlayerInput; NUM_DUMMIES],
    pub input_direction_left: [i32; NUM_DUMMIES],
    pub input_direction_right: [i32; NUM_DUMMIES],
    pub show_hook_coll: [i32; NUM_DUMMIES],
}

impl Default for Controls {
    /// `CControls()`: `m_aLastData` zeroed, the rest as in the constructor
    /// (the input data itself is zero-initialized like the C++ member of
    /// the heap-allocated game client).
    fn default() -> Self {
        Controls {
            mouse_on_action: [false; NUM_DUMMIES],
            mouse_pos: [Vec2::default(); NUM_DUMMIES],
            mouse_pos_on_action: [Vec2::default(); NUM_DUMMIES],
            target_pos: [Vec2::default(); NUM_DUMMIES],
            mouse_input_type: [MouseInputType::Absolute; NUM_DUMMIES],
            ammo_count: [0; NUM_WEAPONS as usize],
            last_send_time: 0,
            input_data: [NetObjPlayerInput::default(); NUM_DUMMIES],
            last_data: [NetObjPlayerInput::default(); NUM_DUMMIES],
            input_direction_left: [0; NUM_DUMMIES],
            input_direction_right: [0; NUM_DUMMIES],
            show_hook_coll: [0; NUM_DUMMIES],
        }
    }
}

/// The variable an input command writes (`CInputState::m_apVariables`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputVar {
    DirectionLeft,
    DirectionRight,
    Jump,
    Hook,
    Fire,
    ShowHookColl,
    WantedWeapon,
    NextWeapon,
    PrevWeapon,
}

impl Controls {
    fn var(&mut self, var: InputVar, dummy: usize) -> &mut i32 {
        match var {
            InputVar::DirectionLeft => &mut self.input_direction_left[dummy],
            InputVar::DirectionRight => &mut self.input_direction_right[dummy],
            InputVar::Jump => &mut self.input_data[dummy].jump,
            InputVar::Hook => &mut self.input_data[dummy].hook,
            InputVar::Fire => &mut self.input_data[dummy].fire,
            InputVar::ShowHookColl => &mut self.show_hook_coll[dummy],
            InputVar::WantedWeapon => &mut self.input_data[dummy].wanted_weapon,
            InputVar::NextWeapon => &mut self.input_data[dummy].next_weapon,
            InputVar::PrevWeapon => &mut self.input_data[dummy].prev_weapon,
        }
    }

    /// `ResetInput(Dummy)`.
    pub fn reset_input(&mut self, dummy: usize) {
        self.last_data[dummy].direction = 0;
        // simulate releasing the fire button
        if (self.last_data[dummy].fire & 1) != 0 {
            self.last_data[dummy].fire = self.last_data[dummy].fire.wrapping_add(1);
        }
        self.last_data[dummy].fire &= INPUT_STATE_MASK;
        self.last_data[dummy].jump = 0;
        self.input_data[dummy] = self.last_data[dummy];

        self.input_direction_left[dummy] = 0;
        self.input_direction_right[dummy] = 0;
    }

    /// `OnPlayerDeath`.
    pub fn on_player_death(&mut self) {
        self.ammo_count = [0; NUM_WEAPONS as usize];
    }

    /// `ConKeyInputState`.
    #[allow(clippy::too_many_arguments)]
    pub fn key_input_state(
        &mut self,
        bug_ddrace_input_and_spec: bool,
        var: InputVar,
        dummy: usize,
        stroke: i32,
        is_mouse_action: bool,
        sub_tick_aiming: bool,
        handling_new_bind: bool,
    ) {
        if bug_ddrace_input_and_spec {
            return;
        }
        *self.var(var, dummy) = stroke;
        if stroke != 0 && is_mouse_action && sub_tick_aiming && handling_new_bind {
            self.mouse_on_action[dummy] = true;
        }
    }

    /// `ConKeyInputCounter`.
    #[allow(clippy::too_many_arguments)]
    pub fn key_input_counter(
        &mut self,
        blocked: bool,
        var: InputVar,
        dummy: usize,
        stroke: i32,
        is_mouse_action: bool,
        sub_tick_aiming: bool,
        handling_new_bind: bool,
    ) {
        if blocked {
            return;
        }
        let v = *self.var(var, dummy);
        let mut v = v;
        if (v & 1) != stroke {
            v = v.wrapping_add(1);
            if stroke != 0 && is_mouse_action && sub_tick_aiming && handling_new_bind {
                self.mouse_on_action[dummy] = true;
            }
        }
        v &= INPUT_STATE_MASK;
        *self.var(var, dummy) = v;
    }

    /// `GetMinMouseDistance`.
    pub fn get_min_mouse_distance(cfg: &Config) -> f32 {
        (if cfg.cl_dyncam != 0 {
            cfg.cl_dyncam_min_distance
        } else {
            cfg.cl_mouse_min_distance
        }) as f32
    }

    /// `GetMaxMouseDistance`.
    pub fn get_max_mouse_distance(cfg: &Config) -> f32 {
        let camera_max_distance = 200.0f32;
        let follow_factor = (if cfg.cl_dyncam != 0 {
            cfg.cl_dyncam_follow_factor
        } else {
            cfg.cl_mouse_followfactor
        }) as f32
            / 100.0;
        let dead_zone = (if cfg.cl_dyncam != 0 {
            cfg.cl_dyncam_deadzone
        } else {
            cfg.cl_mouse_deadzone
        }) as f32;
        let max_distance = (if cfg.cl_dyncam != 0 {
            cfg.cl_dyncam_max_distance
        } else {
            cfg.cl_mouse_max_distance
        }) as f32;
        let a = if follow_factor != 0.0 {
            camera_max_distance / follow_factor + dead_zone
        } else {
            max_distance
        };
        // std::min(a, b): b < a ? b : a
        if max_distance < a { max_distance } else { a }
    }

    /// `ClampMousePos`.
    pub fn clamp_mouse_pos(
        &mut self,
        cfg: &Config,
        dummy: usize,
        spec_free: bool,
        collision_size: (i32, i32),
    ) {
        if spec_free {
            self.mouse_pos[dummy].x = clamp_f32(
                self.mouse_pos[dummy].x,
                -201.0 * 32.0,
                (collision_size.0 as f32 + 201.0) * 32.0,
            );
            self.mouse_pos[dummy].y = clamp_f32(
                self.mouse_pos[dummy].y,
                -201.0 * 32.0,
                (collision_size.1 as f32 + 201.0) * 32.0,
            );
        } else {
            let mouse_min = Self::get_min_mouse_distance(cfg);
            let mouse_max = Self::get_max_mouse_distance(cfg);

            let mut mouse_distance = length(self.mouse_pos[dummy]);
            if mouse_distance < 0.001 {
                self.mouse_pos[dummy].x = 0.001;
                self.mouse_pos[dummy].y = 0.0;
                mouse_distance = 0.001;
            }
            if mouse_distance < mouse_min {
                self.mouse_pos[dummy] =
                    normalize_pre_length(self.mouse_pos[dummy], mouse_distance) * mouse_min;
            }
            mouse_distance = length(self.mouse_pos[dummy]);
            if mouse_distance > mouse_max {
                self.mouse_pos[dummy] =
                    normalize_pre_length(self.mouse_pos[dummy], mouse_distance) * mouse_max;
            }
        }
    }

    /// `ClampMousePos` with the game client's state.
    pub fn clamp_mouse_pos_ctx(&mut self, ctx: &Ctx<'_>) {
        let spec = ctx.gs.snap.spec_info;
        let size = (ctx.gs.collision.width(), ctx.gs.collision.height());
        let dummy = ctx.dummy();
        self.clamp_mouse_pos(
            ctx.config(),
            dummy,
            spec.active && spec.spectator_id < 0,
            size,
        );
    }

    /// `CursorWorldPos`.
    fn cursor_world_pos(&self, ctx: &mut Ctx<'_>) -> Vec2 {
        let camera = ctx.comps.camera();
        let center = camera.center;
        let zoom = camera.zoom;
        let target_pos = self.target_pos[ctx.dummy()];
        center + (target_pos - center) * zoom
    }

    /// `SendPracticeTeleportToCursor`.
    fn send_practice_teleport_to_cursor(&self, ctx: &mut Ctx<'_>, conn: usize) {
        let cursor_pos = self.cursor_world_pos(ctx);
        let msg = NetMsgClPracticeTeleport {
            x: round_to_int(cursor_pos.x),
            y: round_to_int(cursor_pos.y),
        };
        ctx.client.send_pack_msg(conn, &msg, MSGFLAG_VITAL, false);
    }

    /// `SnapInput(pData)`: returns the input size in bytes (0 = don't send).
    pub fn snap_input(&mut self, ctx: &mut Ctx<'_>, data: &mut [i32]) -> i32 {
        let d = ctx.dummy();
        let chat_active = ctx.comps.chat().is_active();
        let menus_active = ctx.comps.menus().is_active();
        let scoreboard_active = crate::components::scoreboard::is_active(ctx);
        let cam_spec = ctx.comps.camera().cam_type() == super::camera::CAMTYPE_SPEC;
        let cap_any_flag = ctx.client.server_cap_any_player_flag();
        let now = time_get();
        let local_time = ctx.client.local_time();
        let snap = &ctx.gs.snap;
        let local_char_ninja_moving = snap
            .local_character()
            .is_some_and(|c| c.weapon == WEAPON_NINJA);
        let spec_info = snap.spec_info;
        let bug_ddrace_input = ctx.gs.game_info.bug_ddrace_input;
        let cfg = ctx.client.config().clone();
        let dummy_input = &mut ctx.gs.dummy_input;
        self.snap_input_with(
            &cfg,
            d,
            SnapInputEnv {
                chat_active,
                menus_active,
                scoreboard_active,
                cam_spec,
                cap_any_flag,
                now,
                local_time,
                local_char_ninja: local_char_ninja_moving,
                spec_active: spec_info.active,
                spec_id: spec_info.spectator_id,
                bug_ddrace_input,
            },
            dummy_input,
            data,
        )
    }

    /// `SnapInput` over explicit inputs (see [`SnapInputEnv`]).
    pub fn snap_input_with(
        &mut self,
        cfg: &Config,
        d: usize,
        env: SnapInputEnv,
        dummy_input: &mut NetObjPlayerInput,
        data: &mut [i32],
    ) -> i32 {
        let nd = 1 - d;
        // update player state
        if env.chat_active {
            self.input_data[d].player_flags = PLAYERFLAG_CHATTING;
        } else if env.menus_active {
            self.input_data[d].player_flags = PLAYERFLAG_IN_MENU;
        } else {
            self.input_data[d].player_flags = PLAYERFLAG_PLAYING;
        }

        if env.scoreboard_active {
            self.input_data[d].player_flags |= PLAYERFLAG_SCOREBOARD;
        }

        if env.cap_any_flag && self.show_hook_coll[d] != 0 {
            self.input_data[d].player_flags |= PLAYERFLAG_AIM;
        }

        if env.cap_any_flag && env.cam_spec {
            self.input_data[d].player_flags |= PLAYERFLAG_SPEC_CAM;
        }

        match self.mouse_input_type[d] {
            MouseInputType::Automated => {
                self.input_data[d].player_flags |= PLAYERFLAG_INPUT_ABSOLUTE;
            }
            MouseInputType::Absolute => {
                self.input_data[d].player_flags |=
                    PLAYERFLAG_INPUT_ABSOLUTE | PLAYERFLAG_INPUT_MANUAL;
            }
            MouseInputType::Relative => {
                self.input_data[d].player_flags |= PLAYERFLAG_INPUT_MANUAL;
            }
        }

        let mut send = self.last_data[d].player_flags != self.input_data[d].player_flags;

        self.last_data[d].player_flags = self.input_data[d].player_flags;

        // we freeze the input if chat or menu is activated
        if self.input_data[d].player_flags & PLAYERFLAG_PLAYING == 0 {
            if !env.bug_ddrace_input {
                self.reset_input(d);
            }

            copy_input(data, &self.input_data[d]);

            // set the target anyway though so that we can keep seeing our
            // surroundings, even if chat or menu are activated
            self.input_data[d].target_x = self.mouse_pos[d].x as i32;
            self.input_data[d].target_y = self.mouse_pos[d].y as i32;

            // send once a second just to be sure
            send = send || env.now > self.last_send_time + time_freq();
        } else {
            self.input_data[d].target_x = self.mouse_pos[d].x as i32;
            self.input_data[d].target_y = self.mouse_pos[d].y as i32;

            if cfg.cl_sub_tick_aiming != 0 && self.mouse_pos_on_action[d] != Vec2::new(0.0, 0.0) {
                self.input_data[d].target_x = self.mouse_pos_on_action[d].x as i32;
                self.input_data[d].target_y = self.mouse_pos_on_action[d].y as i32;
                self.mouse_pos_on_action[d] = Vec2::new(0.0, 0.0);
            }

            if self.input_data[d].target_x == 0 && self.input_data[d].target_y == 0 {
                self.input_data[d].target_x = 1;
                self.mouse_pos[d].x = 1.0;
            }

            // set direction
            self.input_data[d].direction = 0;
            if self.input_direction_left[d] != 0 && self.input_direction_right[d] == 0 {
                self.input_data[d].direction = -1;
            }
            if self.input_direction_left[d] == 0 && self.input_direction_right[d] != 0 {
                self.input_data[d].direction = 1;
            }

            // dummy copy moves
            if cfg.cl_dummy_copy_moves != 0 {
                // Don't copy any input to dummy when spectating others
                if !env.spec_active || env.spec_id < 0 {
                    let cur = self.input_data[d];
                    let last = self.last_data[d];
                    dummy_input.direction = cur.direction;
                    dummy_input.hook = cur.hook;
                    dummy_input.jump = cur.jump;
                    dummy_input.player_flags = cur.player_flags;
                    dummy_input.target_x = cur.target_x;
                    dummy_input.target_y = cur.target_y;
                    dummy_input.wanted_weapon = cur.wanted_weapon;

                    if cfg.cl_dummy_control == 0 {
                        dummy_input.fire = dummy_input
                            .fire
                            .wrapping_add(cur.fire.wrapping_sub(last.fire));
                    }

                    dummy_input.next_weapon = dummy_input
                        .next_weapon
                        .wrapping_add(cur.next_weapon.wrapping_sub(last.next_weapon));
                    dummy_input.prev_weapon = dummy_input
                        .prev_weapon
                        .wrapping_add(cur.prev_weapon.wrapping_sub(last.prev_weapon));
                }

                self.input_data[nd] = *dummy_input;
            }

            if cfg.cl_dummy_control != 0 {
                dummy_input.jump = cfg.cl_dummy_jump;

                if cfg.cl_dummy_fire != 0 {
                    dummy_input.fire = cfg.cl_dummy_fire;
                } else if (dummy_input.fire & 1) != 0 {
                    dummy_input.fire = dummy_input.fire.wrapping_add(1);
                }

                dummy_input.hook = cfg.cl_dummy_hook;
                self.input_data[nd] = *dummy_input;
            }

            // stress testing
            if cfg.dbg_stress != 0 {
                let t = env.local_time;
                self.input_data[d] = NetObjPlayerInput::default();

                self.input_data[d].direction = (t as i32 / 2) & 1;
                self.input_data[d].jump = t as i32;
                self.input_data[d].fire = (t * 10.0) as i32;
                self.input_data[d].hook = ((t * 2.0) as i32) & 1;
                self.input_data[d].wanted_weapon = (t as i32) % NUM_WEAPONS;
                self.input_data[d].target_x = ((t * 3.0).sin() * 100.0) as i32;
                self.input_data[d].target_y = ((t * 3.0).cos() * 100.0) as i32;
            }

            // check if we need to send input
            let cur = self.input_data[d];
            let last = self.last_data[d];
            send = send || cur.direction != last.direction;
            send = send || cur.jump != last.jump;
            send = send || cur.fire != last.fire;
            send = send || cur.hook != last.hook;
            send = send || cur.wanted_weapon != last.wanted_weapon;
            send = send || cur.next_weapon != last.next_weapon;
            send = send || cur.prev_weapon != last.prev_weapon;
            send = send || env.now > self.last_send_time + time_freq() / 25; // send at least 25 Hz
            send = send
                || (env.local_char_ninja && (cur.direction != 0 || cur.jump != 0 || cur.hook != 0));
        }

        // copy and return size
        self.last_data[d] = self.input_data[d];

        if !send {
            return 0;
        }

        self.last_send_time = env.now;
        copy_input(data, &self.input_data[d]);
        std::mem::size_of::<NetObjPlayerInput>() as i32
    }
}

/// What `SnapInput` reads from the rest of the game client.
#[derive(Clone, Copy, Debug, Default)]
pub struct SnapInputEnv {
    pub chat_active: bool,
    pub menus_active: bool,
    pub scoreboard_active: bool,
    pub cam_spec: bool,
    pub cap_any_flag: bool,
    /// `time_get()`.
    pub now: i64,
    /// `Client()->LocalTime()`.
    pub local_time: f32,
    /// `m_pLocalCharacter && m_pLocalCharacter->m_Weapon == WEAPON_NINJA`.
    pub local_char_ninja: bool,
    pub spec_active: bool,
    pub spec_id: i32,
    pub bug_ddrace_input: bool,
}

fn copy_input(data: &mut [i32], input: &NetObjPlayerInput) {
    let ints = crate::state::obj_ints(input);
    data[..ints.len()].copy_from_slice(ints);
}

impl Component for Controls {
    component_any!();

    fn on_reset(&mut self, _ctx: &mut Ctx<'_>) {
        self.reset_input(0);
        self.reset_input(1);

        self.ammo_count = [0; NUM_WEAPONS as usize];

        self.last_send_time = 0;
    }

    fn on_console_init(&mut self, ctx: &mut Ctx<'_>) {
        // game commands
        let states: [(&str, InputVar, bool, &str); 6] = [
            ("+left", InputVar::DirectionLeft, false, "Move left"),
            ("+right", InputVar::DirectionRight, false, "Move right"),
            ("+jump", InputVar::Jump, false, "Jump"),
            ("+hook", InputVar::Hook, true, "Hook"),
            ("+fire", InputVar::Fire, true, "Fire"),
            (
                "+showhookcoll",
                InputVar::ShowHookColl,
                false,
                "Show Hook Collision",
            ),
        ];
        for (name, var, mouse_action, help) in states {
            let handling = ctx.comps.binds().shared.clone();
            let counter = var == InputVar::Fire;
            ctx.register(name, "", CFGFLAG_CLIENT, help, move |c, r| {
                let dummy = (c.config.cl_dummy != 0) as usize;
                let stroke = r.get_integer(0);
                let sub_tick = c.config.cl_sub_tick_aiming != 0;
                let handling_new_bind = handling.borrow().handling_new_bind;
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    let bug = ctx.gs.game_info.bug_ddrace_input && ctx.gs.snap.spec_info.active;
                    if counter {
                        let blocked = bug || ctx.comps.spectator().is_active();
                        ctx.comps.controls().key_input_counter(
                            blocked,
                            var,
                            dummy,
                            stroke,
                            mouse_action,
                            sub_tick,
                            handling_new_bind,
                        );
                    } else {
                        ctx.comps.controls().key_input_state(
                            bug,
                            var,
                            dummy,
                            stroke,
                            mouse_action,
                            sub_tick,
                            handling_new_bind,
                        );
                    }
                }))
            });
        }

        for (i, (name, help)) in [
            ("+weapon1", "Switch to hammer"),
            ("+weapon2", "Switch to gun"),
            ("+weapon3", "Switch to shotgun"),
            ("+weapon4", "Switch to grenade"),
            ("+weapon5", "Switch to laser"),
        ]
        .into_iter()
        .enumerate()
        {
            let value = i as i32 + 1;
            ctx.register(name, "", CFGFLAG_CLIENT, help, move |c, r| {
                let dummy = (c.config.cl_dummy != 0) as usize;
                if r.get_integer(0) == 0 {
                    return None;
                }
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    ctx.comps.controls().input_data[dummy].wanted_weapon = value;
                }))
            });
        }

        for (name, var, help) in [
            ("+nextweapon", InputVar::NextWeapon, "Switch to next weapon"),
            (
                "+prevweapon",
                InputVar::PrevWeapon,
                "Switch to previous weapon",
            ),
        ] {
            let handling = ctx.comps.binds().shared.clone();
            ctx.register(name, "", CFGFLAG_CLIENT, help, move |c, r| {
                let dummy = (c.config.cl_dummy != 0) as usize;
                let stroke = r.get_integer(0);
                let sub_tick = c.config.cl_sub_tick_aiming != 0;
                let handling_new_bind = handling.borrow().handling_new_bind;
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    let blocked = (ctx.gs.game_info.bug_ddrace_input
                        && ctx.gs.snap.spec_info.active)
                        || ctx.comps.spectator().is_active();
                    let controls = ctx.comps.controls();
                    // ConKeyInputNextPrevWeapon: m_IsMouseAction of a
                    // CInputSet reads its m_Value (0) through the
                    // CInputState layout, so it is false.
                    controls.key_input_counter(
                        blocked,
                        var,
                        dummy,
                        stroke,
                        false,
                        sub_tick,
                        handling_new_bind,
                    );
                    controls.input_data[dummy].wanted_weapon = 0;
                }))
            });
        }

        ctx.register(
            "tp_to_cursor",
            "",
            CFGFLAG_CLIENT,
            "Practice: teleport yourself to your cursor",
            |c, _| {
                let dummy = c.config.cl_dummy != 0;
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    if ctx.client.state() != ClientState::Online {
                        return;
                    }
                    let controls = ctx.comps.controls.take().expect("controls busy");
                    controls.send_practice_teleport_to_cursor(
                        ctx,
                        if dummy { CONN_DUMMY } else { CONN_MAIN },
                    );
                    ctx.comps.controls = Some(controls);
                }))
            },
        );
        ctx.register(
            "tp_dummy_to_cursor",
            "",
            CFGFLAG_CLIENT,
            "Practice: teleport the other tee to your cursor",
            |c, _| {
                let dummy = c.config.cl_dummy != 0;
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    if ctx.client.state() != ClientState::Online {
                        return;
                    }
                    if !ctx.client.dummy_connected() {
                        crate::gameclient::echo(
                            ctx,
                            &crate::localization::localize("Dummy is not connected"),
                        );
                        return;
                    }
                    // Send on the inactive connection; the server only
                    // teleports the sender.
                    let controls = ctx.comps.controls.take().expect("controls busy");
                    controls.send_practice_teleport_to_cursor(
                        ctx,
                        if dummy { CONN_MAIN } else { CONN_DUMMY },
                    );
                    ctx.comps.controls = Some(controls);
                }))
            },
        );
    }

    fn on_message(&mut self, ctx: &mut Ctx<'_>, msg: &NetMsg) {
        if let NetMsg::SvWeaponPickup(m) = msg {
            let d = ctx.dummy();
            if ctx.config().cl_autoswitch_weapons != 0 {
                self.input_data[d].wanted_weapon = m.weapon.wrapping_add(1);
            }
            // We don't really know ammo count, until we'll switch to that
            // weapon, but any non-zero count will suffice here
            self.ammo_count[0.max(m.weapon % NUM_WEAPONS) as usize] = 10;
        }
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let state = ctx.client.state();
        if state != ClientState::Online && state != ClientState::DemoPlayback {
            return;
        }
        let d = ctx.dummy();

        if ctx.config().cl_autoswitch_weapons_out_of_ammo != 0
            && !ctx.gs.game_info.unlimited_ammo
            && let Some(local) = ctx.gs.snap.local_character().copied()
        {
            // Keep track of ammo count, we know weapon ammo only when we
            // switch to that weapon
            self.ammo_count[0.max(local.weapon % NUM_WEAPONS) as usize] = local.ammo_count;
            // Autoswitch weapon if we're out of ammo
            if self.input_data[d].fire % 2 != 0
                && local.ammo_count == 0
                && local.weapon != WEAPON_HAMMER
                && local.weapon != WEAPON_NINJA
            {
                let mut weapon = WEAPON_LASER;
                while weapon > WEAPON_GUN {
                    if weapon != local.weapon && self.ammo_count[weapon as usize] > 0 {
                        break;
                    }
                    weapon -= 1;
                }
                if weapon != local.weapon {
                    self.input_data[d].wanted_weapon = weapon + 1;
                }
            }
        }

        // update target pos
        let spec = ctx.gs.snap.spec_info;
        if ctx.gs.snap.game_info_obj.is_some() && !spec.active {
            // make sure to compensate for smooth dyncam to ensure the cursor
            // stays still in world space if zoomed
            let camera = ctx.comps.camera();
            let dyncam_offset_delta =
                camera.dyncam_target_camera_offset - camera.dyncam_current_camera_offset[d];
            let zoom = camera.zoom;
            self.target_pos[d] = ctx.gs.local_character_pos + self.mouse_pos[d]
                - dyncam_offset_delta
                + dyncam_offset_delta / zoom;
        } else if spec.active && spec.use_position {
            self.target_pos[d] = spec.position + self.mouse_pos[d];
        } else {
            self.target_pos[d] = self.mouse_pos[d];
        }
    }

    fn on_cursor_move(&mut self, ctx: &mut Ctx<'_>, x: f32, y: f32, ty: CursorType) -> bool {
        if crate::gameclient::is_world_paused(ctx.gs) {
            return false;
        }
        let d = ctx.dummy();
        let cfg = ctx.client.config();

        if ty == CursorType::Joystick
            && cfg.inp_controller_absolute != 0
            && ctx.gs.snap.game_info_obj.is_some()
            && !ctx.gs.snap.spec_info.active
        {
            let max = Self::get_max_mouse_distance(cfg);
            if let Some((x, y)) = ctx.client.input.active_joystick_absolute() {
                self.mouse_pos[d] = Vec2::new(x, y) * max;
                self.mouse_input_type[d] = MouseInputType::Absolute;
            }
            return true;
        }

        let mut factor = if cfg.cl_dyncam != 0 && cfg.cl_dyncam_mousesens != 0 {
            cfg.cl_dyncam_mousesens as f32 / 100.0
        } else {
            match ty {
                CursorType::Mouse => cfg.inp_mousesens as f32 / 100.0,
                CursorType::Joystick => cfg.inp_controller_sens as f32 / 100.0,
                CursorType::None => panic!("CControls::OnCursorMove CursorType {}", 0),
            }
        };

        if ctx.gs.snap.spec_info.active && ctx.gs.snap.spec_info.spectator_id < 0 {
            factor *= ctx.comps.camera().zoom;
        }

        self.mouse_pos[d] += Vec2::new(x, y) * factor;
        self.mouse_input_type[d] = MouseInputType::Relative;
        self.clamp_mouse_pos_ctx(ctx);
        true
    }
}
