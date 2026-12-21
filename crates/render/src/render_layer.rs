//! `game/map/render_layer.{h,cpp}`: the render layers of a map (groups,
//! tile layers of every kind, quad layers), their GPU buffers for buffered
//! backends and their rendering with and without tile/quad buffering.
//!
//! The original's class hierarchy (`CRenderLayer` → `CRenderLayerTile` →
//! `CRenderLayerEntityBase` → `CRenderLayerEntity{Game,Front,Tele,...}`, and
//! `CRenderLayerGroup`, `CRenderLayerQuads`) is a fixed set, so it is the enum
//! [`RenderLayer`] here, with the tile layer kinds as [`TileKind`].

use renet_graphics::command::{GRAPHICS_MAX_QUADS_RENDER_COUNT, graphics_type};
use renet_graphics::screen::map_screen_to_world;
use renet_graphics::{
    BufferAttribute, BufferContainerInfo, ColorRgba, Graphics, QuadRenderInfo, TextureHandle, Vec2,
};
use renet_map::map::Map;
use renet_map::mapitems::*;
use renet_map::math::{IVec2, fx2f};

use crate::color::multiply;
use crate::config::{RenderConfig, TIME_FREQ};
use crate::envelope_extrema::EnvelopeExtrema;
use crate::interfaces::{EnvelopeEval, MapImageEntityLayerType, MapImages, RenderType};
use crate::render_map::{
    LAYERRENDERFLAG_OPAQUE, LAYERRENDERFLAG_TRANSPARENT, OVERLAYRENDERFLAG_EDITOR,
    OVERLAYRENDERFLAG_TEXT, PI, RenderMap, TILERENDERFLAG_EXTEND, TuneColorMapper, max_f, min_f,
};

/// `BorderRenderDistance`: how far (in tiles) the game layer's border tiles
/// are drawn before the kill border starts.
pub const BORDER_RENDER_DISTANCE: i32 = 201;

/// `CClipRegion`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClipRegion {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl ClipRegion {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        ClipRegion {
            x,
            y,
            width,
            height,
        }
    }
}

/// `CRenderLayerParams`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderLayerParams {
    pub render_type: RenderType,
    /// `cl_overlay_entities` (0..=100).
    pub entity_overlay_val: i32,
    pub center: Vec2,
    pub zoom: f32,
    pub render_text: bool,
    pub render_invalid_tiles: bool,
    pub render_tile_border: bool,
    pub debug_render_group_clips: bool,
    pub debug_render_quad_clips: bool,
    pub debug_render_cluster_clips: bool,
    pub debug_render_tile_clips: bool,
}

/// What a layer needs while it is created (`OnInit` and `Init`).
pub(crate) struct LoadContext<'a, 'b> {
    pub gfx: &'a mut Graphics,
    pub map: &'a mut Map,
    pub images: &'a mut dyn MapImages,
    pub extrema: &'a EnvelopeExtrema,
    pub tile_and_quad_buffering: bool,
    /// `FCallbackLayerInit(GroupId, LayerId)`.
    pub callback: Option<&'a mut (dyn FnMut(i32, i32) + 'b)>,
}

impl LoadContext<'_, '_> {
    fn init_callback(&mut self, group_id: i32, layer_id: i32) {
        if let Some(cb) = self.callback.as_mut() {
            cb(group_id, layer_id);
        }
    }

    fn buffering(&self) -> bool {
        self.gfx.is_tile_buffering_enabled() && self.tile_and_quad_buffering
    }
}

/// `CRenderLayer::UseTexture`.
fn use_texture(gfx: &mut Graphics, texture: TextureHandle) {
    if texture.is_valid() {
        gfx.texture_set(texture);
    } else {
        gfx.texture_clear();
    }
}

/// `CRenderLayer::IsVisibleInClipRegion`.
fn is_visible_in_clip_region(gfx: &Graphics, clip: &Option<ClipRegion>) -> bool {
    // always show unclipped regions
    let Some(clip) = clip else { return true };
    let screen = gfx.screen();
    let left = clip.x;
    let top = clip.y;
    let right = clip.x + clip.width;
    let bottom = clip.y + clip.height;
    right >= screen.top_left.x
        && left <= screen.bottom_right.x
        && bottom >= screen.top_left.y
        && top <= screen.bottom_right.y
}

// ---------------------------------------------------------------------------
// tile buffer helpers

/// `CTexCoords`.
#[derive(Clone, Copy)]
struct TexCoords {
    tex_x: [u8; 4],
    tex_y: [u8; 4],
}

/// `CalculateTexCoords`.
const fn calculate_tex_coords(flags: u32) -> TexCoords {
    let mut t = TexCoords {
        tex_x: [0, 1, 1, 0],
        tex_y: [0, 0, 1, 1],
    };
    if flags & TILEFLAG_XFLIP as u32 != 0 {
        t.tex_x = rotate_left(t.tex_x, 2);
    }
    if flags & TILEFLAG_YFLIP as u32 != 0 {
        t.tex_y = rotate_left(t.tex_y, 2);
    }
    if flags & (TILEFLAG_ROTATE as u32 >> 1) != 0 {
        t.tex_x = rotate_left(t.tex_x, 3);
        t.tex_y = rotate_left(t.tex_y, 3);
    }
    t
}

/// `std::rotate(begin, begin + n, end)`.
const fn rotate_left(a: [u8; 4], n: usize) -> [u8; 4] {
    [a[n % 4], a[(n + 1) % 4], a[(n + 2) % 4], a[(n + 3) % 4]]
}

/// `TEX_COORDS_TABLE`.
const TEX_COORDS_TABLE: [TexCoords; 8] = {
    let mut table = [TexCoords {
        tex_x: [0; 4],
        tex_y: [0; 4],
    }; 8];
    let mut i = 0;
    while i < 8 {
        table[i] = calculate_tex_coords(i as u32);
        i += 1;
    }
    table
};

/// `CGraphicTile`: the four corners of a tile quad.
#[derive(Clone, Copy, Default)]
struct GraphicTile {
    top_left: [f32; 2],
    top_right: [f32; 2],
    bottom_right: [f32; 2],
    bottom_left: [f32; 2],
}

/// `CGraphicTileTextureCoords` (`ubvec4` per corner).
#[derive(Clone, Copy, Default)]
struct GraphicTileTexCoords {
    top_left: [u8; 4],
    top_right: [u8; 4],
    bottom_right: [u8; 4],
    bottom_left: [u8; 4],
}

/// The tiles of one buffer part (`vTmpTiles` + `vTmpTileTexCoords`).
#[derive(Default)]
struct TmpTiles {
    tiles: Vec<GraphicTile>,
    tex: Vec<GraphicTileTexCoords>,
}

impl TmpTiles {
    fn len(&self) -> usize {
        self.tiles.len()
    }

    fn append(&mut self, other: &mut TmpTiles) {
        self.tiles.append(&mut other.tiles);
        self.tex.append(&mut other.tex);
    }
}

/// `FillTmpTile`.
fn fill_tmp_tile(
    tex: Option<&mut GraphicTileTexCoords>,
    flags: u8,
    index: u8,
    x: i32,
    y: i32,
    offset: IVec2,
    scale: i32,
) -> GraphicTile {
    if let Some(t) = tex {
        let table_flag = (i32::from(flags) & (TILEFLAG_XFLIP | TILEFLAG_YFLIP))
            + ((i32::from(flags) & TILEFLAG_ROTATE) >> 1);
        let c = &TEX_COORDS_TABLE[table_flag as usize];
        let rot = u8::from(i32::from(flags) & TILEFLAG_ROTATE != 0);
        t.top_left = [c.tex_x[0], c.tex_y[0], index, rot];
        t.bottom_left = [c.tex_x[3], c.tex_y[3], index, rot];
        t.top_right = [c.tex_x[1], c.tex_y[1], index, rot];
        t.bottom_right = [c.tex_x[2], c.tex_y[2], index, rot];
    }

    let tl_x = x.wrapping_mul(scale).wrapping_add(offset.x) as f32;
    let tl_y = y.wrapping_mul(scale).wrapping_add(offset.y) as f32;
    let br_x = x
        .wrapping_mul(scale)
        .wrapping_add(scale)
        .wrapping_add(offset.x) as f32;
    let br_y = y
        .wrapping_mul(scale)
        .wrapping_add(scale)
        .wrapping_add(offset.y) as f32;
    GraphicTile {
        top_left: [tl_x, tl_y],
        bottom_left: [tl_x, br_y],
        top_right: [br_x, tl_y],
        bottom_right: [br_x, br_y],
    }
}

/// `AddTile`: appends the tile unless its index is 0.
#[allow(clippy::too_many_arguments)]
fn add_tile(
    tmp: &mut TmpTiles,
    index: u8,
    flags: u8,
    x: i32,
    y: i32,
    do_texture_coords: bool,
    fill_speedup: bool,
    angle_rotate: i32,
    offset: IVec2,
) -> bool {
    const SCALE: i32 = 32;
    if index == 0 {
        return false;
    }
    let mut tex = GraphicTileTexCoords::default();
    let tex_ref = do_texture_coords.then_some(&mut tex);
    let tile = if fill_speedup {
        // `FillTmpTileSpeedup`
        let angle = angle_rotate % 360;
        let rotation = if angle >= 270 {
            ROTATION_270
        } else if angle >= 180 {
            ROTATION_180
        } else if angle >= 90 {
            ROTATION_90
        } else {
            0
        };
        fill_tmp_tile(
            tex_ref,
            rotation as u8,
            (angle_rotate % 90) as u8,
            x,
            y,
            offset,
            SCALE,
        )
    } else {
        fill_tmp_tile(tex_ref, flags, index, x, y, offset, SCALE)
    };
    tmp.tiles.push(tile);
    if do_texture_coords {
        tmp.tex.push(tex);
    }
    true
}

/// `CTileLayerVisuals::CTileVisual`: the tile's offset into the index buffer
/// (in tiles) and, in bit 28, whether it is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct TileVisual(u32);

