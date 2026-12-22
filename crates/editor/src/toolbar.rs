//! Port of the frame of `CEditor` (`Render`) and its bars: `DoMapTabs`,
//! `DoToolbarLayers/Images/Sounds`, `RenderModebar`, `RenderStatusbar`,
//! `RenderTooltip`, `DoEditorDragBar`, `RenderMenubar`, `UpdateBrushPicker`,
//! `RenderPressedKeys`, `RenderSavingIndicator`, `UpdateColorPipette`,
//! `RenderMousePointer`, `RenderImagesList`, `RenderSelectedImage`,
//! `RenderSounds` and `DoColorPickerButton`.

use renet_console::keys::*;
use renet_graphics::Corners;
use renet_graphics::{ColorRgba, LineItem, QuadItem, TextureHandle};
use renet_map::mapitems::{LAYERTYPE_QUADS, LAYERTYPE_SOUNDS, LAYERTYPE_TILES};
use renet_text::{TEXTALIGN_ML, TEXTALIGN_MR, TextCursor};
use renet_ui::font_icon;
use renet_ui::{
    BUTTONFLAG_ALL, BUTTONFLAG_LEFT, BUTTONFLAG_MIDDLE, BUTTONFLAG_RIGHT, HOTKEY_ESCAPE,
    LabelProperties, LineInput, PopupMenuProperties, ProgressSpinnerProperties, ScrollHere,
    ScrollRegionParams, UiCtx, UiId, UiRect,
};

use crate::editor::{
    CURSOR_NORMAL, CURSOR_RESIZE_H, CURSOR_RESIZE_V, DIALOG_MAPSETTINGS_ERROR, DIALOG_NONE,
    DragSide, Editor, ExtraEditor, MODE_IMAGES, MODE_LAYERS, MODE_SOUNDS, NUM_MODES, ShowTile,
    UnusedEntities,
};
use crate::editor_ui::FONT_SIZE_MENU;
use crate::quick_actions::QuickAction;

/// `color_parse<ColorRGBA>`.
fn color_parse_rgba(s: &str) -> Option<ColorRgba> {
    if s.is_empty() || !s.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    // `str_toulong_base`: saturates on overflow like `strtoul`
    let num = u64::from_str_radix(s, 16)
        .unwrap_or(u64::MAX)
        .min(u32::MAX as u64) as u32;
    let f = |v: u32| v as f32 / 255.0;
    match s.len() {
        3 => Some(ColorRgba::new(
            f(((num >> 8) & 0x0F) + ((num >> 4) & 0xF0)),
            f(((num >> 4) & 0x0F) + (num & 0xF0)),
            f((num & 0x0F) + ((num << 4) & 0xF0)),
            1.0,
        )),
        4 => Some(ColorRgba::new(
            f(((num >> 12) & 0x0F) + ((num >> 8) & 0xF0)),
            f(((num >> 8) & 0x0F) + ((num >> 4) & 0xF0)),
            f(((num >> 4) & 0x0F) + (num & 0xF0)),
            f((num & 0x0F) + ((num << 4) & 0xF0)),
        )),
        6 => Some(ColorRgba::new(
            f((num >> 16) & 0xFF),
            f((num >> 8) & 0xFF),
            f(num & 0xFF),
            1.0,
        )),
        8 => Some(ColorRgba::new(
            f((num >> 24) & 0xFF),
            f((num >> 16) & 0xFF),
            f((num >> 8) & 0xFF),
            f(num & 0xFF),
        )),
        _ => None,
    }
}

/// `str_time_float(Secs, ETimeFormat::HOURS)`.
fn str_time_float_hours(secs: f32) -> String {
    let c = ((secs as f64) * 50.0).round() as i64 * 2;
    const HOUR: i64 = 60 * 60 * 100;
    const MIN: i64 = 60 * 100;
    const SEC: i64 = 100;
    if c >= HOUR {
        format!(
            "{:02}:{:02}:{:02}",
            c / HOUR,
            (c % HOUR) / MIN,
            (c % MIN) / SEC
        )
    } else {
        format!("{:02}:{:02}", c / MIN, (c % MIN) / SEC)
    }
}

/// `pack_alpha_last`.
fn pack_alpha_last(c: ColorRgba, alpha: bool) -> u32 {
    renet_ui::color::pack_alpha_last(c, alpha)
}

impl Editor {
    /// No dialog and no active line input: keyboard shortcuts are allowed.
    pub(crate) fn shortcuts_allowed(&self) -> bool {
        self.dialog == DIALOG_NONE && LineInput::active_input().is_none()
    }

