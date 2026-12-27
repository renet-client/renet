//! `CCommandProcessorFragment_OpenGL3_3` (`opengl/backend_opengl3.{h,cpp}`)
//! with what it uses of its bases `CCommandProcessorFragment_OpenGL`
//! (`InitOpenGL`, viewport, texture destruction, read pixel, screenshot,
//! presented image) and `CCommandProcessorFragment_OpenGL2` (`SetState`),
//! and `Texture2DTo3D` (`backend/backend_base.cpp`).

use std::borrow::Cow;
use std::time::Instant;

use glow::{HasContext, PixelPackData, PixelUnpackData};
use renet_graphics::command::{
    BlendMode, BufferAttribute, Color8, ColorF, Command, MAX_TEXTURES, MAX_VERTICES, PrimitiveType,
    State as CmdState, WrapMode, texture_flag,
};
use renet_graphics::{Storage, Vec2, Vertex, VertexTex3DStream};
use renet_image::manipulation::{highest_bit, resize_image_data};
use renet_image::{ColorRgba, ImageFormat, ImageInfo};

use crate::glsl::GlslCompiler;
use crate::program::{
    GlslProgram, PrimExProgram, Programs, QuadProgram, Shader, TwProgram, color_floats,
    set_uniform_f32, set_uniform_floats, set_uniform_i32, set_uniform_vec2, set_uniform_vec4,
};
use crate::version::{BackendType, parse_blocklist_driver_versions, parse_version_string};

type Gl = glow::Context;

/// `MAX_STREAM_BUFFER_COUNT`.
const MAX_STREAM_BUFFER_COUNT: usize = 10;
/// `ms_MaxQuadsPossible`.
const MAX_QUADS_POSSIBLE: i32 = 256;
/// `GPU_INFO_STRING_SIZE`.
const GPU_INFO_STRING_SIZE: usize = 256;
/// Indices of the initial quad index buffer (`MAX_VERTICES / 4 * 6`).
const INITIAL_INDICES: usize = MAX_VERTICES / 4 * 6;
/// `BUFFER_INIT_INDEX_TARGET` / `BUFFER_INIT_VERTEX_TARGET` (not Emscripten).
const BUFFER_INIT_TARGET: u32 = glow::COPY_WRITE_BUFFER;

/// `SBackendCapabilities`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub tile_buffering: bool,
    pub quad_buffering: bool,
    pub text_buffering: bool,
    pub quad_container_buffering: bool,
    pub mip_mapping: bool,
    pub npot_textures: bool,
    pub textures_3d: bool,
    pub textures_2d_array: bool,
    pub textures_2d_array_as_extension: bool,
    pub shader_support: bool,
    /// Use quads as much as possible, even if the user config says otherwise.
    pub triangles_as_quads: bool,
    pub context_major: i32,
    pub context_minor: i32,
    pub context_patch: i32,
}

/// The inputs of `SCommand_Init` that the OpenGL fragment reads, plus the
/// `g_Config` values it reads during init.
pub struct InitParams<'a> {
    /// `m_pStorage`: where `shader/*.vert|frag` are read from.
    pub storage: &'a dyn Storage,
    pub requested_backend: BackendType,
    /// `m_RequestedMajor/Minor/Patch` (= `gfx_gl_major/minor/patch`, which
    /// is also the GLSL version the shaders are compiled for).
    pub requested_version: (i32, i32, i32),
    /// `m_GlewMajor/Minor/Patch`.
    pub glew_version: (i32, i32, i32),
    /// `gfx_gl_texture_lod_bias` (default -500).
    pub texture_lod_bias: i32,
    /// `dbg_gfx`.
    pub dbg_gfx: i32,
}

/// The outputs of `SCommand_Init` besides the capabilities.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InitOutcome {
    /// `*m_pInitError`: 0, or -2 when the context should be recreated with
    /// the version in the capabilities.
    pub init_error: i32,
    /// `*m_pErrStringPtr`: a driver warning to show.
    pub error_string: Option<&'static str>,
    /// `m_pVendorString`, `m_pVersionString`, `m_pRendererString` (at most
    /// 255 bytes each).
    pub vendor: String,
    pub version: String,
    pub renderer: String,
}

/// `ERunCommandReturnTypes` as the OpenGL fragments return it (they never
/// report warnings or errors).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunCommandResult {
    Handled,
    Unhandled,
}

/// What `GetPresentedImageData` returns: the RGBA canvas, top row first.
/// `data` holds one extra row at its end, used for flipping.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresentedImage {
    pub width: u32,
    pub height: u32,
    pub format: ImageFormat,
    pub data: Vec<u8>,
}

/// `CCommandProcessorFragment_OpenGL::CTexture` (the fields GL 3.3 uses).
#[derive(Clone, Debug)]
struct Texture {
    tex: Option<glow::NativeTexture>,
    tex_2d_array: Option<glow::NativeTexture>,
    sampler: Option<glow::NativeSampler>,
    sampler_2d_array: Option<glow::NativeSampler>,
    last_wrap_mode: WrapMode,
    mem_size: i32,
    width: i32,
    height: i32,
    rescale_count: i32,
}

impl Default for Texture {
    fn default() -> Self {
        Texture {
            tex: None,
            tex_2d_array: None,
            sampler: None,
            sampler_2d_array: None,
            last_wrap_mode: WrapMode::Repeat,
            mem_size: 0,
            width: 0,
            height: 0,
            rescale_count: 0,
        }
    }
}

/// `SBufferContainer` of the GL 3.3 fragment.
#[derive(Clone, Debug)]
struct BufferContainer {
    vert_array: Option<glow::NativeVertexArray>,
    last_index_buffer_bound: Option<glow::NativeBuffer>,
    stride: i32,
    vert_buffer_binding_index: i32,
    attributes: Vec<BufferAttribute>,
}

impl Default for BufferContainer {
    fn default() -> Self {
        BufferContainer {
            vert_array: None,
            last_index_buffer_bound: None,
            stride: 0,
            vert_buffer_binding_index: -1,
            attributes: Vec::new(),
        }
    }
}

/// Everything of the fragment but the GL context and the programs.
#[derive(Debug)]
struct FragmentState {
    textures: Vec<Texture>,
    texture_memory_usage: u64,

    // Position of the viewport within the drawable area, with GL's bottom
    // left origin.
    viewport_x: i32,
    viewport_y: i32,
    canvas_width: u32,
    canvas_height: u32,
    has_display_cutout: bool,

    max_tex_size: i32,
    last_blend_mode: BlendMode,
    last_clip_enable: bool,
    texture_lod_bias: i32,
    is_opengles: bool,

    max_quads_at_once: i32,
    last_program_id: u32,
    primitive_draw_vertex: [Option<glow::NativeVertexArray>; MAX_STREAM_BUFFER_COUNT],
    primitive_draw_vertex_tex3d: Option<glow::NativeVertexArray>,
    primitive_draw_buffer: [Option<glow::NativeBuffer>; MAX_STREAM_BUFFER_COUNT],
    primitive_draw_buffer_tex3d: Option<glow::NativeBuffer>,
    last_index_buffer_bound: [Option<glow::NativeBuffer>; MAX_STREAM_BUFFER_COUNT],
    last_stream_buffer: usize,
    quad_draw_index_buffer: Option<glow::NativeBuffer>,
    current_indices_in_buffer: u32,
    buffer_containers: Vec<BufferContainer>,
    buffer_objects: Vec<Option<glow::NativeBuffer>>,
    clear_color: ColorF,
    motion_blur: MotionBlurState,
    color_lut: ColorLutState,
}

#[derive(Debug, Default)]
struct MotionBlurState {
    enabled: bool,
    strength: i32,
    textures: [Option<glow::NativeTexture>; 2],
    tex_width: u32,
    tex_height: u32,
    read_index: usize,
    history_valid: bool,
    enabled_last_frame: bool,
    last_time: Option<Instant>,
}

const COLOR_LUT_TEX_WIDTH: i32 = 1024;
const COLOR_LUT_TEX_HEIGHT: i32 = 32;
const COLOR_LUT_BYTE_LEN: usize = (COLOR_LUT_TEX_WIDTH as usize) * (COLOR_LUT_TEX_HEIGHT as usize) * 4;

#[derive(Debug, Default)]
struct ColorLutState {
    enabled: bool,
    version: u64,
    uploaded_version: u64,
    lut_tex: Option<glow::NativeTexture>,
    screen_tex: Option<glow::NativeTexture>,
    screen_w: u32,
    screen_h: u32,
    pending_lut: Vec<u8>,
    wave_count: usize,
    wave_aspect: f32,
    waves: [[f32; 4]; 4],
}

impl FragmentState {
    /// The constructors (`m_vTextures.resize(MAX_TEXTURES)`).
    fn new() -> Self {
        FragmentState {
            textures: vec![Texture::default(); MAX_TEXTURES],
            texture_memory_usage: 0,
            viewport_x: 0,
            viewport_y: 0,
            canvas_width: 0,
            canvas_height: 0,
            has_display_cutout: false,
            max_tex_size: -1,
            last_blend_mode: BlendMode::Alpha,
            last_clip_enable: false,
            texture_lod_bias: 0,
            is_opengles: false,
            max_quads_at_once: 0,
            last_program_id: 0,
            primitive_draw_vertex: [None; MAX_STREAM_BUFFER_COUNT],
            primitive_draw_vertex_tex3d: None,
            primitive_draw_buffer: [None; MAX_STREAM_BUFFER_COUNT],
            primitive_draw_buffer_tex3d: None,
            last_index_buffer_bound: [None; MAX_STREAM_BUFFER_COUNT],
            last_stream_buffer: 0,
            quad_draw_index_buffer: None,
            current_indices_in_buffer: 0,
            buffer_containers: Vec::new(),
            buffer_objects: Vec::new(),
            clear_color: ColorF {
                r: -1.0,
                g: -1.0,
                b: -1.0,
                a: 0.0,
            },
            motion_blur: MotionBlurState::default(),
            color_lut: ColorLutState::default(),
        }
    }

    /// `IsTexturedState`.
    fn is_textured(&self, state: &CmdState) -> bool {
        state.texture >= 0 && (state.texture as usize) < self.textures.len()
    }

    /// `CCommandProcessorFragment_OpenGL3_3::UseProgram`.
    fn use_program(&mut self, gl: &Gl, program: &GlslProgram) {
        if self.last_program_id != program.program_id() {
            program.use_program(gl);
            self.last_program_id = program.program_id();
        }
    }

    /// `CCommandProcessorFragment_OpenGL2::SetState` with the new API and
    /// shaders: blending (never disabled), clipping, the texture with its
    /// sampler and wrap mode, and the projection uniform.
    fn set_state(
        &mut self,
        gl: &Gl,
        state: &CmdState,
        program: &mut TwProgram,
        use_2d_array: bool,
    ) {
        // SAFETY: the context is current (invariant of `Gl3Processor`).
        unsafe {
            if self.last_blend_mode == BlendMode::None {
                self.last_blend_mode = BlendMode::Alpha;
                gl.enable(glow::BLEND);
                gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            }
            if state.blend_mode != self.last_blend_mode && state.blend_mode != BlendMode::None {
                match state.blend_mode {
                    BlendMode::None => {}
                    BlendMode::Alpha => gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA),
                    BlendMode::Additive => gl.blend_func(glow::SRC_ALPHA, glow::ONE),
                }
                self.last_blend_mode = state.blend_mode;
            }

            // The clip rectangle is relative to the viewport, glScissor to
            // the drawable area.
            if state.clip_enable {
                gl.scissor(
                    self.viewport_x.wrapping_add(state.clip_x),
                    self.viewport_y.wrapping_add(state.clip_y),
                    state.clip_w,
                    state.clip_h,
                );
                gl.enable(glow::SCISSOR_TEST);
                self.last_clip_enable = true;
            } else if self.last_clip_enable {
                gl.disable(glow::SCISSOR_TEST);
                self.last_clip_enable = false;
            }

            if self.is_textured(state) {
                let slot = 0;
                let tex = &mut self.textures[state.texture as usize];
                if !use_2d_array {
                    gl.bind_texture(glow::TEXTURE_2D, tex.tex);
                    gl.bind_sampler(slot, tex.sampler);
                } else {
                    gl.bind_texture(glow::TEXTURE_2D_ARRAY, tex.tex_2d_array);
                    gl.bind_sampler(slot, tex.sampler_2d_array);
                }

                if program.last_texture_sampler != slot as i32 {
                    set_uniform_i32(gl, &program.loc_texture_sampler, slot as i32);
                    program.last_texture_sampler = slot as i32;
                }

                if tex.last_wrap_mode != state.wrap_mode && !use_2d_array {
                    let mode = match state.wrap_mode {
                        WrapMode::Repeat => glow::REPEAT,
                        WrapMode::Clamp => glow::CLAMP_TO_EDGE,
                    };
                    if let Some(sampler) = tex.sampler {
                        gl.sampler_parameter_i32(sampler, glow::TEXTURE_WRAP_S, mode as i32);
                        gl.sampler_parameter_i32(sampler, glow::TEXTURE_WRAP_T, mode as i32);
                    }
                    tex.last_wrap_mode = state.wrap_mode;
                }
            }

            if program.last_screen_tl != state.screen_tl
                || program.last_screen_br != state.screen_br
            {
                program.last_screen_tl = state.screen_tl;
                program.last_screen_br = state.screen_br;
                let (tl, br) = (state.screen_tl, state.screen_br);
                // orthographic projection; z is set in the shaders
                let m: [f32; 8] = [
                    2.0 / (br.x - tl.x),
                    0.0,
                    0.0,
                    -((br.x + tl.x) / (br.x - tl.x)),
                    0.0,
                    2.0 / (tl.y - br.y),
                    0.0,
                    -((tl.y + br.y) / (tl.y - br.y)),
                ];
                // transposed: GL is column-major
                gl.uniform_matrix_4x2_f32_slice(program.loc_pos.as_ref(), true, &m);
            }
        }
    }

    /// `DestroyTexture`. The memory size is not reset, so destroying a slot
    /// twice subtracts it twice.
    fn destroy_texture(&mut self, gl: &Gl, slot: usize) {
        let tex = &mut self.textures[slot];
        self.texture_memory_usage = self
            .texture_memory_usage
            .wrapping_sub(tex.mem_size as i64 as u64);
        // SAFETY: the context is current.
        unsafe {
            if let Some(t) = tex.tex {
                gl.delete_texture(t);
            }
            if let Some(t) = tex.tex_2d_array {
                gl.delete_texture(t);
            }
            if let Some(s) = tex.sampler {
                gl.delete_sampler(s);
            }
            if let Some(s) = tex.sampler_2d_array {
                gl.delete_sampler(s);
            }
        }
        tex.tex = None;
        tex.sampler = None;
        tex.tex_2d_array = None;
        tex.sampler_2d_array = None;
        tex.last_wrap_mode = WrapMode::Repeat;
    }

    /// `DestroyBufferContainer`. The vertex array name is kept, and the
    /// buffer object name too (deleting it again later is harmless unless
    /// GL handed the name out anew).
    fn destroy_buffer_container(&mut self, gl: &Gl, index: usize, delete_bos: bool) {
        let container = &mut self.buffer_containers[index];
        // SAFETY: the context is current.
        unsafe {
            if let Some(vao) = container.vert_array {
                gl.delete_vertex_array(vao);
            }
            if delete_bos
                && container.vert_buffer_binding_index != -1
                && let Some(buffer) =
                    self.buffer_objects[container.vert_buffer_binding_index as usize]
            {
                gl.delete_buffer(buffer);
            }
        }
        container.last_index_buffer_bound = None;
        container.attributes.clear();
    }

    /// Binds a container's vertex array and the quad index buffer: the part
    /// every buffered render command shares. `None` if the container does
    /// not exist.
    fn bind_container(&mut self, gl: &Gl, index: i32) -> Option<()> {
        let container = self.buffer_containers.get_mut(index as usize)?;
        container.vert_array?;
        // SAFETY: the context is current.
        unsafe {
            gl.bind_vertex_array(container.vert_array);
            if container.last_index_buffer_bound != self.quad_draw_index_buffer {
                gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, self.quad_draw_index_buffer);
                container.last_index_buffer_bound = self.quad_draw_index_buffer;
            }
        }
        Some(())
    }

    /// Whether `index` names a container with a vertex array.
    fn has_container(&self, index: i32) -> bool {
        self.buffer_containers
            .get(index as usize)
            .is_some_and(|c| c.vert_array.is_some())
    }
}

