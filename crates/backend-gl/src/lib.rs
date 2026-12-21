//! Port of DDNet's OpenGL 3.3 graphics backend
//! (`engine/client/backend/opengl/backend_opengl3.{h,cpp}`, the parts of
//! `backend_opengl.{h,cpp}` it inherits, `opengl_sl*`,
//! `glsl_shader_compiler.{h,cpp}` and `backend_base.cpp`), on [`glow`].
//!
//! - [`Gl3Processor`] is `CCommandProcessorFragment_OpenGL3_3`: it executes
//!   the [`renet_graphics::Command`] stream with GL calls on a context it
//!   owns. Init and shutdown are methods ([`Gl3Processor::init`],
//!   [`Gl3Processor::shutdown`]) instead of platform commands.
//! - [`GlBackend`] implements [`renet_graphics::Backend`] over an externally
//!   created context and a [`Window`] (swap, swap interval, sizes).
//! - [`glsl::GlslCompiler`] produces the exact GLSL text the original passes
//!   to `glShaderSource`.
//!
//! See `docs/porting/backend-gl.md`.

mod backend;
pub mod glsl;
mod processor;
mod program;
pub mod version;

pub use backend::{GlBackend, GlConfig, Window};
pub use processor::{
    Capabilities, Gl3Processor, InitOutcome, InitParams, PresentedImage, RunCommandResult,
    texture_2d_to_3d,
};
pub use version::BackendType;
