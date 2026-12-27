//! Shader objects and programs: `CGLSL` (`opengl/opengl_sl.cpp`, the GL
//! part), `CGLSLProgram` and the program kinds with their cached uniform
//! state (`opengl/opengl_sl_program.{h,cpp}`).
//!
//! Every function here calls into GL and requires the context that `gl` was
//! loaded for to be current (the invariant of [`crate::Gl3Processor`]).

use glow::HasContext;
use renet_graphics::Storage;
use renet_graphics::Vec2;
use renet_graphics::command::ColorF;

use crate::glsl::{GlslCompiler, ShaderType};

type Gl = glow::Context;
pub(crate) type Location = Option<glow::NativeUniformLocation>;

/// `IStorage::TYPE_ALL`.
const STORAGE_TYPE_ALL: i32 = -1;

/// `CGLSL`: a compiled shader object, deleted when dropped (the C++ objects
/// are block-local and deleted by their destructor).
pub(crate) struct Shader<'a> {
    gl: &'a Gl,
    id: Option<glow::NativeShader>,
}

impl<'a> Shader<'a> {
    /// `LoadShader`: reads `file` from `storage`, preprocesses it with
    /// `compiler` and compiles it. The shader is not loaded (and nothing is
    /// passed to GL) if the file cannot be read; a failed compilation is
    /// logged and leaves it not loaded.
    pub(crate) fn load(
        gl: &'a Gl,
        compiler: &GlslCompiler,
        storage: &dyn Storage,
        file: &str,
        ty: u32,
    ) -> Self {
        let Some(mut reader) = storage.open_read(file, STORAGE_TYPE_ALL) else {
            return Shader { gl, id: None };
        };
        let mut data = Vec::new();
        if reader.read_to_end(&mut data).is_err() {
            return Shader { gl, id: None };
        }
        Self::from_bytes(gl, compiler, file, &data, ty)
    }

    /// Preprocesses in-memory GLSL bytes and compiles the shader.
    pub(crate) fn from_bytes(
        gl: &'a Gl,
        compiler: &GlslCompiler,
        file: &str,
        data: &[u8],
        ty: u32,
    ) -> Self {
        let mut shader = Shader { gl, id: None };
        let shader_type = if ty == glow::FRAGMENT_SHADER {
            ShaderType::Fragment
        } else {
            ShaderType::Vertex
        };
        let Some(lines) = compiler.shader_lines(data, shader_type) else {
            return shader;
        };
        let source = lines.concat();

        // SAFETY: the context is current; glow passes `source` with its length.
        unsafe {
            let Ok(id) = gl.create_shader(ty) else {
                log::error!(target: "gfx/opengl/shader", "Failed to compile shader file '{file}'. The compiler did not return an error.");
                return shader;
            };
            gl.shader_source(id, &source);
            gl.compile_shader(id);
            if !gl.get_shader_compile_status(id) {
                let log = gl.get_shader_info_log(id);
                if log.is_empty() {
                    log::error!(target: "gfx/opengl/shader", "Failed to compile shader file '{file}'. The compiler did not return an error.");
                } else {
                    let log = log.strip_suffix('\n').unwrap_or(&log);
                    log::error!(target: "gfx/opengl/shader", "Failed to compile shader file '{file}'. The compiler returned:\n{log}");
                }
                gl.delete_shader(id);
                return shader;
            }
            shader.id = Some(id);
        }
        shader
    }
}

impl Drop for Shader<'_> {
    /// `~CGLSL` → `DeleteShader`.
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            // SAFETY: the context is current.
            unsafe { self.gl.delete_shader(id) };
        }
    }
}

/// `CGLSLProgram`.
#[derive(Debug, Default)]
pub(crate) struct GlslProgram {
    id: Option<glow::NativeProgram>,
    linked: bool,
    /// The shaders attached by `add_shader`, in order: what
    /// `glGetAttachedShaders` reports, which glow does not wrap.
    attached: Vec<glow::NativeShader>,
}

impl GlslProgram {
    /// `CreateProgram`.
    pub(crate) fn create(&mut self, gl: &Gl) {
        // SAFETY: the context is current. A failed glCreateProgram is name 0.
        self.id = unsafe { gl.create_program().ok() };
    }

    /// `DeleteProgram`: only a linked program is deleted.
    pub(crate) fn delete(&mut self, gl: &Gl) {
        if !self.linked {
            return;
        }
        self.linked = false;
        if let Some(id) = self.id {
            // SAFETY: the context is current.
            unsafe { gl.delete_program(id) };
        }
    }

    /// `AddShader`.
    pub(crate) fn add_shader(&mut self, gl: &Gl, shader: &Shader<'_>) -> bool {
        match (self.id, shader.id) {
            (Some(program), Some(id)) => {
                // SAFETY: the context is current.
                unsafe { gl.attach_shader(program, id) };
                if !self.attached.contains(&id) {
                    self.attached.push(id);
                }
                true
            }
            (None, Some(_)) => true,
            _ => false,
        }
    }

