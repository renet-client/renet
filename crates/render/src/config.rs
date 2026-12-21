//! The client state the map renderer reads from globals in the original.

use renet_graphics::TextureHandle;

/// The `g_Config` values, `g_pData` texture and timer sample the map
/// rendering code reads. The original reads them from globals at the time
/// of use; here the caller keeps this up to date (it is passed to every
/// render call through [`crate::RenderMap`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RenderConfig {
    /// `cl_text_entities_size` (20..=100, default 100).
    pub cl_text_entities_size: i32,
    /// `gfx_text_overlay` (1..=100, default 10).
    pub gfx_text_overlay: i32,
    /// `gfx_noclip` (default 0).
    pub gfx_noclip: i32,
    /// `cl_background_show_tiles_layers` (default 0).
    pub cl_background_show_tiles_layers: i32,
    /// `gfx_high_detail` (default 1).
    pub gfx_high_detail: i32,
    /// `cl_showquads` (default 1).
    pub cl_show_quads: i32,
    /// `cl_fat_skins` (default 0).
    pub cl_fat_skins: i32,
    /// `cl_dummy` (0 or 1).
    pub cl_dummy: i32,
    /// `cl_airjumpindicator` (default 1).
    pub cl_airjumpindicator: i32,
    /// `g_pData->m_aImages[IMAGE_SPEEDUP_ARROW].m_Id`.
    pub speedup_arrow_texture: TextureHandle,
    /// `time_get()` for this frame (nanoseconds, `time_freq()` is 1e9): the
    /// blinking of the death border.
    pub time_get: i64,
}

impl Default for RenderConfig {
    /// The config defaults, no textures, time 0.
    fn default() -> Self {
        RenderConfig {
            cl_text_entities_size: 100,
            gfx_text_overlay: 10,
            gfx_noclip: 0,
            cl_background_show_tiles_layers: 0,
            gfx_high_detail: 1,
            cl_show_quads: 1,
            cl_fat_skins: 0,
            cl_dummy: 0,
            cl_airjumpindicator: 1,
            speedup_arrow_texture: TextureHandle::default(),
            time_get: 0,
        }
    }
}

/// `time_freq()`.
pub const TIME_FREQ: i64 = 1_000_000_000;
