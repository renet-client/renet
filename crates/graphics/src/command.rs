//! The command stream between the graphics frontend and a backend:
//! `CCommandBuffer` and its `SCommand_*` structs from
//! `engine/client/graphics_threaded.h`, plus the vertex types of
//! `engine/graphics.h`.
//!
//! Pointers into the C++ command data buffer become owned vectors; pointers
//! that were really byte offsets into GPU buffers (`m_pOffset`,
//! `m_pIndicesOffsets`) become `usize`. The byte budget of the original
//! buffers (and therefore the points where the frontend flushes a full
//! buffer to the backend) is kept exactly, see [`CommandBuffer`].

use std::sync::{Arc, Condvar, Mutex};

use renet_image::{ColorRgba, ImageInfo};

use crate::math::{IVec2, Vec2};

/// `CMD_BUFFER_DATA_BUFFER_SIZE`.
pub const CMD_BUFFER_DATA_BUFFER_SIZE: usize = 1024 * 1024 * 2;
/// `CMD_BUFFER_CMD_BUFFER_SIZE`.
pub const CMD_BUFFER_CMD_BUFFER_SIZE: usize = 1024 * 256;
/// `CCommandBuffer::MAX_TEXTURES`.
pub const MAX_TEXTURES: usize = 1024 * 8;
/// `CCommandBuffer::MAX_VERTICES`.
pub const MAX_VERTICES: usize = 32 * 1024;
/// `GRAPHICS_MAX_QUADS_RENDER_COUNT`.
pub const GRAPHICS_MAX_QUADS_RENDER_COUNT: usize = 256;
/// `GRAPHICS_MAX_PARTICLES_RENDER_COUNT`.
pub const GRAPHICS_MAX_PARTICLES_RENDER_COUNT: usize = 512;

/// `TextureFlag::*` of a texture create command.
pub mod texture_flag {
    pub const NO_MIPMAPS: i32 = 1 << 0;
    pub const TO_3D_TEXTURE: i32 = 1 << 1;
    pub const TO_2D_ARRAY_TEXTURE: i32 = 1 << 2;
    pub const NO_2D_TEXTURE: i32 = 1 << 3;
}

/// `GRAPHICS_TYPE_*` (the GL enum values of attribute data types).
pub mod graphics_type {
    pub const UNSIGNED_BYTE: u32 = 0x1401;
    pub const UNSIGNED_SHORT: u32 = 0x1403;
    pub const INT: u32 = 0x1404;
    pub const UNSIGNED_INT: u32 = 0x1405;
    pub const FLOAT: u32 = 0x1406;
}

/// `IGraphics::BUFFER_OBJECT_CREATE_FLAGS_ONE_TIME_USE_BIT`.
pub const BUFFER_OBJECT_CREATE_FLAGS_ONE_TIME_USE_BIT: i32 = 1 << 0;

/// `GL_SColor`: an 8-bit RGBA vertex color.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Color8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color8 {
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Color8 { r, g, b, a }
    }
}

/// `GL_SColorf` laid out for the GPU (`ColorRGBA`).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ColorF {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl From<ColorRgba> for ColorF {
    fn from(c: ColorRgba) -> Self {
        ColorF {
            r: c.r,
            g: c.g,
            b: c.b,
            a: c.a,
        }
    }
}

impl From<ColorF> for ColorRgba {
    fn from(c: ColorF) -> Self {
        ColorRgba::new(c.r, c.g, c.b, c.a)
    }
}

/// `GL_STexCoord3D`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct TexCoord3 {
    pub u: f32,
    pub v: f32,
    pub w: f32,
}

/// `GL_SVertex` (20 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: Vec2,
    pub tex: Vec2,
    pub color: Color8,
}

/// `GL_SVertexTex3D` (36 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct VertexTex3D {
    pub pos: Vec2,
    pub color: ColorF,
    pub tex: TexCoord3,
}

/// `GL_SVertexTex3DStream` (24 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct VertexTex3DStream {
    pub pos: Vec2,
    pub color: Color8,
    pub tex: TexCoord3,
}

/// Vertices that carry a position and a 2D texture coordinate pair; lets the
/// quad emitters fill both vertex kinds (`QuadsDrawTLImpl<TName>`).
pub(crate) trait QuadVertex: Copy {
    fn set(&mut self, pos: Vec2, tex: Vec2, color: Color8);
    fn pos_mut(&mut self) -> &mut Vec2;
}

