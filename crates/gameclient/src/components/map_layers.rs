//! `CMapLayers` (game/client/components/maplayers.cpp): renders the map's
//! background or foreground layers with renet-render's map renderer.

use renet_client::ClientState;
use renet_graphics::Vec2;
use renet_render::{
    EnvelopeState, MapRenderer, RenderConfig, RenderLayerParams, RenderMap, RenderType,
};

use crate::component::{Component, Ctx};
use crate::components::envelope_state::envelope_time;
use crate::components::map_images::entities_mod_type;

/// `CMapLayers`.
pub struct MapLayers {
    render_type: RenderType,
    online_only: bool,
    renderer: MapRenderer,
    env: Option<EnvelopeState>,
    params: RenderLayerParams,
}

impl MapLayers {
    /// `CMapLayers(Type, OnlineOnly)`.
    pub fn new(render_type: RenderType, online_only: bool) -> Self {
        MapLayers {
            render_type,
            online_only,
            renderer: MapRenderer::new(),
            env: None,
            params: RenderLayerParams {
                render_type,
                entity_overlay_val: 0,
                center: Vec2::new(0.0, 0.0),
                zoom: 1.0,
                render_text: false,
                render_invalid_tiles: false,
                render_tile_border: true,
                debug_render_group_clips: false,
                debug_render_quad_clips: false,
                debug_render_cluster_clips: false,
                debug_render_tile_clips: false,
            },
        }
    }
}

/// The `g_Config` values `CRenderMap` reads.
pub fn render_config(ctx: &Ctx<'_>) -> RenderConfig {
    let c = ctx.config();
    let speedup = ctx
        .gs
        .image_textures
        .get(renet_protocol::data::IMAGE_SPEEDUP_ARROW as usize)
        .copied()
        .unwrap_or_default();
    RenderConfig {
        cl_text_entities_size: c.cl_text_entities_size,
        gfx_text_overlay: c.gfx_text_overlay,
        gfx_noclip: c.gfx_noclip,
        cl_background_show_tiles_layers: c.cl_background_show_tiles_layers,
        gfx_high_detail: c.gfx_high_detail,
        cl_show_quads: c.cl_showquads,
        cl_fat_skins: c.cl_fat_skins,
        cl_dummy: c.cl_dummy,
        cl_airjumpindicator: c.cl_airjumpindicator,
        speedup_arrow_texture: speedup,
        time_get: (renet_net::time::time_get() as i128 * 1_000_000_000
            / renet_net::time::time_freq() as i128) as i64,
    }
}

impl Component for MapLayers {
    crate::component_any!();

    fn on_init(&mut self, ctx: &mut Ctx<'_>) {
        let mut gfx = ctx.media.graphics.borrow_mut();
        self.renderer.clear(&mut gfx);
    }

    fn on_map_load(&mut self, ctx: &mut Ctx<'_>) {
        let Some(layers) = ctx.gs.layers.as_ref() else {
            return;
        };
        let Some(map) = ctx.client.map_mut().get_mut() else {
            return;
        };
        self.env = Some(EnvelopeState::new(map));
        let images = ctx.comps.map_images();
        let mut gfx = ctx.media.graphics.borrow_mut();
        // the loading progress bar of `CMenus::RenderLoadingDirect` is drawn
        // by the menus once ported
        self.renderer
            .load(&mut gfx, self.render_type, map, layers, images, None, true);
    }

    fn on_state_change(&mut self, ctx: &mut Ctx<'_>, new: ClientState, _old: ClientState) {
        if new < ClientState::Online {
            let mut gfx = ctx.media.graphics.borrow_mut();
            self.renderer.clear(&mut gfx);
            self.env = None;
        }
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let state = ctx.client.state();
        if self.online_only && state != ClientState::Online && state != ClientState::DemoPlayback {
            return;
        }
        let Some(env) = self.env.as_mut() else { return };
        env.cached_time = envelope_time(ctx, self.online_only);

        let c = ctx.config();
        self.params.entity_overlay_val = if self.render_type == RenderType::FullDesign {
            0
        } else {
            c.cl_overlay_entities
        };
        self.params.render_text = c.cl_text_entities != 0;
        self.params.debug_render_group_clips = c.dbg_render_group_clips != 0;
        self.params.debug_render_quad_clips = c.dbg_render_quad_clips != 0;
        self.params.debug_render_cluster_clips = c.dbg_render_cluster_clips != 0;
        self.params.debug_render_tile_clips = c.dbg_render_tile_clips != 0;
        {
            let cam = ctx.comps.camera();
            self.params.center = Vec2::new(cam.center.x, cam.center.y);
            self.params.zoom = cam.zoom;
        }
        let config = render_config(ctx);
        let gi = &ctx.gs.game_info;
        let masked = !gi.dont_mask_entities;
        let mod_type = entities_mod_type(gi);
        let images = ctx.comps.map_images();
        images.entities_masked = masked;
        images.entities_mod_type = mod_type;
        let Some(text) = ctx.media.text.as_ref() else {
            return;
        };
        let mut text = text.borrow_mut();
        let mut gfx = ctx.media.graphics.borrow_mut();
        let mut rm = RenderMap {
            graphics: &mut gfx,
            text: &mut text,
            config: &config,
        };
        let env = self.env.as_ref().unwrap();
        self.renderer.render(&mut rm, images, env, &self.params);
    }
}
