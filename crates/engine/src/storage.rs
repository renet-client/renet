//! `engine/storage.h` + `engine/shared/storage.cpp` (`CStorage`) with the
//! `base/fs.cpp` functions it is built on.
//!
//! Paths are UTF-8 strings joined with `/` exactly like the C++ (paths are
//! cut at `IO_MAX_PATH_LENGTH - 1` bytes like the fixed buffers upstream).

use std::collections::{BTreeSet, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::Read;

use sha2::{Digest, Sha256};

use crate::strutil::copy_trunc_str;

/// `IO_MAX_PATH_LENGTH`.
pub const IO_MAX_PATH_LENGTH: usize = 512;
/// `MAX_PATHS`.
pub const MAX_PATHS: usize = 16;

pub const TYPE_SAVE: i32 = 0;
pub const TYPE_ALL: i32 = -1;
pub const TYPE_ABSOLUTE: i32 = -2;
/// `TYPE_SAVE` for relative paths, `TYPE_ABSOLUTE` for absolute ones (only
/// for `open_file`, `read_file`, `read_file_str`, `get_complete_path`,
/// `file_exists` and `folder_exists`).
pub const TYPE_SAVE_OR_ABSOLUTE: i32 = -3;
/// `TYPE_ALL` for relative paths, `TYPE_ABSOLUTE` for absolute ones.
pub const TYPE_ALL_OR_ABSOLUTE: i32 = -4;

pub const IOFLAG_READ: i32 = 1;
pub const IOFLAG_WRITE: i32 = 2;
pub const IOFLAG_APPEND: i32 = 4;

/// `PLAT_CLIENT_EXEC` / `PLAT_SERVER_EXEC`.
pub const PLAT_CLIENT_EXEC: &str = if cfg!(windows) { "DDNet.exe" } else { "DDNet" };
pub const PLAT_SERVER_EXEC: &str = if cfg!(windows) {
    "DDNet-Server.exe"
} else {
    "DDNet-Server"
};

/// `IStorage::EInitializationType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InitializationType {
    Basic,
    Server,
    Client,
}

/// `CFsFileInfo` (times are Unix seconds, -1 if unknown).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FsFileInfo {
    pub name: String,
    pub time_created: i64,
    pub time_modified: i64,
}

fn path_buf(s: String) -> String {
    if s.len() < IO_MAX_PATH_LENGTH {
        s
    } else {
        copy_trunc_str(&s, IO_MAX_PATH_LENGTH)
    }
}

// ---------------------------------------------------------------- base/fs

/// `fs_is_dir` (follows symlinks, like `stat`).
pub fn fs_is_dir(path: &str) -> bool {
    fs::metadata(path).map(|m| m.is_dir()).unwrap_or(false)
}

/// `fs_is_file`: a regular file.
pub fn fs_is_file(path: &str) -> bool {
    fs::metadata(path).map(|m| m.is_file()).unwrap_or(false)
}

/// `fs_is_relative_path`.
pub fn fs_is_relative_path(path: &str) -> bool {
    if cfg!(windows) {
        std::path::Path::new(path).is_relative()
    } else {
        !path.starts_with('/')
    }
}

/// `fs_makedir`: success also when the path already exists.
pub fn fs_makedir(path: &str) -> bool {
    match fs::create_dir(path) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => true,
        Err(e) => {
            log::error!(target: "filesystem", "Failed to create folder '{path}' ({} '{e}')", e.raw_os_error().unwrap_or(0));
            false
        }
    }
}

/// `fs_makedir_rec_for`: creates every parent folder of `path`.
pub fn fs_makedir_rec_for(path: &str) -> bool {
    let b = path_buf(path.to_string()).into_bytes();
    for index in 1..b.len() {
        if (b[index] == b'/' || b[index] == b'\\') && index + 1 < b.len() && b[index - 1] != b':' {
            let prefix = String::from_utf8_lossy(&b[..index]).into_owned();
            if !fs_makedir(&prefix) {
                return false;
            }
        }
    }
    true
}

/// `fs_remove`: success also when the file does not exist.
pub fn fs_remove(path: &str) -> bool {
    if cfg!(windows) && fs_is_dir(path) {
        return false;
    }
    match fs::remove_file(path) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(e) => {
            log::error!(target: "filesystem", "Failed to remove file '{path}' ({} '{e}')", e.raw_os_error().unwrap_or(0));
            false
        }
    }
}

