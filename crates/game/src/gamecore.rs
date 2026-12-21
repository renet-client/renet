//! `CCharacterCore`, `CWorldCore` and the free helpers of `game/gamecore.{h,cpp}`.
//!
//! The original links cores through raw pointers: every core points at its
//! `CWorldCore`, which holds pointers to the cores of all characters
//! (`m_apCharacters`), and a core ticks by reading and writing the cores it
//! finds there. In Rust the world's character slots are reached through the
//! [`CoreSlots`] trait and the ticking core is either one of those slots
//! ([`CoreWorld::tick_slot`] etc.) or a core outside the slots (the methods on
//! [`CharacterCore`]). Every float expression keeps the C++ types and order.

use std::collections::BTreeSet;

use renet_map::collision::{Collision, clamp_vel};
use renet_map::mapitems::{TILE_NOHOOK, TILE_TELEINHOOK};
use renet_protocol::game::*;
use renet_protocol::system::{MAX_CLIENTS, SERVER_TICK_SPEED};

use crate::prng::Prng;
use crate::teams::{NUM_DDRACE_TEAMS, TeamsCore};
use crate::tuning::TuningParams;
use crate::vmath::*;

pub const HOOK_RETRACTED: i32 = -1;
pub const HOOK_IDLE: i32 = 0;
pub const HOOK_RETRACT_START: i32 = 1;
pub const HOOK_RETRACT_END: i32 = 3;
pub const HOOK_FLYING: i32 = 4;
pub const HOOK_GRABBED: i32 = 5;

pub const COREEVENT_GROUND_JUMP: i32 = 0x01;
pub const COREEVENT_AIR_JUMP: i32 = 0x02;
pub const COREEVENT_HOOK_LAUNCH: i32 = 0x04;
pub const COREEVENT_HOOK_ATTACH_PLAYER: i32 = 0x08;
pub const COREEVENT_HOOK_ATTACH_GROUND: i32 = 0x10;
pub const COREEVENT_HOOK_HIT_NOHOOK: i32 = 0x20;
pub const COREEVENT_HOOK_RETRACT: i32 = 0x40;

/// Show others value before it is set.
pub const SHOW_OTHERS_NOT_SET: i32 = -1;
/// Show no other players in solo or other teams.
pub const SHOW_OTHERS_OFF: i32 = 0;
/// Show all other players in solo and other teams.
pub const SHOW_OTHERS_ON: i32 = 1;
/// Show players that are in solo and are in the same team.
pub const SHOW_OTHERS_ONLY_TEAM: i32 = 2;

const NUM_TEAMS: usize = NUM_DDRACE_TEAMS as usize;
const MAX: usize = MAX_CLIENTS as usize;

/// `CalcPos`: position of a projectile after `time` seconds.
pub fn calc_pos(pos: Vec2, velocity: Vec2, curvature: f32, speed: f32, time: f32) -> Vec2 {
    let time = time * speed;
    Vec2::new(
        pos.x + velocity.x * time,
        pos.y + velocity.y * time + curvature / 10000.0 * (time * time),
    )
}

/// `SaturatedAdd<float>`.
pub fn saturated_add(min: f32, max: f32, mut current: f32, modifier: f32) -> f32 {
    if modifier < 0.0 {
        if current < min {
            return current;
        }
        current += modifier;
        if current < min {
            current = min;
        }
        current
    } else {
        if current > max {
            return current;
        }
        current += modifier;
        if current > max {
            current = max;
        }
        current
    }
}

/// `VelocityRamp`.
pub fn velocity_ramp(value: f32, start: f32, range: f32, curvature: f32) -> f32 {
    if value < start {
        return 1.0;
    }
    1.0 / curvature.powf((value - start) / range)
}

/// `CInputCount`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputCount {
    pub presses: i32,
    pub releases: i32,
}

/// `CountInput`: presses and releases between two input states.
pub fn count_input(prev: i32, cur: i32) -> InputCount {
    let mut c = InputCount::default();
    let prev = prev & INPUT_STATE_MASK;
    let cur = cur & INPUT_STATE_MASK;
    let mut i = prev;
    while i != cur {
        i = (i + 1) & INPUT_STATE_MASK;
        if i & 1 != 0 {
            c.presses += 1;
        } else {
            c.releases += 1;
        }
    }
    c
}

/// `SSwitchers`: the state of one switch number for every team.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Switchers {
    pub status: [bool; NUM_TEAMS],
    pub initial: bool,
    pub end_tick: [i32; NUM_TEAMS],
    pub type_: [i32; NUM_TEAMS],
    pub last_update_tick: [i32; NUM_TEAMS],
}

impl Switchers {
    fn initial() -> Switchers {
        Switchers {
            status: [true; NUM_TEAMS],
            initial: true,
            end_tick: [0; NUM_TEAMS],
            type_: [0; NUM_TEAMS],
            last_update_tick: [0; NUM_TEAMS],
        }
    }
}

/// The part of `CWorldCore` that is not the character pointer array.
#[derive(Clone, Debug, Default)]
pub struct WorldCore {
    /// `m_pPrng` (the client never sets one).
    pub prng: Option<Prng>,
    /// `m_vSwitchers`.
    pub switchers: Vec<Switchers>,
}

