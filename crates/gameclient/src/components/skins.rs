//! `CSkins` (`components/skins.cpp`): the 0.6 skin containers with their
//! loading states, the skin list of the settings, the favorites, the
//! naming rules, the event prefix, the lookup with its fallbacks, the load
//! and download jobs and the skin image loading (`LoadSkinData`,
//! `LoadSkinFinish`).
//!
//! `m_Skins` is an `unordered_map` upstream; here it is sorted by name, so
//! when more skins are pending than can load in one update, they start in
//! name order instead of hash order.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use renet_engine::http::{Http, HttpLog, HttpRequest, HttpState, Timeout};
use renet_engine::jobs::{Job, JobCore, JobState};
use renet_engine::storage::{Storage, TYPE_ALL, TYPE_SAVE};
use renet_graphics::Warning;
use renet_render::render_tools::{Skin, SkinDescriptor};
use renet_ui::UiId;

use crate::component::{Component, Ctx};
use crate::localization::localize;
use crate::util::{TimeSeason, str_utf8_comp_nocase_num, time_season};

/// `VANILLA_SKINS`.
pub const VANILLA_SKINS: [&str; 18] = [
    "bluekitty",
    "bluestripe",
    "brownbear",
    "cammo",
    "cammostripes",
    "coala",
    "default",
    "limekitty",
    "pinky",
    "redbopp",
    "redstripe",
    "saddo",
    "toptri",
    "twinbop",
    "twintri",
    "warpaint",
    "x_ninja",
    "x_spec",
];

/// `sizeof(CSkin::m_aName)`.
pub const SKIN_NAME_SIZE: usize = 24;

/// `CSkin::m_aSkinNameRestrictions`.
pub const SKIN_NAME_RESTRICTIONS: &str =
    "Skin names must be valid filenames shorter than 24 characters.";

/// `CSkin::IsValidName(pName)`.
pub fn is_valid_name(name: &str) -> bool {
    if name.len() >= SKIN_NAME_SIZE {
        return false;
    }
    renet_client::util::str_valid_filename(name)
}

/// `CSkins::IsSpecialSkin(pName)`: `x_` prefix (case-insensitive).
pub fn is_special_skin(name: &str) -> bool {
    str_utf8_comp_nocase_num(name.as_bytes(), b"x_", 2) == 0
}

/// `CSkins::IsVanillaSkin(pName)`.
pub fn is_vanilla_skin(name: &str) -> bool {
    VANILLA_SKINS.contains(&name)
}

const MS: i64 = 1_000_000;
const MIN_REQUESTED_TIME_FOR_PENDING: i64 = 250 * MS;
const MAX_REQUESTED_TIME_FOR_PENDING: i64 = 500 * MS;
const MIN_UNLOAD_TIME_PENDING: i64 = 1000 * MS;
const MIN_UNLOAD_TIME_LOADED: i64 = 2000 * MS;

/// `time_get_nanoseconds()`.
fn time_get_nanoseconds() -> i64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START
        .get_or_init(std::time::Instant::now)
        .elapsed()
        .as_nanos() as i64
}

/// `CSkinContainer::EType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContainerType {
    /// Skin should be loaded locally (from skins folder).
    Local,
    /// Skin should be downloaded (or loaded from downloadedskins).
    Download,
}

/// `CSkinContainer::EState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SkinState {
    Unloaded,
    Pending,
    Loading,
    Loaded,
    Error,
    NotFound,
}

/// `CSkins::CSkinContainer`.
pub struct SkinContainer {
    name: String,
    ty: ContainerType,
    storage_type: i32,
    vanilla: bool,
    special: bool,
    always_loaded: bool,
    state: SkinState,
    skin: Option<Skin>,
    load_job: Option<Arc<SkinLoadJob>>,
    first_load_request: Option<i64>,
    last_load_request: Option<i64>,
    in_usage_list: bool,
}

impl SkinContainer {
    fn new(name: &str, ty: ContainerType, storage_type: i32) -> Self {
        let vanilla = is_vanilla_skin(name);
        SkinContainer {
            name: name.to_owned(),
            ty,
            storage_type,
            vanilla,
            special: is_special_skin(name),
            // Vanilla skins are loaded immediately and not unloaded
            always_loaded: vanilla,
            state: SkinState::Unloaded,
            skin: None,
            load_job: None,
            first_load_request: None,
            last_load_request: None,
            in_usage_list: false,
        }
    }
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn ty(&self) -> ContainerType {
        self.ty
    }
    pub fn storage_type(&self) -> i32 {
        self.storage_type
    }
    pub fn is_vanilla(&self) -> bool {
        self.vanilla
    }
    pub fn is_special(&self) -> bool {
        self.special
    }
    pub fn is_always_loaded(&self) -> bool {
        self.always_loaded
    }
    pub fn state(&self) -> SkinState {
        self.state
    }
    pub fn skin(&self) -> Option<&Skin> {
        self.skin.as_ref()
    }

    /// `DetermineInitialState`.
    fn determine_initial_state(&self, cfg: &renet_console::Config) -> SkinState {
        if self.always_loaded {
            // Load immediately if it should always be loaded
            SkinState::Pending
        } else if (cfg.cl_vanilla_skins_only != 0 && !self.vanilla)
            || (self.ty == ContainerType::Download && cfg.cl_download_skins == 0)
        {
            // Fail immediately if it shouldn't be loaded
            SkinState::NotFound
        } else {
            SkinState::Unloaded
        }
    }
}

/// `CSkins::CSkinListEntry`.
#[derive(Clone)]
pub struct SkinListEntry {
    name: String,
    favorite: bool,
    selected_main: bool,
    selected_dummy: bool,
    name_match: Option<(usize, usize)>,
    list_item_id: UiId,
    favorite_button_id: UiId,
    error_tooltip_id: UiId,
}

impl SkinListEntry {
    /// The name of `SkinContainer()`.
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn is_favorite(&self) -> bool {
        self.favorite
    }
    pub fn is_selected_main(&self) -> bool {
        self.selected_main
    }
    pub fn is_selected_dummy(&self) -> bool {
        self.selected_dummy
    }
    /// (start, length) in bytes.
    pub fn name_match(&self) -> Option<(usize, usize)> {
        self.name_match
    }
    pub fn list_item_id(&self) -> UiId {
        self.list_item_id
    }
    pub fn favorite_button_id(&self) -> UiId {
        self.favorite_button_id
    }
    pub fn error_tooltip_id(&self) -> UiId {
        self.error_tooltip_id
    }

