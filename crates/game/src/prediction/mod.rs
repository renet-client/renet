//! `CGameWorld` and `CEntity` (`game/client/prediction/gameworld.{h,cpp}`,
//! `entity.{h,cpp}`): the world the client predicts its own tee in.
//!
//! Entities live in a slab owned by the world and are linked into one list
//! per entity type exactly like the original's intrusive lists, so iteration
//! order (insert at the front, `Last` inserts at the back, removal during
//! iteration) is the same. An [`EntityId`] is a slab index; it is invalid once
//! the entity is deleted.
//!
//! The original world points at the client's collision, tuning list and
//! config; here they are passed in through [`WorldCtx`] on every call that
//! needs them.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};

use renet_map::collision::Collision;
use renet_protocol::game::*;
use renet_protocol::system::MAX_CLIENTS;

use crate::config::GameConfig;
use crate::gamecore::{CharacterCore, CoreEnv, CoreSlots, WorldCore};
use crate::teams::{NUM_DDRACE_TEAMS, TeamsCore};
use crate::tuning::TuningParams;
use crate::vmath::*;

mod character;
pub mod data;
mod entities;

pub use character::{
    Character, FAKETUNE_FREEZE, FAKETUNE_JETPACK, FAKETUNE_NOCOLL, FAKETUNE_NOHAMMER,
    FAKETUNE_NOHOOK, FAKETUNE_NOJUMP, FAKETUNE_SOLO,
};
pub use entities::{Door, Dragger, Laser, Pickup, Plasma, Projectile};

pub const ENTTYPE_PROJECTILE: i32 = 0;
pub const ENTTYPE_LASER: i32 = 1;
pub const ENTTYPE_DOOR: i32 = 2;
pub const ENTTYPE_DRAGGER: i32 = 3;
pub const ENTTYPE_LIGHT: i32 = 4;
pub const ENTTYPE_GUN: i32 = 5;
pub const ENTTYPE_PLASMA: i32 = 6;
pub const ENTTYPE_PICKUP: i32 = 7;
pub const ENTTYPE_FLAG: i32 = 8;
pub const ENTTYPE_CHARACTER: i32 = 9;
pub const NUM_ENTTYPES: usize = 10;

const MAX: usize = MAX_CLIENTS as usize;

/// What the original world reaches through pointers: the client's collision
/// (`m_pCollision`, mutated by doors and lasers), its tuning list
/// (`m_pTuningList`, `TuneZone::NUM` entries) and `g_Config`.
pub struct WorldCtx<'a> {
    pub collision: &'a mut Collision,
    pub tuning: &'a [TuningParams],
    pub config: &'a GameConfig,
}

/// `CGameWorld::m_WorldConfig`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WorldConfig {
    pub is_ddrace: bool,
    pub is_vanilla: bool,
    pub is_fng: bool,
    pub infinite_ammo: bool,
    pub predict_tiles: bool,
    pub predict_freeze: i32,
    pub predict_weapons: bool,
    pub predict_ddrace: bool,
    pub is_solo: bool,
    pub use_tune_zones: bool,
    pub bug_ddrace_input: bool,
    pub no_weak_hook_and_bounce: bool,
    pub predict_events: bool,
    pub old_laser: bool,
}

/// A slab index of an entity in its world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EntityId(pub usize);

/// The `CEntity` members.
#[derive(Debug)]
pub struct EntityBase {
    obj_type: i32,
    prev: Option<usize>,
    next: Option<usize>,
    /// `m_MarkedForDestroy`.
    pub marked_for_destroy: bool,
    /// `m_Id`.
    pub id: i32,
    /// `m_ProximityRadius`.
    pub proximity_radius: f32,
    /// `m_Pos`.
    pub pos: Vec2,
    /// `m_Number`.
    pub number: i32,
    /// `m_Layer`.
    pub layer: i32,
    /// `m_SnapTicks`.
    pub snap_ticks: i32,
    /// `m_DestroyTick` (shared with copies of this entity in child worlds,
    /// which write it when they are removed).
    pub destroy_tick: Arc<AtomicI32>,
    /// `m_LastRenderTick`.
    pub last_render_tick: i32,
    /// `m_pParent`: the `m_DestroyTick` of the entity this one was copied from.
    parent: Option<Arc<AtomicI32>>,
}

impl EntityBase {
    /// `CEntity(pGameWorld, ObjType, Pos, ProximityRadius)`.
    fn new(obj_type: i32, pos: Vec2, proximity_radius: i32) -> EntityBase {
        EntityBase {
            obj_type,
            prev: None,
            next: None,
            marked_for_destroy: false,
            id: -1,
            proximity_radius: proximity_radius as f32,
            pos,
            number: 0,
            layer: 0,
            snap_ticks: -1,
            destroy_tick: Arc::new(AtomicI32::new(-1)),
            last_render_tick: -1,
            parent: None,
        }
    }

    /// The copy constructor plus `CopyWorld`'s parent link.
    fn copy_from(&self) -> EntityBase {
        EntityBase {
            obj_type: self.obj_type,
            prev: None,
            next: None,
            marked_for_destroy: self.marked_for_destroy,
            id: self.id,
            proximity_radius: self.proximity_radius,
            pos: self.pos,
            number: self.number,
            layer: self.layer,
            snap_ticks: self.snap_ticks,
            destroy_tick: Arc::new(AtomicI32::new(self.destroy_tick.load(Ordering::Relaxed))),
            last_render_tick: self.last_render_tick,
            parent: Some(self.destroy_tick.clone()),
        }
    }

    /// `m_ObjType`.
    pub fn obj_type(&self) -> i32 {
        self.obj_type
    }
    /// `m_DestroyTick`.
    pub fn destroy_tick(&self) -> i32 {
        self.destroy_tick.load(Ordering::Relaxed)
    }
    /// `Keep()`.
    pub fn keep(&mut self) {
        self.snap_ticks = 0;
        self.marked_for_destroy = false;
    }
}

/// The concrete entity classes.
#[derive(Debug)]
pub enum EntityKind {
    Projectile(Projectile),
    Laser(Laser),
    Door(Door),
    Dragger(Dragger),
    Pickup(Pickup),
    Plasma(Plasma),
    Character(Box<Character>),
}

/// An entity: the `CEntity` part and its class.
#[derive(Debug)]
pub struct Entity {
    pub base: EntityBase,
    pub kind: EntityKind,
}

