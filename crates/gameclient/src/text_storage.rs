//! The engine storage as the `Storage` that renet-graphics and renet-text
//! read files through.

use std::io::{Read, Write};
use std::sync::Arc;

use renet_engine::storage::{IOFLAG_READ, IOFLAG_WRITE, Storage};

/// `IStorage` for graphics/text.
#[derive(Clone)]
pub struct TextStorage(pub Arc<Storage>);

impl renet_graphics::Storage for TextStorage {
    fn open_read(&self, filename: &str, storage_type: i32) -> Option<Box<dyn Read>> {
        self.0
            .open_file(filename, IOFLAG_READ, storage_type)
            .map(|(f, _)| Box::new(f) as Box<dyn Read>)
    }

    fn open_write(
        &self,
        filename: &str,
        storage_type: i32,
    ) -> (Option<Box<dyn Write + Send>>, String) {
        match self.0.open_file(filename, IOFLAG_WRITE, storage_type) {
            Some((f, path)) => (Some(Box::new(f)), path),
            None => (None, String::new()),
        }
    }
}
