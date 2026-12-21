//! The non-character prediction entities: `CProjectile`, `CLaser`,
//! `CPickup`, `CDragger`, `CDoor` and `CPlasma`
//! (`game/client/prediction/entities/*.{h,cpp}`).

use renet_map::mapitems::*;
use renet_protocol::game::*;
use renet_protocol::system::MAX_CLIENTS;

use super::data::{LaserData, PickupData, ProjectileData};
use super::{
    ENTTYPE_CHARACTER, ENTTYPE_DOOR, ENTTYPE_DRAGGER, ENTTYPE_LASER, ENTTYPE_PICKUP,
    ENTTYPE_PLASMA, ENTTYPE_PROJECTILE, Entity, EntityBase, EntityId, EntityKind, GameWorld,
    WorldCtx,
};
use crate::gamecore::{PHYSICAL_SIZE, calc_pos};
use crate::vmath::*;

const MAX: usize = MAX_CLIENTS as usize;

macro_rules! accessor {
    ($get:ident, $get_mut:ident, $variant:ident, $ty:ty) => {
        impl GameWorld {
            pub(crate) fn $get(&self, i: usize) -> &$ty {
                match &self.slab[i].as_ref().expect("deleted entity").kind {
                    EntityKind::$variant(x) => x,
                    _ => panic!(concat!("not a ", stringify!($variant))),
                }
            }
            #[allow(dead_code)]
            pub(crate) fn $get_mut(&mut self, i: usize) -> &mut $ty {
                match &mut self.slab[i].as_mut().expect("deleted entity").kind {
                    EntityKind::$variant(x) => x,
                    _ => panic!(concat!("not a ", stringify!($variant))),
                }
            }
        }
    };
}

accessor!(projectile, projectile_mut, Projectile, Projectile);
accessor!(laser, laser_mut, Laser, Laser);
accessor!(pickup, pickup_mut, Pickup, Pickup);
accessor!(dragger, dragger_mut, Dragger, Dragger);
accessor!(door, door_mut, Door, Door);
accessor!(plasma, plasma_mut, Plasma, Plasma);

fn layer_of(number: i32) -> i32 {
    if number > 0 { LAYER_SWITCH } else { LAYER_GAME }
}

// -------------------------------------------------------------------------
// projectile

/// `CProjectile`.
#[derive(Clone, Debug, Default)]
pub struct Projectile {
    pub direction: Vec2,
    pub life_span: i32,
    pub owner: i32,
    pub type_: i32,
    pub sound_impact: i32,
    /// `m_Force` (never set or read by the prediction).
    pub force: f32,
    pub start_tick: i32,
    pub explosive: bool,
    pub bouncing: i32,
    pub freeze: bool,
    pub tune_zone: i32,
}

impl Projectile {
    /// `CProjectile(pGameWorld, Id, pProj)`.
    pub fn from_data(
        world: &GameWorld,
        ctx: &WorldCtx<'_>,
        id: i32,
        data: &ProjectileData,
    ) -> (EntityBase, Projectile) {
        let mut base = EntityBase::new(ENTTYPE_PROJECTILE, Vec2::new(0.0, 0.0), 0);
        base.pos = data.start_pos;
        let mut p = Projectile {
            direction: data.start_vel,
            ..Projectile::default()
        };
        if data.extra_info {
            p.owner = data.owner;
            p.explosive = data.explosive;
            p.bouncing = data.bouncing;
            p.freeze = data.freeze;
        } else {
            p.owner = -1;
            p.bouncing = 0;
            p.freeze = false;
            p.explosive =
                data.type_ == WEAPON_GRENADE && absolute(1.0 - length(p.direction)) < 0.015;
        }
        p.type_ = data.type_;
        p.start_tick = data.start_tick;
        p.tune_zone = data.tune_zone;

        let speed = world.game_tick_speed();
        let mut lifetime = 20 * speed;
        p.sound_impact = -1;
        let t = &ctx.tuning[p.tune_zone as usize];
        if p.type_ == WEAPON_GRENADE {
            lifetime = (t.grenade_lifetime.get() * speed as f32) as i32;
            p.sound_impact = SOUND_GRENADE_EXPLODE;
        } else if p.type_ == WEAPON_GUN {
            lifetime = (t.gun_lifetime.get() * speed as f32) as i32;
        } else if p.type_ == WEAPON_SHOTGUN && !world.world_config.is_ddrace {
            lifetime = (t.shotgun_lifetime.get() * speed as f32) as i32;
        }
        p.life_span = lifetime.wrapping_sub(world.game_tick.wrapping_sub(p.start_tick));
        base.id = id;
        base.number = data.switch_number;
        base.layer = layer_of(base.number);
        (base, p)
    }

    /// `Match`: `self`/`base` is the snapshot projectile, `other` the existing one.
    pub fn matches(&self, base: &EntityBase, other: &Projectile, other_base: &EntityBase) -> bool {
        if other.type_ != self.type_ {
            return false;
        }
        if other.start_tick != self.start_tick {
            return false;
        }
        if distance(other_base.pos, base.pos) > 2.0 {
            return false;
        }
        if distance(other.direction, self.direction) > 2.0 {
            return false;
        }
        true
    }

    /// `GetData`.
    pub fn data(&self, base: &EntityBase) -> ProjectileData {
        ProjectileData {
            start_pos: base.pos,
            start_vel: self.direction,
            type_: self.type_,
            start_tick: self.start_tick,
            extra_info: true,
            owner: self.owner,
            explosive: self.explosive,
            bouncing: self.bouncing,
            freeze: self.freeze,
            tune_zone: self.tune_zone,
            switch_number: base.number,
        }
    }

