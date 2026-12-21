//! Port of `layer_selector.{h,cpp}`: `CLayerSelector`, ctrl+right click on
//! a tile to select the layer that has a tile there.

use renet_map::mapitems::{
    LAYERTYPE_FRONT, LAYERTYPE_SPEEDUP, LAYERTYPE_SWITCH, LAYERTYPE_TELE, LAYERTYPE_TILES,
    LAYERTYPE_TUNE,
};
use renet_ui::{UiCtx, UiRect};

use crate::editor::Editor;
use crate::map_view::group_mapping;

/// `CHoverTile`.
#[derive(Clone, Copy, Debug)]
pub struct HoverTile {
    pub group: i32,
    pub layer: i32,
}

/// `CLayerSelector`.
#[derive(Default)]
pub struct LayerSelector {
    selection_offset: i32,
    hover_tiles: Vec<HoverTile>,
}

impl Editor {
    /// `CLayerSelector::SelectByTile`.
    pub(crate) fn layer_selector_select_by_tile(&mut self, ui: &mut UiCtx<'_>) -> bool {
        // ctrl+right click a map index to select the layer that has a tile there
        if ui.hot_item() != Some(self.ids.map_view) {
            return false;
        }
        if !ui.input.modifier_is_pressed() || !ui.mouse_button_clicked(1) {
            return false;
        }
        if self.config().ed_layer_selector == 0 {
            return false;
        }

        let mut matched_group = -1;
        let mut matched_layer = -1;
        let mut matches = 0;
        let mut is_found = false;
        let hover_tiles = self.layer_selector.hover_tiles.clone();
        for hover in &hover_tiles {
            {
                let map = self.map();
                let group = map.groups[hover.group as usize].borrow();
                if !group.visible || !group.layers[hover.layer as usize].borrow().visible {
                    continue;
                }
            }

            if matched_group == -1 {
                matched_group = hover.group;
                matched_layer = hover.layer;
            }
            matches += 1;
            if matches > self.layer_selector.selection_offset {
                self.layer_selector.selection_offset += 1;
                matched_group = hover.group;
                matched_layer = hover.layer;
                is_found = true;
                break;
            }
        }
        if matched_group != -1 && matched_layer != -1 {
            if !is_found {
                self.layer_selector.selection_offset = 1;
            }
            self.map_mut().select_layer(matched_layer, matched_group);
            return true;
        }
        false
    }

    /// `CLayerSelector::UpdateHoveredTiles`.
    pub(crate) fn layer_selector_update_hovered_tiles(&mut self, ui: &mut UiCtx<'_>) {
        let updated_mouse_pos = ui.updated_mouse_pos();

        let mut hover_tiles = Vec::new();
        {
            let map = self.map();
            for (g, group) in map.groups.iter().enumerate() {
                let group = group.borrow();
                for (l, layer) in group.layers.iter().enumerate() {
                    let layer = layer.borrow();
                    let layer_type = layer.type_;
                    if layer_type != LAYERTYPE_TILES
                        && layer_type != LAYERTYPE_FRONT
                        && layer_type != LAYERTYPE_TELE
                        && layer_type != LAYERTYPE_SPEEDUP
                        && layer_type != LAYERTYPE_SWITCH
                        && layer_type != LAYERTYPE_TUNE
                    {
                        continue;
                    }

                    let Some(tiles) = layer.tiles() else {
                        continue;
                    };
                    // `pGroup->MapScreen()`
                    let group_rect =
                        group_mapping(ui.gfx, &group, &map.ed.map_view, map.preview_zoom);
                    ui.gfx.map_screen(group_rect);

                    let rect = UiRect::new(
                        group_rect.top_left.x
                            + group_rect.width()
                                * (updated_mouse_pos.x / ui.gfx.window_width() as f32),
                        group_rect.top_left.y
                            + group_rect.height()
                                * (updated_mouse_pos.y / ui.gfx.window_height() as f32),
                        0.0,
                        0.0,
                    );
                    let mut r = tiles.convert(rect);
                    tiles.clamp(&mut r);
                    let x = r.x;
                    let y = r.y;

                    if x < 0 || x >= tiles.width {
                        continue;
                    }
                    if y < 0 || y >= tiles.height {
                        continue;
                    }

                    if layer.get_tile(x, y).index > 0 {
                        hover_tiles.push(HoverTile {
                            group: g as i32,
                            layer: l as i32,
                        });
                    }
                }
            }
        }
        self.layer_selector.hover_tiles = hover_tiles;
        ui.map_screen();
    }
}
