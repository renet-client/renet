//! `CMenus::RenderSettingsAssets` and the asset scans and console chains
//! (`menus_settings_assets.cpp`).
//!
//! The function statics (tab, filter inputs, search lists, init flags) live
//! in [`AssetsState`] together with the `m_v*List` members of `CMenus`.
//! The "Loading assets" screen the scans show after 500 ms is not drawn:
//! it renders a whole frame from inside the UI pass, which the borrowed
//! graphics of the UI context do not allow here.

use renet_console::Config;
use renet_console::console::Console;
use renet_console::keys::{KEY_F5, KEY_R};
use renet_engine::storage::{TYPE_ALL, TYPE_SAVE};
use renet_engine::strutil::utf8_find_nocase;
use renet_graphics::{ColorRgba, Corners, Graphics, QuadItem, TextureHandle};
use renet_text::{
    FontPreset, TEXT_RENDER_FLAG_NO_OVERSIZE, TEXT_RENDER_FLAG_NO_PIXEL_ALIGNMENT,
    TEXT_RENDER_FLAG_NO_X_BEARING, TEXT_RENDER_FLAG_NO_Y_BEARING,
    TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH, TEXTALIGN_MC,
};
use renet_ui::{LabelProperties, LineInput, ListBox, UiCtx, UiId, UiRect, font_icon};

use super::Menus;
use crate::component::Ctx;
use crate::localization::localize;

const ASSETS_TAB_ENTITIES: usize = 0;
const ASSETS_TAB_GAME: usize = 1;
const ASSETS_TAB_EMOTICONS: usize = 2;
const ASSETS_TAB_PARTICLES: usize = 3;
const ASSETS_TAB_HUD: usize = 4;
const ASSETS_TAB_EXTRAS: usize = 5;
const NUMBER_OF_ASSETS_TABS: usize = 6;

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
];

/// `SCustomItem` (and `SCustomEntities` with its `m_aImages`).
struct CustomItem {
    render_texture: TextureHandle,
    /// `m_aName[50]`.
    name: String,
    images: Vec<TextureHandle>,
    /// The list box item id (the item's address in the original).
    id: UiId,
}

impl CustomItem {
    fn new(name: &str) -> Self {
        CustomItem {
            render_texture: TextureHandle::default(),
            name: renet_console::cstr::copy_trunc_str(name, 50),
            images: Vec::new(),
            id: UiId::new_unique(),
        }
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
        }
    }
}

/// `LoadEntities`.
fn load_entities(item: &mut CustomItem, gfx: &mut Graphics) {
    item.images = Vec::with_capacity(MOD_ENTITIES_NAMES.len());
    for mod_name in MOD_ENTITIES_NAMES {
        let texture = if item.name == "default" {
            gfx.load_texture(
                &format!("editor/entities_clear/{mod_name}.png"),
                TYPE_ALL,
                0,
            )
        } else {
            let mut t = gfx.load_texture(
                &format!("assets/entities/{}/{mod_name}.png", item.name),
                TYPE_ALL,
                0,
            );
            if t.is_null_texture() {
                t = gfx.load_texture(&format!("assets/entities/{}.png", item.name), TYPE_ALL, 0);
            }
            t
        };
        item.images.push(texture);
        if !item.render_texture.is_valid() || item.render_texture.is_null_texture() {
            item.render_texture = texture;
        }
    }
}