impl WorldCore {
    /// `RandomOr0`.
    pub fn random_or_0(&mut self, below_this: i32) -> i32 {
        match &mut self.prng {
            Some(prng) if below_this > 1 => (prng.random_bits() % below_this as u32) as i32,
            _ => 0,
        }
    }

    /// `InitSwitchers`.
    pub fn init_switchers(&mut self, highest_switch_number: i32) {
        if highest_switch_number > 0 {
            self.switchers = vec![Switchers::initial(); highest_switch_number as usize + 1];
        } else {
            self.switchers.clear();
        }
    }
}

/// `CWorldCore::m_apCharacters`: the cores a core interacts with.
pub trait CoreSlots {
    /// `m_apCharacters[i]` (`None` for a null slot).
    fn core(&self, i: usize) -> Option<&CharacterCore>;
    /// `m_apCharacters[i]`, mutable.
    fn core_mut(&mut self, i: usize) -> Option<&mut CharacterCore>;
}

/// A `CWorldCore` whose character slots own their cores, for cores ticked
/// outside the prediction world (the client's temporary worlds).
#[derive(Clone, Debug)]
pub struct CoreWorld {
    pub core: WorldCore,
    /// `m_apCharacters`.
    pub characters: Vec<Option<CharacterCore>>,
}

impl Default for CoreWorld {
    fn default() -> Self {
        CoreWorld {
            core: WorldCore::default(),
            characters: vec![None; MAX],
        }
    }
}

impl CoreSlots for Vec<Option<CharacterCore>> {
    fn core(&self, i: usize) -> Option<&CharacterCore> {
        self.as_slice().get(i)?.as_ref()
    }
    fn core_mut(&mut self, i: usize) -> Option<&mut CharacterCore> {
        self.as_mut_slice().get_mut(i)?.as_mut()
    }
}

/// `CCharacterCore::CWeaponStat`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WeaponStat {
    pub ammo_regen_start: i32,
    pub ammo: i32,
    pub ammocost: i32,
    pub got: bool,
}

/// `CCharacterCore::m_Ninja`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NinjaState {
    pub activation_dir: Vec2,
    pub activation_tick: i32,
    pub current_move_time: i32,
    pub old_vel_amount: i32,
}

/// `CCharacterCore`. The defaults are the zero-filled heap object of the
/// original (`MACRO_ALLOC_HEAP`) with `m_Tuning` default-constructed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CharacterCore {
    pub pos: Vec2,
    pub vel: Vec2,
    pub hook_pos: Vec2,
    pub hook_dir: Vec2,
    pub hook_tele_base: Vec2,
    pub hook_tick: i32,
    pub hook_state: i32,
    pub attached_players: BTreeSet<i32>,
    pub active_weapon: i32,
    pub weapons: [WeaponStat; NUM_WEAPONS as usize],
    pub ninja: NinjaState,
    pub new_hook: bool,
    pub jumped: i32,
    /// Counts the jumps performed in the air.
    pub jumped_total: i32,
    pub jumps: i32,
    pub direction: i32,
    pub angle: i32,
    pub input: NetObjPlayerInput,
    pub triggered_events: i32,
    // DDRace
    pub id: i32,
    pub reset: bool,
    pub colliding: i32,
    pub left_wall: bool,
    // DDNet Character
    pub solo: bool,
    pub jetpack: bool,
    pub collision_disabled: bool,
    pub endless_hook: bool,
    pub endless_jump: bool,
    pub hammer_hit_disabled: bool,
    pub grenade_hit_disabled: bool,
    pub laser_hit_disabled: bool,
    pub shotgun_hit_disabled: bool,
    pub hook_hit_disabled: bool,
    pub super_: bool,
    pub invincible: bool,
    pub has_telegun_gun: bool,
    pub has_telegun_grenade: bool,
    pub has_telegun_laser: bool,
    pub freeze_start: i32,
    pub freeze_end: i32,
    pub is_in_freeze: bool,
    pub deep_frozen: bool,
    pub live_frozen: bool,
    pub tuning: TuningParams,
    /// `m_MoveRestrictions` (private in the original).
    pub move_restrictions: i32,
    hooked_player: i32,
}

/// `PhysicalSize()`.
pub const PHYSICAL_SIZE: f32 = 28.0;

/// What a core needs besides itself: the original's `m_pCollision`,
/// `m_pTeams`, and the world (`m_pWorld`, `None` for a null world).
pub struct CoreEnv<'a> {
    pub collision: &'a Collision,
    /// `m_pTeams` (only dereferenced when the core's `m_Id != -1`).
    pub teams: Option<&'a TeamsCore>,
    /// `m_pWorld`: its switchers/PRNG and its character slots.
    pub world: Option<(&'a mut WorldCore, &'a mut dyn CoreSlots)>,
    /// `m_AntiPingInterfereCallback` (`(ClientId, DisallowReset)`).
    pub anti_ping: Option<&'a mut dyn FnMut(i32, bool)>,
}

enum Me<'a> {
    Slot(usize),
    Ext(&'a mut CharacterCore),
}

struct Ctx<'a, 'b> {
    env: &'b mut CoreEnv<'a>,
    me: Me<'b>,
}

