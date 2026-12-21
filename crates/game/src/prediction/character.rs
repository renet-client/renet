//! `CCharacter` (`game/client/prediction/entities/character.{h,cpp}`).
//!
//! The methods that touch the world are `GameWorld` methods taking the
//! character's slab index (`chr_*`); the public entry points the client
//! calls take an [`EntityId`].

use renet_map::collision::{CANTMOVE_DOWN, clamp_vel};
use renet_map::mapitems::*;
use renet_protocol::data::DATA;
use renet_protocol::game::*;
use renet_protocol::system::{MAX_CLIENTS, tune_zone};

use super::{
    CoreRef, ENTTYPE_CHARACTER, Entity, EntityBase, EntityId, EntityKind, GameWorld, WorldCtx,
    max_f32,
};
use crate::config::GameConfig;
use crate::gamecore::{
    COREEVENT_HOOK_ATTACH_GROUND, COREEVENT_HOOK_RETRACT, CharacterCore, HOOK_IDLE, HOOK_RETRACTED,
    NinjaState, PHYSICAL_SIZE, count_input, slot,
};
use crate::tuning::TuningParams;
use crate::vmath::*;

pub const FAKETUNE_FREEZE: i32 = 1 << 0;
pub const FAKETUNE_SOLO: i32 = 1 << 1;
pub const FAKETUNE_NOJUMP: i32 = 1 << 2;
pub const FAKETUNE_NOCOLL: i32 = 1 << 3;
pub const FAKETUNE_NOHOOK: i32 = 1 << 4;
pub const FAKETUNE_JETPACK: i32 = 1 << 5;
pub const FAKETUNE_NOHAMMER: i32 = 1 << 6;

/// `CCharacter` (without the `CEntity` part). Defaults are the zero-filled
/// heap object of the original (`MACRO_ALLOC_HEAP`).
#[derive(Clone, Debug, Default)]
pub struct Character {
    pub is_local: bool,
    pub ninja_jetpack: bool,
    pub freeze_time: i32,
    pub frozen_last_tick: bool,
    pub prev_pos: Vec2,
    pub prev_prev_pos: Vec2,
    pub tele_checkpoint: i32,
    pub tile_index: i32,
    pub tile_f_index: i32,
    pub last_refill_jumps: bool,
    pub last_snap_weapon: i32,
    pub keep_hooked: bool,
    pub game_team: i32,
    pub can_move_in_freeze: bool,
    /// `m_NinjaHitClients` (`std::bitset<MAX_CLIENTS>`).
    pub ninja_hit_clients: u128,
    pub last_weapon: i32,
    pub queued_weapon: i32,
    pub reload_timer: i32,
    pub attack_tick: i32,
    pub move_restrictions: i32,
    pub pain_sound_timer: i32,
    /// Non-heldback inputs.
    pub latest_prev_input: NetObjPlayerInput,
    pub latest_input: NetObjPlayerInput,
    pub prev_input: NetObjPlayerInput,
    pub input: NetObjPlayerInput,
    pub saved_input: NetObjPlayerInput,
    pub num_inputs: i32,
    pub tune_zone: i32,
    pub tune_zone_override: i32,
    /// `m_Core`, the physics.
    pub core: CharacterCore,
    pub strong_weak_id: i32,
    pub last_weapon_switch_tick: i32,
    pub last_tune_zone_tick: i32,
    pub interfering: bool,
}

impl Character {
    /// `GetOverriddenTuneZone`.
    pub fn overridden_tune_zone(&self) -> i32 {
        if self.tune_zone_override == tune_zone::OVERRIDE_NONE {
            self.tune_zone
        } else {
            self.tune_zone_override
        }
    }
    /// `GetPureTuneZone`.
    pub fn pure_tune_zone(&self) -> i32 {
        self.tune_zone
    }
    /// `SetInput`.
    pub fn set_input(&mut self, new_input: &NetObjPlayerInput) {
        self.input = *new_input;
        self.latest_input = *new_input;
        // it is not allowed to aim in the center
        if self.input.target_x == 0 && self.input.target_y == 0 {
            self.input.target_y = -1;
            self.latest_input.target_y = -1;
        }
    }
    /// `IsSuper`.
    pub fn is_super(&self) -> bool {
        self.core.super_
    }
    fn tuning<'t>(&self, ctx: &WorldCtx<'t>) -> &'t TuningParams {
        &ctx.tuning[self.overridden_tune_zone() as usize]
    }
}

impl GameWorld {
    fn cid(&self, i: usize) -> i32 {
        self.base(i).id
    }

    /// `Match`.
    pub fn character_matches(&self, a: EntityId, b: EntityId) -> bool {
        distance(self.chr(b.0).core.pos, self.chr(a.0).core.pos) <= 32.0
    }

    // ---------------------------------------------------------------------
    // construction and snapshot reading

    /// `CCharacter(pGameWorld, Id, pChar, pExtended)`: allocates the character
    /// (not yet inserted into the lists).
    pub(crate) fn chr_new(
        &mut self,
        ctx: &mut WorldCtx<'_>,
        id: i32,
        char_obj: &NetObjCharacter,
        extended: Option<&NetObjDDNetCharacter>,
    ) -> usize {
        let mut base =
            EntityBase::new(ENTTYPE_CHARACTER, Vec2::new(0.0, 0.0), PHYSICAL_SIZE as i32);
        base.id = id;
        let mut c = Character {
            is_local: false,
            last_weapon: WEAPON_HAMMER,
            last_snap_weapon: -1,
            queued_weapon: -1,
            last_refill_jumps: false,
            ..Character::default()
        };
        let pos = Vec2::new(
            char_obj.character_core.x as f32,
            char_obj.character_core.y as f32,
        );
        base.pos = pos;
        c.prev_pos = pos;
        c.prev_prev_pos = pos;
        c.core.reset(None);
        c.core.init();
        c.core.id = id;
        c.core.active_weapon = -1; // set by the first Read below
        c.core.ninja = NinjaState::default();
        c.core.left_wall = true;
        c.reload_timer = 0;
        c.ninja_hit_clients = 0;
        c.can_move_in_freeze = false;
        c.tele_checkpoint = 0;
        c.strong_weak_id = 0;
        c.tune_zone = 0;
        c.tune_zone_override = tune_zone::OVERRIDE_NONE;

        c.input = NetObjPlayerInput::default();
        // never initialize both to zero
        c.input.target_x = 0;
        c.input.target_y = -1;
        c.latest_prev_input = c.input;
        c.latest_input = c.input;
        c.prev_input = c.input;
        c.saved_input = c.input;

        let i = self.alloc(Entity {
            base,
            kind: EntityKind::Character(Box::new(c)),
        });
        self.chr_reset_prediction(ctx, i);
        self.chr_read(ctx, i, char_obj, extended, false);
        i
    }

    fn core_set_hooked_player(&mut self, ctx: &mut WorldCtx<'_>, i: usize, hooked: i32) {
        self.with_core(ctx.collision, i, |env, me| match me {
            CoreRef::Slot(s) => slot::set_hooked_player(env, s, hooked),
            CoreRef::Ext(c) => {
                let (_, slots) = env.world.as_mut().expect("world");
                c.set_hooked_player(hooked, Some(&mut **slots));
            }
        });
    }

    /// `ResetPrediction`.
    pub(crate) fn chr_reset_prediction(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        self.chr_set_solo(i, false);
        self.chr_set_super(i, false);
        let c = self.chr_mut(i);
        c.core.endless_hook = false;
        c.core.hammer_hit_disabled = false;
        c.core.shotgun_hit_disabled = false;
        c.core.grenade_hit_disabled = false;
        c.core.laser_hit_disabled = false;
        c.core.endless_jump = false;
        c.core.jetpack = false;
        c.ninja_jetpack = false;
        c.core.jumps = 2;
        c.core.hook_hit_disabled = false;
        c.core.collision_disabled = false;
        c.num_inputs = 0;
        c.freeze_time = 0;
        c.core.freeze_start = 0;
        c.core.is_in_freeze = false;
        c.core.deep_frozen = false;
        c.core.live_frozen = false;
        c.frozen_last_tick = false;
        for w in &mut c.core.weapons {
            w.got = false;
            w.ammo = -1;
        }
        if c.core.hooked_player() >= 0 {
            self.core_set_hooked_player(ctx, i, -1);
            self.chr_mut(i).core.hook_state = HOOK_IDLE;
        }
        let c = self.chr_mut(i);
        c.last_weapon_switch_tick = 0;
        c.last_tune_zone_tick = 0;
        c.interfering = false;
    }