    /// `Render`.
    pub(crate) fn render(&mut self, ui: &mut UiCtx<'_>) {
        // basic start
        ui.gfx.clear(0.0, 0.0, 0.0, false);
        let mut view = ui.screen();
        ui.map_screen();
        self.cursor_type = CURSOR_NORMAL;

        let width = view.w;
        let height = view.h;

        // reset tip
        self.tooltip.clear();

        // render checker
        Self::render_background(ui, view, self.checker_texture, 32.0, 1.0);

        self.update_brush_picker(ui);

        let mut menu_bar = UiRect::default();
        let mut mode_bar = UiRect::default();
        let mut tool_bar = UiRect::default();
        let mut status_bar = UiRect::default();
        let mut extra_editor = UiRect::default();
        let mut tool_box = UiRect::default();
        if self.gui_active {
            (menu_bar, view) = view.h_split_top(20.0);
            (tool_bar, view) = view.h_split_top(78.0);
            (tool_box, view) = view.v_split_left(self.tool_box_width);

            (view, status_bar) = view.h_split_bottom(16.0);
            if !self.show_picker && self.active_extra_editor != ExtraEditor::None {
                (view, extra_editor) = view
                    .h_split_bottom(self.extra_editor_splits[self.active_extra_editor as usize]);
            }
        } else {
            // hack to get keyboard inputs from toolbar even when GUI is not active
            tool_bar = UiRect::new(-100.0, -100.0, 50.0, 50.0);
        }

        //	a little hack for now
        if self.mode == MODE_LAYERS {
            self.map_view_render(ui, view);
        }

        if self.shortcuts_allowed() {
            // handle undo/redo hotkeys
            if ui.check_active_item_none() {
                let m = ui.input.modifier_is_pressed();
                let s = ui.input.shift_is_pressed();
                if ui.input.key_press(KEY_Z) && m && !s {
                    let h = self.active_history();
                    self.history_undo(h);
                }
                if (ui.input.key_press(KEY_Y) && m) || (ui.input.key_press(KEY_Z) && m && s) {
                    let h = self.active_history();
                    self.history_redo(h);
                }
            }

            // handle brush save/load hotkeys
            for i in KEY_1..=KEY_0 {
                if ui.input.key_press(i) {
                    let slot = (i - KEY_1) as usize;
                    if ui.input.modifier_is_pressed() && !self.brush.borrow().is_empty() {
                        log::info!(target: "editor", "saving current brush to {slot}");
                        self.saved_brushes[slot] = Some(self.brush.borrow().duplicate().into_ref());
                    } else if let Some(saved) = &self.saved_brushes[slot] {
                        log::info!(target: "editor", "loading brush from slot {slot}");
                        self.brush = saved.borrow().duplicate().into_ref();
                    }
                }
            }
        }

        let background_brightness = 0.26;
        let background_scale = 80.0;
        let noise = self.data_image(renet_protocol::data::IMAGE_BACKGROUND_NOISE);

        if self.gui_active {
            Self::render_background(
                ui,
                menu_bar,
                TextureHandle::default(),
                background_scale,
                0.0,
            );
            menu_bar = menu_bar.margin(2.0);

            Self::render_background(ui, tool_box, noise, background_scale, background_brightness);
            tool_box = tool_box.margin(2.0);

            Self::render_background(ui, tool_bar, noise, background_scale, background_brightness);
            tool_bar = tool_bar.margin(2.0);
            (mode_bar, tool_bar) = tool_bar.v_split_left(self.tool_box_width);

            Self::render_background(
                ui,
                status_bar,
                noise,
                background_scale,
                background_brightness,
            );
            status_bar = status_bar.margin(2.0);
        }

        // do the toolbar
        {
            let map_tabs;
            (map_tabs, tool_bar) = tool_bar.h_split_top(20.0);
            (_, tool_bar) = tool_bar.h_split_top(5.0);
            self.do_map_tabs(ui, map_tabs);
            if self.mode == MODE_LAYERS {
                self.do_toolbar_layers(ui, tool_bar);
            } else if self.mode == MODE_IMAGES {
                self.do_toolbar_images(ui, tool_bar);
            } else if self.mode == MODE_SOUNDS {
                self.do_toolbar_sounds(ui, tool_bar);
            }
        }

        if self.dialog == DIALOG_NONE {
            let mod_pressed = ui.input.modifier_is_pressed();
            let shift_pressed = ui.input.shift_is_pressed();
            let alt_pressed = ui.input.alt_is_pressed();

            if LineInput::active_input().is_none() {
                // ctrl+a to append map
                if ui.input.key_press(KEY_A) && mod_pressed {
                    self.qa_call(ui, QuickAction::AppendMap);
                }
            }

            // ctrl+n to create new map
            if ui.input.key_press(KEY_N) && mod_pressed {
                self.qa_call(ui, QuickAction::NewMap);
            }
            // ctrl+o or ctrl+l to open
            if (ui.input.key_press(KEY_O) || ui.input.key_press(KEY_L)) && mod_pressed {
                if shift_pressed {
                    if !self.qa_disabled(QuickAction::LoadIngameMap) {
                        self.qa_call(ui, QuickAction::LoadIngameMap);
                    }
                } else {
                    self.qa_call(ui, QuickAction::LoadMap);
                }
            }

            // ctrl+shift+alt+s to save copy
            if ui.input.key_press(KEY_S) && mod_pressed && shift_pressed && alt_pressed {
                self.qa_call(ui, QuickAction::SaveCopy);
            }
            // ctrl+shift+s to save as
            else if ui.input.key_press(KEY_S) && mod_pressed && shift_pressed {
                self.qa_call(ui, QuickAction::SaveAs);
            }
            // ctrl+s to save
            else if ui.input.key_press(KEY_S) && mod_pressed {
                self.qa_call(ui, QuickAction::Save);
            }
        }

        if self.gui_active {
            let mut drag_bar;
            (tool_box, drag_bar) = tool_box.v_split_right(1.0);
            drag_bar.x -= 2.0;
            drag_bar.w += 4.0;
            let mut w = self.tool_box_width;
            self.do_editor_drag_bar(
                ui,
                tool_box,
                &drag_bar,
                DragSide::Right,
                &mut w,
                100.0,
                400.0,
            );
            self.tool_box_width = w;

            if self.mode == MODE_LAYERS {
                self.render_layers(ui, tool_box);
            } else if self.mode == MODE_IMAGES {
                self.render_images_list(ui, tool_box);
                self.render_selected_image(ui, view);
            } else if self.mode == MODE_SOUNDS {
                self.render_sounds(ui, tool_box);
            }
        }

        ui.map_screen();

        let mut tooltip_rect = UiRect::default();
        if self.gui_active {
            self.render_menubar(ui, menu_bar);
            self.render_modebar(ui, mode_bar);
            if !self.show_picker {
                if self.active_extra_editor != ExtraEditor::None {
                    Self::render_background(
                        ui,
                        extra_editor,
                        noise,
                        background_scale,
                        background_brightness,
                    );
                    extra_editor = extra_editor.h_margin(2.0);
                    (extra_editor, _) = extra_editor.v_split_right(2.0);
                }

                match self.active_extra_editor {
                    ExtraEditor::Envelopes => self.render_envelope_editor(ui, extra_editor),
                    ExtraEditor::ServerSettings => {
                        let last = self.show_server_settings_editor_last;
                        self.render_server_settings_editor(ui, extra_editor, last);
                    }
                    ExtraEditor::History => self.render_editor_history(ui, extra_editor),
                    ExtraEditor::None => {}
                }
                self.show_server_settings_editor_last =
                    self.active_extra_editor == ExtraEditor::ServerSettings;
                let _ = extra_editor;
            }
            tooltip_rect = self.render_statusbar(ui, status_bar);
        }

        self.render_pressed_keys(ui, view);
        self.render_saving_indicator(ui, view);

        if self.dialog == DIALOG_MAPSETTINGS_ERROR {
            ui.set_hot_item(Some(self.ids.null_ui_target));
            self.render_map_settings_error_dialog(ui);
        }

        if self.popup_event_activated {
            const POPUP_WIDTH: f32 = 400.0;
            const POPUP_HEIGHT: f32 = 150.0;
            crate::popups::do_popup_event(
                self,
                ui,
                width / 2.0 - POPUP_WIDTH / 2.0,
                height / 2.0 - POPUP_HEIGHT / 2.0,
                POPUP_WIDTH,
                POPUP_HEIGHT,
            );
            self.popup_event_activated = false;
        }

        if self.dialog == DIALOG_NONE && !ui.is_popup_hovered() && ui.mouse_inside(&view) {
            let now = self.global_time();
            let smooth = self.config().ed_smooth_zoom_time;
            // handle zoom hotkeys
            if LineInput::active_input().is_none() {
                // one keypress should be equivalent to zooming
                // three times using mousewheel: 1.1^3 = 1.331
                if ui.input.key_press(KEY_KP_MINUS) {
                    self.map_mut()
                        .ed
                        .map_view
                        .zoom
                        .scale_value(1.331, now, smooth);
                }
                if ui.input.key_press(KEY_KP_PLUS) {
                    self.map_mut()
                        .ed
                        .map_view
                        .zoom
                        .scale_value(1.0 / 1.331, now, smooth);
                }
                if ui.input.key_press(KEY_KP_MULTIPLY) {
                    self.reset_zoom();
                }
            }

            if self.brush.borrow().is_empty() || !ui.input.shift_is_pressed() {
                if ui.input.key_press(KEY_MOUSE_WHEEL_DOWN) {
                    self.map_mut()
                        .ed
                        .map_view
                        .zoom
                        .scale_value(1.1, now, smooth);
                }
                if ui.input.key_press(KEY_MOUSE_WHEEL_UP) {
                    self.map_mut()
                        .ed
                        .map_view
                        .zoom
                        .scale_value(1.0 / 1.1, now, smooth);
                }
            }
            if !self.brush.borrow().is_empty() {
                let mut has_tile_adjust_layer = false;
                let mut has_speedup_layer = false;
                for layer in &self.brush.borrow().layers {
                    let layer = layer.borrow();
                    if let Some(t) = layer.tiles() {
                        has_tile_adjust_layer |= t.has_tele || t.has_switch || t.has_tune;
                        has_speedup_layer |= t.has_speedup;
                    }
                }
                if has_tile_adjust_layer {
                    self.tooltip = "Use Shift+Mouse wheel up/down to adjust the tile numbers. Use Ctrl+F to change all tile numbers to the first unused number.".to_string();
                } else if has_speedup_layer {
                    self.tooltip = "Use Shift+Mouse wheel up/down to adjust the angle.".to_string();
                }
                if ui.input.shift_is_pressed() {
                    let adjust_modifiers = if ui.input.modifier_is_pressed() {
                        if ui.input.alt_is_pressed() { 2 } else { 1 }
                    } else {
                        0
                    };
                    if ui.input.key_press(KEY_MOUSE_WHEEL_DOWN) {
                        self.adjust_brush_special_tiles(false, adjust_modifiers, -1);
                    }
                    if ui.input.key_press(KEY_MOUSE_WHEEL_UP) {
                        self.adjust_brush_special_tiles(false, adjust_modifiers, 1);
                    }
                }

                // Use ctrl+f to replace number in brush with next free
                if ui.input.modifier_is_pressed() && ui.input.key_press(KEY_F) {
                    self.adjust_brush_special_tiles(true, 0, 0);
                }
            }
        }

        self.render_file_browser(ui);
        self.prompt_render(ui);
        self.font_typer_render(ui);

        self.update_zoom(ui);

        // Cancel color pipette with escape before closing popup menus with escape
        if self.color_pipette_active && ui.consume_hotkey(HOTKEY_ESCAPE) {
            self.color_pipette_active = false;
        }

        crate::popups::render_popup_menus(self, ui);

        self.update_color_pipette(ui);

        if self.dialog == DIALOG_NONE
            && !self.popup_event_activated
            && ui.consume_hotkey(HOTKEY_ESCAPE)
        {
            self.on_close();
            self.config_mut().cl_editor = 0;
        }

        // The tooltip can be set in popup menus so we have to render the tooltip after the popup menus.
        if self.gui_active {
            self.render_tooltip(ui, tooltip_rect);
        }

        ui.render_back_button();
        self.render_mouse_pointer(ui);
    }

