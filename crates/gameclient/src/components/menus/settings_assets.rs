//! `CMenus::RenderSettingsAssets` and the asset scans and console chains
//! (`menus_settings_assets.cpp`).
//!
//! The function statics (tab, filter inputs, search lists, init flags) live
//! in [`AssetsState`] together with the `m_v*List` members of `CMenus`.
//! The "Loading assets" screen the scans show after 500 ms is not drawn:
//! it renders a whole frame from inside the UI pass, which the borrowed
//! graphics of the UI context do not allow here.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use renet_console::Config;
use renet_console::console::Console;
use renet_console::flags::CFGFLAG_CLIENT;
use renet_console::keys::{KEY_F5, KEY_R};
use renet_engine::jobs::{Job, JobCore, JobState};
use renet_engine::storage::{IOFLAG_READ, Storage, TYPE_ALL, TYPE_SAVE};
use renet_engine::strutil::utf8_find_nocase;
use renet_graphics::{ColorRgba, Corners, Graphics, QuadItem, TextureHandle, Vec2};
use renet_image::ImageInfo;
use renet_protocol::data::{DATA, IMAGE_ARROW, IMAGE_CURSOR};
use renet_text::{
    FontPreset, TEXT_RENDER_FLAG_NO_OVERSIZE, TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT,
    TEXT_RENDER_FLAG_NO_X_BEARING, TEXT_RENDER_FLAG_NO_Y_BEARING,
    TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH, TEXTALIGN_MC, TEXTALIGN_ML, TEXTALIGN_MR,
};
use renet_ui::{
    BUTTONFLAG_LEFT, LabelProperties, LineInput, ListBox, PopupMenu, PopupMenuProperties,
    PopupResult, ProgressSpinnerProperties, UiCtx, UiId, UiRect, font_icon,
};

use super::{Menus, POPUP_NONE, PopupCallback};
use crate::component::Ctx;
use crate::localization::localize;

const ASSETS_TAB_ENTITIES: usize = 0;
const ASSETS_TAB_GAME: usize = 1;
const ASSETS_TAB_EMOTICONS: usize = 2;
const ASSETS_TAB_PARTICLES: usize = 3;
const ASSETS_TAB_HUD: usize = 4;
const ASSETS_TAB_EXTRAS: usize = 5;
const ASSETS_TAB_AUDIO: usize = 6;
const ASSETS_TAB_CURSORS: usize = 7;
const ASSETS_TAB_ARROWS: usize = 8;
const NUMBER_OF_ASSETS_TABS: usize = 9;

/// `gs_apModEntitiesNames` (`MAP_IMAGE_MOD_TYPE_COUNT` entries).
const MOD_ENTITIES_NAMES: [&str; 7] = [
    "ddnet",
    "ddrace",
    "race",
    "blockworlds",
    "fng",
    "vanilla",
    "f-ddrace",
];

/// The directory and file name of each asset tab (`pAssetPath`,
/// `pAssetName`).
const ASSET_NAMES: [&str; NUMBER_OF_ASSETS_TABS] = [
    "entities",
    "game",
    "emoticons",
    "particles",
    "hud",
    "extras",
    "audio",
    "cursors",
    "arrows",
];

const CUSTOM_ASSET_NAMES: [&str; 3] = ["cl_asset_audio", "cl_asset_cursors", "cl_asset_arrows"];
const CUSTOM_ASSET_DESCS: [&str; 3] = [
    "The asset pack for audio",
    "The asset for cursor",
    "The asset for direction arrows",
];

pub(crate) fn normalize_custom_asset_name(raw: &str) -> String {
    let trimmed = renet_console::cstr::copy_trunc_str(raw, 50);
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("default") {
        String::from("default")
    } else {
        trimmed
    }
}