/// `fs_removedir`: success also when the folder does not exist.
pub fn fs_removedir(path: &str) -> bool {
    match fs::remove_dir(path) {
        Ok(()) => true,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
        Err(e) => {
            log::error!(target: "filesystem", "Failed to remove folder '{path}' ({} '{e}')", e.raw_os_error().unwrap_or(0));
            false
        }
    }
}

/// `fs_rename`.
pub fn fs_rename(old: &str, new: &str) -> bool {
    match fs::rename(old, new) {
        Ok(()) => true,
        Err(e) => {
            log::error!(target: "filesystem", "Failed to rename file '{old}' to '{new}' ({} '{e}')", e.raw_os_error().unwrap_or(0));
            false
        }
    }
}

/// `fs_file_time`: `(created, modified)`; created is `st_ctime` on Unix.
pub fn fs_file_time(path: &str) -> Option<(i64, i64)> {
    let m = fs::metadata(path).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Some((m.ctime(), m.mtime()))
    }
    #[cfg(not(unix))]
    {
        let secs = |t: std::io::Result<std::time::SystemTime>| {
            t.ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(-1)
        };
        Some((secs(m.created()), secs(m.modified())))
    }
}

/// `fs_getcwd`.
pub fn fs_getcwd() -> Option<String> {
    let cwd = std::env::current_dir().ok()?;
    let s = cwd.to_str()?.to_string();
    if cfg!(windows) {
        Some(fs_normalize_path(&s))
    } else {
        Some(s)
    }
}

/// `fs_normalize_path`: backslashes become slashes, trailing slashes go.
pub fn fs_normalize_path(path: &str) -> String {
    let mut b: Vec<u8> = path
        .bytes()
        .map(|c| if c == b'\\' { b'/' } else { c })
        .collect();
    while b.len() > 1 && b.last() == Some(&b'/') {
        b.pop();
    }
    String::from_utf8(b).unwrap_or_default()
}

/// `fs_parent_dir`: cuts at the last separator; `None` if there is none.
pub fn fs_parent_dir(path: &str) -> Option<String> {
    let pos = path.bytes().rposition(|c| c == b'/' || c == b'\\')?;
    Some(path[..pos].to_string())
}

/// `fs_storage_path(appname)`: the per-user data folder of `appname`.
pub fn fs_storage_path(appname: &str) -> Option<String> {
    #[cfg(windows)]
    {
        // SHGetKnownFolderPath(FOLDERID_RoamingAppData)
        let home = std::env::var_os("APPDATA")?;
        let home = home.to_str()?;
        return Some(path_buf(format!("{}/{}", fs_normalize_path(home), appname)));
    }
    #[cfg(not(windows))]
    {
        let home = std::env::var_os("HOME")?;
        let Some(home) = home.to_str() else {
            log::error!(target: "filesystem", "ERROR: the HOME environment variable contains invalid UTF-8");
            return None;
        };
        if cfg!(target_os = "haiku") {
            return Some(path_buf(format!("{home}/config/settings/{appname}")));
        }
        if cfg!(target_os = "ios") {
            return Some(path_buf(format!("{home}/Documents")));
        }
        if cfg!(target_os = "macos") {
            return Some(path_buf(format!(
                "{home}/Library/Application Support/{appname}"
            )));
        }
        let path = if appname == "Teeworlds" {
            path_buf(format!("{home}/.{appname}"))
        } else if let Some(data_home) = std::env::var_os("XDG_DATA_HOME") {
            let Some(data_home) = data_home.to_str() else {
                log::error!(target: "filesystem", "ERROR: the XDG_DATA_HOME environment variable contains invalid UTF-8");
                return None;
            };
            path_buf(format!("{data_home}/{appname}"))
        } else {
            path_buf(format!("{home}/.local/share/{appname}"))
        };
        let start = path.len().saturating_sub(appname.len());
        let (head, tail) = path.split_at(start);
        Some(format!("{head}{}", tail.to_ascii_lowercase()))
    }
}

/// `fs_executable_path`.
pub fn fs_executable_path() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    let mut s = exe.to_str()?.to_string();
    if let Some(stripped) = s.strip_suffix(" (deleted)") {
        s = stripped.to_string();
    }
    Some(path_buf(s))
}

