//! Port of `map_view.cpp`, `map_grid.cpp`, `proof_mode.cpp` and the render
//! parts of the map items (`CLayerGroup::Mapping/MapScreen/Render`,
//! `CLayer*::Render`).

use renet_console::keys::*;
use renet_graphics::screen::{ScreenRect, map_screen_to_world};
use renet_graphics::{ColorRgba, Graphics, LineItem, LineItemBatch, Vec2};
use renet_map::mapitems::{
    LAYERFLAG_DETAIL, LAYERTYPE_QUADS, LAYERTYPE_TILES, SOUNDSHAPE_CIRCLE, SOUNDSHAPE_RECTANGLE,
    TILE_TIME_CHECKPOINT_FIRST, TILE_TIME_CHECKPOINT_LAST,
};
use renet_map::math::fx2f;
use renet_render::interfaces::EnvelopeEval;
use renet_render::render_map::{
    LAYERRENDERFLAG_OPAQUE, LAYERRENDERFLAG_TRANSPARENT, OVERLAYRENDERFLAG_EDITOR,
    OVERLAYRENDERFLAG_TEXT,
};
use renet_ui::{LineInput, UiCtx, UiId, UiRect};

use crate::editor::{DIALOG_NONE, Editor, EnvelopePreview};
use crate::map_state::{ActiveOp, MapEnvelopeEvaluator, MapViewState, ProofBorder};
use crate::mapitems::layer::{Layer, LayerKind, LayerRef, TilesSpecial};
use crate::mapitems::layer_group::LayerGroup;
use crate::mapitems::map::EditorMap;

/// `s_SourceVisualSize` of `layer_sounds.cpp`.
pub const SOURCE_VISUAL_SIZE: f32 = 32.0;

/// `CMenuBackground` position names (`InitMenuBackgroundPositionNames`).
const MENU_BACKGROUND_POSITION_NAMES: [&str; NUM_POS] = [
    "start",
    "demos",
    "news",
    "settings(language)",
    "settings(general)",
    "settings(player)",
    "settings(tee)",
    "settings(appearance)",
    "settings(controls)",
    "settings(graphics)",
    "settings(sound)",
    "settings(ddnet)",
    "settings(assets)",
    "settings(credits)",
    "reserved settings(1)",
    "browser(internet)",
    "browser(lan)",
    "favorites",
    "custom(1)",
    "custom(2)",
    "custom(3)",
    "custom(4)",
    "custom(5)",
    "reserved(1)",
    "reserved(2)",
    "reserved(3)",
];

const NUM_POS: usize = 26;

/// Stand-ins for the addresses of `MenuBackgroundPositions[i]`, the ui ids
/// of the menu proof positions.
static MENU_PROOF_IDS: [u8; NUM_POS] = [0; NUM_POS];

/// `GenerateMenuBackgroundPositions` (`menu_background.cpp`).
fn generate_menu_background_positions() -> [Vec2; NUM_POS] {
    let mut p = [Vec2::new(0.0, 0.0); NUM_POS];
    let v = Vec2::new;
    p[0] = v(500.0, 500.0); // POS_START
    p[15] = v(1000.0, 1000.0); // POS_BROWSER_INTERNET
    p[16] = v(1100.0, 1000.0); // POS_BROWSER_LAN
    p[1] = v(900.0, 100.0); // POS_DEMOS
    p[2] = v(500.0, 750.0); // POS_NEWS
    p[17] = v(1250.0, 500.0); // POS_BROWSER_FAVORITES
    p[3] = v(500.0, 1200.0); // POS_SETTINGS_LANGUAGE
    p[4] = v(500.0, 1000.0); // POS_SETTINGS_GENERAL
    p[5] = v(600.0, 1000.0); // POS_SETTINGS_PLAYER
    p[6] = v(700.0, 1000.0); // POS_SETTINGS_TEE
    p[7] = v(200.0, 1000.0); // POS_SETTINGS_APPEARANCE
    p[8] = v(800.0, 1000.0); // POS_SETTINGS_CONTROLS
    p[9] = v(900.0, 1000.0); // POS_SETTINGS_GRAPHICS
    p[10] = v(1000.0, 1000.0); // POS_SETTINGS_SOUND
    p[11] = v(1200.0, 200.0); // POS_SETTINGS_DDNET
    p[12] = v(500.0, 500.0); // POS_SETTINGS_ASSETS
    p[13] = v(1100.0, 1000.0); // POS_SETTINGS_CREDITS
    for i in 0..5 {
        p[18 + i] = v(500.0 + (75.0 * i as f32), 650.0 - (75.0 * i as f32));
    }
    p[14] = v(0.0, 0.0);
    for slot in &mut p[23..26] {
        *slot = v(0.0, 0.0);
    }
    p
}

fn distance(a: Vec2, b: Vec2) -> f32 {
    ((a.x - b.x) * (a.x - b.x) + (a.y - b.y) * (a.y - b.y)).sqrt()
}

/// `CLayerGroup::Mapping`.
pub fn group_mapping(
    gfx: &Graphics,
    group: &LayerGroup,
    view: &MapViewState,
    preview_zoom: bool,
) -> ScreenRect {
    let normal_parallax_zoom = (group.parallax_x.max(group.parallax_y) as f32).clamp(0.0, 100.0);
    let parallax_zoom = if preview_zoom {
        normal_parallax_zoom
    } else {
        100.0
    };

    let rect = map_screen_to_world(
        view.world_offset.x,
        view.world_offset.y,
        group.parallax_x as f32,
        group.parallax_y as f32,
        parallax_zoom,
        group.offset_x as f32,
        group.offset_y as f32,
        gfx.screen_aspect(),
        view.world_zoom,
    );
    rect.moved(view.editor_offset)
}

impl EditorMap {
    /// `CLayerGroup::MapScreen` of a group of this map.
    pub fn group_map_screen(&self, gfx: &mut Graphics, group: &LayerGroup) {
        let rect = group_mapping(gfx, group, &self.ed.map_view, self.preview_zoom);
        gfx.map_screen(rect);
    }

    /// `m_EnvelopeEvaluator`.
    pub fn envelope_evaluator(&self) -> MapEnvelopeEvaluator<'_> {
        MapEnvelopeEvaluator {
            envelopes: &self.envelopes,
            state: &self.ed.envelope_evaluator,
        }
    }
}

impl Editor {
    // ---- CLayer*::Render -------------------------------------------------