fn custom_asset_index(tab: usize) -> Option<usize> {
    tab.checked_sub(ASSETS_TAB_AUDIO)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AssetLoadState {
    Pending,
    Loading,
    Ready,
}

/// `SCustomItem` (and `SCustomEntities` with its preview texture).
struct CustomItem {
    render_texture: TextureHandle,
    /// `m_aName[50]`.
    name: String,
    load_state: AssetLoadState,
    /// The list box item id (the item's address in the original).
    id: UiId,
}

impl CustomItem {
    fn new(name: &str, load_state: AssetLoadState) -> Self {
        CustomItem {
            render_texture: TextureHandle::default(),
            name: renet_console::cstr::copy_trunc_str(name, 50),
            load_state,
            id: UiId::new_unique(),
        }
    }

    fn display_name(&self, tab: usize) -> &str {
        if tab >= ASSETS_TAB_AUDIO && self.name == "default" {
            "Default"
        } else {
            &self.name
        }
    }
}

struct AssetLoadResult {
    tex_name: String,
    image: Option<ImageInfo>,
    pnglite_incompatible: i32,
}

struct AssetLoadJob {
    core: JobCore,
    tab: usize,
    item_name: String,
    storage: Arc<Storage>,
    result: Mutex<Option<AssetLoadResult>>,
    aborted: AtomicBool,
}

impl AssetLoadJob {
    fn new(tab: usize, item_name: &str, storage: Arc<Storage>) -> Arc<Self> {
        let job = Arc::new(AssetLoadJob {
            core: JobCore::new(),
            tab,
            item_name: item_name.to_owned(),
            storage,
            result: Mutex::new(None),
            aborted: AtomicBool::new(false),
        });
        job.core.set_abortable(true);
        job
    }

    fn state_aborted(&self) -> bool {
        self.core.state() == JobState::Aborted || self.aborted.load(Ordering::SeqCst)
    }

    fn try_load_path(&self, path: &str) -> Option<AssetLoadResult> {
        let (file, _) = self.storage.open_file(path, IOFLAG_READ, TYPE_ALL)?;
        let loaded = renet_image::png::load_png_file(Some(file), path).ok()?;
        Some(AssetLoadResult {
            tex_name: path.to_owned(),
            image: Some(loaded.image),
            pnglite_incompatible: loaded.pnglite_incompatible,
        })
    }
}

impl Job for AssetLoadJob {
    fn core(&self) -> &JobCore {
        &self.core
    }

    fn abort(&self) -> bool {
        self.aborted.store(true, Ordering::SeqCst);
        self.core.abort()
    }

    fn run(&self) {
        if self.state_aborted() {
            return;
        }
        let mut loaded = None;
        if self.tab == ASSETS_TAB_ENTITIES {
            for mod_name in MOD_ENTITIES_NAMES {
                if self.state_aborted() {
                    return;
                }
                if self.item_name == "default" {
                    let path = format!("editor/entities_clear/{mod_name}.png");
                    if let Some(res) = self.try_load_path(&path) {
                        loaded = Some(res);
                        break;
                    }
                } else {
                    let dir_path = format!("assets/entities/{}/{mod_name}.png", self.item_name);
                    if let Some(res) = self.try_load_path(&dir_path) {
                        loaded = Some(res);
                        break;
                    }
                    let file_path = format!("assets/entities/{}.png", self.item_name);
                    if let Some(res) = self.try_load_path(&file_path) {
                        loaded = Some(res);
                        break;
                    }
                }
            }
        } else if self.tab != ASSETS_TAB_AUDIO {
            let asset_name = ASSET_NAMES[self.tab];
            let default_filename = default_asset_filename(self.tab);
            if self.item_name == "default" {
                loaded = self.try_load_path(default_filename);
            } else {
                let file_path = format!("assets/{asset_name}/{}.png", self.item_name);
                loaded = self.try_load_path(&file_path);
                if loaded.is_none() && !self.state_aborted() {
                    let dir_path =
                        format!("assets/{asset_name}/{}/{default_filename}", self.item_name);
                    loaded = self.try_load_path(&dir_path);
                }
            }
        }
        *self.result.lock().unwrap() = loaded;
    }
}

struct ActiveAssetJob {
    tab: usize,
    item_idx: usize,
    job: Arc<AssetLoadJob>,
}

impl Drop for ActiveAssetJob {
    fn drop(&mut self) {
        self.job.abort();
    }
}

const HOLD_MENU_DELAY_NS: i64 = 450_000_000;
const HOLD_MAX_MOVE_UI: f32 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum AssetAction {
    Export,
    Delete,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum AssetTarget {
    File(String),
    Dir(String),
}

#[derive(Clone, Debug, Default)]
struct ImportProgressState {
    importing: bool,
    permille: i32,
    label: String,
}

struct HoldState {
    item_id: UiId,
    start_time_ns: i64,
    start_pos: Vec2,
    triggered: bool,
}

struct AssetContextPopup {
    tab: usize,
    name: String,
    display_name: String,
    can_export: bool,
    can_delete: bool,
    action: Option<(AssetAction, usize, String)>,
    export_btn_id: UiId,
    delete_btn_id: UiId,
    gui_color: ColorRgba,
}

impl PopupMenu for AssetContextPopup {
    fn render(&mut self, ui: &mut UiCtx<'_>, view: UiRect, active: bool) -> PopupResult {
        let (header, rest) = view.h_split_top(20.0);
        header.draw(ui.gfx, ColorRgba::new(1.0, 1.0, 1.0, 0.08), Corners::ALL, 4.0);
        let header_label = header.v_margin(6.0);
        ui.do_label(
            &header_label,
            &self.display_name,
            13.0,
            TEXTALIGN_MC,
            &LabelProperties::default(),
        );

        let rest = rest.h_split_top(4.0).1;
        let (sep, mut body) = rest.h_split_top(1.0);
        sep.draw(
            ui.gfx,
            ColorRgba::new(self.gui_color.r, self.gui_color.g, self.gui_color.b, 0.35),
            Corners::NONE,
            0.0,
        );
        body = body.h_split_top(5.0).1;

        let mut render_action_btn =
            |id: UiId, icon: &str, label: &str, base_color: ColorRgba| -> bool {
                let (btn_rect, rest_body) = body.h_split_top(24.0);
                body = rest_body.h_split_top(4.0).1;

                let mul = ui.ui.button_color_mul(id);
                let bg = ColorRgba::new(base_color.r, base_color.g, base_color.b, base_color.a * mul);
                btn_rect.draw(ui.gfx, bg, Corners::ALL, 5.0);

                let inner = btn_rect.v_margin(8.0);
                let (icon_rect, text_rect) = inner.v_split_left(16.0);
                let text_rect = text_rect.v_split_left(6.0).1;

                ui.text.set_font_preset(FontPreset::IconFont);
                ui.text.set_render_flags(
                    TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
                        | TEXT_RENDER_FLAG_NO_X_BEARING
                        | TEXT_RENDER_FLAG_NO_Y_BEARING
                        | TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT
                        | TEXT_RENDER_FLAG_NO_OVERSIZE,
                );
                ui.do_label(
                    &icon_rect,
                    icon,
                    12.0,
                    TEXTALIGN_MC,
                    &LabelProperties::default(),
                );
                ui.text.set_render_flags(0);
                ui.text.set_font_preset(FontPreset::DefaultFont);

                ui.do_label(
                    &text_rect,
                    label,
                    13.0,
                    TEXTALIGN_ML,
                    &LabelProperties::default(),
                );
                active && ui.do_button_logic(id, 0, &btn_rect, BUTTONFLAG_LEFT) != 0
            };

        if self.can_export
            && render_action_btn(
                self.export_btn_id,
                font_icon::ARROW_UP_RIGHT_FROM_SQUARE,
                &localize("Export"),
                ColorRgba::new(1.0, 1.0, 1.0, 0.25),
            )
        {
            self.action = Some((AssetAction::Export, self.tab, self.name.clone()));
            return PopupResult::CloseCurrent;
        }

        if self.can_delete
            && render_action_btn(
                self.delete_btn_id,
                font_icon::TRASH,
                &localize("Delete"),
                ColorRgba::new(0.85, 0.25, 0.25, 0.45),
            )
        {
            self.action = Some((AssetAction::Delete, self.tab, self.name.clone()));
            return PopupResult::CloseCurrent;
        }

        PopupResult::KeepOpen
    }
}

/// The asset lists of `CMenus` and the statics of `RenderSettingsAssets`.
pub struct AssetsState {
    /// `m_vEntitiesList`, `m_vGameList`, ... by tab.
    lists: [Vec<CustomItem>; NUMBER_OF_ASSETS_TABS],
    /// `gs_vpSearch*List`: indices into `lists`.
    search_lists: [Vec<usize>; NUMBER_OF_ASSETS_TABS],
    init_custom_list: [bool; NUMBER_OF_ASSETS_TABS],
    custom_list_size: [usize; NUMBER_OF_ASSETS_TABS],
    filter_inputs: [LineInput; NUMBER_OF_ASSETS_TABS],
    cur_custom_tab: usize,
    page_tabs: [UiId; NUMBER_OF_ASSETS_TABS],
    list_box: ListBox,
    assets_dir_id: UiId,
    assets_reload_btn_id: UiId,
    context_popup_id: UiId,
    context_popup: Rc<RefCell<Option<Rc<RefCell<AssetContextPopup>>>>>,
    hold_state: Option<HoldState>,
    suppress_next_select: bool,
    pending_delete: Option<(usize, String)>,
    import_progress: ImportProgressState,
    active_job: Option<ActiveAssetJob>,
    custom_assets: Rc<RefCell<[String; 3]>>,
}

impl Default for AssetsState {
    fn default() -> Self {
        let mut init_custom_list = [false; NUMBER_OF_ASSETS_TABS];
        init_custom_list[0] = true;
        AssetsState {
            lists: Default::default(),
            search_lists: Default::default(),
            init_custom_list,
            custom_list_size: [0; NUMBER_OF_ASSETS_TABS],
            filter_inputs: std::array::from_fn(|_| LineInput::with_size(64)),
            cur_custom_tab: ASSETS_TAB_ENTITIES,
            page_tabs: std::array::from_fn(|_| UiId::new_unique()),
            list_box: ListBox::default(),
            assets_dir_id: UiId::new_unique(),
            assets_reload_btn_id: UiId::new_unique(),
            context_popup_id: UiId::new_unique(),
            context_popup: Rc::new(RefCell::new(None)),
            hold_state: None,
            suppress_next_select: false,
            pending_delete: None,
            import_progress: ImportProgressState::default(),
            active_job: None,
            custom_assets: Rc::new(RefCell::new([
                String::from("default"),
                String::from("default"),
                String::from("default"),
            ])),
        }
    }
}

impl AssetsState {
    pub(super) fn custom_assets(&self) -> Rc<RefCell<[String; 3]>> {
        self.custom_assets.clone()
    }

    fn abort_active_job(&mut self) {
        if let Some(task) = self.active_job.take() {
            if let Some(item) = self.lists[task.tab].get_mut(task.item_idx)
                && item.load_state == AssetLoadState::Loading
            {
                item.load_state = AssetLoadState::Pending;
            }
        }
    }

    pub(super) fn clear_preview_lists(&mut self, gfx: &mut Graphics) {
        self.abort_active_job();
        for tab in 0..NUMBER_OF_ASSETS_TABS {
            for item in &mut self.lists[tab] {
                gfx.unload_texture(&mut item.render_texture);
            }
            self.lists[tab].clear();
            self.search_lists[tab].clear();
            self.custom_list_size[tab] = 0;
            self.init_custom_list[tab] = true;
        }
    }
}

fn default_asset_filename(tab: usize) -> &'static str {
    match tab {
        ASSETS_TAB_GAME => DATA.images[renet_protocol::data::IMAGE_GAME as usize].filename,
        ASSETS_TAB_EMOTICONS => {
            DATA.images[renet_protocol::data::IMAGE_EMOTICONS as usize].filename
        }
        ASSETS_TAB_PARTICLES => {
            DATA.images[renet_protocol::data::IMAGE_PARTICLES as usize].filename
        }
        ASSETS_TAB_HUD => DATA.images[renet_protocol::data::IMAGE_HUD as usize].filename,
        ASSETS_TAB_EXTRAS => DATA.images[renet_protocol::data::IMAGE_EXTRAS as usize].filename,
        ASSETS_TAB_CURSORS => DATA.images[IMAGE_CURSOR as usize].filename,
        ASSETS_TAB_ARROWS => DATA.images[IMAGE_ARROW as usize].filename,
        _ => "",
    }
}

/// `CGameClient::Load*Skin(pPath)` for an asset tab other than entities.
pub(crate) fn load_asset_skin(
    ctx_gs: &mut crate::state::GameState,
    gfx: &mut Graphics,
    tab: usize,
    path: &str,
) {
    match tab {
        ASSETS_TAB_GAME => crate::assets::load_game_skin(gfx, &mut ctx_gs.game_skin, path, false),
        ASSETS_TAB_EMOTICONS => {
            crate::assets::load_emoticons_skin(gfx, &mut ctx_gs.emoticons_skin, path, false)
        }
        ASSETS_TAB_PARTICLES => {
            crate::assets::load_particles_skin(gfx, &mut ctx_gs.particles_skin, path, false)
        }
        ASSETS_TAB_HUD => crate::assets::load_hud_skin(gfx, &mut ctx_gs.hud_skin, path, false),
        ASSETS_TAB_EXTRAS => {
            crate::assets::load_extras_skin(gfx, &mut ctx_gs.extras_skin, path, false)
        }
        _ => unreachable!("Invalid asset tab: {tab}"),
    }
}

/// The config value of each upstream asset tab.
fn asset_config(config: &Config, tab: usize) -> &str {
    match tab {
        ASSETS_TAB_ENTITIES => &config.cl_assets_entities,
        ASSETS_TAB_GAME => &config.cl_asset_game,
        ASSETS_TAB_EMOTICONS => &config.cl_asset_emoticons,
        ASSETS_TAB_PARTICLES => &config.cl_asset_particles,
        ASSETS_TAB_HUD => &config.cl_asset_hud,
        ASSETS_TAB_EXTRAS => &config.cl_asset_extras,
        _ => unreachable!("Invalid asset tab: {tab}"),
    }
}

fn asset_config_mut(config: &mut Config, tab: usize) -> &mut String {
    match tab {
        ASSETS_TAB_ENTITIES => &mut config.cl_assets_entities,
        ASSETS_TAB_GAME => &mut config.cl_asset_game,
        ASSETS_TAB_EMOTICONS => &mut config.cl_asset_emoticons,
        ASSETS_TAB_PARTICLES => &mut config.cl_asset_particles,
        ASSETS_TAB_HUD => &mut config.cl_asset_hud,
        ASSETS_TAB_EXTRAS => &mut config.cl_asset_extras,
        _ => unreachable!("Invalid asset tab: {tab}"),
    }
}

fn set_gs_custom_asset(gs: &mut crate::state::GameState, tab: usize, name: &str) {
    match tab {
        ASSETS_TAB_AUDIO => gs.asset_audio = name.to_owned(),
        ASSETS_TAB_CURSORS => gs.asset_cursors = name.to_owned(),
        ASSETS_TAB_ARROWS => gs.asset_arrows = name.to_owned(),
        _ => {}
    }
}

fn current_asset_name(ctx: &Ctx<'_>, tab: usize) -> String {
    match tab {
        ASSETS_TAB_AUDIO => ctx.gs.asset_audio.clone(),
        ASSETS_TAB_CURSORS => ctx.gs.asset_cursors.clone(),
        ASSETS_TAB_ARROWS => ctx.gs.asset_arrows.clone(),
        _ => asset_config(ctx.config(), tab).to_owned(),
    }
}

/// Applies a new asset of `tab` immediately in-game.
fn apply_asset(ctx: &mut Ctx<'_>, gfx: &mut Graphics, tab: usize, name: &str) {
    match tab {
        ASSETS_TAB_ENTITIES => ctx.comps.map_images().change_entities_path(gfx, name),
        ASSETS_TAB_AUDIO => {
            ctx.gs.asset_audio = name.to_owned();
            crate::with_slot!(ctx, sounds, |s, cx| s.reload(cx));
        }
        ASSETS_TAB_CURSORS => {
            ctx.gs.asset_cursors = name.to_owned();
            if let Some(handle) = ctx.gs.image_textures.get_mut(IMAGE_CURSOR as usize) {
                crate::assets::load_cursor_texture(gfx, handle, name);
            }
        }
        ASSETS_TAB_ARROWS => {
            ctx.gs.asset_arrows = name.to_owned();
            if let Some(handle) = ctx.gs.image_textures.get_mut(IMAGE_ARROW as usize) {
                crate::assets::load_arrow_texture(gfx, handle, name);
            }
            if let Some(np) = ctx
                .comps
                .name_plates()
                .as_any_mut()
                .downcast_mut::<crate::components::nameplates::NamePlates>()
            {
                np.refresh_arrow_texture(ctx.gs);
            }
        }
        _ => load_asset_skin(ctx.gs, gfx, tab, name),
    }
}

/// `ConchainAssetsEntities`, `ConchainAssetGame`, ...: registered by the
/// menus' `OnInit`.
pub(super) fn register_asset_chains(ctx: &mut Ctx<'_>) {
    let names = [
        "cl_assets_entities",
        "cl_asset_game",
        "cl_asset_emoticons",
        "cl_asset_particles",
        "cl_asset_hud",
        "cl_asset_extras",
    ];
    for (tab, name) in names.into_iter().enumerate() {
        ctx.chain_before(name, move |c: &mut Console, r| {
            if r.num_arguments() == 1 {
                let arg = r.get_string(0).to_owned();
                if arg != asset_config(&c.config, tab) {
                    return Some(Box::new(move |ctx: &mut Ctx<'_>| {
                        let gfx = ctx.media.graphics.clone();
                        let mut gfx = gfx.borrow_mut();
                        apply_asset(ctx, &mut gfx, tab, &arg);
                    }) as Box<dyn FnOnce(&mut Ctx<'_>)>);
                }
            }
            None
        });
    }
}

/// Registers ReNet's `cl_asset_audio`, `cl_asset_cursors`, `cl_asset_arrows`,
/// `reload_assets` commands and save callback during `OnConsoleInit` (before
/// `settings_ddnet.cfg` is executed).
pub(super) fn register_custom_asset_commands(
    ctx: &mut Ctx<'_>,
    custom_assets: Rc<RefCell<[String; 3]>>,
) {
    for (idx, cmd_name) in CUSTOM_ASSET_NAMES.into_iter().enumerate() {
        let tab = ASSETS_TAB_AUDIO + idx;
        let state = custom_assets.clone();
        ctx.register(
            cmd_name,
            "?r[asset]",
            CFGFLAG_CLIENT,
            CUSTOM_ASSET_DESCS[idx],
            move |c, r| {
                if r.num_arguments() == 0 {
                    let val = state.borrow()[idx].clone();
                    c.log_info("config", &format!("Value: {val}"));
                    return None;
                }
                let arg = normalize_custom_asset_name(r.get_string(0));
                state.borrow_mut()[idx] = arg.clone();
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    set_gs_custom_asset(ctx.gs, tab, &arg);
                    if ctx.gs.assets_initialized {
                        let gfx = ctx.media.graphics.clone();
                        let mut gfx = gfx.borrow_mut();
                        apply_asset(ctx, &mut gfx, tab, &arg);
                        drop(gfx);
                        if tab == ASSETS_TAB_AUDIO {
                            crate::with_slot!(ctx, menus, |m, cx| m.update_music_state(cx));
                        }
                    }
                }))
            },
        );
    }

    ctx.register(
        "reload_assets",
        "",
        CFGFLAG_CLIENT,
        "Reload all active custom assets",
        |_, _| {
            Some(Box::new(|ctx: &mut Ctx<'_>| {
                if !ctx.gs.assets_initialized {
                    return;
                }
                let gfx_rc = ctx.media.graphics.clone();
                let mut gfx = gfx_rc.borrow_mut();
                for tab in 0..NUMBER_OF_ASSETS_TABS {
                    let current = current_asset_name(ctx, tab);
                    apply_asset(ctx, &mut gfx, tab, &current);
                }
                drop(gfx);
                crate::with_slot!(ctx, menus, |m, cx| {
                    let gfx_rc = cx.media.graphics.clone();
                    let mut gfx = gfx_rc.borrow_mut();
                    m.clear_asset_preview_lists(&mut gfx);
                    m.update_music_state(cx);
                });
            }))
        },
    );

    let save_state = custom_assets;
    ctx.client
        .config_manager
        .borrow_mut()
        .register_callback(Rc::new(move |_c, w| {
            let vals = save_state.borrow();
            for (idx, cmd_name) in CUSTOM_ASSET_NAMES.into_iter().enumerate() {
                if vals[idx] != "default" {
                    let escaped = renet_console::cstr::escape(vals[idx].as_bytes(), 512);
                    let escaped = String::from_utf8_lossy(&escaped);
                    w.write_line(&format!("{cmd_name} \"{escaped}\""));
                }
            }
        }));
}

