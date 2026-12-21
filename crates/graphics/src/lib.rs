//! Port of DDNet's client graphics layer (`engine/graphics.h`,
//! `engine/client/graphics_threaded.{h,cpp}`, `graphics_threaded_sprites.cpp`,
//! `engine/graphics.cpp`).
//!
//! [`Graphics`] is the frontend the game code draws with (`IGraphics`): it
//! batches vertices and records [`Command`]s into a [`CommandBuffer`] which a
//! [`Backend`] executes. The command stream is the seam that the
//! differential tests compare against the original C++ frontend.
//!
//! See `docs/porting/graphics.md`.

pub mod backend;
pub mod command;
pub mod config;
mod graphics;
pub mod math;
pub mod screen;

pub use backend::{Backend, BackendCaps, BackendInit, GpuInfo, GpuList, GpuType};
pub use command::{
    BlendMode, BufferAttribute, Color8, Command, CommandBuffer, PrimitiveType, QuadRenderInfo,
    RenderSpriteInfo, State, TexCoord3, Vertex, VertexTex3D, VertexTex3DStream, WrapMode,
};
pub use config::GfxConfig;
pub use graphics::{
    BufferContainerInfo, Corners, FreeformItem, Graphics, LineItem, LineItemBatch, QuadItem,
    SPRITE_FLAG_FLIP_X, SPRITE_FLAG_FLIP_Y, Storage, TEXLOAD_NO_2D_TEXTURE,
    TEXLOAD_TO_2D_ARRAY_TEXTURE, TEXLOAD_TO_3D_TEXTURE, TextureHandle, VideoMode, Warning,
    check_image_divisibility, is_image_format_rgba,
};
pub use math::Vec2;
pub use renet_image::ColorRgba;
pub use screen::ScreenRect;