/// `CGameWorld::CPredictedEvent`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PredictedEvent {
    pub event_id: i32,
    /// NetEvent positions are integers.
    pub pos: Vec2,
    /// Identifier to prevent adding the same event multiple times.
    pub id: i32,
    pub tick: i32,
    pub extra_info: i32,
    pub handled: bool,
}

impl PredictedEvent {
    /// `CPredictedEvent(EventId, Pos, Id, Tick, ExtraInfo = -1)`.
    pub fn new(event_id: i32, pos: Vec2, id: i32, tick: i32, extra_info: i32) -> PredictedEvent {
        PredictedEvent {
            event_id,
            pos: Vec2::new(pos.x as i32 as f32, pos.y as i32 as f32),
            id,
            tick,
            extra_info,
            handled: false,
        }
    }
}

/// `CGameWorld`.
#[derive(Debug)]
pub struct GameWorld {
    /// `m_Core` (its character pointers are the world's characters).
    pub core: WorldCore,
    /// `m_Teams`.
    pub teams: TeamsCore,
    /// `m_GameTick`.
    pub game_tick: i32,
    /// `m_WorldConfig`.
    pub world_config: WorldConfig,
    /// `m_LocalClientId`.
    pub local_client_id: i32,
    /// `m_PredictedEvents`.
    pub predicted_events: Vec<PredictedEvent>,
    slab: Vec<Option<Entity>>,
    free: Vec<usize>,
    first: [Option<usize>; NUM_ENTTYPES],
    characters: [Option<usize>; MAX],
    iterators: Vec<Option<usize>>,
    /// `m_IsValidCopy`; the parent world holds a clone to invalidate it.
    is_valid_copy: Arc<AtomicBool>,
    /// `m_pChild->m_IsValidCopy`.
    child: Option<Arc<AtomicBool>>,
    has_parent: bool,
}

impl Default for GameWorld {
    fn default() -> Self {
        Self::new(1)
    }
}

impl Drop for GameWorld {
    fn drop(&mut self) {
        self.clear();
        // m_pChild->m_pParent == this: invalidate the child.
        self.on_modified();
    }
}

/// `m_apCharacters` of the world's `CWorldCore`, resolved through the slab.
struct Cores<'a> {
    slab: &'a mut [Option<Entity>],
    characters: &'a [Option<usize>; MAX],
}

impl CoreSlots for Cores<'_> {
    fn core(&self, i: usize) -> Option<&CharacterCore> {
        let idx = (*self.characters.get(i)?)?;
        match &self.slab[idx].as_ref()?.kind {
            EntityKind::Character(c) => Some(&c.core),
            _ => None,
        }
    }
    fn core_mut(&mut self, i: usize) -> Option<&mut CharacterCore> {
        let idx = (*self.characters.get(i)?)?;
        match &mut self.slab[idx].as_mut()?.kind {
            EntityKind::Character(c) => Some(&mut c.core),
            _ => None,
        }
    }
}

impl GameWorld {
    /// `CGameWorld()`; `sv_team` is `g_Config.m_SvTeam` for `m_Teams`.
    pub fn new(sv_team: i32) -> GameWorld {
        GameWorld {
            core: WorldCore::default(),
            teams: TeamsCore::new(sv_team),
            game_tick: 0,
            world_config: WorldConfig::default(),
            local_client_id: 0,
            predicted_events: Vec::new(),
            slab: Vec::new(),
            free: Vec::new(),
            first: [None; NUM_ENTTYPES],
            characters: [None; MAX],
            iterators: Vec::new(),
            is_valid_copy: Arc::new(AtomicBool::new(false)),
            child: None,
            has_parent: false,
        }
    }

    /// `GameTick()`.
    pub fn game_tick(&self) -> i32 {
        self.game_tick
    }
    /// `GameTickSpeed()`.
    pub fn game_tick_speed(&self) -> i32 {
        renet_protocol::system::SERVER_TICK_SPEED
    }
    /// `m_IsValidCopy`.
    pub fn is_valid_copy(&self) -> bool {
        self.is_valid_copy.load(Ordering::Relaxed)
    }
    /// `m_pParent != nullptr`.
    pub fn has_parent(&self) -> bool {
        self.has_parent
    }

    // ---------------------------------------------------------------------
    // entity storage

    /// The entity of `id`. Panics for a deleted entity.
    pub fn entity(&self, id: EntityId) -> &Entity {
        self.slab[id.0].as_ref().expect("deleted entity")
    }
    /// The entity of `id`, mutable.
    pub fn entity_mut(&mut self, id: EntityId) -> &mut Entity {
        self.slab[id.0].as_mut().expect("deleted entity")
    }
    pub(crate) fn base(&self, id: usize) -> &EntityBase {
        &self.slab[id].as_ref().expect("deleted entity").base
    }
    pub(crate) fn base_mut(&mut self, id: usize) -> &mut EntityBase {
        &mut self.slab[id].as_mut().expect("deleted entity").base
    }

    /// The first entity of a type (`m_apFirstEntityTypes[Type]`).
    pub fn first_entity(&self, type_: i32) -> Option<EntityId> {
        self.first[type_ as usize].map(EntityId)
    }
    /// `NextEntity()`.
    pub fn next_entity(&self, id: EntityId) -> Option<EntityId> {
        self.base(id.0).next.map(EntityId)
    }
    /// All entities of a type in list order.
    pub fn entities(&self, type_: i32) -> Vec<EntityId> {
        let mut out = Vec::new();
        let mut cur = self.first[type_ as usize];
        while let Some(i) = cur {
            out.push(EntityId(i));
            cur = self.base(i).next;
        }
        out
    }

    fn alloc(&mut self, e: Entity) -> usize {
        if let Some(i) = self.free.pop() {
            self.slab[i] = Some(e);
            i
        } else {
            self.slab.push(Some(e));
            self.slab.len() - 1
        }
    }

    /// Adds a new entity (`new CX(...)` followed by `InsertEntity`).
    pub fn add_entity(&mut self, e: Entity, last: bool) -> EntityId {
        let i = self.alloc(e);
        self.insert(i, last);
        EntityId(i)
    }