impl TileVisual {
    fn do_draw(self) -> bool {
        self.0 & 0x1000_0000 != 0
    }

    fn draw(&mut self, set_draw: bool) {
        self.0 = (if set_draw { 0x1000_0000 } else { 0 }) | (self.0 & 0xEFFF_FFFF);
    }

    fn index_buffer_byte_offset(self) -> u64 {
        u64::from(self.0 & 0xEFFF_FFFF) * 6 * 4
    }

    fn set_index_buffer_byte_offset(&mut self, offset: u32) {
        self.0 = offset | (self.0 & 0x1000_0000);
    }

    fn add_index_buffer_byte_offset(&mut self, offset: u32) {
        self.0 = ((self.0 & 0xEFFF_FFFF).wrapping_add(offset)) | (self.0 & 0x1000_0000);
    }
}

/// `CRenderLayerTile::CTileLayerVisuals`: where each tile and border tile of
/// a layer is in its buffer container.
#[derive(Clone, Debug)]
struct TileLayerVisuals {
    tiles_of_layer: Vec<TileVisual>,
    border_top_left: TileVisual,
    border_top_right: TileVisual,
    border_bottom_right: TileVisual,
    border_bottom_left: TileVisual,
    /// end of map kill tile (game and front layers)
    border_kill_tile: TileVisual,
    border_top: Vec<TileVisual>,
    border_left: Vec<TileVisual>,
    border_right: Vec<TileVisual>,
    border_bottom: Vec<TileVisual>,
    width: u32,
    height: u32,
    buffer_container_index: i32,
}

impl TileLayerVisuals {
    fn new() -> Self {
        TileLayerVisuals {
            tiles_of_layer: Vec::new(),
            border_top_left: TileVisual::default(),
            border_top_right: TileVisual::default(),
            border_bottom_right: TileVisual::default(),
            border_bottom_left: TileVisual::default(),
            border_kill_tile: TileVisual::default(),
            border_top: Vec::new(),
            border_left: Vec::new(),
            border_right: Vec::new(),
            border_bottom: Vec::new(),
            width: 0,
            height: 0,
            buffer_container_index: -1,
        }
    }

    /// `Init`.
    fn init(&mut self, width: u32, height: u32) -> bool {
        self.width = width;
        self.height = height;
        if width == 0 || height == 0 {
            return false;
        }
        self.tiles_of_layer = vec![TileVisual::default(); height as usize * width as usize];
        self.border_top = vec![TileVisual::default(); width as usize];
        self.border_bottom = vec![TileVisual::default(); width as usize];
        self.border_left = vec![TileVisual::default(); height as usize];
        self.border_right = vec![TileVisual::default(); height as usize];
        true
    }

    /// `Unload`.
    fn unload(&mut self, gfx: &mut Graphics) {
        gfx.delete_buffer_container(&mut self.buffer_container_index, true);
    }
}

/// `CRenderLayerTile::RenderTileLayer`: draws the visible part of a buffered
/// tile layer, and its border tiles when the view goes past the layer.
fn render_tile_layer(
    gfx: &mut Graphics,
    layer_clip: &Option<ClipRegion>,
    visuals: &TileLayerVisuals,
    color: ColorRgba,
    params: &RenderLayerParams,
) {
    if visuals.buffer_container_index == -1 {
        return; // no visuals were created
    }

    let screen = gfx.screen();
    let screen_y0 = (screen.top_left.y / 32.0).floor() as i32;
    let screen_x0 = (screen.top_left.x / 32.0).floor() as i32;
    let screen_y1 = (screen.bottom_right.y / 32.0).ceil() as i32;
    let screen_x1 = (screen.bottom_right.x / 32.0).ceil() as i32;

    if is_visible_in_clip_region(gfx, layer_clip) {
        let x0 = screen_x0.max(0) as usize;
        let x1 = std_clamp(screen_x1, 0, visuals.width as i32) as usize;
        let y0 = screen_y0.max(0) as usize;
        let y1 = std_clamp(screen_y1, 0, visuals.height as i32) as usize;
        let width = visuals.width as usize;

        // make sure there is any width and height
        if x0 < x1 && y0 < y1 {
            let vertex_count = |start: TileVisual, end: TileVisual| {
                (end.index_buffer_byte_offset()
                    .wrapping_sub(start.index_buffer_byte_offset())
                    / 4)
                .wrapping_add(if end.do_draw() { 6 } else { 0 }) as u32
            };
            if x0 == 0 && x1 == width {
                // whole rows: one draw from the first to the last visible tile
                let start = visuals.tiles_of_layer[y0 * width];
                let end = visuals.tiles_of_layer[y1 * width - 1];
                let num_vertices = vertex_count(start, end);
                if num_vertices != 0 {
                    gfx.render_tile_layer(
                        visuals.buffer_container_index,
                        color,
                        &[start.index_buffer_byte_offset() as usize],
                        &[num_vertices],
                    );
                }
            } else {
                // slices of rows
                let mut offsets = Vec::with_capacity(y1 - y0 + 1);
                let mut draw_counts = Vec::with_capacity(y1 - y0 + 1);
                for row in y0..y1 {
                    let start = visuals.tiles_of_layer[row * width + x0];
                    let end = visuals.tiles_of_layer[row * width + (x1 - 1)];
                    assert!(
                        end.index_buffer_byte_offset() >= start.index_buffer_byte_offset(),
                        "Tile offsets are not monotone."
                    );
                    let num_vertices = vertex_count(start, end);
                    if num_vertices != 0 {
                        offsets.push(start.index_buffer_byte_offset() as usize);
                        draw_counts.push(num_vertices);
                    }
                }
                if !offsets.is_empty() {
                    gfx.render_tile_layer(
                        visuals.buffer_container_index,
                        color,
                        &offsets,
                        &draw_counts,
                    );
                }
            }
        }
    }

    if params.render_tile_border
        && (screen_x1 > visuals.width as i32
            || screen_y1 > visuals.height as i32
            || screen_x0 < 0
            || screen_y0 < 0)
    {
        render_tile_border(
            gfx, color, screen_x0, screen_y0, screen_x1, screen_y1, visuals,
        );
    }
}

/// `std::clamp` for ints (libstdc++ order, no `lo <= hi` check).
fn std_clamp(v: i32, lo: i32, hi: i32) -> i32 {
    if v < lo {
        lo
    } else if hi < v {
        hi
    } else {
        v
    }
}

/// `CRenderLayerTile::RenderTileBorder`: stretches the outermost tiles of the
/// layer over the visible area outside it.
fn render_tile_border(
    gfx: &mut Graphics,
    color: ColorRgba,
    border_x0: i32,
    border_y0: i32,
    border_x1: i32,
    border_y1: i32,
    visuals: &TileLayerVisuals,
) {
    let (w, h) = (visuals.width, visuals.height);
    let y0 = border_y0.max(0);
    let x0 = border_x0.max(0);
    let y1 = (h as i32).min(border_y1);
    let x1 = (w as i32).min(border_x1);
    let bci = visuals.buffer_container_index;

    // corners
    let mut draw_corner = |offset: Vec2, scale: Vec2, visual: TileVisual| {
        let offset = Vec2::new(offset.x * 32.0, offset.y * 32.0);
        gfx.render_border_tiles(
            bci,
            color,
            visual.index_buffer_byte_offset() as usize,
            offset,
            scale,
            1,
        );
    };
    let abs = |v: i32| v.wrapping_abs() as f32;

    if border_x0 < 0 {
        // corners on the left side
        if border_y0 < 0 && visuals.border_top_left.do_draw() {
            draw_corner(
                Vec2::new(0.0, 0.0),
                Vec2::new(abs(border_x0), abs(border_y0)),
                visuals.border_top_left,
            );
        }
        if border_y1 > h as i32 && visuals.border_bottom_left.do_draw() {
            draw_corner(
                Vec2::new(0.0, h as f32),
                Vec2::new(abs(border_x0), (border_y1 as u32).wrapping_sub(h) as f32),
                visuals.border_bottom_left,
            );
        }
    }
    if border_x1 > w as i32 {
        // corners on the right side
        if border_y0 < 0 && visuals.border_top_right.do_draw() {
            draw_corner(
                Vec2::new(w as f32, 0.0),
                Vec2::new((border_x1 as u32).wrapping_sub(w) as f32, abs(border_y0)),
                visuals.border_top_right,
            );
        }
        if border_y1 > h as i32 && visuals.border_bottom_right.do_draw() {
            draw_corner(
                Vec2::new(w as f32, h as f32),
                Vec2::new(
                    (border_x1 as u32).wrapping_sub(w) as f32,
                    (border_y1 as u32).wrapping_sub(h) as f32,
                ),
                visuals.border_bottom_right,
            );
        }
    }

    // borders
    let mut draw_border = |offset: Vec2, scale: Vec2, start: TileVisual, end: TileVisual| {
        let draw_num = (end
            .index_buffer_byte_offset()
            .wrapping_sub(start.index_buffer_byte_offset())
            / (4 * 6))
            .wrapping_add(if end.do_draw() { 1 } else { 0 }) as u32;
        let offset = Vec2::new(offset.x * 32.0, offset.y * 32.0);
        gfx.render_border_tiles(
            bci,
            color,
            start.index_buffer_byte_offset() as usize,
            offset,
            scale,
            draw_num,
        );
    };

    if y0 < h as i32 && y1 > 0 {
        if border_x1 > w as i32 {
            // right border
            draw_border(
                Vec2::new(w as f32, 0.0),
                Vec2::new((border_x1 as u32).wrapping_sub(w) as f32, 1.0),
                visuals.border_right[y0 as usize],
                visuals.border_right[(y1 - 1) as usize],
            );
        }
        if border_x0 < 0 {
            // left border
            draw_border(
                Vec2::new(0.0, 0.0),
                Vec2::new(abs(border_x0), 1.0),
                visuals.border_left[y0 as usize],
                visuals.border_left[(y1 - 1) as usize],
            );
        }
    }

    if x0 < w as i32 && x1 > 0 {
        if border_y0 < 0 {
            // top border
            draw_border(
                Vec2::new(0.0, 0.0),
                Vec2::new(1.0, abs(border_y0)),
                visuals.border_top[x0 as usize],
                visuals.border_top[(x1 - 1) as usize],
            );
        }
        if border_y1 > h as i32 {
            // bottom border
            draw_border(
                Vec2::new(0.0, h as f32),
                Vec2::new(1.0, (border_y1 as u32).wrapping_sub(h) as f32),
                visuals.border_bottom[x0 as usize],
                visuals.border_bottom[(x1 - 1) as usize],
            );
        }
    }
}

