//! Port of `editor_ui.cpp`: the editor's buttons, edit boxes, value
//! selector and background.

use renet_graphics::{ColorRgba, QuadItem, TextureHandle};
use renet_text::{
    FontPreset, TEXT_RENDER_FLAG_NO_X_BEARING, TEXT_RENDER_FLAG_NO_Y_BEARING,
    TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH, TEXTALIGN_CENTER, TEXTALIGN_MASK_HORIZONTAL, TEXTALIGN_MC,
    TEXTALIGN_ML, TextColorSplit,
};
use renet_ui::{
    BUTTONFLAG_LEFT, BUTTONFLAG_RIGHT, EditResult, EditState, HOTKEY_ENTER, HOTKEY_ESCAPE,
    LabelProperties, LineInput, UiCtx, UiId, UiRect,
};

use crate::editor::Editor;

/// `EditorButtonChecked`.
pub const DANGEROUS_ACTION: i32 = 9;
pub const POSITIVE_ACTION: i32 = 10;

/// `EditorFontSizes::MENU`.
pub const FONT_SIZE_MENU: f32 = 10.0;

/// The `Checked` value of a disabled button, `-1`.
pub const CHECKED_DISABLED: i32 = -1;

impl Editor {
    /// `UpdateTooltip`.
    pub(crate) fn update_tooltip(
        &mut self,
        ui: &UiCtx<'_>,
        id: UiId,
        rect: &UiRect,
        tooltip: Option<&str>,
    ) {
        if ui.mouse_inside(rect) && tooltip.is_none() {
            self.tooltip.clear();
        } else if ui.hot_item() == Some(id)
            && let Some(t) = tooltip
        {
            self.tooltip = t.to_string();
        }
    }

    /// `GetButtonColor`.
    pub(crate) fn button_color(ui: &UiCtx<'_>, id: UiId, checked: i32) -> ColorRgba {
        if checked < 0 {
            return ColorRgba::new(0.0, 0.0, 0.0, 0.5);
        }
        let hot = ui.hot_item() == Some(id);
        let c = ColorRgba::new;
        match checked {
            DANGEROUS_ACTION => c(1.0, 0.0, 0.0, if hot { 0.75 } else { 0.5 }),
            POSITIVE_ACTION => c(0.0, 1.0, 0.0, if hot { 0.75 } else { 0.5 }),
            8 => c(0.0, 0.0, 0.0, 0.0), // invisible
            7 => {
                // selected + game layers
                if hot {
                    c(1.0, 0.0, 0.0, 0.4)
                } else {
                    c(1.0, 0.0, 0.0, 0.2)
                }
            }
            6 => {
                // game layers
                if hot {
                    c(1.0, 1.0, 1.0, 0.4)
                } else {
                    c(1.0, 1.0, 1.0, 0.2)
                }
            }
            5 => {
                // selected + image/sound should be embedded
                if hot {
                    c(1.0, 0.0, 0.0, 0.75)
                } else {
                    c(1.0, 0.0, 0.0, 0.5)
                }
            }
            4 => {
                // image/sound should be embedded
                if hot {
                    c(1.0, 0.0, 0.0, 1.0)
                } else {
                    c(1.0, 0.0, 0.0, 0.875)
                }
            }
            3 => {
                // selected + unused image/sound
                if hot {
                    c(1.0, 0.0, 1.0, 0.75)
                } else {
                    c(1.0, 0.0, 1.0, 0.5)
                }
            }
            2 => {
                // unused image/sound
                if hot {
                    c(0.0, 0.0, 1.0, 0.75)
                } else {
                    c(0.0, 0.0, 1.0, 0.5)
                }
            }
            1 => {
                // selected
                if hot {
                    c(1.0, 0.0, 0.0, 0.75)
                } else {
                    c(1.0, 0.0, 0.0, 0.5)
                }
            }
            _ => {
                // regular
                if hot {
                    c(1.0, 1.0, 1.0, 0.75)
                } else {
                    c(1.0, 1.0, 1.0, 0.5)
                }
            }
        }
    }

