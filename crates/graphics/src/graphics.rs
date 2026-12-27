//! `CGraphics_Threaded` (`engine/client/graphics_threaded.cpp`,
//! `graphics_threaded_sprites.cpp`) together with the non-virtual helpers of
//! `IGraphics` (`engine/graphics.{h,cpp}`).

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use renet_image::manipulation::{convert_to_rgba_alloc, highest_bit, resize_image};
use renet_image::png::{
    PNGLITE_BIT_DEPTH, PNGLITE_COLOR_TYPE, PNGLITE_COMPRESSION_TYPE, PNGLITE_FILTER_TYPE,
    PNGLITE_INTERLACE_TYPE, load_png, load_png_file, save_png_file,
};
use renet_image::{ColorRgba, ImageFormat, ImageInfo};
use renet_protocol::data_types::DataSprite;

use crate::backend::{Backend, BackendCaps, BackendInit, error_code, init_flag};
use crate::command::{
    BUFFER_OBJECT_CREATE_FLAGS_ONE_TIME_USE_BIT, BlendMode, BufferAttribute,
    CMD_BUFFER_CMD_BUFFER_SIZE, CMD_BUFFER_DATA_BUFFER_SIZE, CPP_ATTRIBUTE_SIZE,
    CPP_TILE_DRAW_SIZE, Color8, ColorF, Command, CommandBuffer, GRAPHICS_MAX_QUADS_RENDER_COUNT,
    MAX_TEXTURES, MAX_VERTICES, PrimitiveType, QuadRenderInfo, QuadVertex, RenderSpriteInfo,
    Semaphore, State, Vertex, VertexTex3D, VertexTex3DStream, WrapMode, graphics_type,
    texture_flag,
};
use crate::config::GfxConfig;
use crate::math::{IVec2, PI, Vec2};
use crate::screen::{ScreenRect, map_screen_to_world};

/// `IGraphics::TEXLOAD_TO_3D_TEXTURE`.
pub const TEXLOAD_TO_3D_TEXTURE: i32 = 1 << 0;
/// `IGraphics::TEXLOAD_TO_2D_ARRAY_TEXTURE`.
pub const TEXLOAD_TO_2D_ARRAY_TEXTURE: i32 = 1 << 1;
/// `IGraphics::TEXLOAD_NO_2D_TEXTURE`.
pub const TEXLOAD_NO_2D_TEXTURE: i32 = 1 << 2;

/// `IGraphics::SPRITE_FLAG_*`.
pub const SPRITE_FLAG_FLIP_Y: i32 = 1;
pub const SPRITE_FLAG_FLIP_X: i32 = 2;

/// `IGraphics::CORNER_*`.
pub struct Corners;
impl Corners {
    pub const NONE: i32 = 0;
    pub const TL: i32 = 1;
    pub const TR: i32 = 2;
    pub const BL: i32 = 4;
    pub const BR: i32 = 8;
    pub const T: i32 = Self::TL | Self::TR;
    pub const B: i32 = Self::BL | Self::BR;
    pub const R: i32 = Self::TR | Self::BR;
    pub const L: i32 = Self::TL | Self::BL;
    pub const ALL: i32 = Self::T | Self::B;
}

/// `IStorage::TYPE_SAVE`.
pub const STORAGE_TYPE_SAVE: i32 = 0;

/// `IGraphics::CTextureHandle`: a texture slot, `-1` when invalid, `0` for
/// the null texture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureHandle(i32);

impl Default for TextureHandle {
    fn default() -> Self {
        TextureHandle(-1)
    }
}

impl TextureHandle {
    pub fn is_valid(self) -> bool {
        self.0 >= 0
    }
    pub fn is_null_texture(self) -> bool {
        self.0 == 0
    }
    pub fn id(self) -> i32 {
        self.0
    }
    pub fn invalidate(&mut self) {
        self.0 = -1;
    }
}

/// `CVideoMode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VideoMode {
    pub canvas_width: i32,
    pub canvas_height: i32,
    pub window_width: i32,
    pub window_height: i32,
    pub refresh_rate: i32,
}

/// `SWarning`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    pub title: String,
    pub msg: String,
    pub auto_hide: bool,
}

impl Warning {
    fn new(msg: String) -> Self {
        Warning {
            title: String::new(),
            msg: c_truncate(msg, 256),
            auto_hide: true,
        }
    }
}

/// `IGraphics::CLineItem`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LineItem {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl LineItem {
    pub fn new(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        LineItem { x0, y0, x1, y1 }
    }
}

/// `IGraphics::CLineItemBatch`.
#[derive(Clone, Debug)]
pub struct LineItemBatch {
    items: [LineItem; 256],
    num_items: usize,
}

impl Default for LineItemBatch {
    fn default() -> Self {
        LineItemBatch {
            items: [LineItem::default(); 256],
            num_items: 0,
        }
    }
}

/// `IGraphics::CFreeformItem`: a quad given by its four corners
/// (top left, top right, bottom left, bottom right).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FreeformItem {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
    pub x3: f32,
    pub y3: f32,
}

impl FreeformItem {
    #[allow(clippy::too_many_arguments)]
    pub fn new(x0: f32, y0: f32, x1: f32, y1: f32, x2: f32, y2: f32, x3: f32, y3: f32) -> Self {
        FreeformItem {
            x0,
            y0,
            x1,
            y1,
            x2,
            y2,
            x3,
            y3,
        }
    }
}

/// `IGraphics::CQuadItem`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct QuadItem {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl QuadItem {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        QuadItem {
            x,
            y,
            width,
            height,
        }
    }
}

/// `SBufferContainerInfo`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BufferContainerInfo {
    pub stride: i32,
    pub vert_buffer_binding_index: i32,
    pub attributes: Vec<BufferAttribute>,
}

/// Where a game asset file comes from (`IStorage`, as far as graphics uses it).
pub trait Storage {
    /// `OpenFile(..., IOFLAG_READ, StorageType)`.
    fn open_read(&self, filename: &str, storage_type: i32) -> Option<Box<dyn Read>>;
    /// `OpenFile(..., IOFLAG_WRITE, StorageType, aWholePath)`: the file and
    /// its full path (the path is reported even if opening failed).
    fn open_write(
        &self,
        filename: &str,
        storage_type: i32,
    ) -> (Option<Box<dyn Write + Send>>, String);
}

/// `str_copy`/`str_format` into a `char[size]`: at most `size - 1` bytes,
/// never splitting a UTF-8 sequence.
fn c_truncate(mut s: String, size: usize) -> String {
    if s.len() > size - 1 {
        let mut end = size - 1;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
    }
    s
}

