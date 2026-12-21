//! `CListBox` (`game/client/ui_listbox.{h,cpp}`): a selectable list on a
//! scroll region, with keyboard navigation.

use renet_graphics::{ColorRgba, Corners};
use renet_text::TEXTALIGN_MC;

use crate::id::UiId;
use crate::rect::UiRect;
use crate::scroll_region::{ScrollHere, ScrollRegion, ScrollRegionParams};
use crate::ui::{
    BUTTONFLAG_LEFT, FONTMOD_HEIGHT, HOTKEY_DOWN, HOTKEY_END, HOTKEY_ENTER, HOTKEY_HOME,
    HOTKEY_LEFT, HOTKEY_PAGE_DOWN, HOTKEY_PAGE_UP, HOTKEY_RIGHT, HOTKEY_UP, UiCtx,
};

/// `CListboxItem`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ListboxItem {
    pub visible: bool,
    pub selected: bool,
    pub rect: UiRect,
}

/// `CListBox`.
#[derive(Clone, Debug)]
pub struct ListBox {
    list_box_view: UiRect,
    row_view: UiRect,
    row_height: f32,
    item_index: i32,
    selected_index: i32,
    new_selected: i32,
    new_sel_offset: i32,
    update_scroll: bool,
    num_items: i32,
    items_per_row: i32,
    item_selected: bool,
    item_activated: bool,
    scrollbar_shown: bool,
    auto_spacing: f32,
    scroll_region: ScrollRegion,
    background_corners: i32,
    scrollbar_width: f32,
    scrollbar_margin: f32,
    has_header: bool,
    active: bool,
}

impl Default for ListBox {
    fn default() -> Self {
        Self::new()
    }
}

impl ListBox {
    pub fn new() -> Self {
        let mut l = ListBox {
            list_box_view: UiRect::default(),
            row_view: UiRect::default(),
            row_height: 0.0,
            item_index: 0,
            selected_index: 0,
            new_selected: 0,
            new_sel_offset: 0,
            update_scroll: false,
            num_items: 0,
            items_per_row: 0,
            item_selected: false,
            item_activated: false,
            scrollbar_shown: false,
            auto_spacing: 0.0,
            scroll_region: ScrollRegion::new(),
            background_corners: 0,
            scrollbar_width: 20.0,
            scrollbar_margin: 5.0,
            has_header: false,
            active: true,
        };
        l.reset();
        l
    }

    /// `Reset`.
    pub fn reset(&mut self) {
        self.list_box_view = UiRect::default();
        self.row_view = UiRect::default();
        self.update_scroll = false;
        self.scrollbar_shown = false;
        self.auto_spacing = 0.0;
        self.scroll_region.reset();
        self.scrollbar_width = 20.0;
        self.scrollbar_margin = 5.0;
        self.has_header = false;
        self.active = true;
    }

    /// `DoHeader`.
    pub fn do_header(
        &mut self,
        ui: &mut UiCtx<'_>,
        rect: &UiRect,
        title: &str,
        header_height: f32,
        spacing: f32,
    ) {
        let view = *rect;
        let (header, _) = view.h_split_top(header_height + spacing);
        header.draw(
            ui.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.15),
            self.background_corners & Corners::T,
            5.0,
        );

        let (header, view) = view.h_split_top(header_height);
        ui.label(
            &header,
            title,
            header.h * FONTMOD_HEIGHT * 0.8,
            TEXTALIGN_MC,
        );

        let (_, view) = view.h_split_top(spacing);