    /// `CLayer::Render`. `render_map` is the map whose images and envelopes
    /// are used (`pRenderMap`).
    pub(crate) fn render_layer(&self, ui: &mut UiCtx<'_>, layer: &Layer, render_map: &EditorMap) {
        match &layer.kind {
            LayerKind::Tiles(t) => {
                let gfx = &mut *ui.gfx;
                let mut texture = renet_graphics::TextureHandle::default();
                let mut render_opaque = false;
                let mut color = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
                if t.has_game {
                    texture = self.entities_texture(gfx);
                } else if t.has_front {
                    texture = self.front_texture(gfx);
                } else if t.has_tele {
                    texture = self.tele_texture(gfx);
                } else if t.has_speedup {
                    texture = self.speedup_texture(gfx);
                } else if t.has_switch {
                    texture = self.switch_texture(gfx);
                } else if t.has_tune {
                    texture = self.tune_texture(gfx);
                } else {
                    if t.image >= 0 && (t.image as usize) < render_map.images.len() {
                        let image = render_map.images[t.image as usize].borrow();
                        if image.width % 16 == 0 && image.height % 16 == 0 {
                            texture = image.texture;
                        }
                        render_opaque = true;
                    }

                    let mut color_env = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
                    render_map.envelope_evaluator().envelope_eval(
                        t.color_env_offset,
                        t.color_env,
                        &mut color_env,
                        4,
                    );
                    color = ColorRgba::new(
                        t.color.r as f32 / 255.0 * color_env.r,
                        t.color.g as f32 / 255.0 * color_env.g,
                        t.color.b as f32 / 255.0 * color_env.b,
                        t.color.a as f32 / 255.0 * color_env.a,
                    );
                    if color.a <= 254.0 / 255.0 {
                        render_opaque = false;
                    }
                }
                gfx.texture_set(texture);

                let config = self.render_config();
                let mut rm = renet_render::render_map::RenderMap {
                    graphics: &mut *ui.gfx,
                    text: &mut *ui.text,
                    config: &config,
                };
                if render_opaque {
                    rm.graphics.blend_none();
                    rm.render_tilemap(
                        &t.tiles,
                        t.width,
                        t.height,
                        32.0,
                        color,
                        LAYERRENDERFLAG_OPAQUE,
                    );
                    rm.graphics.blend_normal();
                    rm.render_tilemap(
                        &t.tiles,
                        t.width,
                        t.height,
                        32.0,
                        color,
                        LAYERRENDERFLAG_TRANSPARENT,
                    );
                } else {
                    rm.render_tilemap(&t.tiles, t.width, t.height, 32.0, color, 0);
                }

                // Render DDRace Layers
                if t.render_overlays {
                    let flags = if self.config().cl_text_entities_editor != 0 {
                        OVERLAYRENDERFLAG_TEXT
                    } else {
                        0
                    } | OVERLAYRENDERFLAG_EDITOR;
                    match &t.special {
                        TilesSpecial::Tele(s) if t.has_tele => rm.render_tele_overlay(
                            &s.tele_tiles,
                            t.width,
                            t.height,
                            32.0,
                            flags,
                            1.0,
                        ),
                        TilesSpecial::Speedup(s) if t.has_speedup => rm.render_speedup_overlay(
                            &s.speedup_tiles,
                            t.width,
                            t.height,
                            32.0,
                            flags,
                            1.0,
                        ),
                        TilesSpecial::Switch(s) if t.has_switch => rm.render_switch_overlay(
                            &s.switch_tiles,
                            t.width,
                            t.height,
                            32.0,
                            flags,
                            1.0,
                        ),
                        TilesSpecial::Tune(s) if t.has_tune => rm.render_tune_overlay(
                            &s.tune_tiles,
                            t.width,
                            t.height,
                            32.0,
                            flags,
                            1.0,
                        ),
                        _ => {}
                    }
                }
            }
            LayerKind::Quads(q) => {
                let gfx = &mut *ui.gfx;
                if q.image >= 0 && (q.image as usize) < render_map.images.len() {
                    gfx.texture_set(render_map.images[q.image as usize].borrow().texture);
                } else {
                    gfx.texture_clear();
                }
                let config = self.render_config();
                let mut rm = renet_render::render_map::RenderMap {
                    graphics: &mut *ui.gfx,
                    text: &mut *ui.text,
                    config: &config,
                };
                rm.force_render_quads(&q.quads, &render_map.envelope_evaluator(), 1.0);
            }
            LayerKind::Sounds(s) => {
                let gfx = &mut *ui.gfx;
                let eval = render_map.envelope_evaluator();
                // TODO: nice texture
                gfx.texture_clear();
                gfx.quads_begin();

                // draw falloff distance
                gfx.set_color_rgba(0.6, 0.8, 1.0, 0.4);
                for source in &s.sources {
                    let mut offset = ColorRgba::new(0.0, 0.0, 0.0, 0.0);
                    eval.envelope_eval(source.pos_env_offset, source.pos_env, &mut offset, 2);
                    let pos = Vec2::new(
                        fx2f(source.position.x) + offset.r,
                        fx2f(source.position.y) + offset.g,
                    );
                    let falloff = source.falloff as f32 / 255.0;
                    match source.shape.type_ {
                        SOUNDSHAPE_CIRCLE => {
                            let radius = source.shape.data[0] as f32;
                            gfx.draw_circle(pos.x, pos.y, radius, 32);
                            if falloff > 0.0 {
                                gfx.draw_circle(pos.x, pos.y, radius * falloff, 32);
                            }
                        }
                        SOUNDSHAPE_RECTANGLE => {
                            let width = fx2f(source.shape.data[0]);
                            let height = fx2f(source.shape.data[1]);
                            gfx.draw_rect_ext(
                                pos.x - width / 2.0,
                                pos.y - height / 2.0,
                                width,
                                height,
                                0.0,
                                renet_graphics::Corners::NONE,
                            );
                            if falloff > 0.0 {
                                gfx.draw_rect_ext(
                                    pos.x - falloff * width / 2.0,
                                    pos.y - falloff * height / 2.0,
                                    width * falloff,
                                    height * falloff,
                                    0.0,
                                    renet_graphics::Corners::NONE,
                                );
                            }
                        }
                        _ => {}
                    }
                }
                gfx.quads_end();

                // draw handles
                gfx.texture_set(self.data_image(renet_protocol::data::IMAGE_AUDIO_SOURCE));
                gfx.quads_begin();
                gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
                gfx.select_sprite(renet_protocol::data::SPRITE_AUDIO_SOURCE, 0);
                let size = self.map().ed.map_view.world_zoom * SOURCE_VISUAL_SIZE;
                for source in &s.sources {
                    let mut offset = ColorRgba::new(0.0, 0.0, 0.0, 0.0);
                    eval.envelope_eval(source.pos_env_offset, source.pos_env, &mut offset, 2);
                    let pos = Vec2::new(
                        fx2f(source.position.x) + offset.r,
                        fx2f(source.position.y) + offset.g,
                    );
                    gfx.draw_sprite(pos.x, pos.y, size);
                }
                gfx.quads_end();
            }
        }
    }

    /// `CLayerGroup::Render`.
    pub(crate) fn render_group(&self, ui: &mut UiCtx<'_>, group: &LayerGroup, map: &EditorMap) {
        self.render_group_ex(ui, group, map, map.preview_zoom);
    }

