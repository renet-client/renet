//! Ports of `tile_art.cpp` (`CEditorMap::AddTileArt`, `TileArtCheckColors`,
//! `CallbackAddTileArt`), `quad_art.{h,cpp}` (`CQuadArt`,
//! `CEditorMap::AddQuadArt`, `CallbackAddQuadArt`, `PopupQuadArt`) and the
//! `CEditorActionTileArt` / `CEditorActionQuadArt` history actions.

use std::collections::BTreeSet;
use std::rc::Rc;

use renet_engine::storage::TYPE_ALL;
use renet_graphics::ColorRgba;
use renet_image::{ImageFormat, ImageInfo};
use renet_map::mapitems::{LAYERFLAG_DETAIL, Quad};
use renet_map::math::{IVec2, IVec4, f2fx};
use renet_text::TEXTALIGN_MC;
use renet_ui::{BUTTONFLAG_LEFT, PopupMenuProperties, PopupResult, UiCtx, UiRect};

use crate::editor::{
    Editor, POPEVENT_QUAD_ART_BIG_IMAGE, POPEVENT_TILE_ART_BIG_IMAGE,
    POPEVENT_TILE_ART_MANY_COLORS, POPEVENT_TILE_ART_TOO_MANY_COLORS,
};
use crate::file_browser::{fs_filename, split_file_extension};
use crate::history::{EditorAction, HistoryType};
use crate::mapitems::image::EditorImage;
use crate::mapitems::layer::{Layer, i2fx, str_copy_sized};
use crate::mapitems::layer_group::GroupRef;
use crate::mapitems::map::EditorMap;
use crate::popups::sid;
use crate::props::{PropIds, PropType, Property};

thread_local! {
    /// `s_aIds` of `PopupQuadArt`.
    static QUAD_ART_PROP_IDS: PropIds = PropIds::new(4);
}

const NUM_TILES_ROW: usize = 16;
const NUM_TILES_COLUMN: usize = 16;
const NUM_TILES: usize = NUM_TILES_ROW * NUM_TILES_COLUMN;
const TILE_SIZE: usize = 64;

/// A color as a totally ordered key (`operator<` of `tile_art.cpp`): the
/// channels are non-negative, so their bits order like their values.
fn color_key(c: ColorRgba) -> [u32; 4] {
    [c.r.to_bits(), c.g.to_bits(), c.b.to_bits(), c.a.to_bits()]
}

/// `GetUniqueColors`.
fn get_unique_colors(image: &ImageInfo) -> Vec<ColorRgba> {
    let mut color_set = BTreeSet::new();
    let mut unique_colors = Vec::new();
    for x in 0..image.width {
        for y in 0..image.height {
            let color = image.pixel_color(x, y);
            if color.a > 0.0 && color_set.insert(color_key(color)) {
                unique_colors.push(color);
            }
        }
    }
    unique_colors.sort_by_key(|c| color_key(*c));
    unique_colors
}

type ColorGroup = [ColorRgba; NUM_TILES];

/// `GetColorIndex`.
fn get_color_index(color_group: &ColorGroup, color: ColorRgba) -> u8 {
    color_group
        .iter()
        .position(|c| *c == color)
        .map_or(0, |i| i as u8)
}

/// `GroupColors`.
fn group_colors(colors: &[ColorRgba]) -> Vec<ColorGroup> {
    let mut groups = Vec::new();
    let mut i = 0;
    while i < colors.len() {
        let mut group = [ColorRgba::new(0.0, 0.0, 0.0, 0.0); NUM_TILES];
        let n = (NUM_TILES - 1).min(colors.len() - i);
        group[1..1 + n].copy_from_slice(&colors[i..i + n]);
        groups.push(group);
        i += NUM_TILES - 1;
    }
    groups
}

