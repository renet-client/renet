//! The SDL2 platform layer of ReNet: window + OpenGL context creation
//! ([`SdlBackend`], the SDL half of `CGraphicsBackend_SDL_GL`) and input
//! ([`SdlInput`], the SDL half of `CInput`).

#[cfg(target_os = "android")]
pub mod android;
pub mod backend;
pub mod ffi;
pub mod input;

pub use backend::{SdlBackend, SdlConfig, SdlWindow};
pub use input::SdlInput;