    /// `CLayerGroup::Render` of a group whose map (`Map()->m_PreviewZoom`)
    /// is not `map`, like the brush.
    pub(crate) fn render_group_ex(
        &self,
        ui: &mut UiCtx<'_>,
        group: &LayerGroup,
        map: &EditorMap,
        preview_zoom: bool,
    ) {
        let rect = group_mapping(ui.gfx, group, &map.ed.map_view, preview_zoom);
        ui.gfx.map_screen(rect);

        let clipping = group.use_clipping != 0;
        if clipping {
            let game_group = map.game_group.as_ref().unwrap().borrow();
            let rect = group_mapping(ui.gfx, &game_group, &map.ed.map_view, map.preview_zoom);
            let sw = rect.width();
            let sh = rect.height();
            let left = group.clip_x as f32 - rect.top_left.x;
            let top = group.clip_y as f32 - rect.top_left.y;
            let right = (group.clip_x + group.clip_w) as f32 - rect.top_left.x;
            let bottom = (group.clip_y + group.clip_h) as f32 - rect.top_left.y;

            let gw = ui.gfx.screen_width() as f32;
            let gh = ui.gfx.screen_height() as f32;
            let clip_x = (left * gw / sw).round() as i32;
            let clip_y = (top * gh / sh).round() as i32;
            ui.gfx.clip_enable(
                clip_x,
                clip_y,
                (right * gw / sw).round() as i32 - clip_x,
                (bottom * gh / sh).round() as i32 - clip_y,
            );
        }

        let is_physics = |l: &Layer| {
            l.tiles().is_some_and(|t| {
                t.has_game
                    || t.has_front
                    || t.has_tele
                    || t.has_speedup
                    || t.has_tune
                    || t.has_switch
            })
        };

        for layer in &group.layers {
            let layer = layer.borrow();
            if !layer.visible {
                continue;
            }
            if layer.type_ == LAYERTYPE_TILES {
                if self.config().ed_show_ingame_entities != 0 {
                    let is_special = |l: Option<crate::mapitems::layer::LayerRef>| {
                        l.is_some_and(|l| std::ptr::eq(l.as_ptr(), &*layer))
                    };
                    if is_special(map.game_layer())
                        || is_special(map.front_layer())
                        || is_special(map.switch_layer())
                    {
                        self.render_ingame_entities(ui.gfx, &rect, layer.tiles().unwrap());
                    }
                }
                if is_physics(&layer) {
                    continue;
                }
            }
            if map.show_detail || layer.flags & LAYERFLAG_DETAIL == 0 {
                self.render_layer(ui, &layer, map);
            }
        }

        for layer in &group.layers {
            let layer = layer.borrow();
            if layer.visible
                && layer.type_ == LAYERTYPE_TILES
                && !layer.is_entities_layer()
                && is_physics(&layer)
            {
                self.render_layer(ui, &layer, map);
            }
        }

        if clipping {
            ui.gfx.clip_disable();
        }
    }

    // ---- CMapView --------------------------------------------------------

    /// `CMapView::RenderGroupBorder`.
    fn render_group_border(&self, ui: &mut UiCtx<'_>) {
        let map = self.map();
        if let Some(group) = map.selected_group() {
            map.group_map_screen(ui.gfx, &group.borrow());
            for i in 0..map.selected_layers.len() {
                if let Some(layer) = map.selected_layer_type(i as i32, LAYERTYPE_TILES) {
                    let (w, h) = layer.borrow().get_size();
                    UiRect::new(0.0, 0.0, w, h)
                        .draw_outline(ui.gfx, ColorRgba::new(1.0, 1.0, 1.0, 1.0));
                }
            }
        }
    }

    /// `CMapView::RenderEditorMap`.
    fn render_editor_map(&mut self, ui: &mut UiCtx<'_>) {
        if self.dialog == DIALOG_NONE
            && LineInput::active_input().is_none()
            && ui.input.shift_is_pressed()
            && !ui.input.modifier_is_pressed()
            && ui.input.key_press(KEY_G)
        {
            let map = self.map();
            let specials = [
                map.front_layer(),
                map.tele_layer(),
                map.speedup_layer(),
                map.tune_layer(),
                map.switch_layer(),
            ];
            let game = map.game_layer().unwrap();
            let any_hidden =
                !game.borrow().visible || specials.iter().flatten().any(|l| !l.borrow().visible);
            game.borrow_mut().visible = any_hidden;
            for l in specials.iter().flatten() {
                l.borrow_mut().visible = any_hidden;
            }
        }

        let map = self.map();
        for group in &map.groups {
            let group = group.borrow();
            if group.visible {
                self.render_group(ui, &group, map);
            }
        }

        // render the game, tele, speedup, front, tune and switch above everything else
        let game_group = map.game_group.as_ref().unwrap().borrow();
        if game_group.visible {
            map.group_map_screen(ui.gfx, &game_group);
            for layer in &game_group.layers {
                let layer = layer.borrow();
                if layer.visible && layer.is_entities_layer() {
                    self.render_layer(ui, &layer, map);
                }
            }
        }
        drop(game_group);

        if self.show_tile_info != crate::editor::ShowTile::Off
            && let Some(layer) = map.selected_layer_type(0, LAYERTYPE_TILES)
            && layer.borrow().visible
            && map.ed.map_view.zoom.value() <= 300.0
        {
            let group = map.selected_group().unwrap();
            map.group_map_screen(ui.gfx, &group.borrow());
            self.tiles_show_info(ui, &layer.borrow());
        }
    }

