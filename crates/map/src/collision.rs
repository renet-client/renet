//! Port of `game/collision.{h,cpp}` (`CCollision`): tile collision and the
//! DDRace tile queries.
//!
//! Float math keeps the original's `float` types and evaluation order, so
//! results are bit-identical. The tile arrays are copied out of the map at
//! construction (the original points into the map's data); the switch-type
//! normalisation the original performs on the map's data is written back to
//! the map too, so later readers of the map see the same tiles.
//!
//! `g_Config.m_SvOldTeleportHook` / `m_SvOldTeleportWeapons` are global config
//! reads in the original; here they are the public [`Collision::config`] fields.

use crate::layers::Layers;
use crate::map::Map;
use crate::mapitems::*;
use crate::math::{
    Vec2, absolute, clamp_f32, clamp_i32, direction, distance, length, mix, round_to_int,
    round_truncate,
};
use bytemuck::Pod;
use std::collections::BTreeMap;

/// `CANTMOVE_*` move restriction flags.
pub const CANTMOVE_LEFT: i32 = 1 << 0;
pub const CANTMOVE_RIGHT: i32 = 1 << 1;
pub const CANTMOVE_UP: i32 = 1 << 2;
pub const CANTMOVE_DOWN: i32 = 1 << 3;

/// `ClampVel`: zeroes velocity components that move into a restriction.
pub fn clamp_vel(move_restriction: i32, mut vel: Vec2) -> Vec2 {
    if vel.x > 0.0 && (move_restriction & CANTMOVE_RIGHT) != 0 {
        vel.x = 0.0;
    }
    if vel.x < 0.0 && (move_restriction & CANTMOVE_LEFT) != 0 {
        vel.x = 0.0;
    }
    if vel.y > 0.0 && (move_restriction & CANTMOVE_DOWN) != 0 {
        vel.y = 0.0;
    }
    if vel.y < 0.0 && (move_restriction & CANTMOVE_UP) != 0 {
        vel.y = 0.0;
    }
    vel
}

/// `ThroughOffset`: the 32-unit offset opposite to the main direction of travel.
pub fn through_offset(pos0: Vec2, pos1: Vec2) -> (i32, i32) {
    let x = pos0.x - pos1.x;
    let y = pos0.y - pos1.y;
    if absolute(x) > absolute(y) {
        if x < 0.0 { (-32, 0) } else { (32, 0) }
    } else if y < 0.0 {
        (0, -32)
    } else {
        (0, 32)
    }
}

const MR_DIR_HERE: i32 = 0;
const MR_DIR_RIGHT: i32 = 1;
const MR_DIR_DOWN: i32 = 2;
const MR_DIR_LEFT: i32 = 3;
const MR_DIR_UP: i32 = 4;
const NUM_MR_DIRS: i32 = 5;

fn move_restrictions_raw(tile: i32, flags: i32) -> i32 {
    let flags = flags & (TILEFLAG_XFLIP | TILEFLAG_YFLIP | TILEFLAG_ROTATE);
    match tile {
        TILE_STOP => match flags {
            ROTATION_0 => CANTMOVE_DOWN,
            ROTATION_90 => CANTMOVE_LEFT,
            ROTATION_180 => CANTMOVE_UP,
            ROTATION_270 => CANTMOVE_RIGHT,
            f if f == TILEFLAG_YFLIP ^ ROTATION_0 => CANTMOVE_UP,
            f if f == TILEFLAG_YFLIP ^ ROTATION_90 => CANTMOVE_RIGHT,
            f if f == TILEFLAG_YFLIP ^ ROTATION_180 => CANTMOVE_DOWN,
            f if f == TILEFLAG_YFLIP ^ ROTATION_270 => CANTMOVE_LEFT,
            _ => 0,
        },
        TILE_STOPS => match flags {
            f if f == ROTATION_0
                || f == ROTATION_180
                || f == TILEFLAG_YFLIP ^ ROTATION_0
                || f == TILEFLAG_YFLIP ^ ROTATION_180 =>
            {
                CANTMOVE_DOWN | CANTMOVE_UP
            }
            f if f == ROTATION_90
                || f == ROTATION_270
                || f == TILEFLAG_YFLIP ^ ROTATION_90
                || f == TILEFLAG_YFLIP ^ ROTATION_270 =>
            {
                CANTMOVE_LEFT | CANTMOVE_RIGHT
            }
            _ => 0,
        },
        TILE_STOPA => CANTMOVE_LEFT | CANTMOVE_RIGHT | CANTMOVE_UP | CANTMOVE_DOWN,
        _ => 0,
    }
}

fn move_restrictions_mask(direction: i32) -> i32 {
    match direction {
        MR_DIR_HERE => 0,
        MR_DIR_RIGHT => CANTMOVE_RIGHT,
        MR_DIR_DOWN => CANTMOVE_DOWN,
        MR_DIR_LEFT => CANTMOVE_LEFT,
        MR_DIR_UP => CANTMOVE_UP,
        _ => panic!("Invalid Direction: {direction}"),
    }
}

fn move_restrictions(direction: i32, tile: i32, flags: i32) -> i32 {
    let result = move_restrictions_raw(tile, flags);
    // Stoppers only block moving *onto* them, except one-way blockers, which
    // also block moving while standing on them.
    if direction == MR_DIR_HERE && tile == TILE_STOP {
        return result;
    }
    result & move_restrictions_mask(direction)
}

/// Global config the original reads through `g_Config`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CollisionConfig {
    /// `sv_old_teleport_hook`
    pub old_teleport_hook: bool,
    /// `sv_old_teleport_weapons`
    pub old_teleport_weapons: bool,
}

/// Result of the `Intersect*` line queries.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Intersection {
    /// The returned tile (0 if nothing was hit).
    pub tile: i32,
    /// `*pOutCollision`: the first colliding position, or `pos1`.
    pub collision: Vec2,
    /// `*pOutBeforeCollision`: the last free position, or `pos1`.
    pub before_collision: Vec2,
}