    /// `operator<`: favorites first, then by name.
    fn less(&self, other: &Self) -> bool {
        if self.favorite && !other.favorite {
            return true;
        }
        if !self.favorite && other.favorite {
            return false;
        }
        self.name.as_bytes() < other.name.as_bytes()
    }
}

/// `CSkins::CSkinList`.
pub struct SkinList {
    skins: Vec<SkinListEntry>,
    unfiltered_count: i32,
    needs_update: bool,
}

impl Default for SkinList {
    fn default() -> Self {
        SkinList {
            skins: Vec::new(),
            unfiltered_count: 0,
            needs_update: true,
        }
    }
}

impl SkinList {
    pub fn skins(&self) -> &[SkinListEntry] {
        &self.skins
    }
    pub fn unfiltered_count(&self) -> i32 {
        self.unfiltered_count
    }
    pub fn force_refresh(&mut self) {
        self.needs_update = true;
    }
}

/// `CSkins::CSkinLoadingStats`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkinLoadingStats {
    pub num_unloaded: usize,
    pub num_pending: usize,
    pub num_loading: usize,
    pub num_loaded: usize,
    pub num_error: usize,
    pub num_not_found: usize,
}

/// What a load job hands back (`m_Data`, `m_NotFound` and the warnings the
/// graphics frontend would have added from the job thread).
#[derive(Default)]
struct JobResult {
    data: Option<SkinLoadData>,
    not_found: bool,
    warnings: Vec<Warning>,
    /// `LoadPng`'s pnglite incompatibility flags with their context.
    pnglite: Vec<(i32, String)>,
}

/// What kind of `CAbstractSkinLoadJob` this is.
enum JobKind {
    /// `CSkinLoadJob`.
    Local { storage_type: i32 },
    /// `CSkinDownloadJob`.
    Download {
        base_url: String,
        http: Option<Arc<Http>>,
        get_request: Mutex<Option<Arc<HttpRequest>>>,
    },
}

/// `CSkins::CAbstractSkinLoadJob` and its two subclasses.
pub struct SkinLoadJob {
    core: JobCore,
    name: String,
    storage: Arc<Storage>,
    kind: JobKind,
    result: Mutex<JobResult>,
    aborted: AtomicBool,
}

impl SkinLoadJob {
    fn new(name: &str, storage: Arc<Storage>, kind: JobKind) -> Self {
        let job = SkinLoadJob {
            core: JobCore::new(),
            name: name.to_owned(),
            storage,
            kind,
            result: Mutex::new(JobResult::default()),
            aborted: AtomicBool::new(false),
        };
        job.core.set_abortable(true);
        job
    }

    fn state_aborted(&self) -> bool {
        self.core.state() == JobState::Aborted || self.aborted.load(Ordering::SeqCst)
    }

    /// `LoadPng` from bytes plus `LoadSkinData`, into the result.
    fn load_from_bytes(&self, bytes: &[u8], context_name: &str, res: &mut JobResult) -> bool {
        match renet_image::png::load_png(bytes, context_name) {
            Ok(loaded) => {
                if loaded.pnglite_incompatible != 0 {
                    res.pnglite
                        .push((loaded.pnglite_incompatible, context_name.to_owned()));
                }
                if self.state_aborted() {
                    return true;
                }
                let mut info = loaded.image;
                res.data = load_skin_data_warn(&mut res.warnings, &self.name, &mut info);
                true
            }
            Err(_) => false,
        }
    }

    /// `CSkinLoadJob::Run`.
    fn run_local(&self, storage_type: i32) {
        let path = format!("skins/{}.png", self.name);
        let mut res = JobResult::default();
        let loaded = self
            .storage
            .read_file(&path, storage_type)
            .is_some_and(|bytes| self.load_from_bytes(&bytes, &path, &mut res));
        if !loaded {
            log::error!(target: "skins", "Failed to load PNG of skin '{}' from '{}'", self.name, path);
        }
        *self.result.lock().unwrap() = res;
    }

    /// `CSkinDownloadJob::Run`.
    fn run_download(
        &self,
        base_url: &str,
        http: &Option<Arc<Http>>,
        get_request: &Mutex<Option<Arc<HttpRequest>>>,
    ) {
        let mut res = JobResult::default();
        let escaped = renet_engine::http::escape_url(256, &self.name);
        let url = format!("{base_url}{escaped}.png");
        let path_real = format!("downloadedskins/{}.png", self.name);

        let timeout = Timeout::new(10000, 0, 8192, 10);
        const MAX_RESPONSE_SIZE: i64 = 10 * 1024 * 1024; // 10 MiB

        let make_get = |skip_by_file_time: bool| {
            let mut get = HttpRequest::get_both(&url, &self.storage, &path_real, TYPE_SAVE);
            get.set_timeout(timeout);
            get.set_max_response_size(MAX_RESPONSE_SIZE);
            get.set_validate_before_overwrite(true);
            if !skip_by_file_time {
                get.set_skip_by_file_time(false);
            }
            get.set_log_progress(HttpLog::None);
            get.set_fail_on_error_status(false);
            Arc::new(get)
        };

        let Some(http) = http else {
            *self.result.lock().unwrap() = res;
            return;
        };

        let mut get = make_get(true);
        *get_request.lock().unwrap() = Some(get.clone());
        http.run(get.clone());

        // Load existing file while waiting for the HTTP request
        if let Some(bytes) = self.storage.read_file(&path_real, TYPE_SAVE) {
            self.load_from_bytes(&bytes, &path_real, &mut res);
            if self.state_aborted() && res.data.is_none() {
                *self.result.lock().unwrap() = res;
                return;
            }
        }

        get.wait();
        *get_request.lock().unwrap() = None;
        if get.state() != HttpState::Done || self.state_aborted() || get.status_code() >= 400 {
            // 404 Not Found
            res.not_found = get.state() == HttpState::Done && get.status_code() == 404;
            *self.result.lock().unwrap() = res;
            return;
        }
        if get.status_code() == 304 {
            // 304 Not Modified
            let success = res.data.is_some();
            get.on_validation(success);
            if success {
                // Local skin is up-to-date and was loaded successfully
                *self.result.lock().unwrap() = res;
                return;
            }

            log::error!(
                target: "skins",
                "Failed to load PNG of existing downloaded skin '{}' from '{}', downloading it again",
                self.name,
                path_real
            );
            get = make_get(false);
            *get_request.lock().unwrap() = Some(get.clone());
            http.run(get.clone());
            get.wait();
            *get_request.lock().unwrap() = None;
            if get.state() != HttpState::Done || self.state_aborted() || get.status_code() >= 400 {
                res.not_found = get.state() == HttpState::Done && get.status_code() == 404;
                *self.result.lock().unwrap() = res;
                return;
            }
        }

        let result = get.result();

        res.data = None;
        let success = self.load_from_bytes(&result, &url, &mut res);
        if !success {
            log::error!(
                target: "skins",
                "Failed to load PNG of skin '{}' downloaded from '{}' (size {})",
                self.name,
                url,
                result.len()
            );
        }
        get.on_validation(success);
        *self.result.lock().unwrap() = res;
    }
}