    /// `Read`.
    pub(crate) fn chr_read(
        &mut self,
        ctx: &mut WorldCtx<'_>,
        i: usize,
        char_obj: &NetObjCharacter,
        extended: Option<&NetObjDDNetCharacter>,
        is_local: bool,
    ) {
        let core_obj = char_obj.character_core;
        self.with_core(ctx.collision, i, |env, me| match me {
            CoreRef::Slot(s) => slot::read(env, s, &core_obj),
            CoreRef::Ext(c) => {
                let (_, slots) = env.world.as_mut().expect("world");
                c.read(&core_obj, Some(&mut **slots));
            }
        });
        self.chr_mut(i).is_local = is_local;
        let wc = self.world_config;

        if let Some(ext) = extended {
            self.chr_set_solo(i, ext.flags & CHARACTERFLAG_SOLO != 0);
            self.chr_set_super(i, ext.flags & CHARACTERFLAG_SUPER != 0);

            let c = self.chr_mut(i);
            c.tele_checkpoint = ext.tele_checkpoint;
            c.strong_weak_id = ext.strong_weak_id;
            c.tune_zone_override = ext.tune_zone_override;

            let ninja = ext.flags & CHARACTERFLAG_WEAPON_NINJA != 0;
            let active = c.core.active_weapon;
            if ninja && active != WEAPON_NINJA {
                self.chr_give_ninja(ctx, i);
            } else if !ninja && active == WEAPON_NINJA {
                self.chr_remove_ninja(ctx, i);
            }

            if wc.predict_freeze != 0 && ext.freeze_end != 0 {
                if ext.freeze_end > 0 {
                    if self.chr(i).freeze_time == 0 {
                        self.chr_freeze_default(ctx.config, i);
                    }
                    let tick = self.game_tick;
                    self.chr_mut(i).freeze_time = 1.max(ext.freeze_end.wrapping_sub(tick));
                } else if ext.freeze_end == -1 {
                    self.chr_mut(i).core.deep_frozen = true;
                }

                // wait for the server to tell who is frozen
                if ext.freeze_end != 0 && ctx.config.cl_antiping_players == 3 {
                    // every frozen player will always be predicted to catch them easier
                    self.chr_mut(i).interfering = true;
                }
            } else {
                self.chr_unfreeze(i);
            }

            self.chr_mut(i).core.read_ddnet(ext);

            if wc.predict_freeze == 0 {
                self.chr_unfreeze(i);
            }
        } else {
            // ddnetcharacter is not available, try to get some info from the
            // tunings and the character netobject instead.
            let last_snap_weapon = self.chr(i).last_snap_weapon;
            let c = self.chr_mut(i);
            let active = c.core.active_weapon;
            // remove weapons that are unavailable. if the current weapon is ninja
            // just set ammo to zero in case the player is frozen
            if active >= 0 && char_obj.weapon != active {
                if char_obj.weapon == WEAPON_NINJA {
                    c.core.weapons[active as usize].ammo = 0;
                } else {
                    if active == WEAPON_NINJA {
                        c.core.ninja.activation_dir = Vec2::new(0.0, 0.0);
                        c.core.ninja.activation_tick = -500;
                        c.core.ninja.current_move_time = 0;
                    }
                    if char_obj.weapon == last_snap_weapon {
                        c.core.weapons[active as usize].got = false;
                    }
                }
            }
            // add weapon
            if char_obj.weapon >= 0 && char_obj.weapon != WEAPON_NINJA {
                c.core.weapons[char_obj.weapon as usize].got = true;
            }

            let t = *c.tuning(ctx);
            // without ddnetcharacter we don't know if we have jetpack, so try to
            // predict jetpack if strength isn't 0, on vanilla it's always 0
            if wc.predict_weapons && t.jetpack_strength.get() != 0.0 {
                c.core.jetpack = true;
                c.core.weapons[WEAPON_GUN as usize].got = true;
                c.core.weapons[WEAPON_GUN as usize].ammo = -1;
                c.ninja_jetpack = char_obj.weapon == WEAPON_NINJA;
            } else if char_obj.weapon != WEAPON_NINJA {
                c.core.jetpack = false;
            }

            // number of jumps
            if wc.predict_tiles {
                let core = &mut c.core;
                if char_obj.character_core.jumped & 2 != 0 {
                    core.endless_jump = false;
                    if core.jumps > core.jumped_total && core.jumped_total > 0 && core.jumps > 2 {
                        core.jumps = core.jumped_total.wrapping_add(1);
                    }
                } else if core.jumps < 2 {
                    core.jumps = core.jumped_total.wrapping_add(2);
                }
                if t.air_jump_impulse.get() == 0.0 {
                    core.jumps = 0;
                    core.jumped = 3;
                }
            }

            // set player collision
            self.chr_set_solo(
                i,
                !t.player_collision.as_bool() && !t.player_hooking.as_bool(),
            );
            let c = self.chr_mut(i);
            c.core.collision_disabled = !t.player_collision.as_bool();
            c.core.hook_hit_disabled = !t.player_hooking.as_bool();

            if c.core.hook_tick != 0 {
                c.core.endless_hook = false;
            }

            // detect unfreeze (in case the player was frozen in the tile prediction
            // and not correctly unfrozen)
            if char_obj.emote != EMOTE_PAIN && char_obj.emote != EMOTE_NORMAL {
                c.core.deep_frozen = false;
            }
            if char_obj.weapon != WEAPON_NINJA
                || char_obj.attack_tick > c.core.freeze_start
                || absolute_i32(char_obj.character_core.vel_x) == 256 * 10
                || wc.predict_freeze == 0
            {
                c.core.deep_frozen = false;
                self.chr_unfreeze(i);
            }

            self.chr_mut(i).tune_zone_override = tune_zone::OVERRIDE_NONE;
        }

        let pos_before = self.base(i).pos;
        let pos = self.chr(i).core.pos;
        self.base_mut(i).pos = pos;
        let c = self.chr_mut(i);

        if distance(pos_before, pos) > 2.0 {
            // misprediction, don't use prevpos
            c.prev_pos = pos;
        }
        if distance(c.prev_pos, pos) > 10.0 * 32.0 {
            // reset prevpos if the distance is high
            c.prev_pos = pos;
        }

        if char_obj.character_core.jumped & 2 != 0 {
            c.core.jumped_total = c.core.jumps;
        }
        c.attack_tick = char_obj.attack_tick;
        c.last_snap_weapon = char_obj.weapon;

        let zone = if wc.use_tune_zones {
            ctx.collision.is_tune(ctx.collision.get_map_index(pos))
        } else {
            0
        };
        self.chr_set_tune_zone(i, zone);

        // set the current weapon
        let c = self.chr_mut(i);
        if char_obj.weapon != WEAPON_NINJA {
            if char_obj.weapon >= 0 {
                c.core.weapons[char_obj.weapon as usize].ammo =
                    if wc.infinite_ammo || char_obj.weapon == WEAPON_HAMMER {
                        -1
                    } else {
                        char_obj.ammo_count
                    };
            }
            if char_obj.weapon != c.core.active_weapon {
                self.chr_set_active_weapon(i, char_obj.weapon);
            }
        } else if c.core.active_weapon < 0 {
            self.chr_set_active_weapon(i, char_obj.weapon);
        }

        let c = self.chr_mut(i);
        // reset all input except direction and hook for non-local players (as in vanilla prediction)
        if !is_local {
            c.input = NetObjPlayerInput::default();
            c.saved_input = NetObjPlayerInput::default();
            c.input.direction = c.core.direction;
            c.saved_input.direction = c.core.direction;
            let hook = (c.core.hook_state != HOOK_IDLE) as i32;
            c.input.hook = hook;
            c.saved_input.hook = hook;

            if let Some(ext) = extended
                && ext.target_x != 0
                && ext.target_y != 0
            {
                c.input.target_x = ext.target_x;
                c.saved_input.target_x = ext.target_x;
                c.input.target_y = ext.target_y;
                c.saved_input.target_y = ext.target_y;
            } else {
                let angle = char_obj.character_core.angle as f32 / 256.0;
                let tx = (angle.cos() * 256.0) as i32;
                let ty = (angle.sin() * 256.0) as i32;
                c.input.target_x = tx;
                c.saved_input.target_x = tx;
                c.input.target_y = ty;
                c.saved_input.target_y = ty;
            }
        }

        // in most cases the reload timer can be determined from the last attack tick
        let tick = self.game_tick;
        let speed = self.game_tick_speed();
        let c = self.chr_mut(i);
        let active = c.core.active_weapon;
        if is_local
            && active != -1
            && active != WEAPON_HAMMER
            && !c.core.weapons[WEAPON_NINJA as usize].got
            && c.last_tune_zone_tick
                .max(c.last_weapon_switch_tick)
                .wrapping_add(speed)
                < tick
        {
            let fire_delay_ticks = (c.tuning(ctx).weapon_fire_delay(active) * speed as f32) as i32;
            c.reload_timer = 0.max(
                c.attack_tick
                    .wrapping_add(fire_delay_ticks)
                    .wrapping_sub(tick),
            );
        }
    }