/// `CScanItem` name handling shared by `EntitiesScan`, `AssetScan`, and
/// ReNet's `audio`/`cursors`/`arrows` scans.
pub(crate) fn scan_name_for_tab(name: &str, is_dir: bool, tab: usize) -> Option<String> {
    if is_dir {
        if name.starts_with('.') {
            return None;
        }
        // default is reserved
        if name == "default" || (tab >= ASSETS_TAB_AUDIO && name.eq_ignore_ascii_case("default")) {
            return None;
        }
        Some(name.to_owned())
    } else if tab == ASSETS_TAB_AUDIO {
        None
    } else if let Some(stem) = name.strip_suffix(".png") {
        // default is reserved
        if stem == "default" || (tab >= ASSETS_TAB_AUDIO && stem.eq_ignore_ascii_case("default")) {
            return None;
        }
        Some(stem.to_owned())
    } else {
        None
    }
}

impl AssetsState {
    /// `ClearCustomItems`.
    fn clear_custom_items(&mut self, ctx: &mut Ctx<'_>, gfx: &mut Graphics, cur_tab: usize) {
        if self
            .active_job
            .as_ref()
            .is_some_and(|task| task.tab == cur_tab)
        {
            self.abort_active_job();
        }
        for item in &mut self.lists[cur_tab] {
            gfx.unload_texture(&mut item.render_texture);
        }
        self.lists[cur_tab].clear();
        self.search_lists[cur_tab].clear();
        self.custom_list_size[cur_tab] = 0;

        // reload current entities / skin / audio / cursor / arrow
        let current = current_asset_name(ctx, cur_tab);
        apply_asset(ctx, gfx, cur_tab, &current);
        self.init_custom_list[cur_tab] = true;
    }