    /// `LinkProgram`: links, logs a failure and detaches every shader.
    pub(crate) fn link(&mut self, gl: &Gl) -> bool {
        let Some(id) = self.id else {
            self.linked = false;
            return false;
        };
        // SAFETY: the context is current.
        unsafe {
            gl.link_program(id);
            self.linked = gl.get_program_link_status(id);
            if !self.linked {
                let log = gl.get_program_info_log(id);
                let name = id.0.get();
                if log.is_empty() {
                    log::error!(target: "gfx/opengl/shader", "Failed to link shader program '{name}'. The linker did not return an error.");
                } else {
                    let log = log.strip_suffix('\n').unwrap_or(&log);
                    log::error!(target: "gfx/opengl/shader", "Failed to link shader program '{name}'. The linker returned:\n{log}");
                }
            }
            // `DetachAllShaders`
            for shader in self.attached.drain(..) {
                gl.detach_shader(id, shader);
            }
        }
        self.linked
    }

    /// `UseProgram`: only a linked program is used.
    pub(crate) fn use_program(&self, gl: &Gl) {
        if self.linked {
            // SAFETY: the context is current.
            unsafe { gl.use_program(self.id) };
        }
    }

    /// `GetProgramId` (0 for none).
    pub(crate) fn program_id(&self) -> u32 {
        self.id.map_or(0, |id| id.0.get())
    }

    /// `GetUniformLoc`.
    pub(crate) fn uniform_loc(&self, gl: &Gl, name: &str) -> Location {
        // SAFETY: the context is current.
        self.id
            .and_then(|id| unsafe { gl.get_uniform_location(id, name) })
    }
}

/// `SetUniformVec2(Loc, Count, pValues)`: `values` holds `Count` vec2s.
pub(crate) fn set_uniform_vec2(gl: &Gl, loc: &Location, values: &[f32]) {
    // SAFETY: the context is current; glow passes the slice with its length.
    unsafe { gl.uniform_2_f32_slice(loc.as_ref(), values) };
}

/// `SetUniformVec4(Loc, Count, pValues)`: `values` holds `Count` vec4s.
pub(crate) fn set_uniform_vec4(gl: &Gl, loc: &Location, values: &[f32]) {
    // SAFETY: as above.
    unsafe { gl.uniform_4_f32_slice(loc.as_ref(), values) };
}

/// `SetUniform(Loc, Count, const float *)`.
pub(crate) fn set_uniform_floats(gl: &Gl, loc: &Location, values: &[f32]) {
    // SAFETY: as above.
    unsafe { gl.uniform_1_f32_slice(loc.as_ref(), values) };
}

/// `SetUniform(Loc, int)`.
pub(crate) fn set_uniform_i32(gl: &Gl, loc: &Location, value: i32) {
    // SAFETY: the context is current.
    unsafe { gl.uniform_1_i32(loc.as_ref(), value) };
}

/// `SetUniform(Loc, float)`.
pub(crate) fn set_uniform_f32(gl: &Gl, loc: &Location, value: f32) {
    // SAFETY: the context is current.
    unsafe { gl.uniform_1_f32(loc.as_ref(), value) };
}

pub(crate) fn color_floats(c: &ColorF) -> [f32; 4] {
    [c.r, c.g, c.b, c.a]
}

const NO_COLOR: ColorF = ColorF {
    r: -1.0,
    g: -1.0,
    b: -1.0,
    a: -1.0,
};

/// `CGLSLTWProgram`: a program with the screen projection (`gPos`) and one
/// texture sampler, plus the uniform values last set.
#[derive(Debug)]
pub(crate) struct TwProgram {
    pub(crate) program: GlslProgram,
    pub(crate) loc_pos: Location,
    pub(crate) loc_texture_sampler: Location,
    pub(crate) last_texture_sampler: i32,
    pub(crate) last_screen_tl: Vec2,
    pub(crate) last_screen_br: Vec2,
}

impl Default for TwProgram {
    fn default() -> Self {
        TwProgram {
            program: GlslProgram::default(),
            loc_pos: None,
            loc_texture_sampler: None,
            last_texture_sampler: -1,
            last_screen_tl: Vec2::new(-1.0, -1.0),
            last_screen_br: Vec2::new(-1.0, -1.0),
        }
    }
}

/// `CGLSLTextProgram`.
#[derive(Debug)]
pub(crate) struct TextProgram {
    pub(crate) tw: TwProgram,
    pub(crate) loc_color: Location,
    pub(crate) loc_outline_color: Location,
    pub(crate) loc_text_sampler: Location,
    pub(crate) loc_text_outline_sampler: Location,
    pub(crate) loc_texture_size: Location,
    pub(crate) last_color: ColorF,
    pub(crate) last_outline_color: ColorF,
    pub(crate) last_text_sampler: i32,
    pub(crate) last_text_outline_sampler: i32,
    pub(crate) last_texture_size: i32,
}

impl Default for TextProgram {
    fn default() -> Self {
        TextProgram {
            tw: TwProgram::default(),
            loc_color: None,
            loc_outline_color: None,
            loc_text_sampler: None,
            loc_text_outline_sampler: None,
            loc_texture_size: None,
            last_color: NO_COLOR,
            last_outline_color: NO_COLOR,
            last_text_sampler: -1,
            last_text_outline_sampler: -1,
            last_texture_size: -1,
        }
    }
}