    // ---------------------------------------------------------------------
    // small state helpers

    /// `SetActiveWeapon`.
    pub(crate) fn chr_set_active_weapon(&mut self, i: usize, active: i32) {
        let tick = self.game_tick;
        let c = self.chr_mut(i);
        c.core.active_weapon = if !(WEAPON_HAMMER..NUM_WEAPONS).contains(&active) {
            -1
        } else {
            active
        };
        c.last_weapon_switch_tick = tick;
    }

    /// `SetTuneZone`.
    fn chr_set_tune_zone(&mut self, i: usize, zone: i32) {
        let tick = self.game_tick;
        let c = self.chr_mut(i);
        if zone == c.tune_zone {
            return;
        }
        c.tune_zone = zone;
        c.last_tune_zone_tick = tick;
    }

    /// `SetWeapon`.
    pub(crate) fn chr_set_weapon(&mut self, config: &GameConfig, i: usize, weapon: i32) {
        let c = self.chr_mut(i);
        if weapon == c.core.active_weapon {
            return;
        }
        c.last_weapon = c.core.active_weapon;
        c.queued_weapon = -1;
        self.chr_set_active_weapon(i, weapon);
        let (pos, cid) = (self.base(i).pos, self.cid(i));
        self.create_predicted_sound(config, pos, SOUND_WEAPON_SWITCH, cid);
    }

    /// `SetSolo`.
    pub(crate) fn chr_set_solo(&mut self, i: usize, solo: bool) {
        self.chr_mut(i).core.solo = solo;
        let cid = self.cid(i);
        self.teams.set_solo(cid, solo);
    }

    /// `SetSuper`.
    pub(crate) fn chr_set_super(&mut self, i: usize, super_: bool) {
        self.chr_mut(i).core.super_ = super_;
        if super_ {
            let cid = self.cid(i);
            let ts = self.teams.team_super();
            self.teams.set_team(cid, ts);
        }
    }

    /// `Team()`.
    pub(crate) fn chr_team(&self, i: usize) -> i32 {
        self.teams.team(self.cid(i))
    }
    /// `CanCollide(ClientId)`.
    pub(crate) fn chr_can_collide(&self, i: usize, client_id: i32) -> bool {
        self.teams.can_collide(self.cid(i), client_id)
    }
    /// `SameTeam(ClientId)`.
    pub fn chr_same_team(&self, id: EntityId, client_id: i32) -> bool {
        self.teams.same_team(self.cid(id.0), client_id)
    }

    /// `IsGrounded`.
    pub fn chr_is_grounded(&self, ctx: &WorldCtx<'_>, id: EntityId) -> bool {
        let b = self.base(id.0);
        if ctx.collision.is_on_ground(b.pos, b.proximity_radius) {
            return true;
        }
        let below = ctx.collision.get_move_restrictions_simple(
            b.pos + Vec2::new(0.0, b.proximity_radius / 2.0 + 4.0),
            0.0,
        );
        below & CANTMOVE_DOWN != 0
    }

    /// `TakeDamage`.
    pub(crate) fn chr_take_damage(
        &mut self,
        i: usize,
        force: Vec2,
        _dmg: i32,
        _from: i32,
        _weapon: i32,
    ) -> bool {
        let c = self.chr_mut(i);
        let temp = c.core.vel + force;
        c.core.vel = clamp_vel(c.move_restrictions, temp);
        true
    }

    /// `ResetVelocity`.
    pub fn chr_reset_velocity(&mut self, id: EntityId) {
        self.chr_mut(id.0).core.vel = Vec2::new(0.0, 0.0);
    }
    /// `SetVelocity`.
    pub fn chr_set_velocity(&mut self, id: EntityId, v: Vec2) {
        let c = self.chr_mut(id.0);
        c.core.vel = clamp_vel(c.move_restrictions, v);
    }
    /// `SetRawVelocity`.
    pub fn chr_set_raw_velocity(&mut self, id: EntityId, v: Vec2) {
        self.chr_mut(id.0).core.vel = v;
    }
    /// `AddVelocity`.
    pub fn chr_add_velocity(&mut self, id: EntityId, v: Vec2) {
        let vel = self.chr(id.0).core.vel;
        self.chr_set_velocity(id, vel + v);
    }
    /// `ApplyMoveRestrictions`.
    pub fn chr_apply_move_restrictions(&mut self, id: EntityId) {
        let c = self.chr_mut(id.0);
        c.core.vel = clamp_vel(c.move_restrictions, c.core.vel);
    }

    /// `Freeze(Seconds)`.
    pub(crate) fn chr_freeze(&mut self, i: usize, seconds: i32) -> bool {
        if self.world_config.predict_freeze == 0 {
            return false;
        }
        let tick = self.game_tick;
        let speed = self.game_tick_speed();
        let c = self.chr_mut(i);
        if seconds <= 0
            || c.core.super_
            || c.core.invincible
            || c.freeze_time > seconds.wrapping_mul(speed)
        {
            return false;
        }
        if c.core.freeze_start < tick.wrapping_sub(speed) {
            c.freeze_time = seconds.wrapping_mul(speed);
            c.core.freeze_start = tick;
            c.core.freeze_end = if c.core.deep_frozen {
                -1
            } else if c.freeze_time == 0 {
                0
            } else {
                tick.wrapping_add(c.freeze_time)
            };
            return true;
        }
        false
    }

    /// `Freeze()`: `Freeze(g_Config.m_SvFreezeDelay)`.
    pub(crate) fn chr_freeze_default(&mut self, config: &GameConfig, i: usize) -> bool {
        self.chr_freeze(i, config.sv_freeze_delay)
    }

    /// `Unfreeze`.
    pub(crate) fn chr_unfreeze(&mut self, i: usize) -> bool {
        let predict_ddrace = self.world_config.predict_ddrace;
        let c = self.chr_mut(i);
        if c.freeze_time > 0 {
            let active = c.core.active_weapon;
            if active >= 0 && !c.core.weapons[active as usize].got {
                c.core.active_weapon = WEAPON_GUN;
            }
            c.freeze_time = 0;
            c.core.freeze_start = 0;
            c.core.freeze_end = if c.core.deep_frozen { -1 } else { 0 };
            if predict_ddrace {
                c.frozen_last_tick = true;
            }
            return true;
        }
        false
    }

    /// `GiveWeapon`.
    pub fn chr_give_weapon(
        &mut self,
        ctx: &mut WorldCtx<'_>,
        id: EntityId,
        weapon: i32,
        remove: bool,
    ) {
        let i = id.0;
        if weapon == WEAPON_NINJA {
            if remove {
                self.chr_remove_ninja(ctx, i);
            } else {
                self.chr_give_ninja(ctx, i);
            }
            return;
        }
        if remove {
            if self.chr(i).core.active_weapon == weapon {
                self.chr_set_active_weapon(i, WEAPON_GUN);
            }
        } else {
            self.chr_mut(i).core.weapons[weapon as usize].ammo = -1;
        }
        self.chr_mut(i).core.weapons[weapon as usize].got = !remove;
    }

    /// `GiveAllWeapons`.
    pub fn chr_give_all_weapons(&mut self, ctx: &mut WorldCtx<'_>, id: EntityId) {
        for w in WEAPON_GUN..NUM_WEAPONS - 1 {
            self.chr_give_weapon(ctx, id, w, false);
        }
    }

    /// `GiveNinja`.
    pub(crate) fn chr_give_ninja(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        let tick = self.game_tick;
        let c = self.chr_mut(i);
        c.core.ninja.activation_tick = tick;
        c.core.weapons[WEAPON_NINJA as usize].got = true;
        if c.freeze_time == 0 {
            c.core.weapons[WEAPON_NINJA as usize].ammo = -1;
        }
        if c.core.active_weapon != WEAPON_NINJA {
            c.last_weapon = c.core.active_weapon;
        }
        self.chr_set_active_weapon(i, WEAPON_NINJA);

        if self.world_config.is_vanilla {
            let (pos, cid) = (self.base(i).pos, self.cid(i));
            self.create_predicted_sound(ctx.config, pos, SOUND_PICKUP_NINJA, cid);
        }
    }

