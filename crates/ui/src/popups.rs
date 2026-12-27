//! The popup menu machinery and the built-in popups of
//! `game/client/ui_popups.cpp`: message, confirmation, selection (with the
//! drop-down built on it) and the color picker.
//!
//! A popup is a [`PopupMenu`] behind `Rc<RefCell<..>>`: the UI keeps a
//! handle while the popup is open (the original keeps the context pointer
//! and a function pointer), and the caller keeps its own handle to read the
//! result. Any `FnMut(&mut UiCtx, UiRect, bool) -> PopupResult` closure is a
//! popup too.

use std::cell::RefCell;
use std::rc::Rc;

use renet_graphics::{ColorRgba, Corners};
use renet_text::{DEFAULT_TEXT_COLOR, TEXTALIGN_MC, TEXTALIGN_ML};

use crate::color::{
    ColorHsla, ColorHsva, hsl_to_hsv, hsl_to_rgb, hsv_to_hsl, hsv_to_rgb, pack_alpha_last,
    rgb_to_hsl, unpack_alpha_last,
};
use crate::elements::UiElement;
use crate::id::{ButtonContainer, UiId};
use crate::rect::UiRect;
use crate::scroll_region::{ScrollRegion, ScrollRegionParams};
use crate::ui::{
    EditResult, EditState, FONTMOD_HEIGHT, HOTKEY_ENTER, HOTKEY_ESCAPE, MenuButtonProperties,
    UiCtx, ValueSelectorProperties,
};
use crate::util::{maxf, minf, round_to_int};

/// `EPopupMenuFunctionResult`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopupResult {
    /// The popup stays open.
    KeepOpen,
    /// The popup closes.
    CloseCurrent,
    /// The popup and every popup above it close.
    CloseCurrentAndDescendants,
}

/// A popup's render function (`FPopupMenuFunction` with its context).
pub trait PopupMenu {
    /// Draws the popup's contents in `view`; only the `active` (top-most)
    /// popup should handle keys and mouse.
    fn render(&mut self, ui: &mut UiCtx<'_>, view: UiRect, active: bool) -> PopupResult;
}

impl<F: FnMut(&mut UiCtx<'_>, UiRect, bool) -> PopupResult> PopupMenu for F {
    fn render(&mut self, ui: &mut UiCtx<'_>, view: UiRect, active: bool) -> PopupResult {
        self(ui, view, active)
    }
}

/// `SPopupMenuProperties`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PopupMenuProperties {
    pub corners: i32,
    pub border_color: ColorRgba,
    pub background_color: ColorRgba,
}

impl Default for PopupMenuProperties {
    fn default() -> Self {
        PopupMenuProperties {
            corners: Corners::ALL,
            border_color: ColorRgba::new(0.5, 0.5, 0.5, 0.75),
            background_color: ColorRgba::new(0.0, 0.0, 0.0, 0.75),
        }
    }
}

/// `SPopupMenu::POPUP_BORDER`.
pub const POPUP_BORDER: f32 = 1.0;
/// `SPopupMenu::POPUP_MARGIN`.
pub const POPUP_MARGIN: f32 = 4.0;

/// `SPopupMenu`.
pub(crate) struct PopupMenuEntry {
    pub(crate) id: UiId,
    pub(crate) props: PopupMenuProperties,
    pub(crate) rect: UiRect,
    pub(crate) popup: Rc<RefCell<dyn PopupMenu>>,
    pub(crate) anim: f32,
    pub(crate) closing: bool,
    pub(crate) is_dropdown: bool,
}