    /// Scans the asset directory for the active tab without decoding textures.
    fn init_asset_list(&mut self, storage: &Storage) {
        let tab = self.cur_custom_tab;
        let asset_name = ASSET_NAMES[tab];
        let initial_state = if tab == ASSETS_TAB_AUDIO {
            AssetLoadState::Ready
        } else {
            AssetLoadState::Pending
        };
        if self.lists[tab].is_empty() {
            self.lists[tab].push(CustomItem::new("default", initial_state));

            let mut names = Vec::new();
            storage.list_directory(
                TYPE_ALL,
                &format!("assets/{asset_name}"),
                &mut |name, is_dir, _| {
                    if let Some(n) = scan_name_for_tab(name, is_dir, tab) {
                        names.push(n);
                    }
                    false
                },
            );
            for name in names {
                self.lists[tab].push(CustomItem::new(&name, initial_state));
            }
            if tab >= ASSETS_TAB_AUDIO {
                self.lists[tab].sort_by(|a, b| {
                    (a.name != "default")
                        .cmp(&(b.name != "default"))
                        .then_with(|| a.name.as_bytes().cmp(b.name.as_bytes()))
                });
            } else {
                self.lists[tab].sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
            }
        }
        if self.lists[tab].len() != self.custom_list_size[tab] {
            self.init_custom_list[tab] = true;
        }
    }

    /// Polls the active background decode job and starts the next pending item.
    fn step_asset_loading(
        &mut self,
        storage: &Arc<Storage>,
        jobs: &Arc<renet_engine::jobs::JobPool>,
        gfx: &mut Graphics,
    ) {
        let cur = self.cur_custom_tab;
        if self.active_job.as_ref().is_some_and(|task| task.tab != cur) {
            self.abort_active_job();
        }
        if let Some(task) = self.active_job.take() {
            if !task.job.core().done() {
                self.active_job = Some(task);
                return;
            }
            if let Some(item) = self.lists[cur].get_mut(task.item_idx) {
                let mut res = task.job.result.lock().unwrap().take();
                if task.job.core().state() == JobState::Done
                    && let Some(mut loaded) = res.take()
                    && let Some(image) = loaded.image.take()
                {
                    if gfx.warns_pnglite_incompatible_images() && loaded.pnglite_incompatible != 0 {
                        gfx.add_warning(Graphics::pnglite_warning(
                            loaded.pnglite_incompatible,
                            &loaded.tex_name,
                        ));
                    }
                    item.render_texture =
                        gfx.load_texture_raw_move(image, 0, Some(&loaded.tex_name));
                } else {
                    item.render_texture = gfx.null_texture();
                }
                item.load_state = AssetLoadState::Ready;
            }
        }
        if cur == ASSETS_TAB_AUDIO {
            return;
        }
        let next_idx = self.search_lists[cur]
            .iter()
            .copied()
            .find(|&idx| {
                self.lists[cur]
                    .get(idx)
                    .is_some_and(|item| item.load_state == AssetLoadState::Pending)
            })
            .or_else(|| {
                self.lists[cur]
                    .iter()
                    .position(|item| item.load_state == AssetLoadState::Pending)
            });
        if let Some(idx) = next_idx {
            let item = &mut self.lists[cur][idx];
            item.load_state = AssetLoadState::Loading;
            let job = AssetLoadJob::new(cur, &item.name, storage.clone());
            jobs.add(job.clone());
            self.active_job = Some(ActiveAssetJob {
                tab: cur,
                item_idx: idx,
                job,
            });
        }
    }

    fn loading_progress(&self, tab: usize) -> (usize, usize) {
        let total = self.lists[tab].len();
        if tab == ASSETS_TAB_AUDIO {
            return (total, total);
        }
        let done = self.lists[tab]
            .iter()
            .filter(|item| item.load_state == AssetLoadState::Ready)
            .count();
        (done, total)
    }

    /// `InitSearchList`: returns the size of the full list.
    fn init_search_list(&mut self, tab: usize) -> usize {
        self.search_lists[tab].clear();
        let filter = self.filter_inputs[tab].string().to_owned();
        for (i, asset) in self.lists[tab].iter().enumerate() {
            // filter quick search
            if !filter.is_empty()
                && utf8_find_nocase(asset.display_name(tab).as_bytes(), filter.as_bytes())
                    .is_none()
            {
                continue;
            }

            self.search_lists[tab].push(i);
        }
        self.lists[tab].len()
    }
}

impl Menus {
    /// `RenderSettingsAssets`.
    pub(super) fn render_settings_assets(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
    ) {
        let mut st = std::mem::take(&mut self.settings.assets);
        self.render_settings_assets_impl(ui, ctx, main_view, &mut st);
        self.settings.assets = st;
    }

