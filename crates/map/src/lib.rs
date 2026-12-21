//! Port of DDNet's map stack: the datafile container
//! (`engine/shared/datafile`), map loading and validation
//! (`engine/shared/map`), map item layouts (`game/mapitems*`), layer discovery
//! (`game/layers`), tile collision (`game/collision`) and map bug switches
//! (`game/mapbugs`).
//!
//! Typical use, as the client does on connect:
//!
//! ```no_run
//! use renet_map::{collision::Collision, layers::Layers, map::Map};
//! let mut map = Map::load("maps/dm1.map").unwrap();
//! let layers = Layers::new(&mut map, false, true);
//! let collision = Collision::new(&mut map, &layers);
//! assert!(collision.width() > 0);
//! ```

pub mod collision;
pub mod datafile;
pub mod layers;
pub mod map;
pub mod mapbugs;
pub mod mapitems;
pub mod mapitems_ex;
pub mod math;
pub mod uuid;