    /// `GetPos(Time)`.
    pub fn get_pos(&self, base: &EntityBase, ctx: &WorldCtx<'_>, time: f32) -> Vec2 {
        let t = &ctx.tuning[self.tune_zone as usize];
        let (curvature, speed) = match self.type_ {
            WEAPON_GRENADE => (t.grenade_curvature.get(), t.grenade_speed.get()),
            WEAPON_SHOTGUN => (t.shotgun_curvature.get(), t.shotgun_speed.get()),
            WEAPON_GUN => (t.gun_curvature.get(), t.gun_speed.get()),
            _ => (0.0, 0.0),
        };
        calc_pos(base.pos, self.direction, curvature, speed, time)
    }

    /// `SetBouncing`.
    pub fn set_bouncing(&mut self, value: i32) {
        self.bouncing = value;
    }
}

impl GameWorld {
    /// `new CProjectile(pGameWorld, Type, Owner, Pos, Dir, Span, Freeze, Explosive,
    /// SoundImpact, Layer, Number)`.
    #[allow(clippy::too_many_arguments)]
    pub fn projectile_spawn(
        &mut self,
        ctx: &mut WorldCtx<'_>,
        type_: i32,
        owner: i32,
        pos: Vec2,
        dir: Vec2,
        span: i32,
        freeze: bool,
        explosive: bool,
        sound_impact: i32,
        layer: i32,
        number: i32,
    ) -> EntityId {
        let mut base = EntityBase::new(ENTTYPE_PROJECTILE, Vec2::new(0.0, 0.0), 0);
        base.pos = pos;
        base.layer = layer;
        base.number = number;
        let p = Projectile {
            type_,
            direction: dir,
            life_span: span,
            owner,
            sound_impact,
            start_tick: self.game_tick,
            explosive,
            bouncing: 0,
            freeze,
            tune_zone: if self.world_config.use_tune_zones {
                ctx.collision.is_tune(ctx.collision.get_map_index(pos))
            } else {
                0
            },
            force: 0.0,
        };
        self.add_entity(
            Entity {
                base,
                kind: EntityKind::Projectile(p),
            },
            false,
        )
    }

    /// `CProjectile::Tick`.
    pub(crate) fn projectile_tick(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        let tick = self.game_tick;
        let speed = self.game_tick_speed();
        let p = self.projectile(i).clone();
        let base = self.base(i);
        let pt = (tick - p.start_tick - 1) as f32 / speed as f32;
        let ct = (tick - p.start_tick) as f32 / speed as f32;
        let prev_pos = p.get_pos(base, ctx, pt);
        let cur_pos = p.get_pos(base, ctx, ct);
        let inter = ctx.collision.intersect_line(prev_pos, cur_pos);
        let collide = inter.tile;
        let mut col_pos = inter.collision;
        let new_pos = inter.before_collision;
        let mut owner_char = self.char_idx(p.owner);

        let wc = self.world_config;
        let mut target = None;
        if (!wc.is_solo || (p.type_ == WEAPON_SHOTGUN && wc.is_ddrace))
            && let Some((t, at)) = self.intersect_character(
                prev_pos,
                col_pos,
                if p.freeze { 1.0 } else { 6.0 },
                owner_char.map(EntityId),
                p.owner,
                None,
            )
        {
            target = Some(t.0);
            col_pos = at;
        }

        {
            let pm = self.projectile_mut(i);
            if pm.life_span > -1 {
                pm.life_span -= 1;
            }
        }

        let is_weapon_collide =
            owner_char.is_some() && target.is_some_and(|t| !self.chr_can_collide(t, p.owner));

        let clipped = GameWorld::game_layer_clipped(ctx.collision, cur_pos);
        let target_hit = target.is_some_and(|t| match owner_char {
            Some(o) => !self.chr(o).core.grenade_hit_disabled,
            None => ctx.config.sv_hit != 0 || p.owner == -1 || Some(t) == owner_char,
        });
        if (target_hit || collide != 0 || clipped) && !is_weapon_collide {
            if p.explosive
                && (target.is_none() || (!p.freeze || (p.type_ == WEAPON_SHOTGUN && collide != 0)))
            {
                let team = target.map_or(-1, |t| self.chr_team(t));
                self.create_explosion(
                    ctx,
                    col_pos,
                    p.owner,
                    p.type_,
                    p.owner == -1,
                    team,
                    p.start_tick,
                );
                if wc.is_ddrace && wc.predict_ddrace {
                    // vanilla has different projectile physics
                    self.create_predicted_sound(ctx.config, col_pos, p.sound_impact, p.start_tick);
                }
            } else if p.freeze {
                let layer = self.base(i).layer;
                let number = self.base(i).number;
                let ents = self.find_entities(cur_pos, 1.0, MAX, ENTTYPE_CHARACTER);
                for e in ents {
                    let team = self.chr_team(e.0);
                    if layer != LAYER_SWITCH
                        || (layer == LAYER_SWITCH
                            && number > 0
                            && number < self.core.switchers.len() as i32
                            && self.core.switchers[number as usize].status[team as usize])
                    {
                        self.chr_freeze_default(ctx.config, e.0);
                    }
                }
            }
            if collide != 0 && p.bouncing != 0 {
                let pm = self.projectile_mut(i);
                pm.start_tick = tick;
                let mut pos = new_pos + (-(pm.direction * 4.0));
                if pm.bouncing == 1 {
                    pm.direction.x = -pm.direction.x;
                } else if pm.bouncing == 2 {
                    pm.direction.y = -pm.direction.y;
                }
                if absolute(pm.direction.x) < 1e-6 {
                    pm.direction.x = 0.0;
                }
                if absolute(pm.direction.y) < 1e-6 {
                    pm.direction.y = 0.0;
                }
                pos += pm.direction;
                self.base_mut(i).pos = pos;
            } else if p.type_ == WEAPON_GUN {
                if wc.is_ddrace && wc.predict_ddrace {
                    self.create_predicted_damage_ind_event(
                        ctx.config,
                        cur_pos,
                        -p.direction.x.atan2(p.direction.y),
                        10,
                        p.start_tick,
                    );
                }
                self.base_mut(i).marked_for_destroy = true;
            } else if !p.freeze || clipped {
                self.base_mut(i).marked_for_destroy = true;
            }
        }
        if self.projectile(i).life_span == -1 {
            let p = self.projectile(i).clone();
            if p.explosive {
                if p.owner >= 0 {
                    owner_char = self.char_idx(p.owner);
                }
                let team = owner_char.map_or(-1, |o| self.chr_team(o));
                self.create_explosion(
                    ctx,
                    col_pos,
                    p.owner,
                    p.type_,
                    p.owner == -1,
                    team,
                    p.start_tick,
                );
                self.create_predicted_sound(ctx.config, col_pos, p.sound_impact, p.start_tick);
            }
            self.base_mut(i).marked_for_destroy = true;
        }
    }
}