    /// `DoMapTabs`.
    fn do_map_tabs(&mut self, ui: &mut UiCtx<'_>, mut map_tabs: UiRect) {
        let params = ScrollRegionParams {
            scrollbar_thickness: 6.0,
            scrollbar_margin: 2.0,
            scrollbar_no_outer_margin: true,
            scroll_unit: 140.0,
            scroll_horizontal: true,
            ..Default::default()
        };
        let mut scroll = std::mem::take(&mut self.map_tabs_scroll_region);
        scroll.begin(ui, &mut map_tabs, Some(&params));

        let mut close_index = None;
        let mut select_index = None;
        let mut popup_index = None;
        for index in 0..self.maps.len() {
            let (display_name, filename, select_id, close_id, modified) = {
                let m = &self.maps[index];
                (
                    m.display_name.clone(),
                    m.filename.clone(),
                    m.ed.tab_select_button_id,
                    m.ed.tab_close_button_id,
                    m.modified(),
                )
            };
            let button_width = (ui
                .text
                .text_width(ui.gfx, 10.0, &display_name, None, -1.0, 0)
                + 10.0)
                .clamp(60.0, 120.0);

            let mut map_button;
            (map_button, map_tabs) = map_tabs.v_split_left(button_width + 18.0);
            (_, map_tabs) = map_tabs.v_split_left(2.0);
            if !scroll.add_rect(
                &map_button,
                self.map_tabs_reveal_selected && self.selected_map == index,
            ) {
                continue;
            }
            let close_button;
            (map_button, close_button) = map_button.v_split_right(18.0);

            let saving = self.is_saving(&filename);

            let tooltip = format!(
                "Select map '{}'.",
                if filename.is_empty() {
                    "unnamed"
                } else {
                    &filename
                }
            );
            let tab_result = self.do_button_ex_default(
                ui,
                select_id,
                &display_name,
                (self.selected_map == index) as i32,
                &map_button,
                BUTTONFLAG_LEFT | BUTTONFLAG_RIGHT | if saving { 0 } else { BUTTONFLAG_MIDDLE },
                Some(&tooltip),
                Corners::L,
            );

            let close_result = if saving {
                let r = self.do_button_ex_default(
                    ui,
                    close_id,
                    "",
                    0,
                    &close_button,
                    BUTTONFLAG_RIGHT,
                    Some("This map is being saved."),
                    Corners::R,
                );
                ui.render_progress_spinner(
                    close_button.center(),
                    4.0,
                    &ProgressSpinnerProperties::default(),
                );
                r
            } else {
                let show_close_icon = !modified || ui.hot_item() == Some(close_id);
                self.do_button_font_icon(
                    ui,
                    close_id,
                    if show_close_icon {
                        font_icon::XMARK
                    } else {
                        font_icon::CIRCLE
                    },
                    0,
                    &close_button,
                    BUTTONFLAG_ALL,
                    Some(if modified {
                        "Close the selected map. This map has unsaved changes."
                    } else {
                        "Close the selected map."
                    }),
                    Corners::R,
                    if show_close_icon { 9.0 } else { 6.0 },
                )
            };

            if tab_result == 1 {
                select_index = Some(index);
                scroll.scroll_here(ScrollHere::KeepInView);
            } else if tab_result == 2 || close_result == 2 {
                popup_index = Some(index);
            } else if tab_result == 3 || close_result == 1 || close_result == 3 {
                close_index = Some(index);
            }
            if let Some(i) = select_index.take() {
                self.selected_map = i;
                self.reset(ui);
            }
            if let Some(i) = popup_index.take() {
                crate::popups::open_popup_map_tab(self, ui, i);
            }
        }

        self.map_tabs_reveal_selected = false;
        scroll.end(ui);
        self.map_tabs_scroll_region = scroll;

        if let Some(i) = close_index {
            self.close_map(ui, i, true);
        }

        if self.shortcuts_allowed() && ui.check_active_item_none() {
            // Close selected map with Ctrl+F4
            if close_index.is_none() && ui.input.modifier_is_pressed() && ui.input.key_press(KEY_F4)
            {
                let i = self.selected_map;
                self.close_map(ui, i, true);
            }

            // Switch between maps with Ctrl+Tab and Ctrl+Shift+Tab
            if self.maps.len() > 1 && ui.input.modifier_is_pressed() && ui.input.key_press(KEY_TAB)
            {
                if ui.input.shift_is_pressed() {
                    self.selected_map = if self.selected_map == 0 {
                        self.maps.len() - 1
                    } else {
                        self.selected_map - 1
                    };
                } else {
                    self.selected_map = if self.selected_map == self.maps.len() - 1 {
                        0
                    } else {
                        self.selected_map + 1
                    };
                }
                self.map_tabs_reveal_selected = true;
                self.reset(ui);
            }
        }
    }

