//! Port of `game/mapbugs.{h,cpp}`: compatibility switches for known maps
//! that depend on old bugs.

use crate::datafile::Sha256Digest;

/// `BUG_GRENADE_DOUBLEEXPLOSION` ("grenade-doubleexplosion@ddnet.tw").
pub const BUG_GRENADE_DOUBLEEXPLOSION: i32 = 0;
/// `NUM_BUGS`.
pub const NUM_BUGS: i32 = 1;

const BUG_NAMES: [&str; NUM_BUGS as usize] = ["grenade-doubleexplosion@ddnet.tw"];

/// `EMapBugUpdate`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapBugUpdate {
    Ok,
    NotFound,
    Overridden,
}

struct KnownMap {
    name: &'static str,
    size: i32,
    sha256: &'static str,
    bug_flags: u32,
}

const MAP_BUGS: [KnownMap; 1] = [KnownMap {
    name: "Binary",
    size: 2022597,
    sha256: "65b410e197fd2298ec270e89a84b762f6739d1d18089529f8ef6cf2104d3d600",
    bug_flags: 1 << BUG_GRENADE_DOUBLEEXPLOSION,
}];

fn bug_to_flag(bug: i32) -> u32 {
    assert!((bug as u32) < 32, "invalid shift");
    1 << bug
}

fn sha256_from_str(s: &str) -> Sha256Digest {
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).expect("invalid sha256 in mapbugs");
    }
    out
}

/// `CMapBugs`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MapBugs {
    /// Index into the known-maps table.
    known: Option<usize>,
    extra: u32,
}

impl MapBugs {
    /// `Create`: matches the map's name, size and SHA256 against the known maps.
    pub fn create(name: &str, size: i32, sha256: Sha256Digest) -> MapBugs {
        let known = MAP_BUGS
            .iter()
            .position(|m| m.name == name && m.size == size && sha256_from_str(m.sha256) == sha256);
        MapBugs { known, extra: 0 }
    }

    fn flags(&self) -> u32 {
        match self.known {
            Some(i) => MAP_BUGS[i].bug_flags,
            None => self.extra,
        }
    }

    /// `Contains`.
    pub fn contains(&self, bug: i32) -> bool {
        self.flags() & bug_to_flag(bug) != 0
    }

    /// `Update`: enables a bug by name unless the map is a known one.
    pub fn update(&mut self, bug: &str) -> MapBugUpdate {
        let Some(bug) = BUG_NAMES.iter().position(|n| *n == bug) else {
            return MapBugUpdate::NotFound;
        };
        if self.known.is_some() {
            return MapBugUpdate::Overridden;
        }
        self.extra |= bug_to_flag(bug as i32);
        MapBugUpdate::Ok
    }

    /// `Dump`: logs the enabled compatibility switches.
    pub fn dump(&self) {
        let flags = self.flags();
        if self.known.is_none() && flags == 0 {
            return;
        }
        let bugs: String = (0..NUM_BUGS)
            .map(|i| {
                if flags & bug_to_flag(i) != 0 {
                    'X'
                } else {
                    'O'
                }
            })
            .collect();
        log::info!(target: "mapbugs", "enabling map compatibility mode {bugs}");
        if let Some(i) = self.known {
            let m = &MAP_BUGS[i];
            log::info!(target: "mapbugs", "map='{}' map_size={} map_sha256={}", m.name, m.size, m.sha256);
        }
    }
}
