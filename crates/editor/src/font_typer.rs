//! Port of `font_typer.{h,cpp}`: `CFontTyper`, the text mode (ctrl+t) that
//! places font tiles from the keyboard.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::OnceLock;
use std::time::Instant;

use renet_console::keys::*;
use renet_engine::storage::TYPE_ALL;
use renet_graphics::{QuadItem, TextureHandle, Vec2};
use renet_map::mapitems::{LAYERTYPE_TILES, Tile};
use renet_ui::{ConfirmPopupContext, ConfirmationResult, HOTKEY_ESCAPE, LineInput, UiCtx};

use crate::editor::{DIALOG_NONE, DIALOG_PSEUDO_FONT_TYPER, Editor};
use crate::history::{BrushDrawAction, HistoryType};
use crate::map_view::group_mapping;
use crate::mapitems::layer::LayerRef;
use renet_ui::input::InputEvent;

const LETTER_OFFSET: i32 = 1;
const NUMBER_OFFSET: i32 = 54;

/// `time_get_nanoseconds`.
fn time_ns() -> i64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_nanos() as i64
}

const MS_501: i64 = 501_000_000;
const MS_500: i64 = 500_000_000;
const S_1: i64 = 1_000_000_000;

/// `CFontTyper::CState` (per map).
#[derive(Clone, Default)]
pub struct FontTyperState {
    pub active: bool,
    pub text_index: (i32, i32),
    /// column a newline returns to
    pub line_start: Option<i32>,
    pub last_layer: Option<LayerRef>,
    pub tiles_placed_since_activate: i32,
}

impl FontTyperState {
    /// `Reset`.
    pub fn reset(&mut self) {
        *self = FontTyperState::default();
    }
}

/// `CFontTyper`.
pub struct FontTyper {
    cursor_render_time: i64,
    cursor_text_texture: TextureHandle,
    confirm_activate_popup_context: Rc<RefCell<ConfirmPopupContext>>,
}

impl Default for FontTyper {
    fn default() -> Self {
        FontTyper {
            cursor_render_time: 0,
            cursor_text_texture: TextureHandle::default(),
            confirm_activate_popup_context: Rc::new(RefCell::new(ConfirmPopupContext::new())),
        }
    }
}

impl Editor {
    /// `CFontTyper::OnInit`.
    pub(crate) fn font_typer_on_init(&mut self) {
        let mut g = self.graphics.borrow_mut();
        self.font_typer.cursor_text_texture = g.load_texture("editor/cursor_text.png", TYPE_ALL, 0);
    }

    fn font_typer_selected_layer(&self) -> Option<LayerRef> {
        self.map().selected_layer_type(0, LAYERTYPE_TILES)
    }

    /// `SetTile`.
    fn font_typer_set_tile(&mut self, pos: (i32, i32), index: u8, layer: &LayerRef) {
        let tile = Tile {
            index,
            flags: 0,
            skip: 0,
            must_be_0: 0,
        };
        self.tiles_set_tile(layer, pos.0, pos.1, tile);
        self.map_mut().ed.font_typer.tiles_placed_since_activate += 1;
    }

    /// `PlaceTile`.
    fn font_typer_place_tile(&mut self, index: u8, layer: &LayerRef) {
        let (width, height) = {
            let l = layer.borrow();
            let t = l.tiles().unwrap();
            (t.width, t.height)
        };
        {
            let state = &mut self.map_mut().ed.font_typer;
            // handle cursor behind right column and do line break
            if state.text_index.0 == width {
                if index == 0 {
                    return;
                }
                state.text_index.0 = state.line_start.unwrap_or(0);
                state.text_index.1 += 1;

                // corner case
                if state.text_index.1 >= height {
                    state.text_index.0 = width;
                    state.text_index.1 = height - 1;
                    return;
                }
            }

            if index != 0
                && (state.line_start.is_none() || Some(state.text_index.0) < state.line_start)
            {
                state.line_start = Some(state.text_index.0);
            }
        }
        let pos = self.map().ed.font_typer.text_index;
        self.font_typer_set_tile(pos, index, layer);
        self.map_mut().ed.font_typer.text_index.0 += 1;
    }

