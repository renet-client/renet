//! Port of `explanations.{h,cpp}`: `CExplanations`, the tooltips that
//! explain the entity tile under the cursor.
//!
//! DDNet entity explanations by Lady Saavik.
//!
//! The `switch` statements are kept with their fall-through: `fall` is set
//! once a `case` matched, like control passing on to the next label.

#![allow(
    clippy::needless_return,
    unreachable_code,
    unused_assignments,
    dead_code
)]

use renet_map::mapitems::*;

// Tile Numbers For Explanations
const TILE_PUB_AIR: i32 = 0;
const TILE_PUB_HOOKABLE: i32 = 1;
const TILE_PUB_DEATH: i32 = 2;
const TILE_PUB_UNHOOKABLE: i32 = 3;
const TILE_PUB_CREDITS1: i32 = 140;
const TILE_PUB_CREDITS2: i32 = 141;
const TILE_PUB_CREDITS3: i32 = 142;
const TILE_PUB_CREDITS4: i32 = 143;
const TILE_PUB_CREDITS5: i32 = 156;
const TILE_PUB_CREDITS6: i32 = 157;
const TILE_PUB_CREDITS7: i32 = 158;
const TILE_PUB_CREDITS8: i32 = 159;
const TILE_PUB_ENTITIES_OFF1: i32 = 190;
const TILE_PUB_ENTITIES_OFF2: i32 = 191;
const TILE_FNG_SPIKE_GOLD: i32 = 7;
const TILE_FNG_SPIKE_NORMAL: i32 = 8;
const TILE_FNG_SPIKE_RED: i32 = 9;
const TILE_FNG_SPIKE_BLUE: i32 = 10;
const TILE_FNG_SCORE_RED: i32 = 11;
const TILE_FNG_SCORE_BLUE: i32 = 12;
const TILE_FNG_SPIKE_GREEN: i32 = 14;
const TILE_FNG_SPIKE_PURPLE: i32 = 15;
const TILE_FNG_SPAWN: i32 = 192;
const TILE_FNG_SPAWN_RED: i32 = 193;
const TILE_FNG_SPAWN_BLUE: i32 = 194;
const TILE_FNG_FLAG_RED: i32 = 195;
const TILE_FNG_FLAG_BLUE: i32 = 196;
const TILE_FNG_SHIELD: i32 = 197;
const TILE_FNG_HEART: i32 = 198;
const TILE_FNG_SHOTGUN: i32 = 199;
const TILE_FNG_GRENADE: i32 = 200;
const TILE_FNG_NINJA: i32 = 201;
const TILE_FNG_LASER: i32 = 202;
const TILE_FNG_SPIKE_OLD1: i32 = 208;
const TILE_FNG_SPIKE_OLD2: i32 = 209;
const TILE_FNG_SPIKE_OLD3: i32 = 210;
const TILE_VANILLA_SPAWN: i32 = 192;
const TILE_VANILLA_SPAWN_RED: i32 = 193;
const TILE_VANILLA_SPAWN_BLUE: i32 = 194;
const TILE_VANILLA_FLAG_RED: i32 = 195;
const TILE_VANILLA_FLAG_BLUE: i32 = 196;
const TILE_VANILLA_SHIELD: i32 = 197;
const TILE_VANILLA_HEART: i32 = 198;
const TILE_VANILLA_SHOTGUN: i32 = 199;
const TILE_VANILLA_GRENADE: i32 = 200;
const TILE_VANILLA_NINJA: i32 = 201;
const TILE_VANILLA_LASER: i32 = 202;

/// `CExplanations::EGametype`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Gametype {
    None,
    DDNet,
    Fng,
    Race,
    Vanilla,
    Blockworlds,
}

/// `CExplanations::Explain`.
pub fn explain(gametype: Gametype, tile: i32, layer: i32) -> Option<&'static str> {
    match gametype {
        Gametype::None => None,
        Gametype::DDNet => explain_ddnet(tile, layer),
        Gametype::Fng => explain_fng(tile, layer),
        Gametype::Race => None, // TODO: Explanations for Race
        Gametype::Vanilla => explain_vanilla(tile, layer),
        Gametype::Blockworlds => None, // TODO: Explanations for Blockworlds
    }
}

