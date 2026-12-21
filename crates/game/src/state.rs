//! `game/race_state.h` and `game/team_state.h`.

/// `ERaceState`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RaceState {
    #[default]
    None,
    Started,
    /// No time and won't start again unless ordered by a mod or death.
    Cheated,
    Finished,
}

/// `ETeamState`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TeamState {
    #[default]
    Empty,
    Open,
    Started,
    /// Happens when a tee that hasn't hit the start tiles leaves the team.
    StartedUnfinishable,
    Finished,
}