impl Job for SkinLoadJob {
    fn core(&self) -> &JobCore {
        &self.core
    }

    fn run(&self) {
        match &self.kind {
            JobKind::Local { storage_type } => self.run_local(*storage_type),
            JobKind::Download {
                base_url,
                http,
                get_request,
            } => self.run_download(base_url, http, get_request),
        }
    }

    fn abort(&self) -> bool {
        if !self.core().abort() {
            return false;
        }
        self.aborted.store(true, Ordering::SeqCst);
        if let JobKind::Download { get_request, .. } = &self.kind
            && let Some(req) = get_request.lock().unwrap().take()
        {
            req.abort();
        }
        true
    }
}

/// `CSkins`.
pub struct Skins {
    /// `m_aEventSkinPrefix`.
    pub event_skin_prefix: String,
    /// `m_Skins`.
    skins: BTreeMap<String, SkinContainer>,
    /// `m_ContainerUpdateTime`.
    container_update_time: Option<i64>,
    /// `m_SkinsUsageList`: most recently used first.
    skins_usage_list: VecDeque<String>,
    /// `m_SkinList`.
    skin_list: SkinList,
    /// `m_Favorites` (shared with the console commands and the config save
    /// callback).
    favorites: std::rc::Rc<std::cell::RefCell<BTreeSet<String>>>,
    /// Set by the console side (favorites, `player_skin`/`dummy_skin`
    /// chains) to `ForceRefresh()` the skin list.
    list_refresh: std::rc::Rc<std::cell::Cell<bool>>,
    /// `m_PlaceholderSkin`.
    pub placeholder_skin: Skin,
}

impl Default for Skins {
    fn default() -> Self {
        let mut placeholder_skin = Skin::default();
        placeholder_skin.blood_color = renet_graphics::ColorRgba::new(1.0, 1.0, 1.0, 1.0);
        let b = &mut placeholder_skin.metrics.body;
        (
            b.width,
            b.height,
            b.offset_x,
            b.offset_y,
            b.max_width,
            b.max_height,
        ) = (64, 64, 16, 16, 96, 96);
        let f = &mut placeholder_skin.metrics.feet;
        (
            f.width,
            f.height,
            f.offset_x,
            f.offset_y,
            f.max_width,
            f.max_height,
        ) = (32, 16, 16, 8, 64, 32);
        Skins {
            event_skin_prefix: String::new(),
            skins: BTreeMap::new(),
            container_update_time: None,
            skins_usage_list: VecDeque::new(),
            skin_list: SkinList::default(),
            favorites: Default::default(),
            list_refresh: Default::default(),
            placeholder_skin,
        }
    }
}

impl Skins {
    /// `RefreshEventSkins()`.
    pub fn refresh_event_skins_cfg(&mut self, cfg: &renet_console::Config) {
        self.event_skin_prefix.clear();
        if cfg.events != 0 && time_season() == TimeSeason::Xmas {
            self.event_skin_prefix = "santa".to_owned();
        }
    }

    /// `RefreshEventSkins()` from a hook.
    pub fn refresh_event_skins(&mut self, ctx: &mut Ctx<'_>) {
        let cfg = ctx.config().clone();
        self.refresh_event_skins_cfg(&cfg);
    }

    /// `SkinPrefix()`.
    pub fn skin_prefix<'a>(&'a self, cfg: &'a renet_console::Config) -> &'a str {
        if cfg.cl_vanilla_skins_only != 0 {
            return "";
        }
        if !self.event_skin_prefix.is_empty() {
            return &self.event_skin_prefix;
        }
        &cfg.cl_skin_prefix
    }

    /// `CSkinContainer::RequestLoad`.
    fn request_load(&mut self, name: &str) {
        let Some(c) = self.skins.get_mut(name) else {
            return;
        };
        if c.always_loaded {
            return;
        }

        // Delay loading skins a bit after the load has been requested to avoid loading a lot of skins
        // when quickly scrolling through lists or if a player with a new skin quickly joins and leaves.
        if c.state == SkinState::Unloaded {
            let now = time_get_nanoseconds();
            match (c.first_load_request, c.last_load_request) {
                (Some(first), Some(last)) if now - last <= MAX_REQUESTED_TIME_FOR_PENDING => {
                    if now - first > MIN_REQUESTED_TIME_FOR_PENDING {
                        c.state = SkinState::Pending;
                    }
                }
                _ => {
                    c.first_load_request = Some(now);
                    c.last_load_request = c.first_load_request;
                }
            }
        } else if matches!(
            c.state,
            SkinState::Pending | SkinState::Loading | SkinState::Loaded
        ) {
            c.last_load_request = Some(time_get_nanoseconds());
        }

        if matches!(c.state, SkinState::Pending | SkinState::Loaded) {
            if c.in_usage_list
                && let Some(i) = self.skins_usage_list.iter().position(|n| n == name)
            {
                self.skins_usage_list.remove(i);
            }
            self.skins_usage_list.push_front(name.to_owned());
            c.in_usage_list = true;
        }
    }

    /// `CSkinContainer::SetState`.
    fn set_state(&mut self, name: &str, state: SkinState) {
        let Some(c) = self.skins.get_mut(name) else {
            return;
        };
        c.state = state;

        if matches!(
            state,
            SkinState::Pending | SkinState::Loading | SkinState::Loaded
        ) {
            self.request_load(name);
        } else {
            c.first_load_request = None;
            c.last_load_request = None;
        }

        let c = self.skins.get_mut(name).expect("container");
        if c.state != SkinState::Pending && c.state != SkinState::Loaded && c.in_usage_list {
            if let Some(i) = self.skins_usage_list.iter().position(|n| n == name) {
                self.skins_usage_list.remove(i);
            }
            c.in_usage_list = false;
        }

        self.skin_list.force_refresh();
    }