impl UiCtx<'_> {
    /// `DoPopupMenu`: opens a popup at (`x`, `y`), moved to stay on screen.
    #[allow(clippy::too_many_arguments)]
    pub fn do_popup_menu(
        &mut self,
        id: UiId,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        popup: Rc<RefCell<dyn PopupMenu>>,
        props: PopupMenuProperties,
    ) {
        self.do_popup_menu_inner(id, x, y, width, height, popup, props, false);
    }

    #[allow(clippy::too_many_arguments)]
    fn do_popup_menu_inner(
        &mut self,
        id: UiId,
        mut x: f32,
        mut y: f32,
        width: f32,
        height: f32,
        popup: Rc<RefCell<dyn PopupMenu>>,
        props: PopupMenuProperties,
        is_dropdown: bool,
    ) {
        const MARGIN: f32 = POPUP_BORDER + POPUP_MARGIN;
        let screen = self.screen();
        if x + width > screen.w - MARGIN {
            x = maxf(x - width, MARGIN);
        }
        if y + height > screen.h - MARGIN {
            y = maxf(y - height, MARGIN);
        }
        // Replace any closing instance of the same popup so reopening animates cleanly.
        self.ui.popup_menus.retain(|p| !(p.closing && p.id == id));
        let start_anim = if self.ui.anim_config.menu_anim_other {
            0.0
        } else {
            1.0
        };
        self.ui.popup_menus.push(PopupMenuEntry {
            id,
            props,
            rect: UiRect::new(x, y, width, height),
            popup,
            anim: start_anim,
            closing: false,
            is_dropdown,
        });
        self.ui.emit_sound(crate::ui::UiSoundKind::Open);
    }

    /// `RenderPopupMenus`.
    pub fn render_popup_menus(&mut self) {
        let animate = self.ui.anim_config.menu_anim_other;
        let dt = self.ui.anim.dt();
        let top_open = self.ui.popup_menus.iter().rposition(|p| !p.closing);

        let mut i = 0;
        while i < self.ui.popup_menus.len() {
            if animate {
                let entry = &mut self.ui.popup_menus[i];
                let step = dt * if entry.closing { 9.5 } else { 8.5 };
                if entry.closing {
                    entry.anim = (entry.anim - step).max(0.0);
                    if entry.anim <= 0.005 {
                        self.ui.popup_menus.remove(i);
                        continue;
                    }
                } else {
                    entry.anim = (entry.anim + step).min(1.0);
                }
            } else if self.ui.popup_menus[i].closing {
                self.ui.popup_menus.remove(i);
                continue;
            } else {
                self.ui.popup_menus[i].anim = 1.0;
            }

            let entry = &self.ui.popup_menus[i];
            let id = entry.id;
            let menu_rect = entry.rect;
            let props = entry.props;
            let popup = entry.popup.clone();
            let anim = entry.anim;
            let closing = entry.closing;
            let is_dropdown = entry.is_dropdown;
            let inside = self.ui.mouse_inside(&menu_rect);
            let active = !closing && top_open == Some(i);

            if active {
                // Prevent UI elements below the popup menu from being activated.
                self.ui.set_hot_item(Some(id));
            }

            if !closing {
                if self.ui.check_active_item(id) {
                    if !self.ui.mouse_button(0) {
                        if !inside {
                            self.ui.close_popup_menu(id, false);
                            if !animate {
                                continue;
                            }
                        } else {
                            self.ui.set_active_item(None);
                        }
                    }
                } else if self.ui.hot_item() == Some(id) && self.ui.mouse_button(0) {
                    self.ui.set_active_item(Some(id));
                }

                if inside {
                    // Prevent scroll regions directly behind popup menus from using the mouse scroll events.
                    self.ui.set_hot_scroll_region(None);
                }
            }

            let mut anim_rect = menu_rect;
            let mut alpha_mul = 1.0;
            let clipped = animate && anim < 0.999;
            if clipped {
                let eased = if is_dropdown {
                    crate::anim::ease_out_cubic(anim)
                } else if !closing {
                    crate::anim::ease_out_back(anim)
                } else {
                    crate::anim::ease_out_cubic(anim)
                };
                alpha_mul = eased.clamp(0.0, 1.0);
                if is_dropdown {
                    let vis_h = maxf(menu_rect.h * (0.12 + 0.88 * eased), (POPUP_BORDER + POPUP_MARGIN) * 2.0 + 2.0);
                    if props.corners == renet_graphics::Corners::T {
                        anim_rect.y = menu_rect.y + menu_rect.h - vis_h;
                    }
                    anim_rect.h = vis_h;
                } else {
                    let scale = 0.92 + 0.08 * eased;
                    let w = menu_rect.w * scale;
                    let h = menu_rect.h * scale;
                    anim_rect = UiRect::new(
                        menu_rect.x + (menu_rect.w - w) * 0.5,
                        menu_rect.y + (menu_rect.h - h) * 0.5,
                        w,
                        h,
                    );
                }
            }

            let mut border_color = props.border_color;
            let mut bg_color = props.background_color;
            border_color.a *= alpha_mul;
            bg_color.a *= alpha_mul;

            let mut popup_rect = anim_rect;
            popup_rect.draw(self.gfx, border_color, props.corners, 3.0);
            popup_rect = popup_rect.margin(POPUP_BORDER);
            popup_rect.draw(self.gfx, bg_color, props.corners, 3.0);

            if clipped {
                self.clip_enable(&popup_rect);
            }
            let inner_rect = menu_rect.margin(POPUP_BORDER + POPUP_MARGIN);
            let result = popup.borrow_mut().render(self, inner_rect, active);
            if clipped {
                self.clip_disable();
            }

            if !closing
                && (result != PopupResult::KeepOpen
                    || (active && self.ui.consume_hotkey(HOTKEY_ESCAPE)))
            {
                self.ui
                    .close_popup_menu(id, result == PopupResult::CloseCurrentAndDescendants);
                if !animate {
                    continue;
                }
            }
            i += 1;
        }
    }

    /// `ShowPopupMessage`.
    pub fn show_popup_message(
        &mut self,
        x: f32,
        y: f32,
        context: &Rc<RefCell<MessagePopupContext>>,
    ) {
        let message = context.borrow().message.clone();
        let text_width = minf(
            (self.text.text_width(
                self.gfx,
                MessagePopupContext::POPUP_FONT_SIZE,
                &message,
                None,
                -1.0,
                0,
            ) + 0.5)
                .ceil(),
            MessagePopupContext::POPUP_MAX_WIDTH,
        );
        let text_height = self
            .text
            .text_size(
                self.gfx,
                MessagePopupContext::POPUP_FONT_SIZE,
                &message,
                None,
                text_width,
                0,
            )
            .height;
        let id = context.borrow().id;
        self.do_popup_menu(
            id,
            x,
            y,
            text_width + 10.0,
            text_height + 10.0,
            context.clone(),
            PopupMenuProperties::default(),
        );
    }

    /// `ShowPopupConfirm`.
    pub fn show_popup_confirm(
        &mut self,
        x: f32,
        y: f32,
        context: &Rc<RefCell<ConfirmPopupContext>>,
    ) {
        let message = context.borrow().message.clone();
        let text_width = minf(
            (self.text.text_width(
                self.gfx,
                ConfirmPopupContext::POPUP_FONT_SIZE,
                &message,
                None,
                -1.0,
                0,
            ) + 0.5)
                .ceil(),
            ConfirmPopupContext::POPUP_MAX_WIDTH,
        );
        let text_height = self
            .text
            .text_size(
                self.gfx,
                ConfirmPopupContext::POPUP_FONT_SIZE,
                &message,
                None,
                text_width,
                0,
            )
            .height;
        let popup_height = text_height
            + ConfirmPopupContext::POPUP_BUTTON_HEIGHT
            + ConfirmPopupContext::POPUP_BUTTON_SPACING
            + 10.0;
        context.borrow_mut().result = ConfirmationResult::Unset;
        let id = context.borrow().id;
        self.do_popup_menu(
            id,
            x,
            y,
            text_width + 10.0,
            popup_height,
            context.clone(),
            PopupMenuProperties::default(),
        );
    }

    /// `ShowPopupSelection`.
    pub fn show_popup_selection(
        &mut self,
        mut x: f32,
        mut y: f32,
        context: &Rc<RefCell<SelectionPopupContext>>,
    ) {
        let screen = self.screen();
        let (id, width, popup_height, props) = {
            let mut c = context.borrow_mut();
            let bb = self.text.text_bounding_box(
                self.gfx,
                c.font_size,
                &c.message,
                None,
                c.width,
                0.0,
                0,
            );
            let popup_height = minf(
                (if c.message.is_empty() {
                    -c.entry_spacing
                } else {
                    bb.h
                }) + c.entries.len() as f32 * (c.entry_height + c.entry_spacing)
                    + (POPUP_BORDER + POPUP_MARGIN) * 2.0,
                screen.h * 0.4,
            );
            c.selection = None;
            c.selection_index = -1;
            c.props.corners = Corners::ALL;
            if c.alignment_height >= 0.0 {
                const MARGIN: f32 = POPUP_BORDER + POPUP_MARGIN;
                if x + c.width > screen.w - MARGIN {
                    x = maxf(x - c.width, MARGIN);
                }
                if y + c.alignment_height + popup_height > screen.h - MARGIN {
                    y -= popup_height;
                    c.props.corners = Corners::T;
                } else {
                    y += c.alignment_height;
                    c.props.corners = Corners::B;
                }
            }
            (c.id, c.width, popup_height, c.props)
        };
        self.do_popup_menu_inner(id, x, y, width, popup_height, context.clone(), props, true);
    }

    /// `ShowPopupColorPicker`.
    pub fn show_popup_color_picker(
        &mut self,
        x: f32,
        y: f32,
        context: &Rc<RefCell<ColorPickerPopupContext>>,
    ) {
        let id = {
            let mut c = context.borrow_mut();
            if c.color_mode == ColorPickerMode::Unset {
                c.color_mode = ColorPickerMode::Hsva;
            }
            c.id
        };
        self.do_popup_menu(
            id,
            x,
            y,
            160.0 + 10.0,
            209.0 + 10.0,
            context.clone(),
            PopupMenuProperties::default(),
        );
    }

    /// `DoDropDown`: a menu button that opens a selection popup; returns the
    /// new selection (or `cur_selection`).
    pub fn do_drop_down(
        &mut self,
        rect: &UiRect,
        cur_selection: i32,
        strs: &[&str],
        state: &mut DropDownState,
    ) -> i32 {
        if !state.init {
            self.ui.add_ui_element(&state.ui_element);
            state.init = true;
        }

        let label = if cur_selection > -1 {
            strs[cur_selection as usize].to_owned()
        } else {
            String::new()
        };
        let mut label_fn = || label.clone();

        let mut props = MenuButtonProperties {
            hint_requires_string_check: true,
            hint_can_change_position_or_size: true,
            show_drop_down_icon: true,
            ..MenuButtonProperties::default()
        };
        let popup_id = state.selection_popup_context.borrow().id;
        if self.ui.is_popup_open_id(popup_id) {
            props.corners = Corners::ALL & !state.selection_popup_context.borrow().props.corners;
        }
        if self.do_button_menu(
            &state.ui_element,
            state.button_container.id(),
            &mut label_fn,
            rect,
            &props,
        ) != 0
        {
            {
                let mut c = state.selection_popup_context.borrow_mut();
                c.reset();
                c.props.border_color = ColorRgba::new(0.7, 0.7, 0.7, 0.9);
                c.props.background_color = ColorRgba::new(0.0, 0.0, 0.0, 0.25);
                c.entries.extend(strs.iter().map(|s| (*s).to_owned()));
                c.entry_height = rect.h;
                c.entry_padding = if rect.h >= 20.0 { 2.0 } else { 1.0 };
                c.font_size = (c.entry_height - 2.0 * c.entry_padding) * FONTMOD_HEIGHT;
                c.width = rect.w;
                c.alignment_height = rect.h;
                c.transparent_buttons = true;
            }
            let context = state.selection_popup_context.clone();
            self.show_popup_selection(rect.x, rect.y, &context);
        }

        let mut c = state.selection_popup_context.borrow_mut();
        if c.selection_index >= 0 {
            let new_selection = c.selection_index;
            if self.ui.anim_config.menu_anim_other {
                c.selection = None;
                c.selection_index = -1;
            } else {
                c.reset();
            }
            return new_selection;
        }
        cur_selection
    }
}