// -------------------------------------------------------------------------
// laser

/// `CLaser`.
#[derive(Clone, Debug, Default)]
pub struct Laser {
    pub from: Vec2,
    pub dir: Vec2,
    pub energy: f32,
    pub bounces: i32,
    pub eval_tick: i32,
    pub owner: i32,
    pub zero_energy_bounce_in_last_tick: bool,
    pub prev_pos: Vec2,
    pub type_: i32,
    pub tune_zone: i32,
}

impl Laser {
    /// `CLaser(pGameWorld, Id, pLaser)` (the fields the original leaves
    /// uninitialised are zero; such lasers are only matched, never inserted).
    pub fn from_data(
        world: &GameWorld,
        ctx: &WorldCtx<'_>,
        id: i32,
        data: &LaserData,
    ) -> (EntityBase, Laser) {
        let mut base = EntityBase::new(ENTTYPE_LASER, Vec2::new(0.0, 0.0), 0);
        base.pos = data.to;
        base.number = data.switch_number;
        base.layer = layer_of(base.number);
        let mut l = Laser {
            from: data.from,
            eval_tick: data.start_tick,
            ..Laser::default()
        };
        l.tune_zone = if world.world_config.use_tune_zones {
            ctx.collision.is_tune(ctx.collision.get_map_index(base.pos))
        } else {
            0
        };
        l.owner = -2;
        l.energy = ctx.tuning[l.tune_zone as usize].laser_reach.get();
        if world.world_config.is_fng && l.energy < 10.0 {
            l.energy = 800.0;
        }
        l.dir = base.pos - l.from;
        if length(base.pos - l.from) > 0.001 {
            l.dir = normalize(l.dir);
        } else {
            l.energy = 0.0;
        }
        l.type_ = if data.type_ == LASERTYPE_SHOTGUN {
            WEAPON_SHOTGUN
        } else {
            WEAPON_LASER
        };
        l.prev_pos = l.from;
        base.id = id;
        (base, l)
    }

    /// `Match`.
    pub fn matches(&self, base: &EntityBase, other: &Laser, other_base: &EntityBase) -> bool {
        if other.eval_tick != self.eval_tick {
            return false;
        }
        if distance(other.from, self.from) > 2.0 {
            return false;
        }
        let this_diff = base.pos - self.from;
        let other_diff = other_base.pos - other.from;
        let dir_error = distance(normalize(other_diff) * length(this_diff), this_diff);
        dir_error <= 2.0
    }

    /// `GetData`.
    pub fn data(&self, base: &EntityBase) -> LaserData {
        LaserData {
            from: self.from,
            to: base.pos,
            start_tick: self.eval_tick,
            extra_info: true,
            owner: self.owner,
            type_: if self.type_ == WEAPON_SHOTGUN {
                LASERTYPE_SHOTGUN
            } else {
                LASERTYPE_RIFLE
            },
            subtype: -1,
            tune_zone: self.tune_zone,
            switch_number: base.number,
            predict: true,
        }
    }
}

impl GameWorld {
    /// `new CLaser(pGameWorld, Pos, Direction, StartEnergy, Owner, Type)`.
    pub fn laser_spawn(
        &mut self,
        ctx: &mut WorldCtx<'_>,
        pos: Vec2,
        direction: Vec2,
        start_energy: f32,
        owner: i32,
        type_: i32,
    ) -> EntityId {
        let mut base = EntityBase::new(ENTTYPE_LASER, Vec2::new(0.0, 0.0), 0);
        base.pos = pos;
        let mut l = Laser {
            owner,
            energy: start_energy,
            ..Laser::default()
        };
        if self.world_config.is_fng && l.energy < 10.0 {
            l.energy = 800.0;
        }
        l.dir = direction;
        l.bounces = 0;
        l.eval_tick = 0;
        l.type_ = type_;
        l.zero_energy_bounce_in_last_tick = false;
        l.tune_zone = if self.world_config.use_tune_zones {
            ctx.collision.is_tune(ctx.collision.get_map_index(pos))
        } else {
            0
        };
        let id = self.add_entity(
            Entity {
                base,
                kind: EntityKind::Laser(l),
            },
            false,
        );
        self.laser_do_bounce(ctx, id.0);
        id
    }

