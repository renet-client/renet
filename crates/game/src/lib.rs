//! Port of DDNet's game physics (`game/gamecore`, `game/tuning.h`,
//! `game/teamscore`, `game/prng`, `game/race_state.h`, `game/team_state.h`)
//! and of the client prediction world (`game/client/prediction/` with the
//! `game/client/{projectile,laser,pickup}_data` helpers).

pub mod config;
pub mod gamecore;
pub mod prediction;
pub mod prng;
pub mod state;
pub mod teams;
pub mod tuning;
pub mod vmath;

pub use config::GameConfig;
pub use gamecore::{CharacterCore, CoreEnv, CoreSlots, CoreWorld, WorldCore};
pub use prediction::GameWorld;
pub use teams::TeamsCore;
pub use tuning::{TuneParam, TuningParams};
