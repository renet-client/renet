//! The `g_Config` variables the game physics and the prediction world read.

/// Values of the config variables read through `g_Config` by
/// `teamscore.cpp`, `gameworld.cpp` and the prediction entities.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameConfig {
    /// `sv_hit` (projectile/laser/explosion hits without an owner character).
    pub sv_hit: i32,
    /// `sv_deepfly` (hammer while deep frozen).
    pub sv_deepfly: i32,
    /// `sv_freeze_delay` (seconds of `Freeze()`).
    pub sv_freeze_delay: i32,
    /// `sv_dragger_range`.
    pub sv_dragger_range: i32,
    /// `sv_team` (`CTeamsCore::Reset`).
    pub sv_team: i32,
    /// `cl_antiping_players`.
    pub cl_antiping_players: i32,
    /// `cl_predict_events`.
    pub cl_predict_events: i32,
    /// `snd_enable`.
    pub snd_enable: i32,
}

impl Default for GameConfig {
    /// The defaults of `config_variables.h` / `variables.h`.
    fn default() -> Self {
        GameConfig {
            sv_hit: 1,
            sv_deepfly: 1,
            sv_freeze_delay: 3,
            sv_dragger_range: 700,
            sv_team: 1,
            cl_antiping_players: 1,
            cl_predict_events: 0,
            snd_enable: 1,
        }
    }
}