/// `CCollision`.
#[derive(Clone, Debug, Default)]
pub struct Collision {
    width: i32,
    height: i32,
    tiles: Option<Vec<Tile>>,
    tele: Option<Vec<TeleTile>>,
    speedup: Option<Vec<SpeedupTile>>,
    front: Option<Vec<Tile>>,
    switch: Option<Vec<SwitchTile>>,
    tune: Option<Vec<TuneTile>>,
    door: Option<Vec<DoorTile>>,
    /// `m_HighestSwitchNumber`.
    pub highest_switch_number: i32,
    // TILE_TELEIN
    tele_ins: BTreeMap<i32, Vec<Vec2>>,
    // TILE_TELEOUT
    tele_outs: BTreeMap<i32, Vec<Vec2>>,
    // TILE_TELECHECKOUT
    tele_check_outs: BTreeMap<i32, Vec<Vec2>>,
    // TILE_TELEINEVIL, TILE_TELECHECK, TILE_TELECHECKIN, TILE_TELECHECKINEVIL, TILE_TELEINHOOK
    tele_others: BTreeMap<i32, Vec<Vec2>>,
    has_hook_tele_ins: bool,
    /// The `g_Config` values the queries depend on.
    pub config: CollisionConfig,
}

fn layer_tiles<T: Pod>(map: &mut Map, data_index: i32) -> Option<Vec<T>> {
    let data = map.data(data_index)?;
    let n = data.len() / size_of::<T>() * size_of::<T>();
    Some(bytemuck::pod_collect_to_vec(&data[..n]))
}

impl Collision {
    /// `Init`: copies the game and physics layer tiles of `layers` out of `map`.
    pub fn new(map: &mut Map, layers: &Layers) -> Collision {
        let game = layers.game_layer(map).expect("map has no game layer");
        let mut col = Collision {
            width: game.width,
            height: game.height,
            ..Collision::default()
        };
        col.tiles = layer_tiles(map, game.data);
        let count = (col.width.wrapping_mul(col.height)).max(0) as usize;

        if let Some(tele) = layers.tele_layer(map) {
            col.tele = layer_tiles(map, tele.tele);
        }
        if let Some(speedup) = layers.speedup_layer(map) {
            col.speedup = layer_tiles(map, speedup.speedup);
        }
        let mut switch_data_index = None;
        if let Some(switch) = layers.switch_layer(map) {
            col.switch = layer_tiles(map, switch.switch);
            switch_data_index = Some(switch.switch);
            col.door = Some(vec![DoorTile::default(); count]);
        }
        if let Some(tune) = layers.tune_layer(map) {
            col.tune = layer_tiles(map, tune.tune);
        }
        if let Some(front) = layers.front_layer(map) {
            col.front = layer_tiles(map, front.front);
        }

        if let (Some(switch), Some(door)) = (col.switch.as_mut(), col.door.as_mut()) {
            for i in 0..count {
                if switch[i].number as i32 > col.highest_switch_number {
                    col.highest_switch_number = switch[i].number as i32;
                }
                door[i].number = switch[i].number;

                let index = switch[i].type_ as i32;
                if index <= TILE_NPH_ENABLE {
                    if (TILE_JUMP..=TILE_SUBTRACT_TIME).contains(&index)
                        || index == TILE_ALLOW_TELE_GUN
                        || index == TILE_ALLOW_BLUE_TELE_GUN
                    {
                        switch[i].type_ = index as u8;
                    } else {
                        switch[i].type_ = 0;
                    }
                }
            }
            // The original modifies the tiles in the map's data.
            if let Some(data) = switch_data_index.and_then(|index| map.data_mut(index)) {
                for (i, tile) in switch.iter().take(count).enumerate() {
                    data[i * size_of::<SwitchTile>() + 1] = tile.type_;
                }
            }
        }

        if let Some(tele) = &col.tele {
            for i in 0..count as i32 {
                let tile = tele[i as usize];
                let number = tile.number as i32;
                let type_ = tile.type_ as i32;
                if number != 0 && type_ != 0 {
                    let pos = Vec2::new(
                        (i % col.width) as f32 * 32.0 + 16.0,
                        (i / col.width) as f32 * 32.0 + 16.0,
                    );
                    if type_ == TILE_TELEIN {
                        col.tele_ins.entry(number - 1).or_default().push(pos);
                    } else if type_ == TILE_TELEOUT {
                        col.tele_outs.entry(number - 1).or_default().push(pos);
                    } else if type_ == TILE_TELECHECKOUT {
                        col.tele_check_outs.entry(number - 1).or_default().push(pos);
                    } else {
                        col.tele_others.entry(number - 1).or_default().push(pos);
                        if type_ == TILE_TELEINHOOK {
                            col.has_hook_tele_ins = true;
                        }
                    }
                }
            }
        }
        col
    }

    fn tiles(&self) -> &[Tile] {
        self.tiles.as_deref().expect("game layer tiles missing")
    }

    /// `FillAntibot`: the game layer reduced to solid/death/nohook/nolaser tiles.
    pub fn antibot_tiles(&self) -> Vec<u8> {
        let tiles = self.tiles();
        (0..(self.width * self.height) as usize)
            .map(|i| {
                let index = tiles[i].index as i32;
                if (TILE_SOLID..=TILE_NOLASER).contains(&index) {
                    index as u8
                } else {
                    0
                }
            })
            .collect()
    }

    /// `CheckPoint`.
    pub fn check_point(&self, x: f32, y: f32) -> bool {
        self.is_solid(round_to_int(x), round_to_int(y)) != 0
    }
    /// `CheckPoint(vec2)`.
    pub fn check_point_v(&self, pos: Vec2) -> bool {
        self.check_point(pos.x, pos.y)
    }
    /// `GetCollisionAt`.
    pub fn get_collision_at(&self, x: f32, y: f32) -> i32 {
        self.get_tile(round_to_int(x), round_to_int(y))
    }
    /// `GetFrontCollisionAt`.
    pub fn get_front_collision_at(&self, x: f32, y: f32) -> i32 {
        self.get_front_tile(round_to_int(x), round_to_int(y))
    }
    /// `GetWidth`.
    pub fn width(&self) -> i32 {
        self.width
    }
    /// `GetHeight`.
    pub fn height(&self) -> i32 {
        self.height
    }

