//! The map the client has loaded (`IMap`/`CMap` as `client.cpp` uses it:
//! `Load`, `Unload`, `IsLoaded`, `Sha256`, `Crc`, `Size`, `BaseName`, `File`).
//!
//! Upstream the game client owns the `CMap` and the engine reaches it with
//! `GameClient()->Map()`; here the engine client owns it and the game client
//! reads it with [`crate::Client::map`].

use std::fs::File;

use renet_engine::storage::{IOFLAG_READ, Storage};
use renet_map::map::Map;

use crate::logger as log;

#[derive(Default)]
pub struct ClientMap {
    map: Option<Map>,
}

impl std::fmt::Debug for ClientMap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClientMap")
            .field("loaded", &self.map.as_ref().map(Map::base_name))
            .finish()
    }
}

impl ClientMap {
    /// `CMap::Load(pFullName, pStorage, pPath, StorageType)`. The current map
    /// stays loaded if the new one fails.
    pub fn load(
        &mut self,
        full_name: &str,
        storage: &Storage,
        path: &str,
        storage_type: i32,
    ) -> bool {
        log::trace("datafile", &format!("loading '{full_name}' from '{path}'"));
        let Some((file, _)) = storage.open_file(path, IOFLAG_READ, storage_type) else {
            log::error(
                "datafile",
                &format!("failed to open file '{path}' for reading"),
            );
            return false;
        };
        match Map::load_file(full_name, path, file) {
            Ok(map) => {
                self.map = Some(map);
                true
            }
            Err(e) => {
                log::error("map", &format!("{e}"));
                false
            }
        }
    }

    /// Hands the loaded map over (a component keeping a map of its own).
    pub fn take(&mut self) -> Option<Map> {
        self.map.take()
    }

    /// `Unload`.
    pub fn unload(&mut self) {
        self.map = None;
    }

    /// `IsLoaded`.
    pub fn is_loaded(&self) -> bool {
        self.map.is_some()
    }

    /// The loaded map (layers, items, data) for the game client.
    pub fn get(&self) -> Option<&Map> {
        self.map.as_ref()
    }

    pub fn get_mut(&mut self) -> Option<&mut Map> {
        self.map.as_mut()
    }

    /// `Sha256()` (zero when nothing is loaded, like a closed `CDataFileReader`).
    pub fn sha256(&self) -> [u8; 32] {
        self.map.as_ref().map_or([0; 32], Map::sha256)
    }

    /// `Crc()`.
    pub fn crc(&self) -> u32 {
        self.map.as_ref().map_or(0, Map::crc)
    }

    /// `Size()`.
    pub fn size(&self) -> i32 {
        self.map.as_ref().map_or(0, Map::size)
    }

    /// `BaseName()`.
    pub fn base_name(&self) -> &str {
        self.map.as_ref().map_or("", Map::base_name)
    }

    /// `File()`.
    pub fn file(&self) -> Option<&File> {
        self.map.as_ref().map(Map::file)
    }
}