fn list_raw(dir: &str) -> Vec<(String, bool)> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    // readdir() returns "." and ".." first on the usual file systems; std
    // filters them, so they are put back.
    let mut out = vec![(".".to_string(), true), ("..".to_string(), true)];
    for entry in rd.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            log::error!(target: "filesystem", "ERROR: file/folder name containing invalid UTF-8 found in folder '{dir}'");
            continue;
        };
        let full = path_buf(format!("{dir}/{name}"));
        out.push((name.to_string(), fs_is_dir(&full)));
    }
    out
}

/// `fs_listdir`: calls `cb(name, is_dir, type)` for every entry until it
/// returns true.
pub fn fs_listdir(dir: &str, ty: i32, cb: &mut dyn FnMut(&str, bool, i32) -> bool) {
    for (name, is_dir) in list_raw(dir) {
        if cb(&name, is_dir, ty) {
            break;
        }
    }
}

/// `fs_listdir_fileinfo`.
pub fn fs_listdir_fileinfo(dir: &str, ty: i32, cb: &mut dyn FnMut(&FsFileInfo, bool, i32) -> bool) {
    for (name, is_dir) in list_raw(dir) {
        let full = path_buf(format!("{dir}/{name}"));
        let (created, modified) = fs_file_time(&full).unwrap_or_else(|| {
            log::warn!(target: "filesystem", "Failed to determine file time of '{full}'");
            (-1, -1)
        });
        let info = FsFileInfo {
            name,
            time_created: created,
            time_modified: modified,
        };
        if cb(&info, is_dir, ty) {
            break;
        }
    }
}

/// `io_open`.
pub fn io_open(path: &str, flags: i32) -> Option<File> {
    match flags {
        IOFLAG_READ => File::open(path).ok(),
        IOFLAG_WRITE => File::create(path).ok(),
        IOFLAG_APPEND => OpenOptions::new().append(true).create(true).open(path).ok(),
        _ => panic!("Invalid flags: {flags}"),
    }
}

/// `io_read_all`: the whole file (files over 1 GiB fail).
pub fn io_read_all(file: &mut File) -> Option<Vec<u8>> {
    const MAX_FILE_SIZE: u64 = 1024 * 1024 * 1024;
    if file
        .metadata()
        .map(|m| m.len() > MAX_FILE_SIZE)
        .unwrap_or(false)
    {
        return None;
    }
    let mut buf = Vec::new();
    file.take(MAX_FILE_SIZE + 1).read_to_end(&mut buf).ok()?;
    if buf.len() as u64 > MAX_FILE_SIZE {
        return None;
    }
    Some(buf)
}

/// `process_id`.
pub fn process_id() -> u32 {
    std::process::id()
}

// ---------------------------------------------------------------- CStorage

/// `CStorage`.
#[derive(Clone, Debug, Default)]
pub struct Storage {
    paths: Vec<String>,
    userdir: String,
    datadir: String,
    currentdir: String,
    binarydir: String,
}

fn argv0_dir(argv0: &str) -> Option<&str> {
    let pos = argv0.bytes().rposition(|c| c == b'/' || c == b'\\')?;
    if pos < IO_MAX_PATH_LENGTH {
        Some(&argv0[..pos])
    } else {
        None
    }
}

const CLIENT_DIRS: &[&str] = &[
    "assets",
    "assets/arrows",
    "assets/audio",
    "assets/cursors",
    "assets/emoticons",
    "assets/entities",
    "assets/extras",
    "assets/game",
    "assets/hud",
    "assets/particles",
    "audio",
    "communityicons",
    "downloadedmaps",
    "downloadedskins",
    "mapres",
    "maps",
    "maps/auto",
    "screenshots",
    "screenshots/auto",
    "screenshots/auto/stats",
    "skins",
    "skins7",
    "themes",
    "videos",
];

const COMMON_DIRS: &[&str] = &[
    "dumps",
    "demos",
    "demos/auto",
    "demos/auto/marked",
    "demos/auto/race",
    "demos/auto/server",
    "demos/replays",
    "editor",
    "editor/automap",
    "ghosts",
    "teehistorian",
];

impl Storage {
    /// `CreateStorage(InitializationType, argc, argv)`. `args[0]` is the
    /// executable path. `None` when a required folder cannot be set up.
    ///
    /// # Panics
    /// When `args` is empty, like the `dbg_assert` upstream.
    pub fn create(init_type: InitializationType, args: &[&str]) -> Option<Storage> {
        assert!(!args.is_empty(), "Expected at least one argument");
        let mut s = Storage::default();
        if s.init(init_type, args[0]) {
            Some(s)
        } else {
            None
        }
    }