    /// `GetMoveRestrictions`. `switch_active` is `pfnSwitchActive` (with its user pointer).
    pub fn get_move_restrictions(
        &self,
        switch_active: Option<&dyn Fn(u8) -> bool>,
        pos: Vec2,
        distance: f32,
        override_center_tile_index: i32,
    ) -> i32 {
        const DIRECTIONS: [Vec2; NUM_MR_DIRS as usize] = [
            Vec2::new(0.0, 0.0),
            Vec2::new(1.0, 0.0),
            Vec2::new(0.0, 1.0),
            Vec2::new(-1.0, 0.0),
            Vec2::new(0.0, -1.0),
        ];
        assert!(
            (0.0..=32.0).contains(&distance),
            "Invalid Distance: {distance}"
        );
        let mut restrictions = 0;
        for d in 0..NUM_MR_DIRS {
            let mod_pos = pos + DIRECTIONS[d as usize] * distance;
            let mut mod_map_index = self.get_pure_map_index_v(mod_pos);
            if d == MR_DIR_HERE && override_center_tile_index >= 0 {
                mod_map_index = override_center_tile_index;
            }
            for front in 0..2 {
                let (tile, flags) = if front == 0 {
                    (
                        self.get_tile_index(mod_map_index),
                        self.get_tile_flags(mod_map_index),
                    )
                } else {
                    (
                        self.get_front_tile_index(mod_map_index),
                        self.get_front_tile_flags(mod_map_index),
                    )
                };
                restrictions |= move_restrictions(d, tile, flags);
            }
            if let Some(switch_active) = switch_active {
                let door = self.get_door_tile(mod_map_index);
                if door.number as i32 <= self.highest_switch_number && switch_active(door.number) {
                    restrictions |= move_restrictions(d, door.index as i32, door.flags as i32);
                }
            }
        }
        restrictions
    }

    /// `GetMoveRestrictions(Pos, Distance)` without switches.
    pub fn get_move_restrictions_simple(&self, pos: Vec2, distance: f32) -> i32 {
        self.get_move_restrictions(None, pos, distance, -1)
    }

    /// `GetTile`: the collision tile (solid, death, nohook, nolaser) at a world position.
    pub fn get_tile(&self, x: i32, y: i32) -> i32 {
        let Some(tiles) = &self.tiles else {
            return 0;
        };
        let nx = clamp_i32(x / 32, 0, self.width - 1);
        let ny = clamp_i32(y / 32, 0, self.height - 1);
        let index = (ny * self.width + nx) as usize;
        let tile = tiles[index].index as i32;
        if (TILE_SOLID..=TILE_NOLASER).contains(&tile) {
            tile
        } else {
            0
        }
    }

    fn line_end(pos0: Vec2, pos1: Vec2) -> i32 {
        let distance = distance(pos0, pos1);
        (distance + 1.0) as i32
    }

    fn hit(tile: i32, pos: Vec2, last: Vec2) -> Intersection {
        Intersection {
            tile,
            collision: pos,
            before_collision: last,
        }
    }

    fn miss(pos1: Vec2) -> Intersection {
        Intersection {
            tile: 0,
            collision: pos1,
            before_collision: pos1,
        }
    }

    /// `IntersectLine`.
    pub fn intersect_line(&self, pos0: Vec2, pos1: Vec2) -> Intersection {
        let end = Self::line_end(pos0, pos1);
        let mut last = pos0;
        for i in 0..=end {
            let a = i as f32 / end as f32;
            let pos = mix(pos0, pos1, a);
            let ix = round_to_int(pos.x);
            let iy = round_to_int(pos.y);
            if self.check_point(ix as f32, iy as f32) {
                return Self::hit(self.get_collision_at(ix as f32, iy as f32), pos, last);
            }
            last = pos;
        }
        Self::miss(pos1)
    }

    /// `IntersectLineTeleHook`. Returns the intersection and, when `want_tele_nr`
    /// (a non-null `pTeleNr`), the last tele number read.
    pub fn intersect_line_tele_hook(
        &self,
        pos0: Vec2,
        pos1: Vec2,
        want_tele_nr: bool,
    ) -> (Intersection, Option<i32>) {
        let end = Self::line_end(pos0, pos1);
        let mut last = pos0;
        let (dx, dy) = through_offset(pos0, pos1);
        let mut tele_nr = None;
        for i in 0..=end {
            let a = i as f32 / end as f32;
            let pos = mix(pos0, pos1, a);
            let ix = round_to_int(pos.x);
            let iy = round_to_int(pos.y);

            let index = self.get_pure_map_index_v(pos);
            if want_tele_nr {
                let nr = if self.config.old_teleport_hook {
                    self.is_teleport(index)
                } else {
                    self.is_teleport_hook(index)
                };
                tele_nr = Some(nr);
                if nr != 0 {
                    return (Self::hit(TILE_TELEINHOOK, pos, last), tele_nr);
                }
            }

            let mut hit = 0;
            if self.check_point(ix as f32, iy as f32) {
                if !self.is_through(ix, iy, dx, dy, pos0, pos1) {
                    hit = self.get_collision_at(ix as f32, iy as f32);
                }
            } else if self.is_hook_blocker(ix, iy, pos0, pos1) {
                hit = TILE_NOHOOK;
            }
            if hit != 0 {
                return (Self::hit(hit, pos, last), tele_nr);
            }
            last = pos;
        }
        (Self::miss(pos1), tele_nr)
    }

    /// `IntersectLineTeleWeapon`, see [`Self::intersect_line_tele_hook`].
    pub fn intersect_line_tele_weapon(
        &self,
        pos0: Vec2,
        pos1: Vec2,
        want_tele_nr: bool,
    ) -> (Intersection, Option<i32>) {
        let end = Self::line_end(pos0, pos1);
        let mut last = pos0;
        let mut tele_nr = None;
        for i in 0..=end {
            let a = i as f32 / end as f32;
            let pos = mix(pos0, pos1, a);
            let ix = round_to_int(pos.x);
            let iy = round_to_int(pos.y);

            let index = self.get_pure_map_index_v(pos);
            if want_tele_nr {
                let nr = if self.config.old_teleport_weapons {
                    self.is_teleport(index)
                } else {
                    self.is_teleport_weapon(index)
                };
                tele_nr = Some(nr);
                if nr != 0 {
                    return (Self::hit(TILE_TELEINWEAPON, pos, last), tele_nr);
                }
            }

            if self.check_point(ix as f32, iy as f32) {
                return (
                    Self::hit(self.get_collision_at(ix as f32, iy as f32), pos, last),
                    tele_nr,
                );
            }
            last = pos;
        }
        (Self::miss(pos1), tele_nr)
    }