/// `GLFormatToPixelSize`.
fn gl_format_to_pixel_size(format: u32) -> usize {
    match format {
        glow::RGBA => 4,
        glow::RGB => 3,
        glow::RED | glow::ALPHA => 1,
        _ => 4,
    }
}

/// `Texture2DTo3D`: splits an image into `split_w * split_h` tiles stacked as
/// layers. Returns the layer width and height.
pub fn texture_2d_to_3d(
    image: &[u8],
    width: i32,
    height: i32,
    pixel_size: usize,
    split_w: i32,
    split_h: i32,
    target: &mut [u8],
) -> (i32, i32) {
    let target_w = width / split_w;
    let target_h = height / split_h;
    let full_width = width as usize * pixel_size;
    let row = target_w as usize * pixel_size;
    let layer = row * target_h as usize;
    for y in 0..split_h as usize {
        for x in 0..split_w as usize {
            for y3d in 0..target_h as usize {
                let depth = x + y * split_w as usize;
                let src = y * full_width * target_h as usize + y3d * full_width + x * row;
                let dst = layer * depth + y3d * row;
                target[dst..dst + row].copy_from_slice(&image[src..src + row]);
            }
        }
    }
    (target_w, target_h)
}

fn create_linear_clamp_tex(
    gl: &Gl,
    internal_format: i32,
    format: u32,
    width: i32,
    height: i32,
    pixels: Option<&[u8]>,
) -> Option<glow::NativeTexture> {
    // SAFETY: the context is current and `pixels` (when `Some`) matches `width * height * bpp`.
    unsafe {
        let Ok(tex) = gl.create_texture() else {
            return None;
        };
        gl.bind_texture(glow::TEXTURE_2D, Some(tex));
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            internal_format,
            width,
            height,
            0,
            format,
            glow::UNSIGNED_BYTE,
            PixelUnpackData::Slice(pixels),
        );
        gl.bind_texture(glow::TEXTURE_2D, None);
        Some(tex)
    }
}

/// `str_copy(dst, src, GPU_INFO_STRING_SIZE)`: at most 255 bytes, cut at a
/// character boundary.
fn gpu_info_string(s: String) -> String {
    let mut s = s;
    if s.len() > GPU_INFO_STRING_SIZE - 1 {
        let mut end = GPU_INFO_STRING_SIZE - 1;
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
    }
    s
}

/// The OpenGL 3.3 command processor (`CCommandProcessorFragment_OpenGL3_3`).
///
/// It owns the [`glow::Context`] and issues GL calls for the commands it is
/// given; the window system part (swapping, swap interval, making the
/// context current) is the caller's, see [`crate::GlBackend`].
pub struct Gl3Processor {
    gl: Gl,
    debug_output_set: bool,
    st: FragmentState,
    programs: Programs,
}

impl Gl3Processor {
    /// A processor in the state of a freshly constructed fragment.
    ///
    /// # Safety
    /// The GL context `gl` was loaded for must be current on the calling
    /// thread whenever a method of the processor is called, for as long as
    /// the processor lives.
    pub unsafe fn new(gl: Gl) -> Self {
        Gl3Processor {
            gl,
            debug_output_set: false,
            st: FragmentState::new(),
            programs: Programs::default(),
        }
    }

    /// Back to the state of a freshly constructed fragment (the backend
    /// creates a new fragment for every init). GL objects are not deleted.
    pub fn reset(&mut self) {
        self.st = FragmentState::new();
        self.programs = Programs::default();
    }

    /// The GL context.
    pub fn gl(&self) -> &Gl {
        &self.gl
    }

    /// `m_pTextureMemoryUsage`.
    pub fn texture_memory_usage(&self) -> u64 {
        self.st.texture_memory_usage
    }

    /// `InitOpenGL`: reads the driver strings and version, applies the
    /// driver block list, fills in the capabilities for the requested
    /// version and sets the default GL state. `false` (with `init_error`
    /// -2) when the context has to be recreated.
    fn init_opengl(
        &mut self,
        params: &InitParams<'_>,
        caps: &mut Capabilities,
        driver_is_blocked: &mut i32,
        outcome: &mut InitOutcome,
    ) -> bool {
        let gl = &self.gl;
        self.st.is_opengles = params.requested_backend == BackendType::OpenGlEs;

        // SAFETY: the context is current.
        let (vendor, version, renderer) = unsafe {
            (
                gl.get_parameter_string(glow::VENDOR),
                gl.get_parameter_string(glow::VERSION),
                gl.get_parameter_string(glow::RENDERER),
            )
        };
        log::info!(target: "gfx/opengl", "Vendor string: {vendor}");
        log::info!(target: "gfx/opengl", "Version string: {version}");

        (caps.context_major, caps.context_minor, caps.context_patch) =
            parse_version_string(params.requested_backend, &version);
        outcome.init_error = 0;

        let blocked = parse_blocklist_driver_versions(&vendor, &version);
        outcome.vendor = gpu_info_string(vendor);
        outcome.version = gpu_info_string(version);
        outcome.renderer = gpu_info_string(renderer);

        match blocked {
            // a buggy driver with the default GL version: fall back
            Some(b) if params.requested_version == (3, 0, 0) => {
                if *driver_is_blocked == 0 {
                    (caps.context_major, caps.context_minor, caps.context_patch) =
                        b.allowed_version;
                    if b.requires_warning {
                        outcome.error_string = Some(b.reason);
                    }
                    outcome.init_error = -2;
                    *driver_is_blocked = 1;
                }
            }
            Some(_) => {}
            // no longer blocked: reset the GL version
            None if *driver_is_blocked == 1 => {
                (caps.context_major, caps.context_minor, caps.context_patch) = (3, 0, 0);
                outcome.init_error = -2;
                *driver_is_blocked = 0;
            }
            None => {}
        }

        let mut major = caps.context_major;
        let (req_major, req_minor, req_patch) = params.requested_version;
        if params.requested_backend == BackendType::OpenGl {
            let minor = caps.context_minor;
            if outcome.init_error == 0
                && (major < req_major
                    || major == req_major
                        && (minor < req_minor
                            || minor == req_minor && caps.context_patch < req_patch))
            {
                outcome.init_error = -2;
            }

            if outcome.init_error == 0 {
                major = req_major;
                let minor = req_minor;
                caps.textures_2d_array_as_extension = false;
                caps.npot_textures = true;
                caps.triangles_as_quads = false;

                if major >= 4 || (major == 3 && minor == 3) {
                    caps.tile_buffering = true;
                    caps.quad_buffering = true;
                    caps.text_buffering = true;
                    caps.quad_container_buffering = true;
                    caps.shader_support = true;
                    caps.mip_mapping = true;
                    caps.textures_3d = true;
                    caps.textures_2d_array = true;
                    caps.triangles_as_quads = true;
                } else if major == 3 {
                    caps.mip_mapping = true;
                    caps.textures_3d = false;
                    caps.textures_2d_array = false;
                    caps.shader_support = true;
                    // SAFETY: the context is current.
                    let (layers, size_3d) = unsafe {
                        (
                            gl.get_parameter_i32(glow::MAX_ARRAY_TEXTURE_LAYERS),
                            gl.get_parameter_i32(glow::MAX_3D_TEXTURE_SIZE),
                        )
                    };
                    if layers >= 256 {
                        caps.textures_2d_array = true;
                    }
                    if size_3d >= 256 {
                        caps.textures_3d = true;
                    }
                    if !caps.textures_3d && !caps.textures_2d_array {
                        outcome.init_error = -2;
                        (caps.context_major, caps.context_minor, caps.context_patch) = (1, 5, 0);
                    }
                    caps.tile_buffering = caps.textures_2d_array;
                    caps.quad_buffering = false;
                    caps.text_buffering = false;
                    caps.quad_container_buffering = false;
                } else if major == 2 {
                    caps.mip_mapping = true;
                    caps.textures_3d = false;
                    caps.textures_2d_array = false;
                    caps.shader_support = false;
                    // SAFETY: the context is current.
                    if unsafe { gl.get_parameter_i32(glow::MAX_3D_TEXTURE_SIZE) } >= 256 {
                        caps.textures_3d = true;
                    }
                    caps.tile_buffering = false;
                    caps.quad_buffering = false;
                    caps.text_buffering = false;
                    caps.quad_container_buffering = false;
                    caps.npot_textures = gl
                        .supported_extensions()
                        .contains("GL_ARB_texture_non_power_of_two")
                        || params.glew_version.0 > 2;
                    if !caps.npot_textures || (!caps.textures_3d && !caps.textures_2d_array) {
                        outcome.init_error = -2;
                        (caps.context_major, caps.context_minor, caps.context_patch) = (1, 5, 0);
                    }
                } else if major < 2 {
                    caps.tile_buffering = false;
                    caps.quad_buffering = false;
                    caps.text_buffering = false;
                    caps.quad_container_buffering = false;
                    caps.shader_support = false;
                    caps.mip_mapping = false;
                    caps.textures_3d = false;
                    caps.textures_2d_array = false;
                    caps.npot_textures = false;
                }
            }
        } else if major < 3 {
            caps.tile_buffering = false;
            caps.quad_buffering = false;
            caps.text_buffering = false;
            caps.quad_container_buffering = false;
            caps.shader_support = false;
            caps.mip_mapping = false;
            caps.textures_3d = false;
            caps.textures_2d_array = false;
            caps.npot_textures = false;
            caps.triangles_as_quads = false;
        } else {
            caps.tile_buffering = true;
            caps.quad_buffering = true;
            caps.text_buffering = true;
            caps.quad_container_buffering = true;
            caps.shader_support = true;
            caps.mip_mapping = true;
            caps.textures_3d = true;
            caps.textures_2d_array = true;
            caps.npot_textures = true;
            caps.triangles_as_quads = true;
        }

        if outcome.init_error == -2 {
            return false;
        }

        // SAFETY: the context is current.
        unsafe {
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            gl.disable(glow::CULL_FACE);
            gl.disable(glow::DEPTH_TEST);
            gl.depth_mask(false);
        }

        if params.dbg_gfx != 0 {
            let khr = gl.supported_extensions().contains("GL_KHR_debug");
            let arb = gl.supported_extensions().contains("GL_ARB_debug_output");
            if khr || arb {
                // SAFETY: the context is current; the callback only logs.
                unsafe {
                    self.gl.enable(if khr {
                        glow::DEBUG_OUTPUT
                    } else {
                        glow::DEBUG_OUTPUT_SYNCHRONOUS
                    });
                    if !self.debug_output_set {
                        self.gl.debug_message_callback(debug_message);
                        self.debug_output_set = true;
                    }
                }
                log::info!(target: "gfx/opengl", "Enabled OpenGL debug mode");
            } else {
                log::warn!(target: "gfx/opengl", "Requested OpenGL debug mode, but the driver does not support the required extension");
            }
        }
        true
    }

    /// `Cmd_Init` (`SCommand_Init`): `InitOpenGL`, then the programs, the
    /// stream buffers and the quad index buffer. `caps` and
    /// `driver_is_blocked` (`gfx_driver_is_blocked`) are read and updated.
    pub fn init(
        &mut self,
        params: &InitParams<'_>,
        caps: &mut Capabilities,
        driver_is_blocked: &mut i32,
    ) -> InitOutcome {
        let mut outcome = InitOutcome::default();
        if !self.init_opengl(params, caps, driver_is_blocked, &mut outcome) {
            return outcome;
        }
        let gl = &self.gl;
        let st = &mut self.st;

        st.texture_lod_bias = params.texture_lod_bias;
        // SAFETY: the context is current.
        unsafe { gl.active_texture(glow::TEXTURE0) };

        st.texture_memory_usage = 0;
        st.last_blend_mode = BlendMode::Alpha;
        st.last_clip_enable = false;
        self.programs = Programs::default();
        st.last_program_id = 0;

        let (major, minor, patch) = params.requested_version;
        let mut compiler = GlslCompiler::new(
            major,
            minor,
            patch,
            st.is_opengles,
            st.texture_lod_bias as f32 / 1000.0,
        );

        // SAFETY: the context is current.
        let cap = unsafe { gl.get_parameter_i32(glow::MAX_VERTEX_UNIFORM_COMPONENTS) };
        st.max_quads_at_once = ((cap - 20) / (3 * 4)).min(MAX_QUADS_POSSIBLE);

        let storage = params.storage;
        let p = &mut self.programs;

        // Compiles and links a vertex/fragment pair; the shaders are deleted
        // when the returned guards drop (after the uniforms are set up),
        // fragment shader first like the C++ block-local destructors.
        fn build<'g>(
            gl: &'g Gl,
            compiler: &GlslCompiler,
            storage: &dyn Storage,
            program: &mut GlslProgram,
            name: &str,
        ) -> (Shader<'g>, Shader<'g>) {
            let vs = Shader::load(
                gl,
                compiler,
                storage,
                &format!("shader/{name}.vert"),
                glow::VERTEX_SHADER,
            );
            let fs = Shader::load(
                gl,
                compiler,
                storage,
                &format!("shader/{name}.frag"),
                glow::FRAGMENT_SHADER,
            );
            link_pair(gl, program, &vs, &fs);
            (fs, vs)
        }