/// `CRenderLayerTile::RenderKillTileBorder`: the kill tiles far outside the
/// game layer.
fn render_kill_tile_border(gfx: &mut Graphics, visuals: &TileLayerVisuals, color: ColorRgba) {
    if visuals.buffer_container_index == -1 {
        return; // no visuals were created
    }
    let screen = gfx.screen();
    let mut border_y0 = (screen.top_left.y / 32.0).floor() as i32;
    let mut border_x0 = (screen.top_left.x / 32.0).floor() as i32;
    let mut border_y1 = (screen.bottom_right.y / 32.0).ceil() as i32;
    let mut border_x1 = (screen.bottom_right.x / 32.0).ceil() as i32;
    let (w, h) = (visuals.width, visuals.height);
    const D: i32 = BORDER_RENDER_DISTANCE;

    if border_x0 >= -D
        && border_y0 >= -D
        && border_x1 <= (w as i32).wrapping_add(D)
        && border_y1 <= (h as i32).wrapping_add(D)
    {
        return;
    }
    if !visuals.border_kill_tile.do_draw() {
        return;
    }

    border_x0 = std_clamp(border_x0, -300, (w as i32).wrapping_add(299));
    border_y0 = std_clamp(border_y0, -300, (h as i32).wrapping_add(299));
    border_x1 = std_clamp(border_x1, -300, (w as i32).wrapping_add(299));
    border_y1 = std_clamp(border_y1, -300, (h as i32).wrapping_add(299));

    let offset_ptr = visuals.border_kill_tile.index_buffer_byte_offset() as usize;
    let bci = visuals.buffer_container_index;
    let mut draw_kill_border = |offset: Vec2, scale: Vec2| {
        let offset = Vec2::new(offset.x * 32.0, offset.y * 32.0);
        gfx.render_border_tiles(bci, color, offset_ptr, offset, scale, 1);
    };

    // left
    if border_x0 < -D {
        draw_kill_border(
            Vec2::new(border_x0 as f32, border_y0 as f32),
            Vec2::new((-D - border_x0) as f32, (border_y1 - border_y0) as f32),
        );
    }
    // top
    if border_y0 < -D {
        draw_kill_border(
            Vec2::new(border_x0.max(-D) as f32, border_y0 as f32),
            Vec2::new(
                (border_x1.min((w as i32).wrapping_add(D)) - border_x0.max(-D)) as f32,
                (-D - border_y0) as f32,
            ),
        );
    }
    // right
    if border_x1 > (w as i32).wrapping_add(D) {
        draw_kill_border(
            Vec2::new(w.wrapping_add(D as u32) as f32, border_y0 as f32),
            Vec2::new(
                (border_x1 as u32).wrapping_sub(w.wrapping_add(D as u32)) as f32,
                (border_y1 - border_y0) as f32,
            ),
        );
    }
    // bottom
    if border_y1 > (h as i32).wrapping_add(D) {
        draw_kill_border(
            Vec2::new(border_x0.max(-D) as f32, h.wrapping_add(D as u32) as f32),
            Vec2::new(
                (border_x1.min((w as i32).wrapping_add(D)) - border_x0.max(-D)) as f32,
                (border_y1 as u32).wrapping_sub(h.wrapping_add(D as u32)) as f32,
            ),
        );
    }
}

/// `CRenderLayerEntityGame::GetDeathBorderColor`: slow blinking to hint that
/// the kill border is not part of the map.
fn death_border_color(config: &RenderConfig) -> ColorRgba {
    let seconds = config.time_get as f32 / TIME_FREQ as f32;
    let alpha = 0.3 + 0.35 * (1.0 + (2.0 * PI * seconds / 3.0).sin());
    ColorRgba::new(1.0, 1.0, 1.0, alpha)
}

// ---------------------------------------------------------------------------
// layers

/// `CRenderLayerGroup`.
#[derive(Clone, Debug)]
pub struct GroupLayer {
    group_id: i32,
    group: MapItemGroup,
}

impl GroupLayer {
    /// `CRenderLayerGroup(GroupId, pGroup)`.
    pub(crate) fn new(group_id: i32, group: MapItemGroup) -> Self {
        GroupLayer { group_id, group }
    }

    /// `DoRender`: sets up the group's clipping; false when the clip region
    /// is off screen.
    fn do_render(&self, rm: &mut RenderMap, params: &RenderLayerParams) -> bool {
        if rm.config.gfx_noclip == 0 || params.render_type == RenderType::FullDesign {
            rm.graphics.clip_disable();
            let g = &self.group;
            if g.version >= 2 && g.use_clipping != 0 {
                // set clipping
                rm.graphics
                    .map_screen_to_interface(params.center.x, params.center.y, params.zoom);

                let screen = rm.graphics.screen();
                let screen_width = screen.width();
                let screen_height = screen.height();
                let left = g.clip_x as f32 - screen.top_left.x;
                let top = g.clip_y as f32 - screen.top_left.y;
                let right = g.clip_x.wrapping_add(g.clip_w) as f32 - screen.top_left.x;
                let bottom = g.clip_y.wrapping_add(g.clip_h) as f32 - screen.top_left.y;

                if right < 0.0 || left > screen_width || bottom < 0.0 || top > screen_height {
                    return false;
                }

                // debug outline before enabling the clip
                if params.debug_render_group_clips {
                    let label = format!("Group {}", self.group_id);
                    rm.render_debug_clip(
                        g.clip_x as f32,
                        g.clip_y as f32,
                        g.clip_w as f32,
                        g.clip_h as f32,
                        ColorRgba::new(1.0, 0.0, 0.0, 1.0),
                        params.zoom,
                        &label,
                    );
                }

                let sw = rm.graphics.screen_width() as f32;
                let sh = rm.graphics.screen_height() as f32;
                let clip_x = (left * sw / screen_width).round() as i32;
                let clip_y = (top * sh / screen_height).round() as i32;
                let clip_w = ((right * sw / screen_width).round() as i32).wrapping_sub(clip_x);
                let clip_h = ((bottom * sh / screen_height).round() as i32).wrapping_sub(clip_y);
                rm.graphics.clip_enable(clip_x, clip_y, clip_w, clip_h);
            }
        }
        true
    }

    /// `Render`: maps the screen for the group's parallax and offset.
    fn render(&self, gfx: &mut Graphics, params: &RenderLayerParams) {
        let g = &self.group;
        let parallax_zoom = std_clamp(g.parallax_x.max(g.parallax_y), 0, 100);
        let rect = map_screen_to_world(
            params.center.x,
            params.center.y,
            g.parallax_x as f32,
            g.parallax_y as f32,
            parallax_zoom as f32,
            g.offset_x as f32,
            g.offset_y as f32,
            gfx.screen_aspect(),
            params.zoom,
        );
        gfx.map_screen(rect);
    }
}

/// The kind of a tile layer and its tiles (the original's subclasses of
/// `CRenderLayerTile`).
#[derive(Clone, Debug)]
pub enum TileKind {
    /// `CRenderLayerTile`: a design layer. The tiles are dropped (and the
    /// map's data unloaded) once they are uploaded to a buffered backend.
    Design { tiles: Option<Vec<Tile>> },
    /// `CRenderLayerEntityGame`.
    Game { tiles: Option<Vec<Tile>> },
    /// `CRenderLayerEntityFront`.
    Front { tiles: Option<Vec<Tile>> },
    /// `CRenderLayerEntityTele`.
    Tele {
        tiles: Option<Vec<TeleTile>>,
        numbers: Option<TileLayerVisualsBox>,
    },
    /// `CRenderLayerEntitySpeedup`.
    Speedup {
        tiles: Option<Vec<SpeedupTile>>,
        force: Option<TileLayerVisualsBox>,
        max_speed: Option<TileLayerVisualsBox>,
    },
    /// `CRenderLayerEntitySwitch`.
    Switch {
        tiles: Option<Vec<SwitchTile>>,
        number_top: Option<TileLayerVisualsBox>,
        number_bottom: Option<TileLayerVisualsBox>,
    },
    /// `CRenderLayerEntityTune`.
    Tune {
        tiles: Option<Vec<TuneTile>>,
        mapper: TuneColorMapper,
    },
}

/// The buffer layout of one overlay of a tile layer (opaque outside this module).
#[derive(Clone, Debug)]
pub struct TileLayerVisualsBox(TileLayerVisuals);

/// Which tile layer kind to create (`GetLayerType` in the map renderer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TileKindTag {
    Design,
    Game,
    Front,
    Tele,
    Speedup,
    Switch,
    Tune,
}

/// `CRenderLayerTile` and the entity layers.
#[derive(Clone, Debug)]
pub struct TileLayer {
    group_id: i32,
    layer_id: i32,
    flags: i32,
    tile_and_quad_buffering: bool,
    layer: MapItemLayerTilemap,
    color: ColorRgba,
    texture: TextureHandle,
    visuals: Option<TileLayerVisuals>,
    layer_clip: Option<ClipRegion>,
    kind: TileKind,
}

fn copy_tiles<T: bytemuck::Pod>(map: &mut Map, index: i32, count: usize) -> Option<Vec<T>> {
    let data = map.data(index)?;
    let n = (data.len() / size_of::<T>()).min(count);
    Some(bytemuck::pod_collect_to_vec(&data[..n * size_of::<T>()]))
}

