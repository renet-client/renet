//! `CBackground` (`background.cpp`) and `CMenuBackground`
//! (`menu_background.cpp`): a `CMapLayers` with a map of its own, drawn
//! behind the game (`cl_background_entities` when `cl_overlay_entities` is
//! 100) or behind the menus (`cl_menu_map`, the menu themes).

use renet_client::ClientState;
use renet_graphics::{TextureHandle, Vec2 as GVec2};
use renet_map::layers::Layers;
use renet_map::map::Map;
use renet_map::mapitems::{TILE_TIME_CHECKPOINT_FIRST, TILE_TIME_CHECKPOINT_LAST};
use renet_render::{EnvelopeState, MapRenderer, RenderLayerParams, RenderMap, RenderType};

use crate::component::{Component, Ctx};
use crate::components::envelope_state::envelope_time;
use crate::components::map_images::{MapImages, entities_mod_type};
use crate::components::map_layers::render_config;

/// `CURRENT_MAP`: use the background of the current map.
pub const CURRENT_MAP: &str = "%current%";

/// Where the layers of a `CBackground` come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    /// `m_pBackgroundMap` with `m_pBackgroundLayers`/`m_pBackgroundImages`.
    Own,
    /// `GameClient()->Map()`, `Layers()` and `m_MapImages` (`%current%`).
    Game,
}

/// The `CMapLayers` part of a `CBackground` together with its own map.
pub struct BackgroundLayers {
    render_type: RenderType,
    online_only: bool,
    renderer: MapRenderer,
    env: Option<EnvelopeState>,
    params: RenderLayerParams,

    source: Source,
    map: Option<Map>,
    layers: Option<Layers>,
    images: MapImages,
    loaded: bool,
    map_name: String,
}

impl BackgroundLayers {
    fn new(render_type: RenderType, online_only: bool) -> Self {
        BackgroundLayers {
            render_type,
            online_only,
            renderer: MapRenderer::new(),
            env: None,
            params: RenderLayerParams {
                render_type,
                entity_overlay_val: 0,
                center: GVec2::new(0.0, 0.0),
                zoom: 1.0,
                render_text: false,
                render_invalid_tiles: false,
                render_tile_border: true,
                debug_render_group_clips: false,
                debug_render_quad_clips: false,
                debug_render_cluster_clips: false,
                debug_render_tile_clips: false,
            },
            source: Source::Own,
            map: None,
            layers: None,
            images: MapImages::default(),
            loaded: false,
            map_name: String::new(),
        }
    }

    /// `m_pMap->Load(pFullName, Storage(), pPath, TYPE_ALL)` into the own map.
    fn load_own_map(&mut self, ctx: &Ctx<'_>, full_name: &str, path: &str) -> bool {
        let mut cm = renet_client::map::ClientMap::default();
        if cm.load(
            full_name,
            &ctx.client.storage,
            path,
            renet_engine::storage::TYPE_ALL,
        ) {
            self.map = cm.take();
            self.map.is_some()
        } else {
            false
        }
    }

    /// `m_pLayers->Init(m_pMap, true, true)` and
    /// `m_pImages->LoadBackground(m_pLayers, m_pMap)`.
    fn init_own_layers_and_images(&mut self, ctx: &Ctx<'_>) {
        let Some(map) = self.map.as_mut() else { return };
        let layers = Layers::new(map, true, true);
        let mut gfx = ctx.media.graphics.borrow_mut();
        self.images
            .load_map(&mut gfx, &layers, map, ctx.client.is_sixup());
        self.layers = Some(layers);
    }

    /// `CMapLayers::OnMapLoad` with the current layers and images.
    fn on_map_load_layers(&mut self, ctx: &mut Ctx<'_>) {
        match self.source {
            Source::Own => {
                let (Some(map), Some(layers)) = (self.map.as_mut(), self.layers.as_ref()) else {
                    return;
                };
                self.env = Some(EnvelopeState::new(map));
                let mut gfx = ctx.media.graphics.borrow_mut();
                self.renderer.load(
                    &mut gfx,
                    self.render_type,
                    map,
                    layers,
                    &mut self.images,
                    None,
                    true,
                );
            }
            Source::Game => {
                let Some(layers) = ctx.gs.layers.as_ref() else {
                    return;
                };
                let Some(map) = ctx.client.map_mut().get_mut() else {
                    return;
                };
                self.env = Some(EnvelopeState::new(map));
                let images = ctx.comps.map_images();
                let mut gfx = ctx.media.graphics.borrow_mut();
                self.renderer
                    .load(&mut gfx, self.render_type, map, layers, images, None, true);
            }
        }
    }