/// `LoadAsset`.
fn load_asset(item: &mut CustomItem, asset_name: &str, gfx: &mut Graphics) {
    if item.name == "default" {
        item.render_texture = gfx.load_texture(&format!("{asset_name}.png"), TYPE_ALL, 0);
    } else {
        item.render_texture = gfx.load_texture(
            &format!("assets/{asset_name}/{}.png", item.name),
            TYPE_ALL,
            0,
        );
        if item.render_texture.is_null_texture() {
            item.render_texture = gfx.load_texture(
                &format!("assets/{asset_name}/{}/{asset_name}.png", item.name),
                TYPE_ALL,
                0,
            );
        }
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

/// The config value of each asset tab.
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

/// Applies a new asset of `tab`: `ChangeEntitiesPath` or `Load*Skin`.
fn apply_asset(ctx: &mut Ctx<'_>, gfx: &mut Graphics, tab: usize, name: &str) {
    if tab == ASSETS_TAB_ENTITIES {
        ctx.comps.map_images().change_entities_path(gfx, name);
    } else {
        load_asset_skin(ctx.gs, gfx, tab, name);
    }
}

/// `ConchainAssetsEntities`, `ConchainAssetGame`, ...: registered by the
/// menus' `OnConsoleInit`.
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

/// `CScanItem` name handling shared by `EntitiesScan` and `AssetScan`:
/// the item name for a directory entry, or `None` to skip it.
fn scan_name(name: &str, is_dir: bool) -> Option<String> {
    if is_dir {
        if name.starts_with('.') {
            return None;
        }
        // default is reserved
        if name == "default" {
            return None;
        }
        Some(name.to_owned())
    } else if let Some(stem) = name.strip_suffix(".png") {
        // default is reserved
        if stem == "default" {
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
        for item in &mut self.lists[cur_tab] {
            if cur_tab == ASSETS_TAB_ENTITIES {
                for image in &mut item.images {
                    gfx.unload_texture(image);
                }
            } else {
                gfx.unload_texture(&mut item.render_texture);
            }
        }
        self.lists[cur_tab].clear();

        // reload current entities / skin
        let current = asset_config(ctx.config(), cur_tab).to_owned();
        apply_asset(ctx, gfx, cur_tab, &current);
        self.init_custom_list[cur_tab] = true;
    }

    /// `InitAssetList` and the entities variant.
    fn init_asset_list(&mut self, ctx: &mut Ctx<'_>, gfx: &mut Graphics) {
        let tab = self.cur_custom_tab;
        let asset_name = ASSET_NAMES[tab];
        if self.lists[tab].is_empty() {
            let mut item = CustomItem::new("default");
            if tab == ASSETS_TAB_ENTITIES {
                load_entities(&mut item, gfx);
            } else {
                load_asset(&mut item, asset_name, gfx);
            }
            self.lists[tab].push(item);

            // load assets
            let mut names = Vec::new();
            ctx.client.storage.list_directory(
                TYPE_ALL,
                &format!("assets/{asset_name}"),
                &mut |name, is_dir, _| {
                    if let Some(n) = scan_name(name, is_dir) {
                        names.push(n);
                    }
                    false
                },
            );
            for name in names {
                let mut item = CustomItem::new(&name);
                if tab == ASSETS_TAB_ENTITIES {
                    load_entities(&mut item, gfx);
                } else {
                    load_asset(&mut item, asset_name, gfx);
                }
                self.lists[tab].push(item);
            }
            self.lists[tab].sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
        }
        if self.lists[tab].len() != self.custom_list_size[tab] {
            self.init_custom_list[tab] = true;
        }
    }

    /// `InitSearchList`: returns the size of the full list.
    fn init_search_list(&mut self, tab: usize) -> usize {
        self.search_lists[tab].clear();
        let filter = self.filter_inputs[tab].string().to_owned();
        for (i, asset) in self.lists[tab].iter().enumerate() {
            // filter quick search
            if !filter.is_empty()
                && utf8_find_nocase(asset.name.as_bytes(), filter.as_bytes()).is_none()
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
        let tab_width = tab_bar.w / NUMBER_OF_ASSETS_TABS as f32;
        let tab_names = [
            localize("Entities"),
            localize("Game"),
            localize("Emoticons"),
            localize("Particles"),
            localize("HUD"),
            localize("Extras"),
        ];

        for tab in ASSETS_TAB_ENTITIES..NUMBER_OF_ASSETS_TABS {
            let (button, rest) = tab_bar.v_split_left(tab_width);
            tab_bar = rest;
            let corners = if tab == ASSETS_TAB_ENTITIES {
                Corners::L
            } else if tab == NUMBER_OF_ASSETS_TABS - 1 {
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

        st.init_asset_list(ctx, ui.gfx);

        let main_view = main_view.h_split_top(10.0).1;

        // skin selector
        let (custom_list, main_view) =
            main_view.h_split_top(main_view.h - 10.0 - super::BUTTON_HEIGHT);
        let cur = st.cur_custom_tab;
        if st.init_custom_list[cur] {
            let list_size = st.init_search_list(cur);
            st.init_custom_list[cur] = false;
            st.custom_list_size[cur] = list_size;
        }

        let mut old_selected = -1;
        let margin = 10.0;
        let texture_width = 150.0;
        let mut texture_height = 150.0;

        let search_list_size = st.search_lists[cur].len();
        if cur == ASSETS_TAB_GAME {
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
        let current_asset = asset_config(ctx.config(), cur).to_owned();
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

            let (item_rect, texture_rect) = item_rect.h_split_top(15.0);
            let texture_rect = texture_rect.h_split_top(10.0).1;
            ui.do_label(
                &item_rect,
                &item.name,
                item_rect.h - 2.0,
                TEXTALIGN_MC,
                &LabelProperties::default(),
            );
            if item.render_texture.is_valid() {
                ui.gfx.wrap_clamp();
                ui.gfx.texture_set(item.render_texture);
                ui.gfx.quads_begin();
                ui.gfx.set_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));
                ui.gfx.quads_draw_tl(&[QuadItem::new(
                    texture_rect.x + (texture_rect.w - texture_width) / 2.0,
                    texture_rect.y + (texture_rect.h - texture_height) / 2.0,
                    texture_width,
                    texture_height,
                )]);
                ui.gfx.quads_end();
                ui.gfx.wrap_normal();
            }
        }

        let new_selected = st.list_box.do_end(ui);
        if old_selected != new_selected && new_selected >= 0 {
            let name = st.lists[cur][st.search_lists[cur][new_selected as usize]]
                .name
                .clone();
            if !name.is_empty() {
                *asset_config_mut(ctx.client.config_mut(), cur) = name.clone();
                apply_asset(ctx, ui.gfx, cur, &name);
            }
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
        let directory_button = directory_button.v_split_right(175.0).1;
        let (directory_button, reload_button) = directory_button.v_split_right(25.0);
        let directory_button = directory_button.v_split_right(10.0).0;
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
        }
        ui.text.set_render_flags(0);
        ui.text.set_font_preset(FontPreset::DefaultFont);
    }
}