    /// `CreateLocalStorage`: only `$CURRENTDIR`.
    pub fn create_local() -> Option<Storage> {
        let mut s = Storage::default();
        if !s.find_current_directory() || !s.add_path("$CURRENTDIR") {
            return None;
        }
        Some(s)
    }

    /// `CreateTempStorage(pDirectory, argc, argv)`: `directory`, `$DATADIR`,
    /// `$CURRENTDIR`.
    pub fn create_temp(directory: &str, args: &[&str]) -> Option<Storage> {
        assert!(!args.is_empty(), "Expected at least one argument");
        let mut s = Storage::default();
        s.find_data_directory(args[0]);
        if !s.find_current_directory()
            || !s.add_path(directory)
            || !s.add_path("$DATADIR")
            || !s.add_path("$CURRENTDIR")
        {
            return None;
        }
        Some(s)
    }

    fn init(&mut self, init_type: InitializationType, argv0: &str) -> bool {
        self.find_user_directory();
        self.find_data_directory(argv0);
        self.find_current_directory();
        self.find_binary_directory(argv0);

        if !self.load_paths_from_file(argv0) {
            return false;
        }
        if self.paths.is_empty() && !self.add_default_paths() {
            return false;
        }
        if init_type == InitializationType::Basic {
            return true;
        }
        if !self.paths[0].is_empty()
            && (!fs_makedir_rec_for(&self.paths[0]) || !fs_makedir(&self.paths[0]))
        {
            log::error!(target: "storage", "failed to create the user directory");
            return false;
        }
        let mut success = true;
        if init_type == InitializationType::Client {
            for dir in CLIENT_DIRS {
                if *dir == "videos" && !cfg!(feature = "videorecorder") {
                    continue;
                }
                success &= self.create_folder(dir, TYPE_SAVE);
            }
        }
        for dir in COMMON_DIRS {
            success &= self.create_folder(dir, TYPE_SAVE);
        }
        if !success {
            log::error!(target: "storage", "failed to create default folders in the user directory");
        }
        success
    }

    fn load_paths_from_file(&mut self, argv0: &str) -> bool {
        let mut file = io_open("storage.cfg", IOFLAG_READ);
        if file.is_none()
            && let Some(dir) = argv0_dir(argv0)
        {
            file = io_open(&path_buf(format!("{dir}/storage.cfg")), IOFLAG_READ);
        }
        if file.is_none() && !self.binarydir.is_empty() {
            file = io_open(
                &path_buf(format!("{}/storage.cfg", self.binarydir)),
                IOFLAG_READ,
            );
        }
        let reader = file
            .and_then(|mut f| io_read_all(&mut f))
            .and_then(renet_console::LineReader::open);
        let Some(mut reader) = reader else {
            log::error!(target: "storage", "couldn't open storage.cfg");
            return true;
        };
        while let Some(line) = reader.next() {
            if let Some(rest) = line.strip_prefix(b"add_path ") {
                let rest = String::from_utf8_lossy(rest).into_owned();
                if !self.add_path_bytes(&rest, std::str::from_utf8(line).is_ok())
                    && self.paths.is_empty()
                {
                    log::error!(target: "storage", "failed to add path for the user directory");
                    return false;
                }
            }
        }
        if self.paths.is_empty() {
            log::error!(target: "storage", "no usable paths found in storage.cfg");
        }
        true
    }

    fn add_default_paths(&mut self) -> bool {
        log::info!(target: "storage", "using standard paths");
        if !self.add_path("$USERDIR") {
            log::error!(target: "storage", "failed to add default path for the user directory");
            return false;
        }
        self.add_path("$DATADIR");
        self.add_path("$CURRENTDIR");
        true
    }

    /// `AddPath`.
    pub fn add_path(&mut self, path: &str) -> bool {
        self.add_path_bytes(path, true)
    }