    /// `CMapView::Render`.
    pub(crate) fn map_view_render(&mut self, ui: &mut UiCtx<'_>, mut view: UiRect) {
        // render all good stuff
        if !self.show_picker {
            self.render_editor_map(ui);
        } else {
            // fix aspect ratio of the image in the picker
            let max = view.w.min(view.h);
            view.w = max;
            view.h = max;
        }

        let inside = ui.mouse_inside(&view);

        // fetch mouse position
        let mut wx = self.mouse_world_pos().x;
        let mut wy = self.mouse_world_pos().y;
        let mx = ui.mouse_x();
        let my = ui.mouse_y();

        // remap the screen so it can display the whole tileset
        if self.show_picker {
            let screen = ui.screen();
            let size = 32.0 * 16.0;
            let w = size * (screen.w / view.w);
            let h = size * (screen.h / view.h);
            let x = -(view.x / screen.w) * w;
            let y = -(view.y / screen.h) * h;
            wx = x + w * mx / screen.w;
            wy = y + h * my / screen.h;
            if let Some(tile_layer) = self.map().selected_layer_type(0, LAYERTYPE_TILES) {
                ui.gfx.map_screen(ScreenRect::new(x, y, w, h));
                {
                    let tl = tile_layer.borrow();
                    let src = tl.tiles().unwrap();
                    let mut picker = self.tileset_picker.borrow_mut();
                    let p = picker.tiles_mut().unwrap();
                    p.image = src.image;
                    if self.brush_color_enabled {
                        p.color = src.color;
                        p.color.a = 255;
                    } else {
                        p.color = renet_map::mapitems::Color::new(255, 255, 255, 255);
                    }
                    p.has_game = src.has_game;
                    p.has_tele = src.has_tele;
                    p.has_speedup = src.has_speedup;
                    p.has_front = src.has_front;
                    p.has_switch = src.has_switch;
                    p.has_tune = src.has_tune;
                }
                let picker = self.tileset_picker.clone();
                self.render_layer(ui, &picker.borrow(), self.map());

                if self.show_tile_info != crate::editor::ShowTile::Off {
                    self.tiles_show_info(ui, &picker.borrow());
                }

                self.tooltip = "Click or drag left mouse button to create a brush. Hover individual tiles for explanation.".to_string();
            } else if let Some(quad_layer) = self.map().selected_layer_type(0, LAYERTYPE_QUADS) {
                {
                    let image = quad_layer.borrow().quads().unwrap().image;
                    let mut picker = self.quadset_picker.borrow_mut();
                    let p = picker.quads_mut().unwrap();
                    p.image = image;
                    let q = &mut p.quads[0];
                    use renet_map::math::f2fx;
                    q.points[0].x = f2fx(view.x);
                    q.points[0].y = f2fx(view.y);
                    q.points[1].x = f2fx(view.x + view.w);
                    q.points[1].y = f2fx(view.y);
                    q.points[2].x = f2fx(view.x);
                    q.points[2].y = f2fx(view.y + view.h);
                    q.points[3].x = f2fx(view.x + view.w);
                    q.points[3].y = f2fx(view.y + view.h);
                    q.points[4].x = f2fx(view.x + view.w / 2.0);
                    q.points[4].y = f2fx(view.y + view.h / 2.0);
                }
                let picker = self.quadset_picker.clone();
                self.render_layer(ui, &picker.borrow(), self.map());
            }
        }

        // draw layer borders
        let mut edit_layers: Vec<(i32, LayerRef)> = Vec::new();
        if self.show_picker
            && self
                .map()
                .selected_layer(0)
                .is_some_and(|l| l.borrow().type_ == LAYERTYPE_TILES)
        {
            edit_layers.push((0, self.tileset_picker.clone()));
        } else if self.show_picker {
            edit_layers.push((0, self.quadset_picker.clone()));
        } else {
            // pick a type of layers to edit, preferring Tiles layers.
            let map = self.map();
            let mut editing_type = -1;
            for i in 0..map.selected_layers.len() {
                if let Some(l) = map.selected_layer(i as i32) {
                    let t = l.borrow().type_;
                    if editing_type == -1 || t == LAYERTYPE_TILES {
                        editing_type = t;
                        if editing_type == LAYERTYPE_TILES {
                            break;
                        }
                    }
                }
            }
            for i in 0..map.selected_layers.len() {
                if edit_layers.len() >= 128 {
                    break;
                }
                if let Some(l) = map.selected_layer_type(i as i32, editing_type) {
                    edit_layers.push((map.selected_layers[i], l));
                }
            }

            self.render_group_border(ui);
            self.map_grid_render(ui);
        }

        let map_view_id = self.ids.map_view;
        let should_pan = ui.hot_item() == Some(map_view_id)
            && ((ui.input.modifier_is_pressed() && ui.mouse_button(0)) || ui.mouse_button(2));
        if self.container_panned == Some(map_view_id) {
            // do panning
            let shift = ui.input.shift_is_pressed();
            let state = &mut self.map_mut().ed.map_view;
            if should_pan {
                state.active_op = if shift {
                    ActiveOp::PanEditor
                } else {
                    ActiveOp::PanWorld
                };
                ui.set_active_item(Some(map_view_id));
            } else {
                state.active_op = ActiveOp::None;
            }

            let delta = ui.mouse_delta();
            let scale = self.map().ed.map_view.mouse_world_scale;
            let d = Vec2::new(-delta.x * scale, -delta.y * scale);
            match self.map().ed.map_view.active_op {
                ActiveOp::PanWorld => self.offset_world(d),
                ActiveOp::PanEditor => self.offset_editor(d),
                _ => {}
            }

            if self.map().ed.map_view.active_op == ActiveOp::None {
                self.container_panned = None;
            }
        }

        if inside {
            ui.set_hot_item(Some(map_view_id));

            // do global operations like pan and zoom
            if ui.check_active_item_none() && (ui.mouse_button(0) || ui.mouse_button(2)) {
                self.map_view_start_w = Vec2::new(wx, wy);

                if should_pan && self.container_panned.is_none() {
                    self.container_panned = Some(map_view_id);
                }
            }

            // brush editing
            if ui.hot_item() == Some(map_view_id) {
                self.map_view_brush_tooltip();
                self.map_view_brush_editing(ui, &edit_layers, wx, wy);
            }

            // quad & sound editing
            if !self.show_picker && self.brush.borrow().is_empty() {
                self.map_view_quad_sound_editing(ui, &edit_layers);
            }

            // menu proof selection
            if self.proof_mode_is_menu() && !self.show_picker {
                self.proof_mode_init_menu_background_positions();
                let (positions, collisions, current) = {
                    let p = &self.map().ed.proof_mode;
                    (
                        p.menu_background_positions.clone(),
                        p.menu_background_collisions.clone(),
                        p.current_menu_proof_index,
                    )
                };
                let world_offset = self.map().ed.map_view.world_offset;
                let mouse = self.map().ed.map_view.mouse_world_no_para_pos;
                let current_pos = positions[current as usize];
                for i in 0..positions.len() as i32 {
                    let mut pos = positions[i as usize];
                    // `&MenuBackgroundPositions[i]`
                    let id = UiId::of(&MENU_PROOF_IDS[i as usize]);
                    pos = pos + (world_offset - current_pos);
                    pos.y -= 3.0;

                    if distance(pos, mouse) <= 20.0 {
                        ui.set_hot_item(Some(id));

                        if i != current && ui.check_active_item(id) {
                            if !ui.mouse_button(0) {
                                self.map_mut().ed.proof_mode.current_menu_proof_index = i;
                                self.set_world_offset(positions[i as usize]);
                                ui.set_active_item(None);
                            }
                        } else if ui.hot_item() == Some(id) {
                            let mut prefix = "Switch proof position to";
                            if i == current {
                                prefix = "Current proof position at";
                            }

                            let num_buf = |n: i32| {
                                if i < TILE_TIME_CHECKPOINT_LAST - TILE_TIME_CHECKPOINT_FIRST {
                                    format!("#{}", n + 1)
                                } else {
                                    String::new()
                                }
                            };
                            let mut positions_text = crate::mapitems::layer::str_copy_sized(
                                &format!("{} {}", Self::proof_mode_position_name(i), num_buf(i)),
                                128,
                            );

                            for &k in &collisions[i as usize] {
                                if k == current {
                                    prefix = "Current proof position at";
                                }

                                let mut pos = positions[k as usize];
                                pos = pos + (world_offset - current_pos);
                                pos.y -= 3.0;

                                if distance(pos, mouse) > 20.0 {
                                    continue;
                                }

                                positions_text = crate::mapitems::layer::str_copy_sized(
                                    &format!(
                                        "{}, {} {}",
                                        positions_text,
                                        Self::proof_mode_position_name(k),
                                        num_buf(k)
                                    ),
                                    128,
                                );
                            }
                            self.tooltip = crate::mapitems::layer::str_copy_sized(
                                &format!("{prefix} {positions_text}."),
                                256,
                            );

                            if ui.mouse_button(0) {
                                ui.set_active_item(Some(id));
                            }
                        }
                        break;
                    }
                }
            }

            if !ui.input.modifier_is_pressed()
                && self.dialog == DIALOG_NONE
                && LineInput::active_input().is_none()
            {
                let pan_speed = if ui.input.shift_is_pressed() {
                    200.0
                } else {
                    64.0
                };
                let scale = self.map().ed.map_view.mouse_world_scale;
                if ui.input.key_press(KEY_A) {
                    self.offset_world(Vec2::new(-pan_speed * scale, 0.0));
                } else if ui.input.key_press(KEY_D) {
                    self.offset_world(Vec2::new(pan_speed * scale, 0.0));
                }
                if ui.input.key_press(KEY_W) {
                    self.offset_world(Vec2::new(0.0, -pan_speed * scale));
                } else if ui.input.key_press(KEY_S) {
                    self.offset_world(Vec2::new(0.0, pan_speed * scale));
                }
            }
        }

        if ui.check_active_item(map_view_id) && self.container_panned.is_none() {
            // release mouse
            if !ui.mouse_button(0) {
                if self.map().ed.map_view.active_op == ActiveOp::BrushDraw {
                    let action =
                        crate::history::BrushDrawAction::new(self.map(), self.map().selected_group);
                    // Avoid recording tile draw action when placing quads only
                    if !crate::history::EditorAction::is_empty(&action) {
                        self.record_action(crate::history::HistoryType::Editor, Box::new(action));
                    }
                }
                self.map_mut().ed.map_view.active_op = ActiveOp::None;
                ui.set_active_item(None);
            }
        }

        if !self.show_picker
            && let Some(group) = self.map().selected_group()
            && group.borrow().use_clipping != 0
        {
            let map = self.map();
            let game_group = map.game_group.as_ref().unwrap().borrow();
            map.group_map_screen(ui.gfx, &game_group);
            let g = group.borrow();
            UiRect::new(
                g.clip_x as f32,
                g.clip_y as f32,
                g.clip_w as f32,
                g.clip_h as f32,
            )
            .draw_outline(ui.gfx, ColorRgba::new(1.0, 0.0, 0.0, 1.0));
        }

        if !self.show_picker {
            self.proof_mode_render_screen_sizes(ui);
        }

        if !self.show_picker
            && self.show_envelope_preview
            && self.active_envelope_preview != EnvelopePreview::None
        {
            if let Some(layer) = self.map().selected_layer_type(0, LAYERTYPE_QUADS) {
                self.do_quad_envelopes(ui, &layer);
            }
            self.active_envelope_preview = EnvelopePreview::None;
        }

        ui.map_screen();
    }