/// `SMessagePopupContext`.
#[derive(Debug)]
pub struct MessagePopupContext {
    id: UiId,
    /// `m_aMessage` (1024 bytes upstream).
    pub message: String,
    pub text_color: ColorRgba,
}

impl Default for MessagePopupContext {
    fn default() -> Self {
        MessagePopupContext {
            id: UiId::new_unique(),
            message: String::new(),
            text_color: DEFAULT_TEXT_COLOR,
        }
    }
}

impl MessagePopupContext {
    pub const POPUP_MAX_WIDTH: f32 = 200.0;
    pub const POPUP_FONT_SIZE: f32 = 10.0;

    pub fn new() -> Self {
        Self::default()
    }
    /// The popup id (the context's address upstream).
    pub fn id(&self) -> UiId {
        self.id
    }
    /// `DefaultColor`.
    pub fn default_color(&mut self) {
        self.text_color = DEFAULT_TEXT_COLOR;
    }
    /// `ErrorColor`.
    pub fn error_color(&mut self) {
        self.text_color = ColorRgba::new(1.0, 0.0, 0.0, 1.0);
    }
}

impl PopupMenu for MessagePopupContext {
    fn render(&mut self, ui: &mut UiCtx<'_>, view: UiRect, active: bool) -> PopupResult {
        ui.text.set_text_color(self.text_color);
        ui.text.text(
            ui.gfx,
            view.x,
            view.y,
            Self::POPUP_FONT_SIZE,
            &self.message,
            view.w,
        );
        ui.text.set_text_color(DEFAULT_TEXT_COLOR);
        if active && ui.ui.consume_hotkey(HOTKEY_ENTER) {
            PopupResult::CloseCurrent
        } else {
            PopupResult::KeepOpen
        }
    }
}