    /// `DoToolbarLayers`.
    fn do_toolbar_layers(&mut self, ui: &mut UiCtx<'_>, tool_bar: UiRect) {
        let mod_pressed = ui.input.modifier_is_pressed();
        let shift_pressed = ui.input.shift_is_pressed();
        let allowed = self.shortcuts_allowed();

        // handle shortcut for info button
        if allowed && ui.input.key_press(KEY_I) && mod_pressed && !shift_pressed {
            self.show_tile_info = match self.show_tile_info {
                ShowTile::Hexadecimal => ShowTile::Decimal,
                ShowTile::Decimal => ShowTile::Off,
                ShowTile::Off => ShowTile::Decimal,
            };
        }

        // handle shortcut for hex button
        if allowed && ui.input.key_press(KEY_I) && mod_pressed && shift_pressed {
            self.show_tile_info = if self.show_tile_info == ShowTile::Hexadecimal {
                ShowTile::Off
            } else {
                ShowTile::Hexadecimal
            };
        }

        // handle shortcut for unused button
        if allowed
            && ui.input.key_press(KEY_U)
            && mod_pressed
            && self.allow_place_unused_tiles != UnusedEntities::AllowedImplicit
        {
            self.allow_place_unused_tiles =
                if self.allow_place_unused_tiles == UnusedEntities::AllowedExplicit {
                    UnusedEntities::NotAllowed
                } else {
                    UnusedEntities::AllowedExplicit
                };
        }

        let (mut top, mut bottom) = tool_bar.h_split_mid(5.0);
        let mut button;

        // top line buttons
        {
            // detail button
            (button, top) = top.v_split_left(40.0);
            let id = self.ids.hq_button;
            let show_detail = self.map().show_detail as i32;
            if self.do_button_editor(
                ui,
                id,
                "HD",
                show_detail,
                &button,
                BUTTONFLAG_LEFT,
                Some("[Ctrl+H] Toggle high detail."),
            ) != 0
                || (allowed && ui.input.key_press(KEY_H) && mod_pressed)
            {
                let m = self.map_mut();
                m.show_detail = !m.show_detail;
            }

            (_, top) = top.v_split_left(5.0);

            // animation buttons
            (button, top) = top.v_split_left(25.0);
            let id = self.ids.jump_start_button;
            if self.do_button_font_icon(
                ui,
                id,
                font_icon::BACKWARD_STEP,
                0,
                &button,
                BUTTONFLAG_LEFT,
                Some("Jump to beginning of animation."),
                Corners::L,
                10.0,
            ) != 0
            {
                let ev = &mut self.map_mut().ed.envelope_evaluator;
                ev.animate_time = 0.0;
                ev.animate = false;
            }

            (button, top) = top.v_split_left(25.0);
            let id = self.ids.animate_button;
            let animate = self.map().ed.envelope_evaluator.animate;
            if self.do_button_font_icon(
                ui,
                id,
                if animate {
                    font_icon::PAUSE
                } else {
                    font_icon::PLAY
                },
                animate as i32,
                &button,
                BUTTONFLAG_LEFT,
                Some("[Ctrl+M] Toggle animation."),
                Corners::NONE,
                10.0,
            ) != 0
                || (allowed && ui.input.key_press(KEY_M) && mod_pressed)
            {
                let now = self.global_time();
                let ev = &mut self.map_mut().ed.envelope_evaluator;
                ev.animate_start = now - ev.animate_time;
                ev.animate = !ev.animate;
            }

            // animation settings button
            (button, top) = top.v_split_left(14.0);
            let id = self.ids.animate_settings_button;
            if self.do_button_font_icon(
                ui,
                id,
                font_icon::CIRCLE_CHEVRON_DOWN,
                0,
                &button,
                BUTTONFLAG_LEFT,
                Some("Change the animation settings."),
                Corners::R,
                8.0,
            ) != 0
            {
                self.map_mut().ed.envelope_evaluator.animate_update_popup = true;
                crate::popups::open_popup_animate_settings(self, ui, button.x, button.y + button.h);
            }

            (_, top) = top.v_split_left(5.0);

            // proof button
            (button, top) = top.v_split_left(40.0);
            let qa = QuickAction::Proof;
            let id = self.qa.id(qa);
            let active = self.qa_active(qa) as i32;
            if self.do_button_ex_default(
                ui,
                id,
                qa.label(),
                active,
                &button,
                BUTTONFLAG_LEFT,
                Some(qa.description()),
                Corners::L,
            ) != 0
            {
                self.qa_call(ui, qa);
            }

            (button, top) = top.v_split_left(14.0);
            let id = self.ids.proof_mode_button;
            if self.do_button_font_icon(
                ui,
                id,
                font_icon::CIRCLE_CHEVRON_DOWN,
                0,
                &button,
                BUTTONFLAG_LEFT,
                Some("Select proof mode."),
                Corners::R,
                8.0,
            ) != 0
            {
                crate::popups::open_popup_proof_mode(self, ui, button.x, button.y + button.h);
            }

            (_, top) = top.v_split_left(5.0);

            // zoom button
            (button, top) = top.v_split_left(40.0);
            let id = self.ids.zoom_button;
            let preview = self.map().preview_zoom as i32;
            if self.do_button_editor(
                ui,
                id,
                "Zoom",
                preview,
                &button,
                BUTTONFLAG_LEFT,
                Some("Toggle preview of how layers will be zoomed ingame."),
            ) != 0
            {
                let m = self.map_mut();
                m.preview_zoom = !m.preview_zoom;
            }

            (_, top) = top.v_split_left(5.0);

            // grid button
            (button, top) = top.v_split_left(25.0);
            let id = self.ids.grid_button;
            let qa = QuickAction::ToggleGrid;
            let active = self.qa_active(qa) as i32;
            if self.do_button_font_icon(
                ui,
                id,
                font_icon::BORDER_ALL,
                active,
                &button,
                BUTTONFLAG_LEFT,
                Some(qa.description()),
                Corners::L,
                10.0,
            ) != 0
                || (allowed && ui.input.key_press(KEY_G) && mod_pressed && !shift_pressed)
            {
                self.qa_call(ui, qa);
            }

            // grid settings button
            (button, top) = top.v_split_left(14.0);
            let id = self.ids.grid_settings_button;
            if self.do_button_font_icon(
                ui,
                id,
                font_icon::CIRCLE_CHEVRON_DOWN,
                0,
                &button,
                BUTTONFLAG_LEFT,
                Some("Change the grid settings."),
                Corners::R,
                8.0,
            ) != 0
            {
                crate::popups::open_popup_grid_settings(self, ui, button.x, button.y + button.h);
            }

            (_, top) = top.v_split_left(5.0);

            // zoom group
            let zoom_buttons = [
                (
                    20.0,
                    self.ids.zoom_out_button,
                    font_icon::MINUS,
                    QuickAction::ZoomOut,
                    Corners::L,
                ),
                (
                    25.0,
                    self.ids.zoom_normal_button,
                    font_icon::MAGNIFYING_GLASS,
                    QuickAction::ResetZoom,
                    Corners::NONE,
                ),
                (
                    20.0,
                    self.ids.zoom_in_button,
                    font_icon::PLUS,
                    QuickAction::ZoomIn,
                    Corners::R,
                ),
            ];
            for (w, id, icon, qa, corners) in zoom_buttons {
                (button, top) = top.v_split_left(w);
                if self.do_button_font_icon(
                    ui,
                    id,
                    icon,
                    0,
                    &button,
                    BUTTONFLAG_LEFT,
                    Some(qa.description()),
                    corners,
                    10.0,
                ) != 0
                {
                    self.qa_call(ui, qa);
                }
            }

            (_, top) = top.v_split_left(5.0);

            // undo/redo group
            for (id, icon, qa, corners) in [
                (
                    self.ids.undo_button,
                    font_icon::UNDO,
                    QuickAction::Undo,
                    Corners::L,
                ),
                (
                    self.ids.redo_button,
                    font_icon::REDO,
                    QuickAction::Redo,
                    Corners::R,
                ),
            ] {
                (button, top) = top.v_split_left(25.0);
                let checked = if self.qa_disabled(qa) { -1 } else { 0 };
                if self.do_button_font_icon(
                    ui,
                    id,
                    icon,
                    checked,
                    &button,
                    BUTTONFLAG_LEFT,
                    Some(qa.description()),
                    corners,
                    10.0,
                ) != 0
                {
                    self.qa_call(ui, qa);
                }
            }

            (_, top) = top.v_split_left(5.0);

            // brush manipulation
            {
                let enabled = if self.brush.borrow().is_empty() {
                    -1
                } else {
                    0
                };
                let no_popup = !ui.is_popup_open();

                // flip buttons
                (button, top) = top.v_split_left(25.0);
                let id = self.ids.flip_x_button;
                if self.do_button_font_icon(
                    ui,
                    id,
                    font_icon::ARROWS_LEFT_RIGHT,
                    enabled,
                    &button,
                    BUTTONFLAG_LEFT,
                    Some("[N] Flip the brush horizontally."),
                    Corners::L,
                    10.0,
                ) != 0
                    || (ui.input.key_press(KEY_N) && !mod_pressed && allowed && no_popup)
                {
                    let allow = self.is_allow_place_unused_tiles();
                    for l in &self.brush.borrow().layers {
                        l.borrow_mut().brush_flip_x(allow);
                    }
                }

                (button, top) = top.v_split_left(25.0);
                let id = self.ids.flip_y_button;
                if self.do_button_font_icon(
                    ui,
                    id,
                    font_icon::ARROWS_UP_DOWN,
                    enabled,
                    &button,
                    BUTTONFLAG_LEFT,
                    Some("[M] Flip the brush vertically."),
                    Corners::R,
                    10.0,
                ) != 0
                    || (ui.input.key_press(KEY_M) && !mod_pressed && allowed && no_popup)
                {
                    let allow = self.is_allow_place_unused_tiles();
                    for l in &self.brush.borrow().layers {
                        l.borrow_mut().brush_flip_y(allow);
                    }
                }
                (_, top) = top.v_split_left(5.0);

                // rotate buttons
                (button, top) = top.v_split_left(25.0);
                let tile_layer = self
                    .brush
                    .borrow()
                    .layers
                    .iter()
                    .any(|l| l.borrow().type_ == LAYERTYPE_TILES);
                if tile_layer {
                    self.rotation_amount = 90.max((self.rotation_amount / 90) * 90);
                }

                let id = self.ids.ccw_button;
                if self.do_button_font_icon(
                    ui,
                    id,
                    font_icon::ARROW_ROTATE_LEFT,
                    enabled,
                    &button,
                    BUTTONFLAG_LEFT,
                    Some("[R] Rotate the brush counter-clockwise."),
                    Corners::L,
                    10.0,
                ) != 0
                    || (ui.input.key_press(KEY_R) && !mod_pressed && allowed && no_popup)
                {
                    let allow = self.is_allow_place_unused_tiles();
                    let amount = -self.rotation_amount as f32 / 360.0 * std::f32::consts::PI * 2.0;
                    for l in &self.brush.borrow().layers {
                        l.borrow_mut().brush_rotate(amount, allow);
                    }
                }

                (button, top) = top.v_split_left(30.0);
                let id = self.ids.rotation_amount;
                let amount = self.rotation_amount;
                let res = self.ui_do_value_selector(
                    ui,
                    id,
                    &button,
                    "",
                    amount,
                    if tile_layer { 90 } else { 1 },
                    359,
                    if tile_layer { 90 } else { 1 },
                    if tile_layer { 10.0 } else { 2.0 },
                    Some("Rotation of the brush in degrees. Use left mouse button to drag and change the value. Hold shift to be more precise."),
                    true,
                    false,
                    Corners::NONE,
                    None,
                    true,
                );
                self.rotation_amount = res.value;

                (button, top) = top.v_split_left(25.0);
                let id = self.ids.cw_button;
                if self.do_button_font_icon(
                    ui,
                    id,
                    font_icon::ARROW_ROTATE_RIGHT,
                    enabled,
                    &button,
                    BUTTONFLAG_LEFT,
                    Some("[T] Rotate the brush clockwise."),
                    Corners::R,
                    10.0,
                ) != 0
                    || (ui.input.key_press(KEY_T) && !mod_pressed && allowed && no_popup)
                {
                    let allow = self.is_allow_place_unused_tiles();
                    let amount = self.rotation_amount as f32 / 360.0 * std::f32::consts::PI * 2.0;
                    for l in &self.brush.borrow().layers {
                        l.borrow_mut().brush_rotate(amount, allow);
                    }
                }
            }

            // Color pipette and palette
            {
                let pipette_button_width = 30.0;
                let color_picker_button_width = 20.0;
                let spacing = 2.0;
                let num_colors_shown = (((top.w - pipette_button_width - 40.0)
                    / (color_picker_button_width + spacing))
                    .round() as i32)
                    .clamp(1, self.saved_colors.len() as i32)
                    as usize;

                let mut color_palette;
                (top, color_palette) = top.v_split_right(
                    num_colors_shown as f32 * (color_picker_button_width + spacing)
                        + pipette_button_width,
                );
                let _ = top;

                // Pipette button
                (button, color_palette) = color_palette.v_split_left(pipette_button_width);
                (_, color_palette) = color_palette.v_split_left(spacing);
                let id = self.ids.pipette_button;
                let qa = QuickAction::Pipette;
                let active = self.qa_active(qa) as i32;
                if self.do_button_font_icon(
                    ui,
                    id,
                    font_icon::EYE_DROPPER,
                    active,
                    &button,
                    BUTTONFLAG_LEFT,
                    Some(qa.description()),
                    Corners::ALL,
                    10.0,
                ) != 0
                    || (LineInput::active_input().is_none()
                        && mod_pressed
                        && shift_pressed
                        && ui.input.key_press(KEY_C))
                {
                    self.qa_call(ui, qa);
                }

                // Palette color pickers
                for i in 0..num_colors_shown {
                    (button, color_palette) = color_palette.v_split_left(color_picker_button_width);
                    (_, color_palette) = color_palette.v_split_left(spacing);
                    let id = self.ids.saved_colors[i];
                    let color = self.saved_colors[i];
                    if let Some((c, _)) = self.do_color_picker_button(ui, id, &button, color) {
                        self.saved_colors[i] = c;
                    }
                }
            }
        }

        // Bottom line buttons
        {
            // refocus button
            {
                (button, bottom) = bottom.v_split_left(50.0);
                let checked = if self.map_view_is_focused() { -1 } else { 1 };
                let qa = QuickAction::Refocus;
                let id = self.qa.id(qa);
                if self.do_button_editor(
                    ui,
                    id,
                    qa.label(),
                    checked,
                    &button,
                    BUTTONFLAG_LEFT,
                    Some(qa.description()),
                ) != 0
                    || (allowed && ui.input.key_press(KEY_HOME))
                {
                    self.qa_call(ui, qa);
                }
                (_, bottom) = bottom.v_split_left(5.0);
            }

            // brush picker button
            {
                (button, bottom) = bottom.v_split_left(25.0);
                let qa = QuickAction::BrushPicker;
                let checked = if self.qa_disabled(qa) {
                    -1
                } else {
                    self.show_picker as i32
                };
                let id = self.qa.id(qa);
                if self.do_button_font_icon(
                    ui,
                    id,
                    font_icon::BRUSH,
                    checked,
                    &button,
                    BUTTONFLAG_LEFT,
                    Some(qa.description()),
                    Corners::ALL,
                    10.0,
                ) != 0
                {
                    self.qa_call(ui, qa);
                }
                (_, bottom) = bottom.v_split_left(5.0);
            }

            // tile manipulation: do tele/tune/switch/speedup button
            if let Some(layer) = self.map().selected_layer_type(0, LAYERTYPE_TILES) {
                let map = self.map();
                let is = |l: Option<crate::mapitems::layer::LayerRef>| {
                    l.is_some_and(|l| std::rc::Rc::ptr_eq(&l, &layer))
                };
                let found = if is(map.switch_layer()) {
                    Some(("Switch", 3, 0))
                } else if is(map.speedup_layer()) {
                    Some(("Speedup", 3, 0))
                } else if is(map.tune_layer()) {
                    Some(("Tune", 2, 0))
                } else if is(map.tele_layer()) {
                    Some(("Tele", 3, 50))
                } else {
                    None
                };
                if let Some((name, rows, extra_width)) = found {
                    let tooltip = format!("[Ctrl+T] {name}");
                    (button, bottom) = bottom.v_split_left(60.0);
                    let id = self.ids.modifier_button;
                    if self.do_button_ex_default(
                        ui,
                        id,
                        name,
                        0,
                        &button,
                        BUTTONFLAG_LEFT,
                        Some(&tooltip),
                        Corners::ALL,
                    ) != 0
                        || (allowed && mod_pressed && ui.input.key_press(KEY_T))
                    {
                        self.open_popup_modifier(ui, &button, name, rows, extra_width);
                    }
                    (_, bottom) = bottom.v_split_left(5.0);
                }
            }

            // do add quad/sound button
            if let Some(layer) = self.map().selected_layer(0) {
                let t = layer.borrow().type_;
                if t == LAYERTYPE_QUADS || t == LAYERTYPE_SOUNDS {
                    // "Add sound source" button needs more space or the font size will be scaled down
                    (button, bottom) =
                        bottom.v_split_left(if t == LAYERTYPE_QUADS { 60.0 } else { 100.0 });
                    let qa = if t == LAYERTYPE_QUADS {
                        QuickAction::AddQuad
                    } else {
                        QuickAction::AddSoundSource
                    };
                    let id = self.qa.id(qa);
                    if self.do_button_editor(
                        ui,
                        id,
                        qa.label(),
                        0,
                        &button,
                        BUTTONFLAG_LEFT,
                        Some(qa.description()),
                    ) != 0
                        || (allowed && ui.input.key_press(KEY_Q) && mod_pressed)
                    {
                        self.qa_call(ui, qa);
                    }
                    (_, bottom) = bottom.v_split_left(5.0);
                }
            }

            // Brush draw mode button
            {
                (button, bottom) = bottom.v_split_left(65.0);
                let id = self.ids.brush_draw_mode_button;
                let destructive = self.brush_draw_destructive as i32;
                if self.do_button_editor(
                    ui,
                    id,
                    "Destructive",
                    destructive,
                    &button,
                    BUTTONFLAG_LEFT,
                    Some("[Ctrl+D] Toggle brush draw mode: preserve or override existing tiles."),
                ) != 0
                    || (allowed && ui.input.key_press(KEY_D) && mod_pressed && !shift_pressed)
                {
                    self.brush_draw_destructive = !self.brush_draw_destructive;
                }
                let _ = bottom.v_split_left(5.0);
            }
        }
    }