/// The credits and entities-off checks after the FNG and Vanilla switches.
fn pub_tail(tile: i32, layer: i32) -> Option<&'static str> {
    if (TILE_PUB_CREDITS1..=TILE_PUB_CREDITS8).contains(&tile) && layer == LAYER_GAME {
        Some("CREDITS: Who designed the entities.")
    } else if (tile == TILE_PUB_ENTITIES_OFF1 || tile == TILE_PUB_ENTITIES_OFF2)
        && layer == LAYER_GAME
    {
        Some(
            "ENTITIES OFF SIGN: Informs people playing with entities about important marks, tips, information or text on the map.",
        )
    } else {
        None
    }
}

fn explain_ddnet(tile: i32, layer: i32) -> Option<&'static str> {
    let mut fall = false;
    'sw: {
        if fall || tile == TILE_AIR {
            fall = true;
            return Some("EMPTY: Can be used as an eraser.");
        }
        if fall || tile == TILE_SOLID {
            fall = true;
            if layer == LAYER_GAME {
                return Some("HOOKABLE: It's possible to hook and collide with it.");
            }
            break 'sw;
        }
        if fall || tile == TILE_DEATH {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("KILL: Kills the tee.");
            }
            break 'sw;
        }
        if fall || tile == TILE_NOHOOK {
            fall = true;
            if layer == LAYER_GAME {
                return Some("UNHOOKABLE: It's not possible to hook it, but can collide with it.");
            }
            break 'sw;
        }
        if fall || tile == TILE_NOLASER {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some(
                    "LASER BLOCKER: Doesn't let DRAGGING & SPINNING LASER and PLASMA TURRET reach tees through it.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_THROUGH_CUT {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("HOOKTHROUGH: Shortcut for new hookthrough.");
            }
            break 'sw;
        }
        if fall || tile == TILE_THROUGH_ALL {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some(
                    "HOOKTHROUGH: Combined with a collision tile is new hookthrough, otherwise stops hooks, from all directions.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_THROUGH_DIR {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some(
                    "HOOKTHROUGH: Combined with a collision tile is new hookthrough, otherwise stops hook, from one direction.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_THROUGH {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some(
                    "HOOKTHROUGH: Combined with (UN)HOOKABLE tiles, allows to hook through the walls.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_JUMP {
            fall = true;
            if layer == LAYER_SWITCH {
                return Some("JUMP: Sets defined amount of jumps (default is 2).");
            }
            break 'sw;
        }
        if fall || tile == TILE_FREEZE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("FREEZE: Freezes tees for 3 seconds.");
            }
            if layer == LAYER_SWITCH {
                return Some("FREEZE: Freezes tees for defined amount of seconds.");
            }
            break 'sw;
        }
        if fall || tile == TILE_UNFREEZE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("UNFREEZE: Unfreezes tees immediately.");
            }
            break 'sw;
        }
        if fall || tile == TILE_TELEINEVIL {
            fall = true;
            if layer == LAYER_TELE {
                return Some(
                    "RED TELEPORT: After falling into this tile, tees appear on TO with the same number. Speed and hooks are reset.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_DFREEZE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "DEEP FREEZE: Permanent freeze. Only UNDEEP tile can cancel this effect.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_DUNFREEZE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some("UNDEEP: Removes DEEP FREEZE effect.");
            }
            break 'sw;
        }
        if fall || tile == TILE_LFREEZE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "LIVE FREEZE: Live frozen tees cannot move or jump, while hook and weapons can still be used.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_LUNFREEZE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some("LIVE UNFREEZE: Removes LIVE FREEZE effect.");
            }
            break 'sw;
        }
        if fall || tile == TILE_TELEINWEAPON {
            fall = true;
            if layer == LAYER_TELE {
                return Some(
                    "WEAPON TELEPORT: Teleports bullets shot into it to TELEPORT TO, where it comes out. Direction, angle and length are kept.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_TELEINHOOK {
            fall = true;
            if layer == LAYER_TELE {
                return Some(
                    "HOOK TELEPORT: Teleports hooks entering into it to TELEPORT TO, where it comes out. Direction, angle and length are kept.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_WALLJUMP {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("WALLJUMP: Placed next to a wall. Enables climbing up the wall.");
            }
            break 'sw;
        }
        if fall || tile == TILE_EHOOK_ENABLE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("ENDLESS HOOK: Activates endless hook.");
            }
            break 'sw;
        }
        if fall || tile == TILE_EHOOK_DISABLE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("ENDLESS HOOK OFF: Deactivates endless hook.");
            }
            break 'sw;
        }
        if fall || tile == TILE_HIT_ENABLE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("HIT OTHERS: You can hit others.");
            }
            if layer == LAYER_SWITCH {
                return Some(
                    "HIT OTHERS: You can activate hitting others for single weapons, using delay number to select which.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_HIT_DISABLE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("HIT OTHERS: You can't hit others.");
            }
            if layer == LAYER_SWITCH {
                return Some(
                    "HIT OTHERS: You can deactivate hitting others for single weapons, using delay number to select which.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_SOLO_ENABLE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("SOLO: You are now in a solo part.");
            }
            break 'sw;
        }
        if fall || tile == TILE_SOLO_DISABLE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("SOLO: You are now out of the solo part.");
            }
            if layer == LAYER_SWITCH {
                return Some(
                    "TIME SWITCH: Activates switch (e.g. closes door) with the same number for a set amount of seconds.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_SWITCHTIMEDCLOSE {
            fall = true;
            if layer == LAYER_SWITCH {
                return Some(
                    "TIME SWITCH: Deactivates switch (e.g. opens door) with the same number for a set amount of seconds.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_SWITCHOPEN {
            fall = true;
            if layer == LAYER_SWITCH {
                return Some("SWITCH: Activates switch (e.g. closes door) with the same number.");
            }
            break 'sw;
        }
        if fall || tile == TILE_SWITCHCLOSE {
            fall = true;
            if layer == LAYER_SWITCH {
                return Some("SWITCH: Deactivates switch (e.g. opens door) with the same number.");
            }
            break 'sw;
        }
        if fall || tile == TILE_TELEIN {
            fall = true;
            if layer == LAYER_TELE {
                return Some(
                    "BLUE TELEPORT: After falling into this tile, tees appear on TO with the same number. Speed and hook are kept.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_TELEOUT {
            fall = true;
            if layer == LAYER_TELE {
                return Some(
                    "TELEPORT TO: Destination tile for FROMs, WEAPON & HOOK TELEPORTs with the same numbers.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_SPEED_BOOST_OLD {
            fall = true;
            if layer == LAYER_SPEEDUP {
                return Some(
                    "OLD SPEEDUP: Gives tee defined speed. Arrow shows direction and angle. Deprecated.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_TELECHECK {
            fall = true;
            if layer == LAYER_TELE {
                return Some(
                    "CHECKPOINT TELEPORT: After having touched this tile, any CFRM will teleport you to CTO with the same number.",
                );
            }
            if layer == LAYER_SPEEDUP {
                return Some("SPEEDUP: Gives tee defined speed. Arrow shows direction and angle.");
            }
            break 'sw;
        }
        if fall || tile == TILE_TELECHECKOUT {
            fall = true;
            if layer == LAYER_TELE {
                return Some(
                    "CHECKPOINT TELEPORT TO: Tees will appear here after touching TELEPORT CHECKPOINT with the same number and falling into CFROM TELEPORT.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_TELECHECKIN {
            fall = true;
            if layer == LAYER_TELE {
                return Some(
                    "BLUE CHECKPOINT TELEPORT: Sends tees to CTO with the same number as the last touched TELEPORT CHECKPOINT. Speed and hook are kept.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_REFILL_JUMPS {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("REFILL JUMPS: Restores all jumps.");
            }
            break 'sw;
        }
        if fall || tile == TILE_START {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("START: Starts counting your race time.");
            }
            break 'sw;
        }
        if fall || tile == TILE_FINISH {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("FINISH: End of race.");
            }
            break 'sw;
        }
        if fall || tile == TILE_STOP {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some(
                    "STOPPER: You can hook and shoot through it. You can't go through it against the arrow.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_STOPS {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some(
                    "STOPPER: You can hook and shoot through it. You can't go through it against the arrows.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_STOPA {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some(
                    "STOPPER: You can hook and shoot through it. You can't go through it.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_TELECHECKINEVIL {
            fall = true;
            if layer == LAYER_TELE {
                return Some(
                    "RED CHECKPOINT TELEPORT: Send tees to CTO with the same number as the last touched TELEPORT CHECKPOINT. Speed and hook are reset.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_CP {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some(
                    "SPEEDER: Causes weapons, SHIELD, SNOWFLAKE and SPINNING LASER to move slowly.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_CP_F {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some(
                    "SPEEDER: Causes weapons, SHIELD, SNOWFLAKE and SPINNING LASER to move quickly.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_TUNE {
            fall = true;
            if layer == LAYER_TUNE {
                return Some("TUNE ZONE: Area where defined tunes work.");
            }
            break 'sw;
        }
        if fall || tile == TILE_OLDLASER {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some(
                    "GLOBAL OLD SHOTGUN: Shotgun drags others always towards the shooter, even after having bounced. Shooter can't hit themselves. Place only one tile somewhere on the map.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_NPC {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some(
                    "GLOBAL COLLISION OFF: Nobody can collide with others. Place only one tile somewhere on the map.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_EHOOK {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some(
                    "GLOBAL ENDLESS HOOK ON: Everyone has endless hook. Place only one tile somewhere on the map.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_NOHIT {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some(
                    "GLOBAL HIT OTHERS OFF: Nobody can hit others. Place only one tile somewhere on the map.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_NPH {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some(
                    "GLOBAL HOOK OTHERS OFF: Nobody can hook others. Place only one tile somewhere on the map.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_UNLOCK_TEAM {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some(
                    "UNLOCK TEAM: Forces team to be unlocked so that team doesn't get killed when one dies.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_ADD_TIME {
            fall = true;
            if layer == LAYER_SWITCH {
                return Some("PENALTY: Adds time to your current race time. Opposite of BONUS.");
            }
            break 'sw;
        }
        if fall || tile == TILE_NPC_DISABLE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("COLLISION OFF: You can't collide with others.");
            }
            break 'sw;
        }
        if fall || tile == TILE_UNLIMITED_JUMPS_DISABLE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("SUPER JUMP OFF: You don't have unlimited air jumps.");
            }
            break 'sw;
        }
        if fall || tile == TILE_JETPACK_DISABLE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("JETPACK OFF: You lose your jetpack gun.");
            }
            break 'sw;
        }
        if fall || tile == TILE_NPH_DISABLE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("HOOK OTHERS OFF: You can't hook others.");
            }
            break 'sw;
        }
        if fall || tile == TILE_SUBTRACT_TIME {
            fall = true;
            if layer == LAYER_SWITCH {
                return Some(
                    "BONUS: Subtracts time from your current race time. Opposite of PENALTY.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_NPC_ENABLE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("COLLISION: You can collide with others.");
            }
            break 'sw;
        }
        if fall || tile == TILE_UNLIMITED_JUMPS_ENABLE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("SUPER JUMP: You have unlimited air jumps.");
            }
            break 'sw;
        }
        if fall || tile == TILE_JETPACK_ENABLE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("JETPACK: You have a jetpack gun.");
            }
            break 'sw;
        }
        if fall || tile == TILE_NPH_ENABLE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("HOOK OTHERS: You can hook others.");
            }
            break 'sw;
        }
        if fall
            || tile == TILE_CREDITS_1
            || tile == TILE_CREDITS_2
            || tile == TILE_CREDITS_3
            || tile == TILE_CREDITS_4
            || tile == TILE_CREDITS_5
            || tile == TILE_CREDITS_6
            || tile == TILE_CREDITS_7
            || tile == TILE_CREDITS_8
        {
            fall = true;
            return Some("CREDITS: Who designed the entities.");
        }
        if fall || tile == TILE_ENTITIES_OFF_1 || tile == TILE_ENTITIES_OFF_2 {
            fall = true;
            return Some(
                "ENTITIES OFF SIGN: Informs people playing with entities about important marks, tips, information or text on the map.",
            );
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_SPAWN {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some(
                    "SPAWN: Here tees will appear after joining the game or dying somewhere on the map.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_SPAWN_RED {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("SPAWN: Red team members spawn here, same as normal spawn in DDRace.");
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_SPAWN_BLUE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some(
                    "SPAWN: Blue team members spawn here, same as normal spawn in DDRace.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_FLAGSTAND_RED {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("FLAG: Not used in DDRace. Place where red team flag is.");
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_FLAGSTAND_BLUE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("FLAG: Not used in DDRace. Place where blue team flag is.");
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_ARMOR_1 {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some("SHIELD: Takes all weapons (except hammer and pistol) away.");
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_HEALTH_1 {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "SNOWFLAKE: Works like a FREEZE tile. Freezes tees for 3 seconds by default.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_WEAPON_SHOTGUN {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some("SHOTGUN: Drags the tees towards it. Bounces off the walls.");
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_WEAPON_GRENADE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some("GRENADE LAUNCHER: Throws exploding bullets. Also known as rocket.");
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_POWERUP_NINJA {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some("NINJA: Makes you invisible in the darkest nights.");
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_WEAPON_LASER {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "LASER: Unfreezes hit tee. Bounces off the walls. Also known as laser.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_LASER_FAST_CCW {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "SPINNING LASER: Tile where freezing laser (made with LASER LENGTH) begins. Counter-Clockwise, fast.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_LASER_NORMAL_CCW {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "SPINNING LASER: Tile where freezing laser (made with LASER LENGTH) begins. Counter-Clockwise, medium speed.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_LASER_SLOW_CCW {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "SPINNING LASER: Tile where freezing laser (made with LASER LENGTH) begins. Counter-Clockwise, slow.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_LASER_STOP {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "NON-SPINNING LASER: Tile where freezing laser (made with LASER LENGTH) begins.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_LASER_SLOW_CW {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "SPINNING LASER: Tile where freezing laser (made with LASER LENGTH) begins. Clockwise, slow.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_LASER_NORMAL_CW {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "SPINNING LASER: Tile where freezing laser (made with LASER LENGTH) begins. Clockwise, medium speed.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_LASER_FAST_CW {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "SPINNING LASER: Tile where freezing laser (made with LASER LENGTH) begins. Clockwise, fast.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_LASER_SHORT {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "LASER LENGTH: Put next to DOOR or SPINNING LASER, makes it 3 tiles long.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_LASER_MEDIUM {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "LASER LENGTH: Put next to DOOR or SPINNING LASER, makes it 6 tiles long.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_LASER_LONG {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "LASER LENGTH: Put next to DOOR or SPINNING LASER, makes it 9 tiles long.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_LASER_C_SLOW {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "LASER LENGTH CHANGE: Put next to LASER LENGTH, causes it to length and shorten constantly. Works only on (NON-)SPINNING LASER, not on DOOR. Lengthen, slow.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_LASER_C_NORMAL {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "LASER LENGTH CHANGE: Put next to LASER LENGTH, causes it to length and shorten constantly. Works only on (NON-)SPINNING LASER, not on DOOR. Lengthen, medium speed.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_LASER_C_FAST {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "LASER LENGTH CHANGE: Put next to LASER LENGTH, causes it to length and shorten constantly. Works only on (NON-)SPINNING LASER, not on DOOR. Lengthen, fast.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_LASER_O_SLOW {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "LASER LENGTH CHANGE: Put next to LASER LENGTH, causes it to length and shorten constantly. Works only on (NON-)SPINNING LASER, not on DOOR. Shorten, slow.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_LASER_O_NORMAL {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "LASER LENGTH CHANGE: Put next to LASER LENGTH, causes it to length and shorten constantly. Works only on (NON-)SPINNING LASER, not on DOOR. Shorten, medium speed.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_LASER_O_FAST {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "LASER LENGTH CHANGE: Put next to LASER LENGTH, causes it to length and shorten constantly. Works only on (NON-)SPINNING LASER, not on DOOR. Shorten, fast.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_PLASMAE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "PLASMA TURRET: Shoots plasma bullets at the closest tee. They explode on an obstactle they hit (wall or tee).",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_PLASMAF {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "PLASMA TURRET: Shoots plasma bullets that work like FREEZE at the closest tee.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_PLASMA {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "PLASMA TURRET: Shoots plasma bullets that work like FREEZE at the closest tee. They also explode on an obstactly they hit (wall or tee).",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_PLASMAU {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "PLASMA TURRET: Shoots plasma bullets that work like UNFREEZE at the closest tee.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_CRAZY_SHOTGUN_EX {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "EXPLODING BULLET: Bounces off the walls with explosion. Touching the bullet works like FREEZE tile (freezes for 3 seconds by default).",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_CRAZY_SHOTGUN {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "BULLET: Bounces off the walls without explosion. Touching the bullet works like FREEZE tile (freezes for 3 seconds by default).",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_ARMOR_SHOTGUN {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some("SHOTGUN SHIELD: Takes shotgun away.");
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_ARMOR_GRENADE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some("GRENADE SHIELD: Takes grenade away.");
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_ARMOR_NINJA {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some("NINJA SHIELD: Takes ninja away.");
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_ARMOR_LASER {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some("LASER SHIELD: Takes laser away.");
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_DRAGGER_WEAK {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "DRAGGING LASER: Grabs and attracts the closest tee to it. Can't reach tees through walls and LASER BLOCKER. Weak.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_DRAGGER_NORMAL {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "DRAGGING LASER: Grabs and attracts the closest tee to it. Can't reach tees through walls and LASER BLOCKER. Medium strength.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_DRAGGER_STRONG {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "DRAGGING LASER: Grabs and attracts the closest tee to it. Can't reach tees through walls and LASER BLOCKER. Strong.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_DRAGGER_WEAK_NW {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "DRAGGING LASER: Grabs and attracts the closest tee to it. Can reach tees through walls but not through LASER BLOCKER. Weak.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_DRAGGER_NORMAL_NW {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "DRAGGING LASER: Grabs and attracts the closest tee to it. Can reach tees through walls but not through LASER BLOCKER. Medium strength.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_DRAGGER_STRONG_NW {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "DRAGGING LASER: Grabs and attracts the closest tee to it. Can reach tees through walls but not through LASER BLOCKER. Strong.",
                );
            }
            break 'sw;
        }
        if fall || tile == ENTITY_OFFSET + ENTITY_DOOR {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT || layer == LAYER_SWITCH {
                return Some(
                    "DOOR: Combined with LASER LENGTH creates doors. Doesn't allow to go through it (only with NINJA).",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_TELE_GUN_ENABLE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("TELEGUN: Turn gun on as telegun weapon.");
            }
            break 'sw;
        }
        if fall || tile == TILE_TELE_GUN_DISABLE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("TELEGUN OFF: Turn gun off as telegun weapon.");
            }
            break 'sw;
        }
        if fall || tile == TILE_ALLOW_TELE_GUN {
            fall = true;
            if layer == LAYER_FRONT {
                return Some(
                    "TELEGUN: Place on top of a collision tile, activates a spot to teleport to, cancels movement.",
                );
            }
            if layer == LAYER_SWITCH {
                return Some(
                    "TELEGUN: Place on top of a collision tile, activates a spot to teleport to, cancels movement, for single weapons, using delay number to select which.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_ALLOW_BLUE_TELE_GUN {
            fall = true;
            if layer == LAYER_FRONT {
                return Some(
                    "TELEGUN: Place on top of a collision tile, activates a spot to teleport to, preserves movement.",
                );
            }
            if layer == LAYER_SWITCH {
                return Some(
                    "TELEGUN: Place on top of a collision tile, activates a spot to teleport to, preserves movement, for single weapons, using delay number to select which.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_TELE_GRENADE_ENABLE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("TELEGRENADE: Turn grenade on as telegun weapon.");
            }
            break 'sw;
        }
        if fall || tile == TILE_TELE_GRENADE_DISABLE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("TELEGRENADE OFF: Turn grenade off as telegun weapon.");
            }
            break 'sw;
        }
        if fall || tile == TILE_TELE_LASER_ENABLE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("TELELASER: Turn laser on as telegun weapon.");
            }
            break 'sw;
        }
        if fall || tile == TILE_TELE_LASER_DISABLE {
            fall = true;
            if layer == LAYER_GAME || layer == LAYER_FRONT {
                return Some("TELELASER OFF: Turn laser off as telegun weapon.");
            }
            break 'sw;
        }
    }
    if (TILE_TIME_CHECKPOINT_FIRST..=TILE_TIME_CHECKPOINT_LAST).contains(&tile)
        && (layer == LAYER_GAME || layer == LAYER_FRONT)
    {
        return Some(
            "TIME CHECKPOINT: Compares your current race time with your record to show you whether you are running faster or slower.",
        );
    }
    None
}

fn explain_fng(tile: i32, layer: i32) -> Option<&'static str> {
    let mut fall = false;
    'sw: {
        if fall || tile == TILE_PUB_AIR {
            fall = true;
            return Some("EMPTY: Can be used as an eraser.");
        }
        if fall || tile == TILE_PUB_HOOKABLE {
            fall = true;
            if layer == LAYER_GAME {
                return Some("HOOKABLE: It's possible to hook and collide with it.");
            }
            break 'sw;
        }
        if fall || tile == TILE_PUB_DEATH {
            fall = true;
            if layer == LAYER_GAME {
                return Some("DEATH: Kills the tee.");
            }
            break 'sw;
        }
        if fall || tile == TILE_PUB_UNHOOKABLE {
            fall = true;
            if layer == LAYER_GAME {
                return Some("UNHOOKABLE: It's not possible to hook it, but can collide with it.");
            }
            break 'sw;
        }
        if fall || tile == TILE_FNG_SPIKE_GOLD {
            fall = true;
            if layer == LAYER_GAME {
                return Some(
                    "GOLDEN SPIKE: Kills the tee and gives points to the killer. Amount of points given is set inside the server.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_FNG_SPIKE_NORMAL {
            fall = true;
            if layer == LAYER_GAME {
                return Some(
                    "NORMAL SPIKE: Kills the tee and gives points to the killer. Amount of points given is set inside the server.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_FNG_SPIKE_RED {
            fall = true;
            if layer == LAYER_GAME {
                return Some(
                    "RED SPIKE: Red team spikes. Gives negative points when killer is in blue team. Amount of points given is set inside the server.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_FNG_SPIKE_BLUE {
            fall = true;
            if layer == LAYER_GAME {
                return Some(
                    "BLUE SPIKE: Blue team spikes. Gives negative points when killer is in red team. Amount of points given is set inside the server.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_FNG_SCORE_RED {
            fall = true;
            if layer == LAYER_GAME {
                return Some(
                    "SCORE: Old tile used for showing red team score using laser text. No longer usable in FNG2.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_FNG_SCORE_BLUE {
            fall = true;
            if layer == LAYER_GAME {
                return Some(
                    "SCORE: Old tile used for showing blue team score using laser text. No longer usable in FNG2.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_FNG_SPIKE_GREEN {
            fall = true;
            if layer == LAYER_GAME {
                return Some(
                    "GREEN SPIKE: Kills the tee and gives points to the killer. Amount of points given is set inside the server.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_FNG_SPIKE_PURPLE {
            fall = true;
            if layer == LAYER_GAME {
                return Some(
                    "PURPLE SPIKE: Kills the tee and gives points to the killer. Amount of points given is set inside the server.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_FNG_SPAWN {
            fall = true;
            if layer == LAYER_GAME {
                return Some("SPAWN: Here tees will appear after joining the game or dying.");
            }
            break 'sw;
        }
        if fall || tile == TILE_FNG_SPAWN_RED {
            fall = true;
            if layer == LAYER_GAME {
                return Some("SPAWN: Red team members spawn here.");
            }
            break 'sw;
        }
        if fall || tile == TILE_FNG_SPAWN_BLUE {
            fall = true;
            if layer == LAYER_GAME {
                return Some("SPAWN: Blue team members spawn here.");
            }
            break 'sw;
        }
        if fall || tile == TILE_FNG_FLAG_RED {
            fall = true;
            if layer == LAYER_GAME {
                return Some("FLAG: Not used in FNG. Place where red team flag is.");
            }
            break 'sw;
        }
        if fall || tile == TILE_FNG_FLAG_BLUE {
            fall = true;
            if layer == LAYER_GAME {
                return Some("FLAG: Not used in FNG. Place where blue team flag is.");
            }
            break 'sw;
        }
        if fall || tile == TILE_FNG_SHIELD {
            fall = true;
            if layer == LAYER_GAME {
                return Some("SHIELD: Does nothing in FNG.");
            }
            break 'sw;
        }
        if fall || tile == TILE_FNG_HEART {
            fall = true;
            if layer == LAYER_GAME {
                return Some("HEART: Does nothing in FNG.");
            }
            break 'sw;
        }
        if fall || tile == TILE_FNG_SHOTGUN {
            fall = true;
            if layer == LAYER_GAME {
                return Some("SHOTGUN: Not used in FNG. Gives you shotgun with 10 charges.");
            }
            break 'sw;
        }
        if fall || tile == TILE_FNG_GRENADE {
            fall = true;
            if layer == LAYER_GAME {
                return Some(
                    "GRENADE: Gives you grenade weapon with 10 charges. Not really useful in FNG.",
                );
            }
            break 'sw;
        }
        if fall || tile == TILE_FNG_NINJA {
            fall = true;
            if layer == LAYER_GAME {
                return Some("NINJA: Does nothing in FNG.");
            }
            break 'sw;
        }
        if fall || tile == TILE_FNG_LASER {
            fall = true;
            if layer == LAYER_GAME {
                return Some(
                    "LASER: Gives you laser weapon with 10 charges. Not really useful in FNG.",
                );
            }
            break 'sw;
        }
        if fall
            || tile == TILE_FNG_SPIKE_OLD1
            || tile == TILE_FNG_SPIKE_OLD2
            || tile == TILE_FNG_SPIKE_OLD3
        {
            fall = true;
            if layer == LAYER_GAME {
                return Some("SPIKE: Old FNG spikes. Deprecated.");
            }
            break 'sw;
        }
    }
    pub_tail(tile, layer)
}

fn explain_vanilla(tile: i32, layer: i32) -> Option<&'static str> {
    let mut fall = false;
    'sw: {
        if fall || tile == TILE_PUB_AIR {
            fall = true;
            return Some("EMPTY: Can be used as an eraser.");
        }
        if fall || tile == TILE_PUB_HOOKABLE {
            fall = true;
            if layer == LAYER_GAME {
                return Some("HOOKABLE: It's possible to hook and collide with it.");
            }
            break 'sw;
        }
        if fall || tile == TILE_PUB_DEATH {
            fall = true;
            if layer == LAYER_GAME {
                return Some("DEATH: Kills the tee.");
            }
            break 'sw;
        }
        if fall || tile == TILE_PUB_UNHOOKABLE {
            fall = true;
            if layer == LAYER_GAME {
                return Some("UNHOOKABLE: It's not possible to hook it, but can collide with it.");
            }
            break 'sw;
        }
        if fall || tile == TILE_VANILLA_SPAWN {
            fall = true;
            if layer == LAYER_GAME {
                return Some("SPAWN: Here tees will appear after joining the game or dying.");
            }
            break 'sw;
        }
        if fall || tile == TILE_VANILLA_SPAWN_RED {
            fall = true;
            if layer == LAYER_GAME {
                return Some("SPAWN: Red team members spawn here.");
            }
            break 'sw;
        }
        if fall || tile == TILE_VANILLA_SPAWN_BLUE {
            fall = true;
            if layer == LAYER_GAME {
                return Some("SPAWN: Blue team members spawn here.");
            }
            break 'sw;
        }
        if fall || tile == TILE_VANILLA_FLAG_RED {
            fall = true;
            if layer == LAYER_GAME {
                return Some("FLAG: Place where red team flag is.");
            }
            break 'sw;
        }
        if fall || tile == TILE_VANILLA_FLAG_BLUE {
            fall = true;
            if layer == LAYER_GAME {
                return Some("FLAG: Place where blue team flag is.");
            }
            break 'sw;
        }
        if fall || tile == TILE_VANILLA_SHIELD {
            fall = true;
            if layer == LAYER_GAME {
                return Some("SHIELD: Gives player +1 shield.");
            }
            break 'sw;
        }
        if fall || tile == TILE_VANILLA_HEART {
            fall = true;
            if layer == LAYER_GAME {
                return Some("HEART: Gives player +1 health");
            }
            break 'sw;
        }
        if fall || tile == TILE_VANILLA_SHOTGUN {
            fall = true;
            if layer == LAYER_GAME {
                return Some("SHOTGUN: Gives you shotgun weapon with 10 charges.");
            }
            break 'sw;
        }
        if fall || tile == TILE_VANILLA_GRENADE {
            fall = true;
            if layer == LAYER_GAME {
                return Some("GRENADE: Gives you grenade weapon with 10 charges.");
            }
            break 'sw;
        }
        if fall || tile == TILE_VANILLA_NINJA {
            fall = true;
            if layer == LAYER_GAME {
                return Some("NINJA: Gives you ninja for a period of time.");
            }
            break 'sw;
        }
        if fall || tile == TILE_VANILLA_LASER {
            fall = true;
            if layer == LAYER_GAME {
                return Some("LASER: Gives you laser weapon with 10 charges.");
            }
            break 'sw;
        }
    }
    pub_tail(tile, layer)
}