impl TileLayer {
    /// The constructor of the layer kind.
    pub(crate) fn new(
        group_id: i32,
        layer_id: i32,
        flags: i32,
        layer: MapItemLayerTilemap,
        tag: TileKindTag,
    ) -> Self {
        let c = layer.color;
        let color = ColorRgba::new(
            c.r as f32 / 255.0,
            c.g as f32 / 255.0,
            c.b as f32 / 255.0,
            c.a as f32 / 255.0,
        );
        let kind = match tag {
            TileKindTag::Design => TileKind::Design { tiles: None },
            TileKindTag::Game => TileKind::Game { tiles: None },
            TileKindTag::Front => TileKind::Front { tiles: None },
            TileKindTag::Tele => TileKind::Tele {
                tiles: None,
                numbers: None,
            },
            TileKindTag::Speedup => TileKind::Speedup {
                tiles: None,
                force: None,
                max_speed: None,
            },
            TileKindTag::Switch => TileKind::Switch {
                tiles: None,
                number_top: None,
                number_bottom: None,
            },
            TileKindTag::Tune => TileKind::Tune {
                tiles: None,
                mapper: TuneColorMapper::new(),
            },
        };
        TileLayer {
            group_id,
            layer_id,
            flags,
            tile_and_quad_buffering: true,
            layer,
            color,
            texture: TextureHandle::default(),
            visuals: None,
            layer_clip: None,
            kind,
        }
    }

    /// The layer kind.
    pub fn kind(&self) -> &TileKind {
        &self.kind
    }

    /// `GetDataIndex`.
    pub fn data_index(&self) -> i32 {
        match self.kind {
            TileKind::Design { .. } | TileKind::Game { .. } => self.layer.data,
            TileKind::Front { .. } => self.layer.front,
            TileKind::Tele { .. } => self.layer.tele,
            TileKind::Speedup { .. } => self.layer.speedup,
            TileKind::Switch { .. } => self.layer.switch,
            TileKind::Tune { .. } => self.layer.tune,
        }
    }

    fn is_design_layer(&self) -> bool {
        matches!(self.kind, TileKind::Design { .. })
    }

    /// `IsValid`.
    pub fn is_valid(&self) -> bool {
        match &self.kind {
            TileKind::Design { tiles } | TileKind::Game { tiles } | TileKind::Front { tiles } => {
                tiles.is_some()
                    || self
                        .visuals
                        .as_ref()
                        .is_some_and(|v| v.buffer_container_index != -1)
            }
            TileKind::Tele { tiles, .. } => tiles.is_some(),
            TileKind::Speedup { tiles, .. } => tiles.is_some(),
            TileKind::Switch { tiles, .. } => tiles.is_some(),
            TileKind::Tune { tiles, .. } => tiles.is_some(),
        }
    }

    fn tile_count(&self) -> usize {
        (self.layer.width as i64 as u64).wrapping_mul(self.layer.height as i64 as u64) as usize
    }

    /// `InitTileData`.
    fn init_tile_data(&mut self, map: &mut Map) {
        let index = self.data_index();
        let count = self.tile_count();
        match &mut self.kind {
            TileKind::Design { tiles } | TileKind::Game { tiles } | TileKind::Front { tiles } => {
                *tiles = copy_tiles(map, index, count)
            }
            TileKind::Tele { tiles, .. } => *tiles = copy_tiles(map, index, count),
            TileKind::Speedup { tiles, .. } => *tiles = copy_tiles(map, index, count),
            TileKind::Switch { tiles, .. } => *tiles = copy_tiles(map, index, count),
            TileKind::Tune { tiles, .. } => *tiles = copy_tiles(map, index, count),
        }
    }

    /// `GetTileData`: index and flags of tile (x, y) for an overlay, and the
    /// speedup angle (speedup layers only).
    fn tile_data(&mut self, x: u32, y: u32, cur_overlay: i32) -> (u8, u8, Option<i32>) {
        let i = y as usize * self.layer.width as usize + x as usize;
        match &mut self.kind {
            TileKind::Design { tiles } | TileKind::Game { tiles } | TileKind::Front { tiles } => {
                let t = tiles.as_ref().expect("tile data")[i];
                (t.index, t.flags, None)
            }
            TileKind::Tele { tiles, .. } => {
                let t = tiles.as_ref().expect("tele data")[i];
                let mut index = t.type_;
                if cur_overlay == 1 {
                    index = if is_tele_tile_number_used_any(i32::from(index)) {
                        t.number
                    } else {
                        0
                    };
                }
                (index, 0, None)
            }
            TileKind::Speedup { tiles, .. } => {
                let t = tiles.as_ref().expect("speedup data")[i];
                let mut index = t.type_;
                let type_ = i32::from(index);
                if (t.force == 0 && type_ == TILE_SPEED_BOOST_OLD)
                    || (t.force == 0 && t.max_speed == 0 && type_ == TILE_SPEED_BOOST)
                    || !is_valid_speedup_tile(type_)
                {
                    index = 0;
                } else if cur_overlay == 1 {
                    index = t.force;
                } else if cur_overlay == 2 {
                    index = t.max_speed;
                }
                (index, 0, Some(i32::from(t.angle)))
            }
            TileKind::Switch { tiles, .. } => {
                let t = tiles.as_ref().expect("switch data")[i];
                match cur_overlay {
                    0 => {
                        let index = if i32::from(t.type_) == TILE_SWITCHTIMEDOPEN {
                            8
                        } else {
                            t.type_
                        };
                        (index, t.flags, None)
                    }
                    1 => (t.number, 0, None),
                    2 => (t.delay, 0, None),
                    _ => (t.type_, 0, None),
                }
            }
            TileKind::Tune { tiles, mapper } => {
                let number = tiles.as_ref().expect("tune data")[i].number;
                // a colour index instead of the tune number, for a larger colour distance
                let index = if number != 0 {
                    mapper.tune_number_to_color_index(number)
                } else {
                    0
                };
                (index, 0, None)
            }
        }
    }

    /// `GetTexture`.
    fn texture(&self, gfx: &mut Graphics, images: &mut dyn MapImages) -> TextureHandle {
        match self.kind {
            TileKind::Design { .. } => self.texture,
            TileKind::Game { .. } | TileKind::Front { .. } | TileKind::Tele { .. } => {
                images.get_entities(gfx, MapImageEntityLayerType::AllExceptSwitch)
            }
            TileKind::Speedup { .. } => images.get_speedup_arrow(gfx),
            TileKind::Switch { .. } => images.get_entities(gfx, MapImageEntityLayerType::Switch),
            TileKind::Tune { .. } => images.get_tune_colors(gfx),
        }
    }

    /// `OnInit`: reads the tiles and computes the layer's clip region.
    pub(crate) fn on_init(&mut self, ctx: &mut LoadContext) {
        self.tile_and_quad_buffering = ctx.tile_and_quad_buffering;
        self.init_tile_data(ctx.map);

        if !self.is_valid() {
            self.layer_clip = Some(ClipRegion::new(0.0, 0.0, 0.0, 0.0));
        } else if !ctx.buffering() {
            // shrink the clip region (UploadTileData does this for buffered backends)
            let (w, h) = (self.layer.width, self.layer.height);
            let (mut min_x, mut max_x, mut min_y, mut max_y) = (w, 0, h, 0);
            for tile_y in 0..h {
                for tile_x in 0..w {
                    let (index, _, _) = self.tile_data(tile_x as u32, tile_y as u32, 0);
                    if index > 0 {
                        min_x = tile_x.min(min_x);
                        max_x = tile_x.max(max_x);
                        min_y = tile_y.min(min_y);
                        max_y = tile_y.max(max_y);
                    }
                }
            }
            self.layer_clip = Some(if min_x > max_x || min_y > max_y {
                // layer is empty
                ClipRegion::new(0.0, 0.0, 0.0, 0.0)
            } else {
                ClipRegion::new(
                    min_x as f32 * 32.0,
                    min_y as f32 * 32.0,
                    (max_x - min_x + 1) as f32 * 32.0,
                    (max_y - min_y + 1) as f32 * 32.0,
                )
            });
        } else {
            self.layer_clip = Some(ClipRegion::new(
                0.0,
                0.0,
                self.layer.width as f32 * 32.0,
                self.layer.height as f32 * 32.0,
            ));
        }
    }

    /// `Init`: uploads the tile buffers of the layer and its overlays.
    pub(crate) fn init(&mut self, ctx: &mut LoadContext) {
        if let TileKind::Tune { mapper, .. } = &mut self.kind {
            mapper.reset();
        }
        ctx.init_callback(self.group_id, self.layer_id);
        match self.kind {
            TileKind::Design { .. } | TileKind::Tune { .. } => {
                // CRenderLayerTile::Init
                let image = self.layer.image;
                self.texture = if image >= 0 && image < ctx.images.num() {
                    ctx.images.get(image)
                } else {
                    TextureHandle::default()
                };
                self.visuals = self
                    .upload_tile_data(ctx, 0, false, false)
                    .or(self.visuals.take());
                if self.is_design_layer() && ctx.buffering() {
                    ctx.map.unload_data(self.data_index());
                    self.kind = TileKind::Design { tiles: None };
                }
            }
            TileKind::Game { .. } | TileKind::Front { .. } => {
                self.visuals = self
                    .upload_tile_data(ctx, 0, false, true)
                    .or(self.visuals.take());
            }
            TileKind::Tele { .. } => {
                self.visuals = self
                    .upload_tile_data(ctx, 0, false, false)
                    .or(self.visuals.take());
                let numbers = self
                    .upload_tile_data(ctx, 1, false, false)
                    .map(TileLayerVisualsBox);
                if let TileKind::Tele { numbers: n, .. } = &mut self.kind {
                    *n = numbers.or(n.take());
                }
            }
            TileKind::Speedup { .. } => {
                self.visuals = self
                    .upload_tile_data(ctx, 0, true, false)
                    .or(self.visuals.take());
                let force = self
                    .upload_tile_data(ctx, 1, false, false)
                    .map(TileLayerVisualsBox);
                let max_speed = self
                    .upload_tile_data(ctx, 2, false, false)
                    .map(TileLayerVisualsBox);
                if let TileKind::Speedup {
                    force: f,
                    max_speed: m,
                    ..
                } = &mut self.kind
                {
                    *f = force.or(f.take());
                    *m = max_speed.or(m.take());
                }
            }
            TileKind::Switch { .. } => {
                self.visuals = self
                    .upload_tile_data(ctx, 0, false, false)
                    .or(self.visuals.take());
                let top = self
                    .upload_tile_data(ctx, 1, false, false)
                    .map(TileLayerVisualsBox);
                let bottom = self
                    .upload_tile_data(ctx, 2, false, false)
                    .map(TileLayerVisualsBox);
                if let TileKind::Switch {
                    number_top: t,
                    number_bottom: b,
                    ..
                } = &mut self.kind
                {
                    *t = top.or(t.take());
                    *b = bottom.or(b.take());
                }
            }
        }
    }