    /// `DoToolbarImages`.
    fn do_toolbar_images(&mut self, ui: &mut UiCtx<'_>, tool_bar: UiRect) {
        let (_, bottom) = tool_bar.h_split_mid(5.0);
        if let Some(image) = self.map().selected_image() {
            let image = image.borrow();
            let label = renet_console::cstr::copy_trunc_str(
                &format!("Size: {} × {}", image.width, image.height),
                64,
            );
            ui.label(&bottom, &label, 12.0, TEXTALIGN_ML);
        }
    }

    /// `DoToolbarSounds`.
    fn do_toolbar_sounds(&mut self, ui: &mut UiCtx<'_>, tool_bar: UiRect) {
        let (_, bottom) = tool_bar.h_split_mid(5.0);
        if let Some(sound) = self.map().selected_sound() {
            let sound_id = sound.borrow().sound_id;
            if sound_id != self.toolbar_preview_sound && self.toolbar_preview_sound >= 0 {
                let s = self.sound.borrow();
                if s.is_playing(self.toolbar_preview_sound) {
                    s.stop(self.toolbar_preview_sound);
                }
            }
            self.toolbar_preview_sound = sound_id;
        } else {
            self.toolbar_preview_sound = -1;
        }

        if self.toolbar_preview_sound >= 0 {
            let ids = (
                self.ids.audio_play_pause_button,
                self.ids.audio_stop_button,
                self.ids.audio_seek_bar,
            );
            let sample = self.toolbar_preview_sound;
            self.do_audio_preview(ui, bottom, ids.0, ids.1, ids.2, sample);
        }
    }

    /// `DoAudioPreview`.
    pub(crate) fn do_audio_preview(
        &mut self,
        ui: &mut UiCtx<'_>,
        mut view: UiRect,
        play_pause_id: UiId,
        stop_id: UiId,
        seek_bar_id: UiId,
        sample_id: i32,
    ) {
        let mut button;
        // play/pause button
        {
            (button, view) = view.v_split_left(view.h);
            let playing = self.sound.borrow().is_playing(sample_id);
            if self.do_button_font_icon(
                ui,
                play_pause_id,
                if playing {
                    font_icon::PAUSE
                } else {
                    font_icon::PLAY
                },
                0,
                &button,
                BUTTONFLAG_LEFT,
                Some("Play/pause audio preview."),
                Corners::ALL,
                10.0,
            ) != 0
                || (self.shortcuts_allowed() && ui.input.key_press(KEY_SPACE))
            {
                let s = self.sound.borrow();
                if s.is_playing(sample_id) {
                    s.pause(sample_id);
                } else {
                    if sample_id != self.toolbar_preview_sound
                        && self.toolbar_preview_sound >= 0
                        && s.is_playing(self.toolbar_preview_sound)
                    {
                        s.pause(self.toolbar_preview_sound);
                    }
                    s.play(
                        renet_sound::components::CHN_GUI,
                        sample_id,
                        renet_sound::FLAG_PREVIEW,
                        1.0,
                    );
                }
            }
        }
        // stop button
        {
            (_, view) = view.v_split_left(2.0);
            (button, view) = view.v_split_left(view.h);
            if self.do_button_font_icon(
                ui,
                stop_id,
                font_icon::STOP,
                0,
                &button,
                BUTTONFLAG_LEFT,
                Some("Stop audio preview."),
                Corners::ALL,
                10.0,
            ) != 0
            {
                self.sound.borrow().stop(sample_id);
            }
        }
        // do seekbar
        {
            (_, view) = view.v_split_left(5.0);
            let cut = view.w.min(200.0);
            let (seek_bar, _) = view.v_split_left(cut);
            let seek_bar = seek_bar.h_margin(2.5);

            let rounding = 5.0;

            let (current_time, total_time) = {
                let s = self.sound.borrow();
                (
                    s.sample_current_time(sample_id),
                    s.sample_total_time(sample_id),
                )
            };

            // draw seek bar
            seek_bar.draw(
                ui.gfx,
                ColorRgba::new(0.0, 0.0, 0.0, 0.5),
                Corners::ALL,
                rounding,
            );

            // draw filled bar
            let amount = current_time / total_time;
            let mut filled = seek_bar;
            filled.w = 2.0 * rounding + (filled.w - 2.0 * rounding) * amount;
            filled.draw(
                ui.gfx,
                ColorRgba::new(1.0, 1.0, 1.0, 0.5),
                Corners::ALL,
                rounding,
            );

            // draw time
            let text = format!(
                "{} / {}",
                str_time_float_hours(current_time),
                str_time_float_hours(total_time)
            );
            ui.label(
                &seek_bar,
                &text,
                seek_bar.h * 0.70,
                renet_text::TEXTALIGN_MC,
            );

            // do the logic
            let inside = ui.mouse_inside(&seek_bar);

            if ui.check_active_item(seek_bar_id) {
                if !ui.mouse_button(0) {
                    ui.set_active_item(None);
                } else {
                    let amount_seek = ((ui.mouse_x() - seek_bar.x - rounding)
                        / (seek_bar.w - 2.0 * rounding))
                        .clamp(0.0, 1.0);
                    self.sound
                        .borrow()
                        .set_sample_current_time(sample_id, amount_seek);
                }
            } else if ui.hot_item() == Some(seek_bar_id) && ui.mouse_button(0) {
                ui.set_active_item(Some(seek_bar_id));
            }

            if inside && !ui.mouse_button(0) {
                ui.set_hot_item(Some(seek_bar_id));
            }
        }
    }