impl Ctx<'_, '_> {
    fn me(&mut self) -> &mut CharacterCore {
        match &mut self.me {
            Me::Ext(c) => c,
            Me::Slot(i) => self
                .env
                .world
                .as_mut()
                .and_then(|(_, s)| s.core_mut(*i))
                .expect("ticked core is not in its world"),
        }
    }
    fn me_ref(&self) -> &CharacterCore {
        match &self.me {
            Me::Ext(c) => c,
            Me::Slot(i) => self
                .env
                .world
                .as_ref()
                .and_then(|(_, s)| s.core(*i))
                .expect("ticked core is not in its world"),
        }
    }
    fn is_me(&self, i: usize) -> bool {
        matches!(self.me, Me::Slot(s) if s == i)
    }
    fn has_world(&self) -> bool {
        self.env.world.is_some()
    }
    fn slot(&self, i: i32) -> Option<&CharacterCore> {
        if !(0..MAX_CLIENTS).contains(&i) {
            return None;
        }
        self.env.world.as_ref()?.1.core(i as usize)
    }
    fn slot_mut(&mut self, i: i32) -> Option<&mut CharacterCore> {
        if !(0..MAX_CLIENTS).contains(&i) {
            return None;
        }
        self.env.world.as_mut()?.1.core_mut(i as usize)
    }
    fn teams(&self) -> &TeamsCore {
        self.env.teams.expect("core has no teams")
    }
    fn anti_ping(&mut self, i: i32, disallow_reset: bool) {
        if let Some(f) = self.env.anti_ping.as_mut() {
            f(i, disallow_reset);
        }
    }

    /// `SetHookedPlayer`.
    fn set_hooked_player(&mut self, hooked_player: i32) {
        let (old, id) = {
            let me = self.me_ref();
            (me.hooked_player, me.id)
        };
        if hooked_player != old {
            if old != -1
                && id != -1
                && self.has_world()
                && let Some(c) = self.slot_mut(old)
            {
                c.attached_players.remove(&id);
            }
            if hooked_player != -1
                && id != -1
                && self.has_world()
                && let Some(c) = self.slot_mut(hooked_player)
            {
                c.attached_players.insert(id);
            }
            self.me().hooked_player = hooked_player;
        }
    }

    /// `IsSwitchActiveCb` evaluated for the move restrictions.
    fn move_restrictions(&self, use_switches: bool, pos: Vec2) -> i32 {
        let id = self.me_ref().id;
        let switchers = self.env.world.as_ref().map(|(w, _)| &w.switchers[..]);
        let teams = self.env.teams;
        let cb = |number: u8| -> bool {
            if let Some(sw) = switchers
                && !sw.is_empty()
                && id != -1
            {
                let teams = teams.expect("core has no teams");
                let team = teams.team(id);
                if team != teams.team_super() {
                    return sw[number as usize].status[team as usize];
                }
            }
            false
        };
        self.env.collision.get_move_restrictions(
            if use_switches { Some(&cb) } else { None },
            pos,
            18.0,
            -1,
        )
    }

    fn tick(&mut self, use_input: bool, do_deferred_tick: bool) {
        let pos = self.me_ref().pos;
        let mr = self.move_restrictions(use_input, pos);
        let collision = self.env.collision;
        let me = self.me();
        me.move_restrictions = mr;
        me.triggered_events = 0;

        // get ground state
        let grounded = collision.is_on_ground(me.pos, PHYSICAL_SIZE);
        let target_direction = normalize(Vec2::new(
            me.input.target_x as f32,
            me.input.target_y as f32,
        ));

        me.vel.y += me.tuning.gravity.get();

        let t = me.tuning;
        let max_speed = if grounded {
            t.ground_control_speed.get()
        } else {
            t.air_control_speed.get()
        };
        let accel = if grounded {
            t.ground_control_accel.get()
        } else {
            t.air_control_accel.get()
        };
        let friction = if grounded {
            t.ground_friction.get()
        } else {
            t.air_friction.get()
        };

        // handle input
        if use_input {
            me.direction = me.input.direction;

            // setup angle (std::atan2 of two ints is computed in double)
            let tmp_angle = (me.input.target_y as f64).atan2(me.input.target_x as f64) as f32;
            if tmp_angle < -(PI / 2.0) {
                me.angle = ((tmp_angle + (2.0 * PI)) * 256.0) as i32;
            } else {
                me.angle = (tmp_angle * 256.0) as i32;
            }

            // handle jump
            if me.input.jump != 0 {
                if me.jumped & 1 == 0 {
                    if grounded && (me.jumped & 2 == 0 || me.jumps != 0) {
                        me.triggered_events |= COREEVENT_GROUND_JUMP;
                        me.vel.y = -t.ground_jump_impulse.get();
                        if me.jumps > 1 {
                            me.jumped |= 1;
                        } else {
                            me.jumped |= 3;
                        }
                        me.jumped_total = 0;
                    } else if me.jumped & 2 == 0 {
                        me.triggered_events |= COREEVENT_AIR_JUMP;
                        me.vel.y = -t.air_jump_impulse.get();
                        me.jumped |= 3;
                        me.jumped_total = me.jumped_total.wrapping_add(1);
                    }
                }
            } else {
                me.jumped &= !1;
            }

            // handle hook
            if me.input.hook != 0 {
                if me.hook_state == HOOK_IDLE {
                    me.hook_state = HOOK_FLYING;
                    me.hook_pos = me.pos + target_direction * PHYSICAL_SIZE * 1.5;
                    me.hook_dir = target_direction;
                    self.set_hooked_player(-1);
                    let me = self.me();
                    me.hook_tick =
                        (SERVER_TICK_SPEED as f32 * (1.25 - t.hook_duration.get())) as i32;
                    me.triggered_events |= COREEVENT_HOOK_LAUNCH;
                }
            } else {
                self.set_hooked_player(-1);
                let me = self.me();
                me.hook_state = HOOK_IDLE;
                me.hook_pos = me.pos;
            }
        }

        let me = self.me();
        // handle jumping
        if grounded {
            me.jumped &= !2;
            me.jumped_total = 0;
        }

        // add the speed modification according to players wanted direction
        if me.direction < 0 {
            me.vel.x = saturated_add(-max_speed, max_speed, me.vel.x, -accel);
        }
        if me.direction > 0 {
            me.vel.x = saturated_add(-max_speed, max_speed, me.vel.x, accel);
        }
        if me.direction == 0 {
            me.vel.x *= friction;
        }

        // do hook
        if me.hook_state == HOOK_IDLE {
            self.set_hooked_player(-1);
            let me = self.me();
            me.hook_pos = me.pos;
        } else if me.hook_state >= HOOK_RETRACT_START && me.hook_state < HOOK_RETRACT_END {
            me.hook_state += 1;
        } else if me.hook_state == HOOK_RETRACT_END {
            me.triggered_events |= COREEVENT_HOOK_RETRACT;
            me.hook_state = HOOK_RETRACTED;
        } else if me.hook_state == HOOK_FLYING {
            self.tick_hook_flying(target_direction);
        }

        if self.me_ref().hook_state == HOOK_GRABBED {
            self.tick_hook_grabbed();
        }

        if do_deferred_tick {
            self.tick_deferred();
        }
    }