    /// `MovePoint`: returns the number of bounces.
    pub fn move_point(&self, inout_pos: &mut Vec2, inout_vel: &mut Vec2, elasticity: f32) -> i32 {
        let mut bounces = 0;
        let pos = *inout_pos;
        let vel = *inout_vel;
        if self.check_point_v(pos + vel) {
            let mut affected = 0;
            if self.check_point(pos.x + vel.x, pos.y) {
                inout_vel.x *= -elasticity;
                bounces += 1;
                affected += 1;
            }
            if self.check_point(pos.x, pos.y + vel.y) {
                inout_vel.y *= -elasticity;
                bounces += 1;
                affected += 1;
            }
            if affected == 0 {
                inout_vel.x *= -elasticity;
                inout_vel.y *= -elasticity;
            }
        } else {
            *inout_pos = pos + vel;
        }
        bounces
    }

    /// `TestBox`.
    pub fn test_box(&self, pos: Vec2, size: Vec2) -> bool {
        let size = size * 0.5;
        self.check_point(pos.x - size.x, pos.y - size.y)
            || self.check_point(pos.x + size.x, pos.y - size.y)
            || self.check_point(pos.x - size.x, pos.y + size.y)
            || self.check_point(pos.x + size.x, pos.y + size.y)
    }

    /// `IsOnGround`.
    pub fn is_on_ground(&self, pos: Vec2, size: f32) -> bool {
        self.check_point(pos.x + size / 2.0, pos.y + size / 2.0 + 5.0)
            || self.check_point(pos.x - size / 2.0, pos.y + size / 2.0 + 5.0)
    }

    /// `MoveBox`. `grounded` is `pGrounded`: only ever set to true.
    pub fn move_box(
        &self,
        inout_pos: &mut Vec2,
        inout_vel: &mut Vec2,
        size: Vec2,
        elasticity: Vec2,
        mut grounded: Option<&mut bool>,
    ) {
        let mut pos = *inout_pos;
        let mut vel = *inout_vel;

        let distance = length(vel);
        let max = round_truncate(distance);

        if distance > 0.00001 {
            let fraction = 1.0 / max.wrapping_add(1) as f32;
            let elasticity_x = clamp_f32(elasticity.x, -1.0, 1.0);
            let elasticity_y = clamp_f32(elasticity.y, -1.0, 1.0);

            let mut i = 0;
            while i <= max {
                // Stop early once the obstacles hit reduced the speed to exactly 0.
                if vel == Vec2::new(0.0, 0.0) {
                    break;
                }
                let mut new_pos = pos + vel * fraction;
                // The fraction can be too small to have an effect.
                if new_pos == pos {
                    break;
                }

                if self.test_box(Vec2::new(new_pos.x, new_pos.y), size) {
                    let mut hits = 0;
                    if self.test_box(Vec2::new(pos.x, new_pos.y), size) {
                        if elasticity_y > 0.0
                            && vel.y > 0.0
                            && let Some(g) = grounded.as_deref_mut()
                        {
                            *g = true;
                        }
                        new_pos.y = pos.y;
                        vel.y *= -elasticity_y;
                        hits += 1;
                    }
                    if self.test_box(Vec2::new(new_pos.x, pos.y), size) {
                        new_pos.x = pos.x;
                        vel.x *= -elasticity_x;
                        hits += 1;
                    }
                    // neither test collided: a real corner case
                    if hits == 0 {
                        if elasticity_y > 0.0
                            && vel.y > 0.0
                            && let Some(g) = grounded.as_deref_mut()
                        {
                            *g = true;
                        }
                        new_pos.y = pos.y;
                        vel.y *= -elasticity_y;
                        new_pos.x = pos.x;
                        vel.x *= -elasticity_x;
                    }
                }
                pos = new_pos;
                i += 1;
            }
        }

        *inout_pos = pos;
        *inout_vel = vel;
    }

    /// `SetCollisionAt`.
    pub fn set_collision_at(&mut self, x: f32, y: f32, index: i32) {
        let nx = clamp_i32(round_to_int(x) / 32, 0, self.width - 1);
        let ny = clamp_i32(round_to_int(y) / 32, 0, self.height - 1);
        let i = (ny * self.width + nx) as usize;
        self.tiles.as_mut().expect("game layer tiles missing")[i].index = index as u8;
    }

    /// `SetDoorCollisionAt`.
    pub fn set_door_collision_at(&mut self, x: f32, y: f32, type_: u8, flags: u8, number: u8) {
        let (width, height) = (self.width, self.height);
        let Some(door) = self.door.as_mut() else {
            return;
        };
        let nx = clamp_i32(round_to_int(x) / 32, 0, width - 1);
        let ny = clamp_i32(round_to_int(y) / 32, 0, height - 1);
        door[(ny * width + nx) as usize] = DoorTile {
            index: type_,
            flags,
            number,
        };
    }

    /// `GetDoorTile`.
    pub fn get_door_tile(&self, index: i32) -> DoorTile {
        match &self.door {
            Some(door) if index >= 0 && door[index as usize].index != 0 => door[index as usize],
            _ => DoorTile::default(),
        }
    }

    /// `IntersectNoLaser`.
    pub fn intersect_no_laser(&self, pos0: Vec2, pos1: Vec2) -> Intersection {
        let distance = distance(pos0, pos1);
        let mut last = pos0;
        let distance_rounded = distance.ceil() as i32;
        for i in 0..distance_rounded {
            let a = i as f32 / distance;
            let pos = mix(pos0, pos1, a);
            let nx = clamp_i32(round_to_int(pos.x) / 32, 0, self.width - 1);
            let ny = clamp_i32(round_to_int(pos.y) / 32, 0, self.height - 1);
            let index = self.get_index(nx, ny);
            if index == TILE_SOLID
                || index == TILE_NOHOOK
                || index == TILE_NOLASER
                || self.get_front_index(nx, ny) == TILE_NOLASER
            {
                let tile = if self.get_front_index(nx, ny) == TILE_NOLASER {
                    self.get_front_collision_at(pos.x, pos.y)
                } else {
                    self.get_collision_at(pos.x, pos.y)
                };
                return Self::hit(tile, pos, last);
            }
            last = pos;
        }
        Self::miss(pos1)
    }