    /// `if(m_Loaded && m_pMap == m_pBackgroundMap.get()) m_pMap->Unload();`
    /// and the switch back to the own map.
    fn unload_own(&mut self, ctx: &Ctx<'_>) {
        if self.loaded && self.source == Source::Own {
            self.map = None;
            self.layers = None;
            let mut gfx = ctx.media.graphics.borrow_mut();
            self.renderer.clear(&mut gfx);
            self.env = None;
        }
        self.loaded = false;
        self.source = Source::Own;
    }

    /// `CMapLayers::OnRender` with `GetCurCamera()` = (`center`, `zoom`).
    fn render(&mut self, ctx: &mut Ctx<'_>, center: GVec2, zoom: f32) {
        let state = ctx.client.state();
        if self.online_only && state != ClientState::Online && state != ClientState::DemoPlayback {
            return;
        }
        let Some(env) = self.env.as_mut() else { return };
        env.cached_time = envelope_time(ctx, self.online_only);

        let c = ctx.config();
        self.params.entity_overlay_val = if self.render_type == RenderType::FullDesign {
            0
        } else {
            c.cl_overlay_entities
        };
        self.params.center = center;
        self.params.zoom = zoom;
        self.params.render_text = c.cl_text_entities != 0;
        self.params.debug_render_group_clips = c.dbg_render_group_clips != 0;
        self.params.debug_render_quad_clips = c.dbg_render_quad_clips != 0;
        self.params.debug_render_cluster_clips = c.dbg_render_cluster_clips != 0;
        self.params.debug_render_tile_clips = c.dbg_render_tile_clips != 0;
        let config = render_config(ctx);
        let gi = &ctx.gs.game_info;
        let masked = !gi.dont_mask_entities;
        let mod_type = entities_mod_type(gi);
        let Some(text) = ctx.media.text.as_ref() else {
            return;
        };
        let mut text = text.borrow_mut();
        let mut gfx = ctx.media.graphics.borrow_mut();
        let mut rm = RenderMap {
            graphics: &mut gfx,
            text: &mut text,
            config: &config,
        };
        let env = self.env.as_ref().unwrap();
        match self.source {
            Source::Own => {
                self.images.entities_masked = masked;
                self.images.entities_mod_type = mod_type;
                self.renderer
                    .render(&mut rm, &mut self.images, env, &self.params);
            }
            Source::Game => {
                let images = ctx.comps.map_images();
                images.entities_masked = masked;
                images.entities_mod_type = mod_type;
                self.renderer.render(&mut rm, images, env, &self.params);
            }
        }
    }

    /// `CMapLayers::OnStateChange`: only the layers of the game map are
    /// cleared.
    fn on_state_change(&mut self, ctx: &mut Ctx<'_>, new: ClientState) {
        if new < ClientState::Online && self.source == Source::Game {
            let mut gfx = ctx.media.graphics.borrow_mut();
            self.renderer.clear(&mut gfx);
            self.env = None;
        }
    }
}

/// `str_endswith(s, ".map")`.
fn ends_with_map(s: &str) -> bool {
    s.ends_with(".map")
}

/// `CBackground`.
pub struct Background {
    core: BackgroundLayers,
}

impl Default for Background {
    fn default() -> Self {
        Self::new()
    }
}

impl Background {
    /// `CBackground(RENDERTYPE_BACKGROUND_FORCE, true)`.
    pub fn new() -> Self {
        Background {
            core: BackgroundLayers::new(RenderType::BackgroundForce, true),
        }
    }

    /// `MapName()`.
    pub fn map_name(&self) -> &str {
        &self.core.map_name
    }