    /// The brush part of `CMapView::Render` (hot map view).
    fn map_view_brush_editing(
        &mut self,
        ui: &mut UiCtx<'_>,
        edit_layers: &[(i32, LayerRef)],
        wx: f32,
        wy: f32,
    ) {
        if self.show_picker {
            let layer = self.map().selected_layer(0);
            let map = self.map();
            let is = |l: Option<LayerRef>| {
                l.is_some_and(|l| layer.as_ref().is_some_and(|s| std::rc::Rc::ptr_eq(s, &l)))
            };
            use renet_map::mapitems::{
                LAYER_FRONT, LAYER_GAME, LAYER_SPEEDUP, LAYER_SWITCH, LAYER_TELE, LAYER_TUNE,
                NUM_LAYERS,
            };
            let layer_kind = if is(map.game_layer()) {
                LAYER_GAME
            } else if is(map.front_layer()) {
                LAYER_FRONT
            } else if is(map.switch_layer()) {
                LAYER_SWITCH
            } else if is(map.tele_layer()) {
                LAYER_TELE
            } else if is(map.speedup_layer()) {
                LAYER_SPEEDUP
            } else if is(map.tune_layer()) {
                LAYER_TUNE
            } else {
                NUM_LAYERS
            };

            use crate::explanations::Gametype;
            let gametype = match self.select_entities_image.as_str() {
                "DDNet" => Gametype::DDNet,
                "FNG" => Gametype::Fng,
                "Race" => Gametype::Race,
                "Vanilla" => Gametype::Vanilla,
                "blockworlds" => Gametype::Blockworlds,
                _ => Gametype::None,
            };

            if layer_kind != NUM_LAYERS {
                let tile = wx as i32 / 32 + wy as i32 / 32 * 16;
                if let Some(explanation) = crate::explanations::explain(gametype, tile, layer_kind)
                {
                    self.tooltip = crate::mapitems::layer::str_copy_sized(explanation, 256);
                }
            }
        }

        let map_view_id = self.ids.map_view;
        let num_edit_layers = edit_layers.len();
        if ui.check_active_item(map_view_id) {
            let start = self.map_view_start_w;
            let mut r = UiRect::new(start.x, start.y, wx - start.x, wy - start.y);
            if r.w < 0.0 {
                r.x += r.w;
                r.w = -r.w;
            }
            if r.h < 0.0 {
                r.y += r.h;
                r.h = -r.h;
            }

            match self.map().ed.map_view.active_op {
                ActiveOp::BrushDraw => {
                    if !self.brush.borrow().is_empty() {
                        // draw with brush
                        let brush_layers = self.brush.borrow().layers.clone();
                        for (k, (_, layer)) in edit_layers.iter().enumerate() {
                            let brush_layer = &brush_layers[k % brush_layers.len()];
                            if layer.borrow().type_ != brush_layer.borrow().type_ {
                                continue;
                            }
                            if layer.borrow().type_ == LAYERTYPE_TILES {
                                let ok = {
                                    let l = layer.borrow();
                                    let b = brush_layer.borrow();
                                    let (l, b) = (l.tiles().unwrap(), b.tiles().unwrap());
                                    (!l.has_tele || b.has_tele)
                                        && (!l.has_speedup || b.has_speedup)
                                        && (!l.has_front || b.has_front)
                                        && (!l.has_game || b.has_game)
                                        && (!l.has_switch || b.has_switch)
                                        && (!l.has_tune || b.has_tune)
                                };
                                if ok {
                                    self.brush_draw(layer, brush_layer, Vec2::new(wx, wy));
                                }
                            } else {
                                self.brush_draw(layer, brush_layer, Vec2::new(wx, wy));
                            }
                        }
                    }
                }
                ActiveOp::BrushGrab => {
                    if !ui.mouse_button(0) {
                        let quad_layer = self.map().selected_layer_type(0, LAYERTYPE_QUADS);
                        if ui.input.shift_is_pressed()
                            && let Some(ql) = quad_layer
                        {
                            self.map_mut().deselect_quads();
                            let n = ql.borrow().quads().unwrap().quads.len();
                            for i in 0..n {
                                let p = ql.borrow().quads().unwrap().quads[i].points[4];
                                let pos = Vec2::new(fx2f(p.x), fx2f(p.y));
                                if r.inside(pos) && !self.map().is_quad_selected(i as i32) {
                                    self.map_mut().toggle_select_quad(i as i32);
                                }
                            }
                        } else {
                            // TODO: do all layers
                            let brush = self.brush.clone();
                            let mut grabs = 0;
                            for (_, layer) in edit_layers {
                                grabs += self.brush_grab(layer, &brush, r);
                            }
                            if grabs == 0 {
                                self.brush.borrow_mut().clear();
                            }

                            // Close the tile picker after grabbing brush if it was toggled open
                            self.show_picker_toggle = false;
                            self.map_mut().deselect_quads();
                            self.map_mut().deselect_quad_points();
                        }
                    } else {
                        if let Some((_, l)) = edit_layers.first() {
                            self.brush_selecting(ui, l, r);
                        }
                        ui.map_screen();
                    }
                }
                ActiveOp::BrushPaint => {
                    if !ui.mouse_button(0) {
                        let brush_layers = self.brush.borrow().layers.clone();
                        let empty = brush_layers.is_empty();
                        for (k, (_, layer)) in edit_layers.iter().enumerate() {
                            let mut brush_index = k;
                            if brush_layers.len() != num_edit_layers {
                                brush_index = 0;
                            }
                            let brush_layer = if empty {
                                None
                            } else {
                                Some(&brush_layers[brush_index])
                            };
                            self.fill_selection(layer, empty, brush_layer, r);
                        }
                        let action = crate::history::BrushDrawAction::new(
                            self.map(),
                            self.map().selected_group,
                        );
                        self.record_action(crate::history::HistoryType::Editor, Box::new(action));
                    } else {
                        if let Some((_, l)) = edit_layers.first() {
                            self.brush_selecting(ui, l, r);
                        }
                        ui.map_screen();
                    }
                }
                _ => {}
            }
        } else {
            if ui.mouse_button(1) {
                self.brush.borrow_mut().clear();
            }

            if !ui.input.modifier_is_pressed()
                && ui.mouse_button(0)
                && self.map().ed.map_view.active_op == ActiveOp::None
                && !self.map().ed.quad_knife.active
            {
                ui.set_active_item(Some(map_view_id));

                if self.brush.borrow().is_empty() {
                    self.map_mut().ed.map_view.active_op = ActiveOp::BrushGrab;
                } else {
                    self.map_mut().ed.map_view.active_op = ActiveOp::BrushDraw;
                    let brush_layers = self.brush.borrow().layers.clone();
                    for (k, (_, layer)) in edit_layers.iter().enumerate() {
                        let mut brush_index = k;
                        if brush_layers.len() != num_edit_layers {
                            brush_index = 0;
                        }
                        let brush_layer = &brush_layers[brush_index];
                        if layer.borrow().type_ == brush_layer.borrow().type_ {
                            self.brush_place(layer, brush_layer, Vec2::new(wx, wy));
                        }
                    }
                }

                if ui.input.shift_is_pressed()
                    && self.map().selected_layer_type(0, LAYERTYPE_TILES).is_some()
                {
                    self.map_mut().ed.map_view.active_op = ActiveOp::BrushPaint;
                }
            }

            if !self.brush.borrow().is_empty() {
                let has_tiles = self
                    .brush
                    .borrow()
                    .layers
                    .iter()
                    .any(|l| l.borrow().type_ == LAYERTYPE_TILES);
                {
                    let mut b = self.brush.borrow_mut();
                    if has_tiles {
                        b.offset_x = -((wx / 32.0) as i32) * 32;
                        b.offset_y = -((wy / 32.0) as i32) * 32;
                    } else {
                        b.offset_x = -(wx as i32);
                        b.offset_y = -(wy as i32);
                    }
                }

                if !self.show_picker
                    && let Some(group) = self.map().selected_group()
                {
                    {
                        let g = group.borrow();
                        let mut b = self.brush.borrow_mut();
                        b.offset_x += g.offset_x;
                        b.offset_y += g.offset_y;
                        b.parallax_x = g.parallax_x;
                        b.parallax_y = g.parallax_y;
                    }
                    let brush = self.brush.clone();
                    self.render_group_ex(ui, &brush.borrow(), self.map(), false);

                    let (w, h) = brush.borrow().get_size();
                    UiRect::new(0.0, 0.0, w, h)
                        .draw_outline(ui.gfx, ColorRgba::new(1.0, 1.0, 1.0, 1.0));
                }
            }
        }
    }