    /// `CFontTyper::OnInput`.
    pub(crate) fn font_typer_on_input(&mut self, ui: &mut UiCtx<'_>, event: &InputEvent) -> bool {
        let Some(layer) = self.font_typer_selected_layer() else {
            if self.map().ed.font_typer.active {
                self.font_typer_text_mode_off();
            }
            return false;
        };
        let (image, width, height, known_text_mode_layer) = {
            let l = layer.borrow();
            let t = l.tiles().unwrap();
            (t.image, t.width, t.height, t.known_text_mode_layer)
        };
        if image == -1 {
            return false;
        }

        if !self.map().ed.font_typer.active {
            if event.key == KEY_T
                && ui.input.modifier_is_pressed()
                && !ui.is_popup_open()
                && self.dialog == DIALOG_NONE
            {
                if known_text_mode_layer {
                    self.font_typer_text_mode_on(ui);
                } else {
                    let ctx = self.font_typer.confirm_activate_popup_context.clone();
                    {
                        let mut c = ctx.borrow_mut();
                        c.reset();
                        c.yes_no_buttons(|s| (self.localize)(s));
                        c.message = "Enable text mode? Pressing letters and numbers on your keyboard will place tiles.".to_string();
                    }
                    let (x, y) = (ui.mouse_x(), ui.mouse_y());
                    ui.show_popup_confirm(x, y, &ctx);
                }
            }
            return false;
        }

        // only handle key down and not also key up
        if event.flags & renet_ui::input::FLAG_PRESS == 0 {
            return false;
        }

        {
            let state = &mut self.map_mut().ed.font_typer;
            if let Some(start) = state.line_start {
                state.line_start = Some(start.max(0).min(width - 1));
            }
        }

        // handle all ctrl+S binds instead of writing "S"
        if ui.input.modifier_is_pressed() && ui.input.key_is_pressed(KEY_S) {
            self.font_typer_text_mode_off();
            return false;
        }

        if ui.input.modifier_is_pressed() && ui.input.key_is_pressed(KEY_V) {
            let clipboard = ui.input.clipboard_text();
            if !clipboard.is_empty() {
                if clipboard.len() > 10000 {
                    self.show_file_dialog_error(
                        ui,
                        &format!(
                            "The clipboard contains {} characters, please post it in chunks",
                            clipboard.len()
                        ),
                    );
                    return false;
                }
                let mut bytes = clipboard.into_bytes();
                renet_shared::str::sanitize(&mut bytes);
                for mut c in bytes {
                    if c == b'\r' {
                        continue;
                    }
                    if c == b'\t' {
                        c = b' ';
                    }

                    // handle space
                    if c == b' ' {
                        self.font_typer_place_tile(0, &layer);
                    }
                    // handle linebreaks
                    else if c == b'\n' {
                        let state = &mut self.map_mut().ed.font_typer;
                        if state.text_index.1 < height - 1 {
                            state.text_index.1 += 1;
                            if let Some(start) = state.line_start {
                                state.text_index.0 = start;
                            }
                        }
                    }
                    // handle numbers
                    else if c.is_ascii_digit() {
                        if c == b'0' {
                            self.font_typer_place_tile(
                                (KEY_0 - KEY_1 + NUMBER_OFFSET) as u8,
                                &layer,
                            );
                        } else {
                            self.font_typer_place_tile(
                                (c as i32 - b'1' as i32 + NUMBER_OFFSET) as u8,
                                &layer,
                            );
                        }
                    } else {
                        let c = c.to_ascii_uppercase();
                        if c.is_ascii_uppercase() {
                            self.font_typer_place_tile(
                                (c as i32 - b'A' as i32 + LETTER_OFFSET) as u8,
                                &layer,
                            );
                        }
                    }
                }
            }
            return false;
        }

        let key = event.key;
        // letters
        if (KEY_A..=KEY_Z).contains(&key) {
            self.font_typer_place_tile((key - KEY_A + LETTER_OFFSET) as u8, &layer);
        }
        // numbers
        if (KEY_1..=KEY_0).contains(&key) {
            self.font_typer_place_tile((key - KEY_1 + NUMBER_OFFSET) as u8, &layer);
        }
        if (KEY_KP_1..=KEY_KP_0).contains(&key) {
            self.font_typer_place_tile((key - KEY_KP_1 + NUMBER_OFFSET) as u8, &layer);
        }

        // deletion
        let text_x = self.map().ed.font_typer.text_index.0;
        if key == KEY_BACKSPACE && text_x > 0 {
            self.map_mut().ed.font_typer.text_index.0 -= 1;
            let pos = self.map().ed.font_typer.text_index;
            self.font_typer_set_tile(pos, 0, &layer);
        } else if key == KEY_DELETE && text_x < width {
            let pos = self.map().ed.font_typer.text_index;
            self.font_typer_set_tile(pos, 0, &layer);
        }

        // space
        if key == KEY_SPACE {
            self.font_typer_place_tile(0, &layer);
        }

        let get_index = |x: i32, y: i32| layer.borrow().get_tile(x, y).index;
        let modifier = ui.input.modifier_is_pressed();
        {
            let state = &mut self.map_mut().ed.font_typer;
            // newline
            if key == KEY_RETURN {
                state.text_index.1 += 1;
                if let Some(start) = state.line_start {
                    state.text_index.0 = start;
                }
            }

            // special key navigation
            if key == KEY_HOME {
                let mut start_index = state.line_start.unwrap_or(0);
                while start_index < width {
                    state.text_index.0 = start_index;
                    if get_index(start_index, state.text_index.1) != 0 {
                        break;
                    }
                    start_index += 1;
                }
                // no char found
                if get_index(state.text_index.0, state.text_index.1) == 0 {
                    state.text_index.0 = state.line_start.unwrap_or(0);
                }
            } else if key == KEY_END {
                let mut last_index = -1;
                for end_index in state.line_start.unwrap_or(0)..width {
                    if get_index(end_index, state.text_index.1) != 0 {
                        last_index = end_index;
                    }
                }
                state.text_index.0 = if last_index >= 0 {
                    last_index + 1
                } else {
                    state.line_start.unwrap_or(0)
                };
            }

            // arrow key navigation
            if key == KEY_LEFT {
                state.text_index.0 -= 1;
                if modifier {
                    while state.text_index.0 >= 1
                        && state.text_index.0 <= width - 2
                        && get_index(state.text_index.0, state.text_index.1) != 0
                    {
                        state.text_index.0 -= 1;
                    }
                }
            }
            if key == KEY_RIGHT {
                state.text_index.0 += 1;
                if modifier {
                    while state.text_index.0 >= 1
                        && state.text_index.0 <= width - 2
                        && get_index(state.text_index.0, state.text_index.1) != 0
                    {
                        state.text_index.0 += 1;
                    }
                }
            }
            if key == KEY_UP {
                state.text_index.1 -= 1;
            }
            if key == KEY_DOWN {
                state.text_index.1 += 1;
            }
            state.text_index.0 = state.text_index.0.max(0).min(width);
            state.text_index.1 = state.text_index.1.max(0).min(height - 1);
        }
        self.font_typer.cursor_render_time = time_ns() - MS_501;
        let (tx, ty) = self.map().ed.font_typer.text_index;
        let view = &self.map().ed.map_view;
        let center = (view.world_offset + view.editor_offset) * (1.0 / 32.0);
        let (dx, dy) = (tx as f32 - center.x, ty as f32 - center.y);
        let mut dist = (dx * dx + dy * dy).sqrt();
        dist /= view.world_zoom;
        if dist > 10.0 {
            let offset =
                Vec2::new(tx as f32, ty as f32) * 32.0 - self.map().ed.map_view.editor_offset;
            self.set_world_offset(offset);
        }

        false
    }