    /// `IntersectNoLaserNoWalls`.
    pub fn intersect_no_laser_no_walls(&self, pos0: Vec2, pos1: Vec2) -> Intersection {
        let distance = distance(pos0, pos1);
        let mut last = pos0;
        let distance_rounded = distance.ceil() as i32;
        for i in 0..distance_rounded {
            let a = i as f32 / distance;
            let pos = mix(pos0, pos1, a);
            let (ix, iy) = (round_to_int(pos.x), round_to_int(pos.y));
            if self.is_no_laser(ix, iy) != 0 || self.is_front_no_laser(ix, iy) != 0 {
                let tile = if self.is_no_laser(ix, iy) != 0 {
                    self.get_collision_at(pos.x, pos.y)
                } else {
                    self.get_front_collision_at(pos.x, pos.y)
                };
                return Self::hit(tile, pos, last);
            }
            last = pos;
        }
        Self::miss(pos1)
    }

    /// `IntersectAir`: -1 when entering air.
    pub fn intersect_air(&self, pos0: Vec2, pos1: Vec2) -> Intersection {
        let distance = distance(pos0, pos1);
        let mut last = pos0;
        let distance_rounded = distance.ceil() as i32;
        for i in 0..distance_rounded {
            let a = i as f32 / distance;
            let pos = mix(pos0, pos1, a);
            let (ix, iy) = (round_to_int(pos.x), round_to_int(pos.y));
            let air = self.get_tile(ix, iy) == 0 && self.get_front_tile(ix, iy) == 0;
            if self.is_solid(ix, iy) != 0 || air {
                let tile = if air {
                    -1
                } else if self.get_tile(ix, iy) == 0 {
                    self.get_tile(ix, iy)
                } else {
                    self.get_front_tile(ix, iy)
                };
                return Self::hit(tile, pos, last);
            }
            last = pos;
        }
        Self::miss(pos1)
    }

    /// `GetIndex(x, y)`: game tile index at tile coordinates (unchecked).
    pub fn get_index(&self, nx: i32, ny: i32) -> i32 {
        self.tiles()[(ny * self.width + nx) as usize].index as i32
    }

    /// `GetIndex(PrevPos, Pos)`: first map index on the segment that has a tele
    /// layer or a speedup tile, or -1.
    pub fn get_index_between(&self, prev_pos: Vec2, pos: Vec2) -> i32 {
        let distance = distance(prev_pos, pos);
        let hit = |nx: i32, ny: i32| {
            let index = ny * self.width + nx;
            self.tele.is_some()
                || self
                    .speedup
                    .as_ref()
                    .is_some_and(|s| s[index as usize].force > 0)
        };
        if distance == 0.0 {
            let nx = clamp_i32(pos.x as i32 / 32, 0, self.width - 1);
            let ny = clamp_i32(pos.y as i32 / 32, 0, self.height - 1);
            if hit(nx, ny) {
                return ny * self.width + nx;
            }
        }
        let distance_rounded = distance.ceil() as i32;
        for i in 0..distance_rounded {
            let a = i as f32 / distance;
            let tmp = mix(prev_pos, pos, a);
            let nx = clamp_i32(tmp.x as i32 / 32, 0, self.width - 1);
            let ny = clamp_i32(tmp.y as i32 / 32, 0, self.height - 1);
            if hit(nx, ny) {
                return ny * self.width + nx;
            }
        }
        -1
    }

    /// `GetFrontIndex(x, y)`.
    pub fn get_front_index(&self, nx: i32, ny: i32) -> i32 {
        match &self.front {
            Some(front) => front[(ny * self.width + nx) as usize].index as i32,
            None => 0,
        }
    }

    /// `GetMoveRestrictions` direction helper exposed as `GetPureMapIndex(x, y)`.
    pub fn get_pure_map_index(&self, x: f32, y: f32) -> i32 {
        let nx = clamp_i32(round_to_int(x) / 32, 0, self.width - 1);
        let ny = clamp_i32(round_to_int(y) / 32, 0, self.height - 1);
        ny * self.width + nx
    }

    /// `GetPureMapIndex(vec2)`.
    pub fn get_pure_map_index_v(&self, pos: Vec2) -> i32 {
        self.get_pure_map_index(pos.x, pos.y)
    }

    /// `GetFrontTile`: death or nolaser front tile at a world position.
    pub fn get_front_tile(&self, x: i32, y: i32) -> i32 {
        let Some(front) = &self.front else {
            return 0;
        };
        let nx = clamp_i32(x / 32, 0, self.width - 1);
        let ny = clamp_i32(y / 32, 0, self.height - 1);
        let index = front[(ny * self.width + nx) as usize].index as i32;
        if index == TILE_DEATH || index == TILE_NOLASER {
            index
        } else {
            0
        }
    }

    /// `Entity`: the entity id (tile index minus `ENTITY_OFFSET`) at tile
    /// coordinates in a layer. Panics for a layer the map does not have, where
    /// the original dereferences a null pointer.
    pub fn entity(&self, x: i32, y: i32, layer: i32) -> i32 {
        if x < 0 || x >= self.width || y < 0 || y >= self.height {
            return 0;
        }
        let index = (y * self.width + x) as usize;
        let value = match layer {
            LAYER_GAME => self.tiles()[index].index,
            LAYER_FRONT => self.front.as_ref().expect("no front layer")[index].index,
            LAYER_SWITCH => self.switch.as_ref().expect("no switch layer")[index].type_,
            LAYER_TELE => self.tele.as_ref().expect("no tele layer")[index].type_,
            LAYER_SPEEDUP => self.speedup.as_ref().expect("no speedup layer")[index].type_,
            LAYER_TUNE => self.tune.as_ref().expect("no tune layer")[index].type_,
            _ => panic!("Invalid Layer: {layer}"),
        };
        value as i32 - ENTITY_OFFSET
    }

    /// `GetMapIndices`: map indices with special tiles along the segment.
    /// The `max_indices` limit lets one index past it through, like the original.
    pub fn get_map_indices(&self, prev_pos: Vec2, pos: Vec2, max_indices: u32) -> Vec<i32> {
        let mut indices = Vec::new();
        let d = distance(prev_pos, pos);
        let end = (d + 1.0) as i32;
        if d == 0.0 {
            let nx = clamp_i32(pos.x as i32 / 32, 0, self.width - 1);
            let ny = clamp_i32(pos.y as i32 / 32, 0, self.height - 1);
            let index = ny * self.width + nx;
            if self.tile_exists(index) {
                indices.push(index);
            }
            return indices;
        }
        let mut last_index = 0;
        for i in 0..end {
            let a = i as f32 / d;
            let tmp = mix(prev_pos, pos, a);
            let nx = clamp_i32(tmp.x as i32 / 32, 0, self.width - 1);
            let ny = clamp_i32(tmp.y as i32 / 32, 0, self.height - 1);
            let index = ny * self.width + nx;
            if self.tile_exists(index) && last_index != index {
                if max_indices != 0 && indices.len() > max_indices as usize {
                    return indices;
                }
                indices.push(index);
                last_index = index;
            }
        }
        indices
    }