    /// `CLaser::HitCharacter`.
    fn laser_hit_character(
        &mut self,
        ctx: &mut WorldCtx<'_>,
        i: usize,
        from: Vec2,
        to: Vec2,
    ) -> bool {
        const STACKED_LASER_SHOTGUN_BUG_SPEED: Vec2 = Vec2::new(-2147483648.0, -2147483648.0);
        let l = self.laser(i).clone();
        let pos = self.base(i).pos;
        let owner_char = self.char_idx(l.owner);
        let wc = self.world_config;
        let dont_hit_self = (wc.old_laser || !wc.is_ddrace) || l.bounces == 0;
        let not_this = if dont_hit_self {
            owner_char.map(EntityId)
        } else {
            None
        };

        let can_hit = match owner_char {
            Some(o) => {
                let oc = &self.chr(o).core;
                (!oc.laser_hit_disabled && l.type_ == WEAPON_LASER)
                    || (!oc.shotgun_hit_disabled && l.type_ == WEAPON_SHOTGUN)
            }
            None => ctx.config.sv_hit != 0,
        };
        let hit = if can_hit {
            self.intersect_character(pos, to, 0.0, not_this, l.owner, None)
        } else {
            self.intersect_character(pos, to, 0.0, not_this, l.owner, owner_char.map(EntityId))
        };

        let Some((hit, at)) = hit else {
            return false;
        };
        let hit = hit.0;
        let third = match owner_char {
            Some(o) if Some(hit) != owner_char => {
                let oc = &self.chr(o).core;
                (oc.laser_hit_disabled && l.type_ == WEAPON_LASER)
                    || (oc.shotgun_hit_disabled && l.type_ == WEAPON_SHOTGUN)
            }
            _ => ctx.config.sv_hit == 0,
        };
        if (Some(hit) == owner_char && wc.old_laser) || third {
            return false;
        }
        {
            let lm = self.laser_mut(i);
            lm.from = from;
            lm.energy = -1.0;
        }
        self.base_mut(i).pos = at;
        if l.type_ == WEAPON_SHOTGUN {
            let strength = ctx.tuning[l.tune_zone as usize].shotgun_strength.get();
            let hit_pos = self.chr(hit).core.pos;
            if !wc.old_laser {
                if l.prev_pos != hit_pos {
                    self.chr_add_velocity(
                        EntityId(hit),
                        normalize(l.prev_pos - hit_pos) * strength,
                    );
                } else {
                    self.chr_set_raw_velocity(EntityId(hit), STACKED_LASER_SHOTGUN_BUG_SPEED);
                }
            } else if wc.old_laser
                && let Some(o) = owner_char
            {
                let owner_pos = self.chr(o).core.pos;
                if owner_pos != hit_pos {
                    self.chr_add_velocity(EntityId(hit), normalize(owner_pos - hit_pos) * strength);
                } else {
                    self.chr_set_raw_velocity(EntityId(hit), STACKED_LASER_SHOTGUN_BUG_SPEED);
                }
            } else {
                // Re-apply move restrictions as a part of 'shotgun bug' reproduction
                self.chr_apply_move_restrictions(EntityId(hit));
            }

            if let Some(o) = owner_char {
                let hit_cid = self.base(hit).id;
                self.chr_anti_ping_interference(ctx.config, o, hit_cid, false, false);
            }
        } else if l.type_ == WEAPON_LASER {
            self.chr_unfreeze(hit);
        }
        true
    }

    /// `CLaser::DoBounce`.
    fn laser_do_bounce(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        let tick = self.game_tick;
        self.laser_mut(i).eval_tick = tick;

        if self.laser(i).energy < 0.0 {
            self.base_mut(i).marked_for_destroy = true;
            return;
        }
        let pos = self.base(i).pos;
        self.laser_mut(i).prev_pos = pos;
        let l = self.laser(i).clone();

        let to = pos + l.dir * l.energy;
        let (inter, _) = ctx.collision.intersect_line_tele_weapon(pos, to, false);
        let res = inter.tile;
        let coltile = inter.collision;
        let to = inter.before_collision;

        if res != 0 {
            if !self.laser_hit_character(ctx, i, pos, to) {
                // intersected
                let from = pos;
                let pos = to;

                let mut temp_pos = pos;
                let mut temp_dir = l.dir * 4.0;

                let mut f = 0;
                let (cx, cy) = (round_to_int(coltile.x), round_to_int(coltile.y));
                if res == -1 {
                    f = ctx.collision.get_tile(cx, cy);
                    ctx.collision
                        .set_collision_at(cx as f32, cy as f32, TILE_SOLID);
                }
                ctx.collision.move_point(&mut temp_pos, &mut temp_dir, 1.0);
                if res == -1 {
                    ctx.collision.set_collision_at(cx as f32, cy as f32, f);
                }
                self.base_mut(i).pos = temp_pos;
                let bounce_cost = ctx.tuning[l.tune_zone as usize].laser_bounce_cost.get();
                let bounce_num = ctx.tuning[l.tune_zone as usize].laser_bounce_num.get() as i32;
                let lm = self.laser_mut(i);
                lm.from = from;
                lm.dir = normalize(temp_dir);

                let dist = distance(lm.from, temp_pos);
                // Prevent infinite bounces
                if dist == 0.0 && lm.zero_energy_bounce_in_last_tick {
                    lm.energy = -1.0;
                } else {
                    lm.energy -= dist + bounce_cost;
                }
                lm.zero_energy_bounce_in_last_tick = dist == 0.0;

                lm.bounces = lm.bounces.wrapping_add(1);

                if lm.bounces > bounce_num {
                    lm.energy = -1.0;
                }

                let id = self.base(i).id;
                self.create_predicted_sound(ctx.config, temp_pos, SOUND_LASER_BOUNCE, id);
            }
        } else if !self.laser_hit_character(ctx, i, pos, to) {
            let lm = self.laser_mut(i);
            lm.from = pos;
            lm.energy = -1.0;
            self.base_mut(i).pos = to;
        }
    }

    /// `CLaser::Tick`.
    pub(crate) fn laser_tick(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        let l = self.laser(i);
        let delay = ctx.tuning[l.tune_zone as usize].laser_bounce_delay.get();
        let tick = self.game_tick;
        let speed = self.game_tick_speed();
        let fire = if self.world_config.is_vanilla {
            // predict old physics on vanilla 0.6 servers
            tick as f32 > l.eval_tick as f32 + (speed as f32 * delay / 1000.0)
        } else {
            (tick - l.eval_tick) as f32 > (speed as f32 * delay / 1000.0)
        };
        if fire {
            self.laser_do_bounce(ctx, i);
        }
    }
}

// -------------------------------------------------------------------------
// pickup

const PICKUP_PHYSICS_RADIUS: i32 = 14;

/// `CPickup`.
#[derive(Clone, Debug, Default)]
pub struct Pickup {
    pub type_: i32,
    pub subtype: i32,
    pub flags: i32,
    /// `m_Core`: the mover speed.
    pub core: Vec2,
    pub is_core_active: bool,
}