    /// `TextModeOn`.
    fn font_typer_text_mode_on(&mut self, _ui: &mut UiCtx<'_>) {
        let Some(layer) = self.font_typer_selected_layer() else {
            return;
        };
        if layer.borrow().tiles().unwrap().image == -1 {
            return;
        }

        self.font_typer_set_cursor();
        let state = &mut self.map_mut().ed.font_typer;
        state.tiles_placed_since_activate = 0;
        state.active = true;
        layer
            .borrow_mut()
            .tiles_mut()
            .unwrap()
            .known_text_mode_layer = true;

        // hack to not show picker when pressing space
        self.dialog = DIALOG_PSEUDO_FONT_TYPER;
    }

    /// `TextModeOff`.
    fn font_typer_text_mode_off(&mut self) {
        if self.dialog == DIALOG_PSEUDO_FONT_TYPER {
            self.dialog = DIALOG_NONE;
        }
        if self.map().ed.font_typer.tiles_placed_since_activate != 0 {
            let group = self.map().selected_group;
            let action = BrushDrawAction::new(self.map(), group);
            self.record_action_display(HistoryType::Editor, Box::new(action), Some("Font typer"));
        }
        self.map_mut().ed.font_typer.reset();
    }

    /// `SetCursor`.
    fn font_typer_set_cursor(&mut self) {
        let pos = self.map().ed.map_view.mouse_world_pos;
        self.map_mut().ed.font_typer.text_index = ((pos.x / 32.0) as i32, (pos.y / 32.0) as i32);
        self.font_typer.cursor_render_time = time_ns() - MS_501;
    }