/// `Localize`: no language is loaded by the graphics layer itself.
fn localize(s: &str) -> &str {
    s
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drawing {
    None,
    Quads,
    Lines,
    Triangles,
}

#[derive(Clone, Copy, Debug)]
struct VertexArrayInfo {
    associated_buffer_object_index: i32,
    free_index: i32,
}

/// `SQuadContainer::SQuad`.
type Quad = [Vertex; 4];

#[derive(Clone, Debug)]
struct QuadContainer {
    quads: Vec<Quad>,
    quad_buffer_object_index: i32,
    quad_buffer_container_index: i32,
    free_index: i32,
    automatic_upload: bool,
}

impl QuadContainer {
    fn new(automatic_upload: bool) -> Self {
        QuadContainer {
            quads: Vec::new(),
            quad_buffer_object_index: -1,
            quad_buffer_container_index: -1,
            free_index: -1,
            automatic_upload,
        }
    }
}

/// `g_aFakeModes`: the modes offered with `gfx_display_all_video_modes`.
const FAKE_MODES: [(i32, i32); 34] = [
    (8192, 4320),
    (7680, 4320),
    (5120, 2880),
    (4096, 2160),
    (3840, 2160),
    (2560, 1440),
    (2048, 1536),
    (1920, 2400),
    (1920, 1440),
    (1920, 1200),
    (1920, 1080),
    (1856, 1392),
    (1800, 1440),
    (1792, 1344),
    (1680, 1050),
    (1600, 1200),
    (1600, 1000),
    (1440, 1050),
    (1440, 900),
    (1400, 1050),
    (1368, 768),
    (1280, 1024),
    (1280, 960),
    (1280, 800),
    (1280, 768),
    (1152, 864),
    (1024, 768),
    (1024, 600),
    (800, 600),
    (768, 576),
    (720, 400),
    (640, 480),
    (400, 300),
    (320, 240),
];

/// `CRoundedRect`.
struct RoundedRect {
    freeform: Vec<FreeformItem>,
    freeform_corners: Vec<i32>,
    quads: Vec<QuadItem>,
}

/// `GetRoundedRect`.
fn rounded_rect(x: f32, y: f32, w: f32, h: f32, r: f32, corners: i32) -> RoundedRect {
    const NUM_SEGMENTS: i32 = 8;
    let mut rect = RoundedRect {
        freeform: Vec::new(),
        freeform_corners: Vec::new(),
        quads: Vec::new(),
    };
    let segments_angle = PI / 2.0 / NUM_SEGMENTS as f32;

    let mut i = 0;
    while i < NUM_SEGMENTS {
        let a1 = i as f32 * segments_angle;
        let a2 = (i + 1) as f32 * segments_angle;
        let a3 = (i + 2) as f32 * segments_angle;
        let (ca1, ca2, ca3) = (a1.cos(), a2.cos(), a3.cos());
        let (sa1, sa2, sa3) = (a1.sin(), a2.sin(), a3.sin());

        if corners & Corners::TL != 0 {
            rect.freeform_corners.push(Corners::TL);
            rect.freeform.push(FreeformItem::new(
                x + r,
                y + r,
                x + (1.0 - ca1) * r,
                y + (1.0 - sa1) * r,
                x + (1.0 - ca3) * r,
                y + (1.0 - sa3) * r,
                x + (1.0 - ca2) * r,
                y + (1.0 - sa2) * r,
            ));
        }
        if corners & Corners::TR != 0 {
            rect.freeform_corners.push(Corners::TR);
            rect.freeform.push(FreeformItem::new(
                x + w - r,
                y + r,
                x + w - r + ca1 * r,
                y + (1.0 - sa1) * r,
                x + w - r + ca3 * r,
                y + (1.0 - sa3) * r,
                x + w - r + ca2 * r,
                y + (1.0 - sa2) * r,
            ));
        }
        if corners & Corners::BL != 0 {
            rect.freeform_corners.push(Corners::BL);
            rect.freeform.push(FreeformItem::new(
                x + r,
                y + h - r,
                x + (1.0 - ca1) * r,
                y + h - r + sa1 * r,
                x + (1.0 - ca3) * r,
                y + h - r + sa3 * r,
                x + (1.0 - ca2) * r,
                y + h - r + sa2 * r,
            ));
        }
        if corners & Corners::BR != 0 {
            rect.freeform_corners.push(Corners::BR);
            rect.freeform.push(FreeformItem::new(
                x + w - r,
                y + h - r,
                x + w - r + ca1 * r,
                y + h - r + sa1 * r,
                x + w - r + ca3 * r,
                y + h - r + sa3 * r,
                x + w - r + ca2 * r,
                y + h - r + sa2 * r,
            ));
        }
        i += 2;
    }

    rect.quads
        .push(QuadItem::new(x + r, y + r, w - r * 2.0, h - r * 2.0)); // center
    rect.quads.push(QuadItem::new(x + r, y, w - r * 2.0, r)); // top
    rect.quads
        .push(QuadItem::new(x + r, y + h - r, w - r * 2.0, r)); // bottom
    rect.quads.push(QuadItem::new(x, y + r, r, h - r * 2.0)); // left
    rect.quads
        .push(QuadItem::new(x + w - r, y + r, r, h - r * 2.0)); // right

    if corners & Corners::TL == 0 {
        rect.quads.push(QuadItem::new(x, y, r, r));
    }
    if corners & Corners::TR == 0 {
        rect.quads.push(QuadItem::new(x + w, y, -r, r));
    }
    if corners & Corners::BL == 0 {
        rect.quads.push(QuadItem::new(x, y + h, r, -r));
    }
    if corners & Corners::BR == 0 {
        rect.quads.push(QuadItem::new(x + w, y + h, -r, -r));
    }
    rect
}

/// `NormalizeColorComponent`: `[0, 1]` to `0..=255`, rounded to nearest
/// (NaN becomes 0 like the x86 conversion the original compiles to).
fn normalize_color_component(c: f32) -> u8 {
    (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

fn normalize_color(c: ColorRgba) -> Color8 {
    Color8::new(
        normalize_color_component(c.r),
        normalize_color_component(c.g),
        normalize_color_component(c.b),
        normalize_color_component(c.a),
    )
}

/// `Rotate`: rotates the positions around `center` by `rotation`.
fn rotate<V: QuadVertex>(rotation: f32, center: Vec2, points: &mut [V]) {
    let c = rotation.cos();
    let s = rotation.sin();
    for p in points {
        let pos = p.pos_mut();
        let offset = *pos - center;
        pos.x = offset.x * c - offset.y * s + center.x;
        pos.y = offset.x * s + offset.y * c + center.y;
    }
}

/// Which vertex array a quad emitter fills (selects the flush on overflow).
#[derive(Clone, Copy, PartialEq, Eq)]
enum VertexKind {
    Plain,
    Tex3D,
}

/// `IEngineGraphics` implementation: the graphics frontend.
/// See [`Graphics::set_after_run_buffer`].
pub type AfterRunBufferHook = Box<dyn FnMut(&mut dyn Backend)>;

pub struct Graphics {
    // IGraphics
    screen_width: i32,
    screen_height: i32,
    viewport_x: i32,
    drawable_width: i32,
    drawable_height: i32,
    screen_refresh_rate: i32,
    screen_hidpi_scale: f32,
    aspect_override: Option<f32>,
    desktop_size: (i32, i32),

    /// `g_Config` (the gfx part); the frontend writes back what changed.
    pub config: GfxConfig,

    state: State,
    backend: Box<dyn Backend>,
    /// Called after each command buffer the backend ran (the video
    /// recorder reads the presented frame there).
    after_run_buffer: Option<AfterRunBufferHook>,
    caps: BackendCaps,
    text_buffering: bool,

    command_buffer: Option<CommandBuffer>,
    storage: Option<Box<dyn Storage>>,

    cur_index: i32,
    vertices: Vec<Vertex>,
    vertices_tex3d: Vec<VertexTex3DStream>,
    num_vertices: usize,

    color: [Color8; 4],
    texture: [Vec2; 4],

    rotation: f32,
    drawing: Drawing,
    do_screenshot: bool,
    screenshot_name: String,

    null_texture: TextureHandle,

    texture_indices: Vec<i32>,
    first_free_texture: usize,

    warn_pnglite_incompatible_images: bool,
    warnings: Mutex<Vec<Warning>>,

    is_forced_viewport: bool,

    vertex_array_info: Vec<VertexArrayInfo>,
    first_free_vertex_array_info: i32,

    buffer_object_indices: Vec<i32>,
    first_free_buffer_object_index: i32,

    quad_containers: Vec<QuadContainer>,
    first_free_quad_container: i32,

    resize_listeners: Vec<Box<dyn FnMut()>>,
    prop_change_listeners: Vec<Box<dyn FnMut()>>,

    read_pixel_position: IVec2,
    read_pixel_color: Option<Arc<Mutex<ColorRgba>>>,

    fake_modes: Vec<VideoMode>,
    sprite_scale: Vec2,
}

impl Graphics {
    /// `CGraphics_Threaded()` plus `CreateGraphicsBackend`: the frontend over
    /// `backend`, not yet initialized.
    pub fn new(
        config: GfxConfig,
        backend: Box<dyn Backend>,
        storage: Option<Box<dyn Storage>>,
    ) -> Self {
        Graphics {
            screen_width: -1,
            screen_height: -1,
            viewport_x: 0,
            drawable_width: -1,
            drawable_height: -1,
            screen_refresh_rate: -1,
            screen_hidpi_scale: 0.0,
            aspect_override: None,
            desktop_size: (0, 0),
            config,
            state: State {
                blend_mode: BlendMode::Alpha,
                wrap_mode: WrapMode::Repeat,
                texture: -1,
                screen_tl: Vec2::default(),
                screen_br: Vec2::default(),
                clip_enable: false,
                clip_x: 0,
                clip_y: 0,
                clip_w: 0,
                clip_h: 0,
            },
            backend,
            after_run_buffer: None,
            caps: BackendCaps::default(),
            text_buffering: false,
            command_buffer: None,
            storage,
            cur_index: 0,
            vertices: vec![Vertex::default(); MAX_VERTICES],
            vertices_tex3d: vec![VertexTex3DStream::default(); MAX_VERTICES],
            num_vertices: 0,
            color: [Color8::default(); 4],
            texture: [Vec2::default(); 4],
            rotation: 0.0,
            drawing: Drawing::None,
            do_screenshot: false,
            screenshot_name: String::new(),
            null_texture: TextureHandle::default(),
            texture_indices: Vec::new(),
            first_free_texture: 0,
            warn_pnglite_incompatible_images: false,
            warnings: Mutex::new(Vec::new()),
            is_forced_viewport: false,
            vertex_array_info: Vec::new(),
            first_free_vertex_array_info: -1,
            buffer_object_indices: Vec::new(),
            first_free_buffer_object_index: -1,
            quad_containers: Vec::new(),
            first_free_quad_container: -1,
            resize_listeners: Vec::new(),
            prop_change_listeners: Vec::new(),
            read_pixel_position: IVec2::default(),
            read_pixel_color: None,
            fake_modes: FAKE_MODES
                .iter()
                .map(|&(w, h)| VideoMode {
                    canvas_width: w,
                    canvas_height: h,
                    window_width: w,
                    window_height: h,
                    refresh_rate: 0,
                })
                .collect(),
            sprite_scale: Vec2::new(-1.0, -1.0),
        }
    }

    /// The backend, e.g. for tests that inspect what it recorded.
    pub fn backend(&self) -> &dyn Backend {
        &*self.backend
    }

    pub fn backend_mut(&mut self) -> &mut dyn Backend {
        &mut *self.backend
    }

    // ---- IGraphics accessors -------------------------------------------

    pub fn screen_width(&self) -> i32 {
        self.screen_width
    }
    pub fn screen_height(&self) -> i32 {
        self.screen_height
    }
    pub fn screen_size(&self) -> Vec2 {
        Vec2::new(self.screen_width as f32, self.screen_height as f32)
    }
    pub fn raw_screen_aspect(&self) -> f32 {
        self.screen_width as f32 / self.screen_height.max(1) as f32
    }
    pub fn screen_aspect(&self) -> f32 {
        self.aspect_override.unwrap_or_else(|| self.raw_screen_aspect())
    }
    pub fn set_aspect_override(&mut self, aspect: Option<f32>) {
        self.aspect_override = aspect.filter(|a| *a > 0.01);
    }
    pub fn screen_hidpi_scale(&self) -> f32 {
        self.screen_hidpi_scale
    }
    pub fn window_width(&self) -> i32 {
        (self.screen_width as f32 / self.screen_hidpi_scale) as i32
    }
    pub fn window_height(&self) -> i32 {
        (self.screen_height as f32 / self.screen_hidpi_scale) as i32
    }
    pub fn drawable_size(&self) -> Vec2 {
        Vec2::new(self.drawable_width as f32, self.drawable_height as f32)
    }
    pub fn viewport_x(&self) -> i32 {
        self.viewport_x
    }
    pub fn is_forced_viewport(&self) -> bool {
        self.is_forced_viewport
    }

    pub fn is_config_modern_api(&self) -> bool {
        self.backend.is_config_modern_api()
    }
    pub fn is_tile_buffering_enabled(&self) -> bool {
        self.caps.tile_buffering
    }
    pub fn is_quad_buffering_enabled(&self) -> bool {
        self.caps.quad_buffering
    }
    pub fn is_text_buffering_enabled(&self) -> bool {
        self.text_buffering
    }
    pub fn is_quad_container_buffering_enabled(&self) -> bool {
        self.caps.quad_container_buffering
    }
    pub fn uses_2d_texture_arrays(&self) -> bool {
        self.caps.uses_2d_texture_arrays
    }
    pub fn texture_load_flags(&self) -> i32 {
        if self.uses_2d_texture_arrays() {
            TEXLOAD_TO_2D_ARRAY_TEXTURE
        } else {
            TEXLOAD_TO_3D_TEXTURE
        }
    }
    pub fn has_texture_arrays_support(&self) -> bool {
        self.caps.texture_arrays_support
    }

    pub fn texture_memory_usage(&self) -> u64 {
        self.backend.texture_memory_usage()
    }
    pub fn buffer_memory_usage(&self) -> u64 {
        self.backend.buffer_memory_usage()
    }
    pub fn streamed_memory_usage(&self) -> u64 {
        self.backend.streamed_memory_usage()
    }
    pub fn staging_memory_usage(&self) -> u64 {
        self.backend.staging_memory_usage()
    }

    pub fn vendor_string(&self) -> String {
        self.backend.vendor_string()
    }
    pub fn version_string(&self) -> String {
        self.backend.version_string()
    }
    pub fn renderer_string(&self) -> String {
        self.backend.renderer_string()
    }
    pub fn gpus(&self) -> crate::backend::GpuList {
        self.backend.gpus()
    }
    pub fn fatal_error(&self) -> String {
        self.backend.fatal_error()
    }

    // ---- command plumbing ----------------------------------------------

    fn cmd(&mut self) -> &mut CommandBuffer {
        self.command_buffer
            .as_mut()
            .expect("graphics: not initialized")
    }

    /// `AddCmd`: adds the command, kicking a full buffer first; after a kick
    /// the command's payload (`retry_data` bytes) is allocated again in the
    /// fresh buffer (the C++ `FailFunc`).
    fn add_cmd(&mut self, cmd: Command, retry_data: Option<usize>) {
        let cmd = match self.cmd().add_command(cmd) {
            Ok(()) => return,
            Err(cmd) => cmd,
        };
        self.kick_command_buffer();
        if let Some(size) = retry_data {
            assert!(
                self.cmd().alloc_data(size),
                "graphics: failed to run fail handler for command"
            );
        }
        assert!(
            self.cmd().add_command(cmd).is_ok(),
            "graphics: failed to add command to command buffer"
        );
    }

    /// `AllocCommandBufferData`.
    fn alloc_command_buffer_data(&mut self, size: usize) {
        if !self.cmd().alloc_data(size) {
            self.kick_command_buffer();
            assert!(
                self.cmd().alloc_data(size),
                "graphics: failed to allocate data (size {size}) for command buffer"
            );
        }
    }

    /// Sets the hook run after each command buffer the backend ran.
    pub fn set_after_run_buffer(&mut self, hook: Option<AfterRunBufferHook>) {
        self.after_run_buffer = hook;
    }

    /// `KickCommandBuffer`: hands the commands to the backend.
    fn kick_command_buffer(&mut self) {
        let mut buffer = self
            .command_buffer
            .take()
            .expect("graphics: not initialized");
        self.backend.run_buffer(&mut buffer);
        // the threaded backend's `IVideo::Current()->NextVideoFrameThread()`
        if let Some(hook) = self.after_run_buffer.as_mut() {
            hook(&mut *self.backend);
        }

        if let Some(strings) = self.backend.take_warnings() {
            let mut msg = String::new();
            for s in strings {
                msg.push_str(&s);
                msg.push('\n');
            }
            self.add_warning(Warning::new(msg));
        }

        buffer.reset();
        self.command_buffer = Some(buffer);
    }

    fn quad_as_triangle(&self) -> bool {
        self.config.gfx_quad_as_triangle != 0 && !self.caps.use_triangles_as_quad
    }

    /// `FlushVerticesImpl`: the primitive type and count for the vertices
    /// being flushed, or `None` (vertices dropped) outside a begin/end.
    fn flush_prim(&mut self, keep_vertices: bool) -> Option<(usize, PrimitiveType, usize)> {
        if self.num_vertices == 0 {
            return None;
        }
        let num_verts = self.num_vertices;
        if !keep_vertices {
            self.num_vertices = 0;
        }
        let (prim_type, prim_count) = match self.drawing {
            Drawing::Quads if self.quad_as_triangle() => (PrimitiveType::Triangles, num_verts / 3),
            Drawing::Quads => (PrimitiveType::Quads, num_verts / 4),
            Drawing::Lines => (PrimitiveType::Lines, num_verts / 2),
            Drawing::Triangles => (PrimitiveType::Triangles, num_verts / 3),
            Drawing::None => return None,
        };
        Some((num_verts, prim_type, prim_count))
    }

    /// `FlushVertices`.
    pub fn flush_vertices(&mut self, keep_vertices: bool) {
        let Some((num_verts, prim_type, prim_count)) = self.flush_prim(keep_vertices) else {
            return;
        };
        let size = size_of::<Vertex>() * num_verts;
        self.alloc_command_buffer_data(size);
        let cmd = Command::Render {
            state: self.state,
            prim_type,
            prim_count,
            vertices: self.vertices[..num_verts].to_vec(),
        };
        self.add_cmd(cmd, Some(size));
        self.cmd().add_render_calls(1);
    }

    /// `FlushVerticesTex3D`.
    pub fn flush_vertices_tex3d(&mut self) {
        let Some((num_verts, prim_type, prim_count)) = self.flush_prim(false) else {
            return;
        };
        let size = size_of::<VertexTex3DStream>() * num_verts;
        self.alloc_command_buffer_data(size);
        let cmd = Command::RenderTex3D {
            state: self.state,
            prim_type,
            prim_count,
            vertices: self.vertices_tex3d[..num_verts].to_vec(),
        };
        self.add_cmd(cmd, Some(size));
        self.cmd().add_render_calls(1);
    }

    /// `AddVertices`: note that the overflow check adds `count` twice, like
    /// the original.
    fn add_vertices(&mut self, count: usize, kind: VertexKind) {
        self.num_vertices += count;
        if self.num_vertices + count >= MAX_VERTICES {
            match kind {
                VertexKind::Plain => self.flush_vertices(false),
                VertexKind::Tex3D => self.flush_vertices_tex3d(),
            }
        }
    }

    // ---- state ---------------------------------------------------------

    /// `ClipEnable`.
    pub fn clip_enable(&mut self, mut x: i32, mut y: i32, mut w: i32, mut h: i32) {
        if x < 0 {
            w += x;
        }
        if y < 0 {
            h += y;
        }
        x = x.clamp(0, self.screen_width());
        y = y.clamp(0, self.screen_height());
        w = w.clamp(0, self.screen_width() - x);
        h = h.clamp(0, self.screen_height() - y);

        self.state.clip_enable = true;
        self.state.clip_x = x;
        self.state.clip_y = self.screen_height() - (y + h);
        self.state.clip_w = w;
        self.state.clip_h = h;
    }

    pub fn clip_disable(&mut self) {
        self.state.clip_enable = false;
    }

    pub fn blend_none(&mut self) {
        self.state.blend_mode = BlendMode::None;
    }
    pub fn blend_normal(&mut self) {
        self.state.blend_mode = BlendMode::Alpha;
    }
    pub fn blend_additive(&mut self) {
        self.state.blend_mode = BlendMode::Additive;
    }
    pub fn wrap_normal(&mut self) {
        self.state.wrap_mode = WrapMode::Repeat;
    }
    pub fn wrap_clamp(&mut self) {
        self.state.wrap_mode = WrapMode::Clamp;
    }

    /// `MapScreen`.
    pub fn map_screen(&mut self, rect: ScreenRect) {
        self.state.screen_tl = rect.top_left;
        self.state.screen_br = rect.bottom_right;
    }

    /// `GetScreen`.
    pub fn screen(&self) -> ScreenRect {
        ScreenRect::from_corners(self.state.screen_tl, self.state.screen_br)
    }

    /// `IGraphics::MapScreenToInterface`.
    pub fn map_screen_to_interface(&mut self, center_x: f32, center_y: f32, zoom: f32) {
        let rect = map_screen_to_world(
            center_x,
            center_y,
            100.0,
            100.0,
            100.0,
            0.0,
            0.0,
            self.screen_aspect(),
            zoom,
        );
        self.map_screen(rect);
    }

    /// `IGraphics::MapScreenToSize`.
    pub fn map_screen_to_size(&mut self, width: f32, height: f32) {
        self.map_screen(ScreenRect::new(0.0, 0.0, width, height));
    }

    // ---- lines ---------------------------------------------------------

    pub fn lines_begin(&mut self) {
        assert!(
            self.drawing == Drawing::None,
            "called Graphics()->LinesBegin twice"
        );
        self.drawing = Drawing::Lines;
        self.set_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));
    }

    pub fn lines_end(&mut self) {
        assert!(
            self.drawing == Drawing::Lines,
            "called Graphics()->LinesEnd without begin"
        );
        self.flush_vertices(false);
        self.drawing = Drawing::None;
    }

    pub fn lines_draw(&mut self, items: &[LineItem]) {
        assert!(
            self.drawing == Drawing::Lines,
            "called Graphics()->LinesDraw without begin"
        );
        let mut index = self.num_vertices;
        for item in items {
            self.vertices[index].set(Vec2::new(item.x0, item.y0), self.texture[0], self.color[0]);
            index += 1;
            self.vertices[index].set(Vec2::new(item.x1, item.y1), self.texture[1], self.color[1]);
            index += 1;
        }
        self.add_vertices(2 * items.len(), VertexKind::Plain);
    }

    pub fn lines_batch_begin(&mut self, batch: &mut LineItemBatch) {
        batch.num_items = 0;
        self.lines_begin();
    }

    pub fn lines_batch_end(&mut self, batch: &mut LineItemBatch) {
        if batch.num_items > 0 {
            let n = batch.num_items;
            self.lines_draw(&batch.items[..n]);
            batch.num_items = 0;
        }
        self.lines_end();
    }

    pub fn lines_batch_draw(&mut self, batch: &mut LineItemBatch, items: &[LineItem]) {
        let cap = batch.items.len();
        if batch.num_items + items.len() >= cap {
            let n = batch.num_items;
            self.lines_draw(&batch.items[..n]);
            batch.num_items = 0;
        }
        if items.len() >= cap {
            self.lines_draw(items);
            return;
        }
        batch.items[batch.num_items..batch.num_items + items.len()].copy_from_slice(items);
        batch.num_items += items.len();
    }

    // ---- textures ------------------------------------------------------

    /// `FindFreeTextureIndex`.
    fn find_free_texture_index(&mut self) -> TextureHandle {
        let cur_size = self.texture_indices.len();
        if self.first_free_texture == cur_size {
            self.texture_indices.resize(cur_size * 2, 0);
            for i in 0..cur_size {
                self.texture_indices[cur_size + i] = (cur_size + i + 1) as i32;
            }
        }
        let tex = self.first_free_texture;
        self.first_free_texture = self.texture_indices[tex] as usize;
        self.texture_indices[tex] = -1;
        TextureHandle(tex as i32)
    }

    /// `FreeTextureIndex`.
    fn free_texture_index(&mut self, index: &mut TextureHandle) {
        assert!(index.is_valid(), "Cannot free invalid texture index");
        assert!(
            self.texture_indices[index.id() as usize] == -1,
            "Cannot free already freed texture index"
        );
        self.texture_indices[index.id() as usize] = self.first_free_texture as i32;
        self.first_free_texture = index.id() as usize;
        index.invalidate();
    }

    /// `UnloadTexture`.
    pub fn unload_texture(&mut self, index: &mut TextureHandle) {
        if index.is_null_texture() || !index.is_valid() {
            return;
        }
        self.add_cmd(Command::TextureDestroy { slot: index.id() }, None);
        self.free_texture_index(index);
    }

    /// `LoadTextureAddWarning`.
    fn load_texture_add_warning(
        &mut self,
        width: usize,
        height: usize,
        flags: i32,
        tex_name: Option<&str>,
    ) {
        if (flags & TEXLOAD_TO_2D_ARRAY_TEXTURE) != 0 || (flags & TEXLOAD_TO_3D_TEXTURE) != 0 {
            if width == 0 || width % 16 != 0 || height == 0 || height % 16 != 0 {
                let text = c_truncate(format!("\"{}\"", tex_name.unwrap_or("(no name)")), 128);
                self.add_warning(Warning::new(format!(
                    "The width of texture {text} is not divisible by {}, or the height is not divisible by {}, which might cause visual bugs.",
                    16, 16
                )));
            }
        }
    }

    /// `LoadTextureCreateCommand`'s flag translation.
    fn texture_create_flags(flags: i32) -> i32 {
        let mut f = 0;
        if flags & TEXLOAD_TO_2D_ARRAY_TEXTURE != 0 {
            f |= texture_flag::TO_2D_ARRAY_TEXTURE;
        }
        if flags & TEXLOAD_TO_3D_TEXTURE != 0 {
            f |= texture_flag::TO_3D_TEXTURE;
        }
        if flags & TEXLOAD_NO_2D_TEXTURE != 0 {
            f |= texture_flag::NO_2D_TEXTURE;
        }
        f
    }

    /// `LoadTextureRaw`: uploads a copy of the image (converted to RGBA).
    pub fn load_texture_raw(
        &mut self,
        image: &ImageInfo,
        flags: i32,
        tex_name: Option<&str>,
    ) -> TextureHandle {
        self.load_texture_add_warning(image.width, image.height, flags, tex_name);
        if image.width == 0 || image.height == 0 {
            return TextureHandle::default();
        }
        let handle = self.find_free_texture_index();
        let (data, was_rgba) = convert_to_rgba_alloc(image);
        if !was_rgba {
            log::warn!(
                target: "graphics",
                "Converted image '{}' to RGBA, consider making its file format RGBA.",
                tex_name.unwrap_or("(no name)")
            );
        }
        let cmd = Command::TextureCreate {
            slot: handle.id(),
            width: image.width,
            height: image.height,
            flags: Self::texture_create_flags(flags),
            data,
        };
        self.add_cmd(cmd, None);
        handle
    }

    /// `LoadTextureRawMove`: like [`Self::load_texture_raw`], taking the
    /// image (its pixels are moved into the command when already RGBA).
    pub fn load_texture_raw_move(
        &mut self,
        image: ImageInfo,
        flags: i32,
        tex_name: Option<&str>,
    ) -> TextureHandle {
        if image.format != ImageFormat::Rgba {
            return self.load_texture_raw(&image, flags, tex_name);
        }
        self.load_texture_add_warning(image.width, image.height, flags, tex_name);
        if image.width == 0 || image.height == 0 {
            return TextureHandle::default();
        }
        let handle = self.find_free_texture_index();
        let cmd = Command::TextureCreate {
            slot: handle.id(),
            width: image.width,
            height: image.height,
            flags: Self::texture_create_flags(flags),
            data: image.data,
        };
        self.add_cmd(cmd, None);
        handle
    }

    /// `LoadTexture`: loads a PNG from storage; the null texture on failure.
    pub fn load_texture(&mut self, filename: &str, storage_type: i32, flags: i32) -> TextureHandle {
        assert!(
            !filename.is_empty(),
            "Cannot load texture from file with empty filename"
        );
        if let Some(image) = self.load_png(filename, storage_type) {
            let id = self.load_texture_raw_move(image, flags, Some(filename));
            if id.is_valid() {
                if self.config.debug != 0 {
                    log::trace!(target: "graphics/texture", "Loaded texture '{filename}'");
                }
                return id;
            }
        }
        self.null_texture
    }

    /// `LoadTextTextures`: the glyph atlas and its outline atlas (8-bit).
    pub fn load_text_textures(
        &mut self,
        width: usize,
        height: usize,
        text_data: Vec<u8>,
        text_outline_data: Vec<u8>,
    ) -> Option<(TextureHandle, TextureHandle)> {
        if width == 0 || height == 0 {
            return None;
        }
        let text = self.find_free_texture_index();
        let outline = self.find_free_texture_index();
        let cmd = Command::TextTexturesCreate {
            slot: text.id(),
            slot_outline: outline.id(),
            width,
            height,
            text_data,
            text_outline_data,
        };
        self.add_cmd(cmd, None);
        Some((text, outline))
    }

    /// `UnloadTextTextures`.
    pub fn unload_text_textures(
        &mut self,
        text: &mut TextureHandle,
        outline: &mut TextureHandle,
    ) -> bool {
        self.add_cmd(
            Command::TextTexturesDestroy {
                slot: text.id(),
                slot_outline: outline.id(),
            },
            None,
        );
        if text.is_valid() {
            self.free_texture_index(text);
        }
        if outline.is_valid() {
            self.free_texture_index(outline);
        }
        true
    }

    /// `UpdateTextTexture`: replaces a `width` x `height` region (8-bit).
    pub fn update_text_texture(
        &mut self,
        texture: TextureHandle,
        x: i32,
        y: i32,
        width: usize,
        height: usize,
        data: &[u8],
    ) -> bool {
        let cmd = Command::TextTextureUpdate {
            slot: texture.id(),
            x,
            y,
            width,
            height,
            data: data[..width * height].to_vec(),
        };
        self.add_cmd(cmd, None);
        true
    }

    /// `LoadSpriteTexture`: a texture of one sprite cut from a sprite sheet;
    /// uses `fallback` when the sprite is fully transparent there.
    pub fn load_sprite_texture(
        &mut self,
        from: &ImageInfo,
        fallback: Option<&ImageInfo>,
        sprite: &DataSprite,
    ) -> TextureHandle {
        let (x, y, w, h) = sprite_rect(from, sprite);
        if fallback.is_some() && self.is_image_sub_fully_transparent(from, x, y, w, h) {
            log::warn!(target: "graphics", "Asset '{}' appears to be invisible, falling back to default", sprite.name);
            return self.load_sprite_texture(fallback.unwrap(), None, sprite);
        }
        let mut info = ImageInfo::new(w as usize, h as usize, from.format);
        info.copy_rect_from(from, x as usize, y as usize, w as usize, h as usize, 0, 0);
        self.load_texture_raw_move(info, 0, Some(sprite.name))
    }

    /// `IsImageSubFullyTransparent`: alpha (or the only channel) is zero in
    /// the whole rectangle; always false for RGB images.
    pub fn is_image_sub_fully_transparent(
        &self,
        from: &ImageInfo,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
    ) -> bool {
        if matches!(
            from.format,
            ImageFormat::R | ImageFormat::Ra | ImageFormat::Rgba
        ) {
            let pixel_size = from.pixel_size();
            for iy in 0..h {
                for ix in 0..w {
                    let real_offset = (x + ix) as usize * pixel_size
                        + (y + iy) as usize * pixel_size * from.width;
                    if from.data[real_offset + (pixel_size - 1)] > 0 {
                        return false;
                    }
                }
            }
            return true;
        }
        false
    }

    /// `IsSpriteTextureFullyTransparent`.
    pub fn is_sprite_texture_fully_transparent(
        &self,
        from: &ImageInfo,
        sprite: &DataSprite,
    ) -> bool {
        let (x, y, w, h) = sprite_rect(from, sprite);
        self.is_image_sub_fully_transparent(from, x, y, w, h)
    }

    pub fn warn_pnglite_incompatible_images(&mut self, warn: bool) {
        self.warn_pnglite_incompatible_images = warn;
    }

    pub fn pnglite_warning(pnglite_incompatible: i32, context_name: &str) -> Warning {
        let mut msg = c_truncate(
            format!(
                "\"{context_name}\" is not compatible with pnglite and cannot be loaded by old DDNet versions:"
            ),
            256,
        );
        let append = |msg: &mut String, s: &str| {
            msg.push_str(s);
            *msg = c_truncate(std::mem::take(msg), 256);
        };
        append(&mut msg, " ");
        const FLAGS: [i32; 5] = [
            PNGLITE_COLOR_TYPE,
            PNGLITE_BIT_DEPTH,
            PNGLITE_INTERLACE_TYPE,
            PNGLITE_COMPRESSION_TYPE,
            PNGLITE_FILTER_TYPE,
        ];
        const EXPLANATION: [&str; 5] = [
            "color type",
            "bit depth",
            "interlace type",
            "compression type",
            "filter type",
        ];
        let mut first = true;
        for (flag, text) in FLAGS.iter().zip(EXPLANATION) {
            if pnglite_incompatible & flag != 0 {
                if !first {
                    append(&mut msg, ", ");
                }
                append(&mut msg, text);
                first = false;
            }
        }
        append(&mut msg, " unsupported");
        Warning::new(msg)
    }

    /// `LoadPng(Image, pFilename, StorageType)`.
    pub fn load_png(&mut self, filename: &str, storage_type: i32) -> Option<ImageInfo> {
        let file = self
            .storage
            .as_ref()
            .and_then(|s| s.open_read(filename, storage_type));
        let loaded = load_png_file(file, filename).ok()?;
        if self.warn_pnglite_incompatible_images && loaded.pnglite_incompatible != 0 {
            self.add_warning(Self::pnglite_warning(loaded.pnglite_incompatible, filename));
        }
        Some(loaded.image)
    }

    /// `LoadPng(Image, pData, DataSize, pContextName)`.
    pub fn load_png_data(&mut self, data: &[u8], context_name: &str) -> Option<ImageInfo> {
        let loaded = load_png(data, context_name).ok()?;
        if self.warn_pnglite_incompatible_images && loaded.pnglite_incompatible != 0 {
            self.add_warning(Self::pnglite_warning(
                loaded.pnglite_incompatible,
                context_name,
            ));
        }
        Some(loaded.image)
    }

    /// `CheckImageDivisibility`: warns (and with `allow_resize` resizes the
    /// image) when its size is not a multiple of `div_x` x `div_y`.
    pub fn check_image_divisibility(
        &mut self,
        context_name: &str,
        image: &mut ImageInfo,
        div_x: i32,
        div_y: i32,
        allow_resize: bool,
    ) -> bool {
        let (valid, warning) =
            check_image_divisibility(context_name, image, div_x, div_y, allow_resize);
        if let Some(w) = warning {
            self.add_warning(w);
        }
        valid
    }

    /// `IsImageFormatRgba`: warns when the image is not RGBA.
    pub fn is_image_format_rgba(&mut self, context_name: &str, image: &ImageInfo) -> bool {
        let (valid, warning) = is_image_format_rgba(context_name, image);
        if let Some(w) = warning {
            self.add_warning(w);
        }
        valid
    }

    /// Whether `LoadPng` warns about pnglite incompatible images.
    pub fn warns_pnglite_incompatible_images(&self) -> bool {
        self.warn_pnglite_incompatible_images
    }

    /// `TextureSet`.
    pub fn texture_set(&mut self, texture: TextureHandle) {
        assert!(
            self.drawing == Drawing::None,
            "called Graphics()->TextureSet within begin"
        );
        assert!(
            !texture.is_valid() || self.texture_indices[texture.id() as usize] == -1,
            "Texture handle was not invalid, but also did not correlate to an existing texture."
        );
        self.state.texture = texture.id();
    }

    /// `IGraphics::TextureClear`.
    pub fn texture_clear(&mut self) {
        self.texture_set(TextureHandle::default());
    }

    /// `Clear`.
    pub fn clear(&mut self, r: f32, g: f32, b: f32, force_clear_now: bool) {
        self.add_cmd(
            Command::Clear {
                color: ColorF { r, g, b, a: 0.0 },
                force_clear: force_clear_now,
            },
            None,
        );
    }

    // ---- quads ---------------------------------------------------------

    pub fn quads_begin(&mut self) {
        assert!(
            self.drawing == Drawing::None,
            "called Graphics()->QuadsBegin twice"
        );
        self.drawing = Drawing::Quads;
        self.quads_set_subset(0.0, 0.0, 1.0, 1.0);
        self.quads_set_rotation(0.0);
        self.set_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));
    }

    pub fn quads_end(&mut self) {
        assert!(
            self.drawing == Drawing::Quads,
            "called Graphics()->QuadsEnd without begin"
        );
        self.flush_vertices(false);
        self.drawing = Drawing::None;
    }

    pub fn quads_tex3d_begin(&mut self) {
        self.quads_begin();
    }

    pub fn quads_tex3d_end(&mut self) {
        assert!(
            self.drawing == Drawing::Quads,
            "called Graphics()->QuadsEnd without begin"
        );
        self.flush_vertices_tex3d();
        self.drawing = Drawing::None;
    }

    pub fn triangles_begin(&mut self) {
        assert!(
            self.drawing == Drawing::None,
            "called Graphics()->TrianglesBegin twice"
        );
        self.drawing = Drawing::Triangles;
        self.quads_set_subset(0.0, 0.0, 1.0, 1.0);
        self.quads_set_rotation(0.0);
        self.set_color(ColorRgba::new(1.0, 1.0, 1.0, 1.0));
    }

    pub fn triangles_end(&mut self) {
        assert!(
            self.drawing == Drawing::Triangles,
            "called Graphics()->TrianglesEnd without begin"
        );
        self.flush_vertices(false);
        self.drawing = Drawing::None;
    }

    pub fn quads_end_keep_vertices(&mut self) {
        assert!(
            self.drawing == Drawing::Quads,
            "called Graphics()->QuadsEndKeepVertices without begin"
        );
        self.flush_vertices(true);
        self.drawing = Drawing::None;
    }

    pub fn quads_draw_current_vertices(&mut self, keep_vertices: bool) {
        self.drawing = Drawing::Quads;
        self.flush_vertices(keep_vertices);
        self.drawing = Drawing::None;
    }

    pub fn quads_set_rotation(&mut self, angle: f32) {
        self.rotation = angle;
    }

    pub fn set_color(&mut self, color: ColorRgba) {
        self.color = [normalize_color(color); 4];
    }

    pub fn set_color_rgba(&mut self, r: f32, g: f32, b: f32, a: f32) {
        self.set_color(ColorRgba::new(r, g, b, a));
    }

    pub fn set_color2(&mut self, first: ColorRgba, second: ColorRgba) {
        assert!(
            self.drawing == Drawing::Lines,
            "Called Graphics()->SetColor2 while not drawing lines"
        );
        self.color[0] = normalize_color(first);
        self.color[1] = normalize_color(second);
    }

    pub fn set_color4(
        &mut self,
        top_left: ColorRgba,
        top_right: ColorRgba,
        bottom_left: ColorRgba,
        bottom_right: ColorRgba,
    ) {
        assert!(
            self.drawing == Drawing::Quads || self.drawing == Drawing::Triangles,
            "Called Graphics()->SetColor4 while not drawing quads or triangles"
        );
        self.color[0] = normalize_color(top_left);
        self.color[1] = normalize_color(top_right);
        self.color[2] = normalize_color(bottom_right);
        self.color[3] = normalize_color(bottom_left);
    }

    /// `ChangeColorOfQuadVertices`: recolors an already added quad.
    pub fn change_color_of_quad_vertices(
        &mut self,
        quad_offset: usize,
        r: u8,
        g: u8,
        b: u8,
        a: u8,
    ) {
        let color = Color8::new(r, g, b, a);
        let vert_num = if self.quad_as_triangle() { 6 } else { 4 };
        for i in 0..vert_num {
            self.vertices[quad_offset * vert_num + i].color = color;
        }
    }

    pub fn quads_set_subset(&mut self, tl_u: f32, tl_v: f32, br_u: f32, br_v: f32) {
        self.texture[0].x = tl_u;
        self.texture[1].x = br_u;
        self.texture[0].y = tl_v;
        self.texture[1].y = tl_v;

        self.texture[3].x = tl_u;
        self.texture[2].x = br_u;
        self.texture[3].y = br_v;
        self.texture[2].y = br_v;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn quads_set_subset_free(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        x3: f32,
        y3: f32,
        index: i32,
    ) {
        self.texture = [
            Vec2::new(x0, y0),
            Vec2::new(x1, y1),
            Vec2::new(x2, y2),
            Vec2::new(x3, y3),
        ];
        self.cur_index = index;
    }

    /// `QuadsDraw`: quads given by their centers. Moves the items to their
    /// top left corner in place, like the original.
    pub fn quads_draw(&mut self, items: &mut [QuadItem]) {
        for item in items.iter_mut() {
            item.x -= item.width / 2.0;
            item.y -= item.height / 2.0;
        }
        self.quads_draw_tl(items);
    }

    /// `QuadsDrawTLImpl`.
    fn fill_quads_tl<V: QuadVertex>(
        vertices: &mut [V],
        start: usize,
        items: &[QuadItem],
        texture: &[Vec2; 4],
        color: &[Color8; 4],
        rotation: f32,
        as_triangles: bool,
    ) -> usize {
        const TRI: [usize; 6] = [0, 1, 2, 0, 2, 3];
        const QUAD: [usize; 4] = [0, 1, 2, 3];
        let corners: &[usize] = if as_triangles { &TRI } else { &QUAD };
        let n = corners.len();
        for (i, item) in items.iter().enumerate() {
            let pos = [
                Vec2::new(item.x, item.y),
                Vec2::new(item.x + item.width, item.y),
                Vec2::new(item.x + item.width, item.y + item.height),
                Vec2::new(item.x, item.y + item.height),
            ];
            let base = start + n * i;
            for (k, &c) in corners.iter().enumerate() {
                vertices[base + k].set(pos[c], texture[c], color[c]);
            }
            if rotation != 0.0 {
                let center = Vec2::new(item.x + item.width / 2.0, item.y + item.height / 2.0);
                rotate(rotation, center, &mut vertices[base..base + n]);
            }
        }
        n * items.len()
    }

    /// `QuadsDrawTL`: quads given by their top left corner.
    pub fn quads_draw_tl(&mut self, items: &[QuadItem]) {
        assert!(
            self.drawing == Drawing::Quads,
            "called Graphics()->QuadsDrawTL without begin"
        );
        let tri = self.quad_as_triangle();
        let count = Self::fill_quads_tl(
            &mut self.vertices,
            self.num_vertices,
            items,
            &self.texture,
            &self.color,
            self.rotation,
            tri,
        );
        self.add_vertices(count, VertexKind::Plain);
    }

    /// `QuadsTex3DDrawTL`: quads sampling layer `cur_index` of a 3D/array
    /// texture (set with [`Self::quads_set_subset_free`]).
    pub fn quads_tex3d_draw_tl(&mut self, items: &[QuadItem]) {
        let vert_num = if self.quad_as_triangle() { 6 } else { 4 };
        let cur_index = if self.uses_2d_texture_arrays() {
            self.cur_index as f32
        } else {
            (self.cur_index as f32 + 0.5) / 256.0
        };
        for i in 0..items.len() {
            for n in 0..vert_num {
                self.vertices_tex3d[self.num_vertices + vert_num * i + n]
                    .tex
                    .w = cur_index;
            }
        }
        assert!(
            self.drawing == Drawing::Quads,
            "called Graphics()->QuadsDrawTL without begin"
        );
        let tri = self.quad_as_triangle();
        let count = Self::fill_quads_tl(
            &mut self.vertices_tex3d,
            self.num_vertices,
            items,
            &self.texture,
            &self.color,
            self.rotation,
            tri,
        );
        self.add_vertices(count, VertexKind::Tex3D);
    }

    /// `QuadsDrawFreeform`.
    pub fn quads_draw_freeform(&mut self, items: &[FreeformItem]) {
        assert!(
            self.drawing == Drawing::Quads || self.drawing == Drawing::Triangles,
            "called Graphics()->QuadsDrawFreeform without begin"
        );
        let as_triangles = self.quad_as_triangle() || self.drawing == Drawing::Triangles;
        // Corner order of a freeform item: 0 = (x0,y0), 1 = (x1,y1), 2 = (x2,y2), 3 = (x3,y3);
        // the vertices go 0, 1, 3, 2 (with texture/color corners matching).
        const TRI: [usize; 6] = [0, 1, 3, 0, 3, 2];
        const QUAD: [usize; 4] = [0, 1, 3, 2];
        let corners: &[usize] = if as_triangles { &TRI } else { &QUAD };
        let n = corners.len();
        for (i, item) in items.iter().enumerate() {
            let pos = [
                Vec2::new(item.x0, item.y0),
                Vec2::new(item.x1, item.y1),
                Vec2::new(item.x2, item.y2),
                Vec2::new(item.x3, item.y3),
            ];
            let base = self.num_vertices + n * i;
            for (k, &c) in corners.iter().enumerate() {
                // the texture/color index paired with a freeform corner: 0->0, 1->1, 2->2, 3->3
                self.vertices[base + k].set(pos[c], self.texture[c], self.color[c]);
            }
        }
        self.add_vertices(n * items.len(), VertexKind::Plain);
    }

    /// `QuadsText`: debug text from a 16x16 glyph grid texture.
    pub fn quads_text(&mut self, mut x: f32, mut y: f32, size: f32, text: &[u8]) {
        let start_x = x;
        for &byte in text {
            if byte == 0 {
                break;
            }
            // `char` is signed on the original's targets
            let c = byte as i8 as i32;
            if c == b'\n' as i32 {
                x = start_x;
                y += size;
            } else {
                self.quads_set_subset(
                    (c % 16) as f32 / 16.0,
                    (c / 16) as f32 / 16.0,
                    (c % 16) as f32 / 16.0 + 1.0 / 16.0,
                    (c / 16) as f32 / 16.0 + 1.0 / 16.0,
                );
                self.quads_draw_tl(&[QuadItem::new(x, y, size, size)]);
                x += size / 2.0;
            }
        }
    }

    /// `DrawRectExt`: a rectangle with rounded `corners` inside a quads
    /// begin/end.
    pub fn draw_rect_ext(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, corners: i32) {
        let rect = rounded_rect(x, y, w, h, r, corners);
        self.quads_draw_freeform(&rect.freeform);
        self.quads_draw_tl(&rect.quads);
    }

    /// `DrawRectExt4`: like [`Self::draw_rect_ext`] with a color per corner.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_rect_ext4(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        top_left: ColorRgba,
        top_right: ColorRgba,
        bottom_left: ColorRgba,
        bottom_right: ColorRgba,
        r: f32,
        corners: i32,
    ) {
        if corners == 0 || r == 0.0 {
            self.set_color4(top_left, top_right, bottom_left, bottom_right);
            self.quads_draw_tl(&[QuadItem::new(x, y, w, h)]);
            return;
        }
        let rect = rounded_rect(x, y, w, h, r, corners);
        for (item, &corner) in rect.freeform.iter().zip(&rect.freeform_corners) {
            match corner {
                Corners::TL => self.set_color(top_left),
                Corners::TR => self.set_color(top_right),
                Corners::BL => self.set_color(bottom_left),
                Corners::BR => self.set_color(bottom_right),
                _ => panic!("unknown corner type {corners}"),
            }
            self.quads_draw_freeform(std::slice::from_ref(item));
        }

        self.set_color4(top_left, top_right, bottom_left, bottom_right);
        self.quads_draw_tl(&rect.quads[0..1]); // center
        self.set_color4(top_left, top_right, top_left, top_right);
        self.quads_draw_tl(&rect.quads[1..2]); // top
        self.set_color4(bottom_left, bottom_right, bottom_left, bottom_right);
        self.quads_draw_tl(&rect.quads[2..3]); // bottom
        self.set_color4(top_left, top_left, bottom_left, bottom_left);
        self.quads_draw_tl(&rect.quads[3..4]); // left
        self.set_color4(top_right, top_right, bottom_right, bottom_right);
        self.quads_draw_tl(&rect.quads[4..5]); // right

        let mut quad_index = 5;
        for (corner, color) in [
            (Corners::TL, top_left),
            (Corners::TR, top_right),
            (Corners::BL, bottom_left),
            (Corners::BR, bottom_right),
        ] {
            if corners & corner == 0 {
                self.set_color(color);
                self.quads_draw_tl(&rect.quads[quad_index..quad_index + 1]);
                quad_index += 1;
            }
        }
    }

    /// `CreateRectQuadContainer`.
    pub fn create_rect_quad_container(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        corners: i32,
    ) -> i32 {
        let container = self.create_quad_container(false);
        if corners == 0 || r == 0.0 {
            self.quad_container_add_quads(container, &[QuadItem::new(x, y, w, h)]);
            self.quad_container_upload(container);
            self.quad_container_change_automatic_upload(container, true);
            return container;
        }
        let rect = rounded_rect(x, y, w, h, r, corners);
        if !rect.freeform.is_empty() {
            self.quad_container_add_freeform(container, &rect.freeform);
        }
        if !rect.quads.is_empty() {
            self.quad_container_add_quads(container, &rect.quads);
        }
        self.quad_container_upload(container);
        self.quad_container_change_automatic_upload(container, true);
        container
    }

    /// `DrawRect`.
    pub fn draw_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: ColorRgba,
        corners: i32,
        rounding: f32,
    ) {
        self.texture_clear();
        self.quads_begin();
        self.set_color(color);
        self.draw_rect_ext(x, y, w, h, rounding, corners);
        self.quads_end();
    }

    /// `DrawRect4`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_rect4(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        top_left: ColorRgba,
        top_right: ColorRgba,
        bottom_left: ColorRgba,
        bottom_right: ColorRgba,
        corners: i32,
        rounding: f32,
    ) {
        self.texture_clear();
        self.quads_begin();
        self.draw_rect_ext4(
            x,
            y,
            w,
            h,
            top_left,
            top_right,
            bottom_left,
            bottom_right,
            rounding,
            corners,
        );
        self.quads_end();
    }

    /// `DrawCircle`.
    pub fn draw_circle(&mut self, center_x: f32, center_y: f32, radius: f32, segments: i32) {
        let mut items: Vec<FreeformItem> = Vec::with_capacity(32);
        let segments_angle = 2.0 * PI / segments as f32;
        let mut i = 0;
        while i < segments {
            let a1 = i as f32 * segments_angle;
            let a2 = (i + 1) as f32 * segments_angle;
            let a3 = (i + 2) as f32 * segments_angle;
            items.push(FreeformItem::new(
                center_x,
                center_y,
                center_x + a1.cos() * radius,
                center_y + a1.sin() * radius,
                center_x + a3.cos() * radius,
                center_y + a3.sin() * radius,
                center_x + a2.cos() * radius,
                center_y + a2.sin() * radius,
            ));
            if items.len() == 32 {
                self.quads_draw_freeform(&items);
                items.clear();
            }
            i += 2;
        }
        if !items.is_empty() {
            self.quads_draw_freeform(&items);
        }
    }

    // ---- buffered rendering --------------------------------------------

    /// `RenderTileLayer`: draws `offsets.len()` index ranges of a tile layer
    /// buffer container.
    pub fn render_tile_layer(
        &mut self,
        buffer_container_index: i32,
        color: ColorRgba,
        offsets: &[usize],
        draw_nums: &[u32],
    ) {
        let num = offsets.len();
        if num == 0 {
            return;
        }
        let size = CPP_TILE_DRAW_SIZE * num;
        if !self.cmd().alloc_data(size) {
            self.kick_command_buffer();
            if !self.cmd().alloc_data(size) {
                log::error!(target: "graphics", "Failed to allocate data for tile layer vertices. NumIndicesOffset={num}");
                return;
            }
        }
        let cmd = Command::RenderTileLayer {
            state: self.state,
            color: color.into(),
            indices_offsets: offsets.to_vec(),
            draw_count: draw_nums[..num].to_vec(),
            indices_draw_num: num as i32,
            buffer_container_index,
        };
        self.add_cmd(cmd, Some(size));
        self.cmd().add_render_calls(num);
    }

    /// `RenderBorderTiles`.
    pub fn render_border_tiles(
        &mut self,
        buffer_container_index: i32,
        color: ColorRgba,
        index_buffer_offset: usize,
        offset: Vec2,
        scale: Vec2,
        draw_num: u32,
    ) {
        if draw_num == 0 {
            return;
        }
        let cmd = Command::RenderBorderTile {
            state: self.state,
            color: color.into(),
            indices_offset: index_buffer_offset,
            draw_num,
            buffer_container_index,
            offset,
            scale,
        };
        self.add_cmd(cmd, None);
        self.cmd().add_render_calls(1);
    }

    /// `RenderQuadLayer`. With `grouped` only `quad_info[0]` is used (all
    /// quads share it).
    pub fn render_quad_layer(
        &mut self,
        buffer_container_index: i32,
        quad_info: &[QuadRenderInfo],
        quad_num: usize,
        quad_offset: i32,
        grouped: bool,
    ) {
        if quad_num == 0 {
            return;
        }
        let info_size = size_of::<QuadRenderInfo>();
        if !grouped {
            let size = quad_num * info_size;
            self.alloc_command_buffer_data(size);
            let cmd = Command::RenderQuadLayer {
                grouped,
                state: self.state,
                buffer_container_index,
                quad_info: quad_info[..quad_num].to_vec(),
                quad_num,
                quad_offset,
            };
            self.add_cmd(cmd, Some(size));
            self.cmd()
                .add_render_calls((quad_num - 1) / GRAPHICS_MAX_QUADS_RENDER_COUNT + 1);
        } else {
            self.alloc_command_buffer_data(info_size);
            let cmd = Command::RenderQuadLayer {
                grouped,
                state: self.state,
                buffer_container_index,
                quad_info: vec![quad_info[0]],
                quad_num,
                quad_offset,
            };
            self.add_cmd(cmd, Some(info_size));
            self.cmd().add_render_calls(1);
        }
    }

    /// `RenderText`.
    #[allow(clippy::too_many_arguments)]
    pub fn render_text(
        &mut self,
        buffer_container_index: i32,
        text_quad_num: i32,
        texture_size: i32,
        texture_text_index: i32,
        texture_text_outline_index: i32,
        text_color: ColorRgba,
        text_outline_color: ColorRgba,
    ) {
        if buffer_container_index == -1 {
            return;
        }
        let cmd = Command::RenderText {
            state: self.state,
            buffer_container_index,
            texture_size,
            text_texture_index: texture_text_index,
            text_outline_texture_index: texture_text_outline_index,
            draw_num: text_quad_num.wrapping_mul(6),
            text_color: text_color.into(),
            text_outline_color: text_outline_color.into(),
        };
        self.add_cmd(cmd, None);
        self.cmd().add_render_calls(1);
    }

    // ---- quad containers -----------------------------------------------

    /// `CreateQuadContainer`. A reused slot keeps the automatic upload flag
    /// of its previous owner, like the original.
    pub fn create_quad_container(&mut self, automatic_upload: bool) -> i32 {
        if self.first_free_quad_container == -1 {
            let index = self.quad_containers.len() as i32;
            self.quad_containers
                .push(QuadContainer::new(automatic_upload));
            index
        } else {
            let index = self.first_free_quad_container;
            self.first_free_quad_container = self.quad_containers[index as usize].free_index;
            self.quad_containers[index as usize].free_index = index;
            index
        }
    }

    pub fn quad_container_change_automatic_upload(
        &mut self,
        container_index: i32,
        automatic_upload: bool,
    ) {
        self.quad_containers[container_index as usize].automatic_upload = automatic_upload;
    }

    /// `QuadContainerUpload`.
    pub fn quad_container_upload(&mut self, container_index: i32) {
        if !self.is_quad_container_buffering_enabled() {
            return;
        }
        let c = &self.quad_containers[container_index as usize];
        if c.quads.is_empty() {
            return;
        }
        let data: Vec<u8> = bytemuck::cast_slice(&c.quads).to_vec();
        let bo = c.quad_buffer_object_index;
        if bo == -1 {
            let index = self.create_buffer_object(&data, 0);
            self.quad_containers[container_index as usize].quad_buffer_object_index = index;
        } else {
            self.recreate_buffer_object(bo, &data, 0);
        }

        let c = &self.quad_containers[container_index as usize];
        if c.quad_buffer_container_index == -1 {
            let info = BufferContainerInfo {
                stride: size_of::<Vertex>() as i32,
                vert_buffer_binding_index: c.quad_buffer_object_index,
                attributes: vec![
                    BufferAttribute {
                        data_type_count: 2,
                        ty: graphics_type::FLOAT,
                        normalized: false,
                        offset: 0,
                        func_type: 0,
                    },
                    BufferAttribute {
                        data_type_count: 2,
                        ty: graphics_type::FLOAT,
                        normalized: false,
                        offset: 4 * 2,
                        func_type: 0,
                    },
                    BufferAttribute {
                        data_type_count: 4,
                        ty: graphics_type::UNSIGNED_BYTE,
                        normalized: true,
                        offset: 4 * 2 + 4 * 2,
                        func_type: 0,
                    },
                ],
            };
            let index = self.create_buffer_container(&info);
            self.quad_containers[container_index as usize].quad_buffer_container_index = index;
        }
    }

    fn quad_container_room(&self, container_index: i32, num: usize) -> bool {
        // `(int)size() > Num + MAX_VERTICES` rejects; note it is not a real capacity check
        (self.quad_containers[container_index as usize].quads.len() as i32)
            <= num as i32 + MAX_VERTICES as i32
    }

    /// `QuadContainerAddQuads(CQuadItem)`: returns the offset of the first
    /// added quad, or -1.
    pub fn quad_container_add_quads(&mut self, container_index: i32, items: &[QuadItem]) -> i32 {
        if !self.quad_container_room(container_index, items.len()) {
            return -1;
        }
        let (texture, color, rotation) = (self.texture, self.color, self.rotation);
        let c = &mut self.quad_containers[container_index as usize];
        let ret = c.quads.len() as i32;
        for item in items {
            let mut quad = [Vertex::default(); 4];
            Self::fill_quads_tl(
                &mut quad,
                0,
                std::slice::from_ref(item),
                &texture,
                &color,
                rotation,
                false,
            );
            c.quads.push(quad);
        }
        if c.automatic_upload {
            self.quad_container_upload(container_index);
        }
        ret
    }

    /// `QuadContainerAddQuads(CFreeformItem)`. Freeform quads are not rotated.
    pub fn quad_container_add_freeform(
        &mut self,
        container_index: i32,
        items: &[FreeformItem],
    ) -> i32 {
        if !self.quad_container_room(container_index, items.len()) {
            return -1;
        }
        let (texture, color) = (self.texture, self.color);
        let c = &mut self.quad_containers[container_index as usize];
        let ret = c.quads.len() as i32;
        for item in items {
            let pos = [
                Vec2::new(item.x0, item.y0),
                Vec2::new(item.x1, item.y1),
                Vec2::new(item.x3, item.y3),
                Vec2::new(item.x2, item.y2),
            ];
            let mut quad = [Vertex::default(); 4];
            for (k, &tc) in [0usize, 1, 3, 2].iter().enumerate() {
                quad[k].set(pos[k], texture[tc], color[tc]);
            }
            c.quads.push(quad);
        }
        if c.automatic_upload {
            self.quad_container_upload(container_index);
        }
        ret
    }

    /// `QuadContainerReset`.
    pub fn quad_container_reset(&mut self, container_index: i32) {
        if container_index == -1 {
            return;
        }
        if self.is_quad_container_buffering_enabled() {
            let mut bc = self.quad_containers[container_index as usize].quad_buffer_container_index;
            self.delete_buffer_container(&mut bc, true);
            self.quad_containers[container_index as usize].quad_buffer_container_index = bc;
        }
        let c = &mut self.quad_containers[container_index as usize];
        c.quads.clear();
        c.quad_buffer_object_index = -1;
    }

    /// `DeleteQuadContainer`.
    pub fn delete_quad_container(&mut self, container_index: &mut i32) {
        if *container_index == -1 {
            return;
        }
        self.quad_container_reset(*container_index);
        self.quad_containers[*container_index as usize].free_index = self.first_free_quad_container;
        self.first_free_quad_container = *container_index;
        *container_index = -1;
    }

    /// Number of quads in a container.
    pub fn quad_container_len(&self, container_index: i32) -> usize {
        self.quad_containers[container_index as usize].quads.len()
    }

    fn check_quad_range(
        &self,
        container_index: i32,
        quad_offset: i32,
        quad_draw_num: &mut i32,
    ) -> bool {
        let n = self.quad_containers[container_index as usize].quads.len() as i32;
        if *quad_draw_num == -1 {
            *quad_draw_num = n - quad_offset;
        }
        if *quad_draw_num == 0 {
            return false;
        }
        assert!(
            quad_offset >= 0 && *quad_draw_num > 0 && quad_offset + *quad_draw_num <= n,
            "Invalid quad container rendered: QuadOffset={quad_offset} QuadDrawNum={quad_draw_num} NumQuads={n}"
        );
        true
    }

    /// Copies quads of a container into the vertex array (as triangles when
    /// `gfx_quad_as_triangle` is set, regardless of the backend).
    fn copy_container_quads(
        &mut self,
        container_index: i32,
        quad_offset: i32,
        quad_draw_num: i32,
    ) -> usize {
        let as_tri = self.config.gfx_quad_as_triangle != 0;
        let c = &self.quad_containers[container_index as usize];
        let quads = &c.quads[quad_offset as usize..(quad_offset + quad_draw_num) as usize];
        let per = if as_tri { 6 } else { 4 };
        for (i, q) in quads.iter().enumerate() {
            if as_tri {
                for (k, &v) in [0usize, 1, 2, 0, 2, 3].iter().enumerate() {
                    self.vertices[i * 6 + k] = q[v];
                }
            } else {
                self.vertices[i * 4..i * 4 + 4].copy_from_slice(q);
            }
        }
        per
    }

    /// `RenderQuadContainer(ContainerIndex, QuadDrawNum)`.
    pub fn render_quad_container_all(&mut self, container_index: i32, quad_draw_num: i32) {
        self.render_quad_container(container_index, 0, quad_draw_num, true);
    }

    /// `RenderQuadContainer`: `quad_draw_num == -1` draws to the end.
    pub fn render_quad_container(
        &mut self,
        container_index: i32,
        quad_offset: i32,
        mut quad_draw_num: i32,
        change_wrap_mode: bool,
    ) {
        if !self.check_quad_range(container_index, quad_offset, &mut quad_draw_num) {
            return;
        }
        if self.is_quad_container_buffering_enabled() {
            let bc = self.quad_containers[container_index as usize].quad_buffer_container_index;
            if bc == -1 {
                return;
            }
            if change_wrap_mode {
                self.wrap_clamp();
            }
            let cmd = Command::RenderQuadContainer {
                state: self.state,
                buffer_container_index: bc,
                draw_num: (quad_draw_num as u32).wrapping_mul(6),
                offset: (quad_offset as isize as usize).wrapping_mul(6 * 4),
            };
            self.add_cmd(cmd, None);
            self.cmd().add_render_calls(1);
        } else {
            let per = self.copy_container_quads(container_index, quad_offset, quad_draw_num);
            self.num_vertices += per * quad_draw_num as usize;
            self.drawing = Drawing::Quads;
            if change_wrap_mode {
                self.wrap_clamp();
            }
            self.flush_vertices(false);
            self.drawing = Drawing::None;
        }
        self.wrap_normal();
    }

    /// `RenderQuadContainerEx`: draws quads moved by (`x`, `y`) and scaled,
    /// rotated by the current rotation, all in the first vertex color.
    #[allow(clippy::too_many_arguments)]
    pub fn render_quad_container_ex(
        &mut self,
        container_index: i32,
        quad_offset: i32,
        mut quad_draw_num: i32,
        x: f32,
        y: f32,
        scale_x: f32,
        scale_y: f32,
    ) {
        if !self.check_quad_range(container_index, quad_offset, &mut quad_draw_num) {
            return;
        }
        if self.is_quad_container_buffering_enabled() {
            let c = &self.quad_containers[container_index as usize];
            let bc = c.quad_buffer_container_index;
            if bc == -1 {
                return;
            }
            let quad = c.quads[quad_offset as usize];
            self.wrap_clamp();

            let rect = self.screen().moved(Vec2::new(-x, -y));
            let scale = Vec2::new(scale_x, scale_y);
            let mut state = self.state;
            state.screen_tl = rect.top_left / scale;
            state.screen_br = rect.bottom_right / scale;

            let cmd = Command::RenderQuadContainerEx {
                state,
                buffer_container_index: bc,
                rotation: self.rotation,
                center: quad_center(&quad),
                vertex_color: color8_to_f(self.color[0]),
                draw_num: (quad_draw_num as u32).wrapping_mul(6),
                offset: (quad_offset as isize as usize).wrapping_mul(6 * 4),
            };
            self.add_cmd(cmd, None);
            self.cmd().add_render_calls(1);
        } else {
            let per = self.copy_container_quads(container_index, quad_offset, quad_draw_num);
            for i in 0..quad_draw_num as usize {
                let verts = &mut self.vertices[i * per..i * per + per];
                for v in verts.iter_mut() {
                    v.pos.x *= scale_x;
                    v.pos.y *= scale_y;
                    v.color = self.color[0];
                }
                if self.rotation != 0.0 {
                    let center = Vec2::new(
                        verts[0].pos.x + (verts[1].pos.x - verts[0].pos.x) / 2.0,
                        verts[0].pos.y + (verts[2].pos.y - verts[0].pos.y) / 2.0,
                    );
                    rotate(self.rotation, center, verts);
                }
                for v in verts.iter_mut() {
                    v.pos.x += x;
                    v.pos.y += y;
                }
                self.num_vertices += per;
            }
            self.drawing = Drawing::Quads;
            self.wrap_clamp();
            self.flush_vertices(false);
            self.drawing = Drawing::None;
        }
        self.wrap_normal();
    }

    /// `RenderQuadContainerAsSprite`.
    pub fn render_quad_container_as_sprite(
        &mut self,
        container_index: i32,
        quad_offset: i32,
        x: f32,
        y: f32,
        scale_x: f32,
        scale_y: f32,
    ) {
        self.render_quad_container_ex(container_index, quad_offset, 1, x, y, scale_x, scale_y);
    }

    /// `RenderQuadContainerAsSpriteMultiple`.
    pub fn render_quad_container_as_sprite_multiple(
        &mut self,
        container_index: i32,
        quad_offset: i32,
        render_info: &[RenderSpriteInfo],
    ) {
        let draw_count = render_info.len();
        if draw_count == 0 {
            return;
        }
        if self.is_quad_container_buffering_enabled() {
            let c = &self.quad_containers[container_index as usize];
            let bc = c.quad_buffer_container_index;
            if bc == -1 {
                return;
            }
            // the center comes from the container's first quad, not `quad_offset`
            let quad = c.quads[0];
            self.wrap_clamp();

            let size = size_of::<RenderSpriteInfo>() * draw_count;
            if !self.cmd().alloc_data(size) {
                self.kick_command_buffer();
                if !self.cmd().alloc_data(size) {
                    log::error!(
                        target: "graphics",
                        "Failed to allocate data for quad container render info. DrawCount={draw_count}"
                    );
                    return;
                }
            }
            let cmd = Command::RenderQuadContainerAsSpriteMultiple {
                state: self.state,
                buffer_container_index: bc,
                render_info: render_info.to_vec(),
                center: quad_center(&quad),
                vertex_color: color8_to_f(self.color[0]),
                draw_num: 6,
                draw_count: draw_count as u32,
                offset: (quad_offset as isize as usize).wrapping_mul(6 * 4),
            };
            self.add_cmd(cmd, Some(size));
            self.cmd()
                .add_render_calls((draw_count - 1) / GRAPHICS_MAX_QUADS_RENDER_COUNT + 1);
            self.wrap_normal();
        } else {
            for info in render_info {
                self.quads_set_rotation(info.rotation);
                self.render_quad_container_as_sprite(
                    container_index,
                    quad_offset,
                    info.pos.x,
                    info.pos.y,
                    info.scale,
                    info.scale,
                );
            }
        }
    }

    // ---- buffer objects ------------------------------------------------

    fn check_one_time_use(flags: i32, size: usize) {
        assert!(
            (flags & BUFFER_OBJECT_CREATE_FLAGS_ONE_TIME_USE_BIT) == 0
                || size
                    <= MAX_VERTICES * size_of::<VertexTex3DStream>().max(size_of::<VertexTex3D>()),
            "If BUFFER_OBJECT_CREATE_FLAGS_ONE_TIME_USE_BIT is used, then the buffer size must not exceed max(sizeof(CCommandBuffer::SVertexTex3DStream), sizeof(CCommandBuffer::SVertexTex3D)) * CCommandBuffer::MAX_VERTICES"
        );
    }

    fn alloc_buffer_object_index(&mut self) -> i32 {
        if self.first_free_buffer_object_index == -1 {
            let index = self.buffer_object_indices.len() as i32;
            self.buffer_object_indices.push(index);
            index
        } else {
            let index = self.first_free_buffer_object_index;
            self.first_free_buffer_object_index = self.buffer_object_indices[index as usize];
            self.buffer_object_indices[index as usize] = index;
            index
        }
    }

    /// The copying upload shared by create/recreate: inline when the data
    /// fits the data buffer, otherwise as following updates in chunks.
    fn upload_buffer_object(&mut self, index: i32, data: &[u8], flags: i32, recreate: bool) {
        let make = |upload_data: Option<Vec<u8>>| {
            if recreate {
                Command::RecreateBufferObject {
                    buffer_index: index,
                    upload_data,
                    data_size: data.len(),
                    flags,
                }
            } else {
                Command::CreateBufferObject {
                    buffer_index: index,
                    upload_data,
                    data_size: data.len(),
                    flags,
                }
            }
        };
        if data.len() <= CMD_BUFFER_DATA_BUFFER_SIZE {
            self.alloc_command_buffer_data(data.len());
            self.add_cmd(make(Some(data.to_vec())), Some(data.len()));
        } else {
            self.add_cmd(make(None), None);
            let mut offset = 0;
            while offset < data.len() {
                let size = (data.len() - offset).min(CMD_BUFFER_DATA_BUFFER_SIZE);
                self.update_buffer_object(index, &data[offset..offset + size], offset);
                offset += size;
            }
        }
    }

    /// `CreateBufferObject` (copying): returns the buffer index.
    pub fn create_buffer_object(&mut self, data: &[u8], flags: i32) -> i32 {
        let index = self.alloc_buffer_object_index();
        Self::check_one_time_use(flags, data.len());
        self.upload_buffer_object(index, data, flags, false);
        index
    }

    /// `CreateBufferObject` with `IsMovedPointer`: the data is handed to the
    /// backend without going through the command data buffer.
    pub fn create_buffer_object_moved(&mut self, data: Vec<u8>, flags: i32) -> i32 {
        let index = self.alloc_buffer_object_index();
        Self::check_one_time_use(flags, data.len());
        let cmd = Command::CreateBufferObject {
            buffer_index: index,
            data_size: data.len(),
            upload_data: Some(data),
            flags,
        };
        self.add_cmd(cmd, None);
        index
    }

    /// `RecreateBufferObject` (copying).
    pub fn recreate_buffer_object(&mut self, buffer_index: i32, data: &[u8], flags: i32) {
        Self::check_one_time_use(flags, data.len());
        self.upload_buffer_object(buffer_index, data, flags, true);
    }

    /// `RecreateBufferObject` with `IsMovedPointer`.
    pub fn recreate_buffer_object_moved(&mut self, buffer_index: i32, data: Vec<u8>, flags: i32) {
        Self::check_one_time_use(flags, data.len());
        let cmd = Command::RecreateBufferObject {
            buffer_index,
            data_size: data.len(),
            upload_data: Some(data),
            flags,
        };
        self.add_cmd(cmd, None);
    }

    /// `UpdateBufferObjectInternal` (copying).
    pub fn update_buffer_object(&mut self, buffer_index: i32, data: &[u8], offset: usize) {
        self.alloc_command_buffer_data(data.len());
        let cmd = Command::UpdateBufferObject {
            buffer_index,
            offset,
            upload_data: data.to_vec(),
        };
        self.add_cmd(cmd, Some(data.len()));
    }

    /// `UpdateBufferObjectInternal` with `IsMovedPointer`.
    pub fn update_buffer_object_moved(&mut self, buffer_index: i32, data: Vec<u8>, offset: usize) {
        self.add_cmd(
            Command::UpdateBufferObject {
                buffer_index,
                offset,
                upload_data: data,
            },
            None,
        );
    }

    /// `CopyBufferObjectInternal`.
    pub fn copy_buffer_object(
        &mut self,
        write_buffer_index: i32,
        read_buffer_index: i32,
        write_offset: usize,
        read_offset: usize,
        copy_size: usize,
    ) {
        let cmd = Command::CopyBufferObject {
            write_buffer_index,
            read_buffer_index,
            read_offset,
            write_offset,
            copy_size,
        };
        self.add_cmd(cmd, None);
    }

    /// `DeleteBufferObject`.
    pub fn delete_buffer_object(&mut self, buffer_index: i32) {
        if buffer_index == -1 {
            return;
        }
        self.add_cmd(Command::DeleteBufferObject { buffer_index }, None);
        self.buffer_object_indices[buffer_index as usize] = self.first_free_buffer_object_index;
        self.first_free_buffer_object_index = buffer_index;
    }

    /// `CreateBufferContainer`: a vertex layout over a buffer object.
    pub fn create_buffer_container(&mut self, info: &BufferContainerInfo) -> i32 {
        let index = if self.first_free_vertex_array_info == -1 {
            let index = self.vertex_array_info.len() as i32;
            self.vertex_array_info.push(VertexArrayInfo {
                associated_buffer_object_index: 0,
                free_index: -1,
            });
            index
        } else {
            let index = self.first_free_vertex_array_info;
            self.first_free_vertex_array_info = self.vertex_array_info[index as usize].free_index;
            self.vertex_array_info[index as usize].free_index = index;
            index
        };
        let size = info.attributes.len() * CPP_ATTRIBUTE_SIZE;
        self.alloc_command_buffer_data(size);
        let cmd = Command::CreateBufferContainer {
            buffer_container_index: index,
            stride: info.stride,
            vert_buffer_binding_index: info.vert_buffer_binding_index,
            attributes: info.attributes.clone(),
        };
        self.add_cmd(cmd, Some(size));
        self.vertex_array_info[index as usize].associated_buffer_object_index =
            info.vert_buffer_binding_index;
        index
    }

    /// `DeleteBufferContainer`: with `destroy_all_bo` the associated buffer
    /// object is freed too.
    pub fn delete_buffer_container(&mut self, container_index: &mut i32, destroy_all_bo: bool) {
        if *container_index == -1 {
            return;
        }
        let ci = *container_index as usize;
        self.add_cmd(
            Command::DeleteBufferContainer {
                buffer_container_index: *container_index,
                destroy_all_bo,
            },
            None,
        );
        if destroy_all_bo {
            let bo = self.vertex_array_info[ci].associated_buffer_object_index;
            if bo != -1 {
                self.buffer_object_indices[bo as usize] = self.first_free_buffer_object_index;
                self.first_free_buffer_object_index = bo;
            }
        }
        self.vertex_array_info[ci].associated_buffer_object_index = -1;
        self.vertex_array_info[ci].free_index = self.first_free_vertex_array_info;
        self.first_free_vertex_array_info = *container_index;
        *container_index = -1;
    }

    /// `UpdateBufferContainerInternal`.
    pub fn update_buffer_container(&mut self, container_index: i32, info: &BufferContainerInfo) {
        let size = info.attributes.len() * CPP_ATTRIBUTE_SIZE;
        self.alloc_command_buffer_data(size);
        let cmd = Command::UpdateBufferContainer {
            buffer_container_index: container_index,
            stride: info.stride,
            vert_buffer_binding_index: info.vert_buffer_binding_index,
            attributes: info.attributes.clone(),
        };
        self.add_cmd(cmd, Some(size));
        self.vertex_array_info[container_index as usize].associated_buffer_object_index =
            info.vert_buffer_binding_index;
    }

    /// `IndicesNumRequiredNotify`.
    pub fn indices_num_required_notify(&mut self, required_indices_count: u32) {
        self.add_cmd(
            Command::IndicesRequiredNumNotify {
                required_indices_num: required_indices_count,
            },
            None,
        );
    }

    // ---- sprites -------------------------------------------------------

    /// `SelectSprite(const CDataSprite *, Flags)`.
    pub fn select_sprite_data(&mut self, sprite: &DataSprite, flags: i32) {
        let (x, y, w, h) = (sprite.x, sprite.y, sprite.w, sprite.h);
        let cx = sprite.set.gridx;
        let cy = sprite.set.gridy;

        self.sprite_scale = Self::sprite_scale_impl(w, h);

        let mut x1 = x as f32 / cx as f32 + 0.5 / (cx * 32) as f32;
        let mut x2 = (x + w) as f32 / cx as f32 - 0.5 / (cx * 32) as f32;
        let mut y1 = y as f32 / cy as f32 + 0.5 / (cy * 32) as f32;
        let mut y2 = (y + h) as f32 / cy as f32 - 0.5 / (cy * 32) as f32;

        if flags & SPRITE_FLAG_FLIP_Y != 0 {
            std::mem::swap(&mut y1, &mut y2);
        }
        if flags & SPRITE_FLAG_FLIP_X != 0 {
            std::mem::swap(&mut x1, &mut x2);
        }
        self.quads_set_subset(x1, y1, x2, y2);
    }

    /// `SelectSprite(Id, Flags)`: a sprite of `g_pData`.
    pub fn select_sprite(&mut self, id: i32, flags: i32) {
        let sprites = renet_protocol::data::DATA.sprites;
        assert!(id >= 0 && (id as usize) < sprites.len(), "Id invalid");
        self.select_sprite_data(&sprites[id as usize], flags);
    }

    /// `SelectSprite7`: a sprite of the 0.7 `g_pData`.
    pub fn select_sprite7(&mut self, id: i32, flags: i32) {
        let sprites = renet_protocol::data7::DATA.sprites;
        assert!(id >= 0 && (id as usize) < sprites.len(), "Id invalid");
        self.select_sprite_data(&sprites[id as usize], flags);
    }

    /// `GetSpriteScaleImpl`: the sprite size normalized to unit diagonal.
    pub fn sprite_scale_impl(width: i32, height: i32) -> Vec2 {
        let (w, h) = (width as f32, height as f32);
        let f = (w * w + h * h).sqrt();
        Vec2::new(width as f32 / f, height as f32 / f)
    }

    /// `GetSpriteScale(const CDataSprite *)`.
    pub fn sprite_scale_of(sprite: &DataSprite) -> Vec2 {
        Self::sprite_scale_impl(sprite.w, sprite.h)
    }

    /// `GetSpriteScale(Id)`.
    pub fn sprite_scale(id: i32) -> Vec2 {
        Self::sprite_scale_of(&renet_protocol::data::DATA.sprites[id as usize])
    }

    /// `DrawSprite(x, y, Size)`: the selected sprite centered at (x, y).
    pub fn draw_sprite(&mut self, x: f32, y: f32, size: f32) {
        let mut q = [QuadItem::new(
            x,
            y,
            size * self.sprite_scale.x,
            size * self.sprite_scale.y,
        )];
        self.quads_draw(&mut q);
    }

    /// `DrawSprite(x, y, ScaledWidth, ScaledHeight)`.
    pub fn draw_sprite_scaled(&mut self, x: f32, y: f32, scaled_width: f32, scaled_height: f32) {
        let mut q = [QuadItem::new(x, y, scaled_width, scaled_height)];
        self.quads_draw(&mut q);
    }

    /// `QuadContainerAddSprite(Index, x, y, Size)`.
    pub fn quad_container_add_sprite_at(
        &mut self,
        container_index: i32,
        x: f32,
        y: f32,
        size: f32,
    ) -> i32 {
        self.quad_container_add_quads(container_index, &[QuadItem::new(x, y, size, size)])
    }

    /// `QuadContainerAddSprite(Index, Size)`: centered on the origin.
    pub fn quad_container_add_sprite(&mut self, container_index: i32, size: f32) -> i32 {
        self.quad_container_add_quads(
            container_index,
            &[QuadItem::new(-size / 2.0, -size / 2.0, size, size)],
        )
    }

    /// `QuadContainerAddSprite(Index, Width, Height)`: centered on the origin.
    pub fn quad_container_add_sprite_wh(
        &mut self,
        container_index: i32,
        width: f32,
        height: f32,
    ) -> i32 {
        self.quad_container_add_quads(
            container_index,
            &[QuadItem::new(-width / 2.0, -height / 2.0, width, height)],
        )
    }

    /// `QuadContainerAddSprite(Index, X, Y, Width, Height)`.
    pub fn quad_container_add_sprite_rect(
        &mut self,
        container_index: i32,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
    ) -> i32 {
        self.quad_container_add_quads(container_index, &[QuadItem::new(x, y, width, height)])
    }

    // ---- init and window -----------------------------------------------

    /// `IssueInit`.
    fn issue_init(&mut self) -> i32 {
        let is_purely_windowed = self.config.gfx_fullscreen == 0;
        let is_exclusive_fullscreen = self.config.gfx_fullscreen == 1;
        let is_desktop_fullscreen =
            self.config.gfx_fullscreen == 2 || self.config.gfx_fullscreen == 3;

        let mut flags = 0;
        if is_exclusive_fullscreen {
            flags |= init_flag::FULLSCREEN;
        } else if is_desktop_fullscreen {
            flags |= init_flag::DESKTOP_FULLSCREEN;
        } else if is_purely_windowed {
            flags |= init_flag::RESIZABLE;
            if self.config.gfx_borderless != 0 {
                flags |= init_flag::BORDERLESS;
            }
        }
        if self.config.gfx_vsync != 0 {
            flags |= init_flag::VSYNC;
        }

        let mut init = BackendInit {
            name: "ReNet Extented".to_string(),
            screen: self.config.gfx_screen,
            width: self.config.gfx_screen_width,
            height: self.config.gfx_screen_height,
            refresh_rate: self.config.gfx_screen_refresh_rate,
            fsaa_samples: self.config.gfx_fsaa_samples,
            flags,
            gl_major: self.config.gfx_gl_major,
            gl_minor: self.config.gfx_gl_minor,
            gl_patch: self.config.gfx_gl_patch,
            backend_name: self.config.gfx_backend.clone(),
            gpu_name: self.config.gfx_gpu_name.clone(),
            render_thread_count: self.config.gfx_render_thread_count,
            texture_lod_bias: self.config.gfx_gl_texture_lod_bias,
            dbg_gfx: self.config.dbg_gfx,
            desktop_width: self.desktop_size.0,
            desktop_height: self.desktop_size.1,
            current_width: self.screen_width,
            current_height: self.screen_height,
        };
        let result = self.backend.init(&mut init);
        self.config.gfx_screen = init.screen;
        self.config.gfx_screen_width = init.width;
        self.config.gfx_screen_height = init.height;
        self.config.gfx_screen_refresh_rate = init.refresh_rate;
        self.config.gfx_fsaa_samples = init.fsaa_samples;
        self.config.gfx_gl_major = init.gl_major;
        self.config.gfx_gl_minor = init.gl_minor;
        self.config.gfx_gl_patch = init.gl_patch;
        self.config.gfx_backend = init.backend_name;
        self.config.gfx_gpu_name = init.gpu_name;
        self.desktop_size = (init.desktop_width, init.desktop_height);
        self.screen_width = init.current_width;
        self.screen_height = init.current_height;

        self.drawable_width = self.screen_width;
        self.drawable_height = self.screen_height;
        self.add_backend_warning_if_exists();
        if result == 0 {
            self.caps = self.backend.caps();
            self.text_buffering = self.caps.quad_container_buffering && self.caps.text_buffering;
            self.screen_hidpi_scale =
                self.screen_width as f32 / self.config.gfx_screen_width as f32;
            self.screen_refresh_rate = self.config.gfx_screen_refresh_rate;
        }
        result
    }

    /// `AdjustViewport`: excludes the display cutout and limits the aspect
    /// ratio to at most 5:4 (portrait gets letterboxed).
    fn adjust_viewport(&mut self, send_viewport_change_to_backend: bool) {
        let (inset_left, inset_right) = self.backend.display_cutout_insets();
        self.viewport_x = inset_left;
        self.screen_width = self.drawable_width - inset_left - inset_right;

        if self.screen_height > 4 * self.screen_width / 5 {
            self.is_forced_viewport = true;
            self.screen_height = 4 * self.screen_width / 5;
        } else {
            self.is_forced_viewport = false;
        }

        if send_viewport_change_to_backend
            && (self.screen_width != self.drawable_width
                || self.screen_height != self.drawable_height)
        {
            self.update_viewport(
                self.viewport_x,
                0,
                self.screen_width,
                self.screen_height,
                true,
            );
        }
    }

    /// `UpdateViewport`.
    pub fn update_viewport(&mut self, x: i32, y: i32, w: i32, h: i32, by_resize: bool) {
        let cmd = Command::UpdateViewport {
            x,
            y,
            width: w,
            height: h,
            drawable_width: self.drawable_width,
            drawable_height: self.drawable_height,
            by_resize,
        };
        self.add_cmd(cmd, None);
    }

    /// `AddBackEndWarningIfExists`.
    fn add_backend_warning_if_exists(&mut self) {
        if let Some(err) = self.backend.error_string() {
            self.add_warning(Warning::new(localize(&err).to_string()));
        }
    }

    /// `InitWindow`: tries lower FSAA, GL versions and resolutions until the
    /// backend initializes.
    fn init_window(&mut self) -> i32 {
        let mut error_code = self.issue_init();
        if error_code == 0 {
            return 0;
        }

        while self.config.gfx_fsaa_samples != 0 {
            if self.config.gfx_fsaa_samples > 4 {
                self.config.gfx_fsaa_samples = 4;
            } else {
                self.config.gfx_fsaa_samples = 0;
            }
            if self.config.gfx_fsaa_samples != 0 {
                log::warn!(
                    target: "gfx",
                    "Failed to initialize graphics. Lowering FSAA to {} and trying again.",
                    self.config.gfx_fsaa_samples
                );
            } else {
                log::warn!(target: "gfx", "Failed to initialize graphics. Disabling FSAA and trying again.");
            }
            error_code = self.issue_init();
            if error_code == 0 {
                return 0;
            }
        }

        let mut gl_init_try_count = 0usize;
        while error_code == error_code::GL_CONTEXT_FAILED
            || error_code == error_code::GL_VERSION_FAILED
        {
            if error_code == error_code::GL_CONTEXT_FAILED {
                let c = &mut self.config;
                let (major, minor, patch) = (c.gfx_gl_major, c.gfx_gl_minor, c.gfx_gl_patch);
                let next = if major >= 4 {
                    Some((3, 3, 0))
                } else if major == 3 && minor >= 1 {
                    Some((3, 0, 0))
                } else if major == 3 && minor == 0 {
                    Some((2, 1, 0))
                } else if major == 2 && minor >= 1 {
                    Some((2, 0, 0))
                } else if major == 2 && minor == 0 {
                    Some((1, 5, 0))
                } else if major == 1 && minor == 5 {
                    Some((1, 4, 0))
                } else if major == 1 && minor == 4 {
                    Some((1, 3, 0))
                } else if major == 1 && minor == 3 {
                    Some((1, 2, 1))
                } else if major == 1 && minor == 2 {
                    Some((1, 1, 0))
                } else {
                    None
                };
                let _ = patch;
                if let Some((a, b, p)) = next {
                    c.gfx_gl_major = a;
                    c.gfx_gl_minor = b;
                    c.gfx_gl_patch = p;
                }
            }
            log::warn!(
                target: "gfx",
                "Failed to initialize graphics. Setting GL version {}.{}.{} and trying again.",
                self.config.gfx_gl_major,
                self.config.gfx_gl_minor,
                self.config.gfx_gl_patch
            );

            error_code = self.issue_init();
            if error_code == 0 {
                return 0;
            }
            gl_init_try_count += 1;
            if gl_init_try_count >= 9 {
                break;
            }
        }

        if self.config.gfx_screen_width != 640 || self.config.gfx_screen_height != 480 {
            self.config.gfx_screen_width = 640;
            self.config.gfx_screen_height = 480;
            log::warn!(
                target: "gfx",
                "Failed to initialize graphics. Setting resolution to {}x{} and trying again.",
                self.config.gfx_screen_width,
                self.config.gfx_screen_height
            );
            if self.issue_init() == 0 {
                return 0;
            }
        }

        self.config.gfx_gl_major = 1;
        self.config.gfx_gl_minor = 4;
        self.config.gfx_gl_patch = 0;
        log::warn!(
            target: "gfx",
            "Failed to initialize graphics. Setting GL version {}.{}.{} and trying again.",
            self.config.gfx_gl_major,
            self.config.gfx_gl_minor,
            self.config.gfx_gl_patch
        );
        if self.issue_init() == 0 {
            return 0;
        }

        log::error!(target: "gfx", "Failed to initialize graphics. Out of ideas.");
        -1
    }

    /// `Init`: opens the window/context and creates the null texture.
    /// Returns 0 on success.
    pub fn init(&mut self) -> i32 {
        self.first_free_texture = 0;
        self.texture_indices = (1..=MAX_TEXTURES as i32).collect();
        self.first_free_vertex_array_info = -1;
        self.first_free_buffer_object_index = -1;
        self.first_free_quad_container = -1;

        if self.init_window() != 0 {
            return -1;
        }

        for mode in &mut self.fake_modes {
            mode.window_width = (mode.canvas_width as f32 / self.screen_hidpi_scale) as i32;
            mode.window_height = (mode.canvas_height as f32 / self.screen_hidpi_scale) as i32;
            mode.refresh_rate = self.config.gfx_screen_refresh_rate;
        }

        self.command_buffer = Some(CommandBuffer::new(
            CMD_BUFFER_CMD_BUFFER_SIZE,
            CMD_BUFFER_DATA_BUFFER_SIZE,
        ));

        // the null texture, id 0: red, green, blue and yellow quadrants
        {
            const DIM: usize = 16;
            let mut image = ImageInfo::new(DIM, DIM, ImageFormat::Rgba);
            for y in 0..DIM {
                for x in 0..DIM {
                    let color: [u8; 4] = match (x < DIM / 2, y < DIM / 2) {
                        (true, true) => [0xff, 0x00, 0x00, 0xff],
                        (false, true) => [0x00, 0xff, 0x00, 0xff],
                        (true, false) => [0x00, 0x00, 0xff, 0xff],
                        (false, false) => [0xff, 0xff, 0x00, 0xff],
                    };
                    image.data[(y * DIM + x) * 4..(y * DIM + x) * 4 + 4].copy_from_slice(&color);
                }
            }
            self.null_texture.invalidate();
            let flags = self.texture_load_flags();
            self.null_texture = self.load_texture_raw(&image, flags, Some("null-texture"));
            assert!(self.null_texture.is_null_texture(), "Null texture invalid");
        }

        log::info!(target: "gfx|color=997fff", "GPU vendor: {}", self.vendor_string());
        log::info!(target: "gfx|color=997fff", "GPU renderer: {}", self.renderer_string());
        log::info!(target: "gfx|color=997fff", "GPU version: {}", self.version_string());

        self.adjust_viewport(true);
        0
    }

    /// `Shutdown`.
    pub fn shutdown(&mut self) {
        self.backend.shutdown();
        self.command_buffer = None;
    }

    pub fn null_texture(&self) -> TextureHandle {
        self.null_texture
    }

    pub fn num_screens(&self) -> i32 {
        self.backend.num_screens()
    }

    pub fn screen_name(&self, screen: i32) -> String {
        self.backend.screen_name(screen)
    }

    fn notify_prop_changed(&mut self) {
        for l in &mut self.prop_change_listeners {
            l();
        }
    }

    pub fn minimize(&mut self) {
        self.backend.minimize();
        self.notify_prop_changed();
    }

    /// `SetWindowParams`.
    pub fn set_window_params(&mut self, fullscreen_mode: i32, is_borderless: bool) {
        self.config.gfx_fullscreen = fullscreen_mode.clamp(0, 3);
        self.config.gfx_borderless = is_borderless as i32;
        self.backend
            .set_window_params(self.config.gfx_fullscreen, self.config.gfx_borderless != 0);
        let cur = self.backend.current_video_mode(
            self.screen_hidpi_scale,
            self.desktop_size.0,
            self.desktop_size.1,
            self.config.gfx_screen,
        );
        self.got_resized(cur.window_width, cur.window_height, cur.refresh_rate);
        self.notify_prop_changed();
    }

    /// `SetWindowScreen`.
    pub fn set_window_screen(&mut self, index: i32, move_to_center: bool) -> bool {
        let mut desktop = self.desktop_size;
        let ok = self
            .backend
            .set_window_screen(index, move_to_center, &mut desktop);
        self.desktop_size = desktop;
        if !ok {
            return false;
        }
        self.got_resized(
            self.config.gfx_screen_width,
            self.config.gfx_screen_height,
            self.config.gfx_screen_refresh_rate,
        );
        self.notify_prop_changed();
        true
    }

    /// `SwitchWindowScreen`.
    pub fn switch_window_screen(&mut self, index: i32, move_to_center: bool) -> bool {
        let is_fullscreen = self.config.gfx_fullscreen;
        let is_borderless = self.config.gfx_borderless;
        let is_purely_windowed = is_fullscreen == 0 && is_borderless == 0;

        if !self.set_window_screen(index, !is_purely_windowed || move_to_center) {
            return false;
        }
        if is_fullscreen != 3 && !is_purely_windowed {
            self.set_window_params(3, false);
        }
        if !is_purely_windowed {
            let cur = self.current_video_mode(index);
            self.config.gfx_screen_width = cur.window_width;
            self.config.gfx_screen_height = cur.window_height;
            self.config.gfx_screen_refresh_rate = cur.refresh_rate;
            self.resize_to_screen();
        }
        self.set_window_params(is_fullscreen, is_borderless != 0);
        true
    }

    /// `Move`: the window moved (maybe to another screen).
    pub fn window_moved(&mut self, _x: i32, _y: i32) {
        let cur_screen = self.backend.window_screen();
        let mut desktop = self.desktop_size;
        let ok = self.backend.update_display_mode(cur_screen, &mut desktop);
        self.desktop_size = desktop;
        if !ok {
            return;
        }
        self.got_resized(
            self.config.gfx_screen_width,
            self.config.gfx_screen_height,
            self.config.gfx_screen_refresh_rate,
        );
        self.notify_prop_changed();
    }

    /// `SetScreenSize`.
    pub fn set_screen_size(&mut self, width: i32, height: i32) {
        self.screen_width = width;
        self.screen_height = height;
        self.update_viewport(0, 0, width, height, true);
    }

    /// `Resize`.
    pub fn resize(&mut self, w: i32, h: i32, refresh_rate: i32) -> bool {
        if self.window_width() == w
            && self.window_height() == h
            && refresh_rate == self.screen_refresh_rate
        {
            return false;
        }
        if self.backend.resize_window(w, h, refresh_rate) {
            let _cur = self.backend.current_video_mode(
                self.screen_hidpi_scale,
                self.desktop_size.0,
                self.desktop_size.1,
                self.config.gfx_screen,
            );
            self.got_resized(w, h, refresh_rate);
            return true;
        }
        false
    }

    /// `ResizeToScreen`.
    pub fn resize_to_screen(&mut self) {
        if self.resize(
            self.config.gfx_screen_width,
            self.config.gfx_screen_height,
            self.config.gfx_screen_refresh_rate,
        ) {
            return;
        }
        self.config.gfx_screen_width = self.screen_width();
        self.config.gfx_screen_height = self.screen_height();
        self.config.gfx_screen_refresh_rate = self.screen_refresh_rate;
    }

    /// `GotResized`: the window size changed (`refresh_rate == -1` keeps the
    /// configured rate).
    pub fn got_resized(&mut self, w: i32, h: i32, mut refresh_rate: i32) {
        if refresh_rate == -1 {
            refresh_rate = self.config.gfx_screen_refresh_rate;
        }
        let prev_canvas = (self.screen_width, self.screen_height);
        let (sw, sh) = self.backend.viewport_size();
        self.screen_width = sw;
        self.screen_height = sh;
        self.drawable_width = sw;
        self.drawable_height = sh;

        self.adjust_viewport(false);

        self.screen_refresh_rate = refresh_rate;
        self.config.gfx_screen_width = w;
        self.config.gfx_screen_height = h;
        self.config.gfx_screen_refresh_rate = self.screen_refresh_rate;

        let old_dpi = self.screen_hidpi_scale;
        self.screen_hidpi_scale = self.drawable_width as f32 / self.config.gfx_screen_width as f32;
        if old_dpi != self.screen_hidpi_scale {
            self.notify_prop_changed();
        }

        self.update_viewport(
            self.viewport_x,
            0,
            self.screen_width,
            self.screen_height,
            true,
        );

        self.kick_command_buffer();
        self.wait_for_idle();

        if prev_canvas != (self.screen_width, self.screen_height) {
            for l in &mut self.resize_listeners {
                l();
            }
        }
    }

    pub fn is_screen_keyboard_shown(&mut self) -> bool {
        self.backend.is_screen_keyboard_shown()
    }

    pub fn add_window_resize_listener(&mut self, f: Box<dyn FnMut()>) {
        self.resize_listeners.push(f);
    }

    pub fn add_window_prop_change_listener(&mut self, f: Box<dyn FnMut()>) {
        self.prop_change_listeners.push(f);
    }

    pub fn window_screen(&mut self) -> i32 {
        self.backend.window_screen()
    }

    pub fn window_destroy_ntf(&mut self, window_id: u32) {
        self.backend.window_destroy_ntf(window_id);
        self.add_cmd(Command::WindowDestroyNtf { window_id }, None);
        self.kick_command_buffer();
        self.wait_for_idle();
    }

    pub fn window_create_ntf(&mut self, window_id: u32) {
        self.backend.window_create_ntf(window_id);
        self.add_cmd(Command::WindowCreateNtf { window_id }, None);
        self.kick_command_buffer();
        self.wait_for_idle();
    }

    pub fn window_active(&mut self) -> i32 {
        self.backend.window_active()
    }

    pub fn window_open(&mut self) -> i32 {
        self.backend.window_open()
    }

    pub fn set_window_grab(&mut self, grab: bool) {
        self.backend.set_window_grab(grab);
    }

    pub fn notify_window(&mut self) {
        self.backend.notify_window();
    }

    pub fn notify_desktop(&mut self, title: &str, message: &str) {
        self.backend.notify_desktop(title, message);
    }

    /// `ReadPixel`: the color is filled in during the next [`Self::swap`].
    pub fn read_pixel(&mut self, position: IVec2, color: Arc<Mutex<ColorRgba>>) {
        assert!(
            position.x >= 0 && position.x < self.screen_width(),
            "ReadPixel position x out of range"
        );
        assert!(
            position.y >= 0 && position.y < self.screen_height(),
            "ReadPixel position y out of range"
        );
        self.read_pixel_position = position;
        self.read_pixel_color = Some(color);
    }

    fn read_pixel_direct(&mut self, swapped: &Arc<Mutex<bool>>) {
        let Some(color) = self.read_pixel_color.take() else {
            return;
        };
        let cmd = Command::TrySwapAndReadPixel {
            position: self.read_pixel_position,
            color,
            swapped: swapped.clone(),
        };
        self.add_cmd(cmd, None);
        self.kick_command_buffer();
        self.wait_for_idle();
    }

    fn screenshot_direct(&mut self, swapped: &Arc<Mutex<bool>>) {
        if !self.do_screenshot {
            return;
        }
        self.do_screenshot = false;
        if self.window_active() == 0 {
            return;
        }
        let image = Arc::new(Mutex::new(None));
        self.add_cmd(
            Command::TrySwapAndScreenshot {
                image: image.clone(),
                swapped: swapped.clone(),
            },
            None,
        );
        self.kick_command_buffer();
        self.wait_for_idle();

        let taken = image.lock().unwrap().take();
        match taken {
            Some(image) => {
                let name = self.screenshot_name.clone();
                let (file, whole_path) = match &self.storage {
                    Some(s) => s.open_write(&name, STORAGE_TYPE_SAVE),
                    None => (None, name.clone()),
                };
                // `CScreenshotSaveJob`: saved off the render thread
                std::thread::spawn(move || {
                    if save_png_file(file, &name, &image).is_ok() {
                        log::info!(target: "client|color=ff994c", "Saved screenshot to '{whole_path}'");
                    } else {
                        log::error!(target: "client|color=ff994c", "Failed to save screenshot to '{whole_path}'");
                    }
                });
            }
            None => log::error!(target: "graphics", "Failed to create screenshot"),
        }
    }

    /// `TakeScreenshot`: saved as `screenshots/<name>_<timestamp>.png` at the
    /// next swap.
    pub fn take_screenshot(&mut self, filename: Option<&str>) {
        let date = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S").to_string();
        self.screenshot_name = c_truncate(
            format!(
                "screenshots/{}_{}.png",
                filename.unwrap_or("screenshot"),
                date
            ),
            512,
        );
        self.do_screenshot = true;
    }

    /// `TakeCustomScreenshot`.
    pub fn take_custom_screenshot(&mut self, filename: &str) {
        self.screenshot_name = c_truncate(filename.to_string(), 512);
        self.do_screenshot = true;
    }

    /// `ReadFramebuffer`: the presented frame.
    pub fn read_framebuffer(&mut self) -> Option<ImageInfo> {
        let image = Arc::new(Mutex::new(None));
        let swapped = Arc::new(Mutex::new(false));
        self.add_cmd(
            Command::TrySwapAndScreenshot {
                image: image.clone(),
                swapped,
            },
            None,
        );
        self.kick_command_buffer();
        self.wait_for_idle();
        image.lock().unwrap().take()
    }

    /// Configures frame-blending motion blur on the active backend.
    pub fn set_motion_blur(&mut self, enabled: bool, strength: i32) {
        self.backend.set_motion_blur(enabled, strength);
    }

    /// Configures 3D color LUT post-processing (`1024x32` RGBA8) on the active backend.
    pub fn set_color_lut(&mut self, enabled: bool, version: u64, lut_rgba: &[u8]) {
        self.backend.set_color_lut(enabled, version, lut_rgba);
    }

    /// Configures screen-space jump shockwave distortion rings on the active backend.
    pub fn set_shockwaves(&mut self, aspect: f32, waves: &[[f32; 4]]) {
        self.backend.set_shockwaves(aspect, waves);
    }

    /// `Swap`: ends the frame.
    pub fn swap(&mut self) {
        let swapped = Arc::new(Mutex::new(false));
        self.screenshot_direct(&swapped);
        self.read_pixel_direct(&swapped);
        if !*swapped.lock().unwrap() {
            self.add_cmd(Command::Swap, None);
        }
        self.kick_command_buffer();
    }

    /// `SetVSync`.
    pub fn set_vsync(&mut self, state: bool) -> bool {
        if self.command_buffer.is_none() {
            return true;
        }
        let ret_ok = Arc::new(Mutex::new(false));
        self.add_cmd(
            Command::VSync {
                vsync: state as i32,
                ret_ok: ret_ok.clone(),
            },
            None,
        );
        self.kick_command_buffer();
        self.wait_for_idle();
        let ok = *ret_ok.lock().unwrap();
        if ok {
            self.config.gfx_vsync = state as i32;
        }
        ok
    }

    /// `SetMultiSampling`: returns (success, sample count the backend uses).
    pub fn set_multi_sampling(
        &mut self,
        requested: u32,
        multi_sampling_count_backend: &mut u32,
    ) -> bool {
        if self.command_buffer.is_none() {
            return true;
        }
        let reply = Arc::new(Mutex::new((*multi_sampling_count_backend, false)));
        self.add_cmd(
            Command::MultiSampling {
                requested_multi_sampling_count: requested,
                reply: reply.clone(),
            },
            None,
        );
        self.kick_command_buffer();
        self.wait_for_idle();
        let (count, ok) = *reply.lock().unwrap();
        *multi_sampling_count_backend = count;
        ok
    }

    /// `InsertSignal`.
    pub fn insert_signal(&mut self, semaphore: Arc<Semaphore>) {
        self.add_cmd(Command::Signal(semaphore), None);
    }

    pub fn is_idle(&self) -> bool {
        self.backend.is_idle()
    }

    pub fn wait_for_idle(&mut self) {
        self.backend.wait_for_idle();
    }

    /// `AddWarning`.
    pub fn add_warning(&self, warning: Warning) {
        self.warnings.lock().unwrap().push(warning);
    }

    /// `CurrentWarning`: pops the oldest warning.
    pub fn current_warning(&self) -> Option<Warning> {
        let mut w = self.warnings.lock().unwrap();
        if w.is_empty() {
            None
        } else {
            Some(w.remove(0))
        }
    }

    /// `GetVideoModes`.
    pub fn video_modes(&mut self, max_modes: usize, screen: i32) -> Vec<VideoMode> {
        if self.config.gfx_display_all_video_modes != 0 {
            let count = self.fake_modes.len().min(max_modes);
            return self.fake_modes[..count].to_vec();
        }
        self.backend.video_modes(
            max_modes,
            self.screen_hidpi_scale,
            self.desktop_size.0,
            self.desktop_size.1,
            screen,
        )
    }

    /// `GetCurrentVideoMode`.
    pub fn current_video_mode(&mut self, screen: i32) -> VideoMode {
        self.backend.current_video_mode(
            self.screen_hidpi_scale,
            self.desktop_size.0,
            self.desktop_size.1,
            screen,
        )
    }
}