        self.list_box_view = view;
        self.has_header = true;
    }

    /// `DoAutoSpacing`.
    pub fn do_auto_spacing(&mut self, spacing: f32) {
        self.auto_spacing = spacing;
    }

    /// `DoSpacing`.
    pub fn do_spacing(&mut self, spacing: f32) {
        self.list_box_view = self.list_box_view.h_split_top(spacing).1;
    }

    /// `DoStart`.
    #[allow(clippy::too_many_arguments)]
    pub fn do_start(
        &mut self,
        ui: &mut UiCtx<'_>,
        row_height: f32,
        num_items: i32,
        items_per_row: i32,
        rows_per_scroll: i32,
        selected_index: i32,
        rect: Option<&UiRect>,
        background: bool,
        background_corners: i32,
        force_show_scrollbar: bool,
    ) {
        let view = match rect {
            Some(r) => *r,
            None => self.list_box_view,
        };

        self.background_corners = background_corners;
        if background {
            let corners = self.background_corners
                & if self.has_header {
                    Corners::B
                } else {
                    Corners::ALL
                };
            view.draw(ui.gfx, ColorRgba::new(0.0, 0.0, 0.0, 0.15), corners, 5.0);
        }

        self.list_box_view = view;
        self.row_view = UiRect::default();
        self.selected_index = selected_index;
        self.new_selected = selected_index;
        self.new_sel_offset = 0;
        self.item_index = 0;
        self.row_height = row_height;
        self.num_items = num_items;
        self.items_per_row = items_per_row;
        self.item_activated = false;
        self.item_selected = false;

        // handle input
        if self.active
            && !ui.input.modifier_is_pressed()
            && !ui.input.shift_is_pressed()
            && !ui.input.alt_is_pressed()
        {
            let u = &mut *ui.ui;
            if u.consume_hotkey(HOTKEY_DOWN) {
                self.new_sel_offset += self.items_per_row;
            } else if u.consume_hotkey(HOTKEY_UP) {
                self.new_sel_offset -= self.items_per_row;
            } else if u.consume_hotkey(HOTKEY_RIGHT) && self.items_per_row > 1 {
                self.new_sel_offset += 1;
            } else if u.consume_hotkey(HOTKEY_LEFT) && self.items_per_row > 1 {
                self.new_sel_offset -= 1;
            } else if u.consume_hotkey(HOTKEY_PAGE_UP) {
                self.new_sel_offset = -items_per_row * rows_per_scroll * 4;
            } else if u.consume_hotkey(HOTKEY_PAGE_DOWN) {
                self.new_sel_offset = items_per_row * rows_per_scroll * 4;
            } else if u.consume_hotkey(HOTKEY_HOME) {
                self.new_sel_offset = 1 - self.num_items;
            } else if u.consume_hotkey(HOTKEY_END) {
                self.new_sel_offset = self.num_items - 1;
            }
        }

        // setup the scrollbar
        let params = ScrollRegionParams {
            scrollbar_thickness: self.scrollbar_width_max(),
            scrollbar_margin: self.scrollbar_margin(),
            scroll_unit: (self.row_height + self.auto_spacing) * rows_per_scroll as f32,
            force_show_scrollbar,
            ..ScrollRegionParams::default()
        };
        let mut view = self.list_box_view;
        self.scroll_region.begin(ui, &mut view, Some(&params));
        self.list_box_view = view;
    }

    /// `ScrollToSelected`.
    pub fn scroll_to_selected(&mut self) {
        self.update_scroll = true;
    }

    fn do_next_row(&mut self) -> ListboxItem {
        let mut item = ListboxItem::default();

        if self.item_index % self.items_per_row == 0 {
            let (row, rest) = self.list_box_view.h_split_top(self.row_height);
            self.row_view = row;
            self.list_box_view = rest;
        }
        let row = self.row_view;
        self.scroll_region.add_rect(&row, false);
        if self.update_scroll && self.selected_index == self.item_index {
            self.scroll_region.scroll_here(ScrollHere::KeepInView);
            self.update_scroll = false;
        }

        let (r, rest) = self.row_view.v_split_left(
            self.row_view.w / (self.items_per_row - self.item_index % self.items_per_row) as f32,
        );
        item.rect = r;
        self.row_view = rest;

        item.selected = self.selected_index == self.item_index;
        item.visible = !self.scroll_region.rect_clipped(&item.rect);

        self.item_index += 1;
        item
    }

    /// `DoNextItem`.
    pub fn do_next_item(
        &mut self,
        ui: &mut UiCtx<'_>,
        id: UiId,
        selected: bool,
        corner_radius: f32,
    ) -> ListboxItem {
        if self.auto_spacing > 0.0 && self.item_index > 0 {
            self.do_spacing(self.auto_spacing);
        }

        let this_item_index = self.item_index;
        if selected {
            if self.selected_index == self.new_selected {
                self.new_selected = this_item_index;
            }
            self.selected_index = this_item_index;
        }

        let item = self.do_next_row();
        let item_clicked = if item.visible {
            ui.do_button_logic(id, 0, &item.rect, BUTTONFLAG_LEFT)
        } else {
            0
        };
        if item_clicked != 0 {
            self.new_selected = this_item_index;
            self.item_selected = true;
            self.active = true;
        }

        // process input, regard selected index
        if self.new_selected == this_item_index {
            if self.active
                && (ui.ui.consume_hotkey(HOTKEY_ENTER)
                    || (item_clicked == 1 && ui.do_double_click_logic(id)))
            {
                self.item_activated = true;
                ui.ui.set_active_item(None);
            }
            item.rect.draw(
                ui.gfx,
                ColorRgba::new(1.0, 1.0, 1.0, if self.active { 0.5 } else { 0.33 }),
                Corners::ALL,
                corner_radius,
            );
        }
        if ui.ui.hot_item() == Some(id) && !self.scroll_region.animating() {
            item.rect.draw(
                ui.gfx,
                ColorRgba::new(1.0, 1.0, 1.0, 0.33),
                Corners::ALL,
                corner_radius,
            );
        }

        item
    }

    /// `DoSubheader`.
    pub fn do_subheader(&mut self, ui: &mut UiCtx<'_>) -> ListboxItem {
        let item = self.do_next_row();
        item.rect.draw(
            ui.gfx,
            ColorRgba::new(1.0, 1.0, 1.0, 0.2),
            Corners::NONE,
            0.0,
        );
        item
    }

    /// `DoEnd`: returns the new selected index.
    pub fn do_end(&mut self, ui: &mut UiCtx<'_>) -> i32 {
        self.scroll_region.end(ui);
        self.active |= self.scroll_region.active(ui.ui);

        self.scrollbar_shown = self.scroll_region.scrollbar_shown();
        if self.new_sel_offset != 0
            && self.num_items > 0
            && self.selected_index == self.new_selected
        {
            if self.new_selected == -1 {
                self.new_selected = 0;
            } else {
                self.new_selected =
                    (self.new_selected + self.new_sel_offset).clamp(0, self.num_items - 1);
            }
            self.scroll_to_selected();
        }
        self.new_selected
    }

    pub fn active(&self) -> bool {
        self.active
    }
    pub fn set_active(&mut self, active: bool) {
        self.active = active;
    }
    pub fn was_item_selected(&self) -> bool {
        self.item_selected
    }
    pub fn was_item_activated(&self) -> bool {
        self.item_activated
    }
    pub fn scrollbar_shown(&self) -> bool {
        self.scrollbar_shown
    }
    pub fn scrollbar_width(&self) -> f32 {
        if self.scrollbar_shown() {
            self.scrollbar_width_max()
        } else {
            0.0
        }
    }
    pub fn scrollbar_width_max(&self) -> f32 {
        self.scrollbar_width
    }
    pub fn set_scrollbar_width(&mut self, width: f32) {
        self.scrollbar_width = width;
    }
    pub fn scrollbar_margin(&self) -> f32 {
        self.scrollbar_margin
    }
    pub fn set_scrollbar_margin(&mut self, margin: f32) {
        self.scrollbar_margin = margin;
    }
    /// The list's scroll region (for tests).
    pub fn scroll_region(&self) -> &ScrollRegion {
        &self.scroll_region
    }
}