    /// `RemoveNinja`.
    pub(crate) fn chr_remove_ninja(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        let c = self.chr_mut(i);
        c.core.ninja.current_move_time = 0;
        c.core.weapons[WEAPON_NINJA as usize].got = false;
        c.core.active_weapon = c.last_weapon;
        let w = c.core.active_weapon;
        self.chr_set_weapon(ctx.config, i, w);
    }

    /// `ReleaseHook`.
    pub(crate) fn chr_release_hook(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        self.core_set_hooked_player(ctx, i, -1);
        let c = self.chr_mut(i);
        c.core.hook_state = HOOK_RETRACTED;
        c.core.triggered_events |= COREEVENT_HOOK_RETRACT;
    }

    /// `ResetHook`.
    pub fn chr_reset_hook(&mut self, ctx: &mut WorldCtx<'_>, id: EntityId) {
        self.chr_release_hook(ctx, id.0);
        let c = self.chr_mut(id.0);
        c.core.hook_pos = c.core.pos;
    }

    /// `ResetInput`.
    fn chr_reset_input(&mut self, i: usize) {
        let c = self.chr_mut(i);
        c.input.direction = 0;
        // simulate releasing the fire button
        if c.input.fire & 1 != 0 {
            c.input.fire = c.input.fire.wrapping_add(1);
        }
        c.input.fire &= INPUT_STATE_MASK;
        c.input.jump = 0;
        c.latest_input = c.input;
        c.latest_prev_input = c.input;
    }

    /// `AntiPingInterference`.
    pub(crate) fn chr_anti_ping_interference(
        &mut self,
        config: &GameConfig,
        i: usize,
        client_id: i32,
        disallow_reset: bool,
        has_to_be_unfrozen: bool,
    ) {
        let me = self.chr(i);
        if has_to_be_unfrozen && me.freeze_time != 0 {
            return;
        }
        let allow_enable_prediction = me.is_local || me.interfering;
        let Some(o) = self.char_idx(client_id) else {
            return;
        };
        let other = self.chr_mut(o);
        if !allow_enable_prediction && !disallow_reset {
            // disable antiping on players if a non-predicted player interacts with them
            if other.freeze_time == 0 || config.cl_antiping_players != 3 {
                other.interfering = false;
            }
        } else if allow_enable_prediction {
            other.interfering = true;
        }
    }

    fn apply_anti_ping(&mut self, config: &GameConfig, i: usize, pending: Vec<(i32, bool)>) {
        for (client_id, disallow_reset) in pending {
            self.chr_anti_ping_interference(config, i, client_id, disallow_reset, true);
        }
    }

    // ---------------------------------------------------------------------
    // input

    /// `OnPredictedInput`.
    pub fn on_predicted_input(&mut self, id: EntityId, new_input: &NetObjPlayerInput) {
        let bug = self.world_config.bug_ddrace_input;
        let c = self.chr_mut(id.0);
        // skip the input if chat is active
        if !bug && new_input.player_flags & PLAYERFLAG_CHATTING != 0 {
            // save the reset input
            c.saved_input = c.input;
            return;
        }

        // copy new input
        let prev_target_x = c.input.target_x;
        let prev_target_y = c.input.target_y;
        c.input = *new_input;

        // reset target due to spectator mode input not being in aim space
        if new_input.player_flags & PLAYERFLAG_SPEC_CAM != 0 {
            c.input.target_x = prev_target_x;
            c.input.target_y = prev_target_y;
        }

        // it is not allowed to aim in the center
        if c.input.target_x == 0 && c.input.target_y == 0 {
            c.input.target_y = -1;
        }

        c.saved_input = c.input;
    }

    /// `OnDirectInput`.
    pub fn on_direct_input(
        &mut self,
        ctx: &mut WorldCtx<'_>,
        id: EntityId,
        new_input: &NetObjPlayerInput,
    ) {
        let i = id.0;
        // skip the input if chat is active
        if !self.world_config.bug_ddrace_input && new_input.player_flags & PLAYERFLAG_CHATTING != 0
        {
            // reset input
            self.chr_reset_input(i);
            // mods that do not allow inputs to be held while chatting also do not allow to hold hook
            self.chr_mut(i).input.hook = 0;
            return;
        }

        let c = self.chr_mut(i);
        c.num_inputs = c.num_inputs.wrapping_add(1);
        c.latest_prev_input = c.latest_input;
        c.latest_input = *new_input;

        // reset target due to spectator mode input not being in aim space
        if new_input.player_flags & PLAYERFLAG_SPEC_CAM != 0 {
            c.latest_input.target_x = c.latest_prev_input.target_x;
            c.latest_input.target_y = c.latest_prev_input.target_y;
        }

        // it is not allowed to aim in the center
        if c.latest_input.target_x == 0 && c.latest_input.target_y == 0 {
            c.latest_input.target_y = -1;
        }

        if c.num_inputs > 1 && self.chr_team(i) != TEAM_SPECTATORS {
            self.chr_handle_weapon_switch(ctx, i);
            self.chr_fire_weapon(ctx, i);
        }

        let c = self.chr_mut(i);
        c.latest_prev_input = c.latest_input;
    }

    // ---------------------------------------------------------------------
    // weapons

    /// `HandleJetpack`.
    fn chr_handle_jetpack(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        let c = self.chr(i);
        if c.num_inputs < 2 {
            return;
        }
        let active = c.core.active_weapon;
        if active < 0 {
            return;
        }

        let direction = normalize(Vec2::new(
            c.latest_input.target_x as f32,
            c.latest_input.target_y as f32,
        ));

        let mut full_auto = false;
        if active == WEAPON_GRENADE || active == WEAPON_SHOTGUN || active == WEAPON_LASER {
            full_auto = true;
        }
        if c.core.jetpack && active == WEAPON_GUN {
            full_auto = true;
        }

        // check if we gonna fire
        let mut will_fire = false;
        if count_input(c.latest_prev_input.fire, c.latest_input.fire).presses != 0 {
            will_fire = true;
        }
        if full_auto && (c.latest_input.fire & 1) != 0 && c.core.weapons[active as usize].ammo != 0
        {
            will_fire = true;
        }
        if !will_fire {
            return;
        }

        // check for ammo
        if c.core.weapons[active as usize].ammo == 0 || c.freeze_time != 0 {
            return;
        }

        if active == WEAPON_GUN && c.core.jetpack {
            let strength = c.tuning(ctx).jetpack_strength.get();
            let cid = self.cid(i);
            self.chr_take_damage(
                i,
                direction * -1.0 * (strength / 100.0 / 6.11),
                0,
                cid,
                active,
            );
        }
    }

    /// `HandleNinja`.
    fn chr_handle_ninja(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        if self.chr(i).core.active_weapon != WEAPON_NINJA {
            return;
        }
        let ninja = &DATA.weapons.ninja;
        let tick = self.game_tick;
        let speed = self.game_tick_speed();
        if tick.wrapping_sub(self.chr(i).core.ninja.activation_tick)
            > (ninja.duration * speed / 1000)
        {
            // time's up, return
            self.chr_remove_ninja(ctx, i);
            return;
        }

        // force ninja Weapon
        self.chr_set_weapon(ctx.config, i, WEAPON_NINJA);

        let c = self.chr_mut(i);
        c.core.ninja.current_move_time = c.core.ninja.current_move_time.wrapping_sub(1);

        if c.core.ninja.current_move_time == 0 {
            // reset velocity
            c.core.vel = c.core.ninja.activation_dir * c.core.ninja.old_vel_amount as f32;
        }

        if c.core.ninja.current_move_time > 0 {
            // Set velocity
            c.core.vel = c.core.ninja.activation_dir * ninja.velocity as f32;
            let t = *c.tuning(ctx);
            let old_pos = self.base(i).pos;
            let prox = self.base(i).proximity_radius;
            let c = self.chr_mut(i);
            ctx.collision.move_box(
                &mut c.core.pos,
                &mut c.core.vel,
                Vec2::new(prox, prox),
                Vec2::new(t.ground_elasticity_x.get(), t.ground_elasticity_y.get()),
                None,
            );

            // reset velocity so the client doesn't predict stuff
            c.core.vel = Vec2::new(0.0, 0.0);

            // check if we Hit anything along the way
            let radius = prox * 2.0;
            let ents = self.find_entities(old_pos, radius, MAX_CLIENTS as usize, ENTTYPE_CHARACTER);

            // check that we're not in solo part
            let cid = self.cid(i);
            if self.teams.get_solo(cid) {
                return;
            }

            for e in ents {
                if e.0 == i {
                    continue;
                }
                // Don't hit players in other teams
                if self.chr_team(i) != self.chr_team(e.0) {
                    continue;
                }
                let client_id = self.cid(e.0);
                // Don't hit players in solo parts
                if self.teams.get_solo(client_id) {
                    continue;
                }
                // make sure we haven't Hit this object before
                if self.chr(i).ninja_hit_clients & (1u128 << client_id) != 0 {
                    continue;
                }
                // check so we are sufficiently close
                let target_pos = self.base(e.0).pos;
                if distance(target_pos, self.base(i).pos) > radius {
                    continue;
                }

                // Hit a player, give them damage and stuffs...
                self.create_predicted_sound(ctx.config, target_pos, SOUND_NINJA_HIT, cid);
                // set their velocity to fast upward (for now)
                self.chr_mut(i).ninja_hit_clients |= 1u128 << client_id;

                self.chr_take_damage(
                    e.0,
                    Vec2::new(0.0, -10.0),
                    ninja.base.damage,
                    cid,
                    WEAPON_NINJA,
                );
            }
        }
    }