        {
            let _shaders = build(gl, &compiler, storage, &mut p.primitive.program, "prim");
            st.use_program(gl, &p.primitive.program);
            p.primitive.loc_pos = p.primitive.program.uniform_loc(gl, "gPos");
            p.primitive.loc_texture_sampler =
                p.primitive.program.uniform_loc(gl, "gTextureSampler");
        }
        {
            compiler.add_define("TW_TEXTURED", "");
            let vs = Shader::load(
                gl,
                &compiler,
                storage,
                "shader/prim.vert",
                glow::VERTEX_SHADER,
            );
            let fs = Shader::load(
                gl,
                &compiler,
                storage,
                "shader/prim.frag",
                glow::FRAGMENT_SHADER,
            );
            compiler.clear_defines();
            let prog = &mut p.primitive_textured;
            link_pair(gl, &mut prog.program, &vs, &fs);
            st.use_program(gl, &prog.program);
            prog.loc_pos = prog.program.uniform_loc(gl, "gPos");
            prog.loc_texture_sampler = prog.program.uniform_loc(gl, "gTextureSampler");
        }
        {
            const COLOR_LUT_FRAG_SRC: &[u8] = b"\
uniform sampler2D gTextureSampler;\n\
uniform sampler2D gColorLutSampler;\n\
uniform int gLutEnabled;\n\
uniform int gWaveCount;\n\
uniform float gWaveAspect;\n\
uniform vec4 gWaves0;\n\
uniform vec4 gWaves1;\n\
uniform vec4 gWaves2;\n\
uniform vec4 gWaves3;\n\
\n\
noperspective in vec2 texCoord;\n\
noperspective in vec4 vertColor;\n\
\n\
out vec4 FragClr;\n\
void main()\n\
{\n\
\tvec2 uv = texCoord;\n\
\tfloat blurAmt = 0.0;\n\
\tvec2 blurDir = vec2(0.0);\n\
\tfloat aspect = max(gWaveAspect, 0.1);\n\
\tfor(int i = 0; i < 4; ++i)\n\
\t{\n\
\t\tif(i >= gWaveCount) break;\n\
\t\tvec4 w = i == 0 ? gWaves0 : (i == 1 ? gWaves1 : (i == 2 ? gWaves2 : gWaves3));\n\
\t\tvec2 diff = uv - w.xy;\n\
\t\tvec2 scaled = vec2(diff.x * aspect, diff.y);\n\
\t\tfloat dist = length(scaled);\n\
\t\tfloat ringW = max(w.z * 0.34, 0.014);\n\
\t\tfloat delta = dist - w.z;\n\
\t\tfloat band = exp(-(delta * delta) / (ringW * ringW));\n\
\t\tfloat ripple = cos(clamp(delta / ringW, -1.5, 1.5) * 1.5707963);\n\
\t\tfloat effect = band * max(ripple, 0.0);\n\
\t\tif(dist > 0.0005 && effect > 0.001)\n\
\t\t{\n\
\t\t\tvec2 n = scaled / dist;\n\
\t\t\tvec2 uvDir = vec2(n.x / aspect, n.y);\n\
\t\t\tuv -= uvDir * (effect * w.w);\n\
\t\t\tblurAmt += effect * (w.w * 0.35);\n\
\t\t\tblurDir += uvDir * effect;\n\
\t\t}\n\
\t}\n\
\tuv = clamp(uv, vec2(0.001), vec2(0.999));\n\
\tvec4 src = texture(gTextureSampler, uv);\n\
\tif(blurAmt > 0.0005)\n\
\t{\n\
\t\tvec2 bStep = normalize(blurDir + vec2(0.0001)) * blurAmt;\n\
\t\tvec2 pStep = vec2(-bStep.y, bStep.x) * 0.65;\n\
\t\tsrc.rgb = src.rgb * 0.32\n\
\t\t\t+ texture(gTextureSampler, clamp(uv + bStep, vec2(0.001), vec2(0.999))).rgb * 0.22\n\
\t\t\t+ texture(gTextureSampler, clamp(uv - bStep, vec2(0.001), vec2(0.999))).rgb * 0.22\n\
\t\t\t+ texture(gTextureSampler, clamp(uv + pStep, vec2(0.001), vec2(0.999))).rgb * 0.12\n\
\t\t\t+ texture(gTextureSampler, clamp(uv - pStep, vec2(0.001), vec2(0.999))).rgb * 0.12;\n\
\t}\n\
\tif(gLutEnabled != 0)\n\
\t{\n\
\t\tvec3 c = clamp(src.rgb, 0.0, 1.0);\n\
\t\tfloat rCoord = c.r * 31.0;\n\
\t\tfloat gCoord = c.g * 31.0;\n\
\t\tfloat bCoord = c.b * 31.0;\n\
\t\tfloat b0 = floor(bCoord);\n\
\t\tfloat b1 = min(b0 + 1.0, 31.0);\n\
\t\tfloat bFrac = bCoord - b0;\n\
\t\tfloat v = (gCoord + 0.5) / 32.0;\n\
\t\tfloat u0 = (b0 * 32.0 + rCoord + 0.5) / 1024.0;\n\
\t\tfloat u1 = (b1 * 32.0 + rCoord + 0.5) / 1024.0;\n\
\t\tvec3 s0 = texture(gColorLutSampler, vec2(u0, v)).rgb;\n\
\t\tvec3 s1 = texture(gColorLutSampler, vec2(u1, v)).rgb;\n\
\t\tsrc.rgb = mix(s0, s1, bFrac);\n\
\t}\n\
\tFragClr = src * vertColor;\n\
}\n";
            compiler.clear_defines();
            let vs = Shader::load(
                gl,
                &compiler,
                storage,
                "shader/prim.vert",
                glow::VERTEX_SHADER,
            );
            let fs = Shader::from_bytes(
                gl,
                &compiler,
                "color_lut.frag",
                COLOR_LUT_FRAG_SRC,
                glow::FRAGMENT_SHADER,
            );
            let prog = &mut p.color_lut;
            link_pair(gl, &mut prog.tw.program, &vs, &fs);
            st.use_program(gl, &prog.tw.program);
            prog.tw.loc_pos = prog.tw.program.uniform_loc(gl, "gPos");
            prog.tw.loc_texture_sampler = prog.tw.program.uniform_loc(gl, "gTextureSampler");
            prog.loc_lut_sampler = prog.tw.program.uniform_loc(gl, "gColorLutSampler");
            prog.loc_lut_enabled = prog.tw.program.uniform_loc(gl, "gLutEnabled");
            prog.loc_wave_count = prog.tw.program.uniform_loc(gl, "gWaveCount");
            prog.loc_wave_aspect = prog.tw.program.uniform_loc(gl, "gWaveAspect");
            prog.loc_waves = [
                prog.tw.program.uniform_loc(gl, "gWaves0"),
                prog.tw.program.uniform_loc(gl, "gWaves1"),
                prog.tw.program.uniform_loc(gl, "gWaves2"),
                prog.tw.program.uniform_loc(gl, "gWaves3"),
            ];
        }
        {
            compiler.add_define("TW_MODERN_GL", "");
            let vs = Shader::load(
                gl,
                &compiler,
                storage,
                "shader/pipeline.vert",
                glow::VERTEX_SHADER,
            );
            let fs = Shader::load(
                gl,
                &compiler,
                storage,
                "shader/pipeline.frag",
                glow::FRAGMENT_SHADER,
            );
            compiler.clear_defines();
            let prog = &mut p.primitive_3d;
            link_pair(gl, &mut prog.program, &vs, &fs);
            st.use_program(gl, &prog.program);
            prog.loc_pos = prog.program.uniform_loc(gl, "gPos");
        }
        {
            compiler.add_define("TW_MODERN_GL", "");
            compiler.add_define("TW_TEXTURED", "");
            if !caps.textures_2d_array {
                compiler.add_define("TW_3D_TEXTURED", "");
            }
            let vs = Shader::load(
                gl,
                &compiler,
                storage,
                "shader/pipeline.vert",
                glow::VERTEX_SHADER,
            );
            let fs = Shader::load(
                gl,
                &compiler,
                storage,
                "shader/pipeline.frag",
                glow::FRAGMENT_SHADER,
            );
            compiler.clear_defines();
            let prog = &mut p.primitive_3d_textured;
            link_pair(gl, &mut prog.program, &vs, &fs);
            st.use_program(gl, &prog.program);
            prog.loc_pos = prog.program.uniform_loc(gl, "gPos");
            prog.loc_texture_sampler = prog.program.uniform_loc(gl, "gTextureSampler");
        }
        {
            let _shaders = build(gl, &compiler, storage, &mut p.tile.tw.program, "tile");
            let prog = &mut p.tile;
            st.use_program(gl, &prog.tw.program);
            prog.tw.loc_pos = prog.tw.program.uniform_loc(gl, "gPos");
            prog.loc_color = prog.tw.program.uniform_loc(gl, "gVertColor");
        }
        {
            compiler.add_define("TW_TILE_TEXTURED", "");
            let vs = Shader::load(
                gl,
                &compiler,
                storage,
                "shader/tile.vert",
                glow::VERTEX_SHADER,
            );
            let fs = Shader::load(
                gl,
                &compiler,
                storage,
                "shader/tile.frag",
                glow::FRAGMENT_SHADER,
            );
            compiler.clear_defines();
            let prog = &mut p.tile_textured;
            link_pair(gl, &mut prog.tw.program, &vs, &fs);
            st.use_program(gl, &prog.tw.program);
            prog.tw.loc_pos = prog.tw.program.uniform_loc(gl, "gPos");
            prog.tw.loc_texture_sampler = prog.tw.program.uniform_loc(gl, "gTextureSampler");
            prog.loc_color = prog.tw.program.uniform_loc(gl, "gVertColor");
        }
        for textured in [false, true] {
            if textured {
                compiler.add_define("TW_TILE_TEXTURED", "");
            }
            let vs = Shader::load(
                gl,
                &compiler,
                storage,
                "shader/tile_border.vert",
                glow::VERTEX_SHADER,
            );
            let fs = Shader::load(
                gl,
                &compiler,
                storage,
                "shader/tile_border.frag",
                glow::FRAGMENT_SHADER,
            );
            compiler.clear_defines();
            let prog = if textured {
                &mut p.border_tile_textured
            } else {
                &mut p.border_tile
            };
            link_pair(gl, &mut prog.tw.program, &vs, &fs);
            st.use_program(gl, &prog.tw.program);
            prog.tw.loc_pos = prog.tw.program.uniform_loc(gl, "gPos");
            if textured {
                prog.tw.loc_texture_sampler = prog.tw.program.uniform_loc(gl, "gTextureSampler");
            }
            prog.loc_color = prog.tw.program.uniform_loc(gl, "gVertColor");
            prog.loc_offset = prog.tw.program.uniform_loc(gl, "gOffset");
            prog.loc_scale = prog.tw.program.uniform_loc(gl, "gScale");
        }
        let max_quads = st.max_quads_at_once.to_string();
        for (textured, grouped) in [(false, false), (true, false), (false, true), (true, true)] {
            if textured {
                compiler.add_define("TW_QUAD_TEXTURED", "");
            }
            if grouped {
                compiler.add_define("TW_QUAD_GROUPED", "");
            } else {
                compiler.add_define("TW_MAX_QUADS", &max_quads);
            }
            let vs = Shader::load(
                gl,
                &compiler,
                storage,
                "shader/quad.vert",
                glow::VERTEX_SHADER,
            );
            let fs = Shader::load(
                gl,
                &compiler,
                storage,
                "shader/quad.frag",
                glow::FRAGMENT_SHADER,
            );
            compiler.clear_defines();
            let prog = match (textured, grouped) {
                (false, false) => &mut p.quad,
                (true, false) => &mut p.quad_textured,
                (false, true) => &mut p.quad_grouped,
                (true, true) => &mut p.quad_textured_grouped,
            };
            link_pair(gl, &mut prog.tw.program, &vs, &fs);
            st.use_program(gl, &prog.tw.program);
            prog.tw.loc_pos = prog.tw.program.uniform_loc(gl, "gPos");
            if textured {
                prog.tw.loc_texture_sampler = prog.tw.program.uniform_loc(gl, "gTextureSampler");
            }
            prog.loc_colors = prog.tw.program.uniform_loc(gl, "gVertColors");
            prog.loc_rotations = prog.tw.program.uniform_loc(gl, "gRotations");
            prog.loc_offsets = prog.tw.program.uniform_loc(gl, "gOffsets");
            if !grouped {
                prog.loc_quad_offset = prog.tw.program.uniform_loc(gl, "gQuadOffset");
            }
        }
        {
            let _shaders = build(gl, &compiler, storage, &mut p.text.tw.program, "text");
            let prog = &mut p.text;
            st.use_program(gl, &prog.tw.program);
            prog.tw.loc_pos = prog.tw.program.uniform_loc(gl, "gPos");
            prog.tw.loc_texture_sampler = None;
            prog.loc_text_sampler = prog.tw.program.uniform_loc(gl, "gTextSampler");
            prog.loc_text_outline_sampler = prog.tw.program.uniform_loc(gl, "gTextOutlineSampler");
            prog.loc_color = prog.tw.program.uniform_loc(gl, "gVertColor");
            prog.loc_outline_color = prog.tw.program.uniform_loc(gl, "gVertOutlineColor");
            prog.loc_texture_size = prog.tw.program.uniform_loc(gl, "gTextureSize");
        }
        init_primex_program(gl, st, &mut p.primex, &mut compiler, storage, false, false);
        init_primex_program(
            gl,
            st,
            &mut p.primex_textured,
            &mut compiler,
            storage,
            true,
            false,
        );
        init_primex_program(
            gl,
            st,
            &mut p.primex_rotationless,
            &mut compiler,
            storage,
            false,
            true,
        );
        init_primex_program(
            gl,
            st,
            &mut p.primex_textured_rotationless,
            &mut compiler,
            storage,
            true,
            true,
        );
        {
            let _shaders = build(
                gl,
                &compiler,
                storage,
                &mut p.sprite_multiple.tw.program,
                "spritemulti",
            );
            let prog = &mut p.sprite_multiple;
            st.use_program(gl, &prog.tw.program);
            prog.tw.loc_pos = prog.tw.program.uniform_loc(gl, "gPos");
            prog.tw.loc_texture_sampler = prog.tw.program.uniform_loc(gl, "gTextureSampler");
            prog.loc_rsp = prog.tw.program.uniform_loc(gl, "gRSP[0]");
            prog.loc_center = prog.tw.program.uniform_loc(gl, "gCenter");
            prog.loc_vertices_color = prog.tw.program.uniform_loc(gl, "gVerticesColor");
            set_uniform_vec2(gl, &prog.loc_center, &[0.0, 0.0]);
        }