    /// Inserts a container in its initial state.
    fn insert_container(
        &mut self,
        cfg: &renet_console::Config,
        name: &str,
        ty: ContainerType,
        storage_type: i32,
    ) {
        let container = SkinContainer::new(name, ty, storage_type);
        let state = container.determine_initial_state(cfg);
        self.skins.insert(name.to_owned(), container);
        self.set_state(name, state);
    }

    /// `LoadSkinFinish`: the textures and the `LOADED` state.
    fn load_skin_finish_container(
        &mut self,
        gfx: &mut renet_graphics::Graphics,
        name: &str,
        data: &SkinLoadData,
    ) {
        let skin = load_skin_finish(gfx, data);
        if let Some(c) = self.skins.get_mut(name) {
            c.skin = Some(skin);
        }
        self.set_state(name, SkinState::Loaded);
    }

    /// `LoadSkinDirect(pName)`.
    pub fn load_skin_direct(
        &mut self,
        gfx: &mut renet_graphics::Graphics,
        cfg: &renet_console::Config,
        name: &str,
    ) {
        if self.skins.contains_key(name) {
            return;
        }
        self.insert_container(cfg, name, ContainerType::Local, TYPE_ALL);

        let path = format!("skins/{name}.png");
        self.set_state(name, SkinState::Loading);
        match gfx.load_png(&path, TYPE_ALL) {
            None => {
                log::error!(target: "skins", "Failed to load PNG of skin '{name}' from '{path}'");
                self.set_state(name, SkinState::Error);
            }
            Some(mut info) => match load_skin_data(gfx, name, &mut info) {
                Some(data) => self.load_skin_finish_container(gfx, name, &data),
                None => self.set_state(name, SkinState::Error),
            },
        }
    }