/// `ColorGroupToImage`.
fn color_group_to_image(color_group: &ColorGroup) -> ImageInfo {
    let mut image = ImageInfo {
        width: NUM_TILES_ROW * TILE_SIZE,
        height: NUM_TILES_COLUMN * TILE_SIZE,
        format: ImageFormat::Rgba,
        data: Vec::new(),
    };
    image.data = vec![0; image.width * image.height * 4];

    for y in 0..NUM_TILES_COLUMN {
        for x in 0..NUM_TILES_ROW {
            let color = color_group[x + NUM_TILES_ROW * y];
            // `SetColorTile`
            for i in 0..TILE_SIZE {
                for j in 0..TILE_SIZE {
                    image.set_pixel_color(x * TILE_SIZE + i, y * TILE_SIZE + j, color);
                }
            }
        }
    }
    image
}

impl EditorMap {
    /// `CEditorMap::AddTileArt`. Returns the `SortImages` index map and the
    /// image count before the art, for the history.
    pub(crate) fn add_tile_art(&mut self, image: ImageInfo, filename: &str) -> (i32, Vec<i32>) {
        let tile_art_filename = split_file_extension(fs_filename(filename)).to_string();

        let group = self.new_group();
        group.borrow_mut().name = str_copy_sized(&tile_art_filename, 12);

        let image_count = self.images.len() as i32;

        let unique_colors = get_unique_colors(&image);
        let color_groups = group_colors(&unique_colors);
        for (i, color_group) in color_groups.iter().enumerate() {
            let name = str_copy_sized(&format!("{} {}", tile_art_filename, i + 1), 512);
            let color_image = color_group_to_image(color_group);

            // `ImageInfoToEditorImage`
            let mut editor_image = EditorImage::new(&self.shared);
            editor_image.assign(color_image);
            if let Some(mut g) = self.env().graphics() {
                let flags = g.texture_load_flags();
                editor_image.texture =
                    g.load_texture_raw(&editor_image.image_info(), flags, Some(&name));
            }
            editor_image.external = 0;
            editor_image.name = name.clone();
            self.images.push(editor_image.into_ref());

            // `AddLayerWithImage`
            let mut layer = Layer::new_tiles(&self.shared, image.width as i32, image.height as i32);
            layer.name = str_copy_sized(&name, 12);
            {
                let t = layer.tiles_mut().unwrap();
                t.image = self.images.len() as i32 - 1;

                // `SetTilelayerIndices`
                for x in 0..t.width {
                    for y in 0..t.height {
                        let w = t.width;
                        t.tiles[(x + y * w) as usize].index =
                            get_color_index(color_group, image.pixel_color(x as usize, y as usize));
                    }
                }
            }
            group.borrow_mut().add_layer(layer.into_ref());
        }
        let index_map = self.sort_images();

        self.on_modify();
        (image_count, index_map)
    }
}

/// `CEditorActionTileArt`.
pub struct ActionTileArt {
    previous_image_count: i32,
    filename: String,
    image_index_map: Vec<i32>,
}

impl EditorAction for ActionTileArt {
    fn undo(&mut self, ed: &mut Editor) {
        let map = ed.map_mut();
        // Delete added group
        map.groups.pop();

        // Delete added images
        // Images are sorted when appending, so we need to revert sorting before deleting the images
        if !self.image_index_map.is_empty() {
            let mut reverse_index_map = vec![0i32; self.image_index_map.len()];
            for (k, &v) in self.image_index_map.iter().enumerate() {
                reverse_index_map[v as usize] = k as i32;
            }
            let mut reverted = map.images.clone();
            for (k, &v) in reverse_index_map.iter().enumerate() {
                reverted[v as usize] = map.images[k].clone();
            }
            map.images = reverted;

            map.modify_image_index(&mut |index: &mut i32| {
                if *index >= 0 {
                    *index = reverse_index_map[*index as usize];
                }
            });
        }

        map.images
            .truncate(self.previous_image_count.max(0) as usize);
    }

    fn redo(&mut self, ed: &mut Editor) {
        let image = ed
            .env
            .graphics()
            .and_then(|mut g| g.load_png(&self.filename, TYPE_ALL));
        let Some(image) = image else {
            ed.pending_file_dialog_errors.push(format!(
                "Failed to load image from file '{}'.",
                self.filename
            ));
            return;
        };
        let filename = self.filename.clone();
        ed.map_mut().add_tile_art(image, &filename);
    }

