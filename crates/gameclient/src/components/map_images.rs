//! `CMapImages` (game/client/components/mapimages.cpp): the map's image
//! textures, the entities textures (per mod type, masked or not), the
//! speedup arrow, the tune colour map and the number overlays.

use renet_graphics::{Graphics, TEXLOAD_NO_2D_TEXTURE, TextureHandle};
use renet_image::{ImageFormat, ImageInfo};
use renet_map::map::Map;
use renet_map::mapitems::*;
use renet_render::interfaces::{MapImageEntityLayerType, MapImages as MapImagesApi};
use renet_text::TextRender;

use crate::component::{Component, Ctx};
use crate::localization::localize;

const TYPE_ALL: i32 = -1;
/// `normalized_golden_angle` (base/math.h).
const NORMALIZED_GOLDEN_ANGLE: f32 = 137.50776 / 360.0;

/// `EMapImageModType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum ModType {
    Ddnet = 0,
    Ddrace,
    Race,
    Blockworlds,
    Fng,
    Vanilla,
    Fddrace,
}
const MOD_TYPE_COUNT: usize = 7;
/// `gs_apModEntitiesNames`.
const MOD_ENTITIES_NAMES: [&str; MOD_TYPE_COUNT] = [
    "ddnet",
    "ddrace",
    "race",
    "blockworlds",
    "fng",
    "vanilla",
    "f-ddrace",
];
const ENTITY_LAYER_TYPE_COUNT: usize = 2;

/// `CMapImages`.
pub struct MapImages {
    /// `m_Count`.
    pub count: i32,
    textures: Vec<TextureHandle>,
    entities_is_loaded: [bool; MOD_TYPE_COUNT * 2],
    entities_textures: [[TextureHandle; ENTITY_LAYER_TYPE_COUNT]; MOD_TYPE_COUNT * 2],
    speedup_arrow_is_loaded: bool,
    speedup_arrow_texture: TextureHandle,
    tune_colors_is_loaded: bool,
    tune_color_map_texture: TextureHandle,
    overlay_bottom: TextureHandle,
    overlay_top: TextureHandle,
    overlay_center: TextureHandle,
    entities_path: String,
    texture_scale: i32,
    /// `GameClient()->m_GameInfo` values `GetEntities` reads, refreshed by
    /// the map layers before every render.
    pub entities_masked: bool,
    pub entities_mod_type: ModType,
}

impl Default for MapImages {
    fn default() -> Self {
        MapImages {
            count: 0,
            textures: vec![TextureHandle::default(); MAX_MAPIMAGES as usize],
            entities_is_loaded: [false; MOD_TYPE_COUNT * 2],
            entities_textures: [[TextureHandle::default(); ENTITY_LAYER_TYPE_COUNT];
                MOD_TYPE_COUNT * 2],
            speedup_arrow_is_loaded: false,
            speedup_arrow_texture: TextureHandle::default(),
            tune_colors_is_loaded: false,
            tune_color_map_texture: TextureHandle::default(),
            overlay_bottom: TextureHandle::default(),
            overlay_top: TextureHandle::default(),
            overlay_center: TextureHandle::default(),
            entities_path: "editor/entities_clear".to_owned(),
            texture_scale: 100,
            entities_masked: true,
            entities_mod_type: ModType::Ddnet,
        }
    }
}

/// `GetEntitiesModType`.
pub fn entities_mod_type(gi: &crate::state::GameInfo) -> ModType {
    if gi.entities_fddrace {
        ModType::Fddrace
    } else if gi.entities_ddnet {
        ModType::Ddnet
    } else if gi.entities_ddrace {
        ModType::Ddrace
    } else if gi.entities_race {
        ModType::Race
    } else if gi.entities_bw {
        ModType::Blockworlds
    } else if gi.entities_fng {
        ModType::Fng
    } else if gi.entities_vanilla {
        ModType::Vanilla
    } else {
        ModType::Ddnet
    }
}