    /// `Refresh(SkinLoadedCallback)`: unloads every skin, loads `default`
    /// and rescans the `skins` directory.
    pub fn refresh(&mut self, ctx: &mut Ctx<'_>, skin_loaded: &mut dyn FnMut(&mut Ctx<'_>)) {
        let cfg = ctx.config().clone();
        {
            let mut gfx = ctx.media.graphics.borrow_mut();
            for c in self.skins.values_mut() {
                if let Some(job) = c.load_job.take() {
                    job.abort();
                }
                if let Some(skin) = &mut c.skin {
                    unload_textures(&mut gfx, &mut skin.original_skin);
                    unload_textures(&mut gfx, &mut skin.colorable_skin);
                }
            }
            self.skins.clear();
            self.skins_usage_list.clear();

            self.load_skin_direct(&mut gfx, &cfg, "default");
        }
        skin_loaded(ctx);

        let storage = ctx.client.storage.clone();
        let mut found = Vec::new();
        storage.list_directory(TYPE_ALL, "skins", &mut |name, is_dir, storage_type| {
            // `SkinScan`
            if is_dir {
                return false;
            }
            let Some(stem) = name.strip_suffix(".png") else {
                return false;
            };
            if !is_valid_name(stem) {
                log::error!(target: "skins", "Skin name is not valid: {stem}");
                log::error!(target: "skins", "{SKIN_NAME_RESTRICTIONS}");
                return false;
            }
            found.push((stem.to_owned(), storage_type));
            false
        });
        for (name, storage_type) in found {
            // `m_Skins.insert` keeps an existing entry
            if !self.skins.contains_key(&name) {
                self.insert_container(&cfg, &name, ContainerType::Local, storage_type);
            }
            skin_loaded(ctx);
        }
    }

    /// `LoadingStats()`.
    pub fn loading_stats(&self) -> SkinLoadingStats {
        let mut stats = SkinLoadingStats::default();
        for c in self.skins.values() {
            match c.state {
                SkinState::Unloaded => stats.num_unloaded += 1,
                SkinState::Pending => stats.num_pending += 1,
                SkinState::Loading => stats.num_loading += 1,
                SkinState::Loaded => stats.num_loaded += 1,
                SkinState::Error => stats.num_error += 1,
                SkinState::NotFound => stats.num_not_found += 1,
            }
        }
        stats
    }

    fn take_list_refresh(&mut self) {
        if self.list_refresh.replace(false) {
            self.skin_list.force_refresh();
        }
    }

    /// `SkinList()`.
    pub fn skin_list(&mut self, cfg: &renet_console::Config) -> &mut SkinList {
        self.take_list_refresh();
        if !self.skin_list.needs_update {
            return &mut self.skin_list;
        }

        let mut entries = Vec::new();
        let mut unfiltered_count = 0;

        // Ensure all favorite skins are present as skin containers so they are included in the next loop.
        let favorites: Vec<String> = self.favorites.borrow().iter().cloned().collect();
        for favorite in &favorites {
            self.find_container_or_none(cfg, favorite);
        }

        for c in self.skins.values() {
            if c.special {
                continue;
            }

            let selected_main = c.name == cfg.player_skin;
            let selected_dummy = c.name == cfg.dummy_skin;
            let favorite = self.favorites.borrow().contains(&c.name);

            // Don't include skins in the list that couldn't be found in the database except the current player
            // and dummy skins to avoid showing a lot of not-found entries while the user is typing a skin name.
            if c.state == SkinState::NotFound
                && !c.special
                && !selected_main
                && !selected_dummy
                && !favorite
            {
                continue;
            }
            unfiltered_count += 1;

            let mut name_match = None;
            if !cfg.cl_skin_filter_string.is_empty() {
                match crate::components::menus::browser::utf8_find_nocase_range(
                    &c.name,
                    &cfg.cl_skin_filter_string,
                ) {
                    None => continue,
                    Some((start, end)) => name_match = Some((start, end - start)),
                }
            }
            entries.push(SkinListEntry {
                name: c.name.clone(),
                favorite,
                selected_main,
                selected_dummy,
                name_match,
                list_item_id: UiId::new_unique(),
                favorite_button_id: UiId::new_unique(),
                error_tooltip_id: UiId::new_unique(),
            });
        }

        entries.sort_by(|a, b| {
            if a.less(b) {
                std::cmp::Ordering::Less
            } else if b.less(a) {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        });
        self.skin_list.skins = entries;
        self.skin_list.unfiltered_count = unfiltered_count;
        self.skin_list.needs_update = false;
        &mut self.skin_list
    }

    /// `CSkinListEntry::RequestLoad`.
    pub fn request_load_entry(&mut self, name: &str) {
        self.request_load(name);
    }

    /// `Find(pName)`: the skin, `default`, or the placeholder.
    pub fn find(&mut self, cfg: &renet_console::Config, name: &str) -> Skin {
        self.find_or_none(cfg, name)
            .or_else(|| self.find_or_none(cfg, "default"))
            .unwrap_or(self.placeholder_skin)
    }

    /// `Find(pName)`; the graphics are not needed any more, the skins load
    /// in `OnUpdate`.
    pub fn find_load(
        &mut self,
        _gfx: &mut renet_graphics::Graphics,
        cfg: &renet_console::Config,
        name: &str,
    ) -> Skin {
        self.find(cfg, name)
    }

    /// `FindContainerOrNullptr(pName)`: the container's name.
    pub fn find_container_or_none(
        &mut self,
        cfg: &renet_console::Config,
        name: &str,
    ) -> Option<String> {
        let prefix = self.skin_prefix(cfg).to_owned();
        if !prefix.is_empty() {
            // Larger than skin name length to allow IsValidName to check if it's too long
            let with_prefix = renet_console::cstr::copy_trunc_str(
                &format!("{prefix}_{name}"),
                2 * SKIN_NAME_SIZE + 2,
            );
            // If we find something, use it, otherwise fall back to normal skins.
            if let Some(n) = self.find_container_impl(cfg, &with_prefix)
                && self.skins[&n].state == SkinState::Loaded
            {
                return Some(n);
            }
        }
        self.find_container_impl(cfg, name)
    }

    /// The container by name, without creating one.
    pub fn container(&self, name: &str) -> Option<&SkinContainer> {
        self.skins.get(name)
    }

    /// `FindContainerImpl(pName)`.
    fn find_container_impl(&mut self, cfg: &renet_console::Config, name: &str) -> Option<String> {
        if !is_valid_name(name) {
            return None;
        }
        if !self.skins.contains_key(name) {
            self.insert_container(cfg, name, ContainerType::Download, TYPE_SAVE);
        }
        self.request_load(name);
        Some(name.to_owned())
    }

    /// `FindOrNullptr(pName)`.
    pub fn find_or_none(&mut self, cfg: &renet_console::Config, name: &str) -> Option<Skin> {
        let n = self.find_container_or_none(cfg, name)?;
        let c = &self.skins[&n];
        if c.state != SkinState::Loaded {
            return None;
        }
        c.skin
    }

    /// `AddFavorite(pName)`.
    pub fn add_favorite(&mut self, name: &str) {
        add_favorite(&self.favorites, name);
        self.skin_list.force_refresh();
    }

    /// `RemoveFavorite(pName)`.
    pub fn remove_favorite(&mut self, name: &str) {
        if self.favorites.borrow_mut().remove(name) {
            self.skin_list.force_refresh();
        }
    }

    /// `IsFavorite(pName)`.
    pub fn is_favorite(&self, name: &str) -> bool {
        self.favorites.borrow().contains(name)
    }

    /// `RandomizeSkin(Dummy)`.
    pub fn randomize_skin(&mut self, cfg: &mut renet_console::Config, dummy: bool) {
        use crate::rand::{rand, random_float, random_float_range};
        // complementary, triadic, analogous
        const SCHEMES: [f32; 5] = [1.0 / 2.0, 1.0 / 3.0, 1.0 / -3.0, 1.0 / 12.0, 1.0 / -12.0];
        let use_custom_color = if dummy {
            cfg.dummy_use_custom_color
        } else {
            cfg.player_use_custom_color
        };
        if use_custom_color != 0 {
            let goal_sat = random_float_range(0.3, 1.0);
            // max allowed lightness before we start losing saturation
            let max_body_lht = 1.0 - goal_sat * goal_sat;

            let body_h = random_float();
            let body_l = random_float_range(0.0, max_body_lht);
            let body_s = (goal_sat * goal_sat / (1.0 - body_l)).clamp(0.0, 1.0);

            let feet_h = (body_h + SCHEMES[(rand() as usize) % SCHEMES.len()]) % 1.0;
            let feet_l = random_float();
            let feet_s = (goal_sat * goal_sat / (1.0 - feet_l)).clamp(0.0, 1.0);

            let body = renet_ui::color::ColorHsla::new(body_h, body_s, body_l, 1.0).pack(false);
            let feet = renet_ui::color::ColorHsla::new(feet_h, feet_s, feet_l, 1.0).pack(false);
            if dummy {
                cfg.dummy_color_body = body;
                cfg.dummy_color_feet = feet;
            } else {
                cfg.player_color_body = body;
                cfg.player_color_feet = feet;
            }
        }

        let considered: Vec<&str> = self
            .skins
            .values()
            .filter(|c| {
                !(c.state == SkinState::Error || c.state == SkinState::NotFound || c.special)
            })
            .map(|c| c.name.as_str())
            .collect();
        let random_skin = if considered.is_empty() {
            "default".to_owned()
        } else {
            considered[(rand() as usize) % considered.len()].to_owned()
        };

        let skin = renet_console::cstr::copy_trunc_str(&random_skin, SKIN_NAME_SIZE);
        if dummy {
            cfg.dummy_skin = skin;
        } else {
            cfg.player_skin = skin;
        }
        self.skin_list.force_refresh();
    }

    /// `UpdateUnloadSkins`.
    fn update_unload_skins(
        &mut self,
        gfx: &mut renet_graphics::Graphics,
        cfg: &renet_console::Config,
        stats: &mut SkinLoadingStats,
    ) {
        let max = cfg.cl_skins_loaded_max as usize;
        if stats.num_pending + stats.num_loaded + stats.num_loading <= max {
            return;
        }

        let unload_start = time_get_nanoseconds();
        let mut num_to_unload =
            (stats.num_pending + stats.num_loaded + stats.num_loading - max).min(16);
        let max_skipped = self.skins_usage_list.len() / 8;
        let mut num_skipped = 0;
        let names: Vec<String> = self.skins_usage_list.iter().rev().cloned().collect();
        for name in names {
            if num_to_unload == 0 || num_skipped >= max_skipped {
                break;
            }
            let c = self
                .skins
                .get_mut(&name)
                .expect("m_SkinsUsageList contains skin not in m_Skins");
            assert!(
                !c.always_loaded,
                "m_SkinsUsageList contains skins with m_AlwaysLoaded"
            );
            if c.state != SkinState::Pending && c.state != SkinState::Loaded {
                assert!(
                    c.state == SkinState::Loading,
                    "m_SkinsUsageList contains skin which is not PENDING, LOADING or LOADED"
                );
                num_skipped += 1;
                continue;
            }
            let time_unused = unload_start - c.last_load_request.expect("load requested");
            let min_unload_time = if c.state == SkinState::Loaded {
                MIN_UNLOAD_TIME_LOADED
            } else {
                MIN_UNLOAD_TIME_PENDING
            };
            if time_unused < min_unload_time {
                num_skipped += 1;
                continue;
            }
            if c.state == SkinState::Loaded {
                if let Some(mut skin) = c.skin.take() {
                    unload_textures(gfx, &mut skin.original_skin);
                    unload_textures(gfx, &mut skin.colorable_skin);
                }
                stats.num_loaded -= 1;
            } else {
                stats.num_pending -= 1;
            }
            stats.num_unloaded += 1;
            self.set_state(&name, SkinState::Unloaded);
            num_to_unload -= 1;
        }
    }

    /// `UpdateStartLoading`.
    fn update_start_loading(&mut self, ctx: &Ctx<'_>, stats: &mut SkinLoadingStats) {
        let cfg = ctx.config();
        let names: Vec<String> = self.skins.keys().cloned().collect();
        for name in names {
            if stats.num_pending == 0
                || stats.num_loading + stats.num_loaded >= cfg.cl_skins_loaded_max as usize
            {
                break;
            }
            let c = &self.skins[&name];
            if c.state != SkinState::Pending {
                continue;
            }
            let kind = match c.ty {
                ContainerType::Local => JobKind::Local {
                    storage_type: c.storage_type,
                },
                ContainerType::Download => JobKind::Download {
                    base_url: if cfg.cl_download_community_skins != 0 {
                        cfg.cl_skin_community_download_url.clone()
                    } else {
                        cfg.cl_skin_download_url.clone()
                    },
                    http: ctx.client.http().cloned(),
                    get_request: Mutex::new(None),
                },
            };
            let job = Arc::new(SkinLoadJob::new(&name, ctx.client.storage.clone(), kind));
            ctx.client.jobs().add(job.clone());
            self.skins.get_mut(&name).expect("container").load_job = Some(job);
            self.set_state(&name, SkinState::Loading);
            stats.num_pending -= 1;
            stats.num_loading += 1;
        }
    }

    /// `UpdateFinishLoading`: returns the names of the skins that finished
    /// (`GameClient()->OnSkinUpdate(...)`).
    fn update_finish_loading(
        &mut self,
        gfx: &mut renet_graphics::Graphics,
        stats: &mut SkinLoadingStats,
        start_time: i64,
        max_time: i64,
    ) -> Vec<String> {
        let mut updated = Vec::new();
        let names: Vec<String> = self.skins.keys().cloned().collect();
        for name in names {
            if stats.num_loading == 0 {
                break;
            }
            let c = &self.skins[&name];
            if c.state != SkinState::Loading {
                continue;
            }
            let job = c
                .load_job
                .clone()
                .expect("Skin container in loading state must have a load job");
            if !job.core().done() {
                continue;
            }
            stats.num_loading -= 1;
            let mut res = std::mem::take(&mut *job.result.lock().unwrap());
            for w in res.warnings.drain(..) {
                gfx.add_warning(w);
            }
            if gfx.warns_pnglite_incompatible_images() {
                for (flags, context) in res.pnglite.drain(..) {
                    gfx.add_warning(renet_graphics::Graphics::pnglite_warning(flags, &context));
                }
            }
            if job.core().state() == JobState::Done
                && let Some(data) = &res.data
            {
                self.load_skin_finish_container(gfx, &name, data);
                updated.push(name.clone());
                self.skins.get_mut(&name).expect("container").load_job = None;
                stats.num_loaded += 1;
                if time_get_nanoseconds() - start_time >= max_time {
                    // Avoid using too much frame time for loading skins
                    break;
                }
            } else {
                if job.core().state() == JobState::Done && res.not_found {
                    self.set_state(&name, SkinState::NotFound);
                    stats.num_not_found += 1;
                } else {
                    self.set_state(&name, SkinState::Error);
                    stats.num_error += 1;
                }
                self.skins.get_mut(&name).expect("container").load_job = None;
            }
        }
        updated
    }
}