    fn tick_hook_flying(&mut self, target_direction: Vec2) {
        let collision = self.env.collision;
        let me = self.me();
        let t = me.tuning;
        let hook_base = if me.new_hook {
            me.hook_tele_base
        } else {
            me.pos
        };
        let mut new_pos = me.hook_pos + me.hook_dir * t.hook_fire_speed.get();
        if distance(hook_base, new_pos) > t.hook_length.get() {
            me.hook_state = HOOK_RETRACT_START;
            new_pos = hook_base + normalize(new_pos - hook_base) * t.hook_length.get();
            me.reset = true;
        }

        // make sure that the hook doesn't go though the ground
        let mut going_to_hit_ground = false;
        let mut going_to_retract = false;
        let mut going_through_tele = false;
        let (hit, tele_nr) = collision.intersect_line_tele_hook(me.hook_pos, new_pos, true);
        new_pos = hit.collision;
        let tele_nr = tele_nr.unwrap_or(0);
        if hit.tile != 0 {
            if hit.tile == TILE_NOHOOK {
                going_to_retract = true;
            } else if hit.tile == TILE_TELEINHOOK {
                going_through_tele = true;
            } else {
                going_to_hit_ground = true;
            }
            me.reset = true;
        }

        // Check against other players first
        let (hook_hit_disabled, hook_state, new_hook, id, super_, solo, hook_pos) = (
            me.hook_hit_disabled,
            me.hook_state,
            me.new_hook,
            me.id,
            me.super_,
            me.solo,
            me.hook_pos,
        );
        if !hook_hit_disabled
            && self.has_world()
            && t.player_hooking.as_bool()
            && (hook_state == HOOK_FLYING || !new_hook)
        {
            let mut dist = 0.0f32;
            for i in 0..MAX_CLIENTS {
                if self.is_me(i as usize) {
                    continue;
                }
                let Some(other) = self.slot(i) else {
                    continue;
                };
                if !(super_ || other.super_)
                    && ((id != -1 && !self.teams().can_collide(i, id)) || other.solo || solo)
                {
                    continue;
                }
                let other_pos = other.pos;
                if let Some(closest) = closest_point_on_line(hook_pos, new_pos, other_pos)
                    && distance(other_pos, closest) < PHYSICAL_SIZE + 2.0
                {
                    let hooked = self.me_ref().hooked_player;
                    if hooked == -1 || distance(hook_pos, other_pos) < dist {
                        let me = self.me();
                        me.triggered_events |= COREEVENT_HOOK_ATTACH_PLAYER;
                        me.hook_state = HOOK_GRABBED;
                        self.set_hooked_player(i);
                        dist = distance(hook_pos, other_pos);
                        self.anti_ping(i, false);
                    }
                }
            }
        }

        if self.me_ref().hook_state == HOOK_FLYING {
            let me = self.me();
            // check against ground
            if going_to_hit_ground {
                me.triggered_events |= COREEVENT_HOOK_ATTACH_GROUND;
                me.hook_state = HOOK_GRABBED;
            } else if going_to_retract {
                me.triggered_events |= COREEVENT_HOOK_HIT_NOHOOK;
                me.hook_state = HOOK_RETRACT_START;
            }

            let outs = collision.tele_outs(tele_nr.wrapping_sub(1));
            if going_through_tele && self.has_world() && !outs.is_empty() {
                self.me().triggered_events = 0;
                self.set_hooked_player(-1);
                let random_out = self
                    .env
                    .world
                    .as_mut()
                    .map_or(0, |(w, _)| w.random_or_0(outs.len() as i32));
                let me = self.me();
                me.new_hook = true;
                me.hook_pos = outs[random_out as usize] + target_direction * PHYSICAL_SIZE * 1.5;
                me.hook_dir = target_direction;
                me.hook_tele_base = me.hook_pos;
            } else {
                self.me().hook_pos = new_pos;
            }
        }
    }