    /// `UploadTileData`: builds and uploads the buffer of one overlay
    /// (`None` on unbuffered backends, where the visuals are left as they are).
    fn upload_tile_data(
        &mut self,
        ctx: &mut LoadContext,
        cur_overlay: i32,
        add_as_speedup: bool,
        is_game_layer: bool,
    ) -> Option<TileLayerVisuals> {
        if !ctx.buffering() {
            return None;
        }

        let do_texture_coords = self.texture(ctx.gfx, ctx.images).is_valid();

        let mut visuals = TileLayerVisuals::new();
        let (w, h) = (self.layer.width, self.layer.height);
        if !visuals.init(w as u32, h as u32) {
            return Some(visuals);
        }

        let mut tiles = TmpTiles::default();
        let mut border_top = TmpTiles::default();
        let mut border_left = TmpTiles::default();
        let mut border_right = TmpTiles::default();
        let mut border_bottom = TmpTiles::default();
        let mut border_corners = TmpTiles::default();

        let (mut draw_left, mut draw_right, mut draw_top, mut draw_bottom) = (w, 0, h, 0);

        for y in 0..h {
            for x in 0..w {
                let (index, flags, angle) = self.tile_data(x as u32, y as u32, cur_overlay);
                let angle_rotate = angle.unwrap_or(-1);
                let at = (y * w + x) as usize;

                // the number of tiles before this one
                visuals.tiles_of_layer[at].set_index_buffer_byte_offset(tiles.len() as u32);
                if add_tile(
                    &mut tiles,
                    index,
                    flags,
                    x,
                    y,
                    do_texture_coords,
                    add_as_speedup,
                    angle_rotate,
                    IVec2::new(0, 0),
                ) {
                    visuals.tiles_of_layer[at].draw(true);
                    // clip region from the drawn tiles
                    draw_left = draw_left.min(x);
                    draw_right = draw_right.max(x);
                    draw_top = draw_top.min(y);
                    draw_bottom = draw_bottom.max(y);
                }

                let add = |tmp: &mut TmpTiles,
                           visual: &mut TileVisual,
                           tx: i32,
                           ty: i32,
                           offset: IVec2| {
                    visual.set_index_buffer_byte_offset(tmp.len() as u32);
                    if add_tile(
                        tmp,
                        index,
                        flags,
                        tx,
                        ty,
                        do_texture_coords,
                        add_as_speedup,
                        angle_rotate,
                        offset,
                    ) {
                        visual.draw(true);
                    }
                };

                // the border tiles
                if x == 0 {
                    if y == 0 {
                        add(
                            &mut border_corners,
                            &mut visuals.border_top_left,
                            0,
                            0,
                            IVec2::new(-32, -32),
                        );
                    } else if y == h - 1 {
                        add(
                            &mut border_corners,
                            &mut visuals.border_bottom_left,
                            0,
                            0,
                            IVec2::new(-32, 0),
                        );
                    }
                    add(
                        &mut border_left,
                        &mut visuals.border_left[y as usize],
                        0,
                        y,
                        IVec2::new(-32, 0),
                    );
                } else if x == w - 1 {
                    if y == 0 {
                        add(
                            &mut border_corners,
                            &mut visuals.border_top_right,
                            0,
                            0,
                            IVec2::new(0, -32),
                        );
                    } else if y == h - 1 {
                        add(
                            &mut border_corners,
                            &mut visuals.border_bottom_right,
                            0,
                            0,
                            IVec2::new(0, 0),
                        );
                    }
                    add(
                        &mut border_right,
                        &mut visuals.border_right[y as usize],
                        0,
                        y,
                        IVec2::new(0, 0),
                    );
                }
                if y == 0 {
                    add(
                        &mut border_top,
                        &mut visuals.border_top[x as usize],
                        x,
                        0,
                        IVec2::new(0, -32),
                    );
                } else if y == h - 1 {
                    add(
                        &mut border_bottom,
                        &mut visuals.border_bottom[x as usize],
                        x,
                        0,
                        IVec2::new(0, 0),
                    );
                }
            }
        }

        // shrink the clip region, only for the first overlay (the tiles;
        // number overlays never draw where the tiles do not)
        if cur_overlay == 0 {
            let clip = self.layer_clip.as_mut().expect("clip region set in OnInit");
            if draw_left > draw_right || draw_top > draw_bottom {
                // the layer is empty
                clip.height = 0.0;
                clip.width = 0.0;
            } else {
                clip.x = draw_left as f32 * 32.0;
                clip.y = draw_top as f32 * 32.0;
                clip.width = (draw_right - draw_left + 1) as f32 * 32.0;
                clip.height = (draw_bottom - draw_top + 1) as f32 * 32.0;
            }
        }

        // one kill tile for the game layer
        if is_game_layer {
            visuals
                .border_kill_tile
                .set_index_buffer_byte_offset(tiles.len() as u32);
            if add_tile(
                &mut tiles,
                TILE_DEATH as u8,
                0,
                0,
                0,
                do_texture_coords,
                false,
                -1,
                IVec2::new(0, 0),
            ) {
                visuals.border_kill_tile.draw(true);
            }
        }

        // the corners, then the borders, fixing their offsets
        let handled = tiles.len() as u32;
        visuals
            .border_top_left
            .add_index_buffer_byte_offset(handled);
        visuals
            .border_top_right
            .add_index_buffer_byte_offset(handled);
        visuals
            .border_bottom_left
            .add_index_buffer_byte_offset(handled);
        visuals
            .border_bottom_right
            .add_index_buffer_byte_offset(handled);
        tiles.append(&mut border_corners);

        let handled_top = tiles.len() as u32;
        let handled_bottom = handled_top.wrapping_add(border_top.len() as u32);
        let handled_left = handled_bottom.wrapping_add(border_bottom.len() as u32);
        let handled_right = handled_left.wrapping_add(border_left.len() as u32);
        if w > 0 && h > 0 {
            for i in 0..w.max(h) {
                if i < w {
                    visuals.border_top[i as usize].add_index_buffer_byte_offset(handled_top);
                    visuals.border_bottom[i as usize].add_index_buffer_byte_offset(handled_bottom);
                }
                if i < h {
                    visuals.border_left[i as usize].add_index_buffer_byte_offset(handled_left);
                    visuals.border_right[i as usize].add_index_buffer_byte_offset(handled_right);
                }
            }
        }
        tiles.append(&mut border_top);
        tiles.append(&mut border_bottom);
        tiles.append(&mut border_left);
        tiles.append(&mut border_right);

        visuals.buffer_container_index = -1;

        // upload to the gpu
        let upload_size = tiles.tex.len() * 16 + tiles.tiles.len() * 32;
        if upload_size == 0 {
            return Some(visuals);
        }
        let mut data = Vec::with_capacity(upload_size);
        let put = |data: &mut Vec<u8>, pos: [f32; 2]| {
            data.extend_from_slice(&pos[0].to_le_bytes());
            data.extend_from_slice(&pos[1].to_le_bytes());
        };
        if do_texture_coords {
            assert!(
                upload_size == tiles.tiles.len() * 12 * 4,
                "invalid upload size"
            );
            for (t, c) in tiles.tiles.iter().zip(&tiles.tex) {
                for (pos, tex) in [
                    (t.top_left, c.top_left),
                    (t.top_right, c.top_right),
                    (t.bottom_right, c.bottom_right),
                    (t.bottom_left, c.bottom_left),
                ] {
                    put(&mut data, pos);
                    data.extend_from_slice(&tex);
                }
            }
        } else {
            // without texture coordinates the tiles are uploaded as they are
            assert!(upload_size == tiles.tiles.len() * 32, "invalid upload size");
            for t in &tiles.tiles {
                for pos in [t.top_left, t.top_right, t.bottom_right, t.bottom_left] {
                    put(&mut data, pos);
                }
            }
        }

        let buffer_object_index = ctx.gfx.create_buffer_object_moved(data, 0);

        let mut attributes = vec![BufferAttribute {
            data_type_count: 2,
            ty: graphics_type::FLOAT,
            normalized: false,
            offset: 0,
            func_type: 0,
        }];
        if do_texture_coords {
            attributes.push(BufferAttribute {
                data_type_count: 4,
                ty: graphics_type::UNSIGNED_BYTE,
                normalized: false,
                offset: 8,
                func_type: 1,
            });
        }
        let info = BufferContainerInfo {
            stride: if do_texture_coords { 12 } else { 0 },
            vert_buffer_binding_index: buffer_object_index,
            attributes,
        };
        visuals.buffer_container_index = ctx.gfx.create_buffer_container(&info);
        // how many indices the backend needs
        ctx.gfx
            .indices_num_required_notify((tiles.len() * 6) as u32);
        Some(visuals)
    }