impl QuadVertex for Vertex {
    fn set(&mut self, pos: Vec2, tex: Vec2, color: Color8) {
        self.pos = pos;
        self.tex = tex;
        self.color = color;
    }
    fn pos_mut(&mut self) -> &mut Vec2 {
        &mut self.pos
    }
}

impl QuadVertex for VertexTex3DStream {
    fn set(&mut self, pos: Vec2, tex: Vec2, color: Color8) {
        self.pos = pos;
        // `GL_STexCoord3D::operator=(GL_STexCoord)` keeps `w`.
        self.tex.u = tex.x;
        self.tex.v = tex.y;
        self.color = color;
    }
    fn pos_mut(&mut self) -> &mut Vec2 {
        &mut self.pos
    }
}

/// `SQuadRenderInfo` (32 bytes, uploaded as shader uniforms).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct QuadRenderInfo {
    pub color: ColorF,
    pub offsets: Vec2,
    pub rotation: f32,
    pub padding: f32,
}

/// `IGraphics::SRenderSpriteInfo` (16 bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct RenderSpriteInfo {
    pub pos: Vec2,
    pub scale: f32,
    pub rotation: f32,
}

/// `SBufferContainerInfo::SAttribute`. `offset` is the byte offset into the
/// vertex (the C++ `void *m_pOffset`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BufferAttribute {
    pub data_type_count: i32,
    pub ty: u32,
    pub normalized: bool,
    pub offset: usize,
    pub func_type: u32,
}

/// `EPrimitiveType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrimitiveType {
    Lines,
    Quads,
    Triangles,
}

/// `EBlendMode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlendMode {
    None,
    Alpha,
    Additive,
}

/// `EWrapMode`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WrapMode {
    Repeat,
    Clamp,
}

/// `CCommandBuffer::SState`: render state copied into every draw command.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct State {
    pub blend_mode: BlendMode,
    pub wrap_mode: WrapMode,
    /// Texture slot, `-1` for none.
    pub texture: i32,
    pub screen_tl: Vec2,
    pub screen_br: Vec2,
    pub clip_enable: bool,
    pub clip_x: i32,
    pub clip_y: i32,
    pub clip_w: i32,
    pub clip_h: i32,
}

/// `CSemaphore` as used by `InsertSignal`: the backend signals it once the
/// commands before it have been processed.
#[derive(Debug, Default)]
pub struct Semaphore {
    count: Mutex<u32>,
    cond: Condvar,
}

impl Semaphore {
    pub fn signal(&self) {
        *self.count.lock().unwrap() += 1;
        self.cond.notify_one();
    }

    pub fn wait(&self) {
        let mut c = self.count.lock().unwrap();
        while *c == 0 {
            c = self.cond.wait(c).unwrap();
        }
        *c -= 1;
    }
}

/// An out-parameter a backend fills in while processing a command (the C++
/// commands carry raw pointers to the caller's stack for these).
pub type Reply<T> = Arc<Mutex<T>>;