    /// `DoColorPickerButton`: returns the new color when it changed.
    pub(crate) fn do_color_picker_button(
        &mut self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        rect: &UiRect,
        color: ColorRgba,
    ) -> Option<(ColorRgba, renet_ui::EditState)> {
        let mul = ui.ui.button_color_mul(id);
        rect.draw(
            ui.gfx,
            ColorRgba::new(1.0, 1.0, 1.0, 0.5 * mul),
            Corners::ALL,
            3.0,
        );
        let color_rect = rect.margin(1.0);
        color_rect.draw(ui.gfx, color, Corners::ALL, 3.0);

        let result = self.do_button_logic(
            ui,
            id,
            0,
            rect,
            BUTTONFLAG_ALL,
            Some("Click to show the color picker. Shift+right click to copy color to clipboard. Shift+left click to paste color from clipboard."),
        );
        let mut new_color = None;
        if ui.input.shift_is_pressed() {
            if result == 1 {
                let mut clipboard = ui.input.clipboard_text();
                if clipboard.starts_with('#') || clipboard.starts_with('$') {
                    // ignore leading # (web color format) and $ (console color format)
                    clipboard.remove(0);
                }
                if !clipboard.is_empty()
                    && clipboard.chars().all(|c| c.is_ascii_hexdigit())
                    && let Some(parsed) = color_parse_rgba(&clipboard)
                {
                    self.color_picker_popup_context.borrow_mut().state = renet_ui::EditState::OneGo;
                    new_color = Some((parsed, renet_ui::EditState::OneGo));
                }
            } else if result == 2 {
                let text = format!("{:08X}", pack_alpha_last(color, true));
                ui.input.set_clipboard_text(&text);
            }
        } else if result > 0 {
            {
                let mut ctx = self.color_picker_popup_context.borrow_mut();
                if ctx.color_mode == renet_ui::ColorPickerMode::Unset {
                    ctx.color_mode = renet_ui::ColorPickerMode::Rgba;
                }
                ctx.rgba_color = color;
                ctx.hsla_color_value = renet_ui::color::rgb_to_hsl(color);
                ctx.hsva_color = renet_ui::color::hsl_to_hsv(ctx.hsla_color_value);
                ctx.alpha = true;
            }
            self.color_picker_popup_active_id = Some(id);
            let (x, y) = (ui.mouse_x(), ui.mouse_y());
            let ctx = self.color_picker_popup_context.clone();
            ui.show_popup_color_picker(x, y, &ctx);
        }

        let ctx_id = self.color_picker_popup_context.borrow().id();
        if ui.is_popup_open_id(ctx_id) {
            if self.color_picker_popup_active_id == Some(id) {
                let ctx = self.color_picker_popup_context.borrow();
                new_color = Some((ctx.rgba_color, ctx.state));
            }
        } else {
            self.color_picker_popup_active_id = None;
            let mut ctx = self.color_picker_popup_context.borrow_mut();
            if ctx.state == renet_ui::EditState::Editing {
                ctx.state = renet_ui::EditState::End;
                new_color = Some((ctx.rgba_color, renet_ui::EditState::End));
                ctx.state = renet_ui::EditState::None;
            }
        }
        new_color
    }

    /// `RenderImagesList`.
    fn render_images_list(&mut self, ui: &mut UiCtx<'_>, mut tool_box: UiRect) {
        let row_height = 12.0;
        let params = ScrollRegionParams {
            scrollbar_thickness: 10.0,
            scrollbar_margin: 3.0,
            scroll_unit: row_height * 5.0,
            ..Default::default()
        };
        let mut scroll = std::mem::take(&mut self.map_mut().ed.ui_elements.images_scroll_region);
        scroll.begin(ui, &mut tool_box, Some(&params));

        let mut scroll_to_selection = false;
        if self.shortcuts_allowed() && !self.map().images.is_empty() {
            if ui.input.key_press(KEY_DOWN) {
                let old = self.map().selected_image;
                self.map_mut().select_next_image();
                scroll_to_selection = old != self.map().selected_image;
            } else if ui.input.key_press(KEY_UP) {
                let old = self.map().selected_image;
                self.map_mut().select_previous_image();
                scroll_to_selection = old != self.map().selected_image;
            }
        }

        for e in 0..2 {
            // two passes, first embedded, then external
            let mut slot;
            (slot, tool_box) = tool_box.h_split_top(row_height + 3.0);
            if scroll.add_rect(&slot, false) {
                ui.label(
                    &slot,
                    if e == 0 { "Embedded" } else { "External" },
                    12.0,
                    renet_text::TEXTALIGN_MC,
                );
            }

            for i in 0..self.map().images.len() {
                let (external, name, id) = {
                    let img = self.map().images[i].borrow();
                    (
                        img.external != 0,
                        img.name.clone(),
                        UiId::of(&*self.map().images[i]),
                    )
                };
                if (e == 1 && !external) || (e == 0 && external) {
                    continue;
                }

                (slot, tool_box) = tool_box.h_split_top(row_height + 2.0);
                let mut selected = (self.map().selected_image == i as i32) as i32;
                if !scroll.add_rect(&slot, selected != 0 && scroll_to_selection) {
                    continue;
                }
                (slot, _) = slot.h_split_top(row_height);

                let image_used = self.map().groups.iter().any(|g| {
                    g.borrow().layers.iter().any(|l| {
                        let l = l.borrow();
                        match l.type_ {
                            LAYERTYPE_QUADS => l.quads().unwrap().image == i as i32,
                            LAYERTYPE_TILES => l.tiles().unwrap().image == i as i32,
                            _ => false,
                        }
                    })
                });
                if !image_used {
                    selected += 2; // Image is unused
                }

                if selected < 2 && e == 1 && !crate::mapitems::map_io::is_vanilla_image(&name) {
                    selected += 4; // Image should be embedded
                }

                let result = self.do_button_ex_default(
                    ui,
                    id,
                    &name,
                    selected,
                    &slot,
                    BUTTONFLAG_LEFT | BUTTONFLAG_RIGHT,
                    Some("Select image."),
                    Corners::ALL,
                );
                if result != 0 {
                    self.map_mut().selected_image = i as i32;
                    if result == 2 {
                        self.open_popup_image(ui);
                    }
                }
            }

            // separator
            (slot, tool_box) = tool_box.h_split_top(5.0);
            if scroll.add_rect(&slot, false) {
                let line = LineItem::new(
                    slot.x,
                    slot.y + slot.h / 2.0,
                    slot.x + slot.w,
                    slot.y + slot.h / 2.0,
                );
                ui.gfx.texture_clear();
                ui.gfx.lines_begin();
                ui.gfx.lines_draw(&[line]);
                ui.gfx.lines_end();
            }
        }

        // new image
        let mut add_image_button;
        (add_image_button, _) = tool_box.h_split_top(5.0 + row_height + 1.0);
        if scroll.add_rect(&add_image_button, false) {
            (_, add_image_button) = add_image_button.h_split_top(5.0);
            (add_image_button, _) = add_image_button.h_split_top(row_height);
            let qa = QuickAction::AddImage;
            let id = self.qa.action_button_id(qa);
            if self.do_button_editor(
                ui,
                id,
                qa.label(),
                0,
                &add_image_button,
                BUTTONFLAG_LEFT,
                Some(qa.description()),
            ) != 0
            {
                self.qa_call(ui, qa);
            }
        }
        scroll.end(ui);
        self.map_mut().ed.ui_elements.images_scroll_region = scroll;
    }

    /// `RenderSelectedImage`.
    fn render_selected_image(&self, ui: &mut UiCtx<'_>, view: UiRect) {
        let Some(image) = self.map().selected_image() else {
            return;
        };
        let image = image.borrow();
        let mut view = view.margin(10.0);
        if view.h < view.w {
            view.w = view.h;
        } else {
            view.h = view.w;
        }
        let max = image.width.max(image.height) as f32;
        view.w *= image.width as f32 / max;
        view.h *= image.height as f32 / max;
        let gfx = &mut *ui.gfx;
        gfx.texture_set(image.texture);
        gfx.wrap_clamp();
        gfx.quads_begin();
        gfx.quads_draw_tl(&[QuadItem::new(view.x, view.y, view.w, view.h)]);
        gfx.quads_end();
        gfx.wrap_normal();
    }

    /// `RenderSounds`.
    fn render_sounds(&mut self, ui: &mut UiCtx<'_>, mut tool_box: UiRect) {
        let row_height = 12.0;
        let params = ScrollRegionParams {
            scrollbar_thickness: 10.0,
            scrollbar_margin: 3.0,
            scroll_unit: row_height * 5.0,
            ..Default::default()
        };
        let mut scroll = std::mem::take(&mut self.map_mut().ed.ui_elements.sounds_scroll_region);
        scroll.begin(ui, &mut tool_box, Some(&params));

        let mut scroll_to_selection = false;
        if self.shortcuts_allowed() && !self.map().sounds.is_empty() {
            if ui.input.key_press(KEY_DOWN) {
                self.map_mut().select_next_sound();
                scroll_to_selection = true;
            } else if ui.input.key_press(KEY_UP) {
                self.map_mut().select_previous_sound();
                scroll_to_selection = true;
            }
        }

        let mut slot;
        (slot, tool_box) = tool_box.h_split_top(row_height + 3.0);
        if scroll.add_rect(&slot, false) {
            ui.label(&slot, "Embedded", 12.0, renet_text::TEXTALIGN_MC);
        }

        for i in 0..self.map().sounds.len() {
            (slot, tool_box) = tool_box.h_split_top(row_height + 2.0);
            let mut selected = (self.map().selected_sound == i as i32) as i32;
            if !scroll.add_rect(&slot, selected != 0 && scroll_to_selection) {
                continue;
            }
            (slot, _) = slot.h_split_top(row_height);

            let sound_used = self.map().groups.iter().any(|g| {
                g.borrow().layers.iter().any(|l| {
                    let l = l.borrow();
                    l.type_ == LAYERTYPE_SOUNDS && l.sounds().unwrap().sound == i as i32
                })
            });
            if !sound_used {
                selected += 2; // Sound is unused
            }

            let (name, id) = {
                let s = &self.map().sounds[i];
                (s.borrow().name.clone(), UiId::of(&**s))
            };
            let result = self.do_button_ex_default(
                ui,
                id,
                &name,
                selected,
                &slot,
                BUTTONFLAG_LEFT | BUTTONFLAG_RIGHT,
                Some("Select sound."),
                Corners::ALL,
            );
            if result != 0 {
                self.map_mut().selected_sound = i as i32;
                if result == 2 {
                    self.open_popup_sound(ui);
                }
            }
        }

        // separator
        (slot, tool_box) = tool_box.h_split_top(5.0);
        if scroll.add_rect(&slot, false) {
            let line = LineItem::new(
                slot.x,
                slot.y + slot.h / 2.0,
                slot.x + slot.w,
                slot.y + slot.h / 2.0,
            );
            ui.gfx.texture_clear();
            ui.gfx.lines_begin();
            ui.gfx.lines_draw(&[line]);
            ui.gfx.lines_end();
        }

        // new sound
        let mut add_sound_button;
        (add_sound_button, _) = tool_box.h_split_top(5.0 + row_height + 1.0);
        if scroll.add_rect(&add_sound_button, false) {
            (_, add_sound_button) = add_sound_button.h_split_top(5.0);
            (add_sound_button, _) = add_sound_button.h_split_top(row_height);
            let id = self.ids.add_sound_button;
            if self.do_button_editor(
                ui,
                id,
                "Add sound",
                0,
                &add_sound_button,
                BUTTONFLAG_LEFT,
                Some("Load a new sound to use in the map."),
            ) != 0
            {
                self.show_add_sound_dialog(ui);
            }
        }
        scroll.end(ui);
        self.map_mut().ed.ui_elements.sounds_scroll_region = scroll;
    }