impl Pickup {
    /// `ms_CollisionExtraSize`.
    pub const COLLISION_EXTRA_SIZE: i32 = 6;

    /// `CPickup(pGameWorld, Id, pPickup)`.
    pub fn from_data(id: i32, data: &PickupData) -> (EntityBase, Pickup) {
        let mut base = EntityBase::new(ENTTYPE_PICKUP, Vec2::new(0.0, 0.0), PICKUP_PHYSICS_RADIUS);
        base.pos = data.pos;
        base.id = id;
        base.number = data.switch_number;
        base.layer = layer_of(base.number);
        (
            base,
            Pickup {
                type_: data.type_,
                subtype: data.subtype,
                core: Vec2::new(0.0, 0.0),
                is_core_active: false,
                flags: data.flags,
            },
        )
    }

    /// `FillInfo`.
    pub fn fill_info(&self, base: &EntityBase) -> NetObjPickup {
        NetObjPickup {
            x: base.pos.x as i32,
            y: base.pos.y as i32,
            type_: self.type_,
            subtype: self.subtype,
        }
    }

    /// `Match`.
    pub fn matches(&self, base: &EntityBase, other: &Pickup, other_base: &EntityBase) -> bool {
        if other.type_ != self.type_ || other.subtype != self.subtype {
            return false;
        }
        distance(other_base.pos, base.pos) <= 2.0
    }

    /// `InDDNetTile`.
    pub fn in_ddnet_tile(&self) -> bool {
        self.is_core_active
    }
}

impl GameWorld {
    /// `CPickup::Move`.
    fn pickup_move(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        if self.game_tick % (self.game_tick_speed() as f32 * 0.15) as i32 == 0 {
            let pos = self.base(i).pos;
            let speed = ctx.collision.mover_speed(pos.x as i32, pos.y as i32);
            let p = self.pickup_mut(i);
            if let Some((_, s)) = speed {
                p.core = s;
                p.is_core_active = true;
            }
            let core = p.core;
            self.base_mut(i).pos += core;
        }
    }

    /// `CPickup::Tick`.
    pub(crate) fn pickup_tick(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        self.pickup_move(ctx, i);
        // Check if a player intersected us
        let b = self.base(i);
        let (pos, prox, layer, number) = (b.pos, b.proximity_radius, b.layer, b.number);
        let pk = self.pickup(i).clone();
        let wc = self.world_config;
        let ents = self.find_entities(
            pos,
            prox + Pickup::COLLISION_EXTRA_SIZE as f32,
            MAX,
            ENTTYPE_CHARACTER,
        );
        for e in ents {
            let c = e.0;
            if wc.is_vanilla
                && distance(pos, self.base(c).pos)
                    >= (prox + Pickup::COLLISION_EXTRA_SIZE as f32) * 2.0
            {
                // pickup distance is shorter on vanilla due to using ClosestEntity
                continue;
            }
            let team = self.chr_team(c);
            if layer == LAYER_SWITCH
                && number > 0
                && number < self.core.switchers.len() as i32
                && !self.core.switchers[number as usize].status[team as usize]
            {
                continue;
            }
            let cid = self.base(c).id;
            let team_super = self.teams.team_super();
            let mut create_sound = false;
            match pk.type_ {
                POWERUP_FREEZE => {
                    if !wc.predict_ddrace {
                        continue;
                    }
                    if self.chr_freeze_default(ctx.config, c) {
                        self.create_predicted_sound(ctx.config, pos, SOUND_PICKUP_HEALTH, cid);
                    }
                }
                POWERUP_ARMOR => {
                    if !wc.is_ddrace || !wc.predict_ddrace {
                        continue;
                    }
                    if self.chr(c).is_super() {
                        continue;
                    }
                    let ch = self.chr_mut(c);
                    for j in WEAPON_SHOTGUN..NUM_WEAPONS {
                        if ch.core.weapons[j as usize].got {
                            ch.core.weapons[j as usize].got = false;
                            ch.core.weapons[j as usize].ammo = 0;
                            create_sound = true;
                        }
                    }
                    ch.core.ninja.activation_dir = Vec2::new(0.0, 0.0);
                    ch.core.ninja.activation_tick = -500;
                    ch.core.ninja.current_move_time = 0;
                    if create_sound {
                        ch.last_weapon = WEAPON_GUN;
                        self.create_predicted_sound(ctx.config, pos, SOUND_PICKUP_ARMOR, cid);
                    }
                    if self.chr(c).core.active_weapon >= WEAPON_SHOTGUN {
                        self.chr_set_active_weapon(c, WEAPON_HAMMER);
                    }
                }
                POWERUP_ARMOR_SHOTGUN | POWERUP_ARMOR_GRENADE | POWERUP_ARMOR_LASER => {
                    if !wc.is_ddrace || !wc.predict_ddrace {
                        continue;
                    }
                    if team == team_super {
                        continue;
                    }
                    let w = match pk.type_ {
                        POWERUP_ARMOR_SHOTGUN => WEAPON_SHOTGUN,
                        POWERUP_ARMOR_GRENADE => WEAPON_GRENADE,
                        _ => WEAPON_LASER,
                    };
                    let ch = self.chr_mut(c);
                    if ch.core.weapons[w as usize].got {
                        ch.core.weapons[w as usize].got = false;
                        ch.core.weapons[w as usize].ammo = 0;
                        ch.last_weapon = WEAPON_GUN;
                        self.create_predicted_sound(ctx.config, pos, SOUND_PICKUP_ARMOR, cid);
                    }
                    if self.chr(c).core.active_weapon == w {
                        self.chr_set_active_weapon(c, WEAPON_HAMMER);
                    }
                }
                POWERUP_ARMOR_NINJA => {
                    if !wc.is_ddrace || !wc.predict_ddrace {
                        continue;
                    }
                    if team == team_super {
                        continue;
                    }
                    let ch = self.chr_mut(c);
                    ch.core.ninja.activation_dir = Vec2::new(0.0, 0.0);
                    ch.core.ninja.activation_tick = -500;
                    ch.core.ninja.current_move_time = 0;
                }
                POWERUP_WEAPON => {
                    let st = pk.subtype;
                    if (0..NUM_WEAPONS).contains(&st) {
                        let w = self.chr(c).core.weapons[st as usize];
                        if !w.got || w.ammo != -1 {
                            self.chr_give_weapon(ctx, EntityId(c), st, false);
                            if wc.is_ddrace && wc.predict_ddrace {
                                if st == WEAPON_GRENADE {
                                    self.create_predicted_sound(
                                        ctx.config,
                                        pos,
                                        SOUND_PICKUP_GRENADE,
                                        cid,
                                    );
                                } else if st == WEAPON_SHOTGUN || st == WEAPON_LASER {
                                    self.create_predicted_sound(
                                        ctx.config,
                                        pos,
                                        SOUND_PICKUP_SHOTGUN,
                                        cid,
                                    );
                                }
                            }
                        }
                    }
                }
                POWERUP_NINJA => {
                    // activate ninja on target player
                    self.chr_give_ninja(ctx, c);
                }
                _ => {}
            }
        }
    }
}