    /// `GetMapIndex`: the map index at `pos` if it has a special tile, else -1.
    pub fn get_map_index(&self, pos: Vec2) -> i32 {
        #[allow(clippy::neg_cmp_op_on_partial_ord)] // NaN must take this branch
        fn tile_index_from_coord(coord: f32, size: i32) -> i32 {
            if !(coord > 0.0) {
                return 0;
            }
            (coord as f64 / 32.0).min((size - 1) as f64) as i32
        }
        let nx = tile_index_from_coord(pos.x, self.width);
        let ny = tile_index_from_coord(pos.y, self.height);
        let index = ny * self.width + nx;
        if self.tile_exists(index) { index } else { -1 }
    }

    /// `TileExists`: whether the map index holds a tile that does something.
    pub fn tile_exists(&self, index: i32) -> bool {
        if index < 0 {
            return false;
        }
        let i = index as usize;
        let special = |t: i32| {
            (TILE_FREEZE..=TILE_TELE_LASER_DISABLE).contains(&t)
                || (TILE_LFREEZE..=TILE_LUNFREEZE).contains(&t)
        };
        if special(self.tiles()[i].index as i32) {
            return true;
        }
        if let Some(front) = &self.front
            && special(front[i].index as i32)
        {
            return true;
        }
        if let Some(tele) = &self.tele {
            let t = tele[i].type_ as i32;
            if t == TILE_TELEIN
                || t == TILE_TELEINEVIL
                || t == TILE_TELECHECKINEVIL
                || t == TILE_TELECHECK
                || t == TILE_TELECHECKIN
            {
                return true;
            }
        }
        if self.speedup.as_ref().is_some_and(|s| s[i].force > 0) {
            return true;
        }
        if self.door.as_ref().is_some_and(|d| d[i].index != 0) {
            return true;
        }
        if self.switch.as_ref().is_some_and(|s| s[i].type_ != 0) {
            return true;
        }
        if self.tune.as_ref().is_some_and(|t| t[i].type_ != 0) {
            return true;
        }
        self.tile_exists_next(index)
    }

    /// `TileExistsNext`: whether a neighbouring tile is a stopper facing this one.
    pub fn tile_exists_next(&self, index: i32) -> bool {
        if index < 0 {
            return false;
        }
        let count = self.width * self.height;
        let left = (if index - 1 > 0 { index - 1 } else { index }) as usize;
        let right = (if index + 1 < count { index + 1 } else { index }) as usize;
        let below = (if index + self.width < count {
            index + self.width
        } else {
            index
        }) as usize;
        let above = (if index - self.width > 0 {
            index - self.width
        } else {
            index
        }) as usize;

        // `(BelowFlags | ROTATION_180 | ROTATION_0)` in the original is always true.
        fn stops_lr(index: impl Fn(usize) -> i32, left: usize, right: usize) -> bool {
            index(right) == TILE_STOPA
                || index(left) == TILE_STOPA
                || index(right) == TILE_STOPS
                || index(left) == TILE_STOPS
        }
        fn stops_ud(
            index: impl Fn(usize) -> i32,
            flags: impl Fn(usize) -> i32,
            below: usize,
            above: usize,
        ) -> bool {
            index(below) == TILE_STOPA
                || index(above) == TILE_STOPA
                || ((index(below) == TILE_STOPS || index(above) == TILE_STOPS)
                    && (flags(below) | ROTATION_180 | ROTATION_0) != 0)
        }
        fn stop_facing(
            index: impl Fn(usize) -> i32,
            flags: impl Fn(usize) -> i32,
            left: usize,
            right: usize,
            below: usize,
            above: usize,
        ) -> (bool, bool) {
            (
                (index(right) == TILE_STOP && flags(right) == ROTATION_270)
                    || (index(left) == TILE_STOP && flags(left) == ROTATION_90),
                (index(below) == TILE_STOP && flags(below) == ROTATION_0)
                    || (index(above) == TILE_STOP && flags(above) == ROTATION_180),
            )
        }

        let tiles = self.tiles();
        let ti = |i: usize| tiles[i].index as i32;
        let tf = |i: usize| tiles[i].flags as i32;
        let (lr, ud) = stop_facing(ti, tf, left, right, below, above);
        if lr || ud || stops_lr(ti, left, right) || stops_ud(ti, tf, below, above) {
            return true;
        }
        if let Some(front) = &self.front {
            let fi = |i: usize| front[i].index as i32;
            let ff = |i: usize| front[i].flags as i32;
            if stops_lr(fi, left, right) || stops_ud(fi, ff, below, above) {
                return true;
            }
            let (lr, ud) = stop_facing(fi, ff, left, right, below, above);
            if lr || ud {
                return true;
            }
        }
        if let Some(door) = &self.door {
            let di = |i: usize| door[i].index as i32;
            let df = |i: usize| door[i].flags as i32;
            if stops_lr(di, left, right) || stops_ud(di, df, below, above) {
                return true;
            }
            let (lr, ud) = stop_facing(di, df, left, right, below, above);
            if lr || ud {
                return true;
            }
        }
        false
    }

    /// `GetPos`: centre of the tile with this map index (`(0, 0)` for negative indices).
    pub fn get_pos(&self, index: i32) -> Vec2 {
        if index < 0 {
            return Vec2::new(0.0, 0.0);
        }
        let x = index % self.width;
        let y = index / self.width;
        Vec2::new((x * 32 + 16) as f32, (y * 32 + 16) as f32)
    }

    /// `GetTileIndex`.
    pub fn get_tile_index(&self, index: i32) -> i32 {
        if index < 0 {
            return 0;
        }
        self.tiles()[index as usize].index as i32
    }

    /// `GetFrontTileIndex`.
    pub fn get_front_tile_index(&self, index: i32) -> i32 {
        match &self.front {
            Some(front) if index >= 0 => front[index as usize].index as i32,
            _ => 0,
        }
    }