    fn add_path_bytes(&mut self, path: &str, valid_utf8: bool) -> bool {
        if path.is_empty() {
            log::error!(target: "storage", "cannot add empty path");
            return false;
        }
        if self.paths.len() >= MAX_PATHS {
            log::error!(target: "storage", "cannot add path '{path}', the maximum number of paths is {MAX_PATHS}");
            return false;
        }
        match path {
            "$USERDIR" => {
                if self.userdir.is_empty() {
                    log::error!(target: "storage", "cannot add path '$USERDIR' because it could not be determined");
                    return false;
                }
                self.paths.push(self.userdir.clone());
                log::info!(target: "storage", "added path '$USERDIR' ('{}')", self.userdir);
                true
            }
            "$DATADIR" => {
                if self.datadir.is_empty() {
                    log::error!(target: "storage", "cannot add path '$DATADIR' because it could not be determined");
                    return false;
                }
                self.paths.push(self.datadir.clone());
                log::info!(target: "storage", "added path '$DATADIR' ('{}')", self.datadir);
                true
            }
            "$CURRENTDIR" => {
                self.paths.push(String::new());
                log::info!(target: "storage", "added path '$CURRENTDIR' ('{}')", self.currentdir);
                true
            }
            _ if valid_utf8 => {
                if fs_is_dir(path) {
                    self.paths.push(path_buf(path.to_string()));
                    log::info!(target: "storage", "added path '{path}'");
                    true
                } else {
                    log::error!(target: "storage", "cannot add path '{path}', which is not a directory");
                    false
                }
            }
            _ => {
                log::error!(target: "storage", "cannot add path containing invalid UTF-8");
                false
            }
        }
    }

    fn find_user_directory(&mut self) {
        if cfg!(target_os = "android") {
            self.userdir = "user".to_string();
            return;
        }
        self.userdir = fs_storage_path("DDNet").unwrap_or_else(|| {
            log::error!(target: "storage", "could not determine user directory");
            String::new()
        });
        let fallback = fs_storage_path("Teeworlds").unwrap_or_else(|| {
            log::error!(target: "storage", "could not determine fallback user directory");
            String::new()
        });
        if (self.userdir.is_empty() || !fs_is_dir(&self.userdir))
            && !fallback.is_empty()
            && fs_is_dir(&fallback)
        {
            self.userdir = fallback;
        }
    }

    fn find_data_directory(&mut self, argv0: &str) {
        if fs_is_dir("data/mapres") {
            self.datadir = "data".to_string();
            return;
        }
        if let Some(data_dir) = option_env!("RENET_DATA_DIR")
            && fs_is_dir(&format!("{data_dir}/mapres"))
        {
            self.datadir = data_dir.to_string();
            return;
        }
        if let Some(dir) = argv0_dir(argv0)
            && fs_is_dir(&path_buf(format!("{dir}/data/mapres")))
        {
            self.datadir = path_buf(format!("{dir}/data"));
            return;
        }
        if let Some(exe) = fs_executable_path()
            && let Some(dir) = fs_parent_dir(&exe)
            && fs_is_dir(&path_buf(format!("{dir}/data/mapres")))
        {
            self.datadir = path_buf(format!("{dir}/data"));
            return;
        }
        if cfg!(unix) {
            const DIRS: &[&str] = &[
                "/usr/share/ddnet",
                "/usr/share/games/ddnet",
                "/usr/local/share/ddnet",
                "/usr/local/share/games/ddnet",
                "/usr/pkg/share/ddnet",
                "/usr/pkg/share/games/ddnet",
                "/opt/ddnet",
            ];
            for dir in DIRS {
                if fs_is_dir(&format!("{dir}/data/mapres")) {
                    self.datadir = format!("{dir}/data");
                    return;
                }
            }
        }
        log::warn!(target: "storage", "no data directory found");
    }

    fn find_current_directory(&mut self) -> bool {
        match fs_getcwd() {
            Some(cwd) => {
                self.currentdir = path_buf(cwd);
                true
            }
            None => {
                self.currentdir.clear();
                log::error!(target: "storage", "could not determine current directory");
                false
            }
        }
    }

    fn find_binary_directory(&mut self, argv0: &str) {
        if let Some(dir) = option_env!("RENET_BINARY_DIR") {
            self.binarydir = dir.to_string();
            return;
        }
        if let Some(exe) = fs_executable_path() {
            self.binarydir = fs_parent_dir(&exe)
                .unwrap_or_else(|| panic!("Could not determine parent of executable: '{exe}'"));
            return;
        }
        if let Some(dir) = argv0_dir(argv0) {
            self.binarydir = dir.to_string();
            if fs_is_file(&path_buf(format!("{dir}/{PLAT_SERVER_EXEC}")))
                || fs_is_file(&path_buf(format!("{dir}/{PLAT_CLIENT_EXEC}")))
            {
                return;
            }
        }
        self.binarydir.clear();
    }