    fn iter_push(&mut self, first: Option<usize>) -> usize {
        self.iterators.push(first);
        self.iterators.len() - 1
    }
    fn iter_next(&mut self, it: usize) -> Option<usize> {
        let cur = self.iterators[it];
        if let Some(i) = cur {
            self.iterators[it] = self.base(i).next;
        }
        cur
    }
    fn iter_pop(&mut self) {
        self.iterators.pop();
    }

    /// `InsertEntity`.
    pub fn insert_entity(&mut self, id: EntityId, last: bool) {
        self.insert(id.0, last);
    }

    fn insert(&mut self, i: usize, last: bool) {
        let t = self.base(i).obj_type as usize;
        {
            let b = self.base_mut(i);
            b.next = None;
            b.prev = None;
        }
        if !last {
            if let Some(f) = self.first[t] {
                self.base_mut(f).prev = Some(i);
            }
            let f = self.first[t];
            let b = self.base_mut(i);
            b.next = f;
            b.prev = None;
            self.first[t] = Some(i);
        } else {
            let mut last_ent = self.first[t];
            if let Some(mut l) = last_ent {
                while let Some(n) = self.base(l).next {
                    l = n;
                }
                self.base_mut(l).next = Some(i);
                last_ent = Some(l);
            } else {
                self.first[t] = Some(i);
            }
            let b = self.base_mut(i);
            b.prev = last_ent;
            b.next = None;
        }

        if t as i32 == ENTTYPE_CHARACTER {
            let cid = self.base(i).id;
            if (0..MAX_CLIENTS).contains(&cid) {
                self.characters[cid as usize] = Some(i);
            }
        }
    }

    /// `RemoveEntity`: unlinks the entity from its list (it stays allocated).
    pub fn remove_entity(&mut self, id: EntityId) {
        let i = id.0;
        let t = self.base(i).obj_type as usize;
        let (prev, next) = (self.base(i).prev, self.base(i).next);
        // not in the list
        if next.is_none() && prev.is_none() && self.first[t] != Some(i) {
            return;
        }
        match prev {
            Some(p) => self.base_mut(p).next = next,
            None => self.first[t] = next,
        }
        if let Some(n) = next {
            self.base_mut(n).prev = prev;
        }
        // keep list traversing valid
        for it in &mut self.iterators {
            if *it == Some(i) {
                *it = next;
            }
        }
        let tick = self.game_tick;
        let valid = self.is_valid_copy() && self.has_parent;
        let b = self.base_mut(i);
        b.next = None;
        b.prev = None;
        if let Some(parent) = b.parent.take()
            && valid
        {
            parent.store(tick, Ordering::Relaxed);
        }
    }

    /// `RemoveCharacter`.
    fn remove_character(&mut self, i: usize) {
        let cid = self.base(i).id;
        if (0..MAX_CLIENTS).contains(&cid) {
            self.characters[cid as usize] = None;
        }
    }

    /// `delete pEnt`: the destructors (`~CCharacter` then `~CEntity`).
    fn delete(&mut self, i: usize) {
        if self.base(i).obj_type == ENTTYPE_CHARACTER {
            self.remove_character(i);
        }
        self.remove_entity(EntityId(i));
        self.slab[i] = None;
        self.free.push(i);
    }

    /// `Destroy()`: doors first clear their collision, then the entity is deleted.
    pub fn destroy(&mut self, ctx: &mut WorldCtx<'_>, id: EntityId) {
        if let EntityKind::Door(_) = self.entity(id).kind {
            self.door_destroy(ctx, id.0);
        }
        self.delete(id.0);
    }

    /// `RemoveEntities`.
    fn remove_entities(&mut self, ctx: &mut WorldCtx<'_>) {
        for t in 0..NUM_ENTTYPES {
            let it = self.iter_push(self.first[t]);
            while let Some(i) = self.iter_next(it) {
                if self.base(i).marked_for_destroy {
                    self.destroy(ctx, EntityId(i));
                }
            }
            self.iter_pop();
        }
    }

    /// `Clear()`: deletes all entities.
    pub fn clear(&mut self) {
        for t in 0..NUM_ENTTYPES {
            while let Some(f) = self.first[t] {
                self.delete(f);
            }
        }
    }

    /// `OnModified()`.
    pub fn on_modified(&self) {
        if let Some(c) = &self.child {
            c.store(false, Ordering::Relaxed);
        }
    }

    // ---------------------------------------------------------------------
    // lookups

    /// `GetCharacterById`.
    pub fn character_by_id(&self, id: i32) -> Option<EntityId> {
        if (0..MAX_CLIENTS).contains(&id) {
            self.characters[id as usize].map(EntityId)
        } else {
            None
        }
    }
    fn char_idx(&self, id: i32) -> Option<usize> {
        self.character_by_id(id).map(|e| e.0)
    }

    /// The character of `id` (`GetCharacterById`).
    pub fn character(&self, id: i32) -> Option<&Character> {
        let i = self.char_idx(id)?;
        Some(self.chr(i))
    }
    /// The character of `id`, mutable.
    pub fn character_mut(&mut self, id: i32) -> Option<&mut Character> {
        let i = self.char_idx(id)?;
        Some(self.chr_mut(i))
    }

    pub(crate) fn chr(&self, i: usize) -> &Character {
        match &self.slab[i].as_ref().expect("deleted entity").kind {
            EntityKind::Character(c) => c,
            _ => panic!("not a character"),
        }
    }
    pub(crate) fn chr_mut(&mut self, i: usize) -> &mut Character {
        match &mut self.slab[i].as_mut().expect("deleted entity").kind {
            EntityKind::Character(c) => c,
            _ => panic!("not a character"),
        }
    }

    /// `GetEntity(Id, EntityType)`.
    pub fn get_entity(&self, id: i32, type_: i32) -> Option<EntityId> {
        let mut cur = self.first[type_ as usize];
        while let Some(i) = cur {
            if self.base(i).id == id {
                return Some(EntityId(i));
            }
            cur = self.base(i).next;
        }
        None
    }

    /// `FindEntities` (unlimited output when `max` is reached the loop stops).
    pub fn find_entities(&self, pos: Vec2, radius: f32, max: usize, type_: i32) -> Vec<EntityId> {
        let mut out = Vec::new();
        let mut cur = self.first[type_ as usize];
        while let Some(i) = cur {
            let b = self.base(i);
            if distance(b.pos, pos) < radius + b.proximity_radius {
                out.push(EntityId(i));
                if out.len() == max {
                    break;
                }
            }
            cur = b.next;
        }
        out
    }