    fn render_settings_assets_impl(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
        main_view: UiRect,
        st: &mut AssetsState,
    ) {
        let (mut tab_bar, main_view) = main_view.h_split_top(20.0);
        let tab_names = [
            localize("Entities"),
            localize("Game"),
            localize("Emoticons"),
            localize("Particles"),
            localize("HUD"),
            localize("Extras"),
            localize("Audio"),
            localize("Cursors"),
            localize("Arrows"),
        ];
        let mut visible_tabs: Vec<usize> = (ASSETS_TAB_ENTITIES..NUMBER_OF_ASSETS_TABS).collect();
        if cfg!(target_os = "android") {
            visible_tabs.retain(|&tab| tab != ASSETS_TAB_CURSORS);
            if st.cur_custom_tab == ASSETS_TAB_CURSORS {
                st.cur_custom_tab = ASSETS_TAB_ENTITIES;
            }
        }
        let tab_width = tab_bar.w / visible_tabs.len() as f32;

        for (idx, &tab) in visible_tabs.iter().enumerate() {
            let (button, rest) = tab_bar.v_split_left(tab_width);
            tab_bar = rest;
            let corners = if idx == 0 {
                Corners::L
            } else if idx + 1 == visible_tabs.len() {
                Corners::R
            } else {
                Corners::NONE
            };
            if self.do_button_menu_tab(
                ui,
                st.page_tabs[tab],
                &tab_names[tab],
                st.cur_custom_tab == tab,
                &button,
                corners,
                None,
                None,
                None,
                None,
                4.0,
            ) != 0
            {
                st.cur_custom_tab = tab;
            }
        }

        st.init_asset_list(&ctx.client.storage);

        let cur = st.cur_custom_tab;
        #[cfg(target_os = "android")]
        {
            let status = renet_sdl::android::poll_import_status();
            st.import_progress = ImportProgressState {
                importing: status.importing,
                permille: status.permille,
                label: status.label,
            };
            if status.finished {
                st.clear_custom_items(ctx, ui.gfx, cur);
                if cur == ASSETS_TAB_AUDIO {
                    self.update_music_state(ctx);
                }
                if !status.error.is_empty() {
                    self.popup_message_ex(
                        ui.ui,
                        &localize("Error"),
                        &status.error,
                        &localize("Ok"),
                        POPUP_NONE,
                    );
                }
            }
        }

        let main_view = main_view.h_split_top(10.0).1;

        // skin selector
        let (mut custom_list, main_view) =
            main_view.h_split_top(main_view.h - 10.0 - super::BUTTON_HEIGHT);
        let mut progress_rect = None;
        if st.import_progress.importing {
            let (list_area, bar_area) = custom_list.h_split_bottom(44.0);
            custom_list = list_area.h_split_bottom(6.0).0;
            progress_rect = Some(bar_area);
        }
        if st.init_custom_list[cur] {
            let list_size = st.init_search_list(cur);
            st.init_custom_list[cur] = false;
            st.custom_list_size[cur] = list_size;
        }
        st.step_asset_loading(&ctx.client.storage, ctx.client.jobs(), ui.gfx);

        let mut old_selected = -1;
        let margin = 10.0;
        let texture_width = 150.0;
        let mut texture_height = 150.0;

        let search_list_size = st.search_lists[cur].len();
        if cur == ASSETS_TAB_GAME || cur >= ASSETS_TAB_AUDIO {
            texture_height = 75.0;
        }

        st.list_box.do_start(
            ui,
            texture_height + 15.0 + 10.0 + margin,
            search_list_size as i32,
            (custom_list.w / (margin + texture_width)) as i32,
            1,
            old_selected,
            Some(&custom_list),
            false,
            Corners::ALL,
            false,
        );
        let current_asset = current_asset_name(ctx, cur);
        let mut pending_popup: Option<(usize, String, String, f32, f32)> = None;
        let now_ns = super::time_get_nanoseconds();
        let mouse_pos = ui.ui.mouse_pos();
        let popup_open = ui.ui.is_popup_open();
        let mut holding_any_item = false;

        for i in 0..search_list_size {
            let item = &st.lists[cur][st.search_lists[cur][i]];

            if item.name == current_asset {
                old_selected = i as i32;
            }

            let list_item = st.list_box.do_next_item(
                ui,
                item.id,
                old_selected >= 0 && old_selected as usize == i,
                5.0,
            );
            let item_rect = list_item.rect.margin(margin / 2.0);
            if !list_item.visible {
                continue;
            }

            if !popup_open && ui.ui.mouse_inside(&list_item.rect) {
                if ui.ui.mouse_button_clicked(1) {
                    pending_popup = Some((
                        cur,
                        item.name.clone(),
                        item.display_name(cur).to_owned(),
                        mouse_pos.x,
                        mouse_pos.y,
                    ));
                    st.suppress_next_select = true;
                    ui.ui.set_active_item(None);
                } else if ui.ui.mouse_button(0) {
                    holding_any_item = true;
                    match st.hold_state.as_mut() {
                        Some(hold) if hold.item_id == item.id => {
                            let dist = (mouse_pos - hold.start_pos).length();
                            if dist > HOLD_MAX_MOVE_UI {
                                hold.start_time_ns = now_ns;
                                hold.start_pos = mouse_pos;
                            } else if !hold.triggered && now_ns - hold.start_time_ns >= HOLD_MENU_DELAY_NS
                            {
                                hold.triggered = true;
                                pending_popup = Some((
                                    cur,
                                    item.name.clone(),
                                    item.display_name(cur).to_owned(),
                                    mouse_pos.x,
                                    mouse_pos.y,
                                ));
                                st.suppress_next_select = true;
                                ui.ui.set_active_item(None);
                            } else if !hold.triggered {
                                let elapsed = now_ns - hold.start_time_ns;
                                if elapsed > 80_000_000 {
                                    let t = (elapsed as f32 / HOLD_MENU_DELAY_NS as f32).clamp(0.0, 1.0);
                                    let border = ColorRgba::new(
                                        self.colors.gui.r.max(0.3),
                                        self.colors.gui.g.max(0.55),
                                        self.colors.gui.b.max(0.85),
                                        0.35 * t,
                                    );
                                    list_item.rect.draw(ui.gfx, border, Corners::ALL, 5.0);
                                }
                            }
                        }
                        _ => {
                            st.hold_state = Some(HoldState {
                                item_id: item.id,
                                start_time_ns: now_ns,
                                start_pos: mouse_pos,
                                triggered: false,
                            });
                        }
                    }
                }
            }

            let (item_rect, texture_rect) = item_rect.h_split_top(15.0);
            let texture_rect = texture_rect.h_split_top(10.0).1;
            ui.do_label(
                &item_rect,
                item.display_name(cur),
                item_rect.h - 2.0,
                TEXTALIGN_MC,
                &LabelProperties::default(),
            );
            if cur == ASSETS_TAB_AUDIO {
                ui.text.set_font_preset(FontPreset::IconFont);
                ui.text.set_render_flags(
                    TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
                        | TEXT_RENDER_FLAG_NO_X_BEARING
                        | TEXT_RENDER_FLAG_NO_Y_BEARING
                        | TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT
                        | TEXT_RENDER_FLAG_NO_OVERSIZE,
                );
                ui.do_label(
                    &texture_rect,
                    font_icon::MUSIC,
                    36.0,
                    TEXTALIGN_MC,
                    &LabelProperties::default(),
                );
                ui.text.set_render_flags(0);
                ui.text.set_font_preset(FontPreset::DefaultFont);
            } else if item.load_state != AssetLoadState::Ready {
                ui.render_progress_spinner(
                    texture_rect.center(),
                    10.0,
                    &ProgressSpinnerProperties::default(),
                );
            } else if item.render_texture.is_valid() {
                let (draw_w, draw_h) = if cur == ASSETS_TAB_CURSORS || cur == ASSETS_TAB_ARROWS {
                    (texture_height, texture_height)
                } else {
                    (texture_width, texture_height)
                };
                ui.gfx.wrap_clamp();
                ui.gfx.texture_set(item.render_texture);
                ui.gfx.quads_begin();
                ui.gfx.set_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));
                ui.gfx.quads_draw_tl(&[QuadItem::new(
                    texture_rect.x + (texture_rect.w - draw_w) / 2.0,
                    texture_rect.y + (texture_rect.h - draw_h) / 2.0,
                    draw_w,
                    draw_h,
                )]);
                ui.gfx.quads_end();
                ui.gfx.wrap_normal();
            }
        }

        if !ui.ui.mouse_button(0) || !holding_any_item {
            st.hold_state = None;
        }

        let new_selected = st.list_box.do_end(ui);
        if st.suppress_next_select {
            if !ui.ui.mouse_button(0) {
                st.suppress_next_select = false;
            }
        } else if old_selected != new_selected && new_selected >= 0 {
            let name = st.lists[cur][st.search_lists[cur][new_selected as usize]]
                .name
                .clone();
            if !name.is_empty() {
                if let Some(idx) = custom_asset_index(cur) {
                    st.custom_assets.borrow_mut()[idx] = name.clone();
                } else {
                    *asset_config_mut(ctx.client.config_mut(), cur) = name.clone();
                }
                apply_asset(ctx, ui.gfx, cur, &name);
                if cur == ASSETS_TAB_AUDIO {
                    self.update_music_state(ctx);
                }
            }
        }

        if let Some((tab, name, display_name, px, py)) = pending_popup {
            let can_export = cfg!(target_os = "android")
                && resolve_export_asset_target(&ctx.client.storage, tab, &name).is_some();
            let can_delete = resolve_save_asset_target(&ctx.client.storage, tab, &name).is_some();
            if can_export || can_delete {
                let row_count = usize::from(can_export) + usize::from(can_delete);
                let popup_h = 38.0 + (row_count as f32) * 24.0 + (row_count.saturating_sub(1) as f32) * 4.0;
                let popup = Rc::new(RefCell::new(AssetContextPopup {
                    tab,
                    name,
                    display_name,
                    can_export,
                    can_delete,
                    action: None,
                    export_btn_id: UiId::new_unique(),
                    delete_btn_id: UiId::new_unique(),
                    gui_color: self.colors.gui,
                }));
                *st.context_popup.borrow_mut() = Some(popup.clone());
                let props = PopupMenuProperties {
                    corners: Corners::ALL,
                    border_color: ColorRgba::new(
                        (self.colors.gui.r * 0.65 + 0.35).min(1.0),
                        (self.colors.gui.g * 0.65 + 0.35).min(1.0),
                        (self.colors.gui.b * 0.65 + 0.35).min(1.0),
                        0.65,
                    ),
                    background_color: ColorRgba::new(0.08, 0.09, 0.12, 0.92),
                };
                let screen = ui.screen();
                let popup_w = 168.0;
                let popup_x = (px - 12.0).clamp(8.0, (screen.w - popup_w - 8.0).max(8.0));
                let popup_y = (py - 12.0).clamp(8.0, (screen.h - popup_h - 8.0).max(8.0));
                ui.do_popup_menu(
                    st.context_popup_id,
                    popup_x,
                    popup_y,
                    popup_w,
                    popup_h,
                    popup,
                    props,
                );
            }
        }

        let pending_action = st
            .context_popup
            .borrow()
            .as_ref()
            .and_then(|p| p.borrow_mut().action.take());
        if pending_action.is_some() {
            *st.context_popup.borrow_mut() = None;
        }
        if let Some((action, tab, name)) = pending_action {
            match action {
                AssetAction::Export => {
                    #[cfg(target_os = "android")]
                    if let Some(target) = resolve_export_asset_target(&ctx.client.storage, tab, &name)
                    {
                        let display = if tab >= ASSETS_TAB_AUDIO && name == "default" {
                            "Default"
                        } else {
                            &name
                        };
                        match target {
                            AssetTarget::File(path) => {
                                renet_sdl::android::export_asset(&path, display, false);
                            }
                            AssetTarget::Dir(path) => {
                                renet_sdl::android::export_asset(&path, display, true);
                            }
                        }
                    }
                    #[cfg(not(target_os = "android"))]
                    let _ = (tab, name);
                }
                AssetAction::Delete => {
                    let display = if tab >= ASSETS_TAB_AUDIO && name == "default" {
                        "Default"
                    } else {
                        &name
                    };
                    st.pending_delete = Some((tab, name.clone()));
                    let buf = localize("Are you sure that you want to delete '%s'?")
                        .replacen("%s", display, 1);
                    self.popup_confirm(
                        ui.ui,
                        &localize("Delete asset"),
                        &buf,
                        &localize("Yes"),
                        &localize("No"),
                        PopupCallback::DeleteAsset,
                        POPUP_NONE,
                        PopupCallback::Default,
                        POPUP_NONE,
                    );
                }
            }
        }

        if let Some(bar_rect) = progress_rect {
            render_import_progress_bar(ui, bar_rect, &st.import_progress, self.colors.gui);
        }

        // Quick search
        let (_, quick_search) = main_view.h_split_bottom(super::BUTTON_HEIGHT);
        let (quick_search, directory_button) = quick_search.v_split_left(220.0);
        let quick_search = quick_search.h_split_top(5.0).1;
        let hotkey_enabled = !ui.ui.is_popup_open() && !ctx.comps.game_console().is_active();
        if ui.do_edit_box_search(&st.filter_inputs[cur], &quick_search, 14.0, hotkey_enabled) {
            st.init_custom_list[cur] = true;
        }

        let directory_button = directory_button.h_split_top(5.0).1;
        let (loading_rect, directory_button) = directory_button.v_split_right(175.0);
        let (done_count, total_count) = st.loading_progress(cur);
        if done_count < total_count && loading_rect.w >= 60.0 {
            render_asset_loading_status(
                ui,
                loading_rect.v_margin(10.0),
                done_count,
                total_count,
                self.colors.gui,
            );
        }
        let (directory_button, reload_button) = directory_button.v_split_right(25.0);
        let directory_button = directory_button.v_split_right(10.0).0;
        #[cfg(target_os = "android")]
        {
            if self.do_button_menu_simple(
                ui,
                st.assets_dir_id,
                &localize("Import texture"),
                i32::from(st.import_progress.importing),
                &directory_button,
            ) != 0
                && !st.import_progress.importing
            {
                renet_sdl::android::import_assets(ASSET_NAMES[cur], cur == ASSETS_TAB_AUDIO);
            }
            ui.do_tooltip(
                st.assets_dir_id,
                &directory_button,
                &localize("Import custom textures or audio packs from your device"),
                -1.0,
            );
        }
        #[cfg(not(target_os = "android"))]
        {
            if self.do_button_menu_simple(
                ui,
                st.assets_dir_id,
                &localize("Assets directory"),
                0,
                &directory_button,
            ) != 0
            {
                let buf_full = format!("assets/{}", ASSET_NAMES[cur]);
                let storage = ctx.client.storage.clone();
                let path = storage.get_complete_path(TYPE_SAVE, &buf_full);
                storage.create_folder("assets", TYPE_SAVE);
                storage.create_folder(&buf_full, TYPE_SAVE);
                ctx.client.view_file(&path);
            }
            ui.do_tooltip(
                st.assets_dir_id,
                &directory_button,
                &localize("Open the directory to add custom assets"),
                -1.0,
            );
        }

        ui.text.set_font_preset(FontPreset::IconFont);
        ui.text.set_render_flags(
            TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
                | TEXT_RENDER_FLAG_NO_X_BEARING
                | TEXT_RENDER_FLAG_NO_Y_BEARING
                | TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT
                | TEXT_RENDER_FLAG_NO_OVERSIZE,
        );
        if self.do_button_menu_simple(
            ui,
            st.assets_reload_btn_id,
            font_icon::ARROW_ROTATE_RIGHT,
            0,
            &reload_button,
        ) != 0
            || ui.input.key_press(KEY_F5)
            || (ui.input.key_press(KEY_R) && ui.input.modifier_is_pressed())
        {
            st.clear_custom_items(ctx, ui.gfx, cur);
            if cur == ASSETS_TAB_AUDIO {
                self.update_music_state(ctx);
            }
        }
        ui.text.set_render_flags(0);
        ui.text.set_font_preset(FontPreset::DefaultFont);
    }
}