    /// `Unload`: deletes the buffers of the layer and its overlays.
    pub(crate) fn unload(&mut self, gfx: &mut Graphics) {
        if let Some(mut v) = self.visuals.take() {
            v.unload(gfx);
        }
        let overlays: [&mut Option<TileLayerVisualsBox>; 2] = match &mut self.kind {
            TileKind::Tele { numbers, .. } => {
                if let Some(mut v) = numbers.take() {
                    v.0.unload(gfx);
                }
                return;
            }
            TileKind::Speedup {
                force, max_speed, ..
            } => [force, max_speed],
            TileKind::Switch {
                number_top,
                number_bottom,
                ..
            } => [number_top, number_bottom],
            _ => return,
        };
        for o in overlays {
            if let Some(mut v) = o.take() {
                v.0.unload(gfx);
            }
        }
    }

    /// `GetRenderColor`.
    fn render_color(&self, env_eval: &dyn EnvelopeEval, params: &RenderLayerParams) -> ColorRgba {
        if !self.is_design_layer() {
            // CRenderLayerEntityBase
            return ColorRgba::new(1.0, 1.0, 1.0, params.entity_overlay_val as f32 / 100.0);
        }
        let mut color = self.color;
        if params.entity_overlay_val != 0 && params.render_type != RenderType::BackgroundForce {
            color.a *= (100 - params.entity_overlay_val) as f32 / 100.0;
        }
        let mut color_env = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
        env_eval.envelope_eval(
            self.layer.color_env_offset,
            self.layer.color_env,
            &mut color_env,
            4,
        );
        multiply(color, color_env)
    }

    /// `DoRender`.
    fn do_render(&self, config: &RenderConfig, params: &RenderLayerParams) -> bool {
        if !self.is_design_layer() {
            // CRenderLayerEntityBase: not for background force or full design
            if params.render_type == RenderType::BackgroundForce
                || params.render_type == RenderType::FullDesign
            {
                return false;
            }
            // not when entities are off
            return params.entity_overlay_val != 0;
        }
        // background force without tile layers
        if config.cl_background_show_tiles_layers == 0
            && params.render_type == RenderType::BackgroundForce
        {
            return false;
        }
        // entities only
        if params.entity_overlay_val == 100 && params.render_type != RenderType::BackgroundForce {
            return false;
        }
        // detail layers
        if self.flags & LAYERFLAG_DETAIL != 0
            && config.gfx_high_detail == 0
            && params.render_type != RenderType::FullDesign
        {
            return false;
        }
        true
    }

    /// `Render`.
    fn render(
        &mut self,
        rm: &mut RenderMap,
        images: &mut dyn MapImages,
        env_eval: &dyn EnvelopeEval,
        params: &RenderLayerParams,
    ) {
        let texture = self.texture(rm.graphics, images);
        use_texture(rm.graphics, texture);
        let color = self.render_color(env_eval, params);
        if rm.graphics.is_tile_buffering_enabled() && self.tile_and_quad_buffering {
            self.render_with_tile_buffer(rm, images, color, params);
        } else {
            self.render_no_tile_buffer(rm, color, params);
        }

        if params.debug_render_tile_clips
            && let Some(clip) = self.layer_clip
        {
            let label = format!("Group {} LayerId {}", self.group_id, self.layer_id);
            rm.render_debug_clip(
                clip.x,
                clip.y,
                clip.width,
                clip.height,
                ColorRgba::new(1.0, 0.5, 0.0, 1.0),
                params.zoom,
                &label,
            );
        }
    }

    /// `RenderTileLayerWithTileBuffer`.
    fn render_with_tile_buffer(
        &mut self,
        rm: &mut RenderMap,
        images: &mut dyn MapImages,
        color: ColorRgba,
        params: &RenderLayerParams,
    ) {
        let visuals = self
            .visuals
            .as_ref()
            .expect("buffered tile layer has visuals");
        let gfx = &mut *rm.graphics;
        match &self.kind {
            TileKind::Design { .. } | TileKind::Front { .. } | TileKind::Tune { .. } => {
                render_tile_layer(gfx, &self.layer_clip, visuals, color, params);
            }
            TileKind::Game { .. } => {
                if params.render_tile_border {
                    render_kill_tile_border(
                        gfx,
                        visuals,
                        multiply(color, death_border_color(rm.config)),
                    );
                }
                render_tile_layer(gfx, &self.layer_clip, visuals, color, params);
            }
            TileKind::Tele { numbers, .. } => {
                render_tile_layer(gfx, &self.layer_clip, visuals, color, params);
                if params.render_text
                    && let Some(numbers) = numbers
                {
                    let t = images.get_overlay_center(gfx);
                    gfx.texture_set(t);
                    render_tile_layer(gfx, &self.layer_clip, &numbers.0, color, params);
                }
            }
            TileKind::Speedup {
                force, max_speed, ..
            } => {
                // the arrow, clamped to the edge of the arrow image
                gfx.wrap_clamp();
                let t = images.get_speedup_arrow(gfx);
                use_texture(gfx, t);
                render_tile_layer(gfx, &self.layer_clip, visuals, color, params);
                gfx.wrap_normal();

                if params.render_text {
                    if let Some(force) = force {
                        let t = images.get_overlay_bottom(gfx);
                        gfx.texture_set(t);
                        render_tile_layer(gfx, &self.layer_clip, &force.0, color, params);
                    }
                    if let Some(max_speed) = max_speed {
                        let t = images.get_overlay_top(gfx);
                        gfx.texture_set(t);
                        render_tile_layer(gfx, &self.layer_clip, &max_speed.0, color, params);
                    }
                }
            }
            TileKind::Switch {
                number_top,
                number_bottom,
                ..
            } => {
                render_tile_layer(gfx, &self.layer_clip, visuals, color, params);
                if params.render_text {
                    if let Some(top) = number_top {
                        let t = images.get_overlay_top(gfx);
                        gfx.texture_set(t);
                        render_tile_layer(gfx, &self.layer_clip, &top.0, color, params);
                    }
                    if let Some(bottom) = number_bottom {
                        let t = images.get_overlay_bottom(gfx);
                        gfx.texture_set(t);
                        render_tile_layer(gfx, &self.layer_clip, &bottom.0, color, params);
                    }
                }
            }
        }
    }

    /// `RenderTileLayerNoTileBuffer`.
    fn render_no_tile_buffer(
        &mut self,
        rm: &mut RenderMap,
        color: ColorRgba,
        params: &RenderLayerParams,
    ) {
        let (w, h) = (self.layer.width, self.layer.height);
        let extend = if params.render_tile_border {
            TILERENDERFLAG_EXTEND
        } else {
            0
        };
        let overlay_flags = (if params.render_text {
            OVERLAYRENDERFLAG_TEXT
        } else {
            0
        }) | (if params.render_invalid_tiles {
            OVERLAYRENDERFLAG_EDITOR
        } else {
            0
        });
        match &mut self.kind {
            TileKind::Design { tiles } => {
                let tiles = tiles.as_deref().expect("tile data");
                if color.a > 254.0 / 255.0 {
                    rm.graphics.blend_none();
                    rm.render_tilemap(tiles, w, h, 32.0, color, extend | LAYERRENDERFLAG_OPAQUE);
                    rm.graphics.blend_normal();
                    rm.render_tilemap(
                        tiles,
                        w,
                        h,
                        32.0,
                        color,
                        extend | LAYERRENDERFLAG_TRANSPARENT,
                    );
                } else {
                    rm.render_tilemap(tiles, w, h, 32.0, color, extend);
                }
            }
            TileKind::Game { tiles } => {
                if params.render_tile_border {
                    // air inside, death outside
                    let d = BORDER_RENDER_DISTANCE;
                    let border_color = multiply(color, death_border_color(rm.config));
                    rm.render_tile_rectangle(
                        -d,
                        -d,
                        w.wrapping_add(2 * d),
                        h.wrapping_add(2 * d),
                        TILE_AIR as u8,
                        TILE_DEATH as u8,
                        32.0,
                        border_color,
                    );
                }
                rm.render_tilemap(
                    tiles.as_deref().expect("tile data"),
                    w,
                    h,
                    32.0,
                    color,
                    extend,
                );
            }
            TileKind::Front { tiles } => {
                rm.render_tilemap(
                    tiles.as_deref().expect("tile data"),
                    w,
                    h,
                    32.0,
                    color,
                    extend,
                );
            }
            TileKind::Tele { tiles, .. } => {
                let tiles = tiles.as_deref().expect("tele data");
                rm.render_telemap(tiles, w, h, 32.0, color, params.render_tile_border);
                rm.render_tele_overlay(tiles, w, h, 32.0, overlay_flags, color.a);
            }
            TileKind::Speedup { tiles, .. } => {
                rm.render_speedup_overlay(
                    tiles.as_deref().expect("speedup data"),
                    w,
                    h,
                    32.0,
                    overlay_flags,
                    color.a,
                );
            }
            TileKind::Switch { tiles, .. } => {
                let tiles = tiles.as_deref().expect("switch data");
                rm.render_switchmap(tiles, w, h, 32.0, color, params.render_tile_border);
                rm.render_switch_overlay(tiles, w, h, 32.0, overlay_flags, color.a);
            }
            TileKind::Tune { tiles, mapper } => {
                let tiles = tiles.as_deref().expect("tune data");
                rm.render_tunemap(
                    tiles,
                    w,
                    h,
                    32.0,
                    color,
                    params.render_tile_border,
                    Some(mapper),
                );
            }
        }
    }
}

/// `CRenderLayerQuads::CQuadCluster`: consecutive quads drawn by one call;
/// grouped clusters share their envelopes.
#[derive(Clone, Debug)]
struct QuadCluster {
    grouped: bool,
    start_index: i32,
    num_quads: i32,
    pos_env: i32,
    pos_env_offset: f32,
    color_env: i32,
    color_env_offset: f32,
    quad_render_info: Vec<QuadRenderInfo>,
    clip_region: Option<ClipRegion>,
}

/// `CRenderLayerQuads`.
#[derive(Clone, Debug)]
pub struct QuadLayer {
    group_id: i32,
    layer_id: i32,
    flags: i32,
    tile_and_quad_buffering: bool,
    layer: MapItemLayerQuads,
    quads: Option<Vec<Quad>>,
    texture: TextureHandle,
    /// `m_VisualQuad` (its buffer container index).
    visual: Option<i32>,
    clusters: Vec<QuadCluster>,
    layer_clip: Option<ClipRegion>,
}