    /// `CFontTyper::Render`.
    pub(crate) fn font_typer_render(&mut self, ui: &mut UiCtx<'_>) {
        let result = self
            .font_typer
            .confirm_activate_popup_context
            .borrow()
            .result;
        if result == ConfirmationResult::Confirmed {
            self.font_typer_text_mode_on(ui);
            self.font_typer
                .confirm_activate_popup_context
                .borrow_mut()
                .reset();
        }
        if self
            .font_typer
            .confirm_activate_popup_context
            .borrow()
            .result
            != ConfirmationResult::Unset
        {
            self.font_typer
                .confirm_activate_popup_context
                .borrow_mut()
                .reset();
        }

        if !self.map().ed.font_typer.active {
            return;
        }

        if ui.consume_hotkey(HOTKEY_ESCAPE) {
            self.font_typer_text_mode_off();
        }
        self.tooltip =
            "Type on your keyboard to insert letters and numbers. Press Escape to end text mode."
                .to_string();

        let Some(layer) = self.font_typer_selected_layer() else {
            return;
        };

        // exit if selected layer changes
        let last = self.map().ed.font_typer.last_layer.clone();
        if let Some(last) = last
            && !Rc::ptr_eq(&last, &layer)
        {
            self.font_typer_text_mode_off();
            self.map_mut().ed.font_typer.last_layer = Some(layer);
            return;
        }
        // exit if dialog or edit box pops up
        if self.dialog != DIALOG_PSEUDO_FONT_TYPER || LineInput::active_input().is_some() {
            self.font_typer_text_mode_off();
            return;
        }
        let (width, height) = {
            let l = layer.borrow();
            let t = l.tiles().unwrap();
            (t.width, t.height)
        };
        {
            let state = &mut self.map_mut().ed.font_typer;
            state.last_layer = Some(layer);
            state.text_index.0 = state.text_index.0.max(0).min(width);
            state.text_index.1 = state.text_index.1.max(0).min(height - 1);
        }

        let cur_time = time_ns();
        if cur_time - self.font_typer.cursor_render_time > S_1 {
            self.font_typer.cursor_render_time = time_ns();
        }
        if cur_time - self.font_typer.cursor_render_time > MS_500 {
            let Some(group) = self.map().selected_group() else {
                return;
            };
            let rect = {
                let map = self.map();
                group_mapping(ui.gfx, &group.borrow(), &map.ed.map_view, map.preview_zoom)
            };
            ui.gfx.map_screen(rect);
            let (tx, ty) = self.map().ed.font_typer.text_index;
            ui.gfx.wrap_clamp();
            ui.gfx.texture_set(self.font_typer.cursor_text_texture);
            ui.gfx.quads_begin();
            ui.gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
            ui.gfx.quads_draw_tl(&[QuadItem::new(
                tx as f32 * 32.0,
                ty as f32 * 32.0,
                32.0,
                32.0,
            )]);
            ui.gfx.quads_end();
            ui.gfx.wrap_normal();
            ui.map_screen();
        }
    }

    /// `CFontTyper::IsActive`.
    pub(crate) fn font_typer_is_active(&self) -> bool {
        self.map().ed.font_typer.active
    }
}