/// `IsValidTile`.
fn is_valid_tile(layer_type: usize, masked: bool, mod_type: ModType, tile: i32) -> bool {
    if tile == TILE_AIR {
        return false;
    }
    if !masked {
        return true;
    }
    match mod_type {
        ModType::Ddnet | ModType::Ddrace => {
            if mod_type == ModType::Ddnet || tile != TILE_SPEED_BOOST_OLD {
                if layer_type == MapImageEntityLayerType::AllExceptSwitch as usize
                    && !is_valid_game_tile(tile)
                    && !is_valid_front_tile(tile)
                    && !is_valid_speedup_tile(tile)
                    && !is_valid_tele_tile(tile)
                    && !is_valid_tune_tile(tile)
                {
                    return false;
                } else if layer_type == MapImageEntityLayerType::Switch as usize
                    && !is_valid_switch_tile(tile)
                {
                    return false;
                }
            }
        }
        ModType::Race | ModType::Fng | ModType::Vanilla if is_credits_tile(tile) => return false,
        _ => {}
    }
    true
}

impl MapImages {
    fn unload(&mut self, gfx: &mut Graphics) {
        for i in 0..self.count.max(0) as usize {
            gfx.unload_texture(&mut self.textures[i]);
        }
    }

    /// `OnMapLoadImpl` (also `LoadBackground` for the menu map).
    pub fn load_map(
        &mut self,
        gfx: &mut Graphics,
        layers: &renet_map::layers::Layers,
        map: &mut Map,
        sixup: bool,
    ) -> bool {
        self.unload(gfx);
        let (start, num) = map.get_type(MAPITEMTYPE_IMAGE);
        self.count = num.clamp(0, MAX_MAPIMAGES as i32);

        // 0: nothing, 1 (flag): tile layer, 2 (flag): quad layer
        let mut used = [0u8; MAX_MAPIMAGES as usize];
        for g in 0..layers.num_groups() {
            let group = layers.group(map, g);
            for l in 0..group.num_layers {
                let layer_index = group.start_layer + l;
                if layer_index < 0 || layer_index >= layers.num_layers() {
                    continue;
                }
                let item = layers.layer_item_index(layer_index);
                let layer: MapItemLayer = map.item_as(item);
                if layer.type_ == LAYERTYPE_TILES {
                    let t: MapItemLayerTilemap = map.item_as(item);
                    if t.image >= 0 && t.image < self.count {
                        used[t.image as usize] |= 1;
                    }
                } else if layer.type_ == LAYERTYPE_QUADS {
                    let q: MapItemLayerQuads = map.item_as(item);
                    if q.image >= 0 && q.image < self.count {
                        used[q.image as usize] |= 2;
                    }
                }
            }
        }

        let mut show_warning = false;
        for i in 0..self.count as usize {
            if used[i] == 0 {
                continue;
            }
            let load_flag = (if used[i] & 1 != 0 {
                gfx.texture_load_flags()
            } else {
                0
            }) | if used[i] & 2 != 0 {
                0
            } else if gfx.has_texture_arrays_support() {
                TEXLOAD_NO_2D_TEXTURE
            } else {
                0
            };
            let img: MapItemImageV2 = map.item_as(start + i as i32);
            let name = map.data_string(img.image_name).map(str::to_owned);
            let name = match name {
                Some(n) if !n.is_empty() => n,
                _ => {
                    if img.external != 0 {
                        log::error!(target: "mapimages", "Failed to load map image {i}: failed to load name.");
                        show_warning = true;
                        continue;
                    }
                    "(error)".to_owned()
                }
            };
            if img.version > 1 && img.must_be_1 != 1 {
                log::error!(target: "mapimages", "Failed to load map image {i} '{name}': invalid map image type.");
                show_warning = true;
                continue;
            }
            if img.external != 0 {
                let translated = sixup
                    && matches!(
                        name.as_str(),
                        "grass_doodads"
                            | "grass_main"
                            | "winter_main"
                            | "generic_shadows"
                            | "generic_unhookable"
                            | "easter"
                    );
                let path = format!("mapres/{name}{}.png", if translated { "_0.7" } else { "" });
                self.textures[i] = gfx.load_texture(&path, TYPE_ALL, load_flag);
            } else {
                if img.width <= 0 || img.height <= 0 {
                    log::error!(target: "mapimages", "Failed to load map image {i} '{name}': invalid image dimensions.");
                    show_warning = true;
                    continue;
                }
                let (w, h) = (img.width as usize, img.height as usize);
                let size = w * h * 4;
                let data = map.data(img.image_data).map(|d| d.to_vec());
                match data {
                    Some(d) if map.data_size(img.image_data) as usize >= size => {
                        let image = ImageInfo {
                            width: w,
                            height: h,
                            format: ImageFormat::Rgba,
                            data: d[..size].to_vec(),
                        };
                        let tex_name = format!("embedded: {name}");
                        self.textures[i] = gfx.load_texture_raw(&image, load_flag, Some(&tex_name));
                        map.unload_data(img.image_data);
                    }
                    _ => {
                        map.unload_data(img.image_data);
                        log::error!(target: "mapimages", "Failed to load map image {i}: failed to load data.");
                        show_warning = true;
                        continue;
                    }
                }
            }
            map.unload_data(img.image_name);
            show_warning = show_warning || self.textures[i].is_null_texture();
        }
        show_warning
    }