    /// `LoadBackground`.
    pub fn load_background(&mut self, ctx: &mut Ctx<'_>) {
        let core = &mut self.core;
        core.unload_own(ctx);

        let entities = ctx.config().cl_background_entities.clone();
        core.map_name = entities.clone();
        if !entities.is_empty() {
            let mut need_image_loading = false;

            let path = format!(
                "maps/{}{}",
                entities,
                if ends_with_map(&entities) { "" } else { ".map" }
            );
            if entities == CURRENT_MAP {
                if ctx.client.map_mut().is_loaded() {
                    core.source = Source::Game;
                    core.loaded = true;
                }
            } else if core.load_own_map(ctx, &entities, &path) {
                need_image_loading = true;
                core.loaded = true;
            }

            if core.loaded {
                if need_image_loading {
                    core.init_own_layers_and_images(ctx);
                }
                core.on_map_load_layers(ctx);
            }
        }
    }
}

impl Component for Background {
    crate::component_any!();

    fn on_init(&mut self, ctx: &mut Ctx<'_>) {
        let e = ctx.config().cl_background_entities.clone();
        if !e.is_empty() && e != CURRENT_MAP {
            self.load_background(ctx);
        }
    }

    fn on_map_load(&mut self, ctx: &mut Ctx<'_>) {
        let e = ctx.config().cl_background_entities.clone();
        if e == CURRENT_MAP || e != self.core.map_name {
            self.load_background(ctx);
        }
    }

    fn on_state_change(&mut self, ctx: &mut Ctx<'_>, new: ClientState, _old: ClientState) {
        self.core.on_state_change(ctx, new);
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        if !self.core.loaded {
            return;
        }

        let state = ctx.client.state();
        if state != ClientState::Online && state != ClientState::DemoPlayback {
            return;
        }

        if ctx.config().cl_overlay_entities != 100 {
            return;
        }

        let (center, zoom) = {
            let cam = ctx.comps.camera();
            (GVec2::new(cam.center.x, cam.center.y), cam.zoom)
        };
        self.core.render(ctx, center, zoom);
    }
}

pub const POS_START: i32 = 0;
pub const POS_DEMOS: i32 = 1;
pub const POS_NEWS: i32 = 2;
pub const POS_SETTINGS_LANGUAGE: i32 = 3;
pub const POS_SETTINGS_GENERAL: i32 = 4;
pub const POS_SETTINGS_PLAYER: i32 = 5;
pub const POS_SETTINGS_TEE: i32 = 6;
pub const POS_SETTINGS_APPEARANCE: i32 = 7;
pub const POS_SETTINGS_CONTROLS: i32 = 8;
pub const POS_SETTINGS_GRAPHICS: i32 = 9;
pub const POS_SETTINGS_SOUND: i32 = 10;
pub const POS_SETTINGS_DDNET: i32 = 11;
pub const POS_SETTINGS_ASSETS: i32 = 12;
pub const POS_SETTINGS_CREDITS: i32 = 13;
pub const POS_SETTINGS_RESERVED0: i32 = 14;
pub const POS_BROWSER_INTERNET: i32 = 15;
pub const POS_BROWSER_LAN: i32 = 16;
pub const POS_BROWSER_FAVORITES: i32 = 17;
pub const POS_BROWSER_CUSTOM0: i32 = 18;
pub const POS_BROWSER_CUSTOM4: i32 = 22;
pub const POS_RESERVED0: i32 = 23;
pub const POS_RESERVED2: i32 = 25;
pub const NUM_POS: usize = 26;

pub const POS_BROWSER_CUSTOM_NUM: i32 = (POS_BROWSER_CUSTOM4 - POS_BROWSER_CUSTOM0) + 1;
pub const POS_SETTINGS_RESERVED_NUM: i32 = 1;
pub const POS_RESERVED_NUM: i32 = (POS_RESERVED2 - POS_RESERVED0) + 1;

pub const PREDEFINED_THEMES_COUNT: usize = 3;

