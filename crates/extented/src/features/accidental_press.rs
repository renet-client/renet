//! Pure checks for accidental press protection in midair (pause/spec and chat).

use renet_game::vmath::Vec2;
use renet_map::collision::Collision;
use renet_map::mapitems::{
    TILE_DEATH, TILE_DFREEZE, TILE_FREEZE, TILE_NOHOOK, TILE_NOLASER, TILE_SOLID,
    TILE_TELECHECKINEVIL, TILE_TELEINEVIL,
};

fn is_solid_floor_tile(tile: i32) -> bool {
    matches!(tile, TILE_SOLID | TILE_NOLASER | TILE_NOHOOK)
}

fn is_hazard_tile(tile: i32) -> bool {
    matches!(
        tile,
        TILE_DEATH | TILE_FREEZE | TILE_DFREEZE | TILE_TELEINEVIL | TILE_TELECHECKINEVIL
    )
}

/// Walks a vertical tile column downward and returns true if solid floor comes before any obstacle.
pub fn column_has_solid_without_obstacles<F>(
    height: i32,
    start_ny: i32,
    mut inspect_tile: F,
) -> bool
where
    F: FnMut(i32) -> (i32, i32, bool),
{
    if height <= 0 {
        return false;
    }
    let from = start_ny.clamp(0, height - 1);
    for ny in from..height {
        let (game, front, evil_tele) = inspect_tile(ny);
        if evil_tele || is_hazard_tile(game) || is_hazard_tile(front) {
            return false;
        }
        if is_solid_floor_tile(game) {
            return true;
        }
    }
    false
}

/// Checks if a solid hookable/unhookable block lies straight below `pos` with no hazards in between.
pub fn has_solid_surface_below(collision: &Collision, pos: Vec2) -> bool {
    let width = collision.width();
    let height = collision.height();
    if width <= 0 || height <= 0 || !pos.x.is_finite() || !pos.y.is_finite() {
        return false;
    }
    let nx = (pos.x / 32.0).floor() as i32;
    if nx < 0 || nx >= width {
        return false;
    }
    let start_ny = (pos.y / 32.0).floor() as i32;
    column_has_solid_without_obstacles(height, start_ny, |ny| {
        let idx = ny * width + nx;
        let evil_tele =
            collision.is_evil_teleport(idx) != 0 || collision.is_check_evil_teleport(idx);
        (collision.get_index(nx, ny), collision.get_front_index(nx, ny), evil_tele)
    })
}

/// Command targeted by accidental-press protection in chat.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AirPauseCommandKind {
    Pause,
    Spec,
}

/// Parses a chat line to determine whether it invokes `/pause` or `/spec`.
pub fn parse_pause_or_spec_chat_command(line: &str) -> Option<AirPauseCommandKind> {
    let cmd = line.trim_start().split_whitespace().next().unwrap_or("");
    if cmd.eq_ignore_ascii_case("/pause") {
        Some(AirPauseCommandKind::Pause)
    } else if cmd.eq_ignore_ascii_case("/spec") {
        Some(AirPauseCommandKind::Spec)
    } else {
        None
    }
}

/// Returns true when a chat line invokes `/pause` or `/spec`.
pub fn is_pause_or_spec_chat_command(line: &str) -> bool {
    parse_pause_or_spec_chat_command(line).is_some()
}

/// Returns true when `me_pos` is resting on top of one collidable tee or cradled between two tees.
pub fn is_standing_on_players(me_pos: Vec2, other_positions: &[Vec2]) -> bool {
    const PHYSICAL_SIZE: f32 = 28.0;
    const SINGLE_MAX_DX: f32 = PHYSICAL_SIZE * 0.90;
    const SINGLE_MAX_DIST_SQ: f32 = (PHYSICAL_SIZE * 1.42) * (PHYSICAL_SIZE * 1.42);
    const CRADLE_MAX_DY: f32 = PHYSICAL_SIZE * 1.45;
    const CRADLE_MAX_DIST_SQ: f32 = (PHYSICAL_SIZE * 1.65) * (PHYSICAL_SIZE * 1.65);

    let mut has_left_support = false;
    let mut has_right_support = false;
    for &o in other_positions {
        let dy = o.y - me_pos.y;
        if dy < 4.0 {
            continue;
        }
        let dx_signed = o.x - me_pos.x;
        let dx = dx_signed.abs();
        let dist_sq = dx * dx + dy * dy;
        if dx <= SINGLE_MAX_DX && dist_sq <= SINGLE_MAX_DIST_SQ {
            return true;
        }
        if dy <= CRADLE_MAX_DY && dist_sq <= CRADLE_MAX_DIST_SQ {
            if dx_signed <= 0.0 {
                has_left_support = true;
            }
            if dx_signed >= 0.0 {
                has_right_support = true;
            }
            if has_left_support && has_right_support {
                return true;
            }
        }
    }
    false
}