    /// `SetTextureScale`.
    pub fn set_texture_scale(&mut self, gfx: &mut Graphics, text: Option<&TextRender>, scale: i32) {
        if self.texture_scale == scale {
            return;
        }
        self.texture_scale = scale;
        if self.overlay_center.is_valid() {
            gfx.unload_texture(&mut self.overlay_bottom);
            gfx.unload_texture(&mut self.overlay_top);
            gfx.unload_texture(&mut self.overlay_center);
            if let Some(text) = text {
                self.init_overlay_textures(gfx, text);
            }
        }
    }

    /// `ChangeEntitiesPath`.
    pub fn change_entities_path(&mut self, gfx: &mut Graphics, path: &str) {
        self.entities_path = if path == "default" {
            "editor/entities_clear".to_owned()
        } else {
            format!("assets/entities/{path}")
        };
        for m in 0..MOD_TYPE_COUNT * 2 {
            if self.entities_is_loaded[m] {
                for l in 0..ENTITY_LAYER_TYPE_COUNT {
                    gfx.unload_texture(&mut self.entities_textures[m][l]);
                }
                self.entities_is_loaded[m] = false;
            }
        }
    }

    /// `UploadEntityLayerText`.
    fn upload_entity_layer_text(
        gfx: &mut Graphics,
        text: &TextRender,
        texture_size: i32,
        max_width: i32,
        y_offset: i32,
    ) -> TextureHandle {
        let mut image = ImageInfo::new(1024, 1024, ImageFormat::Rgba);
        Self::update_entity_layer_text(text, &mut image, texture_size, max_width, y_offset, 0, -1);
        Self::update_entity_layer_text(text, &mut image, texture_size, max_width, y_offset, 1, -1);
        Self::update_entity_layer_text(text, &mut image, texture_size, max_width, y_offset, 2, 255);
        let flags = gfx.texture_load_flags() | TEXLOAD_NO_2D_TEXTURE;
        gfx.load_texture_raw_move(image, flags, None)
    }

    /// `UpdateEntityLayerText`.
    fn update_entity_layer_text(
        text: &TextRender,
        image: &mut ImageInfo,
        texture_size: i32,
        max_width: i32,
        mut y_offset: i32,
        numbers_power: i32,
        mut max_number: i32,
    ) {
        let digits = (numbers_power + 1) as usize;
        let mut current = 10f64.powi(numbers_power) as i32;
        if max_number == -1 {
            max_number = current * 10 - 1;
        }
        let buf = current.to_string();
        let suitable = text.adjust_font_size(&buf, digits, texture_size, max_width);
        let universal = (suitable as f32 * 0.92) as i32;
        y_offset += (texture_size - universal) / 2;
        while current <= max_number {
            let buf = current.to_string();
            let x = ((current % 16) * 64) as f32;
            let y = ((current / 16) * 64) as f32;
            let approx = text.calculate_text_width(&buf, digits, 0, universal);
            let x_off = (max_width - approx.clamp(0, max_width)) / 2;
            let (iw, ih) = (image.width as i32, image.height as i32);
            text.upload_entity_layer_text(
                image,
                (iw / 16) - x_off,
                (ih / 16) - y_offset,
                &buf,
                digits,
                x + x_off as f32,
                y + y_offset as f32,
                universal,
            );
            current += 1;
        }
    }