    fn can_collide_ent(&self, i: usize, collide_with: i32) -> bool {
        match &self.slab[i].as_ref().expect("deleted entity").kind {
            EntityKind::Character(_) => self.chr_can_collide(i, collide_with),
            _ => true,
        }
    }

    #[allow(clippy::too_many_arguments)]
    /// `IntersectEntity`: the closest entity of `type_` along the segment and
    /// the intersection point (`NewPos`).
    pub fn intersect_entity(
        &self,
        pos0: Vec2,
        pos1: Vec2,
        radius: f32,
        type_: i32,
        not_this: Option<EntityId>,
        collide_with: i32,
        this_only: Option<EntityId>,
    ) -> Option<(EntityId, Vec2)> {
        let mut closest_len = distance(pos0, pos1) * 100.0;
        let mut closest = None;
        let mut cur = self.first[type_ as usize];
        while let Some(i) = cur {
            let b = self.base(i);
            cur = b.next;
            if Some(EntityId(i)) == not_this {
                continue;
            }
            if this_only.is_some() && Some(EntityId(i)) != this_only {
                continue;
            }
            if collide_with != -1 && !self.can_collide_ent(i, collide_with) {
                continue;
            }
            if let Some(intersect_pos) = closest_point_on_line(pos0, pos1, b.pos) {
                let len = distance(b.pos, intersect_pos);
                if len < b.proximity_radius + radius {
                    let len = distance(pos0, intersect_pos);
                    if len < closest_len {
                        closest_len = len;
                        closest = Some((EntityId(i), intersect_pos));
                    }
                }
            }
        }
        closest
    }

    /// `IntersectCharacter`.
    pub fn intersect_character(
        &self,
        pos0: Vec2,
        pos1: Vec2,
        radius: f32,
        not_this: Option<EntityId>,
        collide_with: i32,
        this_only: Option<EntityId>,
    ) -> Option<(EntityId, Vec2)> {
        self.intersect_entity(
            pos0,
            pos1,
            radius,
            ENTTYPE_CHARACTER,
            not_this,
            collide_with,
            this_only,
        )
    }

    /// `IntersectedCharacters`.
    pub fn intersected_characters(
        &self,
        pos0: Vec2,
        pos1: Vec2,
        radius: f32,
        not_this: Option<EntityId>,
    ) -> Vec<EntityId> {
        let mut out = Vec::new();
        let mut cur = self.first[ENTTYPE_CHARACTER as usize];
        while let Some(i) = cur {
            let b = self.base(i);
            cur = b.next;
            if Some(EntityId(i)) == not_this {
                continue;
            }
            if let Some(intersect_pos) = closest_point_on_line(pos0, pos1, b.pos)
                && distance(b.pos, intersect_pos) < b.proximity_radius + radius
            {
                out.push(EntityId(i));
            }
        }
        out
    }

    /// `ReleaseHooked`.
    pub fn release_hooked(&mut self, ctx: &mut WorldCtx<'_>, client_id: i32) {
        for i in self.entities(ENTTYPE_CHARACTER) {
            let c = self.chr(i.0);
            if c.core.hooked_player() == client_id && !c.core.super_ {
                self.chr_release_hook(ctx, i.0);
            }
        }
    }

    /// `IsLocalTeam`.
    pub fn is_local_team(&self, owner_id: i32) -> bool {
        owner_id < 0 || self.teams.can_collide(self.local_client_id, owner_id)
    }

    /// Runs a core operation on the core of character `i` inside this world
    /// and returns the anti-ping callbacks it triggered.
    pub(crate) fn with_core<R>(
        &mut self,
        collision: &Collision,
        i: usize,
        f: impl FnOnce(&mut CoreEnv<'_>, CoreRef<'_>) -> R,
    ) -> (R, Vec<(i32, bool)>) {
        let cid = self.base(i).id;
        let registered =
            (0..MAX_CLIENTS).contains(&cid) && self.characters[cid as usize] == Some(i);
        let mut pending = Vec::new();
        let mut cb = |c: i32, d: bool| pending.push((c, d));
        let r = if registered {
            let mut cores = Cores {
                slab: &mut self.slab,
                characters: &self.characters,
            };
            let mut env = CoreEnv {
                collision,
                teams: Some(&self.teams),
                world: Some((&mut self.core, &mut cores)),
                anti_ping: Some(&mut cb),
            };
            f(&mut env, CoreRef::Slot(cid as usize))
        } else {
            let mut core = std::mem::take(&mut self.chr_mut(i).core);
            let r = {
                let mut cores = Cores {
                    slab: &mut self.slab,
                    characters: &self.characters,
                };
                let mut env = CoreEnv {
                    collision,
                    teams: Some(&self.teams),
                    world: Some((&mut self.core, &mut cores)),
                    anti_ping: Some(&mut cb),
                };
                f(&mut env, CoreRef::Ext(&mut core))
            };
            self.chr_mut(i).core = core;
            r
        };
        (r, pending)
    }

    // ---------------------------------------------------------------------
    // tick

    /// `Tick()`.
    pub fn tick(&mut self, ctx: &mut WorldCtx<'_>) {
        // update all objects
        for t in 0..NUM_ENTTYPES {
            // PreTick() and Tick() must run right after each other
            if self.world_config.no_weak_hook_and_bounce && t as i32 == ENTTYPE_CHARACTER {
                let it = self.iter_push(self.first[ENTTYPE_CHARACTER as usize]);
                while let Some(i) = self.iter_next(it) {
                    self.chr_pre_tick(ctx, i);
                }
                self.iter_pop();
            }
            let it = self.iter_push(self.first[t]);
            while let Some(i) = self.iter_next(it) {
                self.entity_tick(ctx, i);
            }
            self.iter_pop();
        }

        for t in 0..NUM_ENTTYPES {
            let it = self.iter_push(self.first[t]);
            while let Some(i) = self.iter_next(it) {
                if self.base(i).obj_type == ENTTYPE_CHARACTER {
                    self.chr_tick_deferred(ctx, i);
                }
                let b = self.base_mut(i);
                b.snap_ticks = b.snap_ticks.wrapping_add(1);
            }
            self.iter_pop();
        }

        self.remove_entities(ctx);

        // update switch state
        let tick = self.game_tick;
        for sw in &mut self.core.switchers {
            for j in 0..NUM_DDRACE_TEAMS as usize {
                if sw.end_tick[j] <= tick
                    && sw.type_[j] == renet_map::mapitems::TILE_SWITCHTIMEDOPEN
                {
                    sw.status[j] = false;
                    sw.end_tick[j] = 0;
                    sw.type_[j] = renet_map::mapitems::TILE_SWITCHCLOSE;
                } else if sw.end_tick[j] <= tick
                    && sw.type_[j] == renet_map::mapitems::TILE_SWITCHTIMEDCLOSE
                {
                    sw.status[j] = true;
                    sw.end_tick[j] = 0;
                    sw.type_[j] = renet_map::mapitems::TILE_SWITCHOPEN;
                }
            }
        }

        self.on_modified();
    }