/// Returns true when an action should be blocked in midair based on ground, hook, floor, freeze, and player-surface checks.
#[allow(clippy::too_many_arguments)]
pub fn should_block_midair_action(
    block_enabled: bool,
    allow_wall_hook: bool,
    allow_solid_below: bool,
    allow_frozen: bool,
    disallow_on_players: bool,
    is_grounded: bool,
    is_hooked_wall: bool,
    has_solid_below: bool,
    is_frozen: bool,
    is_on_players: bool,
) -> bool {
    if !block_enabled || is_grounded {
        return false;
    }
    if (allow_wall_hook && is_hooked_wall) || (allow_frozen && is_frozen) {
        return false;
    }
    if is_on_players {
        return disallow_on_players;
    }
    !(allow_solid_below && has_solid_below)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_pause_and_spec_commands_only() {
        assert!(is_pause_or_spec_chat_command("/pause"));
        assert!(is_pause_or_spec_chat_command("  /PAUSE 1"));
        assert!(is_pause_or_spec_chat_command("/spec"));
        assert!(is_pause_or_spec_chat_command("/Spec 1"));
        assert!(!is_pause_or_spec_chat_command("/pauseme"));
        assert!(!is_pause_or_spec_chat_command("hello /pause"));
        assert!(!is_pause_or_spec_chat_command("/kill"));
    }

    #[test]
    fn midair_block_respects_ground_wall_hook_solid_below_frozen_and_players() {
        assert!(!should_block_midair_action(
            false, false, false, false, false, false, false, false, false, false
        ));
        assert!(!should_block_midair_action(
            true, false, false, false, false, true, false, false, false, false
        ));
        assert!(should_block_midair_action(
            true, false, false, false, false, false, false, false, false, false
        ));
        assert!(!should_block_midair_action(
            true, true, false, false, false, false, true, false, false, false
        ));
        assert!(should_block_midair_action(
            true, false, true, false, false, false, false, false, false, false
        ));
        assert!(!should_block_midair_action(
            true, false, true, false, false, false, false, true, false, false
        ));
        assert!(should_block_midair_action(
            true, false, false, true, false, false, false, false, false, false
        ));
        assert!(!should_block_midair_action(
            true, false, false, true, false, false, false, false, true, false
        ));
        // By default standing on players is treated as a surface and allowed.
        assert!(!should_block_midair_action(
            true, false, false, false, false, false, false, false, false, true
        ));
        // Disallow on players blocks standing on players even when solid_below is enabled.
        assert!(should_block_midair_action(
            true, false, true, false, true, false, false, true, false, true
        ));
        // Frozen/wall-hook overrides still allow when configured.
        assert!(!should_block_midair_action(
            true, false, false, true, true, false, false, false, true, true
        ));
    }

    #[test]
    fn standing_on_players_detects_single_and_cradle_support() {
        let me = Vec2::new(100.0, 100.0);
        assert!(is_standing_on_players(me, &[Vec2::new(104.0, 134.0)]));
        // Cradled in the middle between two tees below.
        assert!(is_standing_on_players(
            me,
            &[Vec2::new(72.0, 134.0), Vec2::new(128.0, 134.0)]
        ));
        // Side-by-side tee at same height, tee above, or single off-center tee without pair should not count.
        assert!(!is_standing_on_players(me, &[Vec2::new(130.0, 100.0)]));
        assert!(!is_standing_on_players(me, &[Vec2::new(100.0, 68.0)]));
        assert!(!is_standing_on_players(me, &[Vec2::new(72.0, 134.0)]));
    }

    #[test]
    fn column_scan_accepts_hookable_or_unhookable_only_without_hazards() {
        let clean_hookable = [0, 0, TILE_SOLID, 0];
        assert!(column_has_solid_without_obstacles(4, 0, |ny| (
            clean_hookable[ny as usize],
            0,
            false
        )));

        let clean_nohook = [0, TILE_NOHOOK, 0, 0];
        assert!(column_has_solid_without_obstacles(4, 0, |ny| (
            clean_nohook[ny as usize],
            0,
            false
        )));

        let freeze_before_solid = [0, TILE_FREEZE, TILE_SOLID, 0];
        assert!(!column_has_solid_without_obstacles(4, 0, |ny| (
            freeze_before_solid[ny as usize],
            0,
            false
        )));

        let front_dfreeze_on_solid = [0, 0, TILE_SOLID, 0];
        assert!(!column_has_solid_without_obstacles(4, 0, |ny| (
            front_dfreeze_on_solid[ny as usize],
            if ny == 2 { TILE_DFREEZE } else { 0 },
            false
        )));

        let evil_tele = [0, 0, TILE_SOLID, 0];
        assert!(!column_has_solid_without_obstacles(4, 0, |ny| (
            evil_tele[ny as usize],
            0,
            ny == 1
        )));

        let empty_void = [0, 0, 0, 0];
        assert!(!column_has_solid_without_obstacles(4, 0, |ny| (
            empty_void[ny as usize],
            0,
            false
        )));
    }
}