/// `AddFavorite(pName)` on the shared set.
fn add_favorite(favorites: &std::cell::RefCell<BTreeSet<String>>, name: &str) {
    if !is_valid_name(name) {
        log::error!(target: "skins", "Favorite skin name '{name}' is not valid");
        log::error!(target: "skins", "{SKIN_NAME_RESTRICTIONS}");
        return;
    }
    favorites.borrow_mut().insert(name.to_owned());
}

/// `CGameClient::OnSkinUpdate(pSkinName)`.
fn on_skin_update(ctx: &mut Ctx<'_>, skin_name: &str, prefix: &str) {
    // If the refreshed skin's name starts with the current skin prefix, we also have to
    // refresh skins matching the unprefixed skin name, e.g. if "santa_cammo" is refreshed
    // with prefix "santa" we need to refresh both "santa_cammo" and "cammo".
    let without_prefix = if !prefix.is_empty()
        && skin_name.len() > prefix.len() + 1
        && skin_name.as_bytes().starts_with(prefix.as_bytes())
        && skin_name.as_bytes()[prefix.len()] == b'_'
    {
        skin_name[prefix.len() + 1..].to_owned()
    } else {
        String::new()
    };
    let name_matches =
        |check: &str| check == skin_name || (!without_prefix.is_empty() && check == without_prefix);

    let infos = ctx.gs.managed_tee_render_infos.clone();
    for info in infos {
        let matches = {
            let d = &info.borrow().skin_descriptor;
            d.flags & SkinDescriptor::FLAG_SIX != 0 && name_matches(&d.skin_name)
        };
        if matches {
            crate::skins_glue::refresh_skin(ctx, &info);
        }
    }
}

impl Component for Skins {
    crate::component_any!();