        st.last_stream_buffer = 0;
        // SAFETY: the context is current; all data passed is in slices.
        unsafe {
            for b in &mut st.primitive_draw_buffer {
                *b = gl.create_buffer().ok();
            }
            for v in &mut st.primitive_draw_vertex {
                *v = gl.create_vertex_array().ok();
            }
            st.primitive_draw_buffer_tex3d = gl.create_buffer().ok();
            st.primitive_draw_vertex_tex3d = gl.create_vertex_array().ok();

            let stride = size_of::<Vertex>() as i32;
            for i in 0..MAX_STREAM_BUFFER_COUNT {
                gl.bind_buffer(glow::ARRAY_BUFFER, st.primitive_draw_buffer[i]);
                gl.bind_vertex_array(st.primitive_draw_vertex[i]);
                gl.enable_vertex_attrib_array(0);
                gl.enable_vertex_attrib_array(1);
                gl.enable_vertex_attrib_array(2);
                gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, stride, 0);
                gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, stride, 4 * 2);
                gl.vertex_attrib_pointer_f32(2, 4, glow::UNSIGNED_BYTE, true, stride, 4 * 4);
                st.last_index_buffer_bound[i] = None;
            }

            let stride = size_of::<VertexTex3DStream>() as i32;
            gl.bind_buffer(glow::ARRAY_BUFFER, st.primitive_draw_buffer_tex3d);
            gl.bind_vertex_array(st.primitive_draw_vertex_tex3d);
            gl.enable_vertex_attrib_array(0);
            gl.enable_vertex_attrib_array(1);
            gl.enable_vertex_attrib_array(2);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, stride, 0);
            gl.vertex_attrib_pointer_f32(1, 4, glow::UNSIGNED_BYTE, true, stride, 4 * 2);
            gl.vertex_attrib_pointer_f32(2, 3, glow::FLOAT, false, stride, 4 * 2 + 4);

            // query the image max size only once
            st.max_tex_size = gl.get_parameter_i32(glow::MAX_TEXTURE_SIZE);

            gl.bind_vertex_array(None);
            st.quad_draw_index_buffer = gl.create_buffer().ok();
            gl.bind_buffer(BUFFER_INIT_TARGET, st.quad_draw_index_buffer);
            let indices = quad_indices(0, INITIAL_INDICES);
            gl.buffer_data_u8_slice(
                BUFFER_INIT_TARGET,
                bytemuck_u32(&indices),
                glow::STATIC_DRAW,
            );
            st.current_indices_in_buffer = INITIAL_INDICES as u32;

            st.textures.resize(MAX_TEXTURES, Texture::default());
            st.clear_color.r = -1.0;
            st.clear_color.g = -1.0;
            st.clear_color.b = -1.0;

            // allow 1 byte row alignment, e.g. for alpha textures
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        }
        outcome
    }

    /// `Cmd_Shutdown`: deletes the programs, the stream buffers, every
    /// texture and every buffer container (with its buffer object).
    pub fn shutdown(&mut self) {
        let gl = &self.gl;
        let st = &mut self.st;
        // SAFETY: the context is current.
        unsafe { gl.use_program(None) };
        self.programs.delete_all(gl);
        // SAFETY: the context is current.
        unsafe {
            gl.bind_vertex_array(None);
            for b in st.primitive_draw_buffer.into_iter().flatten() {
                gl.delete_buffer(b);
            }
            if let Some(b) = st.quad_draw_index_buffer {
                gl.delete_buffer(b);
            }
            for v in st.primitive_draw_vertex.into_iter().flatten() {
                gl.delete_vertex_array(v);
            }
            if let Some(b) = st.primitive_draw_buffer_tex3d {
                gl.delete_buffer(b);
            }
            if let Some(v) = st.primitive_draw_vertex_tex3d {
                gl.delete_vertex_array(v);
            }
        }
        for i in 0..st.textures.len() {
            st.destroy_texture(gl, i);
        }
        for i in 0..st.buffer_containers.len() {
            st.destroy_buffer_container(gl, i, true);
        }
        st.buffer_containers.clear();
        self.destroy_motion_blur_textures();
        self.destroy_color_lut_textures();
    }

    /// Configures 3D color LUT post-processing (`1024x32` RGBA8) for the OpenGL pass.
    pub fn set_color_lut(&mut self, enabled: bool, version: u64, lut_rgba: &[u8]) {
        let lut = &mut self.st.color_lut;
        lut.enabled = enabled && lut_rgba.len() == COLOR_LUT_BYTE_LEN;
        if !lut.enabled {
            return;
        }
        if version != lut.version || lut.pending_lut.len() != COLOR_LUT_BYTE_LEN {
            lut.version = version;
            lut.pending_lut.resize(COLOR_LUT_BYTE_LEN, 255);
            lut.pending_lut.copy_from_slice(lut_rgba);
        }
    }

    /// Configures screen-space jump shockwave distortion rings (`(u, v_top_down, radius_y, amp)`).
    pub fn set_shockwaves(&mut self, aspect: f32, waves: &[[f32; 4]]) {
        let lut = &mut self.st.color_lut;
        lut.wave_aspect = aspect.max(0.1);
        lut.wave_count = waves.len().min(4);
        for (i, w) in waves.iter().take(4).enumerate() {
            // convert top-down screen uv to opengl bottom-left uv
            lut.waves[i] = [w[0], 1.0 - w[1], w[2], w[3]];
        }
    }

    /// Configures frame-blending motion blur (`strength` in `0..=95`).
    pub fn set_motion_blur(&mut self, enabled: bool, strength: i32) {
        self.st.motion_blur.enabled = enabled && strength > 0;
        self.st.motion_blur.strength = strength.clamp(0, 95);
    }

    /// Runs pre-swap post-processing passes (motion blur, then color LUT / shockwave pass).
    pub fn before_swap(&mut self) {
        if self.st.canvas_width == 0 || self.st.canvas_height == 0 {
            return;
        }
        let mb = &mut self.st.motion_blur;
        let mb_active = mb.enabled && mb.strength > 0;
        if mb_active != mb.enabled_last_frame {
            mb.history_valid = false;
            mb.last_time = None;
            mb.enabled_last_frame = mb_active;
        }
        if mb_active {
            self.ensure_motion_blur_textures();
            self.render_motion_blur_gl();
        }
        let lut_active =
            self.st.color_lut.enabled && self.st.color_lut.pending_lut.len() == COLOR_LUT_BYTE_LEN;
        if lut_active || self.st.color_lut.wave_count > 0 {
            self.ensure_color_lut_textures();
            self.render_color_lut_gl();
        }
    }

    fn destroy_color_lut_textures(&mut self) {
        let gl = &self.gl;
        let lut = &mut self.st.color_lut;
        for slot in [&mut lut.screen_tex, &mut lut.lut_tex] {
            if let Some(tex) = slot.take() {
                // SAFETY: the context is current.
                unsafe { gl.delete_texture(tex) };
            }
        }
        lut.screen_w = 0;
        lut.screen_h = 0;
        lut.uploaded_version = 0;
    }

    fn ensure_color_lut_textures(&mut self) {
        let (w, h) = (self.st.canvas_width, self.st.canvas_height);
        let gl = &self.gl;
        let lut = &mut self.st.color_lut;
        if lut.screen_tex.is_some() && (lut.screen_w != w || lut.screen_h != h) {
            if let Some(tex) = lut.screen_tex.take() {
                // SAFETY: the context is current.
                unsafe { gl.delete_texture(tex) };
            }
        }
        if lut.screen_tex.is_none() {
            lut.screen_tex = create_linear_clamp_tex(gl, glow::RGB as i32, glow::RGB, w as i32, h as i32, None);
            lut.screen_w = w;
            lut.screen_h = h;
        }
        if lut.lut_tex.is_none() {
            let init_slice = if lut.pending_lut.len() == COLOR_LUT_BYTE_LEN {
                Some(lut.pending_lut.as_slice())
            } else {
                None
            };
            lut.lut_tex = create_linear_clamp_tex(
                gl,
                glow::RGBA as i32,
                glow::RGBA,
                COLOR_LUT_TEX_WIDTH,
                COLOR_LUT_TEX_HEIGHT,
                init_slice,
            );
            lut.uploaded_version = if init_slice.is_some() { lut.version } else { 0 };
        } else if lut.uploaded_version != lut.version && lut.pending_lut.len() == COLOR_LUT_BYTE_LEN {
            if let Some(tex) = lut.lut_tex {
                // SAFETY: the context is current and `pending_lut` holds `1024*32*4` bytes.
                unsafe {
                    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                    gl.tex_sub_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        0,
                        0,
                        COLOR_LUT_TEX_WIDTH,
                        COLOR_LUT_TEX_HEIGHT,
                        glow::RGBA,
                        glow::UNSIGNED_BYTE,
                        PixelUnpackData::Slice(Some(&lut.pending_lut)),
                    );
                    gl.bind_texture(glow::TEXTURE_2D, None);
                }
                lut.uploaded_version = lut.version;
            }
        }
    }

    fn render_color_lut_gl(&mut self) {
        let Some(screen_tex) = self.st.color_lut.screen_tex else {
            return;
        };
        let Some(lut_tex) = self.st.color_lut.lut_tex else {
            return;
        };
        let (vx, vy) = (self.st.viewport_x, self.st.viewport_y);
        let (tex_w, tex_h) = (self.st.color_lut.screen_w as i32, self.st.color_lut.screen_h as i32);
        let gl = &self.gl;
        // SAFETY: the context is current.
        unsafe {
            gl.viewport(vx, vy, tex_w, tex_h);
            gl.disable(glow::BLEND);
            if self.st.last_clip_enable {
                gl.disable(glow::SCISSOR_TEST);
                self.st.last_clip_enable = false;
            }
            gl.active_texture(glow::TEXTURE0);
            gl.bind_sampler(0, None);
            gl.bind_texture(glow::TEXTURE_2D, Some(screen_tex));
            gl.copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, vx, vy, tex_w, tex_h);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_sampler(1, None);
            gl.bind_texture(glow::TEXTURE_2D, Some(lut_tex));
            gl.active_texture(glow::TEXTURE0);
        }

        self.st.use_program(&self.gl, &self.programs.color_lut.tw.program);
        let prog = &mut self.programs.color_lut;
        let lut_enabled = i32::from(
            self.st.color_lut.enabled && self.st.color_lut.pending_lut.len() == COLOR_LUT_BYTE_LEN,
        );
        let wave_count = self.st.color_lut.wave_count as i32;
        let wave_aspect = self.st.color_lut.wave_aspect;
        let waves = self.st.color_lut.waves;
        let identity_pos: [f32; 8] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        // SAFETY: the context is current.
        unsafe {
            self.gl.uniform_matrix_4x2_f32_slice(prog.tw.loc_pos.as_ref(), true, &identity_pos);
            prog.tw.last_screen_tl = Vec2::default();
            prog.tw.last_screen_br = Vec2::default();
            set_uniform_i32(&self.gl, &prog.tw.loc_texture_sampler, 0);
            prog.tw.last_texture_sampler = -1;
            set_uniform_i32(&self.gl, &prog.loc_lut_sampler, 1);
            set_uniform_i32(&self.gl, &prog.loc_lut_enabled, lut_enabled);
            set_uniform_i32(&self.gl, &prog.loc_wave_count, wave_count);
            set_uniform_f32(&self.gl, &prog.loc_wave_aspect, wave_aspect);
            for i in 0..4 {
                set_uniform_vec4(&self.gl, &prog.loc_waves[i], &waves[i]);
            }
        }

        let col = Color8::new(255, 255, 255, 255);
        let verts = [
            Vertex { pos: Vec2::new(-1.0, -1.0), tex: Vec2::new(0.0, 0.0), color: col },
            Vertex { pos: Vec2::new(1.0, -1.0), tex: Vec2::new(1.0, 0.0), color: col },
            Vertex { pos: Vec2::new(1.0, 1.0), tex: Vec2::new(1.0, 1.0), color: col },
            Vertex { pos: Vec2::new(-1.0, 1.0), tex: Vec2::new(0.0, 1.0), color: col },
        ];
        self.upload_stream_buffer_data(
            PrimitiveType::Quads,
            bytemuck_slice(&verts),
            size_of::<Vertex>(),
            1,
            false,
        );

        let stream = self.st.last_stream_buffer;
        // SAFETY: the context is current.
        unsafe {
            self.gl.bind_vertex_array(self.st.primitive_draw_vertex[stream]);
            if self.st.last_index_buffer_bound[stream] != self.st.quad_draw_index_buffer {
                self.gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, self.st.quad_draw_index_buffer);
                self.st.last_index_buffer_bound[stream] = self.st.quad_draw_index_buffer;
            }
            self.gl.draw_elements(glow::TRIANGLES, 6, glow::UNSIGNED_INT, 0);
            self.st.last_stream_buffer = if stream + 1 >= MAX_STREAM_BUFFER_COUNT { 0 } else { stream + 1 };
            self.gl.active_texture(glow::TEXTURE1);
            self.gl.bind_texture(glow::TEXTURE_2D, None);
            self.gl.active_texture(glow::TEXTURE0);
            self.gl.bind_texture(glow::TEXTURE_2D, None);
            self.gl.enable(glow::BLEND);
        }
        self.st.last_blend_mode = BlendMode::None;
    }

    fn destroy_motion_blur_textures(&mut self) {
        let gl = &self.gl;
        let mb = &mut self.st.motion_blur;
        for slot in &mut mb.textures {
            if let Some(tex) = slot.take() {
                // SAFETY: the context is current.
                unsafe { gl.delete_texture(tex) };
            }
        }
        mb.tex_width = 0;
        mb.tex_height = 0;
        mb.read_index = 0;
        mb.history_valid = false;
        mb.last_time = None;
    }

    fn ensure_motion_blur_textures(&mut self) {
        let (w, h) = (self.st.canvas_width, self.st.canvas_height);
        let mb = &self.st.motion_blur;
        if mb.textures[0].is_some()
            && mb.textures[1].is_some()
            && mb.tex_width == w
            && mb.tex_height == h
        {
            return;
        }
        self.destroy_motion_blur_textures();
        let gl = &self.gl;
        let mb = &mut self.st.motion_blur;
        mb.tex_width = w;
        mb.tex_height = h;
        for slot in &mut mb.textures {
            // SAFETY: the context is current; allocates an RGB texture matching the canvas size.
            unsafe {
                if let Ok(tex) = gl.create_texture() {
                    gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                    gl.tex_parameter_i32(
                        glow::TEXTURE_2D,
                        glow::TEXTURE_MIN_FILTER,
                        glow::LINEAR as i32,
                    );
                    gl.tex_parameter_i32(
                        glow::TEXTURE_2D,
                        glow::TEXTURE_MAG_FILTER,
                        glow::LINEAR as i32,
                    );
                    gl.tex_parameter_i32(
                        glow::TEXTURE_2D,
                        glow::TEXTURE_WRAP_S,
                        glow::CLAMP_TO_EDGE as i32,
                    );
                    gl.tex_parameter_i32(
                        glow::TEXTURE_2D,
                        glow::TEXTURE_WRAP_T,
                        glow::CLAMP_TO_EDGE as i32,
                    );
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        glow::RGB as i32,
                        w as i32,
                        h as i32,
                        0,
                        glow::RGB,
                        glow::UNSIGNED_BYTE,
                        PixelUnpackData::Slice(None),
                    );
                    *slot = Some(tex);
                }
            }
        }
        // SAFETY: the context is current.
        unsafe { gl.bind_texture(glow::TEXTURE_2D, None) };
        mb.read_index = 0;
    }

    fn render_motion_blur_gl(&mut self) {
        let gl = &self.gl;
        let (read_idx, write_idx, tex_w, tex_h, vx, vy) = {
            let mb = &self.st.motion_blur;
            let r = mb.read_index;
            (
                r,
                1 - r,
                mb.tex_width as i32,
                mb.tex_height as i32,
                self.st.viewport_x,
                self.st.viewport_y,
            )
        };
        let (Some(read_tex), Some(write_tex)) = (
            self.st.motion_blur.textures[read_idx],
            self.st.motion_blur.textures[write_idx],
        ) else {
            return;
        };

        // SAFETY: the context is current; framebuffer 0 and valid textures are bound.
        unsafe {
            gl.active_texture(glow::TEXTURE0);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            if !self.st.motion_blur.history_valid {
                gl.bind_texture(glow::TEXTURE_2D, Some(read_tex));
                gl.copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, vx, vy, tex_w, tex_h);
                gl.bind_texture(glow::TEXTURE_2D, Some(write_tex));
                gl.copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, vx, vy, tex_w, tex_h);
                gl.bind_texture(glow::TEXTURE_2D, None);
                self.st.motion_blur.history_valid = true;
                return;
            }
        }

        let now = Instant::now();
        let frame_time = self
            .st
            .motion_blur
            .last_time
            .map_or(1.0 / 60.0, |prev| (now - prev).as_secs_f32())
            .clamp(0.001, 0.1);
        self.st.motion_blur.last_time = Some(now);
        let t = (self.st.motion_blur.strength.clamp(0, 95) as f32) / 95.0;
        let ref_alpha_60 = (t * t * 0.58).clamp(0.0, 0.999);
        let blend_alpha = if ref_alpha_60 > 0.0 {
            ref_alpha_60.powf(frame_time * 60.0)
        } else {
            0.0
        };
        if blend_alpha <= 0.0 {
            return;
        }

        // SAFETY: the context is current.
        unsafe {
            gl.viewport(vx, vy, tex_w, tex_h);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA);
            if self.st.last_clip_enable {
                gl.disable(glow::SCISSOR_TEST);
                self.st.last_clip_enable = false;
            }
        }

        self.st
            .use_program(&self.gl, &self.programs.primitive_textured.program);
        let prog = &mut self.programs.primitive_textured;
        let identity_pos: [f32; 8] = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        // SAFETY: the context is current.
        unsafe {
            self.gl
                .uniform_matrix_4x2_f32_slice(prog.loc_pos.as_ref(), true, &identity_pos);
            prog.last_screen_tl = Vec2::default();
            prog.last_screen_br = Vec2::default();
            self.gl.bind_sampler(0, None);
            self.gl.bind_texture(glow::TEXTURE_2D, Some(read_tex));
            set_uniform_i32(&self.gl, &prog.loc_texture_sampler, 0);
            prog.last_texture_sampler = -1;
        }

        let alpha = (blend_alpha * 255.0).round() as u8;
        let col = Color8::new(255, 255, 255, alpha);
        let verts = [
            Vertex {
                pos: Vec2::new(-1.0, -1.0),
                tex: Vec2::new(0.0, 0.0),
                color: col,
            },
            Vertex {
                pos: Vec2::new(1.0, -1.0),
                tex: Vec2::new(1.0, 0.0),
                color: col,
            },
            Vertex {
                pos: Vec2::new(1.0, 1.0),
                tex: Vec2::new(1.0, 1.0),
                color: col,
            },
            Vertex {
                pos: Vec2::new(-1.0, 1.0),
                tex: Vec2::new(0.0, 1.0),
                color: col,
            },
        ];
        self.upload_stream_buffer_data(
            PrimitiveType::Quads,
            bytemuck_slice(&verts),
            size_of::<Vertex>(),
            1,
            false,
        );

        let stream = self.st.last_stream_buffer;
        // SAFETY: the context is current.
        unsafe {
            self.gl
                .bind_vertex_array(self.st.primitive_draw_vertex[stream]);
            if self.st.last_index_buffer_bound[stream] != self.st.quad_draw_index_buffer {
                self.gl
                    .bind_buffer(glow::ELEMENT_ARRAY_BUFFER, self.st.quad_draw_index_buffer);
                self.st.last_index_buffer_bound[stream] = self.st.quad_draw_index_buffer;
            }
            self.gl.draw_elements(glow::TRIANGLES, 6, glow::UNSIGNED_INT, 0);
            self.st.last_stream_buffer = if stream + 1 >= MAX_STREAM_BUFFER_COUNT {
                0
            } else {
                stream + 1
            };
            self.gl.bind_texture(glow::TEXTURE_2D, Some(write_tex));
            self.gl
                .copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, vx, vy, tex_w, tex_h);
            self.gl.bind_texture(glow::TEXTURE_2D, None);
        }
        self.st.motion_blur.read_index = write_idx;
        self.st.last_blend_mode = BlendMode::None;
    }

    /// `RunCommand`: processes one command of the stream. Commands of the
    /// window system and the general fragment (swap, vsync, multi sampling,
    /// window notifications, signals) are left `Unhandled`.
    pub fn run_command(&mut self, cmd: &Command) -> RunCommandResult {
        match cmd {
            Command::TextureCreate {
                slot,
                width,
                height,
                flags,
                data,
            } => self.texture_create(
                *slot,
                *width as i32,
                *height as i32,
                glow::RGBA,
                glow::RGBA,
                *flags,
                Cow::Borrowed(data),
            ),
            Command::TextureDestroy { slot } => {
                // SAFETY: the context is current.
                unsafe {
                    self.gl.bind_texture(glow::TEXTURE_2D, None);
                    self.gl.bind_sampler(0, None);
                }
                self.st.destroy_texture(&self.gl, *slot as usize);
            }
            Command::TextTexturesCreate {
                slot,
                slot_outline,
                width,
                height,
                text_data,
                text_outline_data,
            } => {
                let (w, h) = (*width as i32, *height as i32);
                let no_mipmaps = texture_flag::NO_MIPMAPS;
                self.texture_create(
                    *slot,
                    w,
                    h,
                    glow::RED,
                    glow::RED,
                    no_mipmaps,
                    Cow::Borrowed(text_data),
                );
                self.texture_create(
                    *slot_outline,
                    w,
                    h,
                    glow::RED,
                    glow::RED,
                    no_mipmaps,
                    Cow::Borrowed(text_outline_data),
                );
            }
            Command::TextTexturesDestroy { slot, slot_outline } => {
                self.st.destroy_texture(&self.gl, *slot as usize);
                self.st.destroy_texture(&self.gl, *slot_outline as usize);
            }
            Command::TextTextureUpdate {
                slot,
                x,
                y,
                width,
                height,
                data,
            } => self.texture_update(
                *slot as usize,
                *x,
                *y,
                *width as i32,
                *height as i32,
                glow::RED,
                Cow::Borrowed(data),
            ),
            Command::Clear { color, .. } => self.cmd_clear(color),
            Command::Render {
                state,
                prim_type,
                prim_count,
                vertices,
            } => self.cmd_render(state, *prim_type, *prim_count as u32, vertices),
            Command::RenderTex3D {
                state,
                prim_type,
                prim_count,
                vertices,
            } => self.cmd_render_tex3d(state, *prim_type, *prim_count as u32, vertices),
            Command::TrySwapAndReadPixel {
                position, color, ..
            } => {
                let c = self.read_pixel(position.x, position.y);
                *color.lock().unwrap_or_else(|e| e.into_inner()) = c;
            }
            Command::TrySwapAndScreenshot { image, .. } => {
                let img = self.screenshot();
                *image.lock().unwrap_or_else(|e| e.into_inner()) = Some(img);
            }
            Command::UpdateViewport {
                x,
                y,
                width,
                height,
                drawable_width,
                drawable_height,
                by_resize,
            } => self.update_viewport(
                *x,
                *y,
                *width,
                *height,
                *drawable_width,
                *drawable_height,
                *by_resize,
            ),
            Command::CreateBufferObject {
                buffer_index,
                upload_data,
                data_size,
                ..
            } => self.create_buffer_object(*buffer_index, upload_data.as_deref(), *data_size),
            Command::RecreateBufferObject {
                buffer_index,
                upload_data,
                data_size,
                ..
            } => {
                let buffer = self.st.buffer_objects[*buffer_index as usize];
                // SAFETY: the context is current; the data slice covers `data_size`.
                unsafe {
                    self.gl.bind_buffer(BUFFER_INIT_TARGET, buffer);
                    buffer_data(
                        &self.gl,
                        BUFFER_INIT_TARGET,
                        upload_data.as_deref(),
                        *data_size,
                        glow::STATIC_DRAW,
                    );
                }
            }
            Command::UpdateBufferObject {
                buffer_index,
                offset,
                upload_data,
            } => {
                let buffer = self.st.buffer_objects[*buffer_index as usize];
                // SAFETY: the context is current; glow passes the slice with its length.
                unsafe {
                    self.gl.bind_buffer(BUFFER_INIT_TARGET, buffer);
                    self.gl.buffer_sub_data_u8_slice(
                        BUFFER_INIT_TARGET,
                        *offset as i32,
                        upload_data,
                    );
                }
            }
            Command::CopyBufferObject {
                write_buffer_index,
                read_buffer_index,
                read_offset,
                write_offset,
                copy_size,
            } => {
                let write = self.st.buffer_objects[*write_buffer_index as usize];
                let read = self.st.buffer_objects[*read_buffer_index as usize];
                // SAFETY: the context is current.
                unsafe {
                    self.gl.bind_buffer(glow::COPY_WRITE_BUFFER, write);
                    self.gl.bind_buffer(glow::COPY_READ_BUFFER, read);
                    self.gl.copy_buffer_sub_data(
                        glow::COPY_READ_BUFFER,
                        glow::COPY_WRITE_BUFFER,
                        *read_offset as i32,
                        *write_offset as i32,
                        *copy_size as i32,
                    );
                }
            }
            Command::DeleteBufferObject { buffer_index } => {
                // the name stays in the list
                if let Some(buffer) = self.st.buffer_objects[*buffer_index as usize] {
                    // SAFETY: the context is current.
                    unsafe { self.gl.delete_buffer(buffer) };
                }
            }
            Command::CreateBufferContainer {
                buffer_container_index,
                stride,
                vert_buffer_binding_index,
                attributes,
            } => self.create_buffer_container(
                *buffer_container_index,
                *stride,
                *vert_buffer_binding_index,
                attributes,
            ),
            Command::UpdateBufferContainer {
                buffer_container_index,
                stride,
                vert_buffer_binding_index,
                attributes,
            } => self.update_buffer_container(
                *buffer_container_index,
                *stride,
                *vert_buffer_binding_index,
                attributes,
            ),
            Command::DeleteBufferContainer {
                buffer_container_index,
                destroy_all_bo,
            } => self.st.destroy_buffer_container(
                &self.gl,
                *buffer_container_index as usize,
                *destroy_all_bo,
            ),
            Command::IndicesRequiredNumNotify {
                required_indices_num,
            } => {
                if *required_indices_num > self.st.current_indices_in_buffer {
                    self.append_indices(*required_indices_num);
                }
            }
            Command::RenderTileLayer {
                state,
                color,
                indices_offsets,
                draw_count,
                indices_draw_num,
                buffer_container_index,
            } => self.render_tile_layer(
                state,
                color,
                indices_offsets,
                draw_count,
                *indices_draw_num,
                *buffer_container_index,
            ),
            Command::RenderBorderTile {
                state,
                color,
                indices_offset,
                draw_num,
                buffer_container_index,
                offset,
                scale,
            } => self.render_border_tile(
                state,
                color,
                *indices_offset,
                *draw_num,
                *buffer_container_index,
                *offset,
                *scale,
            ),
            Command::RenderQuadLayer {
                grouped,
                state,
                buffer_container_index,
                quad_info,
                quad_num,
                quad_offset,
            } => self.render_quad_layer(
                *grouped,
                state,
                *buffer_container_index,
                quad_info,
                *quad_num,
                *quad_offset,
            ),
            Command::RenderText {
                state,
                buffer_container_index,
                texture_size,
                text_texture_index,
                text_outline_texture_index,
                draw_num,
                text_color,
                text_outline_color,
            } => {
                if self
                    .st
                    .bind_container(&self.gl, *buffer_container_index)
                    .is_some()
                {
                    self.render_text(
                        state,
                        *draw_num,
                        *text_texture_index as usize,
                        *text_outline_texture_index as usize,
                        *texture_size,
                        text_color,
                        text_outline_color,
                    );
                }
            }
            Command::RenderQuadContainer {
                state,
                buffer_container_index,
                draw_num,
                offset,
            } => self.render_quad_container(state, *buffer_container_index, *draw_num, *offset),
            Command::RenderQuadContainerEx {
                state,
                buffer_container_index,
                rotation,
                center,
                vertex_color,
                draw_num,
                offset,
            } => self.render_quad_container_ex(
                state,
                *buffer_container_index,
                *rotation,
                *center,
                vertex_color,
                *draw_num,
                *offset,
            ),
            Command::RenderQuadContainerAsSpriteMultiple {
                state,
                buffer_container_index,
                render_info,
                center,
                vertex_color,
                draw_num,
                draw_count,
                offset,
            } => self.render_sprite_multiple(
                state,
                *buffer_container_index,
                render_info,
                *center,
                vertex_color,
                *draw_num,
                *draw_count,
                *offset,
            ),
            Command::Signal(_)
            | Command::Swap
            | Command::MultiSampling { .. }
            | Command::VSync { .. }
            | Command::WindowCreateNtf { .. }
            | Command::WindowDestroyNtf { .. } => return RunCommandResult::Unhandled,
        }
        RunCommandResult::Handled
    }

    /// `TextureCreate` (GL 3.3): halves the image until it fits the maximum
    /// texture size (RGBA only), creates the 2D texture with its sampler and,
    /// for mipmapped 2D array textures, the 256-layer array texture.
    #[allow(clippy::too_many_arguments)]
    fn texture_create(
        &mut self,
        slot: i32,
        mut width: i32,
        mut height: i32,
        format: u32,
        mut store_format: u32,
        flags: i32,
        mut data: Cow<'_, [u8]>,
    ) {
        let gl = &self.gl;
        let st = &mut self.st;
        while slot as usize >= st.textures.len() {
            let len = st.textures.len();
            st.textures.resize(len * 2, Texture::default());
        }
        let slot_index = slot as usize;
        let pixel_size = gl_format_to_pixel_size(format);

        // resample if needed
        let mut rescale_count = 0;
        if format == glow::RGBA && (width > st.max_tex_size || height > st.max_tex_size) {
            let (old_w, old_h) = (width, height);
            loop {
                width >>= 1;
                height >>= 1;
                rescale_count += 1;
                if !(width > st.max_tex_size || height > st.max_tex_size) {
                    break;
                }
            }
            data = Cow::Owned(resize_image_data(
                &data,
                old_w as usize,
                old_h as usize,
                width as usize,
                height as usize,
                pixel_size,
            ));
        }
        let tex = &mut st.textures[slot_index];
        tex.width = width;
        tex.height = height;
        tex.rescale_count = rescale_count;

        if store_format == glow::RED {
            store_format = glow::R8;
        }
        let sampler_slot = 0;
        let no_2d = flags & texture_flag::NO_2D_TEXTURE != 0;
        let lod_bias = st.texture_lod_bias as f32 / 1000.0;
        let set_lod_bias = st.texture_lod_bias != 0 && !st.is_opengles;
        let image_size = width as usize * height as usize * pixel_size;

        // SAFETY: the context is current; every pixel slice is asserted to
        // hold the bytes GL reads for its size and format (1 byte unpack
        // alignment, set at init).
        unsafe {
            if !no_2d {
                tex.tex = gl.create_texture().ok();
                gl.bind_texture(glow::TEXTURE_2D, tex.tex);
                tex.sampler = gl.create_sampler().ok();
                gl.bind_sampler(sampler_slot, tex.sampler);
            }
            let sampler_i32 = |s: Option<glow::NativeSampler>, name: u32, value: u32| {
                if let Some(s) = s {
                    gl.sampler_parameter_i32(s, name, value as i32);
                }
            };

            if flags & texture_flag::NO_MIPMAPS != 0 {
                if !no_2d {
                    gl.tex_parameter_i32(
                        glow::TEXTURE_2D,
                        glow::TEXTURE_MAG_FILTER,
                        glow::LINEAR as i32,
                    );
                    gl.tex_parameter_i32(
                        glow::TEXTURE_2D,
                        glow::TEXTURE_MIN_FILTER,
                        glow::LINEAR as i32,
                    );
                    sampler_i32(tex.sampler, glow::TEXTURE_MAG_FILTER, glow::LINEAR);
                    sampler_i32(tex.sampler, glow::TEXTURE_MIN_FILTER, glow::LINEAR);
                    assert!(data.len() >= image_size, "texture data too short");
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        store_format as i32,
                        width,
                        height,
                        0,
                        format,
                        glow::UNSIGNED_BYTE,
                        PixelUnpackData::Slice(Some(&data)),
                    );
                }
            } else {
                if !no_2d {
                    sampler_i32(tex.sampler, glow::TEXTURE_MAG_FILTER, glow::LINEAR);
                    sampler_i32(
                        tex.sampler,
                        glow::TEXTURE_MIN_FILTER,
                        glow::LINEAR_MIPMAP_LINEAR,
                    );
                    if set_lod_bias && let Some(s) = tex.sampler {
                        gl.sampler_parameter_f32(s, glow::TEXTURE_LOD_BIAS, lod_bias);
                    }
                    // prevent mipmap display bugs when zooming out far
                    if width >= 1024 && height >= 1024 {
                        gl.tex_parameter_f32(glow::TEXTURE_2D, glow::TEXTURE_MAX_LEVEL, 5.0);
                        gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAX_LOD, 5);
                    }
                    assert!(data.len() >= image_size, "texture data too short");
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        store_format as i32,
                        width,
                        height,
                        0,
                        format,
                        glow::UNSIGNED_BYTE,
                        PixelUnpackData::Slice(Some(&data)),
                    );
                    gl.generate_mipmap(glow::TEXTURE_2D);
                }

                if flags & texture_flag::TO_2D_ARRAY_TEXTURE != 0 {
                    tex.tex_2d_array = gl.create_texture().ok();
                    gl.bind_texture(glow::TEXTURE_2D_ARRAY, tex.tex_2d_array);
                    tex.sampler_2d_array = gl.create_sampler().ok();
                    gl.bind_sampler(sampler_slot, tex.sampler_2d_array);
                    let s = tex.sampler_2d_array;
                    sampler_i32(s, glow::TEXTURE_MAG_FILTER, glow::LINEAR);
                    sampler_i32(s, glow::TEXTURE_MIN_FILTER, glow::LINEAR_MIPMAP_LINEAR);
                    sampler_i32(s, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE);
                    sampler_i32(s, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE);
                    sampler_i32(s, glow::TEXTURE_WRAP_R, glow::MIRRORED_REPEAT);
                    if set_lod_bias && let Some(s) = s {
                        gl.sampler_parameter_f32(s, glow::TEXTURE_LOD_BIAS, lod_bias);
                    }

                    let (mut convert_w, mut convert_h) = (width, height);
                    if convert_w == 0
                        || convert_w % 16 != 0
                        || convert_h == 0
                        || convert_h % 16 != 0
                    {
                        let new_w = (highest_bit(convert_w as u32) as i32).max(16);
                        let new_h = (highest_bit(convert_h as u32) as i32).max(16);
                        let resized = resize_image_data(
                            &data,
                            convert_w as usize,
                            convert_h as usize,
                            new_w as usize,
                            new_h as usize,
                            pixel_size,
                        );
                        log::debug!(
                            target: "gfx/opengl",
                            "3D/2D array texture was resized. Slot={slot} Size=({convert_w}, {convert_h}) Resized=({new_w}, {new_h})"
                        );
                        convert_w = new_w;
                        convert_h = new_h;
                        data = Cow::Owned(resized);
                    }

                    let mut data_3d =
                        vec![0u8; pixel_size * convert_w as usize * convert_h as usize];
                    let (w3, h3) = texture_2d_to_3d(
                        &data,
                        convert_w,
                        convert_h,
                        pixel_size,
                        16,
                        16,
                        &mut data_3d,
                    );
                    gl.tex_image_3d(
                        glow::TEXTURE_2D_ARRAY,
                        0,
                        store_format as i32,
                        w3,
                        h3,
                        256,
                        0,
                        format,
                        glow::UNSIGNED_BYTE,
                        PixelUnpackData::Slice(Some(&data_3d)),
                    );
                    gl.generate_mipmap(glow::TEXTURE_2D_ARRAY);
                }
            }
        }

        // the initial wrap mode of a texture
        tex.last_wrap_mode = WrapMode::Repeat;

        // memory usage, including the mipmaps
        let mut mem_size = (width as usize)
            .wrapping_mul(height as usize)
            .wrapping_mul(pixel_size) as i32;
        while width > 2 && height > 2 {
            width >>= 1;
            height >>= 1;
            mem_size =
                mem_size.wrapping_add((width as usize * height as usize * pixel_size) as i32);
        }
        tex.mem_size = mem_size;
        st.texture_memory_usage = st.texture_memory_usage.wrapping_add(mem_size as i64 as u64);
    }

    /// `TextureUpdate` (GL 3.3): scales the update down like the texture was.
    #[allow(clippy::too_many_arguments)]
    fn texture_update(
        &mut self,
        slot: usize,
        mut x: i32,
        mut y: i32,
        mut width: i32,
        mut height: i32,
        format: u32,
        mut data: Cow<'_, [u8]>,
    ) {
        let gl = &self.gl;
        let tex = &self.st.textures[slot];
        let pixel_size = gl_format_to_pixel_size(format);
        // SAFETY: the context is current.
        unsafe { gl.bind_texture(glow::TEXTURE_2D, tex.tex) };

        if tex.rescale_count > 0 {
            let (old_w, old_h) = (width, height);
            for _ in 0..tex.rescale_count {
                width >>= 1;
                height >>= 1;
                x /= 2;
                y /= 2;
            }
            data = Cow::Owned(resize_image_data(
                &data,
                old_w as usize,
                old_h as usize,
                width as usize,
                height as usize,
                pixel_size,
            ));
        }

        assert!(
            data.len() >= width as usize * height as usize * pixel_size,
            "texture data too short"
        );
        // SAFETY: the context is current; the slice holds the update.
        unsafe {
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                x,
                y,
                width,
                height,
                format,
                glow::UNSIGNED_BYTE,
                PixelUnpackData::Slice(Some(&data)),
            );
        }
    }

    /// `Cmd_Clear` (GL 3.3): the scissor test is suspended; with a display
    /// cutout the whole drawable is cleared black first and the canvas
    /// cleared through a scissor. The clear color is only set when it
    /// changed; alpha is always 0.
    fn cmd_clear(&mut self, color: &ColorF) {
        let gl = &self.gl;
        let st = &mut self.st;
        let clip_was_enabled = st.last_clip_enable;
        // SAFETY: the context is current.
        unsafe {
            if clip_was_enabled {
                gl.disable(glow::SCISSOR_TEST);
            }
            if st.has_display_cutout {
                gl.clear_color(0.0, 0.0, 0.0, 0.0);
                st.clear_color.r = 0.0;
                st.clear_color.g = 0.0;
                st.clear_color.b = 0.0;
                gl.clear(glow::COLOR_BUFFER_BIT);
                gl.scissor(
                    st.viewport_x,
                    st.viewport_y,
                    st.canvas_width as i32,
                    st.canvas_height as i32,
                );
                gl.enable(glow::SCISSOR_TEST);
            }
            if color.r != st.clear_color.r
                || color.g != st.clear_color.g
                || color.b != st.clear_color.b
            {
                gl.clear_color(color.r, color.g, color.b, 0.0);
                st.clear_color = *color;
            }
            gl.clear(glow::COLOR_BUFFER_BIT);
            if clip_was_enabled {
                gl.enable(glow::SCISSOR_TEST);
            } else if st.has_display_cutout {
                gl.disable(glow::SCISSOR_TEST);
            }
        }
    }

    /// `UploadStreamBufferData`: the vertices of `prim_count` primitives
    /// into the current stream buffer (or the 3D-texture one).
    fn upload_stream_buffer_data(
        &mut self,
        prim_type: PrimitiveType,
        vertices: &[u8],
        vert_size: usize,
        prim_count: u32,
        tex3d: bool,
    ) {
        let count = match prim_type {
            PrimitiveType::Lines => prim_count.wrapping_mul(2),
            PrimitiveType::Triangles => prim_count.wrapping_mul(3),
            PrimitiveType::Quads => prim_count.wrapping_mul(4),
        } as i32;
        let gl = &self.gl;
        let buffer = if tex3d {
            self.st.primitive_draw_buffer_tex3d
        } else {
            self.st.primitive_draw_buffer[self.st.last_stream_buffer]
        };
        let size = vert_size.wrapping_mul(count as usize);
        assert!(vertices.len() >= size, "vertex data too short");
        // SAFETY: the context is current; the slice holds `size` bytes.
        unsafe {
            gl.bind_buffer(glow::ARRAY_BUFFER, buffer);
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, &vertices[..size], glow::STREAM_DRAW);
        }
    }

    /// `Cmd_Render`: streams the vertices and draws them; quads use the quad
    /// index buffer. The stream buffer rotates after every draw.
    fn cmd_render(
        &mut self,
        state: &CmdState,
        prim_type: PrimitiveType,
        prim_count: u32,
        vertices: &[Vertex],
    ) {
        let textured = self.st.is_textured(state);
        let program = if textured {
            &mut self.programs.primitive_textured
        } else {
            &mut self.programs.primitive
        };
        self.st.use_program(&self.gl, &program.program);
        self.st.set_state(&self.gl, state, program, false);
        let bytes: &[u8] = bytemuck_slice(vertices);
        self.upload_stream_buffer_data(prim_type, bytes, size_of::<Vertex>(), prim_count, false);

        let gl = &self.gl;
        let st = &mut self.st;
        let stream = st.last_stream_buffer;
        // SAFETY: the context is current; the draws read GPU buffers only.
        unsafe {
            gl.bind_vertex_array(st.primitive_draw_vertex[stream]);
            match prim_type {
                PrimitiveType::Lines => {
                    gl.draw_arrays(glow::LINES, 0, prim_count.wrapping_mul(2) as i32)
                }
                PrimitiveType::Triangles => {
                    gl.draw_arrays(glow::TRIANGLES, 0, prim_count.wrapping_mul(3) as i32)
                }
                PrimitiveType::Quads => {
                    if st.last_index_buffer_bound[stream] != st.quad_draw_index_buffer {
                        gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, st.quad_draw_index_buffer);
                        st.last_index_buffer_bound[stream] = st.quad_draw_index_buffer;
                    }
                    gl.draw_elements(
                        glow::TRIANGLES,
                        prim_count.wrapping_mul(6) as i32,
                        glow::UNSIGNED_INT,
                        0,
                    );
                }
            }
        }
        st.last_stream_buffer = if stream + 1 >= MAX_STREAM_BUFFER_COUNT {
            0
        } else {
            stream + 1
        };
    }

    /// `Cmd_RenderTex3D`: like `Cmd_Render` with 2D array textures; it has
    /// no triangle case (the original asserts) and does not rotate the
    /// stream buffer.
    fn cmd_render_tex3d(
        &mut self,
        state: &CmdState,
        prim_type: PrimitiveType,
        prim_count: u32,
        vertices: &[VertexTex3DStream],
    ) {
        let textured = self.st.is_textured(state);
        let program = if textured {
            &mut self.programs.primitive_3d_textured
        } else {
            &mut self.programs.primitive_3d
        };
        self.st.use_program(&self.gl, &program.program);
        self.st.set_state(&self.gl, state, program, true);
        let bytes: &[u8] = bytemuck_slice(vertices);
        self.upload_stream_buffer_data(
            prim_type,
            bytes,
            size_of::<VertexTex3DStream>(),
            prim_count,
            true,
        );

        let gl = &self.gl;
        // SAFETY: the context is current; the draws read GPU buffers only.
        unsafe {
            gl.bind_vertex_array(self.st.primitive_draw_vertex_tex3d);
            match prim_type {
                PrimitiveType::Lines => {
                    gl.draw_arrays(glow::LINES, 0, prim_count.wrapping_mul(2) as i32)
                }
                PrimitiveType::Quads => {
                    gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, self.st.quad_draw_index_buffer);
                    gl.draw_elements(
                        glow::TRIANGLES,
                        prim_count.wrapping_mul(6) as i32,
                        glow::UNSIGNED_INT,
                        0,
                    );
                }
                PrimitiveType::Triangles => panic!(
                    "Invalid primitive type: {}",
                    PrimitiveType::Triangles as i32
                ),
            }
        }
    }

    /// `AppendIndices`: grows the quad index buffer to `new_count` indices
    /// by copying the old one into a new buffer; every cached index buffer
    /// binding is forgotten.
    fn append_indices(&mut self, new_count: u32) {
        let gl = &self.gl;
        let st = &mut self.st;
        if new_count <= st.current_indices_in_buffer {
            return;
        }
        let add_count = (new_count - st.current_indices_in_buffer) as usize;
        let first_vertex = (st.current_indices_in_buffer / 6).wrapping_mul(4);
        let indices = quad_indices(first_vertex, add_count);
        const SIZE: usize = size_of::<u32>();
        // SAFETY: the context is current; the slices hold the bytes passed.
        unsafe {
            gl.bind_buffer(glow::COPY_READ_BUFFER, st.quad_draw_index_buffer);
            let new_buffer = gl.create_buffer().ok();
            gl.bind_buffer(BUFFER_INIT_TARGET, new_buffer);
            gl.buffer_data_size(
                BUFFER_INIT_TARGET,
                (new_count as usize * SIZE) as i32,
                glow::STATIC_DRAW,
            );
            gl.copy_buffer_sub_data(
                glow::COPY_READ_BUFFER,
                BUFFER_INIT_TARGET,
                0,
                0,
                (st.current_indices_in_buffer as usize * SIZE) as i32,
            );
            gl.buffer_sub_data_u8_slice(
                BUFFER_INIT_TARGET,
                (st.current_indices_in_buffer as usize * SIZE) as i32,
                bytemuck_u32(&indices[..add_count]),
            );
            gl.bind_buffer(BUFFER_INIT_TARGET, None);
            gl.bind_buffer(glow::COPY_READ_BUFFER, None);
            if let Some(old) = st.quad_draw_index_buffer {
                gl.delete_buffer(old);
            }
            st.quad_draw_index_buffer = new_buffer;
        }
        st.last_index_buffer_bound = [None; MAX_STREAM_BUFFER_COUNT];
        for container in &mut st.buffer_containers {
            container.last_index_buffer_bound = None;
        }
        st.current_indices_in_buffer = new_count;
    }

    fn create_buffer_object(&mut self, index: i32, data: Option<&[u8]>, data_size: usize) {
        let st = &mut self.st;
        if index as usize >= st.buffer_objects.len() {
            st.buffer_objects.resize(index as usize + 1, None);
        }
        let gl = &self.gl;
        // SAFETY: the context is current; the data slice covers `data_size`.
        unsafe {
            let buffer = gl.create_buffer().ok();
            gl.bind_buffer(BUFFER_INIT_TARGET, buffer);
            buffer_data(gl, BUFFER_INIT_TARGET, data, data_size, glow::STATIC_DRAW);
            st.buffer_objects[index as usize] = buffer;
        }
    }

    /// Enables and points the attributes of a buffer container at its vertex
    /// buffer (the shared loop of create and update).
    fn set_container_attributes(
        &mut self,
        index: usize,
        stride: i32,
        binding: i32,
        attributes: &[BufferAttribute],
    ) {
        let gl = &self.gl;
        let st = &mut self.st;
        // SAFETY: the context is current; offsets are into the bound buffer.
        unsafe {
            for (i, attr) in attributes.iter().enumerate() {
                gl.enable_vertex_attrib_array(i as u32);
                gl.bind_buffer(glow::ARRAY_BUFFER, st.buffer_objects[binding as usize]);
                match attr.func_type {
                    0 => gl.vertex_attrib_pointer_f32(
                        i as u32,
                        attr.data_type_count,
                        attr.ty,
                        attr.normalized,
                        stride,
                        attr.offset as i32,
                    ),
                    1 => gl.vertex_attrib_pointer_i32(
                        i as u32,
                        attr.data_type_count,
                        attr.ty,
                        stride,
                        attr.offset as i32,
                    ),
                    _ => {}
                }
                st.buffer_containers[index].attributes.push(*attr);
            }
        }
        let container = &mut st.buffer_containers[index];
        container.vert_buffer_binding_index = binding;
        container.stride = stride;
    }

    fn create_buffer_container(
        &mut self,
        index: i32,
        stride: i32,
        binding: i32,
        attributes: &[BufferAttribute],
    ) {
        let st = &mut self.st;
        let index = index as usize;
        if index >= st.buffer_containers.len() {
            st.buffer_containers
                .resize(index + 1, BufferContainer::default());
        }
        let container = &mut st.buffer_containers[index];
        // SAFETY: the context is current.
        unsafe {
            container.vert_array = self.gl.create_vertex_array().ok();
            self.gl.bind_vertex_array(container.vert_array);
        }
        container.last_index_buffer_bound = None;
        self.set_container_attributes(index, stride, binding, attributes);
    }

    fn update_buffer_container(
        &mut self,
        index: i32,
        stride: i32,
        binding: i32,
        attributes: &[BufferAttribute],
    ) {
        let index = index as usize;
        let container = &mut self.st.buffer_containers[index];
        // SAFETY: the context is current.
        unsafe {
            self.gl.bind_vertex_array(container.vert_array);
            // disable all old attributes
            for i in 0..container.attributes.len() {
                self.gl.disable_vertex_attrib_array(i as u32);
            }
        }
        container.attributes.clear();
        self.set_container_attributes(index, stride, binding, attributes);
    }

    #[allow(clippy::too_many_arguments)]
    fn render_border_tile(
        &mut self,
        state: &CmdState,
        color: &ColorF,
        indices_offset: usize,
        draw_num: u32,
        container: i32,
        offset: Vec2,
        scale: Vec2,
    ) {
        if !self.st.has_container(container) {
            return;
        }
        let program = if self.st.is_textured(state) {
            &mut self.programs.border_tile_textured
        } else {
            &mut self.programs.border_tile
        };
        let gl = &self.gl;
        self.st.use_program(gl, &program.tw.program);
        self.st.set_state(gl, state, &mut program.tw, true);
        set_uniform_vec4(gl, &program.loc_color, &color_floats(color));
        set_uniform_vec2(gl, &program.loc_offset, &[offset.x, offset.y]);
        set_uniform_vec2(gl, &program.loc_scale, &[scale.x, scale.y]);
        self.st.bind_container(gl, container);
        // SAFETY: the context is current; the draw reads GPU buffers only.
        unsafe {
            gl.draw_elements(
                glow::TRIANGLES,
                draw_num.wrapping_mul(6) as i32,
                glow::UNSIGNED_INT,
                indices_offset as i32,
            )
        };
    }

    fn render_tile_layer(
        &mut self,
        state: &CmdState,
        color: &ColorF,
        indices_offsets: &[usize],
        draw_count: &[u32],
        indices_draw_num: i32,
        container: i32,
    ) {
        if !self.st.has_container(container) {
            return;
        }
        if indices_draw_num == 0 {
            return; // nothing to draw
        }
        let program = if self.st.is_textured(state) {
            &mut self.programs.tile_textured
        } else {
            &mut self.programs.tile
        };
        let gl = &self.gl;
        self.st.use_program(gl, &program.tw.program);
        self.st.set_state(gl, state, &mut program.tw, true);
        set_uniform_vec4(gl, &program.loc_color, &color_floats(color));
        self.st.bind_container(gl, container);
        for i in 0..indices_draw_num.max(0) as usize {
            // SAFETY: the context is current; the draw reads GPU buffers only.
            unsafe {
                gl.draw_elements(
                    glow::TRIANGLES,
                    draw_count[i] as i32,
                    glow::UNSIGNED_INT,
                    indices_offsets[i] as i32,
                );
            }
        }
    }

    fn render_quad_layer(
        &mut self,
        grouped: bool,
        state: &CmdState,
        container: i32,
        quad_info: &[renet_graphics::QuadRenderInfo],
        quad_num: usize,
        quad_offset: i32,
    ) {
        if !self.st.has_container(container) {
            return;
        }
        if quad_num == 0 {
            return; // nothing to draw
        }
        let textured = self.st.is_textured(state);
        let p = &mut self.programs;
        let program: &mut QuadProgram = match (grouped, textured) {
            (true, true) => &mut p.quad_textured_grouped,
            (true, false) => &mut p.quad_grouped,
            (false, true) => &mut p.quad_textured,
            (false, false) => &mut p.quad,
        };
        let gl = &self.gl;
        self.st.use_program(gl, &program.tw.program);
        self.st.set_state(gl, state, &mut program.tw, false);
        self.st.bind_container(gl, container);

        let mut quads_left = quad_num as i32;
        let mut offset: usize = 0;
        // an actual offset in the buffer, not into the command's quads
        let offset_extra = quad_offset as isize as usize;

        if !grouped {
            let max = self.st.max_quads_at_once;
            let mut colors = Vec::with_capacity(MAX_QUADS_POSSIBLE as usize * 4);
            let mut offsets = Vec::with_capacity(MAX_QUADS_POSSIBLE as usize * 2);
            let mut rotations = Vec::with_capacity(MAX_QUADS_POSSIBLE as usize);
            while quads_left > 0 {
                let count = quads_left.min(max);
                colors.clear();
                offsets.clear();
                rotations.clear();
                for info in &quad_info[offset..offset + count as usize] {
                    colors.extend_from_slice(&color_floats(&info.color));
                    offsets.extend_from_slice(&[info.offsets.x, info.offsets.y]);
                    rotations.push(info.rotation);
                }
                set_uniform_vec4(gl, &program.loc_colors, &colors);
                set_uniform_vec2(gl, &program.loc_offsets, &offsets);
                set_uniform_floats(gl, &program.loc_rotations, &rotations);
                let first = offset.wrapping_add(offset_extra);
                set_uniform_i32(gl, &program.loc_quad_offset, first as i32);
                // SAFETY: the context is current; the draw reads GPU buffers only.
                unsafe {
                    gl.draw_elements(
                        glow::TRIANGLES,
                        count.wrapping_mul(6),
                        glow::UNSIGNED_INT,
                        first.wrapping_mul(6 * size_of::<u32>()) as i32,
                    );
                }
                quads_left -= count;
                offset += count as usize;
            }
        } else {
            let info = &quad_info[0];
            set_uniform_vec4(gl, &program.loc_colors, &color_floats(&info.color));
            set_uniform_vec2(gl, &program.loc_offsets, &[info.offsets.x, info.offsets.y]);
            set_uniform_floats(gl, &program.loc_rotations, &[info.rotation]);
            // SAFETY: the context is current; the draw reads GPU buffers only.
            unsafe {
                gl.draw_elements(
                    glow::TRIANGLES,
                    quads_left.wrapping_mul(6),
                    glow::UNSIGNED_INT,
                    offset
                        .wrapping_add(offset_extra)
                        .wrapping_mul(6 * size_of::<u32>()) as i32,
                );
            }
        }
    }

    /// `RenderText`: binds the glyph texture to unit 0 and the outline to
    /// unit 1, then draws with the text program.
    #[allow(clippy::too_many_arguments)]
    fn render_text(
        &mut self,
        state: &CmdState,
        draw_num: i32,
        text_texture: usize,
        outline_texture: usize,
        texture_size: i32,
        text_color: &ColorF,
        outline_color: &ColorF,
    ) {
        if draw_num == 0 {
            return; // nothing to draw
        }
        let gl = &self.gl;
        let program = &mut self.programs.text;
        self.st.use_program(gl, &program.tw.program);

        let (slot_text, slot_outline) = (0, 1);
        let text = &self.st.textures[text_texture];
        let outline = &self.st.textures[outline_texture];
        // SAFETY: the context is current.
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, text.tex);
            gl.bind_sampler(slot_text as u32, text.sampler);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, outline.tex);
            gl.bind_sampler(slot_outline as u32, outline.sampler);
            gl.active_texture(glow::TEXTURE0);
        }

        if program.last_text_sampler != slot_text {
            set_uniform_i32(gl, &program.loc_text_sampler, slot_text);
            program.last_text_sampler = slot_text;
        }
        if program.last_text_outline_sampler != slot_outline {
            set_uniform_i32(gl, &program.loc_text_outline_sampler, slot_outline);
            program.last_text_outline_sampler = slot_outline;
        }

        self.st.set_state(gl, state, &mut program.tw, false);

        if program.last_texture_size != texture_size {
            set_uniform_f32(gl, &program.loc_texture_size, texture_size as f32);
            program.last_texture_size = texture_size;
        }
        if program.last_outline_color != *outline_color {
            set_uniform_vec4(gl, &program.loc_outline_color, &color_floats(outline_color));
            program.last_outline_color = *outline_color;
        }
        if program.last_color != *text_color {
            set_uniform_vec4(gl, &program.loc_color, &color_floats(text_color));
            program.last_color = *text_color;
        }
        // SAFETY: the context is current; the draw reads GPU buffers only.
        unsafe { gl.draw_elements(glow::TRIANGLES, draw_num, glow::UNSIGNED_INT, 0) };
    }

    fn render_quad_container(
        &mut self,
        state: &CmdState,
        container: i32,
        draw_num: u32,
        offset: usize,
    ) {
        if draw_num == 0 {
            return; // nothing to draw
        }
        if self.st.bind_container(&self.gl, container).is_none() {
            return;
        }
        let program = if self.st.is_textured(state) {
            &mut self.programs.primitive_textured
        } else {
            &mut self.programs.primitive
        };
        let gl = &self.gl;
        self.st.use_program(gl, &program.program);
        self.st.set_state(gl, state, program, false);
        // SAFETY: the context is current; the draw reads GPU buffers only.
        unsafe {
            gl.draw_elements(
                glow::TRIANGLES,
                draw_num as i32,
                glow::UNSIGNED_INT,
                offset as i32,
            )
        };
    }

    #[allow(clippy::too_many_arguments)]
    fn render_quad_container_ex(
        &mut self,
        state: &CmdState,
        container: i32,
        rotation: f32,
        center: Vec2,
        vertex_color: &ColorF,
        draw_num: u32,
        offset: usize,
    ) {
        if draw_num == 0 {
            return; // nothing to draw
        }
        if self.st.bind_container(&self.gl, container).is_none() {
            return;
        }
        let p = &mut self.programs;
        let program: &mut PrimExProgram = match (self.st.is_textured(state), rotation != 0.0) {
            (true, true) => &mut p.primex_textured,
            (true, false) => &mut p.primex_textured_rotationless,
            (false, true) => &mut p.primex,
            (false, false) => &mut p.primex_rotationless,
        };
        let gl = &self.gl;
        self.st.use_program(gl, &program.tw.program);
        self.st.set_state(gl, state, &mut program.tw, false);

        if rotation != 0.0 && program.last_center != center {
            set_uniform_vec2(gl, &program.loc_center, &[center.x, center.y]);
            program.last_center = center;
        }
        if program.last_rotation != rotation {
            set_uniform_f32(gl, &program.loc_rotation, rotation);
            program.last_rotation = rotation;
        }
        if program.last_vertices_color != *vertex_color {
            set_uniform_vec4(gl, &program.loc_vertices_color, &color_floats(vertex_color));
            program.last_vertices_color = *vertex_color;
        }
        // SAFETY: the context is current; the draw reads GPU buffers only.
        unsafe {
            gl.draw_elements(
                glow::TRIANGLES,
                draw_num as i32,
                glow::UNSIGNED_INT,
                offset as i32,
            )
        };
    }

    #[allow(clippy::too_many_arguments)]
    fn render_sprite_multiple(
        &mut self,
        state: &CmdState,
        container: i32,
        render_info: &[renet_graphics::RenderSpriteInfo],
        center: Vec2,
        vertex_color: &ColorF,
        draw_num: u32,
        draw_count: u32,
        offset: usize,
    ) {
        if draw_num == 0 || draw_count == 0 {
            return; // nothing to draw
        }
        if self.st.bind_container(&self.gl, container).is_none() {
            return;
        }
        let gl = &self.gl;
        let program = &mut self.programs.sprite_multiple;
        self.st.use_program(gl, &program.tw.program);
        self.st.set_state(gl, state, &mut program.tw, false);

        if program.last_center != center {
            set_uniform_vec2(gl, &program.loc_center, &[center.x, center.y]);
            program.last_center = center;
        }
        if program.last_vertices_color != *vertex_color {
            set_uniform_vec4(gl, &program.loc_vertices_color, &color_floats(vertex_color));
            program.last_vertices_color = *vertex_color;
        }

        // 4 for the center (always a vec4) and 16 for the matrix, 4 for the
        // sampler and the vertex color
        const RSP_COUNT: i32 = 256 - 4 - 16 - 8;
        let floats: &[f32] = bytemuck_slice(render_info);
        let mut left = draw_count as i32;
        let mut render_offset = 0usize;
        while left > 0 {
            let uniform_count = left.min(RSP_COUNT);
            let start = render_offset * 4;
            set_uniform_vec4(
                gl,
                &program.loc_rsp,
                &floats[start..start + uniform_count as usize * 4],
            );
            // SAFETY: the context is current; the draw reads GPU buffers only.
            unsafe {
                gl.draw_elements_instanced(
                    glow::TRIANGLES,
                    draw_num as i32,
                    glow::UNSIGNED_INT,
                    offset as i32,
                    uniform_count,
                );
            }
            render_offset += RSP_COUNT as usize;
            left -= RSP_COUNT;
        }
    }

    /// `Cmd_ReadPixel`: the color at a position relative to the top left of
    /// the viewport.
    fn read_pixel(&mut self, x: i32, y: i32) -> ColorRgba {
        let gl = &self.gl;
        let mut viewport = [0i32; 4];
        let mut pixel = [0u8; 3];
        // SAFETY: the context is current; `pixel` holds one RGB pixel at
        // pack alignment 1.
        unsafe {
            gl.get_parameter_i32_slice(glow::VIEWPORT, &mut viewport);
            let alignment = gl.get_parameter_i32(glow::PACK_ALIGNMENT);
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
            gl.read_pixels(
                viewport[0].wrapping_add(x),
                viewport[1]
                    .wrapping_add(viewport[3])
                    .wrapping_sub(1)
                    .wrapping_sub(y),
                1,
                1,
                glow::RGB,
                glow::UNSIGNED_BYTE,
                PixelPackData::Slice(Some(&mut pixel)),
            );
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, alignment);
        }
        ColorRgba::new(
            f32::from(pixel[0]) / 255.0,
            f32::from(pixel[1]) / 255.0,
            f32::from(pixel[2]) / 255.0,
            1.0,
        )
    }

    /// `Cmd_Screenshot`: the viewport as RGBA, top row first, alpha 255.
    fn screenshot(&mut self) -> ImageInfo {
        let gl = &self.gl;
        let mut viewport = [0i32; 4];
        // SAFETY: the context is current.
        unsafe { gl.get_parameter_i32_slice(glow::VIEWPORT, &mut viewport) };
        let (w, h) = (viewport[2], viewport[3]);
        let mut image = ImageInfo::new(w as usize, h as usize, ImageFormat::Rgba);
        let row = w as usize * 4;
        // SAFETY: the context is current; the image holds w*h RGBA pixels at
        // pack alignment 1.
        unsafe {
            let alignment = gl.get_parameter_i32(glow::PACK_ALIGNMENT);
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
            gl.read_pixels(
                viewport[0],
                viewport[1],
                w,
                h,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                PixelPackData::Slice(Some(&mut image.data)),
            );
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, alignment);
        }
        // flip (GL starts at the bottom left); with an odd height the middle
        // row is flipped with itself, which still forces its alpha to 255
        let data = &mut image.data;
        for y in 0..(h as usize).div_ceil(2) {
            let other = h as usize - y - 1;
            if other != y {
                let (top, bottom) = data.split_at_mut(other * row);
                top[y * row..(y + 1) * row].swap_with_slice(&mut bottom[..row]);
            }
            for x in 0..w as usize {
                data[y * row + x * 4 + 3] = 255;
                data[other * row + x * 4 + 3] = 255;
            }
        }
        image
    }

    /// `Cmd_Update_Viewport`: the viewport is given from the top left, GL
    /// places it from the bottom left.
    #[allow(clippy::too_many_arguments)]
    fn update_viewport(
        &mut self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        drawable_width: i32,
        drawable_height: i32,
        by_resize: bool,
    ) {
        let st = &mut self.st;
        st.viewport_x = x;
        st.viewport_y = drawable_height.wrapping_sub(y).wrapping_sub(height);
        if by_resize {
            st.canvas_width = width as u32;
            st.canvas_height = height as u32;
            st.has_display_cutout = width != drawable_width;
        }
        // SAFETY: the context is current.
        unsafe {
            self.gl
                .viewport(st.viewport_x, st.viewport_y, width, height)
        };
    }

    /// `GetPresentedImageData`: the presented canvas, read from the front
    /// buffer (which stays the read buffer afterwards). `None` before the
    /// canvas size is known.
    pub fn presented_image_data(&mut self) -> Option<PresentedImage> {
        let st = &self.st;
        if st.canvas_width == 0 || st.canvas_height == 0 {
            return None;
        }
        let (w, h) = (st.canvas_width, st.canvas_height);
        let row = w as usize * 4;
        let mut data = vec![0u8; w as usize * (h as usize + 1) * 4]; // +1 row for flipping
        let gl = &self.gl;
        // SAFETY: the context is current; `data` holds w*h RGBA pixels at
        // pack alignment 1.
        unsafe {
            gl.read_buffer(glow::FRONT);
            let alignment = gl.get_parameter_i32(glow::PACK_ALIGNMENT);
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
            gl.read_pixels(
                st.viewport_x,
                st.viewport_y,
                w as i32,
                h as i32,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                PixelPackData::Slice(Some(&mut data[..row * h as usize])),
            );
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, alignment);
        }
        let temp = h as usize * row;
        for y in 0..(h / 2) as usize {
            let other = h as usize - y - 1;
            data.copy_within(y * row..(y + 1) * row, temp);
            data.copy_within(other * row..(other + 1) * row, y * row);
            data.copy_within(temp..temp + row, other * row);
        }
        Some(PresentedImage {
            width: w,
            height: h,
            format: ImageFormat::Rgba,
            data,
        })
    }
}