fn resolve_save_asset_target(storage: &Storage, tab: usize, name: &str) -> Option<AssetTarget> {
    if name.is_empty() || name.eq_ignore_ascii_case("default") {
        return None;
    }
    let dir = ASSET_NAMES[tab];
    if tab != ASSETS_TAB_AUDIO {
        let file_rel = format!("assets/{dir}/{name}.png");
        let file_abs = storage.get_complete_path(TYPE_SAVE, &file_rel);
        if Path::new(&file_abs).is_file() {
            return Some(AssetTarget::File(file_abs));
        }
    }
    let folder_rel = format!("assets/{dir}/{name}");
    let folder_abs = storage.get_complete_path(TYPE_SAVE, &folder_rel);
    if Path::new(&folder_abs).is_dir() {
        return Some(AssetTarget::Dir(folder_abs));
    }
    None
}

fn resolve_export_asset_target(storage: &Storage, tab: usize, name: &str) -> Option<AssetTarget> {
    if let Some(save_target) = resolve_save_asset_target(storage, tab, name) {
        return Some(save_target);
    }
    let dir = ASSET_NAMES[tab];
    if name == "default" {
        if tab == ASSETS_TAB_ENTITIES {
            if let Some((_, path)) = storage.open_file("editor/entities_clear/ddnet.png", 1, TYPE_ALL)
                && let Some(parent) = Path::new(&path).parent()
            {
                return Some(AssetTarget::Dir(parent.to_string_lossy().into_owned()));
            }
            return None;
        }
        if tab == ASSETS_TAB_AUDIO {
            if let Some((_, path)) = storage.open_file("audio/music_menu.wv", 1, TYPE_ALL)
                && let Some(parent) = Path::new(&path).parent()
            {
                return Some(AssetTarget::Dir(parent.to_string_lossy().into_owned()));
            }
            return None;
        }
        let default_file = default_asset_filename(tab);
        if !default_file.is_empty()
            && let Some((_, path)) = storage.open_file(default_file, 1, TYPE_ALL)
        {
            return Some(AssetTarget::File(path));
        }
        return None;
    }

    if tab != ASSETS_TAB_AUDIO {
        let file_rel = format!("assets/{dir}/{name}.png");
        if let Some((_, path)) = storage.open_file(&file_rel, 1, TYPE_ALL) {
            return Some(AssetTarget::File(path));
        }
    }
    let check_file = match tab {
        ASSETS_TAB_ENTITIES => format!("assets/{dir}/{name}/ddnet.png"),
        ASSETS_TAB_AUDIO => format!("assets/{dir}/{name}/music_menu.wv"),
        _ => format!("assets/{dir}/{name}/{}", default_asset_filename(tab)),
    };
    if let Some((_, path)) = storage.open_file(&check_file, 1, TYPE_ALL)
        && let Some(parent) = Path::new(&path).parent()
    {
        return Some(AssetTarget::Dir(parent.to_string_lossy().into_owned()));
    }
    None
}

fn delete_save_asset(storage: &Storage, tab: usize, name: &str) -> bool {
    let Some(target) = resolve_save_asset_target(storage, tab, name) else {
        return false;
    };
    match target {
        AssetTarget::File(path) => std::fs::remove_file(path).is_ok(),
        AssetTarget::Dir(path) => std::fs::remove_dir_all(path).is_ok(),
    }
}