    /// `NumPaths`.
    pub fn num_paths(&self) -> i32 {
        self.paths.len() as i32
    }

    /// The configured storage paths (`m_aaStoragePaths`; `""` is
    /// `$CURRENTDIR`).
    pub fn paths(&self) -> &[String] {
        &self.paths
    }

    pub fn user_dir(&self) -> &str {
        &self.userdir
    }

    pub fn data_dir(&self) -> &str {
        &self.datadir
    }

    pub fn current_dir(&self) -> &str {
        &self.currentdir
    }

    pub fn binary_dir(&self) -> &str {
        &self.binarydir
    }

    fn valid(&self, ty: i32) -> bool {
        ty >= TYPE_SAVE && ty < self.num_paths()
    }

    fn get_path(&self, ty: i32, dir: &str) -> String {
        if ty == TYPE_ABSOLUTE {
            return path_buf(dir.to_string());
        }
        let base = &self.paths[ty as usize];
        if base.is_empty() {
            path_buf(dir.to_string())
        } else {
            path_buf(format!("{base}/{dir}"))
        }
    }

    fn translate_type(ty: i32, path: &str) -> i32 {
        match ty {
            TYPE_SAVE_OR_ABSOLUTE => {
                if fs_is_relative_path(path) {
                    TYPE_SAVE
                } else {
                    TYPE_ABSOLUTE
                }
            }
            TYPE_ALL_OR_ABSOLUTE => {
                if fs_is_relative_path(path) {
                    TYPE_ALL
                } else {
                    TYPE_ABSOLUTE
                }
            }
            _ => ty,
        }
    }

    /// `ListDirectory`: `cb(name, is_dir, type)` returns true to stop.
    /// `TYPE_ALL` lists every path and reports each name once.
    ///
    /// # Panics
    /// On an invalid type.
    pub fn list_directory(&self, ty: i32, path: &str, cb: &mut dyn FnMut(&str, bool, i32) -> bool) {
        if ty == TYPE_ALL {
            let mut seen = HashSet::new();
            for i in 0..self.num_paths() {
                fs_listdir(&self.get_path(i, path), i, &mut |name, is_dir, t| {
                    if seen.insert(name.to_string()) {
                        cb(name, is_dir, t)
                    } else {
                        false
                    }
                });
            }
        } else if self.valid(ty) {
            fs_listdir(&self.get_path(ty, path), ty, cb);
        } else {
            panic!("Type invalid");
        }
    }

    /// `ListDirectoryInfo`.
    ///
    /// # Panics
    /// On an invalid type.
    pub fn list_directory_info(
        &self,
        ty: i32,
        path: &str,
        cb: &mut dyn FnMut(&FsFileInfo, bool, i32) -> bool,
    ) {
        if ty == TYPE_ALL {
            let mut seen = HashSet::new();
            for i in 0..self.num_paths() {
                fs_listdir_fileinfo(&self.get_path(i, path), i, &mut |info, is_dir, t| {
                    if seen.insert(info.name.clone()) {
                        cb(info, is_dir, t)
                    } else {
                        false
                    }
                });
            }
        } else if self.valid(ty) {
            fs_listdir_fileinfo(&self.get_path(ty, path), ty, cb);
        } else {
            panic!("Type invalid");
        }
    }

    /// `OpenFile`: the file and the full path it was opened from.
    ///
    /// # Panics
    /// When writing with a type other than `TYPE_SAVE`/`TYPE_ABSOLUTE`, or
    /// on an invalid type.
    pub fn open_file(&self, filename: &str, flags: i32, ty: i32) -> Option<(File, String)> {
        let ty = Self::translate_type(ty, filename);
        assert!(
            flags & IOFLAG_WRITE == 0 || ty == TYPE_SAVE || ty == TYPE_ABSOLUTE,
            "IOFLAG_WRITE only usable with TYPE_SAVE and TYPE_ABSOLUTE"
        );
        if ty == TYPE_ABSOLUTE {
            let p = self.get_path(TYPE_ABSOLUTE, filename);
            return io_open(&p, flags).map(|f| (f, p));
        }
        let filename = filename
            .strip_prefix("mapres/../")
            .filter(|rest| rest.starts_with("skins/"))
            .unwrap_or(filename);
        let b = filename.as_bytes();
        if b.first() == Some(&b'/')
            || b.first() == Some(&b'\\')
            || filename.contains("../")
            || filename.contains("..\\")
            || (cfg!(windows) && b.len() > 1 && b[1] == b':')
        {
            // don't escape base directory
            return None;
        }
        if ty == TYPE_ALL {
            for i in 0..self.num_paths() {
                let p = self.get_path(i, filename);
                if let Some(f) = io_open(&p, flags) {
                    return Some((f, p));
                }
            }
            None
        } else if self.valid(ty) {
            let p = self.get_path(ty, filename);
            io_open(&p, flags).map(|f| (f, p))
        } else {
            panic!("Type invalid");
        }
    }