/// `CGLSLPrimitiveExProgram`.
#[derive(Debug)]
pub(crate) struct PrimExProgram {
    pub(crate) tw: TwProgram,
    pub(crate) loc_rotation: Location,
    pub(crate) loc_center: Location,
    pub(crate) loc_vertices_color: Location,
    pub(crate) last_rotation: f32,
    pub(crate) last_center: Vec2,
    pub(crate) last_vertices_color: ColorF,
}

impl Default for PrimExProgram {
    fn default() -> Self {
        PrimExProgram {
            tw: TwProgram::default(),
            loc_rotation: None,
            loc_center: None,
            loc_vertices_color: None,
            last_rotation: 0.0,
            last_center: Vec2::new(0.0, 0.0),
            last_vertices_color: NO_COLOR,
        }
    }
}

/// `CGLSLSpriteMultipleProgram`.
#[derive(Debug)]
pub(crate) struct SpriteMultipleProgram {
    pub(crate) tw: TwProgram,
    pub(crate) loc_rsp: Location,
    pub(crate) loc_center: Location,
    pub(crate) loc_vertices_color: Location,
    pub(crate) last_center: Vec2,
    pub(crate) last_vertices_color: ColorF,
}

impl Default for SpriteMultipleProgram {
    fn default() -> Self {
        SpriteMultipleProgram {
            tw: TwProgram::default(),
            loc_rsp: None,
            loc_center: None,
            loc_vertices_color: None,
            last_center: Vec2::new(0.0, 0.0),
            last_vertices_color: NO_COLOR,
        }
    }
}

/// `CGLSLQuadProgram`.
#[derive(Debug, Default)]
pub(crate) struct QuadProgram {
    pub(crate) tw: TwProgram,
    pub(crate) loc_colors: Location,
    pub(crate) loc_offsets: Location,
    pub(crate) loc_rotations: Location,
    pub(crate) loc_quad_offset: Location,
}

/// `CGLSLTileProgram` (the locations the GL 3.3 backend uses).
#[derive(Debug, Default)]
pub(crate) struct TileProgram {
    pub(crate) tw: TwProgram,
    pub(crate) loc_color: Location,
    pub(crate) loc_offset: Location,
    pub(crate) loc_scale: Location,
}

#[derive(Debug, Default)]
pub(crate) struct ColorLutProgram {
    pub(crate) tw: TwProgram,
    pub(crate) loc_lut_sampler: Location,
    pub(crate) loc_lut_enabled: Location,
    pub(crate) loc_wave_count: Location,
    pub(crate) loc_wave_aspect: Location,
    pub(crate) loc_waves: [Location; 4],
}

/// The programs of `CCommandProcessorFragment_OpenGL3_3` (and the ones it
/// inherits from `CCommandProcessorFragment_OpenGL2`).
#[derive(Debug, Default)]
pub(crate) struct Programs {
    pub(crate) primitive: TwProgram,
    pub(crate) primitive_textured: TwProgram,
    pub(crate) color_lut: ColorLutProgram,
    pub(crate) tile: TileProgram,
    pub(crate) tile_textured: TileProgram,
    pub(crate) primitive_3d: TwProgram,
    pub(crate) primitive_3d_textured: TwProgram,
    pub(crate) border_tile: TileProgram,
    pub(crate) border_tile_textured: TileProgram,
    pub(crate) quad: QuadProgram,
    pub(crate) quad_textured: QuadProgram,
    pub(crate) quad_grouped: QuadProgram,
    pub(crate) quad_textured_grouped: QuadProgram,
    pub(crate) text: TextProgram,
    pub(crate) primex: PrimExProgram,
    pub(crate) primex_textured: PrimExProgram,
    pub(crate) primex_rotationless: PrimExProgram,
    pub(crate) primex_textured_rotationless: PrimExProgram,
    pub(crate) sprite_multiple: SpriteMultipleProgram,
}

impl Programs {
    /// `Cmd_Shutdown`'s `DeleteProgram` calls, in their order.
    pub(crate) fn delete_all(&mut self, gl: &Gl) {
        for program in [
            &mut self.primitive.program,
            &mut self.primitive_textured.program,
            &mut self.color_lut.tw.program,
            &mut self.border_tile.tw.program,
            &mut self.border_tile_textured.tw.program,
            &mut self.quad.tw.program,
            &mut self.quad_textured.tw.program,
            &mut self.quad_grouped.tw.program,
            &mut self.quad_textured_grouped.tw.program,
            &mut self.tile.tw.program,
            &mut self.tile_textured.tw.program,
            &mut self.primitive_3d.program,
            &mut self.primitive_3d_textured.program,
            &mut self.text.tw.program,
            &mut self.primex.tw.program,
            &mut self.primex_textured.tw.program,
            &mut self.primex_rotationless.tw.program,
            &mut self.primex_textured_rotationless.tw.program,
            &mut self.sprite_multiple.tw.program,
        ] {
            program.delete(gl);
        }
    }
}