    fn tick_hook_grabbed(&mut self) {
        let (hooked, id) = (self.me_ref().hooked_player, self.me_ref().id);
        if hooked != -1 && self.has_world() {
            let keep = match self.slot(hooked) {
                Some(other) if id != -1 && self.teams().can_keep_hook(id, other.id) => {
                    Some(other.pos)
                }
                _ => None,
            };
            if let Some(p) = keep {
                self.me().hook_pos = p;
            } else {
                // release hook
                self.set_hooked_player(-1);
                let me = self.me();
                me.hook_state = HOOK_RETRACTED;
                me.hook_pos = me.pos;
            }
        }

        let me = self.me();
        let t = me.tuning;
        // don't do this hook routine when we are already hooked to a player
        if me.hooked_player == -1 && distance(me.hook_pos, me.pos) > 46.0 {
            let mut hook_vel = normalize(me.hook_pos - me.pos) * t.hook_drag_accel.get();
            // the hook as more power to drag you up then down.
            if hook_vel.y > 0.0 {
                hook_vel.y *= 0.3;
            }
            // the hook will boost it's power if the player wants to move in that direction
            if (hook_vel.x < 0.0 && me.direction < 0) || (hook_vel.x > 0.0 && me.direction > 0) {
                hook_vel.x *= 0.95;
            } else {
                hook_vel.x *= 0.75;
            }
            let new_vel = me.vel + hook_vel;
            // check if we are under the legal limit for the hook
            let new_vel_length = length(new_vel);
            if new_vel_length < t.hook_drag_speed.get() || new_vel_length < length(me.vel) {
                me.vel = new_vel; // no problem. apply
            }
        }

        // release hook (max default hook time is 1.25 s)
        me.hook_tick = me.hook_tick.wrapping_add(1);
        let (hooked, hook_tick) = (me.hooked_player, me.hook_tick);
        if hooked != -1
            && (hook_tick > SERVER_TICK_SPEED + SERVER_TICK_SPEED / 5
                || (self.has_world() && self.slot(hooked).is_none()))
        {
            self.set_hooked_player(-1);
            let me = self.me();
            me.hook_state = HOOK_RETRACTED;
            me.hook_pos = me.pos;
        }
    }

    fn tick_deferred(&mut self) {
        if self.has_world() {
            for i in 0..MAX_CLIENTS {
                if self.is_me(i as usize) {
                    continue;
                }
                let Some(other) = self.slot(i) else {
                    continue;
                };
                let (o_pos, o_super, o_solo, o_cd) = (
                    other.pos,
                    other.super_,
                    other.solo,
                    other.collision_disabled,
                );
                let me = self.me_ref();
                if me.id != -1 && !self.teams().can_collide(me.id, i) {
                    continue; // make sure that we don't nudge our self
                }
                if !(me.super_ || o_super) && (me.solo || o_solo) {
                    continue;
                }

                // handle player <-> player collision
                let dist = distance(me.pos, o_pos);
                if dist > 0.0 {
                    let dir = normalize(me.pos - o_pos);
                    let t = me.tuning;
                    let can_collide = (me.super_ || o_super)
                        || (!me.collision_disabled && !o_cd && t.player_collision.as_bool());

                    if can_collide && dist < PHYSICAL_SIZE * 1.25 {
                        let a = PHYSICAL_SIZE * 1.45 - dist;
                        let mut velocity = 0.5f32;
                        let me = self.me();
                        // make sure that we don't add excess force by checking the
                        // direction against the current velocity. if not zero.
                        if length(me.vel) > 0.0001 {
                            velocity = 1.0 - (dot(normalize(me.vel), dir) + 1.0) / 2.0;
                        }
                        me.vel += dir * a * (velocity * 0.75);
                        me.vel *= 0.85;
                        self.anti_ping(i, true);
                    }

                    // handle hook influence
                    let me = self.me_ref();
                    if !me.hook_hit_disabled
                        && me.hooked_player == i
                        && t.player_hooking.as_bool()
                        && dist > PHYSICAL_SIZE * 1.50
                    {
                        let hook_accel = t.hook_drag_accel.get() * (dist / t.hook_length.get());
                        let drag_speed = t.hook_drag_speed.get();

                        // add force to the hooked player
                        let other = self.slot_mut(i).expect("slot vanished");
                        let temp = Vec2::new(
                            saturated_add(
                                -drag_speed,
                                drag_speed,
                                other.vel.x,
                                hook_accel * dir.x * 1.5,
                            ),
                            saturated_add(
                                -drag_speed,
                                drag_speed,
                                other.vel.y,
                                hook_accel * dir.y * 1.5,
                            ),
                        );
                        other.vel = clamp_vel(other.move_restrictions, temp);
                        // add a little bit force to the guy who has the grip
                        let me = self.me();
                        let temp = Vec2::new(
                            saturated_add(
                                -drag_speed,
                                drag_speed,
                                me.vel.x,
                                -hook_accel * dir.x * 0.25,
                            ),
                            saturated_add(
                                -drag_speed,
                                drag_speed,
                                me.vel.y,
                                -hook_accel * dir.y * 0.25,
                            ),
                        );
                        me.vel = clamp_vel(me.move_restrictions, temp);
                    }
                }
            }

            let me = self.me();
            if me.hook_state != HOOK_FLYING {
                me.new_hook = false;
            }
        }

        // clamp the velocity to something sane
        let me = self.me();
        if length(me.vel) > 6000.0 {
            me.vel = normalize(me.vel) * 6000.0;
        }
    }