    fn entity_tick(&mut self, ctx: &mut WorldCtx<'_>, i: usize) {
        let kind = match &self.slab[i].as_ref().expect("deleted entity").kind {
            EntityKind::Character(_) => 0,
            EntityKind::Projectile(_) => 1,
            EntityKind::Laser(_) => 2,
            EntityKind::Pickup(_) => 3,
            EntityKind::Dragger(_) => 4,
            EntityKind::Plasma(_) => 5,
            EntityKind::Door(_) => 6,
        };
        match kind {
            0 => self.chr_tick(ctx, i),
            1 => self.projectile_tick(ctx, i),
            2 => self.laser_tick(ctx, i),
            3 => self.pickup_tick(ctx, i),
            4 => self.dragger_tick(ctx, i),
            5 => self.plasma_tick(ctx, i),
            _ => {}
        }
    }

    #[allow(clippy::too_many_arguments)]
    /// `CreateExplosion` (the client mask is not used by the prediction).
    pub fn create_explosion(
        &mut self,
        ctx: &mut WorldCtx<'_>,
        pos: Vec2,
        owner: i32,
        weapon: i32,
        no_damage: bool,
        activated_team: i32,
        id: i32,
    ) {
        if owner < 0
            && self.world_config.is_solo
            && !(weapon == WEAPON_SHOTGUN && self.world_config.is_ddrace)
        {
            return;
        }

        if self.world_config.is_ddrace && self.world_config.predict_ddrace {
            // vanilla has different projectile physics
            self.create_predicted_explosion_event(ctx.config, pos, id);
        }

        // deal damage
        let radius = 135.0f32;
        let inner_radius = 48.0f32;
        let ents = self.find_entities(pos, radius, MAX, ENTTYPE_CHARACTER);
        for e in ents {
            let i = e.0;
            let diff = self.base(i).pos - pos;
            let mut force_dir = Vec2::new(0.0, 1.0);
            let mut l = length(diff);
            if l != 0.0 {
                force_dir = normalize(diff);
            }
            l = 1.0 - clamp_f32((l - inner_radius) / (radius - inner_radius), 0.0, 1.0);

            let owner_char = self.char_idx(owner);
            let strength = match owner_char {
                Some(o) if owner != -1 => {
                    let zone = self.chr(o).overridden_tune_zone();
                    ctx.tuning[zone as usize].explosion_strength.get()
                }
                _ => ctx.tuning[0].explosion_strength.get(),
            };

            let dmg = strength * l;
            if dmg as i32 == 0 {
                continue;
            }

            let hit = match owner_char {
                Some(o) => !self.chr(o).core.grenade_hit_disabled,
                None => ctx.config.sv_hit != 0,
            };
            let cid = self.base(i).id;
            if hit || no_damage || owner == cid {
                if owner != -1 && !self.chr_can_collide(i, owner) {
                    continue;
                }
                if owner == -1 && activated_team != -1 && self.chr_team(i) != activated_team {
                    continue;
                }

                self.chr_take_damage(i, force_dir * dmg * 2.0, dmg as i32, owner, weapon);
                if let Some(o) = owner_char {
                    self.chr_anti_ping_interference(ctx.config, o, cid, false, false);
                }
                let stop = match owner_char {
                    Some(o) => self.chr(o).core.grenade_hit_disabled,
                    None => ctx.config.sv_hit == 0,
                };
                if stop || no_damage {
                    break;
                }
            }
        }
    }

    // ---------------------------------------------------------------------
    // snapshots

    /// `NetObjBegin`.
    pub fn net_obj_begin(&mut self, teams: TeamsCore, local_client_id: i32) {
        self.teams = teams;
        self.local_client_id = local_client_id;
        for t in 0..NUM_ENTTYPES {
            let mut cur = self.first[t];
            while let Some(i) = cur {
                self.base_mut(i).marked_for_destroy = true;
                if t as i32 == ENTTYPE_CHARACTER {
                    self.chr_mut(i).keep_hooked = false;
                }
                cur = self.base(i).next;
            }
        }
        self.on_modified();
    }

    /// `NetCharAdd`.
    pub fn net_char_add(
        &mut self,
        ctx: &mut WorldCtx<'_>,
        obj_id: i32,
        char_obj: &NetObjCharacter,
        extended: Option<&NetObjDDNetCharacter>,
        game_team: i32,
        is_local: bool,
    ) {
        if self.is_local_team(obj_id) {
            let i = if let Some(e) = self.get_entity(obj_id, ENTTYPE_CHARACTER) {
                self.chr_read(ctx, e.0, char_obj, extended, is_local);
                self.base_mut(e.0).keep();
                e.0
            } else {
                let i = self.chr_new(ctx, obj_id, char_obj, extended);
                self.insert(i, false);
                i
            };
            self.chr_mut(i).game_team = game_team;
        }
    }

    /// `NetObjAdd` for the entity snapshot objects.
    pub fn net_obj_add(
        &mut self,
        ctx: &mut WorldCtx<'_>,
        obj_id: i32,
        obj: NetObj<'_>,
        data_ex: Option<&NetObjEntityEx>,
    ) {
        match obj {
            NetObj::Projectile(p) if self.world_config.predict_weapons => {
                self.net_projectile_add(ctx, obj_id, p, data_ex)
            }
            NetObj::Pickup(p) if self.world_config.predict_weapons => {
                self.net_pickup_add(ctx, obj_id, p, data_ex)
            }
            NetObj::Laser(l) => self.net_laser_add(ctx, obj_id, l, data_ex),
            _ => {}
        }
    }