/// `GenerateMenuBackgroundPositions`.
pub fn generate_menu_background_positions() -> [GVec2; NUM_POS] {
    let mut p = [GVec2::new(0.0, 0.0); NUM_POS];
    let v = GVec2::new;
    p[POS_START as usize] = v(500.0, 500.0);
    p[POS_BROWSER_INTERNET as usize] = v(1000.0, 1000.0);
    p[POS_BROWSER_LAN as usize] = v(1100.0, 1000.0);
    p[POS_DEMOS as usize] = v(900.0, 100.0);
    p[POS_NEWS as usize] = v(500.0, 750.0);
    p[POS_BROWSER_FAVORITES as usize] = v(1250.0, 500.0);
    p[POS_SETTINGS_LANGUAGE as usize] = v(500.0, 1200.0);
    p[POS_SETTINGS_GENERAL as usize] = v(500.0, 1000.0);
    p[POS_SETTINGS_PLAYER as usize] = v(600.0, 1000.0);
    p[POS_SETTINGS_TEE as usize] = v(700.0, 1000.0);
    p[POS_SETTINGS_APPEARANCE as usize] = v(200.0, 1000.0);
    p[POS_SETTINGS_CONTROLS as usize] = v(800.0, 1000.0);
    p[POS_SETTINGS_GRAPHICS as usize] = v(900.0, 1000.0);
    p[POS_SETTINGS_SOUND as usize] = v(1000.0, 1000.0);
    p[POS_SETTINGS_DDNET as usize] = v(1200.0, 200.0);
    p[POS_SETTINGS_ASSETS as usize] = v(500.0, 500.0);
    p[POS_SETTINGS_CREDITS as usize] = v(1100.0, 1000.0);
    for i in 0..POS_BROWSER_CUSTOM_NUM {
        p[(POS_BROWSER_CUSTOM0 + i) as usize] =
            v(500.0 + (75.0 * i as f32), 650.0 - (75.0 * i as f32));
    }
    for i in 0..POS_SETTINGS_RESERVED_NUM {
        p[(POS_SETTINGS_RESERVED0 + i) as usize] = v(0.0, 0.0);
    }
    for i in 0..POS_RESERVED_NUM {
        p[(POS_RESERVED0 + i) as usize] = v(0.0, 0.0);
    }
    p
}

/// `CTheme`.
#[derive(Clone, Debug)]
pub struct Theme {
    pub name: String,
    pub has_day: bool,
    pub has_night: bool,
    pub icon_texture: TextureHandle,
}

impl Theme {
    fn new(name: &str, has_day: bool, has_night: bool) -> Self {
        Theme {
            name: name.to_string(),
            has_day,
            has_night,
            icon_texture: TextureHandle::default(),
        }
    }
}

/// `rotate(vec2, float)` (degrees, float math).
fn rotate(a: GVec2, angle: f32) -> GVec2 {
    let angle = angle * std::f32::consts::PI / 180.0;
    let s = angle.sin();
    let c = angle.cos();
    GVec2::new(c * a.x - s * a.y, s * a.x + c * a.y)
}

fn distance(a: GVec2, b: GVec2) -> f32 {
    let (dx, dy) = (a.x - b.x, a.y - b.y);
    (dx * dx + dy * dy).sqrt()
}

fn normalize(v: GVec2) -> GVec2 {
    let l = (v.x * v.x + v.y * v.y).sqrt();
    if l == 0.0 {
        return GVec2::new(0.0, 0.0);
    }
    let d = 1.0 / l;
    GVec2::new(v.x * d, v.y * d)
}

/// `CMenuBackground`.
pub struct MenuBackground {
    core: BackgroundLayers,
    theme_scan_start_time: i64,

    camera_center: GVec2,
    camera_zoom: f32,

    rotation_center: GVec2,
    positions: [GVec2; NUM_POS],
    current_position: i32,
    current_direction: GVec2,
    animation_start_pos: GVec2,
    changed_position: bool,
    move_time: f32,

    is_init: bool,
    loading: bool,

    themes: Vec<Theme>,
}

impl Default for MenuBackground {
    fn default() -> Self {
        Self::new()
    }
}

impl MenuBackground {
    /// `CMenuBackground()`: `CBackground(RENDERTYPE_FULL_DESIGN, false)`.
    pub fn new() -> Self {
        MenuBackground {
            core: BackgroundLayers::new(RenderType::FullDesign, false),
            theme_scan_start_time: 0,
            camera_center: GVec2::new(0.0, 0.0),
            camera_zoom: 1.0,
            rotation_center: GVec2::new(0.0, 0.0),
            positions: generate_menu_background_positions(),
            current_position: -1,
            current_direction: GVec2::new(1.0, 0.0),
            animation_start_pos: GVec2::new(0.0, 0.0),
            changed_position: false,
            move_time: 0.0,
            is_init: false,
            loading: false,
            themes: Vec::new(),
        }
    }

