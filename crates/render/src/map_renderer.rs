//! `game/map/map_renderer.{h,cpp}` (`CMapRenderer`): creates the render
//! layers of a map and renders them in order.

use renet_graphics::Graphics;
use renet_map::layers::Layers;
use renet_map::map::Map;
use renet_map::mapitems::*;

use crate::envelope_extrema::EnvelopeExtrema;
use crate::interfaces::{EnvelopeEval, MapImages, RenderType};
use crate::render_layer::{
    GroupLayer, LoadContext, QuadLayer, RenderLayer, RenderLayerParams, TileKindTag, TileLayer,
};
use crate::render_map::RenderMap;

/// `FCallbackMapRendererInit(GroupId, NumGroups, LayerId, NumLayers)`: the
/// loading progress.
pub type MapRendererInitCallback<'a> = &'a mut dyn FnMut(i32, i32, i32, i32);

/// `CMapRenderer`.
#[derive(Clone, Debug, Default)]
pub struct MapRenderer {
    render_layers: Vec<RenderLayer>,
}

/// `GetLayerType`: physics layers are recognized by their flags (`CLayers`
/// only knows the last physics layer of each kind).
fn layer_type(map: &Map, layer_item_index: i32, layer: &MapItemLayer) -> TileKindTag {
    if layer.type_ != LAYERTYPE_TILES {
        return TileKindTag::Design;
    }
    let flags = map.item_as::<MapItemLayerTilemap>(layer_item_index).flags;
    if flags & TILESLAYERFLAG_GAME != 0 {
        TileKindTag::Game
    } else if flags & TILESLAYERFLAG_FRONT != 0 {
        TileKindTag::Front
    } else if flags & TILESLAYERFLAG_SWITCH != 0 {
        TileKindTag::Switch
    } else if flags & TILESLAYERFLAG_TELE != 0 {
        TileKindTag::Tele
    } else if flags & TILESLAYERFLAG_SPEEDUP != 0 {
        TileKindTag::Speedup
    } else if flags & TILESLAYERFLAG_TUNE != 0 {
        TileKindTag::Tune
    } else {
        TileKindTag::Design
    }
}

impl MapRenderer {
    pub fn new() -> Self {
        Self::default()
    }

    /// The render layers (groups included) in render order.
    pub fn layers(&self) -> &[RenderLayer] {
        &self.render_layers
    }

    /// `Clear`: unloads every layer.
    pub fn clear(&mut self, gfx: &mut Graphics) {
        for layer in &mut self.render_layers {
            layer.unload(gfx);
        }
        self.render_layers.clear();
    }

    /// `Load`: creates the layers of `render_type` (background layers stop at
    /// the game layer, foreground layers start at it) and uploads their
    /// buffers. The tile data of buffered design layers is unloaded from the
    /// map. `tile_and_quad_buffering` false forces the immediate paths.
    #[allow(clippy::too_many_arguments)]
    pub fn load(
        &mut self,
        gfx: &mut Graphics,
        render_type: RenderType,
        map: &mut Map,
        layers: &Layers,
        images: &mut dyn MapImages,
        mut callback: Option<MapRendererInitCallback>,
        tile_and_quad_buffering: bool,
    ) {
        self.clear(gfx);

        let extrema = EnvelopeExtrema::new(map);
        let mut passed_game_layer = false;
        let num_groups = layers.num_groups();

        for group_id in 0..num_groups {
            let group = layers.group(map, group_id);
            let mut group_layer = Some(RenderLayer::Group(GroupLayer::new(group_id, group)));
            // the group's OnInit only stores what the layers get too; groups
            // are always valid (the item exists)

            for layer_id in 0..group.num_layers {
                let layer_item_index =
                    layers.layer_item_index(group.start_layer.wrapping_add(layer_id));
                let layer = layers.layer(map, group.start_layer.wrapping_add(layer_id));
                let tag = layer_type(map, layer_item_index, &layer);
                passed_game_layer |= tag == TileKindTag::Game && layer.type_ == LAYERTYPE_TILES;

                match render_type {
                    RenderType::BackgroundForce | RenderType::Background => {
                        if passed_game_layer {
                            return;
                        }
                    }
                    RenderType::Foreground => {
                        if !passed_game_layer {
                            continue;
                        }
                    }
                    RenderType::FullDesign => {}
                }

                if let Some(g) = group_layer.take() {
                    self.render_layers.push(g);
                }

                let mut render_layer = if layer.type_ == LAYERTYPE_TILES {
                    let tilemap: MapItemLayerTilemap = map.item_as(layer_item_index);
                    RenderLayer::Tile(Box::new(TileLayer::new(
                        group_id,
                        layer_id,
                        layer.flags,
                        tilemap,
                        tag,
                    )))
                } else if layer.type_ == LAYERTYPE_QUADS {
                    let quads: MapItemLayerQuads = map.item_as(layer_item_index);
                    RenderLayer::Quads(Box::new(QuadLayer::new(
                        group_id,
                        layer_id,
                        layer.flags,
                        quads,
                    )))
                } else {
                    // other layers are not rendered
                    continue;
                };

                let mut layer_callback = |layer_group_id: i32, layer_id: i32| {
                    if let Some(cb) = callback.as_mut() {
                        cb(layer_group_id, num_groups, layer_id, group.num_layers);
                    }
                };
                let mut ctx = LoadContext {
                    gfx: &mut *gfx,
                    map: &mut *map,
                    images: &mut *images,
                    extrema: &extrema,
                    tile_and_quad_buffering,
                    callback: Some(&mut layer_callback),
                };
                render_layer.on_init(&mut ctx);
                if render_layer.is_valid() {
                    render_layer.init(&mut ctx);
                    self.render_layers.push(render_layer);
                } else {
                    log::debug!(target: "map_renderer", "Group {group_id} Layer {layer_id} is invalid and gets ignored");
                }
            }
        }
    }

    /// `Render`: renders the layers whose groups are visible, then restores
    /// the screen (or maps it to the interface for background types).
    pub fn render(
        &mut self,
        rm: &mut RenderMap,
        images: &mut dyn MapImages,
        env_eval: &dyn EnvelopeEval,
        params: &RenderLayerParams,
    ) {
        let screen = rm.graphics.screen();

        let mut do_render_group = true;
        for layer in &mut self.render_layers {
            if layer.is_group() {
                do_render_group = layer.do_render(rm, params);
            }
            if !do_render_group {
                continue;
            }
            if layer.do_render(rm, params) {
                layer.render(rm, images, env_eval, params);
            }
        }

        // reset the clip of the last group
        rm.graphics.clip_disable();

        if params.render_type != RenderType::Background
            && params.render_type != RenderType::BackgroundForce
        {
            // restore the screen
            rm.graphics.map_screen(screen);
        } else {
            // the default interface screen
            rm.graphics
                .map_screen_to_interface(params.center.x, params.center.y, params.zoom);
        }
    }
}