/// `InitPrimExProgram`.
fn init_primex_program(
    gl: &Gl,
    st: &mut FragmentState,
    prog: &mut PrimExProgram,
    compiler: &mut GlslCompiler,
    storage: &dyn Storage,
    textured: bool,
    rotationless: bool,
) {
    if textured {
        compiler.add_define("TW_TEXTURED", "");
    }
    if rotationless {
        compiler.add_define("TW_ROTATIONLESS", "");
    }
    let vs = Shader::load(
        gl,
        compiler,
        storage,
        "shader/primex.vert",
        glow::VERTEX_SHADER,
    );
    let fs = Shader::load(
        gl,
        compiler,
        storage,
        "shader/primex.frag",
        glow::FRAGMENT_SHADER,
    );
    if textured || rotationless {
        compiler.clear_defines();
    }
    link_pair(gl, &mut prog.tw.program, &vs, &fs);
    st.use_program(gl, &prog.tw.program);
    prog.tw.loc_pos = prog.tw.program.uniform_loc(gl, "gPos");
    prog.tw.loc_texture_sampler = prog.tw.program.uniform_loc(gl, "gTextureSampler");
    prog.loc_rotation = prog.tw.program.uniform_loc(gl, "gRotation");
    prog.loc_center = prog.tw.program.uniform_loc(gl, "gCenter");
    prog.loc_vertices_color = prog.tw.program.uniform_loc(gl, "gVerticesColor");
    if !rotationless {
        set_uniform_f32(gl, &prog.loc_rotation, 0.0);
        set_uniform_vec2(gl, &prog.loc_center, &[0.0, 0.0]);
    }
}