fn render_asset_loading_status(
    ui: &mut UiCtx<'_>,
    rect: UiRect,
    done: usize,
    total: usize,
    gui_color: ColorRgba,
) {
    let (top_row, bar_row) = rect.h_split_bottom(3.0);
    let (spinner_rect, label_rect) = top_row.v_split_left(16.0);
    let label_rect = label_rect.v_split_left(5.0).1;
    ui.render_progress_spinner(
        spinner_rect.center(),
        6.0,
        &ProgressSpinnerProperties::default(),
    );
    let text = format!("{} ({done}/{total})", localize("Loading…"));
    ui.do_label(
        &label_rect,
        &text,
        12.0,
        TEXTALIGN_ML,
        &LabelProperties::default(),
    );

    bar_row.draw(ui.gfx, ColorRgba::new(0.0, 0.0, 0.0, 0.45), Corners::ALL, 1.5);
    let frac = if total > 0 {
        (done as f32 / total as f32).clamp(0.0, 1.0)
    } else {
        0.0
    };
    if frac > 0.0 {
        let mut fill = bar_row;
        fill.w = (bar_row.w * frac).max(bar_row.h.min(bar_row.w));
        let accent = ColorRgba::new(
            gui_color.r.max(0.25),
            gui_color.g.max(0.45),
            gui_color.b.max(0.70),
            0.9,
        );
        fill.draw(ui.gfx, accent, Corners::ALL, 1.5);
    }
}

fn render_import_progress_bar(
    ui: &mut UiCtx<'_>,
    rect: UiRect,
    status: &ImportProgressState,
    gui_color: ColorRgba,
) {
    let border = ColorRgba::new(
        (gui_color.r * 0.6 + 0.4).min(1.0),
        (gui_color.g * 0.6 + 0.4).min(1.0),
        (gui_color.b * 0.6 + 0.4).min(1.0),
        0.55,
    );
    rect.draw(ui.gfx, border, Corners::ALL, 8.0);
    let inner = rect.margin(1.0);
    inner.draw(ui.gfx, ColorRgba::new(0.08, 0.09, 0.12, 0.92), Corners::ALL, 7.0);
    let content = inner.margin(8.0);
    let (top_row, bar_row) = content.h_split_top(14.0);
    let bar_row = bar_row.h_split_top(4.0).1;

    let (title_rect, pct_rect) = top_row.v_split_right(48.0);
    let title = if status.label.is_empty() {
        localize("Importing…")
    } else {
        format!("{} {}", localize("Importing…"), status.label)
    };
    ui.do_label(
        &title_rect,
        &title,
        11.0,
        TEXTALIGN_ML,
        &LabelProperties::default(),
    );
    let pct = format!("{}%", (status.permille / 10).clamp(0, 100));
    ui.do_label(
        &pct_rect,
        &pct,
        11.0,
        TEXTALIGN_MR,
        &LabelProperties::default(),
    );

    bar_row.draw(ui.gfx, ColorRgba::new(0.0, 0.0, 0.0, 0.55), Corners::ALL, 4.0);
    let frac = (status.permille as f32 / 1000.0).clamp(0.0, 1.0);
    if frac > 0.0 {
        let mut fill = bar_row;
        fill.w = (bar_row.w * frac).max(bar_row.h.min(bar_row.w));
        let accent = ColorRgba::new(
            gui_color.r.max(0.25),
            gui_color.g.max(0.45),
            gui_color.b.max(0.70),
            0.95,
        );
        fill.draw(ui.gfx, accent, Corners::ALL, 4.0);
        let (shine, _) = fill.h_split_top((fill.h * 0.4).max(1.0));
        shine.draw(ui.gfx, ColorRgba::new(1.0, 1.0, 1.0, 0.22), Corners::T, 4.0);
    }
}