    /// `GetTileFlags`.
    pub fn get_tile_flags(&self, index: i32) -> i32 {
        if index < 0 {
            return 0;
        }
        self.tiles()[index as usize].flags as i32
    }

    /// `GetFrontTileFlags`.
    pub fn get_front_tile_flags(&self, index: i32) -> i32 {
        match &self.front {
            Some(front) if index >= 0 => front[index as usize].flags as i32,
            _ => 0,
        }
    }

    fn tele_number_if(&self, index: i32, type_: i32) -> i32 {
        match &self.tele {
            Some(tele) if index >= 0 && tele[index as usize].type_ as i32 == type_ => {
                tele[index as usize].number as i32
            }
            _ => 0,
        }
    }

    /// `IsTeleport`: tele number of a TILE_TELEIN.
    pub fn is_teleport(&self, index: i32) -> i32 {
        self.tele_number_if(index, TILE_TELEIN)
    }
    /// `IsEvilTeleport`.
    pub fn is_evil_teleport(&self, index: i32) -> i32 {
        self.tele_number_if(index, TILE_TELEINEVIL)
    }
    /// `IsCheckTeleport`.
    pub fn is_check_teleport(&self, index: i32) -> bool {
        matches!(&self.tele, Some(tele) if index >= 0 && tele[index as usize].type_ as i32 == TILE_TELECHECKIN)
    }
    /// `IsCheckEvilTeleport`.
    pub fn is_check_evil_teleport(&self, index: i32) -> bool {
        matches!(&self.tele, Some(tele) if index >= 0 && tele[index as usize].type_ as i32 == TILE_TELECHECKINEVIL)
    }
    /// `IsTeleCheckpoint`.
    pub fn is_tele_checkpoint(&self, index: i32) -> i32 {
        self.tele_number_if(index, TILE_TELECHECK)
    }
    /// `IsTeleportWeapon`.
    pub fn is_teleport_weapon(&self, index: i32) -> i32 {
        self.tele_number_if(index, TILE_TELEINWEAPON)
    }
    /// `IsTeleportHook`.
    pub fn is_teleport_hook(&self, index: i32) -> i32 {
        self.tele_number_if(index, TILE_TELEINHOOK)
    }

    /// `IsSpeedup`. Panics on a negative index like the original's assertion.
    pub fn is_speedup(&self, index: i32) -> bool {
        assert!(index >= 0, "Invalid speedup index {index}");
        self.speedup
            .as_ref()
            .is_some_and(|s| s[index as usize].force > 0)
    }

    /// `IsTune`: tune zone number.
    pub fn is_tune(&self, index: i32) -> i32 {
        match &self.tune {
            Some(tune) if index >= 0 && tune[index as usize].type_ != 0 => {
                tune[index as usize].number as i32
            }
            _ => 0,
        }
    }

    /// `GetSpeedup`: `(dir, force, max_speed, type)`, `None` where the original
    /// leaves its out-parameters untouched.
    pub fn get_speedup(&self, index: i32) -> Option<(Vec2, i32, i32, i32)> {
        let speedup = self.speedup.as_ref().filter(|_| index >= 0)?;
        let tile = speedup[index as usize];
        let angle = tile.angle as f32 * (crate::math::PI / 180.0);
        Some((
            direction(angle),
            tile.force as i32,
            tile.max_speed as i32,
            tile.type_ as i32,
        ))
    }

    /// `GetSwitchType`.
    pub fn get_switch_type(&self, index: i32) -> i32 {
        match &self.switch {
            Some(switch) if index >= 0 && switch[index as usize].type_ > 0 => {
                switch[index as usize].type_ as i32
            }
            _ => 0,
        }
    }

    /// `GetSwitchNumber`.
    pub fn get_switch_number(&self, index: i32) -> i32 {
        match &self.switch {
            Some(switch) if index >= 0 => {
                let tile = switch[index as usize];
                if tile.type_ > 0
                    && tile.number > 0
                    && tile.number as i32 <= self.highest_switch_number
                {
                    tile.number as i32
                } else {
                    0
                }
            }
            _ => 0,
        }
    }

    /// `GetSwitchDelay`.
    pub fn get_switch_delay(&self, index: i32) -> i32 {
        match &self.switch {
            Some(switch) if index >= 0 && switch[index as usize].type_ > 0 => {
                switch[index as usize].delay as i32
            }
            _ => 0,
        }
    }

    /// `IsSolid`.
    pub fn is_solid(&self, x: i32, y: i32) -> i32 {
        let index = self.get_tile(x, y);
        (index == TILE_SOLID || index == TILE_NOHOOK) as i32
    }

    fn through_dir_matches(flags: i32, pos0: Vec2, pos1: Vec2, inverted: bool) -> bool {
        let (a, b) = if inverted { (pos1, pos0) } else { (pos0, pos1) };
        (flags == ROTATION_0 && a.y > b.y)
            || (flags == ROTATION_90 && a.x < b.x)
            || (flags == ROTATION_180 && a.y < b.y)
            || (flags == ROTATION_270 && a.x > b.x)
    }

    /// `IsThrough`.
    pub fn is_through(
        &self,
        x: i32,
        y: i32,
        offset_x: i32,
        offset_y: i32,
        pos0: Vec2,
        pos1: Vec2,
    ) -> bool {
        let index = self.get_pure_map_index(x as f32, y as f32) as usize;
        if let Some(front) = &self.front {
            let f = front[index];
            if f.index as i32 == TILE_THROUGH_ALL || f.index as i32 == TILE_THROUGH_CUT {
                return true;
            }
            if f.index as i32 == TILE_THROUGH_DIR
                && Self::through_dir_matches(f.flags as i32, pos0, pos1, false)
            {
                return true;
            }
        }
        let offset_index = self.get_pure_map_index(
            x.wrapping_add(offset_x) as f32,
            y.wrapping_add(offset_y) as f32,
        ) as usize;
        self.tiles()[offset_index].index as i32 == TILE_THROUGH
            || self
                .front
                .as_ref()
                .is_some_and(|f| f[offset_index].index as i32 == TILE_THROUGH)
    }