/// `SConfirmPopupContext::EConfirmationResult`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ConfirmationResult {
    #[default]
    Unset,
    Confirmed,
    Canceled,
}

/// `SConfirmPopupContext`.
#[derive(Debug)]
pub struct ConfirmPopupContext {
    id: UiId,
    /// `m_aPositiveButtonLabel` (128 bytes upstream).
    pub positive_button_label: String,
    /// `m_aNegativeButtonLabel` (128 bytes upstream).
    pub negative_button_label: String,
    /// `m_aMessage` (1024 bytes upstream).
    pub message: String,
    pub result: ConfirmationResult,
    pub cancel_button: ButtonContainer,
    pub confirm_button: ButtonContainer,
}

impl Default for ConfirmPopupContext {
    fn default() -> Self {
        ConfirmPopupContext {
            id: UiId::new_unique(),
            positive_button_label: String::new(),
            negative_button_label: String::new(),
            message: String::new(),
            result: ConfirmationResult::Unset,
            cancel_button: ButtonContainer::new(),
            confirm_button: ButtonContainer::new(),
        }
    }
}

impl ConfirmPopupContext {
    pub const POPUP_MAX_WIDTH: f32 = 200.0;
    pub const POPUP_FONT_SIZE: f32 = 10.0;
    pub const POPUP_BUTTON_HEIGHT: f32 = 12.0;
    pub const POPUP_BUTTON_SPACING: f32 = 5.0;

    pub fn new() -> Self {
        Self::default()
    }
    /// The popup id.
    pub fn id(&self) -> UiId {
        self.id
    }
    /// `Reset`.
    pub fn reset(&mut self) {
        self.result = ConfirmationResult::Unset;
    }
    /// `YesNoButtons` (with the UI's localization).
    pub fn yes_no_buttons(&mut self, localize: impl Fn(&str) -> String) {
        self.positive_button_label = crate::util::truncate_c(&localize("Yes"), 128).to_owned();
        self.negative_button_label = crate::util::truncate_c(&localize("No"), 128).to_owned();
    }
}

impl PopupMenu for ConfirmPopupContext {
    fn render(&mut self, ui: &mut UiCtx<'_>, view: UiRect, active: bool) -> PopupResult {
        let (label, button_bar) = view.h_split_bottom(Self::POPUP_BUTTON_HEIGHT);
        let (cancel_button, confirm_button) = button_bar.v_split_mid(Self::POPUP_BUTTON_SPACING);

        ui.text.text(
            ui.gfx,
            label.x,
            label.y,
            Self::POPUP_FONT_SIZE,
            &self.message,
            label.w,
        );

        let negative = self.negative_button_label.clone();
        if ui.do_button_popup_menu(
            &self.cancel_button,
            &negative,
            &cancel_button,
            Self::POPUP_FONT_SIZE,
            TEXTALIGN_MC,
            0.0,
            false,
            true,
            None,
        ) != 0
        {
            self.result = ConfirmationResult::Canceled;
            return PopupResult::CloseCurrent;
        }

        let positive = self.positive_button_label.clone();
        if ui.do_button_popup_menu(
            &self.confirm_button,
            &positive,
            &confirm_button,
            Self::POPUP_FONT_SIZE,
            TEXTALIGN_MC,
            0.0,
            false,
            true,
            None,
        ) != 0
            || (active && ui.ui.consume_hotkey(HOTKEY_ENTER))
        {
            self.result = ConfirmationResult::Confirmed;
            return PopupResult::CloseCurrent;
        }

        PopupResult::KeepOpen
    }
}