// -------------------------------------------------------------------------
// dragger

/// `CDragger`.
#[derive(Clone, Debug, Default)]
pub struct Dragger {
    /// `m_Core`: the mover speed.
    pub core: Vec2,
    pub strength: f32,
    pub ignore_walls: bool,
    pub target_id: i32,
}

impl Dragger {
    /// `CDragger(pGameWorld, Id, pData)`.
    pub fn from_data(id: i32, data: &LaserData) -> (EntityBase, Dragger) {
        let mut base = EntityBase::new(ENTTYPE_DRAGGER, Vec2::new(0.0, 0.0), 0);
        base.id = id;
        let mut d = Dragger {
            core: Vec2::new(0.0, 0.0),
            target_id: -1,
            strength: 0.0,
            ignore_walls: false,
        };
        if 0 <= data.subtype && data.subtype < NUM_LASERDRAGGERTYPES {
            d.ignore_walls = data.subtype & 1 != 0;
            d.strength = ((data.subtype >> 1) + 1) as f32;
        }
        base.number = data.switch_number;
        base.layer = layer_of(base.number);
        // Read
        base.pos = data.from;
        d.target_id = data.owner;
        (base, d)
    }

    /// `Match`.
    pub fn matches(&self, base: &EntityBase, other: &Dragger, other_base: &EntityBase) -> bool {
        other.strength == self.strength
            && other_base.number == base.number
            && other.ignore_walls == self.ignore_walls
    }

    /// `GetStrength`.
    pub fn strength(&self) -> f32 {
        self.strength
    }
}

impl GameWorld {
    /// `CDragger::Read`.
    pub(crate) fn dragger_read(&mut self, i: usize, data: &LaserData) {
        self.base_mut(i).pos = data.from;
        self.dragger_mut(i).target_id = data.owner;
    }

    fn dragger_reachable(&self, ctx: &WorldCtx<'_>, i: usize, target_pos: Vec2) -> bool {
        let pos = self.base(i).pos;
        let hit = if self.dragger(i).ignore_walls {
            ctx.collision
                .intersect_no_laser_no_walls(pos, target_pos)
                .tile
        } else {
            ctx.collision.intersect_no_laser(pos, target_pos).tile
        };
        hit == 0
    }

    /// `CDragger::Tick`.
    pub(crate) fn dragger_tick(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        if self.game_tick % (self.game_tick_speed() as f32 * 0.15) as i32 == 0 {
            let pos = self.base(i).pos;
            if let Some((_, s)) = ctx.collision.mover_speed(pos.x as i32, pos.y as i32) {
                self.dragger_mut(i).core = s;
            }
            let core = self.dragger(i).core;
            self.base_mut(i).pos += core;

            self.dragger_look_for_players_to_drag(ctx, i);
        }

        self.dragger_beam_tick(ctx, i);
    }

    fn dragger_look_for_players_to_drag(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        // Create a list of players who are in the range of the dragger
        let pos = self.base(i).pos;
        let in_range = self.find_entities(
            pos,
            ctx.config.sv_dragger_range as f32 - PHYSICAL_SIZE,
            MAX,
            ENTTYPE_CHARACTER,
        );

        // The closest player (within range) in a team is selected as the target
        let mut closest_target_id = -1;
        let mut can_still_be_team_target = false;
        let mut min_dist_in_team = 0;
        let (layer, number) = (self.base(i).layer, self.base(i).number);
        let target_id = self.dragger(i).target_id;

        for e in in_range {
            let target_team = self.chr_team(e.0);
            // Do not create a dragger beam for super player
            if target_team == self.teams.team_super() {
                continue;
            }
            // If the dragger is disabled for the target's team, no dragger beam will be generated
            if layer == LAYER_SWITCH
                && number > 0
                && number < self.core.switchers.len() as i32
                && !self.core.switchers[number as usize].status[target_team as usize]
            {
                continue;
            }

            // Dragger beams can be created only for reachable, alive players
            let target_pos = self.base(e.0).pos;
            if self.dragger_reachable(ctx, i, target_pos) {
                let target_client_id = self.base(e.0).id;
                let dist = distance(target_pos, pos) as i32;
                if min_dist_in_team == 0 || min_dist_in_team > dist {
                    min_dist_in_team = dist;
                    closest_target_id = target_client_id;
                }
                if target_client_id == target_id {
                    can_still_be_team_target = true;
                }
            }
        }

        // Set the closest player for each team as a target if the team does not have a target player yet
        if (target_id != -1 && !can_still_be_team_target) || target_id == -1 {
            self.dragger_mut(i).target_id = closest_target_id;
        }
    }

