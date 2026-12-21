//! The `IStorage` calls the demo and ghost code makes.

use std::fs;
use std::io::{Read, Seek, Write};
use std::path::{Path, PathBuf};

use crate::storage_type;

/// An open file (`IOHANDLE`): the demo code reads, writes, seeks and tells.
pub trait DemoFile: Read + Write + Seek + Send {}
impl<T: Read + Write + Seek + Send> DemoFile for T {}

/// `IStorage` as used by `CDemoRecorder`, `CDemoPlayer`, `CDemoEditor`,
/// `CGhostRecorder` and `CGhostLoader`.
pub trait DemoStorage: Send + Sync {
    /// `OpenFile(name, IOFLAG_READ, type)`
    fn open_read(&self, filename: &str, storage_type: i32) -> Option<Box<dyn DemoFile>>;
    /// `OpenFile(name, IOFLAG_WRITE, type)`: created or truncated.
    fn open_write(&self, filename: &str, storage_type: i32) -> Option<Box<dyn DemoFile>>;
    /// `FindFile(name, path, type, ...)`: the path of `filename` somewhere
    /// below `path`, usable with [`DemoStorage::open_read`].
    fn find_file(&self, filename: &str, path: &str, storage_type: i32) -> Option<String>;
    /// `RemoveFile`
    fn remove_file(&self, filename: &str, storage_type: i32) -> bool;
    /// `RenameFile`
    fn rename_file(&self, old: &str, new: &str, storage_type: i32) -> bool;
}

/// A storage with a single directory for every relative path (all storage
/// types); `TYPE_ABSOLUTE` and absolute paths are used as given.
#[derive(Clone, Debug)]
pub struct DirStorage {
    root: PathBuf,
}

impl DirStorage {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        DirStorage { root: root.into() }
    }

    fn path(&self, filename: &str, storage_type: i32) -> PathBuf {
        let p = Path::new(filename);
        if storage_type == storage_type::ABSOLUTE || p.is_absolute() {
            p.to_path_buf()
        } else {
            self.root.join(p)
        }
    }

    fn find_in(dir: &Path, rel: &str, filename: &str) -> Option<String> {
        let mut entries: Vec<_> = fs::read_dir(dir).ok()?.filter_map(Result::ok).collect();
        entries.sort_by_key(|e| e.file_name());
        for e in &entries {
            if e.file_name().to_str() == Some(filename) && e.path().is_file() {
                return Some(format!("{rel}/{filename}"));
            }
        }
        for e in &entries {
            let name = e.file_name();
            let Some(name) = name.to_str() else { continue };
            if e.path().is_dir()
                && let Some(found) = Self::find_in(&e.path(), &format!("{rel}/{name}"), filename)
            {
                return Some(found);
            }
        }
        None
    }
}

impl DemoStorage for DirStorage {
    fn open_read(&self, filename: &str, storage_type: i32) -> Option<Box<dyn DemoFile>> {
        let f = fs::OpenOptions::new()
            .read(true)
            .open(self.path(filename, storage_type))
            .ok()?;
        f.metadata().ok().filter(|m| m.is_file())?;
        Some(Box::new(f))
    }

    fn open_write(&self, filename: &str, storage_type: i32) -> Option<Box<dyn DemoFile>> {
        let f = fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(self.path(filename, storage_type))
            .ok()?;
        Some(Box::new(f))
    }

    fn find_file(&self, filename: &str, path: &str, storage_type: i32) -> Option<String> {
        Self::find_in(&self.path(path, storage_type), path, filename)
    }

    fn remove_file(&self, filename: &str, storage_type: i32) -> bool {
        fs::remove_file(self.path(filename, storage_type)).is_ok()
    }

    fn rename_file(&self, old: &str, new: &str, storage_type: i32) -> bool {
        fs::rename(self.path(old, storage_type), self.path(new, storage_type)).is_ok()
    }
}