/// `SSelectionPopupContext`. It owns the scroll region the original takes
/// through `m_pScrollRegion` (one region per context there too).
pub struct SelectionPopupContext {
    id: UiId,
    pub scroll_region: ScrollRegion,
    pub props: PopupMenuProperties,
    /// `m_aMessage` (256 bytes upstream).
    pub message: String,
    pub entries: Vec<String>,
    pub button_containers: Vec<ButtonContainer>,
    /// `m_pSelection` as an index into `entries`.
    pub selection: Option<usize>,
    pub selection_index: i32,
    pub entry_height: f32,
    pub entry_padding: f32,
    pub entry_spacing: f32,
    pub font_size: f32,
    pub width: f32,
    pub alignment_height: f32,
    pub transparent_buttons: bool,
}

impl Default for SelectionPopupContext {
    fn default() -> Self {
        let mut c = SelectionPopupContext {
            id: UiId::new_unique(),
            scroll_region: ScrollRegion::new(),
            props: PopupMenuProperties::default(),
            message: String::new(),
            entries: Vec::new(),
            button_containers: Vec::new(),
            selection: None,
            selection_index: -1,
            entry_height: 0.0,
            entry_padding: 0.0,
            entry_spacing: 0.0,
            font_size: 0.0,
            width: 0.0,
            alignment_height: 0.0,
            transparent_buttons: false,
        };
        c.reset();
        c
    }
}

impl SelectionPopupContext {
    pub fn new() -> Self {
        Self::default()
    }
    /// The popup id.
    pub fn id(&self) -> UiId {
        self.id
    }
    /// `Reset` (keeps the scroll region). The button containers are kept as
    /// well: the original's `clear()` keeps the vector's storage, so the
    /// buttons of a reopened popup have the same addresses (ids).
    pub fn reset(&mut self) {
        self.props = PopupMenuProperties::default();
        self.message.clear();
        self.selection = None;
        self.selection_index = -1;
        self.entries.clear();
        self.entry_height = 12.0;
        self.entry_padding = 0.0;
        self.entry_spacing = 5.0;
        self.font_size = 10.0;
        self.width = 300.0 + (POPUP_BORDER + POPUP_MARGIN) * 2.0;
        self.alignment_height = -1.0;
        self.transparent_buttons = false;
    }
    /// The selected entry (`m_pSelection`).
    pub fn selected(&self) -> Option<&str> {
        self.selection.map(|i| self.entries[i].as_str())
    }
}

impl PopupMenu for SelectionPopupContext {
    fn render(&mut self, ui: &mut UiCtx<'_>, mut view: UiRect, active: bool) -> PopupResult {
        let params = ScrollRegionParams {
            scrollbar_thickness: 10.0,
            scrollbar_margin: POPUP_MARGIN,
            scrollbar_no_outer_margin: true,
            scroll_unit: 3.0 * (self.entry_height + self.entry_spacing),
            ..ScrollRegionParams::default()
        };
        self.scroll_region.begin(ui, &mut view, Some(&params));

        if !self.message.is_empty() {
            let bb = ui.text.text_bounding_box(
                ui.gfx,
                self.font_size,
                &self.message,
                None,
                self.width,
                0.0,
                0,
            );
            let (slot, rest) = view.h_split_top(bb.h);
            view = rest;
            if self.scroll_region.add_rect(&slot, false) {
                ui.text.text(
                    ui.gfx,
                    slot.x,
                    slot.y,
                    self.font_size,
                    &self.message,
                    slot.w,
                );
            }
        }

        self.button_containers
            .resize_with(self.entries.len(), ButtonContainer::new);

        for index in 0..self.entries.len() {
            if !self.message.is_empty() || index != 0 {
                view = view.h_split_top(self.entry_spacing).1;
            }
            let (slot, rest) = view.h_split_top(self.entry_height);
            view = rest;
            if self.scroll_region.add_rect(&slot, false)
                && ui.do_button_popup_menu(
                    &self.button_containers[index],
                    &self.entries[index],
                    &slot,
                    self.font_size,
                    TEXTALIGN_ML,
                    self.entry_padding,
                    self.transparent_buttons,
                    active,
                    None,
                ) != 0
            {
                self.selection = Some(index);
                self.selection_index = index as i32;
            }
        }

        self.scroll_region.end(ui);

        if self.selection.is_none() {
            PopupResult::KeepOpen
        } else {
            PopupResult::CloseCurrent
        }
    }
}