    fn display_text(&self) -> &str {
        "Add tile art"
    }
}

/// `CQuadArtParameters`.
#[derive(Clone, Debug, Default)]
pub struct QuadArtParameters {
    pub image_pixel_size: i32,
    pub quad_pixel_size: i32,
    pub centralize: bool,
    pub optimize: bool,
    /// `char m_aFilename[IO_MAX_PATH_LENGTH]`.
    pub filename: String,
}

/// `CQuadArt`.
struct QuadArt {
    parameters: QuadArtParameters,
    img: ImageInfo,
    visited_pixels: Vec<bool>,
}

impl QuadArt {
    fn new(parameters: QuadArtParameters, img: ImageInfo) -> Self {
        let n = img.width * img.height;
        QuadArt {
            parameters,
            img,
            visited_pixels: vec![false; n],
        }
    }

    /// `GetOptimizedQuadSize`.
    fn get_optimized_quad_size(&mut self, pixel: ColorRgba, pos: IVec2) -> IVec2 {
        let mut optimized_size = IVec2::new(0, 0);
        let mut size = IVec2::new(0, 0);
        let img_pixel_size = self.parameters.image_pixel_size;

        while self.is_pixel_optimizable(IVec2::new(pos.x + size.x, pos.y + size.y), pixel) {
            while self.is_pixel_optimizable(IVec2::new(pos.x + size.x, pos.y + size.y), pixel)
                && (optimized_size.y == 0 || size.y < optimized_size.y)
            {
                size.y += img_pixel_size;
            }

            if optimized_size.y == 0 || size.y < optimized_size.y {
                optimized_size.y = size.y;
            }

            size.y = 0;
            size.x += img_pixel_size;
            optimized_size.x = size.x;
        }

        self.mark_pixel_as_visited(pos, optimized_size);
        IVec2::new(
            optimized_size.x / img_pixel_size,
            optimized_size.y / img_pixel_size,
        )
    }

    /// `GetPixelClamped`.
    fn get_pixel_clamped(&self, pos: IVec2) -> ColorRgba {
        // `std::clamp<size_t>`: a negative coordinate wraps to a huge value
        let clamp = |v: i32, len: usize| (v as isize as usize).min(len - 1);
        self.img
            .pixel_color(clamp(pos.x, self.img.width), clamp(pos.y, self.img.height))
    }

    /// `IsPixelOptimizable`.
    fn is_pixel_optimizable(&self, pos: IVec2, pixel: ColorRgba) -> bool {
        if pos.x >= self.img.width as i32 || pos.y >= self.img.height as i32 {
            return false;
        }
        let check_pixel = self.img.pixel_color(pos.x as usize, pos.y as usize);
        !self.visited_pixels[pos.x as usize + pos.y as usize * self.img.width]
            && check_pixel.a > 0.0
            && pixel == check_pixel
    }

    /// `MarkPixelAsVisited`.
    fn mark_pixel_as_visited(&mut self, pos: IVec2, size: IVec2) {
        for y in pos.y..pos.y + size.y {
            for x in pos.x..pos.x + size.x {
                let index = (x as isize + y as isize * self.img.width as isize) as usize;
                if index < self.visited_pixels.len() {
                    self.visited_pixels[index] = true;
                }
            }
        }
    }

    /// `CreateNewQuad`.
    fn create_new_quad(&self, pos: (f32, f32), size: IVec2, color: ColorRgba) -> Quad {
        let mut quad = Quad {
            pos_env: -1,
            color_env: -1,
            pos_env_offset: 0,
            color_env_offset: 0,
            ..Default::default()
        };
        let x = f2fx(pos.0);
        let y = f2fx(pos.1);
        let w = f2fx(size.x as f32 / 2.0);
        let h = f2fx(size.y as f32 / 2.0);

        for i in 0..2 {
            quad.points[i].y = y - h;
            quad.points[i + 2].y = y + h;
            quad.points[i * 2].x = x - w;
            quad.points[i * 2 + 1].x = x + w;
        }

        for quad_color in &mut quad.colors {
            *quad_color = IVec4 {
                r: (color.r * 255.0) as i32,
                g: (color.g * 255.0) as i32,
                b: (color.b * 255.0) as i32,
                a: (color.a * 255.0) as i32,
            };
        }

        quad.points[4].x = if self.parameters.centralize {
            i2fx(-1)
        } else {
            x
        };
        quad.points[4].y = if self.parameters.centralize {
            i2fx(-1)
        } else {
            y
        };

        for i in 0..4 {
            quad.texcoords[i].x = i2fx((i % 2) as i32);
            quad.texcoords[i].y = i2fx((i / 2) as i32);
        }
        quad
    }