    /// `IsLoading`.
    pub fn is_loading(&self) -> bool {
        self.loading
    }

    /// `MapName()`.
    pub fn map_name(&self) -> &str {
        &self.core.map_name
    }

    /// `ResetPositions`.
    fn reset_positions(&mut self) {
        self.positions = generate_menu_background_positions();
    }

    /// `LoadThemeIcon`.
    fn load_theme_icon(
        ctx: &Ctx<'_>,
        gfx: &mut Option<&mut renet_graphics::Graphics>,
        theme: &mut Theme,
    ) {
        let icon_path = format!(
            "themes/{}.png",
            if theme.name.is_empty() {
                "none"
            } else {
                &theme.name
            }
        );
        theme.icon_texture = match gfx {
            Some(g) => g.load_texture(&icon_path, renet_engine::storage::TYPE_ALL, 0),
            None => ctx.media.graphics.borrow_mut().load_texture(
                &icon_path,
                renet_engine::storage::TYPE_ALL,
                0,
            ),
        };
        if theme.icon_texture.is_null_texture() {
            renet_client::logger::error(
                "menuthemes",
                &format!("failed to load theme icon '{icon_path}'"),
            );
        } else {
            renet_client::logger::trace("menuthemes", &format!("loaded theme icon '{icon_path}'"));
        }
    }

    /// `ThemeScan`.
    fn theme_scan(
        &mut self,
        ctx: &Ctx<'_>,
        gfx: &mut Option<&mut renet_graphics::Graphics>,
        name: &str,
        is_dir: bool,
    ) {
        let Some(stem) = name.strip_suffix(".map") else {
            return;
        };
        if is_dir {
            return;
        }
        let full_name = renet_console::cstr::copy_trunc_str(stem, 128);

        let mut is_day = false;
        let mut is_night = false;
        let theme_name = if let Some(t) = full_name.strip_suffix("_day") {
            is_day = true;
            renet_console::cstr::copy_trunc_str(t, 128)
        } else if let Some(t) = full_name.strip_suffix("_night") {
            is_night = true;
            renet_console::cstr::copy_trunc_str(t, 128)
        } else {
            full_name.clone()
        };

        // "none", "auto" and "rand" reserved, disallowed for maps
        if theme_name == "none" || theme_name == "auto" || theme_name == "rand" {
            return;
        }

        // try to edit an existing theme
        for theme in &mut self.themes {
            if theme.name == theme_name {
                if is_day {
                    theme.has_day = true;
                }
                if is_night {
                    theme.has_night = true;
                }
                return;
            }
        }

        // make new theme
        renet_client::logger::trace(
            "menuthemes",
            &format!("added theme '{theme_name}' from 'themes/{name}'"),
        );
        let mut theme = Theme::new(&theme_name, is_day, is_night);
        Self::load_theme_icon(ctx, gfx, &mut theme);
        self.themes.push(theme);

        // `RenderLoading(Localize("Loading menu themes"))` after 500 ms is
        // drawn by the menus once they are ported
        let _ = self.theme_scan_start_time;
    }

    /// `GetThemes`.
    pub fn get_themes(&mut self, ctx: &Ctx<'_>) -> &[Theme] {
        self.get_themes_gfx(ctx, None)
    }

    /// `GetThemes` while the UI holds the graphics (`gfx`).
    pub fn get_themes_gfx(
        &mut self,
        ctx: &Ctx<'_>,
        mut gfx: Option<&mut renet_graphics::Graphics>,
    ) -> &[Theme] {
        if self.themes.is_empty() {
            // not loaded yet
            // when adding more here, make sure to change the value of PREDEFINED_THEMES_COUNT too
            for (name, day, night) in [("", true, true), ("auto", true, true), ("rand", true, true)]
            {
                let mut t = Theme::new(name, day, night);
                Self::load_theme_icon(ctx, &mut gfx, &mut t);
                self.themes.push(t);
            }

            self.theme_scan_start_time = renet_net::time::time_get();
            let mut found: Vec<(String, bool)> = Vec::new();
            ctx.client.storage.list_directory(
                renet_engine::storage::TYPE_ALL,
                "themes",
                &mut |n, is_dir, _| {
                    found.push((n.to_string(), is_dir));
                    false
                },
            );
            for (n, is_dir) in found {
                self.theme_scan(ctx, &mut gfx, &n, is_dir);
            }

            self.themes[PREDEFINED_THEMES_COUNT..].sort_by(|a, b| a.name.cmp(&b.name));
        }
        &self.themes
    }