    /// `DoWeaponSwitch`.
    fn chr_do_weapon_switch(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        let c = self.chr(i);
        // make sure we can switch
        if c.reload_timer != 0 || c.queued_weapon == -1 {
            return;
        }
        if c.core.weapons[WEAPON_NINJA as usize].got
            || !c.core.weapons[c.queued_weapon as usize].got
        {
            return;
        }
        // switch Weapon
        let q = c.queued_weapon;
        self.chr_set_weapon(ctx.config, i, q);
    }

    /// `HandleWeaponSwitch`.
    fn chr_handle_weapon_switch(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        let c = self.chr(i);
        if c.num_inputs < 2 {
            return;
        }

        let mut wanted_weapon = c.core.active_weapon;
        if c.queued_weapon != -1 {
            wanted_weapon = c.queued_weapon;
        }

        let anything = c.core.weapons[..(NUM_WEAPONS - 1) as usize]
            .iter()
            .any(|w| w.got);
        if !anything {
            return;
        }
        // select Weapon
        let mut next =
            count_input(c.latest_prev_input.next_weapon, c.latest_input.next_weapon).presses;
        let mut prev =
            count_input(c.latest_prev_input.prev_weapon, c.latest_input.prev_weapon).presses;

        if next < 128 {
            // make sure we only try sane stuff
            while next != 0 {
                // Next Weapon selection
                wanted_weapon = (wanted_weapon + 1) % NUM_WEAPONS;
                if c.core.weapons[wanted_weapon as usize].got {
                    next -= 1;
                }
            }
        }

        if prev < 128 {
            // make sure we only try sane stuff
            while prev != 0 {
                // Prev Weapon selection
                wanted_weapon = if wanted_weapon - 1 < 0 {
                    NUM_WEAPONS - 1
                } else {
                    wanted_weapon - 1
                };
                if c.core.weapons[wanted_weapon as usize].got {
                    prev -= 1;
                }
            }
        }

        // Direct Weapon selection
        if c.latest_input.wanted_weapon != 0 {
            wanted_weapon = c.input.wanted_weapon.wrapping_sub(1);
        }

        // check for insane values
        if (0..NUM_WEAPONS).contains(&wanted_weapon)
            && wanted_weapon != c.core.active_weapon
            && c.core.weapons[wanted_weapon as usize].got
        {
            self.chr_mut(i).queued_weapon = wanted_weapon;
        }

        self.chr_do_weapon_switch(ctx, i);
    }

    /// `FireWeapon`.
    fn chr_fire_weapon(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        if self.chr(i).num_inputs < 2 {
            return;
        }
        if !self.world_config.predict_weapons {
            return;
        }
        if self.chr(i).reload_timer != 0 {
            return;
        }

        self.chr_do_weapon_switch(ctx, i);
        let c = self.chr(i);
        let direction = normalize(Vec2::new(
            c.latest_input.target_x as f32,
            c.latest_input.target_y as f32,
        ));
        let active = c.core.active_weapon;

        let mut full_auto = false;
        if active == WEAPON_GRENADE || active == WEAPON_SHOTGUN || active == WEAPON_LASER {
            full_auto = true;
        }
        if c.core.jetpack && active == WEAPON_GUN {
            full_auto = true;
        }
        if c.frozen_last_tick {
            full_auto = true;
        }

        // don't fire hammer when player is deep and sv_deepfly is disabled
        if ctx.config.sv_deepfly == 0 && active == WEAPON_HAMMER && c.core.deep_frozen {
            return;
        }

        // check if we gonna fire
        let mut will_fire = false;
        if count_input(c.latest_prev_input.fire, c.latest_input.fire).presses != 0 {
            will_fire = true;
        }
        if full_auto
            && (c.latest_input.fire & 1) != 0
            && active >= 0
            && c.core.weapons[active as usize].ammo != 0
        {
            will_fire = true;
        }
        if !will_fire {
            return;
        }

        let cid = self.cid(i);
        let pos = self.base(i).pos;
        let speed = self.game_tick_speed();

        if c.freeze_time != 0 {
            // Timer stuff to avoid shrieking orchestra caused by unfreeze-plasma
            if c.pain_sound_timer <= 0 && c.latest_prev_input.fire & 1 == 0 {
                self.chr_mut(i).pain_sound_timer = speed;
                self.create_predicted_sound(ctx.config, pos, SOUND_PLAYER_PAIN_LONG, cid);
            }
            return;
        }

        // check for ammo
        if active < 0 || c.core.weapons[active as usize].ammo == 0 || c.freeze_time != 0 {
            return;
        }

        let prox = self.base(i).proximity_radius;
        let proj_start_pos = pos + direction * prox * 0.75;
        let t = *c.tuning(ctx);

        match active {
            WEAPON_HAMMER => {
                if !self.chr(i).core.hammer_hit_disabled {
                    self.create_predicted_sound(ctx.config, pos, SOUND_HAMMER_FIRE, cid);

                    let mut hits = 0;
                    let ents = self.find_entities(
                        proj_start_pos,
                        prox * 0.5,
                        MAX_CLIENTS as usize,
                        ENTTYPE_CHARACTER,
                    );
                    for e in ents {
                        let target = e.0;
                        let target_cid = self.cid(target);
                        if target == i || !self.chr_can_collide(i, target_cid) {
                            continue;
                        }
                        let target_pos = self.base(target).pos;

                        // set their velocity to fast upward (for now)
                        if length(target_pos - proj_start_pos) > 0.0 {
                            self.create_predicted_hammer_hit_event(
                                ctx.config,
                                target_pos - normalize(target_pos - proj_start_pos) * prox * 0.5,
                                cid,
                            );
                        } else {
                            self.create_predicted_hammer_hit_event(ctx.config, proj_start_pos, cid);
                        }

                        let dir = if length(target_pos - pos) > 0.0 {
                            normalize(target_pos - pos)
                        } else {
                            Vec2::new(0.0, -1.0)
                        };

                        let strength = t.hammer_strength.get();
                        let tc = self.chr(target);
                        let mut temp = tc.core.vel + normalize(dir + Vec2::new(0.0, -1.1)) * 10.0;
                        temp = clamp_vel(tc.move_restrictions, temp);
                        temp -= tc.core.vel;

                        let mut force = Vec2::new(0.0, -1.0) + temp;

                        if self.world_config.is_fng {
                            if self.chr(i).game_team == tc.game_team
                                && tc.last_snap_weapon == WEAPON_NINJA
                            {
                                // melt hammer
                                force.x *= 50.0 * 0.01;
                                force.y *= 50.0 * 0.01;
                            } else {
                                force.x *= 320.0 * 0.01;
                                force.y *= 120.0 * 0.01;
                            }
                        } else {
                            force *= strength;
                        }

                        self.chr_take_damage(
                            target,
                            force,
                            DATA.weapons.hammer.base.damage,
                            cid,
                            active,
                        );
                        self.chr_unfreeze(target);

                        hits += 1;

                        self.chr_anti_ping_interference(ctx.config, i, target_cid, false, false);
                    }

                    // if we Hit anything, we have to wait for the reload
                    if hits != 0 {
                        let fire_delay = t.hammer_hit_fire_delay.get();
                        self.chr_mut(i).reload_timer = (fire_delay * speed as f32 / 1000.0) as i32;
                    }
                }
            }
            WEAPON_GUN => {
                if !self.chr(i).core.jetpack {
                    let lifetime = (speed as f32 * t.gun_lifetime.get()) as i32;
                    self.projectile_spawn(
                        ctx,
                        WEAPON_GUN,
                        cid,
                        proj_start_pos,
                        direction,
                        lifetime,
                        false,
                        false,
                        0,
                        -1,
                        0,
                    );
                    self.create_predicted_sound(ctx.config, pos, SOUND_GUN_FIRE, cid);
                }
            }
            WEAPON_SHOTGUN => {
                if self.world_config.is_vanilla {
                    let shot_spread = 2;
                    for s in -shot_spread..=shot_spread {
                        const SPREADING: [f32; 5] = [-0.185, -0.070, 0.0, 0.070, 0.185];
                        let mut a = angle(direction);
                        a += SPREADING[(s + 2) as usize];
                        let v = 1.0 - (absolute_i32(s) as f32 / shot_spread as f32);
                        let speed_f = mix_f32(ctx.tuning[0].shotgun_speeddiff.get(), 1.0, v);
                        let span = (speed as f32 * ctx.tuning[0].shotgun_lifetime.get()) as i32;
                        self.projectile_spawn(
                            ctx,
                            WEAPON_SHOTGUN,
                            cid,
                            proj_start_pos,
                            direction_from_angle(a) * speed_f,
                            span,
                            false,
                            false,
                            -1,
                            0,
                            0,
                        );
                    }
                } else if self.world_config.is_ddrace {
                    let laser_reach = t.laser_reach.get();
                    self.laser_spawn(ctx, pos, direction, laser_reach, cid, WEAPON_SHOTGUN);
                }
                self.create_predicted_sound(ctx.config, pos, SOUND_SHOTGUN_FIRE, cid);
            }
            WEAPON_GRENADE => {
                let lifetime = (speed as f32 * t.grenade_lifetime.get()) as i32;
                self.projectile_spawn(
                    ctx,
                    WEAPON_GRENADE,
                    cid,
                    proj_start_pos,
                    direction,
                    lifetime,
                    false,
                    true,
                    SOUND_GRENADE_EXPLODE,
                    0,
                    0,
                );
                self.create_predicted_sound(ctx.config, pos, SOUND_GRENADE_FIRE, cid);
            }
            WEAPON_LASER => {
                let laser_reach = t.laser_reach.get();
                self.laser_spawn(ctx, pos, direction, laser_reach, cid, WEAPON_LASER);
                self.create_predicted_sound(ctx.config, pos, SOUND_LASER_FIRE, cid);
            }
            WEAPON_NINJA => {
                let c = self.chr_mut(i);
                // reset Hit objects
                c.ninja_hit_clients = 0;
                c.core.ninja.activation_dir = direction;
                c.core.ninja.current_move_time = DATA.weapons.ninja.movetime * speed / 1000;
                // clamp to prevent massive MoveBox calculation lag with SG bug
                c.core.ninja.old_vel_amount = clamp_f32(length(c.core.vel), 0.0, 6000.0) as i32;
                self.create_predicted_sound(ctx.config, pos, SOUND_NINJA_FIRE, cid);
            }
            _ => {}
        }

        let tick = self.game_tick;
        let c = self.chr_mut(i);
        c.attack_tick = tick;

        // -1 is no weapon, handled here so pain sound still plays when firing in freeze
        let active = c.core.active_weapon;
        if c.reload_timer == 0 && active != -1 {
            c.reload_timer = (c.tuning(ctx).weapon_fire_delay(active) * speed as f32) as i32;
        }
    }