    /// `Create`.
    fn create(&mut self) -> Vec<Quad> {
        let mut quads = Vec::new();

        let img_pixel_size = self.parameters.image_pixel_size.max(1) as usize;
        let mut scale = IVec2::new(1, 1);

        let mut y = 0;
        while y < self.img.height {
            let mut x = 0;
            while x < self.img.width {
                let img_pos = IVec2::new(x as i32, y as i32);
                let pixel = self.get_pixel_clamped(img_pos);
                if self.visited_pixels[x + y * self.img.width] || pixel.a == 0.0 {
                    x += img_pixel_size;
                    continue;
                }

                if self.parameters.optimize {
                    scale = self.get_optimized_quad_size(pixel, img_pos);
                }

                let qps = self.parameters.quad_pixel_size;
                let size = IVec2::new(scale.x * qps, scale.y * qps);
                let pos = (
                    ((x as f32 / img_pixel_size as f32) + (scale.x as f32 / 2.0)) * qps as f32,
                    ((y as f32 / img_pixel_size as f32) + (scale.y as f32 / 2.0)) * qps as f32,
                );

                quads.push(self.create_new_quad(pos, size, pixel));
                x += img_pixel_size;
            }
            y += img_pixel_size;
        }
        quads
    }
}

impl EditorMap {
    /// `CEditorMap::AddQuadArt`. Returns the new group for the history.
    pub(crate) fn add_quad_art(
        &mut self,
        image: ImageInfo,
        parameters: &QuadArtParameters,
    ) -> GroupRef {
        let quad_art_name = split_file_extension(fs_filename(&parameters.filename)).to_string();

        let group = self.new_group();
        {
            let mut g = group.borrow_mut();
            g.name = str_copy_sized(&quad_art_name, 12);
            g.use_clipping = 1;
            g.clip_x = -1;
            g.clip_y = -1;
            g.clip_h = (image.height as f32 * 1.0 * parameters.quad_pixel_size as f32
                / parameters.image_pixel_size as f32)
                .ceil() as i32
                + 2;
            g.clip_w = (image.width as f32 * 1.0 * parameters.quad_pixel_size as f32
                / parameters.image_pixel_size as f32)
                .ceil() as i32
                + 2;
        }

        let mut layer = Layer::new_quads(&self.shared);
        layer.name = str_copy_sized(&quad_art_name, 12);
        layer.flags |= LAYERFLAG_DETAIL;

        let mut quad_art = QuadArt::new(parameters.clone(), image);
        let quads = quad_art.create();
        if let Some(q) = layer.quads_mut() {
            q.quads = quads;
        }
        group.borrow_mut().add_layer(layer.into_ref());

        self.on_modify();
        group
    }
}

/// `CEditorActionQuadArt`.
pub struct ActionQuadArt {
    group: GroupRef,
}

impl EditorAction for ActionQuadArt {
    fn undo(&mut self, ed: &mut Editor) {
        // Delete added group (keep pointer for redo)
        let groups = &mut ed.map_mut().groups;
        if let Some(i) = groups.iter().position(|g| Rc::ptr_eq(g, &self.group)) {
            groups.remove(i);
        }
    }

    fn redo(&mut self, ed: &mut Editor) {
        let groups = &mut ed.map_mut().groups;
        if !groups.iter().any(|g| Rc::ptr_eq(g, &self.group)) {
            groups.push(self.group.clone());
        }
    }