    fn move_(&mut self) {
        let collision = self.env.collision;
        let me = self.me();
        let t = me.tuning;
        let ramp_value = velocity_ramp(
            length(me.vel) * 50.0,
            t.velramp_start.get(),
            t.velramp_range.get(),
            t.velramp_curvature.get(),
        );

        me.vel.x *= ramp_value;

        let mut new_pos = me.pos;
        let old_vel = me.vel;
        let mut grounded = false;
        collision.move_box(
            &mut new_pos,
            &mut me.vel,
            Vec2::new(PHYSICAL_SIZE, PHYSICAL_SIZE),
            Vec2::new(t.ground_elasticity_x.get(), t.ground_elasticity_y.get()),
            Some(&mut grounded),
        );

        if grounded {
            me.jumped &= !2;
            me.jumped_total = 0;
        }

        me.colliding = 0;
        if me.vel.x < 0.001 && me.vel.x > -0.001 {
            if old_vel.x > 0.0 {
                me.colliding = 1;
            } else if old_vel.x < 0.0 {
                me.colliding = 2;
            }
        } else {
            me.left_wall = true;
        }

        me.vel.x *= 1.0 / ramp_value;

        let (super_, cd, solo, id, pos) =
            (me.super_, me.collision_disabled, me.solo, me.id, me.pos);
        if self.has_world() && (super_ || (t.player_collision.as_bool() && !cd && !solo)) {
            // check player collision
            let dist = distance(pos, new_pos);
            if dist > 0.0 {
                let mut colliders = Vec::new();
                for client_id in 0..MAX_CLIENTS {
                    if self.is_me(client_id as usize) {
                        continue;
                    }
                    let Some(other) = self.slot(client_id) else {
                        continue;
                    };
                    if !(other.super_ || super_)
                        && (solo
                            || other.solo
                            || other.collision_disabled
                            || (id != -1 && !self.teams().can_collide(id, client_id)))
                    {
                        continue;
                    }
                    colliders.push(other.pos);
                }

                let end = (dist + 1.0) as i32;
                let mut last_pos = pos;
                for i in 0..end {
                    let a = i as f32 / dist;
                    let p = mix(pos, new_pos, a);
                    for &c in &colliders {
                        let d = distance(p, c);
                        if d < PHYSICAL_SIZE {
                            let me = self.me();
                            if a > 0.0 {
                                me.pos = last_pos;
                            } else if distance(new_pos, c) > d {
                                me.pos = new_pos;
                            }
                            return;
                        }
                    }
                    last_pos = p;
                }
            }
        }

        self.me().pos = new_pos;
    }

    fn read(&mut self, obj: &NetObjCharacterCore) {
        let me = self.me();
        me.pos.x = obj.x as f32;
        me.pos.y = obj.y as f32;
        me.vel.x = obj.vel_x as f32 / 256.0;
        me.vel.y = obj.vel_y as f32 / 256.0;
        me.hook_state = obj.hook_state;
        me.hook_tick = obj.hook_tick;
        me.hook_pos.x = obj.hook_x as f32;
        me.hook_pos.y = obj.hook_y as f32;
        me.hook_dir.x = obj.hook_dx as f32 / 256.0;
        me.hook_dir.y = obj.hook_dy as f32 / 256.0;
        self.set_hooked_player(obj.hooked_player);
        let me = self.me();
        me.jumped = obj.jumped;
        me.direction = obj.direction;
        me.angle = obj.angle;
    }
}

fn no_world_env(collision: &Collision) -> CoreEnv<'_> {
    CoreEnv {
        collision,
        teams: None,
        world: None,
        anti_ping: None,
    }
}

impl CharacterCore {
    /// `PhysicalSizeVec2()`.
    pub const fn physical_size_vec2() -> Vec2 {
        Vec2::new(PHYSICAL_SIZE, PHYSICAL_SIZE)
    }

    /// `HookedPlayer()`.
    pub fn hooked_player(&self) -> i32 {
        self.hooked_player
    }

