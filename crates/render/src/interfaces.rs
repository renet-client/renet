//! `game/map/render_interfaces.h`: what the map renderer needs from the
//! client (map image textures and envelope evaluation), plus the render types.

use renet_graphics::{ColorRgba, Graphics, TextureHandle};

/// `EMapImageEntityLayerType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MapImageEntityLayerType {
    /// `MAP_IMAGE_ENTITY_LAYER_TYPE_ALL_EXCEPT_SWITCH`.
    AllExceptSwitch = 0,
    /// `MAP_IMAGE_ENTITY_LAYER_TYPE_SWITCH`.
    Switch = 1,
}

/// `ERenderType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderType {
    /// `RENDERTYPE_BACKGROUND`.
    Background = 0,
    /// `RENDERTYPE_BACKGROUND_FORCE`.
    BackgroundForce = 1,
    /// `RENDERTYPE_FOREGROUND`.
    Foreground = 2,
    /// `RENDERTYPE_FULL_DESIGN`.
    FullDesign = 3,
}

/// `IEnvelopeEval`.
pub trait EnvelopeEval {
    /// `EnvelopeEval`: writes the first `channels` channels of envelope
    /// `envelope_index` at the evaluator's time plus `time_offset_millis` into
    /// `result`; leaves `result` untouched when there is nothing to evaluate.
    fn envelope_eval(
        &self,
        time_offset_millis: i32,
        envelope_index: i32,
        result: &mut ColorRgba,
        channels: usize,
    );
}

/// `IMapImages`: the textures of the current map (`CMapImages` in the client).
///
/// The texture getters may load textures on first use (the client's
/// `CMapImages` does), so they get the graphics frontend.
pub trait MapImages {
    /// `Get`: the texture of map image `index` (`0 <= index < num()`).
    fn get(&self, index: i32) -> TextureHandle;
    /// `Num`.
    fn num(&self) -> i32;
    /// `GetEntities`.
    fn get_entities(
        &mut self,
        gfx: &mut Graphics,
        entity_layer_type: MapImageEntityLayerType,
    ) -> TextureHandle;
    /// `GetSpeedupArrow`.
    fn get_speedup_arrow(&mut self, gfx: &mut Graphics) -> TextureHandle;
    /// `GetTuneColors`.
    fn get_tune_colors(&mut self, gfx: &mut Graphics) -> TextureHandle;
    /// `GetOverlayBottom`.
    fn get_overlay_bottom(&mut self, gfx: &mut Graphics) -> TextureHandle;
    /// `GetOverlayTop`.
    fn get_overlay_top(&mut self, gfx: &mut Graphics) -> TextureHandle;
    /// `GetOverlayCenter`.
    fn get_overlay_center(&mut self, gfx: &mut Graphics) -> TextureHandle;
}