impl Menus {
    pub(super) fn popup_confirm_delete_asset(
        &mut self,
        ui: &mut UiCtx<'_>,
        ctx: &mut Ctx<'_>,
    ) {
        let Some((tab, name)) = self.settings.assets.pending_delete.take() else {
            return;
        };
        let storage = ctx.client.storage.clone();
        if !delete_save_asset(&storage, tab, &name) {
            self.popup_message_ex(
                ui.ui,
                &localize("Error"),
                &localize("Unable to delete asset"),
                &localize("Ok"),
                POPUP_NONE,
            );
            return;
        }
        if current_asset_name(ctx, tab) == name {
            if let Some(idx) = custom_asset_index(tab) {
                self.settings.assets.custom_assets.borrow_mut()[idx] = String::from("default");
                set_gs_custom_asset(ctx.gs, tab, "default");
            } else {
                *asset_config_mut(ctx.client.config_mut(), tab) = String::from("default");
            }
        }
        let mut st = std::mem::take(&mut self.settings.assets);
        st.clear_custom_items(ctx, ui.gfx, tab);
        self.settings.assets = st;
        if tab == ASSETS_TAB_AUDIO {
            self.update_music_state(ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::sync::Arc;

    use renet_client::{Client, GameClient as _, HeadlessInput};
    use renet_console::config::ConfigManager;
    use renet_console::{CFGFLAG_CLIENT, CLIENT_ID_UNSPECIFIED, Console};
    use renet_engine::storage::Storage;

    use super::{
        ASSETS_TAB_ARROWS, ASSETS_TAB_AUDIO, ASSETS_TAB_CURSORS, AssetTarget, Menus, PopupCallback,
        delete_save_asset, normalize_custom_asset_name, resolve_save_asset_target, scan_name_for_tab,
    };
    use crate::GameClient;
    use crate::headless::{NullBackend, SharedGraphics, SharedSound};
    use crate::text_storage::TextStorage;

    fn make_headless_client_and_game() -> (Client, GameClient) {
        let storage = Arc::new(Storage::create_local().expect("local storage"));
        let mut console = Console::new(CFGFLAG_CLIENT);
        let config_manager = ConfigManager::init(&mut console);
        let graphics = Rc::new(RefCell::new(renet_graphics::Graphics::new(
            renet_graphics::GfxConfig::default(),
            Box::new(NullBackend),
            Some(Box::new(TextStorage(storage.clone()))),
        )));
        let sound = Rc::new(RefCell::new(renet_sound::Sound::new(
            Box::new(renet_sound::device::NullBackend),
            None,
        )));
        let engine_text = Rc::new(RefCell::new(None));
        let mut client = Client::new(
            console,
            config_manager,
            storage,
            Box::new(SharedGraphics::new(graphics.clone(), engine_text.clone())),
            Box::new(SharedSound {
                sound: sound.clone(),
                device: false,
            }),
            Box::new(HeadlessInput::default()),
        );
        let media = crate::Media {
            graphics,
            text: None,
            create_text: false,
            sound,
            render_tools: RefCell::new(None),
            ui: RefCell::new(renet_ui::Ui::new()),
            engine_text,
        };
        let mut game = GameClient::new(media);
        client.register_commands();
        GameClient::on_console_init(&mut game, &mut client);
        (client, game)
    }

    #[test]
    fn scan_rules_match_audio_cursors_and_arrows() {
        assert_eq!(
            scan_name_for_tab("pack1", true, ASSETS_TAB_AUDIO),
            Some("pack1".to_owned())
        );
        assert_eq!(scan_name_for_tab("loose.wv", false, ASSETS_TAB_AUDIO), None);
        assert_eq!(scan_name_for_tab("Default", true, ASSETS_TAB_AUDIO), None);
        assert_eq!(scan_name_for_tab(".git", true, ASSETS_TAB_AUDIO), None);

        assert_eq!(
            scan_name_for_tab("neon.png", false, ASSETS_TAB_CURSORS),
            Some("neon".to_owned())
        );
        assert_eq!(
            scan_name_for_tab("folder", true, ASSETS_TAB_ARROWS),
            Some("folder".to_owned())
        );
        assert_eq!(
            scan_name_for_tab("Default.png", false, ASSETS_TAB_ARROWS),
            None
        );

        assert_eq!(normalize_custom_asset_name(""), "default");
        assert_eq!(normalize_custom_asset_name("Default"), "default");
        assert_eq!(normalize_custom_asset_name("custom"), "custom");
    }

    #[test]
    fn custom_assets_persist_across_multiple_sessions() {
        // Session 1: select custom assets via console and save config lines.
        let saved_lines = {
            let (mut client, mut game) = make_headless_client_and_game();
            client.set_save_unknown_command_callback(true);
            client
                .console
                .execute_line("cl_asset_audio \"pack_a\"", CLIENT_ID_UNSPECIFIED, false);
            client
                .console
                .execute_line("cl_asset_cursors \"cur_b\"", CLIENT_ID_UNSPECIFIED, false);
            client
                .console
                .execute_line("cl_asset_arrows \"arr_c\"", CLIENT_ID_UNSPECIFIED, false);
            game.process_pending(&mut client);
            client.set_save_unknown_command_callback(false);

            assert_eq!(game.gs.asset_audio, "pack_a");
            assert_eq!(game.gs.asset_cursors, "cur_b");
            assert_eq!(game.gs.asset_arrows, "arr_c");

            client
                .config_manager
                .borrow()
                .save_lines(&client.console)
        };
        assert!(saved_lines.contains(&"cl_asset_audio \"pack_a\"".to_owned()));
        assert!(saved_lines.contains(&"cl_asset_cursors \"cur_b\"".to_owned()));
        assert!(saved_lines.contains(&"cl_asset_arrows \"arr_c\"".to_owned()));

        // Session 2: replay saved config lines before on_init, verify loaded & re-saved.
        let saved_lines_2 = {
            let (mut client, mut game) = make_headless_client_and_game();
            client.set_save_unknown_command_callback(true);
            for line in &saved_lines {
                client
                    .console
                    .execute_line(line, CLIENT_ID_UNSPECIFIED, false);
            }
            game.process_pending(&mut client);
            client.set_save_unknown_command_callback(false);

            assert_eq!(game.gs.asset_audio, "pack_a");
            assert_eq!(game.gs.asset_cursors, "cur_b");
            assert_eq!(game.gs.asset_arrows, "arr_c");

            client
                .config_manager
                .borrow()
                .save_lines(&client.console)
        };
        assert!(saved_lines_2.contains(&"cl_asset_audio \"pack_a\"".to_owned()));
        assert!(saved_lines_2.contains(&"cl_asset_cursors \"cur_b\"".to_owned()));
        assert!(saved_lines_2.contains(&"cl_asset_arrows \"arr_c\"".to_owned()));
    }

    #[test]
    fn save_asset_delete_removes_file_and_dir_and_protects_default() {
        let base = std::env::temp_dir().join(format!("renet_asset_del_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("data/mapres")).unwrap();
        std::fs::create_dir_all(base.join("assets/cursors")).unwrap();
        std::fs::create_dir_all(base.join("assets/audio/mypack")).unwrap();
        std::fs::write(base.join("assets/cursors/neon.png"), b"png").unwrap();
        std::fs::write(base.join("assets/audio/mypack/music_menu.wv"), b"wv").unwrap();

        let base_str = base.to_string_lossy().into_owned();
        let argv0 = base.join("renet").to_string_lossy().into_owned();
        let storage = Storage::create_temp(&base_str, &[&argv0]).expect("temp storage");

        assert!(resolve_save_asset_target(&storage, ASSETS_TAB_CURSORS, "default").is_none());
        assert!(resolve_save_asset_target(&storage, ASSETS_TAB_AUDIO, "Default").is_none());
        assert!(!delete_save_asset(&storage, ASSETS_TAB_CURSORS, "default"));

        assert!(matches!(
            resolve_save_asset_target(&storage, ASSETS_TAB_CURSORS, "neon"),
            Some(AssetTarget::File(_))
        ));
        assert!(matches!(
            resolve_save_asset_target(&storage, ASSETS_TAB_AUDIO, "mypack"),
            Some(AssetTarget::Dir(_))
        ));

        assert!(delete_save_asset(&storage, ASSETS_TAB_CURSORS, "neon"));
        assert!(!base.join("assets/cursors/neon.png").exists());

        assert!(delete_save_asset(&storage, ASSETS_TAB_AUDIO, "mypack"));
        assert!(!base.join("assets/audio/mypack").exists());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn assets_scan_is_lazy_and_loads_sequentially() {
        let base = std::env::temp_dir().join(format!("renet_asset_lazy_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("data/mapres")).unwrap();
        std::fs::create_dir_all(base.join("assets/cursors")).unwrap();
        std::fs::write(base.join("assets/cursors/alpha.png"), b"not-a-png").unwrap();
        std::fs::write(base.join("assets/cursors/beta.png"), b"not-a-png").unwrap();

        let base_str = base.to_string_lossy().into_owned();
        let argv0 = base.join("renet").to_string_lossy().into_owned();
        let storage = Arc::new(Storage::create_temp(&base_str, &[&argv0]).expect("temp storage"));
        let mut pool = renet_engine::jobs::JobPool::new();
        pool.init(1);
        let mut jobs = Arc::new(pool);
        let mut gfx = renet_graphics::Graphics::new(
            renet_graphics::GfxConfig::default(),
            Box::new(NullBackend),
            Some(Box::new(TextStorage(storage.clone()))),
        );

        let mut st = super::AssetsState::default();
        st.cur_custom_tab = ASSETS_TAB_CURSORS;
        st.init_asset_list(&storage);
        st.init_search_list(ASSETS_TAB_CURSORS);
        assert_eq!(st.lists[ASSETS_TAB_CURSORS].len(), 3);
        assert_eq!(st.loading_progress(ASSETS_TAB_CURSORS), (0, 3));
        assert!(
            st.lists[ASSETS_TAB_CURSORS]
                .iter()
                .all(|item| item.load_state == super::AssetLoadState::Pending)
        );

        // First step starts only one job (sequential loading).
        st.step_asset_loading(&storage, &jobs, &mut gfx);
        let loading_count = st.lists[ASSETS_TAB_CURSORS]
            .iter()
            .filter(|item| item.load_state == super::AssetLoadState::Loading)
            .count();
        assert_eq!(loading_count, 1);

        // Drive until all 3 items become Ready one after another.
        for _ in 0..200 {
            if st.loading_progress(ASSETS_TAB_CURSORS) == (3, 3) {
                break;
            }
            st.step_asset_loading(&storage, &jobs, &mut gfx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert_eq!(st.loading_progress(ASSETS_TAB_CURSORS), (3, 3));

        // Audio tab has no preview textures and starts Ready immediately.
        st.cur_custom_tab = ASSETS_TAB_AUDIO;
        st.init_asset_list(&storage);
        assert_eq!(st.loading_progress(ASSETS_TAB_AUDIO), (1, 1));

        drop(st);
        Arc::get_mut(&mut jobs).unwrap().shutdown();
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn popup_confirm_delete_asset_succeeds_inside_ui_pass() {
        let base =
            std::env::temp_dir().join(format!("renet_asset_popup_del_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("data/mapres")).unwrap();
        std::fs::create_dir_all(base.join("assets/cursors")).unwrap();
        std::fs::write(base.join("assets/cursors/neon.png"), b"png").unwrap();

        let base_str = base.to_string_lossy().into_owned();
        let argv0 = base.join("renet").to_string_lossy().into_owned();
        let storage = Arc::new(Storage::create_temp(&base_str, &[&argv0]).expect("temp storage"));
        let mut console = Console::new(CFGFLAG_CLIENT);
        let config_manager = ConfigManager::init(&mut console);
        let mut gfx = renet_graphics::Graphics::new(
            renet_graphics::GfxConfig::default(),
            Box::new(NullBackend),
            Some(Box::new(TextStorage(storage.clone()))),
        );
        gfx.init();
        let graphics = Rc::new(RefCell::new(gfx));
        let text = renet_text::TextRender::new(&mut graphics.borrow_mut()).expect("text");
        let sound = Rc::new(RefCell::new(renet_sound::Sound::new(
            Box::new(renet_sound::device::NullBackend),
            None,
        )));
        let engine_text = Rc::new(RefCell::new(None));
        let mut client = Client::new(
            console,
            config_manager,
            storage,
            Box::new(SharedGraphics::new(graphics.clone(), engine_text.clone())),
            Box::new(SharedSound {
                sound: sound.clone(),
                device: false,
            }),
            Box::new(HeadlessInput::default()),
        );
        let media = crate::Media {
            graphics,
            text: Some(Rc::new(RefCell::new(text))),
            create_text: false,
            sound,
            render_tools: RefCell::new(None),
            ui: RefCell::new(renet_ui::Ui::new()),
            engine_text,
        };
        let mut game = GameClient::new(media);
        client.register_commands();
        GameClient::on_console_init(&mut game, &mut client);
        let mut ctx = game.ctx(&mut client);

        crate::with_slot!(&mut ctx, menus, |m, cx| {
            let m = m.as_any_mut().downcast_mut::<Menus>().expect("menus");
            m.settings.assets.custom_assets.borrow_mut()[0..3]
                .clone_from_slice(&["default".into(), "neon".into(), "default".into()]);
            m.settings.assets.pending_delete = Some((ASSETS_TAB_CURSORS, "neon".into()));
            cx.gs.asset_cursors = "neon".into();
            crate::ui_glue::with_ui(cx, |ui, cx| {
                m.run_popup_callback(ui, cx, PopupCallback::DeleteAsset);
            });
            assert_eq!(m.settings.assets.custom_assets.borrow()[1], "default");
        });

        assert!(!base.join("assets/cursors/neon.png").exists());
        assert_eq!(ctx.gs.asset_cursors, "default");

        let _ = std::fs::remove_dir_all(&base);
    }
}