    fn generic_exists(&self, filename: &str, ty: i32, check: fn(&str) -> bool) -> bool {
        let ty = Self::translate_type(ty, filename);
        if ty == TYPE_ALL {
            (0..self.num_paths()).any(|i| check(&self.get_path(i, filename)))
        } else if ty == TYPE_ABSOLUTE || self.valid(ty) {
            check(&self.get_path(ty, filename))
        } else {
            panic!("Type invalid");
        }
    }

    /// `FileExists`.
    pub fn file_exists(&self, filename: &str, ty: i32) -> bool {
        self.generic_exists(filename, ty, fs_is_file)
    }

    /// `FolderExists`.
    pub fn folder_exists(&self, filename: &str, ty: i32) -> bool {
        self.generic_exists(filename, ty, fs_is_dir)
    }

    /// `ReadFile`.
    pub fn read_file(&self, filename: &str, ty: i32) -> Option<Vec<u8>> {
        let (mut f, _) = self.open_file(filename, IOFLAG_READ, ty)?;
        io_read_all(&mut f)
    }

    /// `ReadFileStr`: like [`Storage::read_file`] but `None` if the file
    /// contains a NUL byte.
    pub fn read_file_str(&self, filename: &str, ty: i32) -> Option<Vec<u8>> {
        let data = self.read_file(filename, ty)?;
        if data.contains(&0) { None } else { Some(data) }
    }

    /// `RetrieveTimes`: `(created, modified)`.
    pub fn retrieve_times(&self, filename: &str, ty: i32) -> Option<(i64, i64)> {
        assert!(ty == TYPE_ABSOLUTE || self.valid(ty), "Type invalid");
        fs_file_time(&self.get_path(ty, filename))
    }