    fn on_console_init(&mut self, ctx: &mut Ctx<'_>) {
        use renet_console::CFGFLAG_CLIENT;

        let favorites = self.favorites.clone();
        ctx.client
            .config_manager
            .borrow_mut()
            .register_callback(std::rc::Rc::new(move |_c, w| {
                // `OnConfigSave`
                for favorite in favorites.borrow().iter() {
                    w.write_line(&format!("add_favorite_skin \"{favorite}\""));
                }
            }));

        let (favorites, refresh) = (self.favorites.clone(), self.list_refresh.clone());
        ctx.client.console.register(
            "add_favorite_skin",
            "s[skin_name]",
            CFGFLAG_CLIENT,
            std::rc::Rc::new(move |_c, r| {
                let before = favorites.borrow().len();
                add_favorite(&favorites, &r.get_string(0));
                if favorites.borrow().len() != before {
                    refresh.set(true);
                }
            }),
            "Add a skin as a favorite",
        );
        let (favorites, refresh) = (self.favorites.clone(), self.list_refresh.clone());
        ctx.client.console.register(
            "remove_favorite_skin",
            "s[skin_name]",
            CFGFLAG_CLIENT,
            std::rc::Rc::new(move |_c, r| {
                if favorites.borrow_mut().remove(r.get_string(0)) {
                    refresh.set(true);
                }
            }),
            "Remove a skin from the favorites",
        );

        for name in ["player_skin", "dummy_skin"] {
            // `ConchainRefreshSkinList`
            let refresh = self.list_refresh.clone();
            ctx.client.console.chain(
                name,
                std::rc::Rc::new(move |c, r, next| {
                    next(c, r);
                    if r.num_arguments() > 0 {
                        refresh.set(true);
                    }
                }),
            );
        }
    }

    fn on_init(&mut self, ctx: &mut Ctx<'_>) {
        self.refresh_event_skins(ctx);
        // load skins
        self.refresh(ctx, &mut |ctx| {
            let (c, s) = (
                localize("Loading DDNet Client"),
                localize("Loading skin files"),
            );
            crate::with_slot!(ctx, menus, |m, cx| m.render_loading(cx, &c, &s, 0));
        });
        // Players::on_init creates default_tee_render_info before Skins::on_init loads "default"
        if let Some(info) = &ctx.gs.default_tee_render_info {
            let cfg = ctx.config().clone();
            let skin = self.find(&cfg, "default");
            info.borrow_mut().tee_render_info.apply(&skin);
        }
    }

    fn on_shutdown(&mut self, _ctx: &mut Ctx<'_>) {
        for c in self.skins.values_mut() {
            if let Some(job) = c.load_job.take() {
                job.abort();
            }
        }
        self.skins.clear();
    }

    fn on_update(&mut self, ctx: &mut Ctx<'_>) {
        self.take_list_refresh();

        // Only update skins periodically to reduce FPS impact
        let start_time = time_get_nanoseconds();
        let max_time = (renet_console::color::round_to_int(ctx.client.render_frame_time() * 50000.0)
            as i64)
            .clamp(25, 500) * MS;
        if let Some(t) = self.container_update_time
            && start_time - t < max_time
        {
            return;
        }
        self.container_update_time = Some(start_time);

        let cfg = ctx.config().clone();
        // Update loaded state of managed skins which are not retrieved with the FindOrNullptr function
        let names: Vec<String> = ctx
            .gs
            .managed_tee_render_infos
            .iter()
            .filter(|i| i.borrow().skin_descriptor.flags & SkinDescriptor::FLAG_SIX != 0)
            .map(|i| i.borrow().skin_descriptor.skin_name.clone())
            .collect();
        for name in names {
            // This will update the loaded state of the container
            assert!(
                self.find_container_or_none(&cfg, &name).is_some(),
                "No skin container found for managed tee render info: {name}"
            );
        }
        // Keep player and dummy skin loaded
        self.find_container_or_none(&cfg, &cfg.player_skin);
        self.find_container_or_none(&cfg, &cfg.dummy_skin);

        let mut stats = self.loading_stats();
        let updated = {
            let gfx_rc = ctx.media.graphics.clone();
            let mut gfx = gfx_rc.borrow_mut();
            self.update_unload_skins(&mut gfx, &cfg, &mut stats);
            drop(gfx);
            self.update_start_loading(ctx, &mut stats);
            let mut gfx = gfx_rc.borrow_mut();
            self.update_finish_loading(&mut gfx, &mut stats, start_time, max_time)
        };
        if !updated.is_empty() {
            let prefix = self.skin_prefix(&cfg).to_owned();
            ctx.cmds.push_ctx(move |ctx| {
                for name in &updated {
                    on_skin_update(ctx, name, &prefix);
                }
            });
        }
    }
}

fn unload_textures(
    gfx: &mut renet_graphics::Graphics,
    t: &mut renet_render::render_tools::SkinTextures,
) {
    gfx.unload_texture(&mut t.body);
    gfx.unload_texture(&mut t.body_outline);
    gfx.unload_texture(&mut t.feet);
    gfx.unload_texture(&mut t.feet_outline);
    gfx.unload_texture(&mut t.hands);
    gfx.unload_texture(&mut t.hands_outline);
    for e in &mut t.eyes {
        gfx.unload_texture(e);
    }
}

/// `CSkins::CSkinLoadData`.
pub struct SkinLoadData {
    pub info: renet_image::ImageInfo,
    pub info_grayscale: renet_image::ImageInfo,
    pub blood_color: renet_graphics::ColorRgba,
    pub metrics: renet_render::render_tools::SkinMetrics,
}

/// `CheckMetrics`.
fn check_metrics(
    m: &mut renet_render::render_tools::SkinMetricVariable,
    img: &[u8],
    img_width: usize,
    img_x: usize,
    img_y: usize,
    check_width: i32,
    check_height: i32,
) {
    use renet_render::render_tools::SkinMetricVariable as V;
    let (mut max_y, mut min_y, mut max_x, mut min_x) = (-1, check_height + 1, -1, check_width + 1);
    for y in 0..check_height {
        for x in 0..check_width {
            let off = (y as usize + img_y) * img_width + (x as usize + img_x) * 4 + 3;
            if img[off] > 0 {
                max_y = max_y.max(y);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                min_x = min_x.min(x);
            }
        }
    }
    V::assign_size(&mut m.width, ((max_x - min_x) + 1).clamp(1, check_width));
    V::assign_size(&mut m.height, ((max_y - min_y) + 1).clamp(1, check_height));
    V::assign_offset(&mut m.offset_x, min_x.clamp(0, check_width - 1));
    V::assign_offset(&mut m.offset_y, min_y.clamp(0, check_height - 1));
    V::assign_size(&mut m.max_width, check_width);
    V::assign_size(&mut m.max_height, check_height);
}