    /// `RenderModebar`.
    fn render_modebar(&mut self, ui: &mut UiCtx<'_>, view: UiRect) {
        let (mentions, view) = view.h_split_top(12.0);
        let (ingame_moved, view) = view.h_split_top(12.0);
        let (_, mode_buttons) = view.h_split_bottom(22.0);
        let width = self.tool_box_width - 5.0;
        let (mut mode_buttons, _) = mode_buttons.v_split_left(width);
        let button_width = width / 3.0;

        // mentions
        if self.mentions != 0 {
            let text = if self.mentions == 1 {
                (self.localize)("1 new mention")
            } else if self.mentions <= 9 {
                (self.localize)("%d new mentions").replace("%d", &self.mentions.to_string())
            } else {
                (self.localize)("9+ new mentions")
            };
            ui.text.set_text_color(ColorRgba::new(1.0, 0.0, 0.0, 1.0));
            ui.label(&mentions, &text, 10.0, renet_text::TEXTALIGN_MC);
            ui.text.set_text_color(renet_text::DEFAULT_TEXT_COLOR);
        }

        // ingame moved warning
        if self.ingame_moved {
            let text = (self.localize)("Moved ingame");
            ui.text.set_text_color(ColorRgba::new(1.0, 0.0, 0.0, 1.0));
            ui.label(&ingame_moved, &text, 10.0, renet_text::TEXTALIGN_MC);
            ui.text.set_text_color(renet_text::DEFAULT_TEXT_COLOR);
        }

        // mode buttons
        let buttons = [
            (
                self.ids.layers_button,
                font_icon::LAYER_GROUP,
                MODE_LAYERS,
                "Go to layers management.",
                Corners::L,
            ),
            (
                self.ids.images_button,
                font_icon::IMAGE,
                MODE_IMAGES,
                "Go to images management.",
                Corners::NONE,
            ),
            (
                self.ids.sounds_button,
                font_icon::MUSIC,
                MODE_SOUNDS,
                "Go to sounds management.",
                Corners::R,
            ),
        ];
        for (id, icon, mode, tooltip, corners) in buttons {
            let mode_button;
            (mode_button, mode_buttons) = mode_buttons.v_split_left(button_width);
            if self.do_button_font_icon(
                ui,
                id,
                icon,
                (self.mode == mode) as i32,
                &mode_button,
                BUTTONFLAG_LEFT,
                Some(tooltip),
                corners,
                10.0,
            ) != 0
            {
                self.mode = mode;
            }
        }

        if ui.input.key_press(KEY_LEFT) && self.shortcuts_allowed() {
            self.mode = (self.mode + NUM_MODES - 1) % NUM_MODES;
        } else if ui.input.key_press(KEY_RIGHT) && self.shortcuts_allowed() {
            self.mode = (self.mode + 1) % NUM_MODES;
        }
    }

    /// `RenderStatusbar`: returns the tooltip rect.
    fn render_statusbar(&mut self, ui: &mut UiCtx<'_>, mut view: UiRect) -> UiRect {
        let mut button;
        for (i, qa) in [
            QuickAction::Envelopes,
            QuickAction::ServerSettings,
            QuickAction::History,
        ]
        .into_iter()
        .enumerate()
        {
            if i > 0 {
                (view, _) = view.v_split_right(10.0);
            }
            (view, button) = view.v_split_right(100.0);
            let id = self.qa.id(qa);
            let color = self.qa_color(qa);
            if self.do_button_editor(
                ui,
                id,
                qa.label(),
                color,
                &button,
                BUTTONFLAG_LEFT,
                Some(qa.description()),
            ) != 0
            {
                self.qa_call(ui, qa);
            }
        }

        let (tooltip_rect, _) = view.v_split_right(10.0);
        tooltip_rect
    }

    /// `RenderTooltip`.
    fn render_tooltip(&mut self, ui: &mut UiCtx<'_>, tooltip_rect: UiRect) {
        if self.tooltip.is_empty() {
            return;
        }

        let text = if self.ui_got_context.is_some() && self.ui_got_context == ui.hot_item() {
            renet_console::cstr::copy_trunc_str(
                &format!("{} Right click for context menu.", self.tooltip),
                256,
            )
        } else {
            renet_console::cstr::copy_trunc_str(&self.tooltip, 256)
        };

        let props = LabelProperties {
            max_width: tooltip_rect.w,
            ellipsis_at_end: true,
            ..Default::default()
        };
        ui.do_label(&tooltip_rect, &text, 10.0, TEXTALIGN_ML, &props);
    }