    /// `HandleWeapons`.
    fn chr_handle_weapons(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        // ninja
        self.chr_handle_ninja(ctx, i);
        self.chr_handle_jetpack(ctx, i);

        let c = self.chr_mut(i);
        if c.pain_sound_timer > 0 {
            c.pain_sound_timer -= 1;
        }

        // check reload timer
        if c.reload_timer != 0 {
            c.reload_timer = c.reload_timer.wrapping_sub(1);
            return;
        }

        // fire Weapon, if wanted
        self.chr_fire_weapon(ctx, i);
    }

    // ---------------------------------------------------------------------
    // tick

    /// `PreTick`.
    pub(crate) fn chr_pre_tick(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        self.chr_ddrace_tick(ctx, i);

        let c = self.chr_mut(i);
        c.core.input = c.input;
        let deferred = !self.world_config.no_weak_hook_and_bounce;
        let ((), pending) = self.with_core(ctx.collision, i, |env, me| match me {
            CoreRef::Slot(s) => slot::tick(env, s, true, deferred),
            CoreRef::Ext(c) => c.tick(env, true, deferred),
        });
        self.apply_anti_ping(ctx.config, i, pending);
    }

    /// `Tick`.
    pub(crate) fn chr_tick(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        if self.world_config.no_weak_hook_and_bounce {
            let ((), pending) = self.with_core(ctx.collision, i, |env, me| match me {
                CoreRef::Slot(s) => slot::tick_deferred(env, s),
                CoreRef::Ext(c) => c.tick_deferred(env),
            });
            self.apply_anti_ping(ctx.config, i, pending);
        } else {
            self.chr_pre_tick(ctx, i);
        }

        // handle Weapons
        self.chr_handle_weapons(ctx, i);

        self.chr_ddrace_post_core_tick(ctx, i);

        let c = self.chr_mut(i);
        // antiping
        if c.interfering {
            // Disable dynamic interaction based antiping when player moved or hooked a wall
            if (c.freeze_time == 0 || ctx.config.cl_antiping_players != 3)
                && (c.input.direction != c.prev_input.direction
                    || c.input.jump != c.prev_input.jump
                    || c.core.triggered_events & COREEVENT_HOOK_ATTACH_GROUND != 0)
            {
                c.interfering = false;
            }
        }

        // Previnput
        c.prev_input = c.input;

        c.prev_prev_pos = c.prev_pos;
        c.prev_pos = c.core.pos;
    }

    /// `TickDeferred`.
    pub(crate) fn chr_tick_deferred(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        let ((), _pending) = self.with_core(ctx.collision, i, |env, me| match me {
            CoreRef::Slot(s) => slot::move_(env, s),
            CoreRef::Ext(c) => c.move_(env),
        });
        let c = self.chr_mut(i);
        c.core.quantize();
        let pos = c.core.pos;
        self.base_mut(i).pos = pos;
    }

    // ---------------------------------------------------------------------
    // DDRace tiles

    /// `HandleSkippableTiles`.
    fn chr_handle_skippable_tiles(&mut self, ctx: &mut WorldCtx<'_>, i: usize, index: i32) {
        if index < 0 {
            return;
        }
        let col = &*ctx.collision;
        // handle speedup tiles
        if !col.is_speedup(index) {
            return;
        }
        let (direction, force, mut max_speed, type_) =
            col.get_speedup(index).expect("speedup tile without layer");
        let c = self.chr_mut(i);
        let mut temp_vel = c.core.vel;

        if type_ == TILE_SPEED_BOOST_OLD {
            if force == 255 && max_speed != 0 {
                c.core.vel = direction * (max_speed / 5) as f32;
            } else {
                if max_speed > 0 && max_speed < 5 {
                    max_speed = 5;
                }
                if max_speed > 0 {
                    let half_turn = 2.0 * 1.0f32.asin();
                    let mut speeder_angle = if direction.x > 0.0000001 {
                        -(direction.y / direction.x).atan()
                    } else if direction.x < 0.0000001 {
                        (direction.y / direction.x).atan() + half_turn
                    } else if direction.y > 0.0000001 {
                        1.0f32.asin()
                    } else {
                        (-1.0f32).asin()
                    };
                    if speeder_angle < 0.0 {
                        speeder_angle += 4.0 * 1.0f32.asin();
                    }

                    let mut tee_angle = if temp_vel.x > 0.0000001 {
                        -(temp_vel.y / temp_vel.x).atan()
                    } else if temp_vel.x < 0.0000001 {
                        (temp_vel.y / temp_vel.x).atan() + half_turn
                    } else if temp_vel.y > 0.0000001 {
                        1.0f32.asin()
                    } else {
                        (-1.0f32).asin()
                    };
                    if tee_angle < 0.0 {
                        tee_angle += 4.0 * 1.0f32.asin();
                    }

                    // std::pow(float, int) and std::sqrt run in double here
                    let (vx, vy) = (temp_vel.x as f64, temp_vel.y as f64);
                    let tee_speed = (vx * vx + vy * vy).sqrt() as f32;

                    let diff_angle = speeder_angle - tee_angle;
                    let speed_left = max_speed as f32 / 5.0 - diff_angle.cos() * tee_speed;
                    // A tee at rest takes its angle from atan(0/0), leaving SpeedLeft NaN,
                    // which converts to INT_MIN. That has no absolute value.
                    let speed_left_int = round_truncate(speed_left);
                    let exceeds =
                        speed_left_int != i32::MIN && absolute_i32(speed_left_int) > force;
                    if exceeds && speed_left > 0.0000001 {
                        temp_vel += direction * force as f32;
                    } else if exceeds {
                        temp_vel += direction * -force as f32;
                    } else {
                        temp_vel += direction * speed_left;
                    }
                } else {
                    temp_vel += direction * force as f32;
                }

                c.core.vel = clamp_vel(c.move_restrictions, temp_vel);
            }
        } else if type_ == TILE_SPEED_BOOST {
            const MAX_SPEED_SCALE: f32 = 5.0;
            let t = *c.tuning(ctx);
            if max_speed == 0 {
                // `log` resolves to the double overload here
                let max_ramp_speed = (t.velramp_range.get() as f64
                    / (50.0 * (max_f32(t.velramp_curvature.get(), 1.01) as f64).ln()))
                    as f32;
                max_speed = (max_f32(max_ramp_speed, t.velramp_start.get() / 50.0)
                    * MAX_SPEED_SCALE) as i32;
            }

            // (signed) length of projection
            let current_directional_speed = dot(direction, c.core.vel);
            let temp_max_speed = max_speed as f32 / MAX_SPEED_SCALE;
            if current_directional_speed + force as f32 > temp_max_speed {
                temp_vel += direction * (temp_max_speed - current_directional_speed);
            } else {
                temp_vel += direction * force as f32;
            }
            c.core.vel = clamp_vel(c.move_restrictions, temp_vel);
        }
    }