    /// `InitOverlayTextures`.
    pub fn init_overlay_textures(&mut self, gfx: &mut Graphics, text: &TextRender) {
        let texture_size = (64 * self.texture_scale / 100).clamp(2, 64);
        let to_center = ((64 - texture_size) / 2) as f32 + texture_size as f32 * 0.1;
        let to_center = to_center as i32;
        if !self.overlay_bottom.is_valid() {
            self.overlay_bottom =
                Self::upload_entity_layer_text(gfx, text, texture_size / 2, 64, 32 + to_center / 2);
        }
        if !self.overlay_top.is_valid() {
            self.overlay_top =
                Self::upload_entity_layer_text(gfx, text, texture_size / 2, 64, to_center / 2);
        }
        if !self.overlay_center.is_valid() {
            self.overlay_center =
                Self::upload_entity_layer_text(gfx, text, texture_size, 64, to_center);
        }
    }
}

impl MapImagesApi for MapImages {
    fn get(&self, index: i32) -> TextureHandle {
        self.textures[index as usize]
    }
    fn num(&self) -> i32 {
        self.count
    }

    fn get_entities(
        &mut self,
        gfx: &mut Graphics,
        layer_type: MapImageEntityLayerType,
    ) -> TextureHandle {
        let masked = self.entities_masked;
        let mod_type = self.entities_mod_type;
        let slot = mod_type as usize * 2 + masked as usize;
        if !self.entities_is_loaded[slot] {
            self.entities_is_loaded[slot] = true;
            let flags = if gfx.has_texture_arrays_support() {
                gfx.texture_load_flags() | TEXLOAD_NO_2D_TEXTURE
            } else {
                0
            };
            let name = MOD_ENTITIES_NAMES[mod_type as usize];
            let mut path = format!("{}/{name}.png", self.entities_path);
            let mut img = gfx.load_png(&path, TYPE_ALL);
            if img.is_none() && mod_type == ModType::Ddnet {
                path = format!("{}.png", self.entities_path);
                img = gfx.load_png(&path, TYPE_ALL);
            }
            if img.is_none() {
                path = format!("editor/entities_clear/{name}.png");
                img = gfx.load_png(&path, TYPE_ALL);
            }
            if let Some(mut img) = img {
                let mut build = ImageInfo::new(img.width, img.height, img.format);
                let cw = img.width / 16;
                let ch = img.height / 16;
                let tune_x = (TILE_TUNE % 16) as usize * cw;
                let tune_y = (TILE_TUNE / 16) as usize * ch;
                renet_image::manipulation::convert_to_grayscale_rect(
                    &mut img, tune_x, tune_y, cw, ch,
                );
                for lt in 0..ENTITY_LAYER_TYPE_COUNT {
                    debug_assert!(
                        !self.entities_textures[slot][lt].is_valid(),
                        "entities texture already loaded when it should not be"
                    );
                    build.data.fill(0);
                    for i in 0..256 {
                        let mut tile = i;
                        if is_valid_tile(lt, masked, mod_type, tile) {
                            if lt == MapImageEntityLayerType::Switch as usize
                                && tile == TILE_SWITCHTIMEDOPEN
                            {
                                tile = 8;
                            }
                            let ox = (tile % 16) as usize * cw;
                            let oy = (tile / 16) as usize * ch;
                            build.copy_rect_from(&img, ox, oy, cw, ch, ox, oy);
                        }
                    }
                    self.entities_textures[slot][lt] =
                        gfx.load_texture_raw(&build, flags, Some(&path));
                }
                if gfx.has_texture_arrays_support() {
                    let mut tune = ImageInfo::new(img.width, img.height, img.format);
                    for tile in 1..256usize {
                        let sx = cw * (tile % 16);
                        let sy = ch * (tile / 16);
                        tune.copy_rect_from(&img, tune_x, tune_y, cw, ch, sx, sy);
                        let hue = ((tile - 1) as f32 * NORMALIZED_GOLDEN_ANGLE) % 1.0;
                        renet_image::manipulation::colorize_with_hue_rect(
                            &mut tune, hue, 0.75, sx, sy, cw, ch,
                        );
                    }
                    self.tune_color_map_texture = gfx.load_texture_raw_move(tune, flags, None);
                    self.tune_colors_is_loaded = true;
                }
            }
        }
        self.entities_textures[slot][layer_type as usize]
    }