    /// `CalculateHashes`: `(sha256, crc32)` of the file.
    pub fn calculate_hashes(&self, filename: &str, ty: i32) -> Option<([u8; 32], u32)> {
        let (mut f, _) = self.open_file(filename, IOFLAG_READ, ty)?;
        let mut sha = Sha256::new();
        let mut crc = crc32fast::Hasher::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = f.read(&mut buf).unwrap_or(0);
            if n == 0 {
                break;
            }
            sha.update(&buf[..n]);
            crc.update(&buf[..n]);
        }
        Some((sha.finalize().into(), crc.finalize()))
    }

    fn find_file_rec(&self, filename: &str, path: &str, ty: i32, found: &mut Option<String>) {
        let mut cb = |name: &str, is_dir: bool, t: i32| -> bool {
            if is_dir {
                if name.starts_with('.') {
                    return false;
                }
                let sub = path_buf(format!("{path}/{name}"));
                self.find_file_rec(filename, &sub, t, found);
                found.is_some()
            } else if name == filename {
                *found = Some(path_buf(format!("{path}/{filename}")));
                true
            } else {
                false
            }
        };
        fs_listdir(&self.get_path(ty, path), ty, &mut cb);
    }

    /// `FindFile`: the first `path/.../filename` (depth first in directory
    /// order, skipping folders that start with `.`).
    pub fn find_file(&self, filename: &str, path: &str, ty: i32) -> Option<String> {
        let mut found = None;
        if ty == TYPE_ALL {
            for i in 0..self.num_paths() {
                self.find_file_rec(filename, path, i, &mut found);
                if found.is_some() {
                    return found;
                }
            }
        } else if self.valid(ty) {
            self.find_file_rec(filename, path, ty, &mut found);
        } else {
            panic!("Type invalid");
        }
        found
    }

    fn find_files_rec(&self, filename: &str, path: &str, ty: i32, entries: &mut BTreeSet<String>) {
        let mut cb = |name: &str, is_dir: bool, t: i32| -> bool {
            if is_dir {
                if !name.starts_with('.') {
                    let sub = path_buf(format!("{path}/{name}"));
                    self.find_files_rec(filename, &sub, t, entries);
                }
            } else if name == filename {
                entries.insert(path_buf(format!("{path}/{filename}")));
            }
            false
        };
        fs_listdir(&self.get_path(ty, path), ty, &mut cb);
    }

    /// `FindFiles`: adds every match to `entries` and returns its size.
    pub fn find_files(
        &self,
        filename: &str,
        path: &str,
        ty: i32,
        entries: &mut BTreeSet<String>,
    ) -> usize {
        if ty == TYPE_ALL {
            for i in 0..self.num_paths() {
                self.find_files_rec(filename, path, i, entries);
            }
        } else if self.valid(ty) {
            self.find_files_rec(filename, path, ty, entries);
        } else {
            panic!("Type invalid");
        }
        entries.len()
    }

    /// `RemoveFile`.
    pub fn remove_file(&self, filename: &str, ty: i32) -> bool {
        assert!(ty == TYPE_ABSOLUTE || self.valid(ty), "Type invalid");
        fs_remove(&self.get_path(ty, filename))
    }

    /// `RemoveFolder`.
    pub fn remove_folder(&self, filename: &str, ty: i32) -> bool {
        assert!(ty == TYPE_ABSOLUTE || self.valid(ty), "Type invalid");
        fs_removedir(&self.get_path(ty, filename))
    }

    /// `RemoveBinaryFile`.
    pub fn remove_binary_file(&self, filename: &str) -> bool {
        fs_remove(&self.get_binary_path(filename))
    }

    /// `RenameFile`.
    pub fn rename_file(&self, old: &str, new: &str, ty: i32) -> bool {
        assert!(self.valid(ty), "Type invalid");
        fs_rename(&self.get_path(ty, old), &self.get_path(ty, new))
    }

    /// `RenameBinaryFile`.
    pub fn rename_binary_file(&self, old: &str, new: &str) -> bool {
        let old = self.get_binary_path(old);
        let new = self.get_binary_path(new);
        if !fs_makedir_rec_for(&new) {
            log::error!(target: "storage", "failed to create folders for: {new}");
            return false;
        }
        fs_rename(&old, &new)
    }

    /// `CreateFolder`.
    pub fn create_folder(&self, folder: &str, ty: i32) -> bool {
        assert!(self.valid(ty), "Type invalid");
        fs_makedir(&self.get_path(ty, folder))
    }

    /// `GetCompletePath`.
    pub fn get_complete_path(&self, ty: i32, dir: &str) -> String {
        let ty = Self::translate_type(ty, dir);
        assert!(self.valid(ty), "Type invalid");
        self.get_path(ty, dir)
    }

    /// `GetBinaryPath`.
    pub fn get_binary_path(&self, filename: &str) -> String {
        if self.binarydir.is_empty() {
            path_buf(filename.to_string())
        } else {
            path_buf(format!("{}/{filename}", self.binarydir))
        }
    }

    /// `GetBinaryPathAbsolute`.
    pub fn get_binary_path_absolute(&self, filename: &str) -> String {
        let p = self.get_binary_path(filename);
        if fs_is_relative_path(&p) {
            match fs_getcwd() {
                Some(cwd) => path_buf(format!("{cwd}/{p}")),
                None => String::new(),
            }
        } else {
            p
        }
    }

    /// `IStorage::FormatTmpPath`: `<path>.<pid>.tmp`.
    pub fn format_tmp_path(path: &str) -> String {
        path_buf(format!("{path}.{}.tmp", process_id()))
    }
}

// ------------------------------------------------- adapters for other crates

impl renet_console::ConsoleStorage for Storage {
    fn read_file(&self, filename: &str, storage_type: i32) -> Option<Vec<u8>> {
        Storage::read_file(self, filename, storage_type)
    }
}

impl renet_sound::SoundStorage for Storage {
    fn read_file(&self, filename: &str, storage_type: i32) -> Option<Vec<u8>> {
        Storage::read_file(self, filename, storage_type)
    }
}

impl renet_console::config::ConfigStorage for Storage {
    fn write_file(&self, filename: &str, data: &[u8]) -> bool {
        use std::io::Write;
        let Some((mut f, _)) = self.open_file(filename, IOFLAG_WRITE, TYPE_SAVE) else {
            return false;
        };
        f.write_all(data).is_ok() && f.sync_all().is_ok()
    }

    fn rename_file(&self, old: &str, new: &str) -> bool {
        Storage::rename_file(self, old, new, TYPE_SAVE)
    }
}