    /// `DoButtonLogic`.
    pub(crate) fn do_button_logic(
        &mut self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        checked: i32,
        rect: &UiRect,
        flags: u32,
        tooltip: Option<&str>,
    ) -> i32 {
        if ui.mouse_inside(rect) && flags & BUTTONFLAG_RIGHT != 0 {
            self.ui_got_context = Some(id);
        }
        self.update_tooltip(ui, id, rect, tooltip);
        ui.do_button_logic(id, checked, rect, flags)
    }

    /// `DoButton_Editor`.
    pub(crate) fn do_button_editor(
        &mut self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        text: &str,
        checked: i32,
        rect: &UiRect,
        flags: u32,
        tooltip: Option<&str>,
    ) -> i32 {
        rect.draw(
            ui.gfx,
            Self::button_color(ui, id, checked),
            renet_graphics::Corners::ALL,
            3.0,
        );
        ui.label(rect, text, 10.0, TEXTALIGN_MC);
        let checked = checked % 2;
        self.do_button_logic(ui, id, checked, rect, flags, tooltip)
    }

    /// `DoButton_Env`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn do_button_env(
        &mut self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        text: &str,
        checked: i32,
        rect: &UiRect,
        tooltip: Option<&str>,
        base_color: ColorRgba,
        corners: i32,
    ) -> i32 {
        let bright = if checked != 0 { 1.0 } else { 0.5 };
        let alpha = if ui.hot_item() == Some(id) { 1.0 } else { 0.75 };
        let color = ColorRgba::new(
            base_color.r * bright,
            base_color.g * bright,
            base_color.b * bright,
            alpha,
        );
        rect.draw(ui.gfx, color, corners, 3.0);
        ui.label(rect, text, 10.0, TEXTALIGN_MC);
        let checked = checked % 2;
        self.do_button_logic(ui, id, checked, rect, BUTTONFLAG_LEFT, tooltip)
    }

    /// `DoButton_Ex`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn do_button_ex(
        &mut self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        text: &str,
        checked: i32,
        rect: &UiRect,
        flags: u32,
        tooltip: Option<&str>,
        corners: i32,
        font_size: f32,
        align: i32,
    ) -> i32 {
        rect.draw(ui.gfx, Self::button_color(ui, id, checked), corners, 3.0);
        let label = rect.v_margin(if align & TEXTALIGN_MASK_HORIZONTAL == TEXTALIGN_CENTER {
            1.0
        } else {
            5.0
        });
        let props = LabelProperties {
            max_width: label.w,
            ellipsis_at_end: true,
            ..Default::default()
        };
        ui.do_label(&label, text, font_size, align, &props);
        self.do_button_logic(ui, id, checked, rect, flags, tooltip)
    }

    /// `DoButton_Ex` with the default arguments (`CORNER_ALL`, 10, centered).
    pub(crate) fn do_button_ex_default(
        &mut self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        text: &str,
        checked: i32,
        rect: &UiRect,
        flags: u32,
        tooltip: Option<&str>,
        corners: i32,
    ) -> i32 {
        self.do_button_ex(
            ui,
            id,
            text,
            checked,
            rect,
            flags,
            tooltip,
            corners,
            10.0,
            TEXTALIGN_MC,
        )
    }

    /// `DoButton_FontIcon`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn do_button_font_icon(
        &mut self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        text: &str,
        checked: i32,
        rect: &UiRect,
        flags: u32,
        tooltip: Option<&str>,
        corners: i32,
        font_size: f32,
    ) -> i32 {
        rect.draw(ui.gfx, Self::button_color(ui, id, checked), corners, 3.0);

        ui.text.set_font_preset(FontPreset::IconFont);
        ui.text.set_render_flags(
            TEXT_RENDER_FLAG_ONLY_ADVANCE_WIDTH
                | TEXT_RENDER_FLAG_NO_X_BEARING
                | TEXT_RENDER_FLAG_NO_Y_BEARING,
        );
        ui.label(rect, text, font_size, TEXTALIGN_MC);
        ui.text.set_render_flags(0);
        ui.text.set_font_preset(FontPreset::DefaultFont);

        self.do_button_logic(ui, id, checked, rect, flags, tooltip)
    }

    /// `DoButton_MenuItem`.
    pub(crate) fn do_button_menu_item(
        &mut self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        text: &str,
        checked: i32,
        rect: &UiRect,
        flags: u32,
        tooltip: Option<&str>,
    ) -> i32 {
        if (ui.hot_item() == Some(id) && checked == 0) || checked > 0 {
            rect.draw(
                ui.gfx,
                Self::button_color(ui, id, checked),
                renet_graphics::Corners::ALL,
                3.0,
            );
        }

        let label = rect.v_margin(5.0);
        let mut props = LabelProperties {
            max_width: label.w,
            ellipsis_at_end: true,
            ..Default::default()
        };
        if checked < 0 {
            props.set_color(ColorRgba::new(0.6, 0.6, 0.6, 1.0));
        }
        ui.do_label(&label, text, 10.0, TEXTALIGN_ML, &props);

        self.do_button_logic(ui, id, checked, rect, flags, tooltip)
    }

    /// `DoButton_DraggableEx`: returns the button result, whether it was
    /// clicked and whether the drag was aborted.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn do_button_draggable_ex(
        &mut self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        text: &str,
        checked: i32,
        rect: &UiRect,
        flags: u32,
        tooltip: Option<&str>,
        corners: i32,
        font_size: f32,
    ) -> (i32, bool, bool) {
        rect.draw(ui.gfx, Self::button_color(ui, id, checked), corners, 3.0);

        let label = rect.v_margin(if rect.w > 20.0 { 5.0 } else { 0.0 });
        let props = LabelProperties {
            max_width: label.w,
            ellipsis_at_end: true,
            ..Default::default()
        };
        ui.do_label(&label, text, font_size, TEXTALIGN_MC, &props);

        if ui.mouse_inside(rect) && flags & BUTTONFLAG_RIGHT != 0 {
            self.ui_got_context = Some(id);
        }

        self.update_tooltip(ui, id, rect, tooltip);
        ui.do_draggable_button_logic(id, checked, rect)
    }

    /// `DoEditBox`.
    pub(crate) fn do_edit_box(
        &mut self,
        ui: &mut UiCtx<'_>,
        line_input: &LineInput,
        rect: &UiRect,
        font_size: f32,
        corners: i32,
        tooltip: Option<&str>,
        color_splits: &[TextColorSplit],
    ) -> bool {
        self.update_tooltip(ui, line_input.id(), rect, tooltip);
        ui.do_edit_box(line_input, rect, font_size, corners, color_splits)
    }

    /// `DoClearableEditBox`.
    pub(crate) fn do_clearable_edit_box(
        &mut self,
        ui: &mut UiCtx<'_>,
        line_input: &LineInput,
        rect: &UiRect,
        font_size: f32,
        corners: i32,
        tooltip: Option<&str>,
        color_splits: &[TextColorSplit],
    ) -> bool {
        self.update_tooltip(ui, line_input.id(), rect, tooltip);
        ui.do_clearable_edit_box(line_input, rect, font_size, corners, color_splits)
    }

    /// `UiDoValueSelector`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn ui_do_value_selector(
        &mut self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        rect: &UiRect,
        label: &str,
        mut current: i32,
        min: i32,
        max: i32,
        step: i32,
        scale: f32,
        tooltip: Option<&str>,
        is_degree: bool,
        is_hex: bool,
        corners: i32,
        color: Option<ColorRgba>,
        show_value: bool,
    ) -> EditResult<i32> {
        // logic
        let inside = ui.mouse_inside(rect);
        let base = if is_hex { 16 } else { 10 };

        let button_used = self.value_selector.button_used;
        if ui.hot_item() == Some(id) && button_used >= 0 && !ui.mouse_button(button_used) {
            ui.disable_mouse_lock();
            if ui.check_active_item(id) {
                ui.set_active_item(None);
            }
            if inside
                && ((button_used == 0
                    && !self.value_selector.did_scroll
                    && ui.do_double_click_logic(id))
                    || button_used == 1)
            {
                self.value_selector.last_text_id = Some(id);
                self.value_selector
                    .number_input
                    .set_integer(current, base, 6);
                self.value_selector.number_input.select_all();
            }
            self.value_selector.button_used = -1;
        }

        if self.value_selector.last_text_id == Some(id) {
            self.tooltip = "Type your number. Press enter to confirm.".to_string();
            let input = self.value_selector.number_input.clone();
            ui.set_active_item(Some(input.id()));
            self.do_edit_box(ui, &input, rect, 10.0, corners, None, &[]);

            if ui.consume_hotkey(HOTKEY_ENTER)
                || ((ui.mouse_button_clicked(1) || ui.mouse_button_clicked(0)) && !inside)
            {
                current = input.integer(base).clamp(min, max);
                ui.disable_mouse_lock();
                ui.set_active_item(None);
                self.value_selector.last_text_id = None;
            }

            if ui.consume_hotkey(HOTKEY_ESCAPE) {
                ui.disable_mouse_lock();
                ui.set_active_item(None);
                self.value_selector.last_text_id = None;
            }
        } else {
            if ui.check_active_item(id) {
                if self.value_selector.button_used == 0 && ui.mouse_button(0) {
                    let factor = if ui.input.shift_is_pressed() {
                        0.05
                    } else {
                        1.0
                    };
                    self.value_selector.scroll_value += ui.mouse_delta_x() * factor;

                    if self.value_selector.scroll_value.abs() >= scale {
                        let count = (self.value_selector.scroll_value / scale) as i32;
                        self.value_selector.scroll_value %= scale;
                        current += step * count;
                        current = current.clamp(min, max);
                        self.value_selector.did_scroll = true;

                        // Constrain to discrete steps
                        if count > 0 {
                            current = current / step * step;
                        } else {
                            current = ((current as f32 / step as f32).ceil() * step as f32) as i32;
                        }
                    }
                }

                if let Some(t) = tooltip
                    && self.value_selector.last_text_id != Some(id)
                {
                    self.tooltip = t.to_string();
                }
            } else if ui.hot_item() == Some(id) {
                if ui.mouse_button(0) {
                    self.value_selector.button_used = 0;
                    self.value_selector.did_scroll = false;
                    self.value_selector.scroll_value = 0.0;
                    ui.set_active_item(Some(id));
                    ui.enable_mouse_lock(id);
                } else if ui.mouse_button(1) {
                    self.value_selector.button_used = 1;
                    ui.set_active_item(Some(id));
                }

                if let Some(t) = tooltip
                    && self.value_selector.last_text_id != Some(id)
                {
                    self.tooltip = t.to_string();
                }
            }

            // render
            let text = if !label.is_empty() {
                if show_value {
                    format!("{label} {current}")
                } else {
                    label.to_string()
                }
            } else if is_degree {
                format!("{current}°")
            } else if is_hex {
                format!("#{:06X}", current)
            } else {
                format!("{current}")
            };
            let color = color.unwrap_or_else(|| Self::button_color(ui, id, 0));
            rect.draw(ui.gfx, color, corners, 3.0);
            ui.label(rect, &text, 10.0, TEXTALIGN_MC);
        }

        if inside && !ui.mouse_button(0) && !ui.mouse_button(1) {
            ui.set_hot_item(Some(id));
        }

        let mut state = EditState::None;
        if self.value_selector.editing == Some(id) {
            state = EditState::Editing;
        }
        if ((ui.check_active_item(id) && ui.check_mouse_lock() && self.value_selector.did_scroll)
            || self.value_selector.last_text_id == Some(id))
            && self.value_selector.editing != Some(id)
        {
            state = EditState::Start;
            self.value_selector.editing = Some(id);
        }
        if !ui.check_mouse_lock()
            && self.value_selector.last_text_id != Some(id)
            && self.value_selector.editing == Some(id)
        {
            state = EditState::End;
            self.value_selector.editing = None;
        }

        EditResult {
            state,
            value: current,
        }
    }

    /// `RenderBackground`.
    pub(crate) fn render_background(
        ui: &mut UiCtx<'_>,
        view: UiRect,
        texture: TextureHandle,
        size: f32,
        brightness: f32,
    ) {
        let gfx = &mut *ui.gfx;
        gfx.texture_set(texture);
        gfx.quads_begin();
        gfx.set_color_rgba(brightness, brightness, brightness, 1.0);
        gfx.quads_set_subset(0.0, 0.0, view.w / size, view.h / size);
        gfx.quads_draw_tl(&[QuadItem::new(view.x, view.y, view.w, view.h)]);
        gfx.quads_end();
    }
}