/// `SDropDownState`.
pub struct DropDownState {
    pub selection_popup_context: Rc<RefCell<SelectionPopupContext>>,
    pub ui_element: UiElement,
    pub button_container: ButtonContainer,
    pub init: bool,
}

impl Default for DropDownState {
    fn default() -> Self {
        DropDownState {
            selection_popup_context: Rc::new(RefCell::new(SelectionPopupContext::new())),
            ui_element: UiElement::new(),
            button_container: ButtonContainer::new(),
            init: false,
        }
    }
}

impl DropDownState {
    pub fn new() -> Self {
        Self::default()
    }
}

/// `SColorPickerPopupContext::EColorPickerMode`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorPickerMode {
    #[default]
    Unset = -1,
    Hsva = 0,
    Rgba = 1,
    Hsla = 2,
}

/// `SColorPickerPopupContext`.
#[derive(Debug)]
pub struct ColorPickerPopupContext {
    id: UiId,
    pub color_mode: ColorPickerMode,
    pub alpha: bool,
    /// `m_pHslaColor`: when set, the popup writes the packed HSLA color here
    /// every frame (the original writes through a pointer, usually into a
    /// config variable).
    pub hsla_color: Option<u32>,
    pub hsva_color: ColorHsva,
    pub rgba_color: ColorRgba,
    pub hsla_color_value: ColorHsla,
    hue_picker_id: UiId,
    color_picker_id: UiId,
    value_selector_ids: [UiId; 5],
    pub mode_buttons: [ButtonContainer; 3],
    pub state: EditState,
}

impl Default for ColorPickerPopupContext {
    fn default() -> Self {
        ColorPickerPopupContext {
            id: UiId::new_unique(),
            color_mode: ColorPickerMode::Unset,
            alpha: false,
            hsla_color: None,
            hsva_color: ColorHsva::default(),
            rgba_color: ColorRgba::default(),
            hsla_color_value: ColorHsla::default(),
            hue_picker_id: UiId::new_unique(),
            color_picker_id: UiId::new_unique(),
            value_selector_ids: std::array::from_fn(|_| UiId::new_unique()),
            mode_buttons: std::array::from_fn(|_| ButtonContainer::new()),
            state: EditState::None,
        }
    }
}

impl ColorPickerPopupContext {
    pub fn new() -> Self {
        Self::default()
    }
    /// The popup id.
    pub fn id(&self) -> UiId {
        self.id
    }
    /// The ids of the hue picker, the color area and the five value
    /// selectors (for tests).
    pub fn item_ids(&self) -> (UiId, UiId, [UiId; 5]) {
        (
            self.hue_picker_id,
            self.color_picker_id,
            self.value_selector_ids,
        )
    }
}

impl PopupMenu for ColorPickerPopupContext {
    fn render(&mut self, ui: &mut UiCtx<'_>, view: UiRect, _active: bool) -> PopupResult {
        self.state = EditState::None;

        let (colors_area, bottom_area) = view.h_split_top(140.0);
        let (mut colors_area, hue_area) = colors_area.v_split_right(20.0);

        let bottom_area = bottom_area.h_split_top(3.0).1;
        let mut hue_area = hue_area.v_split_left(3.0).1;

        let (hue_rect, bottom_area) = bottom_area.h_split_top(20.0);
        let bottom_area = bottom_area.h_split_top(3.0).1;

        const VALUE_PADDING: f32 = 5.0;
        let hsv_value_width = (hue_rect.w - VALUE_PADDING * 2.0) / 3.0;
        let hex_value_width = hsv_value_width * 2.0 + VALUE_PADDING;

        let (hue_rect, sat_rect) = hue_rect.v_split_left(hsv_value_width);
        let sat_rect = sat_rect.v_split_left(VALUE_PADDING).1;
        let (sat_rect, value_rect) = sat_rect.v_split_left(hsv_value_width);
        let value_rect = value_rect.v_split_left(VALUE_PADDING).1;

        let (hex_rect, bottom_area) = bottom_area.h_split_top(20.0);
        let bottom_area = bottom_area.h_split_top(3.0).1;
        let (hex_rect, alpha_rect) = hex_rect.v_split_left(hex_value_width);
        let alpha_rect = alpha_rect.v_split_left(VALUE_PADDING).1;
        let (mut mode_button_area, _) = bottom_area.h_split_top(20.0);

        let black = ColorRgba::new(0.0, 0.0, 0.0, 0.5);

        hue_area.draw(ui.gfx, black, Corners::NONE, 0.0);
        hue_area = hue_area.margin(1.0);

        colors_area.draw(ui.gfx, black, Corners::NONE, 0.0);
        colors_area = colors_area.margin(1.0);

        let mut picker_hsv = self.hsva_color;
        let mut picker_rgb = self.rgba_color;
        let mut picker_hsl = self.hsla_color_value;

        // Color Area
        let tl = hsv_to_rgb(ColorHsva::new(picker_hsv.h, 0.0, 1.0, 1.0));
        let tr = hsv_to_rgb(ColorHsva::new(picker_hsv.h, 1.0, 1.0, 1.0));
        colors_area.draw4(ui.gfx, tl, tr, tl, tr, Corners::NONE, 0.0);

        let top = ColorRgba::new(0.0, 0.0, 0.0, 0.0);
        let bottom = ColorRgba::new(0.0, 0.0, 0.0, 1.0);
        colors_area.draw4(ui.gfx, top, top, bottom, bottom, Corners::NONE, 0.0);

        // Hue Area
        const COLOR_INDICES: [[f32; 3]; 7] = [
            [1.0, 0.0, 0.0], // red
            [1.0, 0.0, 1.0], // magenta
            [0.0, 0.0, 1.0], // blue
            [0.0, 1.0, 1.0], // cyan
            [0.0, 1.0, 0.0], // green
            [1.0, 1.0, 0.0], // yellow
            [1.0, 0.0, 0.0], // red
        ];
        let hue_picker_offset = hue_area.h / 6.0;
        let mut hue_partial_area = hue_area;
        hue_partial_area.h = hue_picker_offset;
        for j in 0..COLOR_INDICES.len() - 1 {
            let a = COLOR_INDICES[j];
            let b = COLOR_INDICES[j + 1];
            let tl = ColorRgba::new(a[0], a[1], a[2], 1.0);
            let bl = ColorRgba::new(b[0], b[1], b[2], 1.0);
            hue_partial_area.y = hue_area.y + hue_picker_offset * j as f32;
            hue_partial_area.draw4(ui.gfx, tl, tl, bl, bl, Corners::NONE, 0.0);
        }

        let alpha_enabled = self.alpha;
        let ids = self.value_selector_ids;
        let render_alpha_selector = |ui: &mut UiCtx<'_>, old_a: u32| -> EditResult<i64> {
            if alpha_enabled {
                ui.do_value_selector_with_state(
                    ids[3],
                    &alpha_rect,
                    "A:",
                    old_a as i64,
                    0,
                    255,
                    &ValueSelectorProperties::default(),
                )
            } else {
                let s = format!("A: {}", old_a as i32);
                ui.label(&alpha_rect, &s, 10.0, TEXTALIGN_MC);
                alpha_rect.draw(
                    ui.gfx,
                    ColorRgba::new(0.0, 0.0, 0.0, 0.65),
                    Corners::ALL,
                    3.0,
                );
                EditResult {
                    state: EditState::None,
                    value: old_a as i64,
                }
            }
        };