    /// `Init`: the original stores the world/collision/teams pointers and
    /// sets `m_Id = -1`; here only the id is state (the rest is [`CoreEnv`]).
    pub fn init(&mut self) {
        self.id = -1;
    }

    /// `Reset`. `SetHookedPlayer(-1)` is applied without a world (the original
    /// unlinks from the world only when the core is already initialised).
    pub fn reset(&mut self, world: Option<&mut dyn CoreSlots>) {
        self.pos = Vec2::new(0.0, 0.0);
        self.vel = Vec2::new(0.0, 0.0);
        self.new_hook = false;
        self.hook_pos = Vec2::new(0.0, 0.0);
        self.hook_dir = Vec2::new(0.0, 0.0);
        self.hook_tele_base = Vec2::new(0.0, 0.0);
        self.hook_tick = 0;
        self.hook_state = HOOK_IDLE;
        self.set_hooked_player(-1, world);
        self.attached_players.clear();
        self.jumped = 0;
        self.jumped_total = 0;
        self.jumps = 2;
        self.triggered_events = 0;

        self.solo = false;
        self.jetpack = false;
        self.collision_disabled = false;
        self.endless_hook = false;
        self.endless_jump = false;
        self.hammer_hit_disabled = false;
        self.grenade_hit_disabled = false;
        self.laser_hit_disabled = false;
        self.shotgun_hit_disabled = false;
        self.hook_hit_disabled = false;
        self.super_ = false;
        self.invincible = false;
        self.has_telegun_gun = false;
        self.has_telegun_grenade = false;
        self.has_telegun_laser = false;
        self.freeze_start = 0;
        self.freeze_end = 0;
        self.is_in_freeze = false;
        self.deep_frozen = false;
        self.live_frozen = false;

        // never initialize both to 0
        self.input.target_x = 0;
        self.input.target_y = -1;
    }

    /// `SetHookedPlayer` for a core outside `world`'s slots.
    pub fn set_hooked_player(&mut self, hooked_player: i32, world: Option<&mut dyn CoreSlots>) {
        if hooked_player != self.hooked_player {
            if let Some(world) = world {
                let id = self.id;
                if self.hooked_player != -1
                    && id != -1
                    && let Some(c) = core_at(world, self.hooked_player)
                {
                    c.attached_players.remove(&id);
                }
                if hooked_player != -1
                    && id != -1
                    && let Some(c) = core_at(world, hooked_player)
                {
                    c.attached_players.insert(id);
                }
            }
            self.hooked_player = hooked_player;
        }
    }

    /// `Tick` for a core outside the world's slots.
    pub fn tick(&mut self, env: &mut CoreEnv<'_>, use_input: bool, do_deferred_tick: bool) {
        Ctx {
            env,
            me: Me::Ext(self),
        }
        .tick(use_input, do_deferred_tick);
    }

    /// `TickDeferred` for a core outside the world's slots.
    pub fn tick_deferred(&mut self, env: &mut CoreEnv<'_>) {
        Ctx {
            env,
            me: Me::Ext(self),
        }
        .tick_deferred();
    }

    /// `Move` for a core outside the world's slots.
    pub fn move_(&mut self, env: &mut CoreEnv<'_>) {
        Ctx {
            env,
            me: Me::Ext(self),
        }
        .move_();
    }

    /// `Tick` with a null world (`m_pWorld == nullptr`).
    pub fn tick_no_world(&mut self, collision: &Collision, use_input: bool, deferred: bool) {
        self.tick(&mut no_world_env(collision), use_input, deferred);
    }

    /// `Move` with a null world.
    pub fn move_no_world(&mut self, collision: &Collision) {
        self.move_(&mut no_world_env(collision));
    }

    /// `Read` for a core outside `world`'s slots.
    pub fn read(&mut self, obj: &NetObjCharacterCore, world: Option<&mut dyn CoreSlots>) {
        self.pos.x = obj.x as f32;
        self.pos.y = obj.y as f32;
        self.vel.x = obj.vel_x as f32 / 256.0;
        self.vel.y = obj.vel_y as f32 / 256.0;
        self.hook_state = obj.hook_state;
        self.hook_tick = obj.hook_tick;
        self.hook_pos.x = obj.hook_x as f32;
        self.hook_pos.y = obj.hook_y as f32;
        self.hook_dir.x = obj.hook_dx as f32 / 256.0;
        self.hook_dir.y = obj.hook_dy as f32 / 256.0;
        self.set_hooked_player(obj.hooked_player, world);
        self.jumped = obj.jumped;
        self.direction = obj.direction;
        self.angle = obj.angle;
    }

    /// `Write`. `m_Tick` is left as it is in `obj`.
    pub fn write(&self, obj: &mut NetObjCharacterCore) {
        obj.x = round_to_int(self.pos.x);
        obj.y = round_to_int(self.pos.y);
        obj.vel_x = round_to_int(self.vel.x * 256.0);
        obj.vel_y = round_to_int(self.vel.y * 256.0);
        obj.hook_state = self.hook_state;
        obj.hook_tick = self.hook_tick;
        obj.hook_x = round_to_int(self.hook_pos.x);
        obj.hook_y = round_to_int(self.hook_pos.y);
        obj.hook_dx = round_to_int(self.hook_dir.x * 256.0);
        obj.hook_dy = round_to_int(self.hook_dir.y * 256.0);
        obj.hooked_player = self.hooked_player;
        obj.jumped = self.jumped;
        obj.direction = self.direction;
        obj.angle = self.angle;
    }