/// One backend command (`CCommandBuffer::SCommand_*`).
#[derive(Debug)]
pub enum Command {
    Signal(Arc<Semaphore>),
    TextureCreate {
        slot: i32,
        width: usize,
        height: usize,
        flags: i32,
        /// RGBA8 pixels.
        data: Vec<u8>,
    },
    TextureDestroy {
        slot: i32,
    },
    TextTexturesCreate {
        slot: i32,
        slot_outline: i32,
        width: usize,
        height: usize,
        text_data: Vec<u8>,
        text_outline_data: Vec<u8>,
    },
    TextTexturesDestroy {
        slot: i32,
        slot_outline: i32,
    },
    TextTextureUpdate {
        slot: i32,
        x: i32,
        y: i32,
        width: usize,
        height: usize,
        data: Vec<u8>,
    },
    Clear {
        color: ColorF,
        force_clear: bool,
    },
    Render {
        state: State,
        prim_type: PrimitiveType,
        prim_count: usize,
        vertices: Vec<Vertex>,
    },
    RenderTex3D {
        state: State,
        prim_type: PrimitiveType,
        prim_count: usize,
        vertices: Vec<VertexTex3DStream>,
    },
    CreateBufferObject {
        buffer_index: i32,
        /// `None` when the data follows in [`Command::UpdateBufferObject`]s
        /// because it is larger than the data buffer.
        upload_data: Option<Vec<u8>>,
        data_size: usize,
        flags: i32,
    },
    RecreateBufferObject {
        buffer_index: i32,
        upload_data: Option<Vec<u8>>,
        data_size: usize,
        flags: i32,
    },
    UpdateBufferObject {
        buffer_index: i32,
        offset: usize,
        upload_data: Vec<u8>,
    },
    CopyBufferObject {
        write_buffer_index: i32,
        read_buffer_index: i32,
        read_offset: usize,
        write_offset: usize,
        copy_size: usize,
    },
    DeleteBufferObject {
        buffer_index: i32,
    },
    CreateBufferContainer {
        buffer_container_index: i32,
        stride: i32,
        vert_buffer_binding_index: i32,
        attributes: Vec<BufferAttribute>,
    },
    UpdateBufferContainer {
        buffer_container_index: i32,
        stride: i32,
        vert_buffer_binding_index: i32,
        attributes: Vec<BufferAttribute>,
    },
    DeleteBufferContainer {
        buffer_container_index: i32,
        destroy_all_bo: bool,
    },
    IndicesRequiredNumNotify {
        required_indices_num: u32,
    },
    RenderTileLayer {
        state: State,
        color: ColorF,
        /// Byte offsets into the index buffer, one per draw.
        indices_offsets: Vec<usize>,
        draw_count: Vec<u32>,
        indices_draw_num: i32,
        buffer_container_index: i32,
    },
    RenderBorderTile {
        state: State,
        color: ColorF,
        indices_offset: usize,
        draw_num: u32,
        buffer_container_index: i32,
        offset: Vec2,
        scale: Vec2,
    },
    RenderQuadLayer {
        grouped: bool,
        state: State,
        buffer_container_index: i32,
        quad_info: Vec<QuadRenderInfo>,
        quad_num: usize,
        quad_offset: i32,
    },
    RenderText {
        state: State,
        buffer_container_index: i32,
        texture_size: i32,
        text_texture_index: i32,
        text_outline_texture_index: i32,
        draw_num: i32,
        text_color: ColorF,
        text_outline_color: ColorF,
    },
    RenderQuadContainer {
        state: State,
        buffer_container_index: i32,
        draw_num: u32,
        offset: usize,
    },
    RenderQuadContainerEx {
        state: State,
        buffer_container_index: i32,
        rotation: f32,
        center: Vec2,
        vertex_color: ColorF,
        draw_num: u32,
        offset: usize,
    },
    RenderQuadContainerAsSpriteMultiple {
        state: State,
        buffer_container_index: i32,
        render_info: Vec<RenderSpriteInfo>,
        center: Vec2,
        vertex_color: ColorF,
        draw_num: u32,
        draw_count: u32,
        offset: usize,
    },
    Swap,
    MultiSampling {
        requested_multi_sampling_count: u32,
        /// (multi sampling count chosen by the backend, success).
        reply: Reply<(u32, bool)>,
    },
    VSync {
        vsync: i32,
        ret_ok: Reply<bool>,
    },
    TrySwapAndReadPixel {
        position: IVec2,
        color: Reply<ColorRgba>,
        swapped: Reply<bool>,
    },
    TrySwapAndScreenshot {
        image: Reply<Option<ImageInfo>>,
        swapped: Reply<bool>,
    },
    UpdateViewport {
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        drawable_width: i32,
        drawable_height: i32,
        by_resize: bool,
    },
    WindowCreateNtf {
        window_id: u32,
    },
    WindowDestroyNtf {
        window_id: u32,
    },
}