        let default_props = ValueSelectorProperties::default();
        let select4 = |ui: &mut UiCtx<'_>, labels: [&str; 3], old: [u32; 4]| {
            let r0 = ui.do_value_selector_with_state(
                ids[0],
                &hue_rect,
                labels[0],
                old[0] as i64,
                0,
                255,
                &default_props,
            );
            let r1 = ui.do_value_selector_with_state(
                ids[1],
                &sat_rect,
                labels[1],
                old[1] as i64,
                0,
                255,
                &default_props,
            );
            let r2 = ui.do_value_selector_with_state(
                ids[2],
                &value_rect,
                labels[2],
                old[2] as i64,
                0,
                255,
                &default_props,
            );
            let r3 = render_alpha_selector(ui, old[3]);
            [r0, r1, r2, r3]
        };
        let to_u = |f: f32| round_to_int(f * 255.0) as u32;
        // unsigned != int64 compares as int64 (the unsigned value widens)
        let changed = |old: [u32; 4], r: &[EditResult<i64>; 4]| {
            old.iter().zip(r).any(|(o, r)| *o as i64 != r.value)
        };
        let first_state =
            |r: &[EditResult<i64>; 4]| r.iter().map(|r| r.state).find(|s| *s != EditState::None);

        match self.color_mode {
            ColorPickerMode::Hsva => {
                let old = [
                    to_u(picker_hsv.h),
                    to_u(picker_hsv.s),
                    to_u(picker_hsv.v),
                    to_u(picker_hsv.a),
                ];
                let r = select4(ui, ["H:", "S:", "V:"], old);
                if changed(old, &r) {
                    picker_hsv = ColorHsva::new(
                        r[0].value as f32 / 255.0,
                        r[1].value as f32 / 255.0,
                        r[2].value as f32 / 255.0,
                        r[3].value as f32 / 255.0,
                    );
                    picker_hsl = hsv_to_hsl(picker_hsv);
                    picker_rgb = hsl_to_rgb(picker_hsl);
                }
                if let Some(s) = first_state(&r) {
                    self.state = s;
                }
            }
            ColorPickerMode::Rgba => {
                let old = [
                    to_u(picker_rgb.r),
                    to_u(picker_rgb.g),
                    to_u(picker_rgb.b),
                    to_u(picker_rgb.a),
                ];
                let r = select4(ui, ["R:", "G:", "B:"], old);
                if changed(old, &r) {
                    picker_rgb = ColorRgba::new(
                        r[0].value as f32 / 255.0,
                        r[1].value as f32 / 255.0,
                        r[2].value as f32 / 255.0,
                        r[3].value as f32 / 255.0,
                    );
                    picker_hsl = rgb_to_hsl(picker_rgb);
                    picker_hsv = hsl_to_hsv(picker_hsl);
                }
                if let Some(s) = first_state(&r) {
                    self.state = s;
                }
            }
            ColorPickerMode::Hsla => {
                let old = [
                    to_u(picker_hsl.h),
                    to_u(picker_hsl.s),
                    to_u(picker_hsl.l),
                    to_u(picker_hsl.a),
                ];
                let r = select4(ui, ["H:", "S:", "L:"], old);
                if changed(old, &r) {
                    picker_hsl = ColorHsla::new(
                        r[0].value as f32 / 255.0,
                        r[1].value as f32 / 255.0,
                        r[2].value as f32 / 255.0,
                        r[3].value as f32 / 255.0,
                    );
                    picker_hsv = hsl_to_hsv(picker_hsl);
                    picker_rgb = hsl_to_rgb(picker_hsl);
                }
                if let Some(s) = first_state(&r) {
                    self.state = s;
                }
            }
            ColorPickerMode::Unset => panic!("Color picker mode invalid: {}", -1),
        }

        let props = ValueSelectorProperties {
            use_scroll: false,
            is_hex: true,
            hex_prefix: if self.alpha { 8 } else { 6 },
            ..ValueSelectorProperties::default()
        };
        let old_hex = pack_alpha_last(picker_rgb, self.alpha);
        let hex = ui.do_value_selector_with_state(
            ids[4],
            &hex_rect,
            "Hex:",
            old_hex as i64,
            0,
            if self.alpha { 0xFFFF_FFFF } else { 0xFF_FFFF },
            &props,
        );
        if old_hex as i64 != hex.value {
            let old_alpha = picker_rgb.a;
            picker_rgb = unpack_alpha_last(hex.value as u32, self.alpha);
            if !self.alpha {
                picker_rgb.a = old_alpha;
            }
            picker_hsl = rgb_to_hsl(picker_rgb);
            picker_hsv = hsl_to_hsv(picker_hsl);
        }
        if hex.state != EditState::None {
            self.state = hex.state;
        }

        // Logic
        let (color_res, p) = ui.do_picker_logic(self.color_picker_id, &colors_area);
        if color_res != EditState::None {
            picker_hsv.s = p.x / colors_area.w;
            picker_hsv.v = 1.0 - p.y / colors_area.h;
            picker_hsl = hsv_to_hsl(picker_hsv);
            picker_rgb = hsl_to_rgb(picker_hsl);
            self.state = color_res;
        }

        let (hue_res, p) = ui.do_picker_logic(self.hue_picker_id, &hue_area);
        if hue_res != EditState::None {
            picker_hsv.h = 1.0 - p.y / hue_area.h;
            picker_hsl = hsv_to_hsl(picker_hsv);
            picker_rgb = hsl_to_rgb(picker_hsl);
            self.state = hue_res;
        }

        // Marker Color Area
        let marker_x = colors_area.x + colors_area.w * picker_hsv.s;
        let marker_y = colors_area.y + colors_area.h * (1.0 - picker_hsv.v);
        let outline = if picker_hsv.v > 0.5 { 0.0 } else { 1.0 };
        let marker_outline = ColorRgba::new(outline, outline, outline, 1.0);

        ui.gfx.texture_clear();
        ui.gfx.quads_begin();
        ui.gfx.set_color(marker_outline);
        ui.gfx.draw_circle(marker_x, marker_y, 4.5, 32);
        ui.gfx.set_color(picker_rgb);
        ui.gfx.draw_circle(marker_x, marker_y, 3.5, 32);
        ui.gfx.quads_end();

        // Marker Hue Area
        let mut hue_marker = hue_area.margin(-2.5);
        hue_marker.h = 6.5;
        hue_marker.y = (hue_area.y + hue_area.h * (1.0 - picker_hsv.h)) - hue_marker.h / 2.0;

        let hue_marker_color = hsv_to_rgb(ColorHsva::new(picker_hsv.h, 1.0, 1.0, 1.0));
        let hue_outline = if picker_hsv.h > 0.75 { 1.0 } else { 0.0 };
        let hue_marker_outline = ColorRgba::new(hue_outline, hue_outline, hue_outline, 1.0);

        hue_marker.draw(ui.gfx, hue_marker_outline, Corners::ALL, 1.2);
        hue_marker = hue_marker.margin(1.2);
        hue_marker.draw(ui.gfx, hue_marker_color, Corners::ALL, 1.2);

        self.hsva_color = picker_hsv;
        self.rgba_color = picker_rgb;
        self.hsla_color_value = picker_hsl;
        if self.hsla_color.is_some() {
            self.hsla_color = Some(picker_hsl.pack(self.alpha));
        }

        const MODES: [(ColorPickerMode, &str); 3] = [
            (ColorPickerMode::Hsva, "HSVA"),
            (ColorPickerMode::Rgba, "RGBA"),
            (ColorPickerMode::Hsla, "HSLA"),
        ];
        for (mode, label) in MODES {
            let (mode_button, rest) = mode_button_area.v_split_left(hsv_value_width);
            mode_button_area = rest.v_split_left(VALUE_PADDING).1;
            if ui.do_button_popup_menu(
                &self.mode_buttons[mode as usize],
                label,
                &mode_button,
                10.0,
                TEXTALIGN_MC,
                2.0,
                false,
                self.color_mode != mode,
                None,
            ) != 0
            {
                self.color_mode = mode;
            }
        }

        PopupResult::KeepOpen
    }
}