    /// `HandleTiles`.
    fn chr_handle_tiles(&mut self, ctx: &mut WorldCtx<'_>, i: usize, index: i32) {
        let col = &*ctx.collision;
        let map_index = index;
        let team = self.chr_team(i);
        let team_super = self.teams.team_super();
        let pos = self.base(i).pos;
        let mr = {
            let switchers = &self.core.switchers;
            let cb = |number: u8| -> bool {
                !switchers.is_empty()
                    && team != team_super
                    && switchers[number as usize].status[team as usize]
            };
            col.get_move_restrictions(Some(&cb), pos, 18.0, map_index)
        };
        let predict_tiles = self.world_config.predict_tiles;
        let c = self.chr_mut(i);
        c.tile_index = col.get_tile_index(map_index);
        c.tile_f_index = col.get_front_tile_index(map_index);
        c.move_restrictions = mr;

        if !predict_tiles {
            return;
        }

        if index < 0 {
            c.last_refill_jumps = false;
            return;
        }

        let tele_checkpoint = col.is_tele_checkpoint(map_index);
        if tele_checkpoint != 0 {
            c.tele_checkpoint = tele_checkpoint;
        }

        let (ti, tf) = (c.tile_index, c.tile_f_index);
        let is = |t: i32| ti == t || tf == t;

        // freeze
        if is(TILE_FREEZE) && !c.core.super_ && !c.core.invincible && !c.core.deep_frozen {
            self.chr_freeze_default(ctx.config, i);
        } else if is(TILE_UNFREEZE) && !c.core.deep_frozen {
            self.chr_unfreeze(i);
        }
        let c = self.chr_mut(i);
        let core = &mut c.core;

        // deep freeze
        if is(TILE_DFREEZE) && !core.super_ && !core.invincible && !core.deep_frozen {
            core.deep_frozen = true;
        } else if is(TILE_DUNFREEZE) && !core.super_ && !core.invincible && core.deep_frozen {
            core.deep_frozen = false;
        }

        // live freeze
        if is(TILE_LFREEZE) && !core.super_ && !core.invincible {
            core.live_frozen = true;
        } else if is(TILE_LUNFREEZE) && !core.super_ && !core.invincible {
            core.live_frozen = false;
        }

        // endless hook
        if is(TILE_EHOOK_ENABLE) && !core.endless_hook {
            core.endless_hook = true;
        } else if is(TILE_EHOOK_DISABLE) && core.endless_hook {
            core.endless_hook = false;
        }

        // hit others
        if is(TILE_HIT_DISABLE)
            && (!core.hammer_hit_disabled
                || !core.shotgun_hit_disabled
                || !core.grenade_hit_disabled
                || !core.laser_hit_disabled)
        {
            core.hammer_hit_disabled = true;
            core.shotgun_hit_disabled = true;
            core.grenade_hit_disabled = true;
            core.laser_hit_disabled = true;
        } else if is(TILE_HIT_ENABLE)
            && (core.hammer_hit_disabled
                || core.shotgun_hit_disabled
                || core.grenade_hit_disabled
                || core.laser_hit_disabled)
        {
            core.shotgun_hit_disabled = false;
            core.grenade_hit_disabled = false;
            core.hammer_hit_disabled = false;
            core.laser_hit_disabled = false;
        }

        // collide with others
        if is(TILE_NPC_DISABLE) && !core.collision_disabled {
            core.collision_disabled = true;
        } else if is(TILE_NPC_ENABLE) && core.collision_disabled {
            core.collision_disabled = false;
        }

        // hook others
        if is(TILE_NPH_DISABLE) && !core.hook_hit_disabled {
            core.hook_hit_disabled = true;
        } else if is(TILE_NPH_ENABLE) && core.hook_hit_disabled {
            core.hook_hit_disabled = false;
        }

        // unlimited air jumps
        if is(TILE_UNLIMITED_JUMPS_ENABLE) && !core.endless_jump {
            core.endless_jump = true;
        } else if is(TILE_UNLIMITED_JUMPS_DISABLE) && core.endless_jump {
            core.endless_jump = false;
        }

        // walljump
        if is(TILE_WALLJUMP) && core.vel.y > 0.0 && core.colliding != 0 && core.left_wall {
            core.left_wall = false;
            core.jumped_total = if core.jumps >= 2 { core.jumps - 2 } else { 0 };
            core.jumped = 1;
        }

        // jetpack gun
        if is(TILE_JETPACK_ENABLE) && !core.jetpack {
            core.jetpack = true;
        } else if is(TILE_JETPACK_DISABLE) && core.jetpack {
            core.jetpack = false;
        }

        // solo part
        let cid = self.cid(i);
        if is(TILE_SOLO_ENABLE) && !self.teams.get_solo(cid) {
            self.chr_set_solo(i, true);
        } else if is(TILE_SOLO_DISABLE) && self.teams.get_solo(cid) {
            self.chr_set_solo(i, false);
        }

        let c = self.chr_mut(i);
        // refill jumps
        if is(TILE_REFILL_JUMPS) && !c.last_refill_jumps {
            c.core.jumped_total = 0;
            c.core.jumped = 0;
            c.last_refill_jumps = true;
        }
        if ti != TILE_REFILL_JUMPS && tf != TILE_REFILL_JUMPS {
            c.last_refill_jumps = false;
        }

        let core = &mut c.core;
        // Teleport gun
        if is(TILE_TELE_GUN_ENABLE) && !core.has_telegun_gun {
            core.has_telegun_gun = true;
        } else if is(TILE_TELE_GUN_DISABLE) && core.has_telegun_gun {
            core.has_telegun_gun = false;
        }

        if is(TILE_TELE_GRENADE_ENABLE) && !core.has_telegun_grenade {
            core.has_telegun_grenade = true;
        } else if is(TILE_TELE_GRENADE_DISABLE) && core.has_telegun_grenade {
            core.has_telegun_grenade = false;
        }

        if is(TILE_TELE_LASER_ENABLE) && !core.has_telegun_laser {
            core.has_telegun_laser = true;
        } else if is(TILE_TELE_LASER_DISABLE) && core.has_telegun_laser {
            core.has_telegun_laser = false;
        }

        // stopper
        if c.core.vel.y > 0.0 && (c.move_restrictions & CANTMOVE_DOWN) != 0 {
            c.core.jumped = 0;
            c.core.jumped_total = 0;
        }
        c.core.vel = clamp_vel(c.move_restrictions, c.core.vel);

        // handle switch tiles
        let switch_type = col.get_switch_type(map_index);
        let switch_number = col.get_switch_number(map_index);
        let switch_delay = col.get_switch_delay(map_index);
        let tick = self.game_tick;
        let speed = self.game_tick_speed();
        let team = self.chr_team(i);
        let not_super = team != self.teams.team_super();
        let tu = team as usize;
        let sn = switch_number as usize;
        let invincible = self.chr(i).core.invincible;
        if switch_type == TILE_SWITCHOPEN && not_super && switch_number > 0 {
            let sw = &mut self.core.switchers[sn];
            sw.status[tu] = true;
            sw.end_tick[tu] = 0;
            sw.type_[tu] = TILE_SWITCHOPEN;
            sw.last_update_tick[tu] = tick;
        } else if switch_type == TILE_SWITCHTIMEDOPEN && not_super && switch_number > 0 {
            let sw = &mut self.core.switchers[sn];
            sw.status[tu] = true;
            sw.end_tick[tu] = tick
                .wrapping_add(1)
                .wrapping_add(switch_delay.wrapping_mul(speed));
            sw.type_[tu] = TILE_SWITCHTIMEDOPEN;
            sw.last_update_tick[tu] = tick;
        } else if switch_type == TILE_SWITCHTIMEDCLOSE && not_super && switch_number > 0 {
            let sw = &mut self.core.switchers[sn];
            sw.status[tu] = false;
            sw.end_tick[tu] = tick
                .wrapping_add(1)
                .wrapping_add(switch_delay.wrapping_mul(speed));
            sw.type_[tu] = TILE_SWITCHTIMEDCLOSE;
            sw.last_update_tick[tu] = tick;
        } else if switch_type == TILE_SWITCHCLOSE && not_super && switch_number > 0 {
            let sw = &mut self.core.switchers[sn];
            sw.status[tu] = false;
            sw.end_tick[tu] = 0;
            sw.type_[tu] = TILE_SWITCHCLOSE;
            sw.last_update_tick[tu] = tick;
        } else if switch_type == TILE_FREEZE && not_super && !invincible {
            if switch_number == 0 || self.core.switchers[sn].status[tu] {
                self.chr_freeze(i, switch_delay);
            }
        } else if switch_type == TILE_DFREEZE && not_super && !invincible {
            if switch_number == 0 || self.core.switchers[sn].status[tu] {
                self.chr_mut(i).core.deep_frozen = true;
            }
        } else if switch_type == TILE_DUNFREEZE && not_super && !invincible {
            if switch_number == 0 || self.core.switchers[sn].status[tu] {
                self.chr_mut(i).core.deep_frozen = false;
            }
        } else if switch_type == TILE_LFREEZE && not_super && !invincible {
            if switch_number == 0 || self.core.switchers[sn].status[tu] {
                self.chr_mut(i).core.live_frozen = true;
            }
        } else if switch_type == TILE_LUNFREEZE && not_super && !invincible {
            if switch_number == 0 || self.core.switchers[sn].status[tu] {
                self.chr_mut(i).core.live_frozen = false;
            }
        } else {
            let core = &mut self.chr_mut(i).core;
            if switch_type == TILE_HIT_ENABLE
                && core.hammer_hit_disabled
                && switch_delay == WEAPON_HAMMER
            {
                core.hammer_hit_disabled = false;
            } else if switch_type == TILE_HIT_DISABLE
                && !core.hammer_hit_disabled
                && switch_delay == WEAPON_HAMMER
            {
                core.hammer_hit_disabled = true;
            } else if switch_type == TILE_HIT_ENABLE
                && core.shotgun_hit_disabled
                && switch_delay == WEAPON_SHOTGUN
            {
                core.shotgun_hit_disabled = false;
            } else if switch_type == TILE_HIT_DISABLE
                && !core.shotgun_hit_disabled
                && switch_delay == WEAPON_SHOTGUN
            {
                core.shotgun_hit_disabled = true;
            } else if switch_type == TILE_HIT_ENABLE
                && core.grenade_hit_disabled
                && switch_delay == WEAPON_GRENADE
            {
                core.grenade_hit_disabled = false;
            } else if switch_type == TILE_HIT_DISABLE
                && !core.grenade_hit_disabled
                && switch_delay == WEAPON_GRENADE
            {
                core.grenade_hit_disabled = true;
            } else if switch_type == TILE_HIT_ENABLE
                && core.laser_hit_disabled
                && switch_delay == WEAPON_LASER
            {
                core.laser_hit_disabled = false;
            } else if switch_type == TILE_HIT_DISABLE
                && !core.laser_hit_disabled
                && switch_delay == WEAPON_LASER
            {
                core.laser_hit_disabled = true;
            } else if switch_type == TILE_JUMP {
                let mut new_jumps = switch_delay;
                if new_jumps == 255 {
                    new_jumps = -1;
                }
                if new_jumps != core.jumps {
                    core.jumps = new_jumps;
                }
            }
        }
    }