    /// `IsHookBlocker`.
    pub fn is_hook_blocker(&self, x: i32, y: i32, pos0: Vec2, pos1: Vec2) -> bool {
        let index = self.get_pure_map_index(x as f32, y as f32) as usize;
        let tile = self.tiles()[index];
        if tile.index as i32 == TILE_THROUGH_ALL
            || self
                .front
                .as_ref()
                .is_some_and(|f| f[index].index as i32 == TILE_THROUGH_ALL)
        {
            return true;
        }
        // The hook blocker checks are the IsThrough directions inverted.
        if tile.index as i32 == TILE_THROUGH_DIR
            && Self::through_dir_matches(tile.flags as i32, pos0, pos1, true)
        {
            return true;
        }
        if let Some(front) = &self.front {
            let f = front[index];
            if f.index as i32 == TILE_THROUGH_DIR
                && Self::through_dir_matches(f.flags as i32, pos0, pos1, true)
            {
                return true;
            }
        }
        false
    }

    /// `IsWallJump`.
    pub fn is_wall_jump(&self, index: i32) -> i32 {
        if index < 0 {
            return 0;
        }
        (self.tiles()[index as usize].index as i32 == TILE_WALLJUMP) as i32
    }

    /// `IsNoLaser`.
    pub fn is_no_laser(&self, x: i32, y: i32) -> i32 {
        (self.get_tile(x, y) == TILE_NOLASER) as i32
    }

    /// `IsFrontNoLaser`.
    pub fn is_front_no_laser(&self, x: i32, y: i32) -> i32 {
        (self.get_front_tile(x, y) == TILE_NOLASER) as i32
    }

    /// `IsTimeCheckpoint`: checkpoint number or -1.
    pub fn is_time_checkpoint(&self, index: i32) -> i32 {
        if index < 0 {
            return -1;
        }
        let z = self.tiles()[index as usize].index as i32;
        if (TILE_TIME_CHECKPOINT_FIRST..=TILE_TIME_CHECKPOINT_LAST).contains(&z) {
            z - TILE_TIME_CHECKPOINT_FIRST
        } else {
            -1
        }
    }

    /// `IsFrontTimeCheckpoint`.
    pub fn is_front_time_checkpoint(&self, index: i32) -> i32 {
        let Some(front) = self.front.as_ref().filter(|_| index >= 0) else {
            return -1;
        };
        let z = front[index as usize].index as i32;
        if (TILE_TIME_CHECKPOINT_FIRST..=TILE_TIME_CHECKPOINT_LAST).contains(&z) {
            z - TILE_TIME_CHECKPOINT_FIRST
        } else {
            -1
        }
    }

    /// `MoverSpeed`: for CP tiles returns the tile and its speed, `None`
    /// (the original returns 0 and leaves `*pSpeed` alone) otherwise.
    pub fn mover_speed(&self, x: i32, y: i32) -> Option<(i32, Vec2)> {
        let nx = clamp_i32(x / 32, 0, self.width - 1);
        let ny = clamp_i32(y / 32, 0, self.height - 1);
        let tile = self.tiles()[(ny * self.width + nx) as usize];
        let index = tile.index as i32;
        if index != TILE_CP && index != TILE_CP_F {
            return None;
        }
        let mut target = match tile.flags as i32 {
            ROTATION_0 => Vec2::new(0.0, -4.0),
            ROTATION_90 => Vec2::new(4.0, 0.0),
            ROTATION_180 => Vec2::new(0.0, 4.0),
            ROTATION_270 => Vec2::new(-4.0, 0.0),
            _ => Vec2::new(0.0, 0.0),
        };
        if index == TILE_CP_F {
            target *= 4.0;
        }
        Some((index, target))
    }

    /// `HasHookTeleIns`.
    pub fn has_hook_tele_ins(&self) -> bool {
        self.has_hook_tele_ins || (self.config.old_teleport_hook && !self.tele_ins.is_empty())
    }

    /// `TeleAllGet`: the `offset`-th teleporter of `number` across ins, outs,
    /// checkpoint outs and others, or `(-1, -1)`.
    pub fn tele_all_get(&self, number: i32, mut offset: usize) -> Vec2 {
        for list in [
            &self.tele_ins,
            &self.tele_outs,
            &self.tele_check_outs,
            &self.tele_others,
        ] {
            if let Some(v) = list.get(&number) {
                if v.len() > offset {
                    return v[offset];
                }
                offset -= v.len();
            }
        }
        Vec2::new(-1.0, -1.0)
    }

    /// `TeleAllSize`.
    pub fn tele_all_size(&self, number: i32) -> usize {
        [
            &self.tele_ins,
            &self.tele_outs,
            &self.tele_check_outs,
            &self.tele_others,
        ]
        .iter()
        .map(|list| list.get(&number).map_or(0, Vec::len))
        .sum()
    }

    /// `TeleIns`.
    pub fn tele_ins(&self, number: i32) -> &[Vec2] {
        self.tele_ins.get(&number).map_or(&[], Vec::as_slice)
    }
    /// `TeleOuts`.
    pub fn tele_outs(&self, number: i32) -> &[Vec2] {
        self.tele_outs.get(&number).map_or(&[], Vec::as_slice)
    }
    /// `TeleCheckOuts`.
    pub fn tele_check_outs(&self, number: i32) -> &[Vec2] {
        self.tele_check_outs.get(&number).map_or(&[], Vec::as_slice)
    }
    /// `TeleOthers`.
    pub fn tele_others(&self, number: i32) -> &[Vec2] {
        self.tele_others.get(&number).map_or(&[], Vec::as_slice)
    }

    /// `GameLayer()`.
    pub fn game_layer(&self) -> Option<&[Tile]> {
        self.tiles.as_deref()
    }
    /// `TeleLayer()`.
    pub fn tele_layer(&self) -> Option<&[TeleTile]> {
        self.tele.as_deref()
    }
    /// `SpeedupLayer()`.
    pub fn speedup_layer(&self) -> Option<&[SpeedupTile]> {
        self.speedup.as_deref()
    }
    /// `FrontLayer()`.
    pub fn front_layer(&self) -> Option<&[Tile]> {
        self.front.as_deref()
    }
    /// `SwitchLayer()`.
    pub fn switch_layer(&self) -> Option<&[SwitchTile]> {
        self.switch.as_deref()
    }
    /// `TuneLayer()`.
    pub fn tune_layer(&self) -> Option<&[TuneTile]> {
        self.tune.as_deref()
    }
}