/// `CTmpQuadVertexTextured` / `CTmpQuadVertex` written into `out`.
fn put_quad_vertex(out: &mut Vec<u8>, quad: &Quad, point: usize, textured: bool) {
    for v in [
        fx2f(quad.points[point].x),
        fx2f(quad.points[point].y),
        fx2f(quad.points[4].x),
        fx2f(quad.points[4].y),
    ] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    let c = quad.colors[point];
    out.extend_from_slice(&[c.r as u8, c.g as u8, c.b as u8, c.a as u8]);
    if textured {
        out.extend_from_slice(&fx2f(quad.texcoords[point].x).to_le_bytes());
        out.extend_from_slice(&fx2f(quad.texcoords[point].y).to_le_bytes());
    }
}

impl QuadLayer {
    /// `CRenderLayerQuads(GroupId, LayerId, Flags, pLayerQuads)`.
    pub(crate) fn new(group_id: i32, layer_id: i32, flags: i32, layer: MapItemLayerQuads) -> Self {
        QuadLayer {
            group_id,
            layer_id,
            flags,
            tile_and_quad_buffering: true,
            layer,
            quads: None,
            texture: TextureHandle::default(),
            visual: None,
            clusters: Vec::new(),
            layer_clip: None,
        }
    }

    /// `IsValid`.
    pub fn is_valid(&self) -> bool {
        self.layer.num_quads > 0 && self.quads.is_some()
    }

    /// `OnInit`: reads the quads if the data holds them all.
    pub(crate) fn on_init(&mut self, ctx: &mut LoadContext) {
        self.tile_and_quad_buffering = ctx.tile_and_quad_buffering;
        let data_size = ctx.map.data_size(self.layer.data);
        let num = self.layer.num_quads;
        if num > 0 && data_size / size_of::<Quad>() as i32 >= num {
            self.quads = copy_tiles(ctx.map, self.layer.data, num as usize);
        }
    }

    /// `Init`: builds the clusters, their clip regions and the quad buffer.
    pub(crate) fn init(&mut self, ctx: &mut LoadContext) {
        ctx.init_callback(self.group_id, self.layer_id);
        let image = self.layer.image;
        let textured = image >= 0 && image < ctx.images.num();
        self.texture = if textured {
            ctx.images.get(image)
        } else {
            TextureHandle::default()
        };

        let quads = self.quads.as_deref().expect("quad data");
        let num_quads = self.layer.num_quads;

        if !ctx.gfx.is_quad_buffering_enabled() || !ctx.tile_and_quad_buffering {
            // clip region for unbuffered backends
            let mut cluster = QuadCluster {
                grouped: false,
                start_index: 0,
                num_quads,
                // unused, the cluster is not grouped
                pos_env: -1,
                pos_env_offset: 0.0,
                color_env: -1,
                color_env_offset: 0.0,
                quad_render_info: Vec::new(),
                clip_region: None,
            };
            calculate_clipping(&mut self.layer_clip, quads, ctx.extrema, &mut cluster);
            return;
        }

        self.visual = Some(-1);

        self.clusters.clear();
        let mut quad_start = 0;
        while quad_start < num_quads {
            let first = &quads[quad_start as usize];
            let mut cluster = QuadCluster {
                grouped: true,
                start_index: quad_start,
                num_quads: 0,
                pos_env: first.pos_env,
                pos_env_offset: first.pos_env_offset as f32,
                color_env: first.color_env,
                color_env_offset: first.color_env_offset as f32,
                quad_render_info: Vec::new(),
                clip_region: None,
            };

            let mut quad_offset = 0;
            for cluster_id in 0..num_quads - quad_start {
                let quad = &quads[(quad_start + cluster_id) as usize];
                // the int offsets compare as floats
                let is_grouped = cluster.grouped
                    && quad.color_env == cluster.color_env
                    && quad.color_env_offset as f32 == cluster.color_env_offset
                    && quad.pos_env == cluster.pos_env
                    && quad.pos_env_offset as f32 == cluster.pos_env_offset;

                // at the gpu batch limit an ungrouped cluster is closed
                if cluster_id >= GRAPHICS_MAX_QUADS_RENDER_COUNT as i32 && !is_grouped {
                    break;
                }
                quad_offset += 1;
                cluster.grouped = is_grouped;
            }
            cluster.num_quads = quad_offset;

            // render infos for envelope-less quads; grouped quads share one
            let n = if cluster.grouped {
                1
            } else {
                cluster.num_quads as usize
            };
            let initial = QuadRenderInfo {
                color: ColorRgba::new(1.0, 1.0, 1.0, 1.0).into(),
                offsets: Vec2::new(0.0, 0.0),
                rotation: 0.0,
                padding: 0.0,
            };
            cluster.quad_render_info = vec![initial; n];

            calculate_clipping(&mut self.layer_clip, quads, ctx.extrema, &mut cluster);

            self.clusters.push(cluster);
            quad_start += quad_offset;
        }

        // the vertices, in quad corner order 0, 1, 3, 2
        let mut data = Vec::with_capacity(quads.len() * if textured { 112 } else { 80 });
        for quad in quads {
            for point in [0, 1, 3, 2] {
                put_quad_vertex(&mut data, quad, point, textured);
            }
        }

        if !data.is_empty() {
            let buffer_object_index = ctx.gfx.create_buffer_object(&data, 0);
            let mut attributes = vec![
                BufferAttribute {
                    data_type_count: 4,
                    ty: graphics_type::FLOAT,
                    normalized: false,
                    offset: 0,
                    func_type: 0,
                },
                BufferAttribute {
                    data_type_count: 4,
                    ty: graphics_type::UNSIGNED_BYTE,
                    normalized: true,
                    offset: 16,
                    func_type: 0,
                },
            ];
            if textured {
                attributes.push(BufferAttribute {
                    data_type_count: 2,
                    ty: graphics_type::FLOAT,
                    normalized: false,
                    offset: 20,
                    func_type: 0,
                });
            }
            let info = BufferContainerInfo {
                stride: if textured { 112 / 4 } else { 80 / 4 },
                vert_buffer_binding_index: buffer_object_index,
                attributes,
            };
            self.visual = Some(ctx.gfx.create_buffer_container(&info));
            ctx.gfx
                .indices_num_required_notify((num_quads as u32).wrapping_mul(6));
        }
    }

    /// `Unload`.
    pub(crate) fn unload(&mut self, gfx: &mut Graphics) {
        if let Some(mut index) = self.visual.take() {
            gfx.delete_buffer_container(&mut index, true);
        }
    }

    /// `RenderQuadLayer`: the buffered quad clusters with their envelopes.
    fn render_quad_layer(
        &mut self,
        rm: &mut RenderMap,
        env_eval: &dyn EnvelopeEval,
        alpha: f32,
        params: &RenderLayerParams,
    ) {
        let Some(container) = self.visual else {
            panic!("bad optional access: quad layer has no visuals")
        };
        if container == -1 {
            return; // no visuals were created
        }
        let quads = self.quads.as_deref().expect("quad data");

        for cluster in &mut self.clusters {
            if !is_visible_in_clip_region(rm.graphics, &cluster.clip_region) {
                continue;
            }

            if !cluster.grouped {
                let mut any_visible = false;
                for i in 0..cluster.num_quads {
                    let quad = &quads[(cluster.start_index + i) as usize];

                    let mut color = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
                    if quad.color_env >= 0 {
                        env_eval.envelope_eval(
                            quad.color_env_offset,
                            quad.color_env,
                            &mut color,
                            4,
                        );
                    }
                    color.a *= alpha;

                    let info = &mut cluster.quad_render_info[i as usize];
                    if color.a < 0.0 {
                        color.a = 0.0;
                    }
                    info.color = color.into();

                    if color.a > 0.0 {
                        any_visible = true;
                        let mut position = ColorRgba::new(0.0, 0.0, 0.0, 0.0);
                        env_eval.envelope_eval(quad.pos_env_offset, quad.pos_env, &mut position, 3);
                        info.offsets.x = position.r;
                        info.offsets.y = position.g;
                        info.rotation = position.b / 180.0 * PI;
                    }
                }
                if any_visible {
                    rm.graphics.render_quad_layer(
                        container,
                        &cluster.quad_render_info,
                        cluster.num_quads as usize,
                        cluster.start_index,
                        false,
                    );
                }
            } else {
                let mut color = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
                if cluster.color_env >= 0 {
                    env_eval.envelope_eval(
                        cluster.color_env_offset as i32,
                        cluster.color_env,
                        &mut color,
                        4,
                    );
                }
                color.a *= alpha;
                if color.a <= 0.0 {
                    continue;
                }
                let info = &mut cluster.quad_render_info[0];
                info.color = color.into();

                if cluster.pos_env >= 0 {
                    let mut position = ColorRgba::new(0.0, 0.0, 0.0, 0.0);
                    env_eval.envelope_eval(
                        cluster.pos_env_offset as i32,
                        cluster.pos_env,
                        &mut position,
                        3,
                    );
                    info.offsets.x = position.r;
                    info.offsets.y = position.g;
                    info.rotation = position.b / 180.0 * PI;
                }
                rm.graphics.render_quad_layer(
                    container,
                    &cluster.quad_render_info,
                    cluster.num_quads as usize,
                    cluster.start_index,
                    true,
                );
            }
        }

        if params.debug_render_cluster_clips {
            for cluster in &self.clusters {
                if !is_visible_in_clip_region(rm.graphics, &cluster.clip_region) {
                    continue;
                }
                let Some(clip) = cluster.clip_region else {
                    continue;
                };
                let label = format!(
                    "Group {}, quad layer {}, quad start {}, grouped {}",
                    self.group_id, self.layer_id, cluster.start_index, cluster.grouped as i32
                );
                rm.render_debug_clip(
                    clip.x,
                    clip.y,
                    clip.width,
                    clip.height,
                    ColorRgba::new(1.0, 0.0, 1.0, 1.0),
                    params.zoom,
                    &label,
                );
            }
        }
    }