impl Command {
    /// `sizeof` of the C++ command struct on 64-bit targets: what the command
    /// costs in the command buffer (every struct has alignment 8 and a size
    /// that is a multiple of 8).
    pub fn cpp_size(&self) -> usize {
        match self {
            Command::Signal(_) => 24,
            Command::TextureCreate { .. } => 56,
            Command::TextureDestroy { .. } => 24,
            Command::TextTexturesCreate { .. } => 56,
            Command::TextTexturesDestroy { .. } => 24,
            Command::TextTextureUpdate { .. } => 56,
            Command::Clear { .. } => 40,
            Command::Render { .. } => 80,
            Command::RenderTex3D { .. } => 80,
            Command::CreateBufferObject { .. } => 48,
            Command::RecreateBufferObject { .. } => 48,
            Command::UpdateBufferObject { .. } => 48,
            Command::CopyBufferObject { .. } => 48,
            Command::DeleteBufferObject { .. } => 24,
            Command::CreateBufferContainer { .. } => 48,
            Command::UpdateBufferContainer { .. } => 48,
            Command::DeleteBufferContainer { .. } => 24,
            Command::IndicesRequiredNumNotify { .. } => 24,
            Command::RenderTileLayer { .. } => 104,
            Command::RenderBorderTile { .. } => 112,
            Command::RenderQuadLayer { .. } => 96,
            Command::RenderText { .. } => 120,
            Command::RenderQuadContainer { .. } => 80,
            Command::RenderQuadContainerEx { .. } => 112,
            Command::RenderQuadContainerAsSpriteMultiple { .. } => 120,
            Command::Swap => 16,
            Command::MultiSampling { .. } => 40,
            Command::VSync { .. } => 32,
            Command::TrySwapAndReadPixel { .. } => 40,
            Command::TrySwapAndScreenshot { .. } => 32,
            Command::UpdateViewport { .. } => 48,
            Command::WindowCreateNtf { .. } => 24,
            Command::WindowDestroyNtf { .. } => 24,
        }
    }
}

/// `sizeof(SBufferContainerInfo::SAttribute)` in C++.
pub(crate) const CPP_ATTRIBUTE_SIZE: usize = 32;
/// `sizeof(char *) + sizeof(unsigned int)` per tile layer draw.
pub(crate) const CPP_TILE_DRAW_SIZE: usize = 8 + 4;
/// `alignof(std::max_align_t)`: the default alignment of data allocations.
const DATA_ALIGNMENT: usize = 16;

/// `CCommandBuffer`: the commands of one frame (or of the part of a frame
/// before the buffer filled up), with the byte accounting of the original
/// fixed-size command and data buffers.
#[derive(Debug)]
pub struct CommandBuffer {
    pub commands: Vec<Command>,
    /// `m_RenderCallCount`: draw calls the commands will issue.
    pub render_call_count: usize,
    cmd_size: usize,
    cmd_used: usize,
    data_size: usize,
    data_used: usize,
}

impl CommandBuffer {
    /// `CCommandBuffer(CmdBufferSize, DataBufferSize)`.
    pub fn new(cmd_buffer_size: usize, data_buffer_size: usize) -> Self {
        CommandBuffer {
            commands: Vec::new(),
            render_call_count: 0,
            cmd_size: cmd_buffer_size,
            cmd_used: 0,
            data_size: data_buffer_size,
            data_used: 0,
        }
    }

    /// `CBuffer::Alloc`: reserves `requested` bytes (truncated to 32 bits as
    /// in C++) at `alignment`; `false` if they do not fit.
    fn alloc(used: &mut usize, size: usize, requested: usize, alignment: usize) -> bool {
        let requested = requested as u32 as usize;
        let mut offset = *used % alignment;
        if offset != 0 {
            offset = alignment - offset;
        }
        if requested + offset + *used > size {
            return false;
        }
        *used += requested + offset;
        true
    }

    /// `AllocData`: reserves room for command payload.
    pub fn alloc_data(&mut self, size: usize) -> bool {
        Self::alloc(&mut self.data_used, self.data_size, size, DATA_ALIGNMENT)
    }

    /// `AddCommandUnsafe`: appends the command if it fits, otherwise hands it
    /// back.
    pub fn add_command(&mut self, cmd: Command) -> Result<(), Command> {
        if !Self::alloc(&mut self.cmd_used, self.cmd_size, cmd.cpp_size(), 8) {
            return Err(cmd);
        }
        self.commands.push(cmd);
        Ok(())
    }

    /// `m_CommandCount`.
    pub fn command_count(&self) -> usize {
        self.commands.len()
    }

    /// `AddRenderCalls`.
    pub fn add_render_calls(&mut self, count: usize) {
        self.render_call_count += count;
    }

    /// `Reset`.
    pub fn reset(&mut self) {
        self.commands.clear();
        self.cmd_used = 0;
        self.data_used = 0;
        self.render_call_count = 0;
    }

    /// Bytes used in the command and data buffers.
    pub fn used(&self) -> (usize, usize) {
        (self.cmd_used, self.data_used)
    }
}