/// `CSkins::LoadSkinData`.
pub fn load_skin_data(
    gfx: &mut renet_graphics::Graphics,
    name: &str,
    info: &mut renet_image::ImageInfo,
) -> Option<SkinLoadData> {
    let mut warnings = Vec::new();
    let data = load_skin_data_warn(&mut warnings, name, info);
    for w in warnings {
        gfx.add_warning(w);
    }
    data
}

/// `CSkins::LoadSkinData` without the graphics frontend (for the load
/// jobs): the warnings it would add go to `warnings`.
pub fn load_skin_data_warn(
    warnings: &mut Vec<Warning>,
    name: &str,
    info: &mut renet_image::ImageInfo,
) -> Option<SkinLoadData> {
    use renet_protocol::data::{
        DATA, SPRITE_TEE_BODY, SPRITE_TEE_BODY_OUTLINE, SPRITE_TEE_FOOT, SPRITE_TEE_FOOT_OUTLINE,
    };
    let body = DATA.sprites[SPRITE_TEE_BODY as usize];
    let (gx, gy) = (body.set.gridx, body.set.gridy);
    let (valid, warning) = renet_graphics::check_image_divisibility(name, info, gx, gy, true);
    warnings.extend(warning);
    if !valid {
        log::error!(target: "skins", "Skin failed image divisibility: {name}");
        return None;
    }
    let (valid, warning) = renet_graphics::is_image_format_rgba(name, info);
    warnings.extend(warning);
    if !valid {
        log::error!(target: "skins", "Skin format is not RGBA: {name}");
        return None;
    }
    let (w, h) = (info.width, info.height);
    let body_width = body.w as usize * (w / gx as usize);
    let body_height = body.h as usize * (h / gy as usize);
    if body_width > w || body_height > h {
        log::error!(target: "skins", "Skin size unsupported (w={w}, h={h}): {name}");
        return None;
    }
    let rect = |id: i32| {
        let s = DATA.sprites[id as usize];
        let gpw = w as i32 / s.set.gridx;
        let gph = h as i32 / s.set.gridy;
        (s.w * gpw, s.h * gph, s.x * gpw, s.y * gph)
    };
    let (fw, fh, fx, fy) = rect(SPRITE_TEE_FOOT);
    let (fow, foh, fox, foy) = rect(SPRITE_TEE_FOOT_OUTLINE);
    let (bow, boh, box_, boy) = rect(SPRITE_TEE_BODY_OUTLINE);
    let step = 4usize;
    let pitch = w * step;

    // dig out blood color
    let mut colors = [0i64; 3];
    for y in 0..body_height {
        for x in 0..body_width {
            let off = y * pitch + x * step;
            if info.data[off + 3] > 128 {
                for c in 0..3 {
                    colors[c] += info.data[off + c] as i64;
                }
            }
        }
    }
    // normalize(vec3(...)) in float
    let v = [colors[0] as f32, colors[1] as f32, colors[2] as f32];
    let len = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    let l = if len == 0.0 { 0.0 } else { 1.0 / len };
    let blood_color = renet_graphics::ColorRgba::new(v[0] * l, v[1] * l, v[2] * l, 1.0);

    let mut metrics = renet_render::render_tools::SkinMetrics::default();
    check_metrics(
        &mut metrics.body,
        &info.data,
        pitch,
        0,
        0,
        body_width as i32,
        body_height as i32,
    );
    check_metrics(
        &mut metrics.body,
        &info.data,
        pitch,
        box_ as usize,
        boy as usize,
        bow,
        boh,
    );
    check_metrics(
        &mut metrics.feet,
        &info.data,
        pitch,
        fx as usize,
        fy as usize,
        fw,
        fh,
    );
    check_metrics(
        &mut metrics.feet,
        &info.data,
        pitch,
        fox as usize,
        foy as usize,
        fow,
        foh,
    );

    let mut gray = info.clone();
    renet_image::manipulation::convert_to_grayscale(&mut gray);
    let mut freq = [0i32; 256];
    let mut org_weight: u8 = 1;
    let new_weight: u8 = 192;
    for y in 0..body_height {
        for x in 0..body_width {
            let off = y * pitch + x * step;
            if gray.data[off + 3] > 128 {
                freq[gray.data[off] as usize] += 1;
            }
        }
    }
    for i in 1..256usize {
        if freq[org_weight as usize] < freq[i] {
            org_weight = i as u8;
        }
    }
    for y in 0..body_height {
        for x in 0..body_width {
            let off = y * pitch + x * step;
            let mut v = gray.data[off];
            if v <= org_weight {
                v = ((v as f32 / org_weight as f32) * new_weight as f32) as u8;
            } else {
                v = (((v - org_weight) as f32 / (255 - org_weight) as f32)
                    * (255 - new_weight) as f32
                    + new_weight as f32) as u8;
            }
            gray.data[off] = v;
            gray.data[off + 1] = v;
            gray.data[off + 2] = v;
        }
    }
    Some(SkinLoadData {
        info: info.clone(),
        info_grayscale: gray,
        blood_color,
        metrics,
    })
}

/// `CSkins::LoadSkinFinish`: the part and eye textures of both versions.
pub fn load_skin_finish(gfx: &mut renet_graphics::Graphics, data: &SkinLoadData) -> Skin {
    use renet_protocol::data::*;
    let load = |gfx: &mut renet_graphics::Graphics, img: &renet_image::ImageInfo| {
        let mut t = renet_render::render_tools::SkinTextures::default();
        let sp = |id: i32| &DATA.sprites[id as usize];
        t.body = gfx.load_sprite_texture(img, None, sp(SPRITE_TEE_BODY));
        t.body_outline = gfx.load_sprite_texture(img, None, sp(SPRITE_TEE_BODY_OUTLINE));
        t.feet = gfx.load_sprite_texture(img, None, sp(SPRITE_TEE_FOOT));
        t.feet_outline = gfx.load_sprite_texture(img, None, sp(SPRITE_TEE_FOOT_OUTLINE));
        t.hands = gfx.load_sprite_texture(img, None, sp(SPRITE_TEE_HAND));
        t.hands_outline = gfx.load_sprite_texture(img, None, sp(SPRITE_TEE_HAND_OUTLINE));
        for (i, e) in t.eyes.iter_mut().enumerate() {
            *e = gfx.load_sprite_texture(img, None, sp(SPRITE_TEE_EYE_NORMAL + i as i32));
        }
        t
    };
    Skin {
        original_skin: load(gfx, &data.info),
        colorable_skin: load(gfx, &data.info_grayscale),
        blood_color: data.blood_color,
        metrics: data.metrics,
    }
}