    /// `DoEditorDragBar`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn do_editor_drag_bar(
        &mut self,
        ui: &mut UiCtx<'_>,
        view: UiRect,
        drag_bar: &UiRect,
        side: DragSide,
        value: &mut f32,
        min_value: f32,
        max_value: f32,
    ) {
        const OP_NONE: i32 = 0;
        const OP_DRAGGING: i32 = 1;
        const OP_CLICKED: i32 = 2;

        let is_vertical = side == DragSide::Top || side == DragSide::Bottom;
        // `pDragBar` is the id: the drag bar rect of the caller.
        let id = self.drag_bar_id(side);

        if ui.mouse_inside(drag_bar) && ui.hot_item() == Some(id) {
            self.cursor_type = if is_vertical {
                CURSOR_RESIZE_V
            } else {
                CURSOR_RESIZE_H
            };
        }

        let (result, clicked, abrupted) = self.do_button_draggable_ex(
            ui,
            id,
            "",
            8,
            drag_bar,
            0,
            Some("Change the size of the editor by dragging."),
            Corners::ALL,
            10.0,
        );
        if result != 0 {
            let s = &mut self.drag_bar;
            if s.operation == OP_NONE && result == 1 {
                s.initial_mouse_y = ui.mouse_y();
                s.initial_mouse_offset_y = ui.mouse_y() - drag_bar.y;
                s.initial_mouse_x = ui.mouse_x();
                s.initial_mouse_offset_x = ui.mouse_x() - drag_bar.x;
                s.operation = OP_CLICKED;
            }

            if clicked || abrupted {
                s.operation = OP_NONE;
            }

            let moved = if is_vertical {
                ui.mouse_y() - s.initial_mouse_y
            } else {
                ui.mouse_x() - s.initial_mouse_x
            };
            if s.operation == OP_CLICKED && moved.abs() > 5.0 {
                s.operation = OP_DRAGGING;
            }

            if s.operation == OP_DRAGGING {
                *value = match side {
                    DragSide::Top => (s.initial_mouse_offset_y + view.y + view.h - ui.mouse_y())
                        .clamp(min_value, max_value),
                    DragSide::Right => (ui.mouse_x() - s.initial_mouse_offset_x - view.x
                        + drag_bar.w)
                        .clamp(min_value, max_value),
                    DragSide::Bottom => (ui.mouse_y() - s.initial_mouse_offset_y - view.y
                        + drag_bar.h)
                        .clamp(min_value, max_value),
                    DragSide::Left => (s.initial_mouse_offset_x + view.x + view.w - ui.mouse_x())
                        .clamp(min_value, max_value),
                };
                self.cursor_type = if is_vertical {
                    CURSOR_RESIZE_V
                } else {
                    CURSOR_RESIZE_H
                };
            }
        }
    }

    /// `RenderMenubar`.
    fn render_menubar(&mut self, ui: &mut UiCtx<'_>, mut menu_bar: UiRect) {
        let props = PopupMenuProperties {
            corners: Corners::R | Corners::B,
            ..Default::default()
        };

        let mut button;
        for (i, (id, text)) in [
            (self.ids.file_button, "File"),
            (self.ids.tools_button, "Tools"),
            (self.ids.settings_button, "Settings"),
        ]
        .into_iter()
        .enumerate()
        {
            if i > 0 {
                (_, menu_bar) = menu_bar.v_split_left(5.0);
            }
            (button, menu_bar) = menu_bar.v_split_left(60.0);
            if self.do_button_ex(
                ui,
                id,
                text,
                0,
                &button,
                BUTTONFLAG_LEFT,
                None,
                Corners::T,
                FONT_SIZE_MENU,
                TEXTALIGN_ML,
            ) != 0
            {
                crate::popups::open_popup_menu(
                    self,
                    ui,
                    i,
                    button.x,
                    button.y + button.h - 1.0,
                    props,
                );
            }
        }

        let (close, help, info);
        (_, menu_bar) = menu_bar.v_split_left(5.0);
        (menu_bar, close) = menu_bar.v_split_right(15.0);
        (menu_bar, _) = menu_bar.v_split_right(5.0);
        (menu_bar, help) = menu_bar.v_split_right(15.0);
        (info, _) = menu_bar.v_split_right(5.0);

        let time_str = chrono::Local::now().format("%H:%M").to_string();

        let pos = self.mouse_world_pos();
        let ev = &self.map().ed.envelope_evaluator;
        let text = format!(
            "X: {:.1}, Y: {:.1}, Z: {:.1}, T: {:.1}, A: {:.1}, G: {}  {}",
            pos.x / 32.0,
            pos.y / 32.0,
            self.map().ed.map_view.zoom.value(),
            ev.animate_time * ev.animate_speed,
            ev.animate_speed,
            self.map().ed.map_grid.grid_factor,
            time_str
        );
        ui.label(&info, &text, 10.0, TEXTALIGN_MR);

        let id = self.ids.help_button;
        if self.do_button_editor(
            ui,
            id,
            "?",
            0,
            &help,
            BUTTONFLAG_LEFT,
            Some("[F1] Open the DDNet Wiki page for the map editor in a web browser."),
        ) != 0
        {
            self.qa_call(ui, QuickAction::ShowHelp);
        }

        let id = self.ids.close_button;
        if self.do_button_editor(
            ui,
            id,
            "×",
            0,
            &close,
            BUTTONFLAG_LEFT,
            Some("[Escape] Exit from the editor."),
        ) != 0
        {
            self.on_close();
            self.config_mut().cl_editor = 0;
        }
    }

    /// `UpdateBrushPicker`.
    fn update_brush_picker(&mut self, ui: &mut UiCtx<'_>) {
        if !self.qa_disabled(QuickAction::BrushPicker) && self.shortcuts_allowed() {
            if ui.input.modifier_is_pressed() {
                if ui.input.key_press(KEY_SPACE) {
                    self.show_picker_toggle = !self.show_picker_toggle;
                }
                self.show_picker = self.show_picker_toggle;
            } else {
                let space_pressed = ui.input.key_is_pressed(KEY_SPACE);
                self.show_picker = self.show_picker_toggle || space_pressed;
                if space_pressed {
                    self.show_picker_toggle = false;
                }
            }
        } else {
            self.show_picker = false;
            self.show_picker_toggle = false;
        }
    }

    /// `RenderPressedKeys`.
    fn render_pressed_keys(&self, ui: &mut UiCtx<'_>, view: UiRect) {
        if self.config().ed_showkeys == 0 {
            return;
        }

        ui.map_screen();
        let mut cursor = TextCursor::default();
        cursor.set_position(renet_graphics::Vec2::new(
            view.x + 10.0,
            view.y + view.h - 24.0 - 10.0,
        ));
        cursor.font_size = 24.0;

        let mut n_keys = 0;
        for i in 0..KEY_LAST {
            if ui.input.key_is_pressed(i) {
                if n_keys != 0 {
                    ui.text.text_ex(ui.gfx, &mut cursor, " + ", None);
                }
                ui.text.text_ex(ui.gfx, &mut cursor, key_name(i), None);
                n_keys += 1;
            }
        }
    }

    /// `RenderSavingIndicator`.
    fn render_saving_indicator(&self, ui: &mut UiCtx<'_>, view: UiRect) {
        if self.writer_finish_jobs.is_empty() {
            return;
        }

        let text = "Saving…";
        let font_size = 24.0;

        ui.map_screen();
        let view = view.margin(20.0);
        let (_, view) = view.h_split_bottom(font_size);
        let (spinner, label) =
            view.v_split_right(ui.text.text_width(ui.gfx, font_size, text, None, -1.0, 0) + 2.0);
        let (_, spinner) = spinner.v_split_right(spinner.h);
        ui.label(&label, text, font_size, TEXTALIGN_MR);
        ui.render_progress_spinner(spinner.center(), 8.0, &ProgressSpinnerProperties::default());
    }

    /// `UpdateColorPipette`.
    fn update_color_pipette(&mut self, ui: &mut UiCtx<'_>) {
        if !self.color_pipette_active {
            return;
        }

        let id = self.ids.pipette_screen_button;
        if ui.hot_item() == Some(id) {
            // Read color one pixel to the top and left as we would otherwise not read the correct
            // color due to the cursor sprite being rendered over the current mouse position.
            let screen = ui.screen();
            let sw = ui.gfx.screen_width();
            let sh = ui.gfx.screen_height();
            let pixel_x =
                (((ui.mouse_x() - 1.0) / screen.w * sw as f32).round() as i32).clamp(0, sw - 1);
            let pixel_y =
                (((ui.mouse_y() - 1.0) / screen.h * sh as f32).round() as i32).clamp(0, sh - 1);
            ui.gfx.read_pixel(
                renet_graphics::math::IVec2::new(pixel_x, pixel_y),
                self.pipette_color.clone(),
            );
        }

        // Simulate button overlaying the entire screen to intercept all clicks for color pipette.
        let screen = ui.screen();
        let result = self.do_button_logic(
            ui,
            id,
            0,
            &screen,
            BUTTONFLAG_ALL,
            Some("Left click to pick a color from the screen. Right click to cancel pipette mode."),
        );
        // Don't handle clicks if we are panning, so the pipette stays active while panning.
        // Checking m_pContainerPanned alone is not enough, as this variable is reset when
        // panning ends before this function is called.
        if self.container_panned.is_none() && self.container_panned_last.is_none() {
            if result == 1 {
                let pipette = *self.pipette_color.lock().unwrap();
                let text = format!("{:08X}", pack_alpha_last(pipette, true));
                ui.input.set_clipboard_text(&text);

                // Check if any of the saved colors is equal to the picked color and
                // bring it to the front of the list instead of adding a duplicate.
                let n = self.saved_colors.len();
                let mut shift_end = n - 1;
                for i in 0..n {
                    if pack_alpha_last(self.saved_colors[i], true) == pack_alpha_last(pipette, true)
                    {
                        shift_end = i;
                        break;
                    }
                }
                for i in (1..=shift_end).rev() {
                    self.saved_colors[i] = self.saved_colors[i - 1];
                }
                self.saved_colors[0] = pipette;
            }
            if result > 0 {
                self.color_pipette_active = false;
            }
        }
    }

    /// `RenderMousePointer`.
    fn render_mouse_pointer(&mut self, ui: &mut UiCtx<'_>) {
        if !self.show_mouse_pointer || cfg!(any(target_os = "android", target_os = "ios")) {
            return;
        }

        if self.mouse_axis_lock_state == crate::editor::AxisLock::Horizontal {
            self.cursor_type = CURSOR_RESIZE_H;
        } else if self.mouse_axis_lock_state == crate::editor::AxisLock::Vertical {
            self.cursor_type = CURSOR_RESIZE_V;
        }

        const CURSOR_SIZE: f32 = 16.0;

        // Cursor
        let (mx, my) = (ui.mouse_x(), ui.mouse_y());
        let hot = ui.hot_item();
        let gfx = &mut *ui.gfx;
        gfx.wrap_clamp();
        gfx.texture_set(self.cursor_textures[self.cursor_type]);
        gfx.quads_begin();
        if self.cursor_type == CURSOR_RESIZE_V {
            gfx.quads_set_rotation(std::f32::consts::PI / 2.0);
        }
        if self.ui_got_context == hot {
            gfx.set_color_rgba(1.0, 0.0, 0.0, 1.0);
        }
        let offset = if self.cursor_type == CURSOR_RESIZE_V || self.cursor_type == CURSOR_RESIZE_H {
            -CURSOR_SIZE / 2.0
        } else {
            0.0
        };
        gfx.quads_draw_tl(&[QuadItem::new(
            mx + offset,
            my + offset,
            CURSOR_SIZE,
            CURSOR_SIZE,
        )]);
        gfx.quads_end();
        gfx.wrap_normal();

        // Pipette color
        if self.color_pipette_active {
            let screen = ui.screen();
            let mut rect = UiRect::new(mx + CURSOR_SIZE, my + CURSOR_SIZE, 80.0, 20.0);
            if rect.x + rect.w + 2.0 > screen.w {
                rect.x = mx - rect.w - CURSOR_SIZE / 2.0;
            }
            if rect.y + rect.h + 2.0 > screen.h {
                rect.y = my - rect.h - CURSOR_SIZE / 2.0;
            }
            rect.draw(
                ui.gfx,
                ColorRgba::new(0.2, 0.2, 0.2, 0.7),
                Corners::ALL,
                3.0,
            );

            let (pipette, label) = rect.v_split_left(rect.h);
            let pipette = pipette.margin(2.0);
            let color = *self.pipette_color.lock().unwrap();
            pipette.draw(ui.gfx, color, Corners::ALL, 3.0);

            let text = format!("#{:06X}", pack_alpha_last(color, false));
            ui.label(&label, &text, 10.0, renet_text::TEXTALIGN_MC);
        }
    }
}