/// `CreateProgram`, `AddShader` ×2, `LinkProgram`.
fn link_pair(gl: &Gl, program: &mut GlslProgram, vs: &Shader<'_>, fs: &Shader<'_>) {
    program.create(gl);
    program.add_shader(gl, vs);
    program.add_shader(gl, fs);
    program.link(gl);
}

/// `glBufferData` with the command's data, or uninitialized storage.
///
/// # Safety
/// The context must be current.
unsafe fn buffer_data(gl: &Gl, target: u32, data: Option<&[u8]>, size: usize, usage: u32) {
    // SAFETY: the caller's; the slice passed holds exactly `size` bytes.
    unsafe {
        match data {
            Some(data) => {
                assert!(data.len() >= size, "buffer data too short");
                gl.buffer_data_u8_slice(target, &data[..size], usage);
            }
            None => gl.buffer_data_size(target, size as i32, usage),
        }
    }
}

/// Quad indices (0,1,2, 0,2,3 per quad) starting at vertex `first_vertex`,
/// rounded up to whole quads.
fn quad_indices(first_vertex: u32, count: usize) -> Vec<u32> {
    let mut indices = Vec::with_capacity(count.div_ceil(6) * 6);
    let mut q = first_vertex;
    while indices.len() < count {
        indices.extend_from_slice(&[
            q,
            q.wrapping_add(1),
            q.wrapping_add(2),
            q,
            q.wrapping_add(2),
            q.wrapping_add(3),
        ]);
        q = q.wrapping_add(4);
    }
    indices
}