    /// `Quantize`: `Write` then `Read` (the hooked player does not change, so
    /// no world is involved).
    pub fn quantize(&mut self) {
        let mut core = NetObjCharacterCore::default();
        self.write(&mut core);
        self.read(&core, None);
    }

    /// `ReadDDNet`.
    pub fn read_ddnet(&mut self, obj: &NetObjDDNetCharacter) {
        let f = obj.flags;
        self.solo = f & CHARACTERFLAG_SOLO != 0;
        self.jetpack = f & CHARACTERFLAG_JETPACK != 0;
        self.collision_disabled = f & CHARACTERFLAG_COLLISION_DISABLED != 0;
        self.hammer_hit_disabled = f & CHARACTERFLAG_HAMMER_HIT_DISABLED != 0;
        self.shotgun_hit_disabled = f & CHARACTERFLAG_SHOTGUN_HIT_DISABLED != 0;
        self.grenade_hit_disabled = f & CHARACTERFLAG_GRENADE_HIT_DISABLED != 0;
        self.laser_hit_disabled = f & CHARACTERFLAG_LASER_HIT_DISABLED != 0;
        self.hook_hit_disabled = f & CHARACTERFLAG_HOOK_HIT_DISABLED != 0;
        self.super_ = f & CHARACTERFLAG_SUPER != 0;
        self.invincible = f & CHARACTERFLAG_INVINCIBLE != 0;

        // Endless
        self.endless_hook = f & CHARACTERFLAG_ENDLESS_HOOK != 0;
        self.endless_jump = f & CHARACTERFLAG_ENDLESS_JUMP != 0;

        // Freeze
        self.freeze_end = obj.freeze_end;
        self.deep_frozen = obj.freeze_end == -1;
        self.live_frozen = f & CHARACTERFLAG_MOVEMENTS_DISABLED != 0;

        // Telegun
        self.has_telegun_grenade = f & CHARACTERFLAG_TELEGUN_GRENADE != 0;
        self.has_telegun_gun = f & CHARACTERFLAG_TELEGUN_GUN != 0;
        self.has_telegun_laser = f & CHARACTERFLAG_TELEGUN_LASER != 0;

        // Weapons
        let w = &mut self.weapons;
        w[WEAPON_HAMMER as usize].got = f & CHARACTERFLAG_WEAPON_HAMMER != 0;
        w[WEAPON_GUN as usize].got = f & CHARACTERFLAG_WEAPON_GUN != 0;
        w[WEAPON_SHOTGUN as usize].got = f & CHARACTERFLAG_WEAPON_SHOTGUN != 0;
        w[WEAPON_GRENADE as usize].got = f & CHARACTERFLAG_WEAPON_GRENADE != 0;
        w[WEAPON_LASER as usize].got = f & CHARACTERFLAG_WEAPON_LASER != 0;
        w[WEAPON_NINJA as usize].got = f & CHARACTERFLAG_WEAPON_NINJA != 0;

        // Available jumps
        self.jumps = obj.jumps;

        // Display information: only accepted when it is received (not -1).
        if obj.jumped_total != -1 {
            self.jumped_total = obj.jumped_total;
        }
        if obj.ninja_activation_tick != -1 {
            self.ninja.activation_tick = obj.ninja_activation_tick;
        }
        if obj.freeze_start != -1 {
            self.freeze_start = obj.freeze_start;
            self.is_in_freeze = f & CHARACTERFLAG_IN_FREEZE != 0;
        }
    }
}

fn core_at(world: &mut dyn CoreSlots, i: i32) -> Option<&mut CharacterCore> {
    if (0..MAX_CLIENTS).contains(&i) {
        world.core_mut(i as usize)
    } else {
        None
    }
}

/// Core operations on the core stored in slot `me` of `env.world`.
pub mod slot {
    use super::*;

    fn ctx<'a, 'b>(env: &'b mut CoreEnv<'a>, me: usize) -> Ctx<'a, 'b> {
        Ctx {
            env,
            me: Me::Slot(me),
        }
    }

    /// `Tick`.
    pub fn tick(env: &mut CoreEnv<'_>, me: usize, use_input: bool, do_deferred_tick: bool) {
        ctx(env, me).tick(use_input, do_deferred_tick);
    }
    /// `TickDeferred`.
    pub fn tick_deferred(env: &mut CoreEnv<'_>, me: usize) {
        ctx(env, me).tick_deferred();
    }
    /// `Move`.
    pub fn move_(env: &mut CoreEnv<'_>, me: usize) {
        ctx(env, me).move_();
    }
    /// `Read`.
    pub fn read(env: &mut CoreEnv<'_>, me: usize, obj: &NetObjCharacterCore) {
        ctx(env, me).read(obj);
    }
    /// `SetHookedPlayer`.
    pub fn set_hooked_player(env: &mut CoreEnv<'_>, me: usize, hooked_player: i32) {
        ctx(env, me).set_hooked_player(hooked_player);
    }
}