    fn display_text(&self) -> &str {
        "Add quad art"
    }
}

/// The editor's tile and quad art state (`m_TileArtImageInfo`,
/// `m_aTileArtFilename`, `m_QuadArtImageInfo`, `m_QuadArtParameters`).
#[derive(Default)]
pub struct ArtState {
    pub tile_art_image_info: Option<ImageInfo>,
    pub tile_art_filename: String,
    pub quad_art_image_info: Option<ImageInfo>,
    pub quad_art_parameters: QuadArtParameters,
}

impl Editor {
    /// `Map()->AddTileArt(std::move(m_TileArtImageInfo), m_aTileArtFilename,
    /// false)`.
    pub(crate) fn add_tile_art_from_state(&mut self) {
        let Some(image) = self.art.tile_art_image_info.take() else {
            return;
        };
        let filename = self.art.tile_art_filename.clone();
        let (previous_image_count, image_index_map) = self.map_mut().add_tile_art(image, &filename);
        let action = ActionTileArt {
            previous_image_count,
            filename: str_copy_sized(&filename, 512),
            image_index_map,
        };
        self.record_action(HistoryType::Editor, Box::new(action));
    }

    /// `Map()->AddQuadArt(std::move(m_QuadArtImageInfo), m_QuadArtParameters,
    /// false)`.
    pub(crate) fn add_quad_art_from_state(&mut self) {
        let Some(image) = self.art.quad_art_image_info.take() else {
            return;
        };
        let parameters = self.art.quad_art_parameters.clone();
        let group = self.map_mut().add_quad_art(image, &parameters);
        self.record_action(HistoryType::Editor, Box::new(ActionQuadArt { group }));
    }

    /// `TileArtCheckColors`.
    pub(crate) fn tile_art_check_colors(&mut self, ui: &mut UiCtx<'_>) {
        let num_unique = self
            .art
            .tile_art_image_info
            .as_ref()
            .map_or(0, |i| get_unique_colors(i).len());
        let num_color_groups = (num_unique as f32 / 255.0).ceil() as i32;
        if self.map().images.len() as i32 + num_color_groups >= 64 {
            self.popup_event_type = POPEVENT_TILE_ART_TOO_MANY_COLORS;
            self.popup_event_activated = true;
            self.art.tile_art_image_info = None;
        } else if num_color_groups > 1 {
            self.popup_event_type = POPEVENT_TILE_ART_MANY_COLORS;
            self.popup_event_activated = true;
        } else {
            self.add_tile_art_from_state();
            self.on_dialog_close_ui(ui);
        }
    }

    /// `CallbackAddTileArt`.
    pub(crate) fn callback_add_tile_art(
        ed: &mut Editor,
        ui: &mut UiCtx<'_>,
        filepath: &str,
        storage_type: i32,
    ) -> bool {
        let Some(image) = ui.gfx.load_png(filepath, storage_type) else {
            ed.show_file_dialog_error(ui, &format!("Failed to load image from file '{filepath}'."));
            return false;
        };
        let too_big = image.width * image.height > 10_000;
        ed.art.tile_art_image_info = Some(image);

        ed.art.tile_art_filename = str_copy_sized(filepath, 512);
        if too_big {
            ed.popup_event_type = POPEVENT_TILE_ART_BIG_IMAGE;
            ed.popup_event_activated = true;
            false
        } else {
            ed.tile_art_check_colors(ui);
            false
        }
    }