    /// `HandleTuneLayer`.
    fn chr_handle_tune_layer(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        let col = &*ctx.collision;
        let current_index = col.get_map_index(self.base(i).pos);
        let zone = if self.world_config.use_tune_zones {
            col.is_tune(current_index)
        } else {
            0
        };
        self.chr_set_tune_zone(i, zone);
        let c = self.chr_mut(i);
        c.core.tuning = *c.tuning(ctx);
    }

    /// `DDRaceTick`.
    fn chr_ddrace_tick(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        let c = self.chr_mut(i);
        c.input = c.saved_input;
        if c.core.live_frozen && !c.can_move_in_freeze && !c.core.super_ && !c.core.invincible {
            c.input.direction = 0;
            c.input.jump = 0;
            // Hook and weapons are possible in live freeze
        }
        if c.freeze_time > 0 {
            c.freeze_time -= 1;
            if !c.can_move_in_freeze {
                c.input.direction = 0;
                c.input.jump = 0;
                c.input.hook = 0;
            }
            if c.freeze_time == 1 {
                self.chr_unfreeze(i);
            }
        }

        self.chr_handle_tune_layer(ctx, i);

        // check if the tee is in any type of freeze
        let col = &*ctx.collision;
        let pos = self.base(i).pos;
        let prox = self.base(i).proximity_radius;
        let index = col.get_pure_map_index_v(pos);
        let tiles = [
            col.get_tile_index(index),
            col.get_front_tile_index(index),
            col.get_switch_type(index),
        ];
        let mut in_freeze = tiles.iter().any(|&t| {
            t == TILE_FREEZE || t == TILE_DFREEZE || t == TILE_LFREEZE || t == TILE_DEATH
        });
        let d = prox / 3.0;
        in_freeze |= col.get_collision_at(pos.x + d, pos.y - d) == TILE_DEATH
            || col.get_collision_at(pos.x + d, pos.y + d) == TILE_DEATH
            || col.get_collision_at(pos.x - d, pos.y - d) == TILE_DEATH
            || col.get_collision_at(pos.x - d, pos.y + d) == TILE_DEATH
            || col.get_front_collision_at(pos.x + d, pos.y - d) == TILE_DEATH
            || col.get_front_collision_at(pos.x + d, pos.y + d) == TILE_DEATH
            || col.get_front_collision_at(pos.x - d, pos.y - d) == TILE_DEATH
            || col.get_front_collision_at(pos.x - d, pos.y + d) == TILE_DEATH;
        self.chr_mut(i).core.is_in_freeze = in_freeze;
    }

    /// `DDRacePostCoreTick`.
    fn chr_ddrace_post_core_tick(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        if !self.world_config.predict_ddrace {
            return;
        }

        let c = self.chr_mut(i);
        if c.core.endless_hook {
            c.core.hook_tick = 0;
        }

        c.frozen_last_tick = false;

        if c.core.deep_frozen && !c.core.super_ && !c.core.invincible {
            self.chr_freeze_default(ctx.config, i);
        }

        let core = &mut self.chr_mut(i).core;
        // following jump rules can be overridden by tiles, like Refill Jumps, Stopper and Wall Jump
        if core.jumps == -1 {
            // The player has only one ground jump, so their feet are always dark
            core.jumped |= 2;
        } else if core.jumps == 0 {
            // The player has no jumps at all, so their feet are always dark
            core.jumped |= 2;
        } else if core.jumps == 1 && core.jumped > 0 {
            // If the player has only one jump, each jump is the last one
            core.jumped |= 2;
        } else if core.jumped_total < core.jumps.wrapping_sub(1) && core.jumped > 1 {
            // The player has not yet used up all their jumps, so their feet remain light
            core.jumped = 1;
        }

        if (core.super_ || core.endless_jump) && core.jumped > 1 {
            // Super players and players with infinite jumps always have light feet
            core.jumped = 1;
        }

        let pos = self.base(i).pos;
        let current_index = ctx.collision.get_map_index(pos);
        self.chr_handle_skippable_tiles(ctx, i, current_index);

        // handle Anti-Skip tiles
        let prev_pos = self.chr(i).prev_pos;
        let indices = ctx.collision.get_map_indices(prev_pos, pos, 0);
        if !indices.is_empty() {
            for index in indices {
                self.chr_handle_tiles(ctx, i, index);
            }
        } else {
            self.chr_handle_tiles(ctx, i, current_index);
        }
    }
}

/// `direction(angle)`.
fn direction_from_angle(a: f32) -> Vec2 {
    renet_map::math::direction(a)
}