    /// `Render`.
    fn render(
        &mut self,
        rm: &mut RenderMap,
        env_eval: &dyn EnvelopeEval,
        params: &RenderLayerParams,
    ) {
        use_texture(rm.graphics, self.texture);

        let force = params.render_type == RenderType::BackgroundForce
            || params.render_type == RenderType::FullDesign;
        let alpha = if force {
            1.0
        } else {
            (100 - params.entity_overlay_val) as f32 / 100.0
        };
        if !rm.graphics.is_quad_buffering_enabled() || !self.tile_and_quad_buffering {
            let quads = self.quads.as_deref().expect("quad data");
            let n = (self.layer.num_quads.max(0) as usize).min(quads.len());
            rm.force_render_quads(&quads[..n], env_eval, alpha);
        } else {
            self.render_quad_layer(rm, env_eval, alpha, params);
        }

        if params.debug_render_quad_clips
            && let Some(clip) = self.layer_clip
        {
            let label = format!("Group {}, quad layer {}", self.group_id, self.layer_id);
            rm.render_debug_clip(
                clip.x,
                clip.y,
                clip.width,
                clip.height,
                ColorRgba::new(1.0, 0.0, 0.5, 1.0),
                params.zoom,
                &label,
            );
        }
    }

    /// `DoRender`.
    fn do_render(&self, gfx: &Graphics, config: &RenderConfig, params: &RenderLayerParams) -> bool {
        // entities only
        if params.entity_overlay_val == 100 && params.render_type != RenderType::BackgroundForce {
            return false;
        }
        // detail layers
        if self.flags & LAYERFLAG_DETAIL != 0
            && config.gfx_high_detail == 0
            && params.render_type != RenderType::FullDesign
        {
            return false;
        }
        // this option only hides quads in the background
        if (params.render_type == RenderType::Background
            || params.render_type == RenderType::BackgroundForce)
            && config.cl_show_quads == 0
        {
            return false;
        }
        is_visible_in_clip_region(gfx, &self.layer_clip)
    }
}

/// `CalculateQuadClipping`: the offset range of the cluster's quads,
/// `None` when an envelope's extrema are unknown.
fn calculate_quad_clipping(
    quads: &[Quad],
    extrema: &EnvelopeExtrema,
    cluster: &QuadCluster,
) -> Option<([f32; 2], [f32; 2])> {
    // early exit for grouped clusters
    if cluster.grouped && !extrema.get(cluster.pos_env).available {
        return None;
    }

    let mut min = [f32::MAX; 2];
    let mut max = [f32::MIN; 2];

    for quad_id in cluster.start_index..cluster.start_index + cluster.num_quads {
        let quad = &quads[quad_id as usize];
        let ext = extrema.get(quad.pos_env);
        if !ext.available {
            return None;
        }

        let channel = |p: &IVec2, c: usize| if c == 0 { p.x } else { p.y };
        if !ext.rotating {
            for point in &quad.points[..4] {
                for c in 0..2 {
                    let mut offset_min = fx2f(channel(point, c));
                    let mut offset_max = fx2f(channel(point, c));
                    // envelope offsets for every ungrouped quad
                    if !cluster.grouped && quad.pos_env >= 0 {
                        offset_min += fx2f(ext.minima[c]);
                        offset_max += fx2f(ext.maxima[c]);
                    }
                    min[c] = min_f(min[c], offset_min);
                    max[c] = max_f(max[c], offset_max);
                }
            }
        } else {
            let center = Vec2::new(fx2f(quad.points[4].x), fx2f(quad.points[4].y));
            let mut max_distance = 0.0f32;
            for point in &quad.points[..4] {
                let p = Vec2::new(fx2f(point.x), fx2f(point.y));
                let distance = (center - p).length();
                max_distance = max_f(distance, max_distance);
            }
            for c in 0..2 {
                let center_c = if c == 0 { center.x } else { center.y };
                let mut offset_min = center_c - max_distance;
                let mut offset_max = center_c + max_distance;
                if !cluster.grouped && quad.pos_env >= 0 {
                    offset_min += fx2f(ext.minima[c]);
                    offset_max += fx2f(ext.maxima[c]);
                }
                min[c] = min_f(min[c], offset_min);
                max[c] = max_f(max[c], offset_max);
            }
        }
    }

    // envelope offsets of the quad group
    if cluster.grouped && cluster.pos_env >= 0 {
        let ext = extrema.get(cluster.pos_env);
        for c in 0..2 {
            min[c] += fx2f(ext.minima[c]);
            max[c] += fx2f(ext.maxima[c]);
        }
    }
    Some((min, max))
}

/// `CalculateClipping`: the cluster's clip region, merged into the layer's.
fn calculate_clipping(
    layer_clip: &mut Option<ClipRegion>,
    quads: &[Quad],
    extrema: &EnvelopeExtrema,
    cluster: &mut QuadCluster,
) {
    let Some((min, max)) = calculate_quad_clipping(quads, extrema, cluster) else {
        return;
    };
    let clip = ClipRegion {
        x: min[0],
        width: max[0] - min[0],
        y: min[1],
        height: max[1] - min[1],
    };
    cluster.clip_region = Some(clip);

    match layer_clip {
        None => *layer_clip = Some(clip),
        Some(layer) => {
            let right = max_f(clip.x + clip.width, layer.x + layer.width);
            let bottom = max_f(clip.y + clip.height, layer.y + layer.height);
            layer.x = min_f(clip.x, layer.x);
            layer.y = min_f(clip.y, layer.y);
            layer.width = right - layer.x;
            layer.height = bottom - layer.y;
        }
    }
}

/// `CRenderLayer`: a group or a layer of the map renderer.
#[derive(Clone, Debug)]
pub enum RenderLayer {
    Group(GroupLayer),
    Tile(Box<TileLayer>),
    Quads(Box<QuadLayer>),
}

impl RenderLayer {
    /// `IsGroup`.
    pub fn is_group(&self) -> bool {
        matches!(self, RenderLayer::Group(_))
    }

    /// `IsValid`.
    pub fn is_valid(&self) -> bool {
        match self {
            RenderLayer::Group(_) => true,
            RenderLayer::Tile(t) => t.is_valid(),
            RenderLayer::Quads(q) => q.is_valid(),
        }
    }

    /// `GetGroup`.
    pub fn group(&self) -> i32 {
        match self {
            RenderLayer::Group(g) => g.group_id,
            RenderLayer::Tile(t) => t.group_id,
            RenderLayer::Quads(q) => q.group_id,
        }
    }

    pub(crate) fn on_init(&mut self, ctx: &mut LoadContext) {
        match self {
            RenderLayer::Group(_) => {}
            RenderLayer::Tile(t) => t.on_init(ctx),
            RenderLayer::Quads(q) => q.on_init(ctx),
        }
    }

    pub(crate) fn init(&mut self, ctx: &mut LoadContext) {
        match self {
            RenderLayer::Group(_) => {}
            RenderLayer::Tile(t) => t.init(ctx),
            RenderLayer::Quads(q) => q.init(ctx),
        }
    }

    /// `DoRender`.
    pub(crate) fn do_render(&self, rm: &mut RenderMap, params: &RenderLayerParams) -> bool {
        match self {
            RenderLayer::Group(g) => g.do_render(rm, params),
            RenderLayer::Tile(t) => t.do_render(rm.config, params),
            RenderLayer::Quads(q) => q.do_render(rm.graphics, rm.config, params),
        }
    }

    /// `Render`.
    pub(crate) fn render(
        &mut self,
        rm: &mut RenderMap,
        images: &mut dyn MapImages,
        env_eval: &dyn EnvelopeEval,
        params: &RenderLayerParams,
    ) {
        match self {
            RenderLayer::Group(g) => g.render(rm.graphics, params),
            RenderLayer::Tile(t) => t.render(rm, images, env_eval, params),
            RenderLayer::Quads(q) => q.render(rm, env_eval, params),
        }
    }

    /// `Unload`.
    pub(crate) fn unload(&mut self, gfx: &mut Graphics) {
        match self {
            RenderLayer::Group(_) => {}
            RenderLayer::Tile(t) => t.unload(gfx),
            RenderLayer::Quads(q) => q.unload(gfx),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tex_coords_table_matches_flag_rotations() {
        // no flags: identity
        assert_eq!(TEX_COORDS_TABLE[0].tex_x, [0, 1, 1, 0]);
        assert_eq!(TEX_COORDS_TABLE[0].tex_y, [0, 0, 1, 1]);
        // x flip
        assert_eq!(TEX_COORDS_TABLE[1].tex_x, [1, 0, 0, 1]);
        // y flip
        assert_eq!(TEX_COORDS_TABLE[2].tex_y, [1, 1, 0, 0]);
        // rotation (bit 2): rotate by 3
        assert_eq!(TEX_COORDS_TABLE[4].tex_x, [0, 0, 1, 1]);
        assert_eq!(TEX_COORDS_TABLE[4].tex_y, [1, 0, 0, 1]);
    }

    #[test]
    fn tile_visual_keeps_draw_bit_apart_from_offset() {
        let mut v = TileVisual::default();
        v.set_index_buffer_byte_offset(5);
        assert!(!v.do_draw());
        v.draw(true);
        assert!(v.do_draw());
        assert_eq!(v.index_buffer_byte_offset(), 5 * 6 * 4);
        v.add_index_buffer_byte_offset(3);
        assert!(v.do_draw());
        assert_eq!(v.index_buffer_byte_offset(), 8 * 6 * 4);
        // bit 29 and up survive the 0xEFFFFFFF mask like in the original
        v.set_index_buffer_byte_offset(0x2000_0000);
        assert_eq!(v.index_buffer_byte_offset(), u64::from(0x2000_0000u32) * 24);
    }
}