/// The sprite's rectangle in pixels of `from` (`ImageGridX * m_X`, ...).
fn sprite_rect(from: &ImageInfo, sprite: &DataSprite) -> (i32, i32, i32, i32) {
    let grid_x = (from.width / sprite.set.gridx as usize) as i32;
    let grid_y = (from.height / sprite.set.gridy as usize) as i32;
    (
        sprite.x * grid_x,
        sprite.y * grid_y,
        sprite.w * grid_x,
        sprite.h * grid_y,
    )
}

/// Center of a container quad as the buffered draws compute it.
fn quad_center(quad: &Quad) -> Vec2 {
    Vec2::new(
        quad[0].pos.x + (quad[1].pos.x - quad[0].pos.x) / 2.0,
        quad[0].pos.y + (quad[2].pos.y - quad[0].pos.y) / 2.0,
    )
}

fn color8_to_f(c: Color8) -> ColorF {
    ColorF {
        r: c.r as f32 / 255.0,
        g: c.g as f32 / 255.0,
        b: c.b as f32 / 255.0,
        a: c.a as f32 / 255.0,
    }
}

/// The check of `CheckImageDivisibility` without a frontend, for loader
/// threads: the validity and the warning the frontend would add.
pub fn check_image_divisibility(
    context_name: &str,
    image: &mut ImageInfo,
    div_x: i32,
    div_y: i32,
    allow_resize: bool,
) -> (bool, Option<Warning>) {
    assert!(
        div_x != 0 && div_y != 0,
        "Passing 0 to this function is not allowed."
    );
    let mut warning = None;
    let mut image_is_valid = true;
    let width_broken = image.width == 0 || image.width % div_x as usize != 0;
    let height_broken = image.height == 0 || image.height % div_y as usize != 0;
    if width_broken || height_broken {
        let quoted = c_truncate(format!("\"{context_name}\""), 128);
        warning = Some(Warning::new(format!(
            "The width of texture {quoted} is not divisible by {div_x}, or the height is not divisible by {div_y}, which might cause visual bugs."
        )));
        image_is_valid = false;
    }

    if allow_resize && !image_is_valid && image.width > 0 && image.height > 0 {
        let (new_width, new_height);
        if width_broken {
            new_width = (highest_bit(image.width as i32 as u32) as i32).max(div_x);
            new_height = (new_width / div_x) * div_y;
        } else {
            new_height = (highest_bit(image.height as i32 as u32) as i32).max(div_y);
            new_width = (new_height / div_y) * div_x;
        }
        resize_image(image, new_width as usize, new_height as usize);
        image_is_valid = true;
    }
    (image_is_valid, warning)
}

/// The check of `IsImageFormatRgba` without a frontend.
pub fn is_image_format_rgba(context_name: &str, image: &ImageInfo) -> (bool, Option<Warning>) {
    if image.format != ImageFormat::Rgba {
        let quoted = c_truncate(format!("\"{context_name}\""), 128);
        return (
            false,
            Some(Warning::new(format!(
                "The format of texture {quoted} is not RGBA which will cause visual bugs."
            ))),
        );
    }
    (true, None)
}