    /// The tooltip part of the brush editing of `CMapView::Render`.
    fn map_view_brush_tooltip(&mut self) {
        if self.show_picker {
            return;
        }
        let tooltip = if self.brush.borrow().is_empty()
            && self.map().selected_layer_type(0, LAYERTYPE_QUADS).is_some()
        {
            "Use left mouse button to drag and create a brush. Hold shift to select multiple quads. Press R to rotate selected quads. Use ctrl+right click to select layer."
        } else if self.brush.borrow().is_empty() {
            if self.config().ed_layer_selector != 0 {
                "Use left mouse button to drag and create a brush. Use ctrl+right click to select layer of hovered tile."
            } else {
                "Use left mouse button to drag and create a brush."
            }
        } else {
            // Alt behavior handled in CEditor::MouseAxisLock
            "Use left mouse button to paint with the brush. Right click to clear the brush. Hold Alt to lock the mouse movement to a single axis."
        };
        self.tooltip = tooltip.to_string();
    }

    /// `CMapView::UpdateMouseWorld`.
    pub(crate) fn update_mouse_world(&mut self, ui: &mut UiCtx<'_>) {
        let pos = ui.updated_mouse_pos();
        let delta = ui.updated_mouse_delta();
        let ww = ui.gfx.window_width() as f32;
        let wh = ui.gfx.window_height() as f32;

        let map = self.map();
        let rect = map
            .selected_group()
            .map(|g| group_mapping(ui.gfx, &g.borrow(), &map.ed.map_view, map.preview_zoom));
        let mut no_para = Vec2::new(-1.0, -1.0);
        for group in &map.groups {
            let group = group.borrow();
            if !group.game_group {
                continue;
            }
            let r = group_mapping(ui.gfx, &group, &map.ed.map_view, map.preview_zoom);
            no_para.x = r.top_left.x + r.width() * (pos.x / ww);
            no_para.y = r.top_left.y + r.height() * (pos.y / wh);
        }

        let state = &mut self.map_mut().ed.map_view;
        if let Some(r) = rect {
            let world_width = r.width();
            let world_height = r.height();
            state.mouse_world_scale = world_width / ww;
            state.mouse_world_pos.x = r.top_left.x + world_width * (pos.x / ww);
            state.mouse_world_pos.y = r.top_left.y + world_height * (pos.y / wh);
            state.mouse_delta_world.x = delta.x * (world_width / ww);
            state.mouse_delta_world.y = delta.y * (world_height / wh);
        } else {
            state.mouse_world_pos = Vec2::new(-1.0, -1.0);
            state.mouse_delta_world = Vec2::new(0.0, 0.0);
        }
        state.mouse_world_no_para_pos = no_para;
    }

