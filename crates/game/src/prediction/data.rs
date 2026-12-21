//! `game/client/projectile_data.{h,cpp}`, `laser_data.{h,cpp}` and
//! `pickup_data.{h,cpp}`: the snapshot objects turned into entity data.

use renet_map::collision::Collision;
use renet_protocol::game::*;
use renet_protocol::system::MAX_CLIENTS;

use crate::vmath::*;

/// A snapshot object of one of the projectile types, by `NETOBJTYPE_*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProjectileObj<'a> {
    /// `NETOBJTYPE_PROJECTILE`
    Projectile(&'a NetObjProjectile),
    /// `NETOBJTYPE_DDRACEPROJECTILE`
    DDRaceProjectile(&'a NetObjDDRaceProjectile),
    /// `NETOBJTYPE_DDNETPROJECTILE`
    DDNetProjectile(&'a NetObjDDNetProjectile),
}

/// `CProjectileData`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ProjectileData {
    pub start_pos: Vec2,
    pub start_vel: Vec2,
    pub type_: i32,
    pub start_tick: i32,
    pub extra_info: bool,
    /// The rest is only set if `extra_info` is true.
    pub owner: i32,
    pub explosive: bool,
    pub bouncing: i32,
    pub freeze: bool,
    pub switch_number: i32,
    /// Introduced locally.
    pub tune_zone: i32,
}

/// The tune-zone lookup the extract functions do when the world uses tune zones
/// (`pGameWorld && pGameWorld->m_WorldConfig.m_UseTuneZones`).
fn tune_zone(world_tune: Option<&Collision>, pos: Vec2) -> i32 {
    match world_tune {
        Some(c) => c.is_tune(c.get_map_index(pos)),
        None => 0,
    }
}

fn use_projectile_extra_info(p: &NetObjProjectile) -> bool {
    p.vel_y >= 0 && (p.vel_y & LEGACYPROJECTILEFLAG_IS_DDNET) != 0
}

/// `ExtractProjectileInfo`. `tune_zones` is the collision when the world
/// exists and uses tune zones, `None` otherwise.
pub fn extract_projectile_info(
    obj: ProjectileObj<'_>,
    tune_zones: Option<&Collision>,
    ent_ex: Option<&NetObjEntityEx>,
) -> ProjectileData {
    let p = match obj {
        ProjectileObj::DDNetProjectile(p) => return extract_projectile_info_ddnet(p),
        ProjectileObj::DDRaceProjectile(p) => {
            return extract_projectile_info_ddrace(p, tune_zones, ent_ex);
        }
        ProjectileObj::Projectile(p) => {
            if use_projectile_extra_info(p) {
                return extract_projectile_info_ddrace(bytemuck::cast_ref(p), tune_zones, ent_ex);
            }
            p
        }
    };
    let start_pos = Vec2::new(p.x as f32, p.y as f32);
    ProjectileData {
        start_pos,
        start_vel: Vec2::new(p.vel_x as f32 / 100.0, p.vel_y as f32 / 100.0),
        type_: p.type_,
        start_tick: p.start_tick,
        extra_info: false,
        owner: -1,
        explosive: false,
        bouncing: 0,
        freeze: false,
        tune_zone: tune_zone(tune_zones, start_pos),
        switch_number: ent_ex.map_or(0, |e| e.switch_number),
    }
}

/// `ExtractProjectileInfoDDRace`.
pub fn extract_projectile_info_ddrace(
    p: &NetObjDDRaceProjectile,
    tune_zones: Option<&Collision>,
    ent_ex: Option<&NetObjEntityEx>,
) -> ProjectileData {
    let start_pos = Vec2::new(p.x as f32 / 100.0, p.y as f32 / 100.0);
    let angle = p.angle as f32 / 1000000.0;
    let mut owner = p.data & 255;
    if p.data & LEGACYPROJECTILEFLAG_NO_OWNER != 0 || !(0..MAX_CLIENTS).contains(&owner) {
        owner = -1;
    }
    ProjectileData {
        start_pos,
        start_vel: Vec2::new((-angle).sin(), (-angle).cos()),
        type_: p.type_,
        start_tick: p.start_tick,
        extra_info: true,
        owner,
        // LEGACYPROJECTILEFLAG_BOUNCE_HORIZONTAL, LEGACYPROJECTILEFLAG_BOUNCE_VERTICAL
        bouncing: (p.data >> 10) & 3,
        explosive: p.data & LEGACYPROJECTILEFLAG_EXPLOSIVE != 0,
        freeze: p.data & LEGACYPROJECTILEFLAG_FREEZE != 0,
        tune_zone: tune_zone(tune_zones, start_pos),
        switch_number: ent_ex.map_or(0, |e| e.switch_number),
    }
}

/// `ExtractProjectileInfoDDNet`.
pub fn extract_projectile_info_ddnet(p: &NetObjDDNetProjectile) -> ProjectileData {
    let mut start_vel = if p.owner < 0 {
        Vec2::new(p.vel_x as f32, p.vel_y as f32) / 1e6
    } else {
        Vec2::new(p.vel_x as f32, p.vel_y as f32)
    };
    if p.flags & PROJECTILEFLAG_NORMALIZE_VEL != 0 {
        start_vel = normalize(start_vel);
    }
    let mut bouncing = 0;
    if p.flags & PROJECTILEFLAG_BOUNCE_HORIZONTAL != 0 {
        bouncing |= 1;
    }
    if p.flags & PROJECTILEFLAG_BOUNCE_VERTICAL != 0 {
        bouncing |= 2;
    }
    ProjectileData {
        start_pos: Vec2::new(p.x as f32 / 100.0, p.y as f32 / 100.0),
        start_vel,
        type_: p.type_,
        start_tick: p.start_tick,
        extra_info: true,
        owner: p.owner,
        switch_number: p.switch_number,
        tune_zone: p.tune_zone,
        bouncing,
        explosive: p.flags & PROJECTILEFLAG_EXPLOSIVE != 0,
        freeze: p.flags & PROJECTILEFLAG_FREEZE != 0,
    }
}

/// `DemoObjectRemoveExtraProjectileInfo`.
pub fn demo_object_remove_extra_projectile_info(p: &mut NetObjProjectile) {
    if use_projectile_extra_info(p) {
        let data = extract_projectile_info(ProjectileObj::Projectile(p), None, None);
        p.x = data.start_pos.x as i32;
        p.y = data.start_pos.y as i32;
        p.vel_x = (data.start_vel.x * 100.0) as i32;
        p.vel_y = (data.start_vel.y * 100.0) as i32;
    }
}

/// A laser snapshot object, by `NETOBJTYPE_*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaserObj<'a> {
    /// `NETOBJTYPE_LASER`
    Laser(&'a NetObjLaser),
    /// `NETOBJTYPE_DDNETLASER`
    DDNetLaser(&'a NetObjDDNetLaser),
}

/// `CLaserData`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LaserData {
    pub from: Vec2,
    pub to: Vec2,
    pub start_tick: i32,
    pub extra_info: bool,
    /// The rest is only set if `extra_info` is true.
    pub owner: i32,
    pub type_: i32,
    pub switch_number: i32,
    pub subtype: i32,
    pub predict: bool,
    /// Introduced locally.
    pub tune_zone: i32,
}

/// `ExtractLaserInfo`.
pub fn extract_laser_info(
    obj: LaserObj<'_>,
    tune_zones: Option<&Collision>,
    ent_ex: Option<&NetObjEntityEx>,
) -> LaserData {
    let is_ddnet = matches!(obj, LaserObj::DDNetLaser(_));
    let mut result = match obj {
        LaserObj::DDNetLaser(l) => extract_laser_info_ddnet(l, tune_zones),
        LaserObj::Laser(l) => {
            let from = Vec2::new(l.from_x as f32, l.from_y as f32);
            LaserData {
                from,
                to: Vec2::new(l.x as f32, l.y as f32),
                start_tick: l.start_tick,
                extra_info: false,
                owner: -1,
                type_: -1,
                switch_number: 0,
                subtype: -1,
                tune_zone: tune_zone(tune_zones, from),
                predict: true,
            }
        }
    };

    if let Some(e) = ent_ex
        && !(is_ddnet && result.switch_number >= 0)
    {
        result.switch_number = e.switch_number;
        if e.entity_class == ENTITYCLASS_LIGHT {
            result.type_ = LASERTYPE_FREEZE;
        } else if e.entity_class >= ENTITYCLASS_GUN_NORMAL
            && e.entity_class <= ENTITYCLASS_GUN_UNFREEZE
        {
            result.type_ = LASERTYPE_GUN;
        } else if e.entity_class >= ENTITYCLASS_DRAGGER_WEAK
            && e.entity_class <= ENTITYCLASS_DRAGGER_STRONG
        {
            result.type_ = LASERTYPE_DRAGGER;
        } else if e.entity_class == ENTITYCLASS_DOOR {
            result.type_ = LASERTYPE_DOOR;
        }
    }
    result
}

/// `ExtractLaserInfoDDNet`.
pub fn extract_laser_info_ddnet(l: &NetObjDDNetLaser, tune_zones: Option<&Collision>) -> LaserData {
    let from = Vec2::new(l.from_x as f32, l.from_y as f32);
    LaserData {
        from,
        to: Vec2::new(l.to_x as f32, l.to_y as f32),
        start_tick: l.start_tick,
        extra_info: true,
        owner: l.owner,
        type_: l.type_,
        switch_number: l.switch_number,
        subtype: l.subtype,
        tune_zone: tune_zone(tune_zones, from),
        predict: l.flags & LASERFLAG_NO_PREDICT == 0,
    }
}

/// A pickup snapshot object, by `NETOBJTYPE_*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickupObj<'a> {
    /// `NETOBJTYPE_PICKUP`
    Pickup(&'a NetObjPickup),
    /// `NETOBJTYPE_DDNETPICKUP`
    DDNetPickup(&'a NetObjDDNetPickup),
}

/// `CPickupData`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PickupData {
    pub pos: Vec2,
    pub type_: i32,
    pub subtype: i32,
    pub switch_number: i32,
    pub flags: i32,
}

/// `ExtractPickupInfo`.
pub fn extract_pickup_info(obj: PickupObj<'_>, ent_ex: Option<&NetObjEntityEx>) -> PickupData {
    match obj {
        PickupObj::DDNetPickup(p) => extract_pickup_info_ddnet(p),
        PickupObj::Pickup(p) => PickupData {
            pos: Vec2::new(p.x as f32, p.y as f32),
            type_: p.type_,
            subtype: p.subtype,
            switch_number: ent_ex.map_or(0, |e| e.switch_number),
            flags: 0,
        },
    }
}

/// `ExtractPickupInfoDDNet`.
pub fn extract_pickup_info_ddnet(p: &NetObjDDNetPickup) -> PickupData {
    PickupData {
        pos: Vec2::new(p.x as f32, p.y as f32),
        type_: p.type_,
        subtype: p.subtype,
        switch_number: p.switch_number,
        flags: p.flags,
    }
}
