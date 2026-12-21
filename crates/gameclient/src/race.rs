//! `CRaceHelper` (`race.{h,cpp}`).

use renet_game::vmath::{Vec2, distance};
use renet_map::collision::Collision;
use renet_map::mapitems::{ENTITY_FLAGSTAND_BLUE, ENTITY_FLAGSTAND_RED, ENTITY_OFFSET, TILE_START};

use crate::util::{str_find, str_isnum, str_toint};

const TEAM_RED: usize = 0;
const TEAM_BLUE: usize = 1;

/// `CRaceHelper`.
#[derive(Clone, Debug)]
pub struct RaceHelper {
    flag_index: [i32; 2],
}

impl Default for RaceHelper {
    fn default() -> Self {
        RaceHelper {
            flag_index: [-1, -1],
        }
    }
}

impl RaceHelper {
    /// `Init(pGameClient)`: finds the flag stands of the game layer.
    pub fn init(&mut self, collision: &Collision) {
        self.flag_index = [-1, -1];
        let Some(tiles) = collision.game_layer() else {
            return;
        };
        let map_size = (collision.width() * collision.height()) as usize;
        let mut index = 0usize;
        while index < map_size {
            let entity_index = tiles[index].index as i32 - ENTITY_OFFSET;
            if entity_index == ENTITY_FLAGSTAND_RED {
                self.flag_index[TEAM_RED] = index as i32;
                if self.flag_index[TEAM_BLUE] != -1 {
                    break; // Found both flags
                }
            } else if entity_index == ENTITY_FLAGSTAND_BLUE {
                self.flag_index[TEAM_BLUE] = index as i32;
                if self.flag_index[TEAM_RED] != -1 {
                    break; // Found both flags
                }
            }
            index += tiles[index].skip as usize;
            index += 1;
        }
    }

    /// The flag stand indices (`m_aFlagIndex`).
    pub fn flag_index(&self) -> [i32; 2] {
        self.flag_index
    }

    /// `TimeFromSecondsStr(pStr)`: `x.xxx` in milliseconds, -1 if invalid.
    pub fn time_from_seconds_str(s: &[u8]) -> i32 {
        let mut p = 0;
        while s.get(p) == Some(&b' ') {
            p += 1;
        }
        let at = |i: usize| s.get(i).copied().unwrap_or(0);
        if !str_isnum(at(p)) {
            return -1;
        }
        let mut time = str_toint(&s[p..]).wrapping_mul(1000);
        while str_isnum(at(p)) {
            p += 1;
        }
        if at(p) == b'.' || at(p) == b',' {
            p += 1;
            const MULT: [i32; 3] = [100, 10, 1];
            let mut i = 0;
            while i < MULT.len() && str_isnum(at(p + i)) {
                time = time.wrapping_add((at(p + i) - b'0') as i32 * MULT[i]);
                i += 1;
            }
        }
        time
    }

    /// `TimeFromStr(pStr)`: `x minute(s) x.xxx second(s)`.
    pub fn time_from_str(s: &[u8]) -> i32 {
        const MINUTES_STR: &[u8] = b" minute(s) ";
        const SECONDS_STR: &[u8] = b" second(s)";

        if str_find(s, SECONDS_STR).is_none() {
            return -1;
        }
        if let Some(minutes) = str_find(s, MINUTES_STR) {
            let mut p = 0;
            while s.get(p) == Some(&b' ') {
                p += 1;
            }
            let seconds_time = Self::time_from_seconds_str(&s[minutes + MINUTES_STR.len()..]);
            if seconds_time == -1 || !str_isnum(s.get(p).copied().unwrap_or(0)) {
                return -1;
            }
            str_toint(&s[p..])
                .wrapping_mul(60)
                .wrapping_mul(1000)
                .wrapping_add(seconds_time)
        } else {
            Self::time_from_seconds_str(s)
        }
    }

    /// `TimeFromFinishMessage(pStr, pNameBuf, NameBufSize)`: the time and
    /// the name of `xxx finished in: x minute(s) x.xxx second(s)`.
    pub fn time_from_finish_message(s: &[u8], name_buf_size: usize) -> (i32, Vec<u8>) {
        const FINISHED_STR: &[u8] = b" finished in: ";
        let Some(finished_pos) = str_find(s, FINISHED_STR) else {
            return (-1, Vec::new());
        };
        if finished_pos == 0 || finished_pos >= name_buf_size {
            return (-1, Vec::new());
        }
        let name = s[..finished_pos].to_vec();
        (
            Self::time_from_str(&s[finished_pos + FINISHED_STR.len()..]),
            name,
        )
    }

    /// `IsStart(Prev, Pos)`. `flag_starts_race` is
    /// `m_GameInfo.m_FlagStartsRace` and `local_team` the team of the local
    /// player.
    pub fn is_start(
        &self,
        collision: &Collision,
        flag_starts_race: bool,
        local_team: i32,
        prev: Vec2,
        pos: Vec2,
    ) -> bool {
        if flag_starts_race {
            let enemy_team = (local_team ^ 1) as usize;
            let idx = self.flag_index[enemy_team & 1];
            return idx != -1 && distance(pos, collision.get_pos(idx)) < 32.0;
        }
        let indices = collision.get_map_indices(prev, pos, 0);
        if !indices.is_empty() {
            for index in indices {
                if collision.get_tile_index(index) == TILE_START {
                    return true;
                }
                if collision.get_front_tile_index(index) == TILE_START {
                    return true;
                }
            }
        } else {
            let index = collision.get_pure_map_index_v(pos);
            if collision.get_tile_index(index) == TILE_START {
                return true;
            }
            if collision.get_front_tile_index(index) == TILE_START {
                return true;
            }
        }
        false
    }
}