    /// `LoadMenuBackground(HasDayHint, HasNightHint)`.
    pub fn load_menu_background_hint(
        &mut self,
        ctx: &mut Ctx<'_>,
        has_day_hint: bool,
        has_night_hint: bool,
    ) {
        if !self.is_init {
            return;
        }

        self.core.unload_own(ctx);

        self.reset_positions();

        let menu_map_cfg = ctx.config().cl_menu_map.clone();
        self.core.map_name = menu_map_cfg.clone();

        if !menu_map_cfg.is_empty() {
            self.loading = true;

            let mut menu_map = menu_map_cfg.clone();
            if menu_map == "auto" {
                use crate::util::TimeSeason::*;
                menu_map = match crate::util::time_season() {
                    Spring | Easter => "heavens",
                    Summer => "jungle",
                    Autumn | Halloween => "autumn",
                    Winter | Xmas => "winter",
                    NewYear => "newyear",
                }
                .to_string();
            } else if menu_map == "rand" {
                // make sure to load themes
                let n = self.get_themes(ctx).len();
                if n > PREDEFINED_THEMES_COUNT {
                    let random_theme_index =
                        crate::rand::rand() % (n - PREDEFINED_THEMES_COUNT) as i32;
                    if (random_theme_index as usize) + PREDEFINED_THEMES_COUNT < n {
                        menu_map = self.themes
                            [random_theme_index as usize + PREDEFINED_THEMES_COUNT]
                            .name
                            .clone();
                    }
                }
            }

            let hour_of_the_day = {
                use chrono::Timelike;
                chrono::Local::now().hour() as i32
            };
            let is_daytime = (6..18).contains(&hour_of_the_day);

            if !self.core.loaded
                && ((has_day_hint && is_daytime) || (has_night_hint && !is_daytime))
            {
                let path = format!(
                    "themes/{}_{}.map",
                    menu_map,
                    if is_daytime { "day" } else { "night" }
                );
                if self.core.load_own_map(ctx, &menu_map, &path) {
                    self.core.loaded = true;
                }
            }

            if !self.core.loaded {
                let path = format!("themes/{menu_map}.map");
                if self.core.load_own_map(ctx, &menu_map, &path) {
                    self.core.loaded = true;
                }
            }

            if !self.core.loaded
                && ((has_day_hint && !is_daytime) || (has_night_hint && is_daytime))
            {
                let path = format!(
                    "themes/{}_{}.map",
                    menu_map,
                    if is_daytime { "night" } else { "day" }
                );
                if self.core.load_own_map(ctx, &menu_map, &path) {
                    self.core.loaded = true;
                }
            }

            if self.core.loaded {
                self.core.init_own_layers_and_images(ctx);
                self.core.on_map_load_layers(ctx);

                // look for custom positions
                if let (Some(map), Some(layers)) =
                    (self.core.map.as_mut(), self.core.layers.as_ref())
                    && let Some(game_layer) = layers.game_layer(map)
                    && let Some(tiles) = map.data(game_layer.data)
                {
                    let tiles = tiles.to_vec();
                    let tile = |i: usize| -> (u8, u8) {
                        let b = i * 4;
                        (
                            tiles.get(b).copied().unwrap_or(0),
                            tiles.get(b + 2).copied().unwrap_or(0),
                        )
                    };
                    for y in 0..game_layer.height {
                        let mut x = 0;
                        while x < game_layer.width {
                            let (index, skip) = tile((y * game_layer.width + x) as usize);
                            let index = index as i32;
                            if (TILE_TIME_CHECKPOINT_FIRST..=TILE_TIME_CHECKPOINT_LAST)
                                .contains(&index)
                            {
                                // std::clamp(..., 0, NUM_POS): NUM_POS itself is out of range
                                let array_index = (index - TILE_TIME_CHECKPOINT_FIRST)
                                    .clamp(0, NUM_POS as i32)
                                    as usize;
                                if array_index < NUM_POS {
                                    self.positions[array_index] =
                                        GVec2::new(x as f32 * 32.0 + 16.0, y as f32 * 32.0 + 16.0);
                                }
                            }

                            x += skip as i32;
                            x += 1;
                        }
                    }
                }
            }
            self.loading = false;
        }
    }

