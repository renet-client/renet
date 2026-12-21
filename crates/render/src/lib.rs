//! Port of DDNet's map rendering (`game/map/`: `render_map`, `render_layer`,
//! `map_renderer`, `envelope_extrema`, `envelope_manager`,
//! `render_component`, `render_interfaces`) and the client's render tools
//! (`game/client/render.{h,cpp}`, `CRenderTools`).
//!
//! ```ignore
//! let mut renderer = MapRenderer::new();
//! renderer.load(&mut gfx, RenderType::FullDesign, &mut map, &layers, &mut images, None, true);
//! let env = EnvelopeState::new(&map);
//! let mut rm = RenderMap { graphics: &mut gfx, text: &mut text, config: &config };
//! renderer.render(&mut rm, &mut images, &env, &params);
//! ```
//!
//! See `docs/porting/render.md`.

pub mod color;
pub mod config;
pub mod envelope;
pub mod envelope_extrema;
pub mod interfaces;
pub mod map_renderer;
pub mod render_layer;
pub mod render_map;
pub mod render_tools;

pub use config::RenderConfig;
pub use envelope::{
    EnvelopePointAccess, EnvelopeState, MapEnvelopePointAccess, render_eval_envelope,
};
pub use envelope_extrema::{EnvelopeExtrema, EnvelopeExtremaItem};
pub use interfaces::{EnvelopeEval, MapImageEntityLayerType, MapImages, RenderType};
pub use map_renderer::MapRenderer;
pub use render_layer::{ClipRegion, RenderLayer, RenderLayerParams};
pub use render_map::{RenderMap, TuneColorMapper};
pub use render_tools::{AnimState, RenderTools, SkinDescriptor, TeeRenderInfo};