    /// `FindMatch(ObjId, ObjType, pObjData)` for the entity snapshot
    /// objects: the entity of this world the snapshot object is, if any.
    /// (The `NETOBJTYPE_CHARACTER` case is not ported; no caller uses it.)
    pub fn find_match(&self, ctx: &WorldCtx<'_>, obj_id: i32, obj: NetObj<'_>) -> Option<EntityId> {
        match obj {
            NetObj::Projectile(p) => {
                let data =
                    data::extract_projectile_info(p, self.tune_zone_collision(ctx.collision), None);
                let e = self.get_entity(obj_id, ENTTYPE_PROJECTILE)?;
                let net = Projectile::from_data(self, ctx, obj_id, &data);
                net.1
                    .matches(&net.0, self.projectile(e.0), self.base(e.0))
                    .then_some(e)
            }
            NetObj::Laser(l) => {
                let data =
                    data::extract_laser_info(l, self.tune_zone_collision(ctx.collision), None);
                if data.type_ == LASERTYPE_RIFLE || data.type_ == LASERTYPE_SHOTGUN {
                    let e = self.get_entity(obj_id, ENTTYPE_LASER)?;
                    let net = Laser::from_data(self, ctx, obj_id, &data);
                    net.1
                        .matches(&net.0, self.laser(e.0), self.base(e.0))
                        .then_some(e)
                } else if data.type_ == LASERTYPE_DRAGGER {
                    let e = self.get_entity(obj_id, ENTTYPE_DRAGGER)?;
                    let net = Dragger::from_data(obj_id, &data);
                    net.1
                        .matches(&net.0, self.dragger(e.0), self.base(e.0))
                        .then_some(e)
                } else if data.type_ == LASERTYPE_DOOR {
                    let e = self.get_entity(obj_id, ENTTYPE_DOOR)?;
                    let net = Door::from_data(obj_id, &data);
                    net.1
                        .matches(&net.0, self.door(e.0), self.base(e.0))
                        .then_some(e)
                } else if data.type_ == LASERTYPE_PLASMA {
                    let e = self.get_entity(obj_id, ENTTYPE_PLASMA)?;
                    let net = Plasma::from_data(self, obj_id, &data);
                    net.1
                        .matches(&net.0, self.plasma(e.0), self.base(e.0))
                        .then_some(e)
                } else {
                    None
                }
            }
            NetObj::Pickup(p) => {
                let data = data::extract_pickup_info(p, None);
                let e = self.get_entity(obj_id, ENTTYPE_PICKUP)?;
                let net = Pickup::from_data(obj_id, &data);
                net.1
                    .matches(&net.0, self.pickup(e.0), self.base(e.0))
                    .then_some(e)
            }
        }
    }