    fn dragger_beam_tick(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        let Some(t) = self.char_idx(self.dragger(i).target_id) else {
            // DraggerBeamReset
            self.dragger_mut(i).target_id = -1;
            return;
        };

        let (pos, layer, number) = (self.base(i).pos, self.base(i).layer, self.base(i).number);
        if self.game_tick % (self.game_tick_speed() as f32 * 0.15) as i32 == 0 {
            let team = self.chr_team(t);
            if layer == LAYER_SWITCH
                && number > 0
                && number < self.core.switchers.len() as i32
                && !self.core.switchers[number as usize].status[team as usize]
            {
                self.dragger_mut(i).target_id = -1;
                return;
            }
        }

        // When the dragger can no longer reach the target player, the dragger beam dissolves
        let target_pos = self.base(t).pos;
        if distance(target_pos, pos) >= ctx.config.sv_dragger_range as f32
            || !self.dragger_reachable(ctx, i, target_pos)
        {
            self.dragger_mut(i).target_id = -1;
        } else if distance(target_pos, pos) > 28.0 {
            // In the center of the dragger a tee does not experience speed-up
            let strength = self.dragger(i).strength;
            self.chr_add_velocity(EntityId(t), normalize(pos - target_pos) * strength);
        }
    }
}

// -------------------------------------------------------------------------
// door

/// `CDoor`.
#[derive(Clone, Debug, Default)]
pub struct Door {
    pub to: Vec2,
    pub direction: Vec2,
    pub length: i32,
    pub active: bool,
}

// The eight tiles IGameController::OnEntity checks around a door tile, in its order.
const SIDE_OFFSET_X: [i32; 8] = [0, 1, 1, 1, 0, -1, -1, -1];
const SIDE_OFFSET_Y: [i32; 8] = [1, 1, 0, -1, -1, -1, 0, 1];

impl Door {
    /// `CDoor(pGameWorld, Id, pData)`.
    pub fn from_data(id: i32, data: &LaserData) -> (EntityBase, Door) {
        let mut base = EntityBase::new(ENTTYPE_DOOR, Vec2::new(0.0, 0.0), 0);
        base.id = id;
        base.number = data.switch_number;
        base.layer = layer_of(base.number);
        // Read: it's flipped in the laser object
        base.pos = data.to;
        (
            base,
            Door {
                to: data.from,
                active: false,
                ..Door::default()
            },
        )
    }

    /// `Match`.
    pub fn matches(&self, base: &EntityBase, other: &Door, other_base: &EntityBase) -> bool {
        other_base.pos == base.pos && other.to == self.to && other_base.number == base.number
    }

    fn map_side(&self) -> i32 {
        let ox = round_to_int(self.direction.x);
        let oy = round_to_int(self.direction.y);
        (0..8)
            .find(|&s| SIDE_OFFSET_X[s] == ox && SIDE_OFFSET_Y[s] == oy)
            .map_or(-1, |s| s as i32)
    }
}

impl GameWorld {
    /// `CDoor::Read`.
    pub(crate) fn door_read(&mut self, i: usize, data: &LaserData) {
        self.base_mut(i).pos = data.to;
        self.door_mut(i).to = data.from;
    }

    fn door_map_length(&self, ctx: &WorldCtx<'_>, i: usize, side: i32) -> i32 {
        let col = &*ctx.collision;
        let pos = self.base(i).pos;
        let nx = round_to_int(pos.x) / 32;
        let ny = round_to_int(pos.y) / 32;
        let mut length = -1;
        for layer in [LAYER_GAME, LAYER_FRONT, LAYER_SWITCH] {
            if layer == LAYER_FRONT && col.front_layer().is_none() {
                continue;
            }
            if layer == LAYER_SWITCH && col.switch_layer().is_none() {
                continue;
            }
            if col.entity(nx, ny, layer) != ENTITY_DOOR {
                continue;
            }
            let index = col.entity(
                nx + SIDE_OFFSET_X[side as usize],
                ny + SIDE_OFFSET_Y[side as usize],
                layer,
            );
            if !(ENTITY_LASER_SHORT..=ENTITY_LASER_LONG).contains(&index) {
                continue;
            }
            let candidate = 32 * 3 + 32 * (index - ENTITY_LASER_SHORT) * 3;
            if length != -1 && length != candidate {
                return -1;
            }
            length = candidate;
        }
        length
    }

    /// `CDoor::ResetCollision`.
    pub(crate) fn door_reset_collision(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        let pos = self.base(i).pos;
        if ctx.collision.get_tile(pos.x as i32, pos.y as i32) != 0
            || ctx.collision.get_front_tile(pos.x as i32, pos.y as i32) != 0
        {
            return;
        }

        let to = self.door(i).to;
        {
            let d = self.door_mut(i);
            d.active = true;
        }

        let dir = to - pos;
        let dir_length = length(dir);
        self.door_mut(i).direction = if dir_length > 0.0 {
            normalize_pre_length(dir, dir_length)
        } else {
            Vec2::new(0.0, 0.0)
        };

        // Recover the configured length from the ENTITY_LASER_* tile next to the door.
        let side = if dir_length > 0.0 {
            self.door(i).map_side()
        } else {
            -1
        };
        let configured_length = if side == -1 {
            -1
        } else {
            self.door_map_length(ctx, i, side)
        };
        if configured_length != -1 {
            let d = self.door_mut(i);
            d.length = configured_length;
            d.direction = Vec2::new(
                (PI / 4.0 * side as f32).sin(),
                (PI / 4.0 * side as f32).cos(),
            );
        } else {
            // No configured length: refuse to walk anything longer than the map itself.
            let max_length = (ctx.collision.width() + ctx.collision.height()) as f32 * 32.0;
            if dir_length <= 0.0 || dir_length > max_length {
                self.door_mut(i).active = false;
                return;
            }
            self.door_mut(i).length = round_to_int(dir_length);
        }

        let d = self.door(i).clone();
        let number = self.base(i).number as u8;
        for k in 0..d.length - 1 {
            let current_pos = pos + d.direction * k as f32;
            if ctx.collision.check_point_v(current_pos) {
                break;
            }
            ctx.collision.set_door_collision_at(
                current_pos.x,
                current_pos.y,
                TILE_STOPA as u8,
                0,
                number,
            );
        }
    }