    fn get_speedup_arrow(&mut self, gfx: &mut Graphics) -> TextureHandle {
        if !self.speedup_arrow_is_loaded {
            let flags = gfx.texture_load_flags() | TEXLOAD_NO_2D_TEXTURE;
            self.speedup_arrow_texture =
                gfx.load_texture("editor/speed_arrow_array.png", TYPE_ALL, flags);
            self.speedup_arrow_is_loaded = true;
        }
        self.speedup_arrow_texture
    }

    fn get_tune_colors(&mut self, gfx: &mut Graphics) -> TextureHandle {
        if gfx.has_texture_arrays_support() {
            if !self.tune_colors_is_loaded {
                self.get_entities(gfx, MapImageEntityLayerType::AllExceptSwitch);
                assert!(
                    self.tune_colors_is_loaded,
                    "Entities did not load the tune color map"
                );
            }
            self.tune_color_map_texture
        } else {
            self.get_entities(gfx, MapImageEntityLayerType::AllExceptSwitch)
        }
    }

    fn get_overlay_bottom(&mut self, _gfx: &mut Graphics) -> TextureHandle {
        self.overlay_bottom
    }
    fn get_overlay_top(&mut self, _gfx: &mut Graphics) -> TextureHandle {
        self.overlay_top
    }
    fn get_overlay_center(&mut self, _gfx: &mut Graphics) -> TextureHandle {
        self.overlay_center
    }
}

impl Component for MapImages {
    crate::component_any!();

    fn on_init(&mut self, ctx: &mut Ctx<'_>) {
        self.texture_scale = ctx.config().cl_text_entities_size;
        if let Some(text) = &ctx.media.text {
            let mut gfx = ctx.media.graphics.borrow_mut();
            self.init_overlay_textures(&mut gfx, &text.borrow());
        }
        let assets = ctx.config().cl_assets_entities.clone();
        self.entities_path = if assets == "default" {
            "editor/entities_clear".to_owned()
        } else {
            format!("assets/entities/{assets}")
        };
    }

    fn on_map_load(&mut self, ctx: &mut Ctx<'_>) {
        let sixup = ctx.client.is_sixup();
        let Some(layers) = ctx.gs.layers.as_ref() else {
            return;
        };
        let Some(map) = ctx.client.map_mut().get_mut() else {
            return;
        };
        let mut gfx = ctx.media.graphics.borrow_mut();
        if self.load_map(&mut gfx, layers, map, sixup) {
            ctx.client.add_warning(renet_client::Warning::new(
                "",
                &localize(
                    "Some map images could not be loaded. Check the local console for details.",
                ),
            ));
        }
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        // cl_text_entities_size chain (the console chain runs in the
        // console; the scale is applied before the next render instead)
        let scale = ctx.config().cl_text_entities_size;
        if scale != self.texture_scale {
            let text = ctx.media.text.as_ref().map(|t| t.borrow());
            let mut gfx = ctx.media.graphics.borrow_mut();
            self.set_texture_scale(&mut gfx, text.as_deref(), scale);
        }
    }
}