fn bytemuck_u32(v: &[u32]) -> &[u8] {
    bytemuck::cast_slice(v)
}

fn bytemuck_slice<T: bytemuck::Pod, U: bytemuck::Pod>(v: &[T]) -> &[U] {
    bytemuck::cast_slice(v)
}

/// The GL debug message callback (`GfxOpenGLMessageCallback`).
fn debug_message(_source: u32, ty: u32, _id: u32, severity: u32, msg: &str) {
    let name = match ty {
        glow::DEBUG_TYPE_ERROR => "ERROR",
        glow::DEBUG_TYPE_DEPRECATED_BEHAVIOR => "DEPRECATED BEHAVIOR",
        glow::DEBUG_TYPE_UNDEFINED_BEHAVIOR => "UNDEFINED BEHAVIOR",
        glow::DEBUG_TYPE_PORTABILITY => "PORTABILITY",
        glow::DEBUG_TYPE_PERFORMANCE => "PERFORMANCE",
        glow::DEBUG_TYPE_OTHER => "OTHER",
        glow::DEBUG_TYPE_MARKER => "MARKER",
        glow::DEBUG_TYPE_PUSH_GROUP => "PUSH_GROUP",
        glow::DEBUG_TYPE_POP_GROUP => "POP_GROUP",
        _ => "UNKNOWN",
    };
    let (level, importance) = match severity {
        glow::DEBUG_SEVERITY_HIGH => (log::Level::Error, "high"),
        glow::DEBUG_SEVERITY_MEDIUM => (log::Level::Warn, "medium"),
        glow::DEBUG_SEVERITY_LOW => (log::Level::Info, "low"),
        glow::DEBUG_SEVERITY_NOTIFICATION => (log::Level::Debug, "notification"),
        other => panic!("Severity invalid: {other}"),
    };
    log::log!(target: "gfx/opengl", level, "[{name}] (importance: {importance}) {msg}");
}