    /// `CMapView::ResetMouseDeltaWorld`.
    pub(crate) fn reset_mouse_delta_world(&mut self) {
        self.map_mut().ed.map_view.mouse_delta_world = Vec2::new(0.0, 0.0);
    }

    /// `CMapView::MouseWorldPos`.
    pub(crate) fn mouse_world_pos(&self) -> Vec2 {
        self.map().ed.map_view.mouse_world_pos
    }

    /// `CMapView::ResetZoom`.
    pub(crate) fn reset_zoom(&mut self) {
        let now = self.global_time();
        let smooth = self.config().ed_smooth_zoom_time;
        let view = &mut self.map_mut().ed.map_view;
        view.editor_offset = Vec2::new(0.0, 0.0);
        view.zoom.set_value(100.0, now, smooth);
    }

    /// `CMapView::IsFocused`.
    pub(crate) fn map_view_is_focused(&self) -> bool {
        let target = if self.proof_mode_is_menu() {
            self.proof_mode_current_menu_background_position()
        } else {
            Vec2::new(0.0, 0.0)
        };
        self.map().ed.map_view.world_offset == target
    }

    /// `CMapView::Focus`.
    pub(crate) fn map_view_focus(&mut self) {
        let target = if self.proof_mode_is_menu() {
            self.proof_mode_current_menu_background_position()
        } else {
            Vec2::new(0.0, 0.0)
        };
        self.map_mut().ed.map_view.world_offset = target;
    }

    /// `CMapView::OffsetWorld`.
    pub(crate) fn offset_world(&mut self, offset: Vec2) {
        let v = &mut self.map_mut().ed.map_view;
        v.world_offset = v.world_offset + offset;
    }

    /// `CMapView::OffsetEditor`.
    pub(crate) fn offset_editor(&mut self, offset: Vec2) {
        let v = &mut self.map_mut().ed.map_view;
        v.editor_offset = v.editor_offset + offset;
    }

    /// `CMapView::ZoomMouseTarget`.
    fn zoom_mouse_target(&mut self, ui: &mut UiCtx<'_>, zoom_factor: f32) {
        // zoom to the current mouse position
        // get absolute mouse position
        let view = &self.map().ed.map_view;
        let rect = map_screen_to_world(
            view.world_offset.x,
            view.world_offset.y,
            100.0,
            100.0,
            100.0,
            0.0,
            0.0,
            ui.gfx.screen_aspect(),
            view.world_zoom,
        );
        let world_width = rect.width();
        let world_height = rect.height();
        let screen = ui.screen();
        let mouse_world_x = rect.top_left.x + world_width * (ui.mouse_x() / screen.w);
        let mouse_world_y = rect.top_left.y + world_height * (ui.mouse_y() / screen.h);

        // adjust camera
        let offset = view.world_offset;
        self.offset_world(Vec2::new(
            (mouse_world_x - offset.x) * (1.0 - zoom_factor),
            (mouse_world_y - offset.y) * (1.0 - zoom_factor),
        ));
    }

    /// `CMapView::UpdateZoom`.
    pub(crate) fn update_zoom(&mut self, ui: &mut UiCtx<'_>) {
        let now = self.global_time();
        let limit = self.config().ed_limit_max_zoom_level != 0;
        let zoom_target = self.config().ed_zoom_target != 0;
        let zoom = &mut self.map_mut().ed.map_view.zoom;
        let old_level = zoom.value();
        let updated = zoom.update_value(now);
        zoom.set_value_range(10.0, if limit { 2000.0 } else { f32::MAX });
        let new_level = zoom.value();
        if updated && zoom_target {
            self.zoom_mouse_target(ui, new_level / old_level);
        }
        self.map_mut().ed.map_view.world_zoom = new_level / 100.0;
    }

    // ---- CMapGrid --------------------------------------------------------

    /// `CMapGrid::GridLineDistance`.
    pub(crate) fn grid_line_distance(&self) -> i32 {
        let z = self.map().ed.map_view.zoom.value();
        if z <= 10.0 {
            4
        } else if z <= 50.0 {
            8
        } else if z <= 100.0 {
            16
        } else if z <= 250.0 {
            32
        } else if z <= 450.0 {
            64
        } else if z <= 850.0 {
            128
        } else if z <= 1550.0 {
            256
        } else {
            512
        }
    }

    /// `CMapGrid::Render`.
    fn map_grid_render(&self, ui: &mut UiCtx<'_>) {
        let map = self.map();
        if !map.ed.map_grid.grid_active {
            return;
        }
        let Some(group) = map.selected_group() else {
            return;
        };
        let group = group.borrow();
        map.group_map_screen(ui.gfx, &group);
        let group_rect = group_mapping(ui.gfx, &group, &map.ed.map_view, map.preview_zoom);
        let screen_rect = ui.gfx.screen();

        let line_distance = self.grid_line_distance();
        let grid_factor = map.ed.map_grid.grid_factor;

        let x_offset = (group_rect.top_left.x / line_distance as f32) as i32;
        let y_offset = (group_rect.top_left.y / line_distance as f32) as i32;
        let x_grid_offset = x_offset % grid_factor;
        let y_grid_offset = y_offset % grid_factor;

        let num_columns = (screen_rect.width() / line_distance as f32).ceil() as i32 + 1;
        let num_rows = (screen_rect.height() / line_distance as f32).ceil() as i32 + 1;

        let gfx = &mut *ui.gfx;
        gfx.texture_clear();

        let mut batch = LineItemBatch::default();
        let mut pass = |gfx: &mut Graphics, major: bool, color: ColorRgba| {
            gfx.lines_batch_begin(&mut batch);
            gfx.set_color(color);
            for y in 0..num_rows {
                if (((y + y_grid_offset) % grid_factor) == 0) != major {
                    continue;
                }
                let pos_y = (line_distance * (y + y_offset)) as f32;
                let line = LineItem::new(
                    screen_rect.top_left.x,
                    pos_y,
                    screen_rect.bottom_right.x,
                    pos_y,
                );
                gfx.lines_batch_draw(&mut batch, &[line]);
            }
            for x in 0..num_columns {
                if (((x + x_grid_offset) % grid_factor) == 0) != major {
                    continue;
                }
                let pos_x = (line_distance * (x + x_offset)) as f32;
                let line = LineItem::new(
                    pos_x,
                    screen_rect.top_left.y,
                    pos_x,
                    screen_rect.bottom_right.y,
                );
                gfx.lines_batch_draw(&mut batch, &[line]);
            }
            gfx.lines_batch_end(&mut batch);
        };
        if grid_factor > 1 {
            pass(gfx, false, ColorRgba::new(1.0, 1.0, 1.0, 0.15));
        }
        pass(gfx, true, ColorRgba::new(1.0, 0.3, 0.3, 0.3));
    }