    /// `CallbackAddQuadArt`.
    pub(crate) fn callback_add_quad_art(
        ed: &mut Editor,
        ui: &mut UiCtx<'_>,
        filepath: &str,
        storage_type: i32,
    ) -> bool {
        let p = &mut ed.art.quad_art_parameters;
        p.image_pixel_size = 1;
        p.quad_pixel_size = 4;
        p.optimize = true;
        p.centralize = false;

        let Some(image) = ui.gfx.load_png(filepath, storage_type) else {
            ed.show_file_dialog_error(ui, &format!("Failed to load image from file '{filepath}'."));
            return false;
        };
        ed.art.quad_art_image_info = Some(image);

        ed.art.quad_art_parameters.filename = str_copy_sized(filepath, 512);

        let view = ui.screen();

        const POPUP_WIDTH: f32 = 400.0;
        const POPUP_HEIGHT: f32 = 120.0;
        ui.do_popup_menu(
            sid("s_PopupQuadArtId"),
            view.w / 2.0 - POPUP_WIDTH / 2.0,
            view.h / 2.0 - POPUP_HEIGHT / 2.0,
            POPUP_WIDTH,
            POPUP_HEIGHT,
            crate::popups::editor_popup(Editor::popup_quad_art),
            PopupMenuProperties::default(),
        );
        false
    }

    /// `PopupQuadArt`.
    fn popup_quad_art(&mut self, ui: &mut UiCtx<'_>, view: UiRect, _active: bool) -> PopupResult {
        const PROP_IMAGE_PIXELSIZE: i32 = 0;
        const PROP_QUAD_PIXELSIZE: i32 = 1;
        const PROP_OPTIMIZE: i32 = 2;
        const PROP_CENTRALIZE: i32 = 3;

        let p = &self.art.quad_art_parameters;
        let props = [
            Property::new(
                "Image pixelsize",
                p.image_pixel_size,
                PropType::Int,
                1,
                1024,
            ),
            Property::new("Quad pixelsize", p.quad_pixel_size, PropType::Int, 1, 1024),
            Property::new("Optimize", i32::from(p.optimize), PropType::Bool, 0, 1),
            Property::new("Centralize", i32::from(p.centralize), PropType::Bool, 0, 1),
        ];

        // Title
        let (label, view) = view.h_split_top(20.0);
        ui.do_label(
            &label,
            "Configure quad art",
            20.0,
            TEXTALIGN_MC,
            &Default::default(),
        );
        let (_, mut view) = view.h_split_top(10.0);

        // Properties
        let (prop, new_val) =
            QUAD_ART_PROP_IDS.with(|ids| self.do_properties(ui, &mut view, &props, ids, &[]));

        let p = &mut self.art.quad_art_parameters;
        if prop == PROP_IMAGE_PIXELSIZE {
            p.image_pixel_size = new_val;
        } else if prop == PROP_QUAD_PIXELSIZE {
            p.quad_pixel_size = new_val;
        } else if prop == PROP_OPTIMIZE {
            p.optimize = new_val != 0;
        } else if prop == PROP_CENTRALIZE {
            p.centralize = new_val != 0;
        }

        // Buttons
        let (view, bottom_bar) = view.h_split_bottom(20.0);
        let _ = view;
        let (left, bottom_bar) = bottom_bar.v_split_left(110.0);

        if self.do_button_editor(
            ui,
            sid("PopupQuadArt:s_Cancel"),
            "Cancel",
            0,
            &left,
            BUTTONFLAG_LEFT,
            None,
        ) != 0
        {
            self.art.quad_art_image_info = None;
            return PopupResult::CloseCurrent;
        }

        let (_, right) = bottom_bar.v_split_right(110.0);
        const MAXIMUM_QUAD_THRESHOLD: usize = 100_000;
        if self.do_button_editor(
            ui,
            sid("PopupQuadArt:s_Confirm"),
            "Confirm",
            0,
            &right,
            BUTTONFLAG_LEFT,
            None,
        ) != 0
        {
            let (w, h) = self
                .art
                .quad_art_image_info
                .as_ref()
                .map_or((0, 0), |i| (i.width, i.height));
            let ips = self.art.quad_art_parameters.image_pixel_size.max(1) as usize;
            let maximum_quad_number = (w / ips) * (h / ips);
            if maximum_quad_number > MAXIMUM_QUAD_THRESHOLD {
                self.popup_event_type = POPEVENT_QUAD_ART_BIG_IMAGE;
                self.popup_event_activated = true;
            } else {
                self.add_quad_art_from_state();
                self.on_dialog_close_ui(ui);
            }
            return PopupResult::CloseCurrent;
        }

        PopupResult::KeepOpen
    }
}