    fn tune_zone_collision<'c>(&self, collision: &'c Collision) -> Option<&'c Collision> {
        self.world_config.use_tune_zones.then_some(collision)
    }

    fn net_projectile_add(
        &mut self,
        ctx: &mut WorldCtx<'_>,
        obj_id: i32,
        obj: data::ProjectileObj<'_>,
        data_ex: Option<&NetObjEntityEx>,
    ) {
        let data =
            data::extract_projectile_info(obj, self.tune_zone_collision(ctx.collision), data_ex);
        if !self.is_local_team(data.owner) {
            return;
        }

        let mut net_proj = Projectile::from_data(self, ctx, obj_id, &data);

        // workaround to skip grenades on ball mod
        if net_proj.1.type_ != WEAPON_SHOTGUN && absolute(length(net_proj.1.direction) - 1.0) > 0.02
        {
            return;
        }

        if let Some(e) = self.get_entity(obj_id, ENTTYPE_PROJECTILE)
            && net_proj
                .1
                .matches(&net_proj.0, self.projectile(e.0), self.base(e.0))
        {
            let tick = self.game_tick;
            let speed = self.game_tick_speed();
            let is_ddrace = self.world_config.is_ddrace;
            self.base_mut(e.0).keep();
            let p = self.projectile_mut(e.0);
            if p.type_ == WEAPON_SHOTGUN && is_ddrace {
                p.life_span = 20 * speed - (tick - p.start_tick);
            }
            return;
        }
        if !data.extra_info {
            // try to match the newly received (unrecognized) projectile with a locally fired one
            let mut cur = self.first[ENTTYPE_PROJECTILE as usize];
            while let Some(i) = cur {
                cur = self.base(i).next;
                if self.base(i).id == -1
                    && net_proj
                        .1
                        .matches(&net_proj.0, self.projectile(i), self.base(i))
                {
                    let b = self.base_mut(i);
                    b.id = obj_id;
                    b.keep();
                    return;
                }
            }
            // otherwise try to determine its owner by checking if there is only one player nearby
            if net_proj.1.start_tick >= self.game_tick - 4 {
                let net_pos = net_proj.0.pos
                    - normalize(net_proj.1.direction) * crate::gamecore::PHYSICAL_SIZE * 0.75;
                let prev = (self.game_tick - net_proj.1.start_tick) > 1;
                let mut first = 200.0f32;
                let mut second = 200.0f32;
                let mut closest: Option<usize> = None;
                let mut cur = self.first[ENTTYPE_CHARACTER as usize];
                while let Some(i) = cur {
                    cur = self.base(i).next;
                    let c = self.chr(i);
                    let dist = distance(if prev { c.prev_prev_pos } else { c.prev_pos }, net_pos);
                    if dist < first {
                        second = first;
                        closest = Some(i);
                        first = dist;
                    } else if dist < second {
                        second = dist;
                    }
                }
                if let Some(c) = closest
                    && max_f32(first, 2.0) * 1.2 < second
                {
                    net_proj.1.owner = self.base(c).id;
                }
            }
        }
        self.add_entity(
            Entity {
                base: net_proj.0,
                kind: EntityKind::Projectile(net_proj.1),
            },
            false,
        );
    }

    fn net_pickup_add(
        &mut self,
        _ctx: &mut WorldCtx<'_>,
        obj_id: i32,
        obj: data::PickupObj<'_>,
        data_ex: Option<&NetObjEntityEx>,
    ) {
        let data = data::extract_pickup_info(obj, data_ex);
        if data.flags & PICKUPFLAG_NO_PREDICT != 0 {
            return;
        }
        let net_pickup = Pickup::from_data(obj_id, &data);
        if let Some(e) = self.get_entity(obj_id, ENTTYPE_PICKUP)
            && net_pickup
                .1
                .matches(&net_pickup.0, self.pickup(e.0), self.base(e.0))
        {
            let b = self.base_mut(e.0);
            b.pos = net_pickup.0.pos;
            b.keep();
            return;
        }
        self.add_entity(
            Entity {
                base: net_pickup.0,
                kind: EntityKind::Pickup(net_pickup.1),
            },
            true,
        );
    }

    fn net_laser_add(
        &mut self,
        ctx: &mut WorldCtx<'_>,
        obj_id: i32,
        obj: data::LaserObj<'_>,
        data_ex: Option<&NetObjEntityEx>,
    ) {
        let data = data::extract_laser_info(obj, self.tune_zone_collision(ctx.collision), data_ex);
        if !self.is_local_team(data.owner) || !data.predict {
            return;
        }

        // Doors follow the tile physics config rather than the weapon prediction config.
        if !(if data.type_ == LASERTYPE_DOOR {
            self.world_config.predict_tiles
        } else {
            self.world_config.predict_weapons
        }) {
            return;
        }

        if data.type_ == LASERTYPE_RIFLE || data.type_ == LASERTYPE_SHOTGUN || data.type_ < 0 {
            let net_laser = Laser::from_data(self, ctx, obj_id, &data);
            let mut matching = None;
            if let Some(e) = self.get_entity(obj_id, ENTTYPE_LASER)
                && net_laser
                    .1
                    .matches(&net_laser.0, self.laser(e.0), self.base(e.0))
            {
                matching = Some(e.0);
            }
            if matching.is_none() {
                let mut cur = self.first[ENTTYPE_LASER as usize];
                while let Some(i) = cur {
                    cur = self.base(i).next;
                    if self.base(i).id == -1
                        && net_laser
                            .1
                            .matches(&net_laser.0, self.laser(i), self.base(i))
                    {
                        matching = Some(i);
                        self.base_mut(i).id = obj_id;
                        break;
                    }
                }
            }
            if let Some(m) = matching {
                self.base_mut(m).keep();
                let (net_from, net_pos) = (net_laser.1.from, net_laser.0.pos);
                let m_pos = self.base(m).pos;
                let l = self.laser_mut(m);
                if distance(net_from, net_pos) < distance(l.from, m_pos) - 2.0 {
                    // if the laser stopped earlier than predicted, set the energy to 0
                    l.energy = 0.0;
                    self.base_mut(m).pos = net_pos;
                }
            }
        } else if data.type_ == LASERTYPE_DRAGGER {
            let net_dragger = Dragger::from_data(obj_id, &data);
            if net_dragger.1.strength > 0.0 {
                if let Some(e) = self.get_entity(obj_id, ENTTYPE_DRAGGER)
                    && net_dragger
                        .1
                        .matches(&net_dragger.0, self.dragger(e.0), self.base(e.0))
                {
                    self.base_mut(e.0).keep();
                    self.dragger_read(e.0, &data);
                    return;
                }
                self.add_entity(
                    Entity {
                        base: net_dragger.0,
                        kind: EntityKind::Dragger(net_dragger.1),
                    },
                    false,
                );
            }
        } else if data.type_ == LASERTYPE_DOOR {
            let net_door = Door::from_data(obj_id, &data);
            if let Some(e) = self.get_entity(obj_id, ENTTYPE_DOOR)
                && net_door
                    .1
                    .matches(&net_door.0, self.door(e.0), self.base(e.0))
            {
                self.base_mut(e.0).keep();
                self.door_read(e.0, &data);
                return;
            }
            self.add_entity(
                Entity {
                    base: net_door.0,
                    kind: EntityKind::Door(net_door.1),
                },
                false,
            );
        } else if data.type_ == LASERTYPE_PLASMA {
            let net_plasma = Plasma::from_data(self, obj_id, &data);
            if let Some(e) = self.get_entity(obj_id, ENTTYPE_PLASMA)
                && net_plasma
                    .1
                    .matches(&net_plasma.0, self.plasma(e.0), self.base(e.0))
            {
                self.base_mut(e.0).keep();
                self.plasma_read(e.0, &data);
                return;
            }
            self.add_entity(
                Entity {
                    base: net_plasma.0,
                    kind: EntityKind::Plasma(net_plasma.1),
                },
                false,
            );
        }
    }

    /// `ResetDoorCollision`.
    pub fn reset_door_collision(&mut self, ctx: &mut WorldCtx<'_>) {
        let mut doors = self.entities(ENTTYPE_DOOR);
        let col = &*ctx.collision;
        // stable sort by map index, game/front-layer doors before switch doors
        doors.sort_by_key(|d| {
            let b = self.base(d.0);
            (col.get_pure_map_index_v(b.pos), b.number > 0)
        });
        for d in doors {
            self.door_reset_collision(ctx, d.0);
        }
    }

    /// `NetObjEnd`.
    pub fn net_obj_end(&mut self, ctx: &mut WorldCtx<'_>) {
        // keep predicting hooked characters, based on hook position
        for cid in 0..MAX_CLIENTS {
            if let Some(i) = self.char_idx(cid)
                && !self.base(i).marked_for_destroy
                && let Some(h) = self.char_idx(self.chr(i).core.hooked_player())
                && self.base(h).marked_for_destroy
            {
                let hook_pos = self.chr(i).core.hook_pos;
                self.base_mut(h).pos = hook_pos;
                let hc = self.chr_mut(h);
                hc.core.pos = hook_pos;
                hc.core.vel = Vec2::new(0.0, 0.0);
                hc.saved_input = NetObjPlayerInput::default();
                hc.saved_input.target_y = -1;
                hc.keep_hooked = true;
                self.base_mut(h).marked_for_destroy = false;
            }
        }
        self.remove_entities(ctx);
        self.reset_door_collision(ctx);

        // Update character IDs and pointers
        self.characters = [None; MAX];
        let mut cur = self.first[ENTTYPE_CHARACTER as usize];
        while let Some(i) = cur {
            let cid = self.base(i).id;
            if (0..MAX_CLIENTS).contains(&cid) {
                self.characters[cid as usize] = Some(i);
            }
            cur = self.base(i).next;
        }
    }

    /// `CopyWorld`: replaces this world's state with a copy of `from`.
    pub fn copy_world(&mut self, from: &mut GameWorld) {
        self.is_valid_copy.store(false, Ordering::Relaxed);
        self.has_parent = true;
        // the previous child of `from` is no longer a valid copy
        if let Some(c) = &from.child {
            c.store(false, Ordering::Relaxed);
        }
        // this world gets a fresh flag shared with `from` (m_pParent->m_pChild = this)
        self.is_valid_copy = Arc::new(AtomicBool::new(false));
        from.child = Some(self.is_valid_copy.clone());

        self.game_tick = from.game_tick;
        self.world_config = from.world_config;
        self.teams = from.teams;
        self.core.switchers.clone_from(&from.core.switchers);
        self.predicted_events.clone_from(&from.predicted_events);
        // delete the previous entities
        self.clear();
        self.characters = [None; MAX];
        // copy and add the new entities
        for t in 0..NUM_ENTTYPES {
            let mut last = from.first[t];
            if let Some(mut l) = last {
                while let Some(n) = from.base(l).next {
                    l = n;
                }
                last = Some(l);
            }
            let mut cur = last;
            while let Some(i) = cur {
                let src = from.slab[i].as_ref().expect("deleted entity");
                cur = src.base.prev;
                let kind = match &src.kind {
                    EntityKind::Projectile(p) => Some(EntityKind::Projectile(p.clone())),
                    EntityKind::Laser(l) => Some(EntityKind::Laser(l.clone())),
                    EntityKind::Dragger(d) => Some(EntityKind::Dragger(d.clone())),
                    EntityKind::Character(c) => Some(EntityKind::Character(c.clone())),
                    EntityKind::Pickup(p) => Some(EntityKind::Pickup(p.clone())),
                    EntityKind::Plasma(p) => Some(EntityKind::Plasma(p.clone())),
                    EntityKind::Door(_) => None,
                };
                if let Some(kind) = kind {
                    let base = src.base.copy_from();
                    self.add_entity(Entity { base, kind }, false);
                }
            }
        }
        self.is_valid_copy.store(true, Ordering::Relaxed);
    }

    // ---------------------------------------------------------------------
    // predicted events

    /// `CreatePredictedEvent`.
    pub fn create_predicted_event(&mut self, config: &GameConfig, new_event: PredictedEvent) {
        if config.cl_predict_events == 0 || !self.world_config.predict_events {
            return;
        }
        // prediction is ran multiple times per tick, check if event already exists
        let exists = self.predicted_events.iter().any(|e| {
            e.event_id == new_event.event_id
                && e.extra_info == new_event.extra_info
                && e.pos == new_event.pos
                && e.id == new_event.id
                && e.tick == new_event.tick
        });
        if !exists {
            self.predicted_events.push(new_event);
        }
    }

    /// `CheckPredictedEventHandled`.
    pub fn check_predicted_event_handled(&mut self, check: &PredictedEvent) -> bool {
        // events could be delayed by ping, so don't check for exact tick match
        let pos = self.predicted_events.iter().position(|e| {
            e.handled
                && e.event_id == check.event_id
                && e.pos == check.pos
                && e.tick <= check.tick
                && e.extra_info == check.extra_info
        });
        match pos {
            Some(p) => {
                // remove the event after it has been confirmed played
                self.predicted_events.remove(p);
                true
            }
            None => false,
        }
    }

    /// `CreatePredictedSound`.
    pub fn create_predicted_sound(
        &mut self,
        config: &GameConfig,
        pos: Vec2,
        sound_id: i32,
        id: i32,
    ) {
        if config.snd_enable == 0 {
            return;
        }
        let e = PredictedEvent::new(NETEVENTTYPE_SOUNDWORLD, pos, id, self.game_tick, sound_id);
        self.create_predicted_event(config, e);
    }

    /// `CreatePredictedExplosionEvent`.
    pub fn create_predicted_explosion_event(&mut self, config: &GameConfig, pos: Vec2, id: i32) {
        let e = PredictedEvent::new(NETEVENTTYPE_EXPLOSION, pos, id, self.game_tick, -1);
        self.create_predicted_event(config, e);
    }

    /// `CreatePredictedHammerHitEvent`.
    pub fn create_predicted_hammer_hit_event(&mut self, config: &GameConfig, pos: Vec2, id: i32) {
        let e = PredictedEvent::new(NETEVENTTYPE_HAMMERHIT, pos, id, self.game_tick, -1);
        self.create_predicted_event(config, e);
    }

    /// `CreatePredictedDamageIndEvent`.
    pub fn create_predicted_damage_ind_event(
        &mut self,
        config: &GameConfig,
        pos: Vec2,
        angle: f32,
        amount: i32,
        id: i32,
    ) {
        let a = 3.0 * PI / 2.0 + angle;
        let s = a - PI / 3.0;
        let e = a + PI / 3.0;
        for i in 0..amount {
            let f = mix_f32(s, e, (i + 1) as f32 / (amount + 1) as f32);
            let ev = PredictedEvent::new(
                NETEVENTTYPE_DAMAGEIND,
                pos,
                id,
                self.game_tick,
                (f * 256.0) as i32,
            );
            self.create_predicted_event(config, ev);
        }
    }

    /// `GameLayerClipped`.
    pub fn game_layer_clipped(collision: &Collision, check_pos: Vec2) -> bool {
        round_to_int(check_pos.x) / 32 < -200
            || round_to_int(check_pos.x) / 32 > collision.width() + 200
            || round_to_int(check_pos.y) / 32 < -200
            || round_to_int(check_pos.y) / 32 > collision.height() + 200
    }
}

/// Where the core of a character is during a core operation.
pub(crate) enum CoreRef<'a> {
    /// Registered in the world's character slots under this client id.
    Slot(usize),
    /// Not registered (still being constructed): taken out of its entity.
    Ext(&'a mut CharacterCore),
}

/// `std::max(a, b)` for floats: `(a < b) ? b : a`.
pub(crate) fn max_f32(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}

/// A snapshot object `NetObjAdd` handles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetObj<'a> {
    Projectile(data::ProjectileObj<'a>),
    Laser(data::LaserObj<'a>),
    Pickup(data::PickupObj<'a>),
}