    // ---- CProofMode ------------------------------------------------------

    /// `CProofMode::InitMenuBackgroundPositions`.
    pub(crate) fn proof_mode_init_menu_background_positions(&mut self) {
        let positions = generate_menu_background_positions();
        let map = self.map_mut();
        let mut v: Vec<Vec2> = positions.to_vec();
        if let Some(game) = map.game_layer() {
            let game = game.borrow();
            let t = game.tiles().unwrap();
            for y in 0..t.height {
                let mut x = 0;
                while x < t.width {
                    let tile = t.tile(x, y);
                    let index = tile.index as i32;
                    if (TILE_TIME_CHECKPOINT_FIRST..=TILE_TIME_CHECKPOINT_LAST).contains(&index) {
                        let array_index =
                            (index - TILE_TIME_CHECKPOINT_FIRST).clamp(0, NUM_POS as i32) as usize;
                        if array_index < v.len() {
                            v[array_index] =
                                Vec2::new(x as f32 * 32.0 + 16.0, y as f32 * 32.0 + 16.0);
                        }
                    }
                    x += tile.skip as i32;
                    x += 1;
                }
            }
        }

        let mut collisions = vec![Vec::new(); v.len()];
        for i in 0..v.len() {
            for j in i + 1..v.len() {
                if distance(v[i], v[j]) < 0.001 {
                    collisions[i].push(j as i32);
                }
            }
        }
        map.ed.proof_mode.menu_background_positions = v;
        map.ed.proof_mode.menu_background_collisions = collisions;
    }

    pub(crate) fn proof_mode_is_enabled(&self) -> bool {
        self.map().ed.proof_mode.proof_borders != ProofBorder::Off
    }

    pub(crate) fn proof_mode_is_menu(&self) -> bool {
        self.map().ed.proof_mode.proof_borders == ProofBorder::Menu
    }

    pub(crate) fn proof_mode_is_ingame(&self) -> bool {
        self.map().ed.proof_mode.proof_borders == ProofBorder::Ingame
    }

    /// `CProofMode::Toggle`.
    pub(crate) fn proof_mode_toggle(&mut self) {
        let p = &mut self.map_mut().ed.proof_mode.proof_borders;
        *p = if *p == ProofBorder::Off {
            ProofBorder::Ingame
        } else {
            ProofBorder::Off
        };
    }

    pub(crate) fn proof_mode_set_ingame(&mut self) {
        self.map_mut().ed.proof_mode.proof_borders = ProofBorder::Ingame;
    }

    pub(crate) fn proof_mode_set_menu(&mut self) {
        self.map_mut().ed.proof_mode.proof_borders = ProofBorder::Menu;
        self.proof_mode_init_menu_background_positions();
    }

    pub(crate) fn proof_mode_current_menu_background_position(&self) -> Vec2 {
        let p = &self.map().ed.proof_mode;
        p.menu_background_positions[p.current_menu_proof_index as usize]
    }

    pub(crate) fn proof_mode_position_name(index: i32) -> &'static str {
        MENU_BACKGROUND_POSITION_NAMES[index as usize]
    }

    /// `CProofMode::RenderScreenSizes`.
    fn proof_mode_render_screen_sizes(&self, ui: &mut UiCtx<'_>) {
        if !self.proof_mode_is_enabled() {
            return;
        }
        let map = self.map();
        let world_offset = map.ed.map_view.world_offset;
        let is_menu = self.proof_mode_is_menu();
        let game_group = map.game_group.as_ref().unwrap().borrow();
        map.group_map_screen(ui.gfx, &game_group);

        let gfx = &mut *ui.gfx;
        gfx.texture_clear();
        gfx.lines_begin();

        // possible screen sizes (white border)
        let mut last = ScreenRect::new(0.0, 0.0, 0.0, 0.0);
        let start = 1.0f32; // 9.0f/16.0f;
        let end = 16.0f32 / 9.0;
        let num_steps = 20;
        let zoom = if is_menu { 0.7 } else { 1.0 };
        for i in 0..=num_steps {
            let aspect = start + (end - start) * (i as f32 / num_steps as f32);
            let r = map_screen_to_world(
                world_offset.x,
                world_offset.y,
                100.0,
                100.0,
                100.0,
                0.0,
                0.0,
                aspect,
                zoom,
            );
            let (tl, br) = (r.top_left, r.bottom_right);
            if i == 0 {
                gfx.lines_draw(&[
                    LineItem::new(tl.x, tl.y, br.x, tl.y),
                    LineItem::new(tl.x, br.y, br.x, br.y),
                ]);
            }
            if i != 0 {
                let (ltl, lbr) = (last.top_left, last.bottom_right);
                gfx.lines_draw(&[
                    LineItem::new(tl.x, tl.y, ltl.x, ltl.y),
                    LineItem::new(br.x, tl.y, lbr.x, ltl.y),
                    LineItem::new(tl.x, br.y, ltl.x, lbr.y),
                    LineItem::new(br.x, br.y, lbr.x, lbr.y),
                ]);
            }
            if i == num_steps {
                gfx.lines_draw(&[
                    LineItem::new(tl.x, tl.y, tl.x, br.y),
                    LineItem::new(br.x, tl.y, br.x, br.y),
                ]);
            }
            last = r;
        }
        gfx.lines_end();

        // two screen sizes (green and red border)
        gfx.set_color_rgba(1.0, 0.0, 0.0, 1.0);
        let aspects = [4.0f32 / 3.0, 16.0 / 10.0];
        let colors = [
            ColorRgba::new(1.0, 0.0, 0.0, 1.0),
            ColorRgba::new(0.0, 1.0, 0.0, 1.0),
        ];
        for pass in 0..2 {
            let r = map_screen_to_world(
                world_offset.x,
                world_offset.y,
                100.0,
                100.0,
                100.0,
                0.0,
                0.0,
                aspects[pass],
                zoom,
            );
            UiRect::new(r.top_left.x, r.top_left.y, r.width(), r.height())
                .draw_outline(gfx, colors[pass]);
        }

        // tee position (blue circle) and other screen positions
        gfx.texture_clear();
        gfx.quads_begin();
        gfx.set_color_rgba(0.0, 0.0, 1.0, 0.3);
        gfx.draw_circle(world_offset.x, world_offset.y - 3.0, 20.0, 32);

        if is_menu {
            gfx.set_color_rgba(0.0, 1.0, 0.0, 0.3);
            let p = &map.ed.proof_mode;
            let positions = &p.menu_background_positions;
            let current = positions[p.current_menu_proof_index as usize];
            let mut skip = [false; NUM_POS];
            for i in 0..positions.len() {
                if skip[i] {
                    continue;
                }
                for &k in &p.menu_background_collisions[i] {
                    skip[k as usize] = true;
                }
                let pos = positions[i] + (world_offset - current);
                if pos == world_offset {
                    continue;
                }
                gfx.draw_circle(pos.x, pos.y - 3.0, 20.0, 32);
            }
        }
        gfx.quads_end();
    }
}