    /// `LoadMenuBackground()`.
    pub fn load_menu_background(&mut self, ctx: &mut Ctx<'_>) {
        self.load_menu_background_hint(ctx, true, true);
    }

    /// `Render`: `false` without a menu map.
    pub fn render(&mut self, ctx: &mut Ctx<'_>) -> bool {
        if !self.core.loaded {
            return false;
        }

        self.camera_zoom = 0.7;

        let cfg = ctx.config();
        let rotation_radius = cfg.cl_rotation_radius as f32;
        let rotation_speed = cfg.cl_rotation_speed as f32;
        let camera_speed = cfg.cl_camera_speed as f32;
        let frame_time = ctx.client.render_frame_time().clamp(0.0, 0.1);

        let dist_to_center = distance(self.camera_center, self.rotation_center);
        if !self.changed_position && (dist_to_center - rotation_radius).abs() <= 0.5 {
            // do little rotation
            let rot_per_tick = 360.0 / rotation_speed * frame_time;
            self.current_direction = rotate(self.current_direction, rot_per_tick);
            self.camera_center = GVec2::new(
                self.rotation_center.x + self.current_direction.x * rotation_radius,
                self.rotation_center.y + self.current_direction.y * rotation_radius,
            );
        } else {
            // positions for the animation
            let dir_to_center = if dist_to_center > 0.5 {
                normalize(GVec2::new(
                    self.animation_start_pos.x - self.rotation_center.x,
                    self.animation_start_pos.y - self.rotation_center.y,
                ))
            } else {
                GVec2::new(1.0, 0.0)
            };
            let target_pos = GVec2::new(
                self.rotation_center.x + dir_to_center.x * rotation_radius,
                self.rotation_center.y + dir_to_center.y * rotation_radius,
            );
            let dist = distance(self.animation_start_pos, target_pos);
            self.current_direction = if dist > 0.001 {
                normalize(GVec2::new(
                    self.animation_start_pos.x - target_pos.x,
                    self.animation_start_pos.y - target_pos.y,
                ))
            } else {
                GVec2::new(1.0, 0.0)
            };

            // move time
            self.move_time += frame_time * camera_speed / 10.0;
            let x_val = (1.0 - self.move_time).powf(7.0);

            self.camera_center = GVec2::new(
                target_pos.x + self.current_direction.x * (x_val * dist),
                target_pos.y + self.current_direction.y * (x_val * dist),
            );
            if self.current_position < 0 {
                self.animation_start_pos = self.camera_center;
                self.move_time = 0.0;
            }

            self.changed_position = false;
        }

        let (center, zoom) = (self.camera_center, self.camera_zoom);
        self.core.render(ctx, center, zoom);

        self.current_position = -1;

        true
    }

    /// `ChangePosition`.
    pub fn change_position(&mut self, position_number: i32) {
        if position_number != self.current_position {
            if (POS_START..NUM_POS as i32).contains(&position_number) {
                self.current_position = position_number;
            } else {
                self.current_position = POS_START;
            }

            self.changed_position = true;
        }
        self.animation_start_pos = self.camera_center;
        self.rotation_center =
            self.positions[self.current_position.clamp(0, NUM_POS as i32 - 1) as usize];
        self.move_time = 0.0;
    }
}

impl Component for MenuBackground {
    crate::component_any!();

    fn on_init(&mut self, ctx: &mut Ctx<'_>) {
        self.is_init = true;

        if !ctx.config().cl_menu_map.is_empty() {
            self.load_menu_background(ctx);
        }

        // m_Camera.m_ZoomSet = false; m_Camera.m_ZoomSmoothingTarget = 0;
    }

    fn on_state_change(&mut self, ctx: &mut Ctx<'_>, new: ClientState, _old: ClientState) {
        self.core.on_state_change(ctx, new);
    }
}