    /// `CDoor::Destroy` (the collision part).
    pub(crate) fn door_destroy(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        let d = self.door(i).clone();
        if d.active {
            let pos = self.base(i).pos;
            for k in 0..d.length - 1 {
                let current_pos = pos + d.direction * k as f32;
                if ctx.collision.check_point_v(current_pos) {
                    break;
                }
                ctx.collision.set_door_collision_at(
                    current_pos.x,
                    current_pos.y,
                    TILE_AIR as u8,
                    0,
                    0,
                );
            }
        }
    }
}

// -------------------------------------------------------------------------
// plasma

const PLASMA_ACCEL: f32 = 1.1;

/// `CPlasma`.
#[derive(Clone, Debug, Default)]
pub struct Plasma {
    /// `m_Core`: the velocity.
    pub core: Vec2,
    pub freeze: bool,
    pub explosive: bool,
    pub for_client_id: i32,
    pub eval_tick: i32,
    pub life_time: i32,
}

impl Plasma {
    /// `CPlasma(pGameWorld, Id, pData)`.
    pub fn from_data(world: &GameWorld, id: i32, data: &LaserData) -> (EntityBase, Plasma) {
        let mut base = EntityBase::new(ENTTYPE_PLASMA, Vec2::new(0.0, 0.0), 0);
        base.id = id;
        base.number = data.switch_number;
        base.layer = layer_of(base.number);
        let mut p = Plasma {
            life_time: (world.game_tick_speed() as f32 * 1.5) as i32,
            explosive: false,
            freeze: false,
            ..Plasma::default()
        };
        // Read
        base.pos = data.from;
        p.eval_tick = data.start_tick;
        p.for_client_id = data.owner;
        if 0 <= data.subtype && data.subtype < NUM_LASERGUNTYPES {
            p.explosive = data.subtype & 1 != 0;
            p.freeze = data.subtype & 2 != 0;
        }

        match world.char_idx(p.for_client_id) {
            None => base.marked_for_destroy = true,
            Some(t) => p.core = normalize(world.base(t).pos - base.pos),
        }
        (base, p)
    }

    /// `Match`.
    pub fn matches(&self, base: &EntityBase, other: &Plasma, other_base: &EntityBase) -> bool {
        other.eval_tick == self.eval_tick
            && other_base.number == base.number
            && other.explosive == self.explosive
            && other.freeze == self.freeze
            && other.for_client_id == self.for_client_id
    }
}

impl GameWorld {
    /// `CPlasma::Read`.
    pub(crate) fn plasma_read(&mut self, i: usize, data: &LaserData) {
        self.base_mut(i).pos = data.from;
        let p = self.plasma_mut(i);
        p.eval_tick = data.start_tick;
        p.for_client_id = data.owner;
        if 0 <= data.subtype && data.subtype < NUM_LASERGUNTYPES {
            p.explosive = data.subtype & 1 != 0;
            p.freeze = data.subtype & 2 != 0;
        }
    }

    /// `CPlasma::Tick`.
    pub(crate) fn plasma_tick(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        // A plasma bullet has only a limited lifetime
        if self.plasma(i).life_time == 0 {
            self.base_mut(i).marked_for_destroy = true;
            return;
        }
        // Without a target, a plasma bullet has no reason to live
        let Some(target) = self.char_idx(self.plasma(i).for_client_id) else {
            self.base_mut(i).marked_for_destroy = true;
            return;
        };
        let p = self.plasma_mut(i);
        p.life_time -= 1;
        // Move
        let core = p.core;
        p.core *= PLASMA_ACCEL;
        self.base_mut(i).pos += core;
        self.plasma_hit_character(ctx, i, target);
        // Plasma bullets may explode twice if they would hit both a player and an obstacle
        self.plasma_hit_obstacle(ctx, i, target);
    }

    fn plasma_hit_character(&mut self, ctx: &mut WorldCtx<'_>, i: usize, target: usize) -> bool {
        let p = self.plasma(i).clone();
        let pos = self.base(i).pos;
        let Some((hit, _)) =
            self.intersect_character(pos, pos + p.core, 0.0, None, p.for_client_id, None)
        else {
            return false;
        };
        let hit = hit.0;

        // Super player should not be able to stop the plasma bullets
        if self.chr_team(hit) == self.teams.team_super() {
            return false;
        }

        if p.freeze {
            self.chr_freeze_default(ctx.config, hit);
        } else {
            self.chr_unfreeze(hit);
        }
        if p.explosive {
            // only one tee gets speed from it
            let team = self.chr_team(target);
            self.create_explosion(
                ctx,
                pos,
                p.for_client_id,
                WEAPON_GRENADE,
                true,
                team,
                p.for_client_id,
            );
        }
        self.base_mut(i).marked_for_destroy = true;
        true
    }

    fn plasma_hit_obstacle(&mut self, ctx: &mut WorldCtx<'_>, i: usize, target: usize) -> bool {
        let p = self.plasma(i).clone();
        let pos = self.base(i).pos;
        // Check if the plasma bullet is stopped by a solid block or a laser stopper
        if ctx.collision.intersect_no_laser(pos, pos + p.core).tile != 0 {
            if p.explosive {
                // only one player is affected
                let team = self.chr_team(target);
                self.create_explosion(
                    ctx,
                    pos,
                    p.for_client_id,
                    WEAPON_GRENADE,
                    true,
                    team,
                    p.for_client_id,
                );
            }
            self.base_mut(i).marked_for_destroy = true;
            return true;
        }
        false
    }
}

#[allow(dead_code)]
const _USED: [i32; 3] = [ENTTYPE_DOOR, ENTTYPE_DRAGGER, ENTTYPE_PLASMA];
