//! `CTeamsCore` (`game/teamscore.{h,cpp}`).

use renet_protocol::system::{LEGACY_MAX_CLIENTS, MAX_CLIENTS, VANILLA_MAX_CLIENTS};

pub const TEAM_FLOCK: i32 = 0;
pub const TEAM_SUPER: i32 = MAX_CLIENTS;
pub const NUM_DDRACE_TEAMS: i32 = TEAM_SUPER + 1;
pub const LEGACY_TEAM_SUPER: i32 = LEGACY_MAX_CLIENTS;
pub const VANILLA_TEAM_SUPER: i32 = VANILLA_MAX_CLIENTS;

/// Teams are disabled on the map.
pub const SV_TEAM_FORBIDDEN: i32 = 0;
/// Teams are enabled on the map, but optional.
pub const SV_TEAM_ALLOWED: i32 = 1;
/// Map must be played with a team.
pub const SV_TEAM_MANDATORY: i32 = 2;
/// Map forces a random team for each individual player.
pub const SV_TEAM_FORCED_SOLO: i32 = 3;

const N: usize = MAX_CLIENTS as usize;

/// `CTeamsCore`. Client ids index fixed arrays; ids outside `0..MAX_CLIENTS`
/// panic where the original reads out of bounds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TeamsCore {
    team: [i32; N],
    is_solo: [bool; N],
    /// `m_NumDDRaceTeams`.
    pub num_ddrace_teams: i32,
}

impl TeamsCore {
    /// `CTeamsCore()`; `sv_team` is `g_Config.m_SvTeam`.
    pub fn new(sv_team: i32) -> TeamsCore {
        let mut t = TeamsCore {
            team: [0; N],
            is_solo: [false; N],
            num_ddrace_teams: 0,
        };
        t.reset(sv_team);
        t
    }

    /// `TeamSuper()`.
    pub fn team_super(&self) -> i32 {
        self.num_ddrace_teams - 1
    }

    /// `SameTeam`.
    pub fn same_team(&self, c1: i32, c2: i32) -> bool {
        let (t1, t2) = (self.team[c1 as usize], self.team[c2 as usize]);
        t1 == self.team_super() || t2 == self.team_super() || t1 == t2
    }

    /// `CanKeepHook`.
    pub fn can_keep_hook(&self, c1: i32, c2: i32) -> bool {
        let (t1, t2) = (self.team[c1 as usize], self.team[c2 as usize]);
        if t1 == self.team_super() || t2 == self.team_super() || c1 == c2 {
            return true;
        }
        t1 == t2
    }

    /// `CanCollide`.
    pub fn can_collide(&self, c1: i32, c2: i32) -> bool {
        let (t1, t2) = (self.team[c1 as usize], self.team[c2 as usize]);
        if t1 == self.team_super() || t2 == self.team_super() || c1 == c2 {
            return true;
        }
        if self.is_solo[c1 as usize] || self.is_solo[c2 as usize] {
            return false;
        }
        t1 == t2
    }

    /// `Team(int ClientId)`.
    pub fn team(&self, client_id: i32) -> i32 {
        self.team[client_id as usize]
    }

    /// `Team(int ClientId, int Team)`. Panics for an invalid team (`dbg_assert`).
    pub fn set_team(&mut self, client_id: i32, team: i32) {
        assert!(
            (TEAM_FLOCK..NUM_DDRACE_TEAMS).contains(&team),
            "Invalid Team: {team}"
        );
        self.team[client_id as usize] = team;
    }

    /// `Reset()`; `sv_team` is `g_Config.m_SvTeam`.
    pub fn reset(&mut self, sv_team: i32) {
        self.num_ddrace_teams = NUM_DDRACE_TEAMS;
        for i in 0..N {
            self.team[i] = if sv_team == SV_TEAM_FORCED_SOLO {
                i as i32
            } else {
                TEAM_FLOCK
            };
            self.is_solo[i] = false;
        }
    }

    /// `SetSolo`. Panics for an invalid id (`dbg_assert`).
    pub fn set_solo(&mut self, client_id: i32, value: bool) {
        assert!((0..MAX_CLIENTS).contains(&client_id), "Invalid client id");
        self.is_solo[client_id as usize] = value;
    }

    /// `GetSolo`.
    pub fn get_solo(&self, client_id: i32) -> bool {
        if !(0..MAX_CLIENTS).contains(&client_id) {
            return false;
        }
        self.is_solo[client_id as usize]
    }
}
