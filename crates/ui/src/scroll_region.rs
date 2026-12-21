//! `CScrollRegion` (`game/client/ui_scrollregion.{h,cpp}`): a clipped,
//! scrollable content area with a slider, wheel and smooth scrolling.
//!
//! Usage, as upstream:
//!
//! ```ignore
//! let mut content = view; // the visible area
//! region.begin(&mut ctx, &mut content, Some(&params));
//! let (row, rest) = content.h_split_top(20.0);
//! if region.add_rect(&row, false) { /* draw the visible row */ }
//! region.end(&mut ctx);
//! ```

use renet_graphics::{ColorRgba, Corners};

use crate::id::UiId;
use crate::rect::UiRect;
use crate::ui::{BUTTONFLAG_LEFT, HOTKEY_SCROLL_DOWN, HOTKEY_SCROLL_UP, UiCtx};
use crate::util::{absolute, clampf, maxf, minf};

/// `CScrollRegionParams`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollRegionParams {
    pub scrollbar_thickness: f32,
    pub scrollbar_margin: f32,
    pub scrollbar_no_outer_margin: bool,
    pub slider_min_size: f32,
    pub scroll_unit: f32,
    pub clip_bg_color: ColorRgba,
    pub scrollbar_bg_color: ColorRgba,
    pub rail_bg_color: ColorRgba,
    pub slider_color: ColorRgba,
    pub slider_color_hover: ColorRgba,
    pub slider_color_grabbed: ColorRgba,
    pub force_show_scrollbar: bool,
    pub scroll_horizontal: bool,
}

impl Default for ScrollRegionParams {
    fn default() -> Self {
        ScrollRegionParams {
            scrollbar_thickness: 20.0,
            scrollbar_margin: 5.0,
            scrollbar_no_outer_margin: false,
            slider_min_size: 25.0,
            scroll_unit: 10.0,
            clip_bg_color: ColorRgba::new(0.0, 0.0, 0.0, 0.0),
            scrollbar_bg_color: ColorRgba::new(0.0, 0.0, 0.0, 0.0),
            rail_bg_color: ColorRgba::new(1.0, 1.0, 1.0, 0.25),
            slider_color: ColorRgba::new(0.8, 0.8, 0.8, 1.0),
            slider_color_hover: ColorRgba::new(1.0, 1.0, 1.0, 1.0),
            slider_color_grabbed: ColorRgba::new(0.9, 0.9, 0.9, 1.0),
            force_show_scrollbar: false,
            scroll_horizontal: false,
        }
    }
}

impl ScrollRegionParams {
    /// `SliderColor`.
    pub fn slider_color(&self, active: bool, hovered: bool) -> ColorRgba {
        if active {
            self.slider_color_grabbed
        } else if hovered {
            self.slider_color_hover
        } else {
            self.slider_color
        }
    }
}

/// `EScrollRelative`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrollRelative {
    Up = -1,
    #[default]
    None = 0,
    Down = 1,
}

/// `EScrollOption`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScrollHere {
    #[default]
    KeepInView,
    Top,
    Bottom,
}

/// `CScrollRegion`.
#[derive(Clone, Debug)]
pub struct ScrollRegion {
    id: UiId,
    scroll_pos: f32,
    content_size: f32,
    request_scroll_pos: f32,
    scroll_direction: ScrollRelative,
    scroll_speed_multiplier: f32,

    anim_time_max: f32,
    anim_time: f32,
    anim_init_scroll_pos: f32,
    anim_target_scroll_pos: f32,

    content_area_rect: UiRect,
    rail_rect: UiRect,
    last_added_rect: UiRect,
    slider_grab_pos: f32,
    content_scroll_offset: f32,
    params: ScrollRegionParams,
}

impl Default for ScrollRegion {
    fn default() -> Self {
        Self::new()
    }
}

impl ScrollRegion {
    pub fn new() -> Self {
        let mut r = ScrollRegion {
            id: UiId::new_unique(),
            scroll_pos: 0.0,
            content_size: 0.0,
            request_scroll_pos: -1.0,
            scroll_direction: ScrollRelative::None,
            scroll_speed_multiplier: 1.0,
            anim_time_max: 0.0,
            anim_time: 0.0,
            anim_init_scroll_pos: 0.0,
            anim_target_scroll_pos: 0.0,
            content_area_rect: UiRect::default(),
            rail_rect: UiRect::default(),
            last_added_rect: UiRect::default(),
            slider_grab_pos: 0.0,
            content_scroll_offset: 0.0,
            params: ScrollRegionParams::default(),
        };
        r.reset();
        r
    }

    /// The id of the region (hot scroll region) and of its slider (the
    /// original uses `this` and `&m_ScrollPos`, the same address).
    pub fn id(&self) -> UiId {
        self.id
    }

    /// `Reset`.
    pub fn reset(&mut self) {
        let id = self.id;
        *self = ScrollRegion {
            id,
            scroll_pos: 0.0,
            content_size: 0.0,
            request_scroll_pos: -1.0,
            scroll_direction: ScrollRelative::None,
            scroll_speed_multiplier: 1.0,
            anim_time_max: 0.0,
            anim_time: 0.0,
            anim_init_scroll_pos: 0.0,
            anim_target_scroll_pos: 0.0,
            content_area_rect: UiRect::default(),
            rail_rect: UiRect::default(),
            last_added_rect: UiRect::default(),
            slider_grab_pos: 0.0,
            content_scroll_offset: 0.0,
            params: ScrollRegionParams::default(),
        };
    }

    /// `Begin`: clips to the content area and moves `clip_rect` to the
    /// scrolled content position.
    pub fn begin(
        &mut self,
        ui: &mut UiCtx<'_>,
        clip_rect: &mut UiRect,
        params: Option<&ScrollRegionParams>,
    ) {
        // the touch scroll gesture of `CUi::Update` (`ScrollRelativeDirect`)
        if let Some((_, amount)) = ui
            .ui
            .pending_touch_scroll
            .filter(|(region, _)| *region == self.id)
        {
            ui.ui.pending_touch_scroll = None;
            self.scroll_relative_direct(amount);
        }

        if let Some(p) = params {
            self.params = *p;
        }
        self.content_area_rect = *clip_rect;

        let scrollbar_bg = self.split_content_area();
        self.draw_background(ui, &scrollbar_bg);

        if !self.content_overflows() {
            self.content_scroll_offset = 0.0;
        }
        self.content_size = 0.0;

        let area = self.content_area_rect;
        ui.clip_enable(&area);
        *clip_rect = self.content_area_rect;
        if self.params.scroll_horizontal {
            clip_rect.x += self.content_scroll_offset;
        } else {
            clip_rect.y += self.content_scroll_offset;
        }
    }

    /// `End`.
    pub fn end(&mut self, ui: &mut UiCtx<'_>) {
        ui.clip_disable();

        // only show scrollbar if content overflows
        if !self.content_overflows() {
            return;
        }

        self.do_scroll_input(ui);
        self.update_hot_scroll_region(ui);
        self.advance_animation(ui);
        self.do_slider(ui);
    }

    /// `AddRect`: grows the content; returns whether `rect` is visible.
    pub fn add_rect(&mut self, rect: &UiRect, should_scroll_here: bool) -> bool {
        self.last_added_rect = *rect;
        let area = &self.content_area_rect;
        self.content_size = if self.params.scroll_horizontal {
            maxf(
                (rect.x + rect.w - (area.x + self.content_scroll_offset)).ceil(),
                self.content_size,
            )
        } else {
            maxf(
                (rect.y + rect.h - (area.y + self.content_scroll_offset)).ceil(),
                self.content_size,
            )
        };
        if should_scroll_here {
            self.scroll_here(ScrollHere::KeepInView);
        }
        !self.rect_clipped(rect)
    }

    /// `ScrollHere`.
    pub fn scroll_here(&mut self, option: ScrollHere) {
        let last_pos = if self.params.scroll_horizontal {
            self.last_added_rect.x
        } else {
            self.last_added_rect.y
        };
        let last_size = if self.params.scroll_horizontal {
            self.last_added_rect.w
        } else {
            self.last_added_rect.h
        };
        let min_height = minf(self.content_area_size(), last_size);
        let top_scroll = last_pos - (self.content_area_pos() + self.content_scroll_offset);

        match option {
            ScrollHere::Top => self.request_scroll_pos = top_scroll,
            ScrollHere::Bottom => {
                self.request_scroll_pos = top_scroll - (self.content_area_size() - min_height)
            }
            ScrollHere::KeepInView => {
                let delta_pos = last_pos - self.content_area_pos();
                if delta_pos < 0.0 {
                    self.request_scroll_pos = top_scroll;
                } else if delta_pos > (self.content_area_size() - min_height) {
                    self.request_scroll_pos = top_scroll - (self.content_area_size() - min_height);
                }
            }
        }
    }

    /// `ScrollRelative`.
    pub fn scroll_relative(&mut self, direction: ScrollRelative, speed_multiplier: f32) {
        self.scroll_direction = direction;
        self.scroll_speed_multiplier = speed_multiplier;
    }

    /// `ScrollRelativeDirect`.
    pub fn scroll_relative_direct(&mut self, amount: renet_graphics::Vec2) {
        let a = if self.params.scroll_horizontal {
            amount.x
        } else {
            amount.y
        };
        self.request_scroll_pos = clampf(
            self.scroll_pos + a,
            0.0,
            self.content_size - self.content_area_size(),
        );
    }

    /// `DoEdgeScrolling`.
    pub fn do_edge_scrolling(&mut self, ui: &UiCtx<'_>) {
        if !self.content_overflows() {
            return;
        }
        const SCROLL_BORDER_SIZE: f32 = 20.0;
        const MAX_SCROLL_MULTIPLIER: f32 = 2.0;
        const SCROLL_SPEED_FACTOR: f32 = MAX_SCROLL_MULTIPLIER / SCROLL_BORDER_SIZE;
        let top = self.content_area_pos() + SCROLL_BORDER_SIZE;
        let bottom = self.content_area_pos() + self.content_area_size() - SCROLL_BORDER_SIZE;
        let mouse = if self.params.scroll_horizontal {
            ui.ui.mouse_x()
        } else {
            ui.ui.mouse_y()
        };
        if mouse < top {
            self.scroll_relative(
                ScrollRelative::Up,
                minf(MAX_SCROLL_MULTIPLIER, (top - mouse) * SCROLL_SPEED_FACTOR),
            );
        } else if mouse > bottom {
            self.scroll_relative(
                ScrollRelative::Down,
                minf(
                    MAX_SCROLL_MULTIPLIER,
                    (mouse - bottom) * SCROLL_SPEED_FACTOR,
                ),
            );
        }
    }

    /// `RectClipped`.
    pub fn rect_clipped(&self, rect: &UiRect) -> bool {
        let a = &self.content_area_rect;
        a.x > (rect.x + rect.w)
            || (a.x + a.w) < rect.x
            || a.y > (rect.y + rect.h)
            || (a.y + a.h) < rect.y
    }

    /// `ContentOverflows`.
    pub fn content_overflows(&self) -> bool {
        if self.params.scroll_horizontal {
            self.content_size > self.content_area_rect.w
        } else {
            self.content_size > self.content_area_rect.h
        }
    }

    /// `ScrollbarShown`.
    pub fn scrollbar_shown(&self) -> bool {
        self.content_overflows() || self.params.force_show_scrollbar
    }

    /// `Animating`.
    pub fn animating(&self) -> bool {
        self.anim_time > 0.0
    }

    /// `Active`: the slider is grabbed.
    pub fn active(&self, ui: &crate::Ui) -> bool {
        ui.active_item() == Some(self.id)
    }

    /// The current scroll position (for tests).
    pub fn scroll_pos(&self) -> f32 {
        self.scroll_pos
    }

    fn content_area_pos(&self) -> f32 {
        if self.params.scroll_horizontal {
            self.content_area_rect.x
        } else {
            self.content_area_rect.y
        }
    }

    fn content_area_size(&self) -> f32 {
        if self.params.scroll_horizontal {
            self.content_area_rect.w
        } else {
            self.content_area_rect.h
        }
    }

    fn max_scroll(&self) -> f32 {
        self.content_size - self.content_area_size()
    }

    fn split_content_area(&mut self) -> UiRect {
        let shown = self.scrollbar_shown();
        let scrollbar_bg;
        if self.params.scroll_horizontal {
            let (area, bg) = self
                .content_area_rect
                .h_split_bottom(self.params.scrollbar_thickness);
            if shown {
                self.content_area_rect = area;
            }
            scrollbar_bg = bg;
        } else {
            let (area, bg) = self
                .content_area_rect
                .v_split_right(self.params.scrollbar_thickness);
            if shown {
                self.content_area_rect = area;
            }
            scrollbar_bg = bg;
        }
        if self.params.scrollbar_no_outer_margin {
            if self.params.scroll_horizontal {
                self.rail_rect = scrollbar_bg.v_margin(self.params.scrollbar_margin);
                self.rail_rect = self.rail_rect.h_split_top(self.params.scrollbar_margin).1;
            } else {
                self.rail_rect = scrollbar_bg.h_margin(self.params.scrollbar_margin);
                self.rail_rect = self.rail_rect.v_split_left(self.params.scrollbar_margin).1;
            }
        } else {
            self.rail_rect = scrollbar_bg.margin(self.params.scrollbar_margin);
        }
        scrollbar_bg
    }

    fn draw_background(&self, ui: &mut UiCtx<'_>, scrollbar_bg: &UiRect) {
        if self.scrollbar_shown() {
            if self.params.scrollbar_bg_color.a > 0.0 {
                let corners = if self.params.scroll_horizontal {
                    Corners::B
                } else {
                    Corners::R
                };
                scrollbar_bg.draw(ui.gfx, self.params.scrollbar_bg_color, corners, 4.0);
            }
            if self.params.rail_bg_color.a > 0.0 {
                let rounding = if self.params.scroll_horizontal {
                    self.rail_rect.h / 2.0
                } else {
                    self.rail_rect.w / 2.0
                };
                self.rail_rect
                    .draw(ui.gfx, self.params.rail_bg_color, Corners::ALL, rounding);
            }
        }
        if self.params.clip_bg_color.a > 0.0 {
            let partial = if self.params.scroll_horizontal {
                Corners::T
            } else {
                Corners::L
            };
            self.content_area_rect.draw(
                ui.gfx,
                self.params.clip_bg_color,
                if self.scrollbar_shown() {
                    partial
                } else {
                    Corners::ALL
                },
                4.0,
            );
        }
    }

    fn do_scroll_input(&mut self, ui: &mut UiCtx<'_>) {
        if self.scroll_direction != ScrollRelative::None
            || ui.ui.hot_scroll_region() == Some(self.id)
        {
            let mut programmatic = false;
            if ui.ui.consume_hotkey(HOTKEY_SCROLL_UP) {
                self.scroll_direction = ScrollRelative::Up;
            } else if ui.ui.consume_hotkey(HOTKEY_SCROLL_DOWN) {
                self.scroll_direction = ScrollRelative::Down;
            } else {
                programmatic = true;
            }

            if !programmatic {
                self.scroll_speed_multiplier = 1.0;
            }

            if self.scroll_direction != ScrollRelative::None {
                let is_page_scroll = ui.input.alt_is_pressed();
                let scroll_unit = if is_page_scroll && !programmatic {
                    self.content_area_size()
                } else {
                    self.params.scroll_unit
                };

                self.anim_time_max = ui.ui.config.ui_smooth_scroll_time as f32 / 1000.0;
                self.anim_time = self.anim_time_max;
                self.anim_init_scroll_pos = self.scroll_pos;
                self.anim_target_scroll_pos = (if programmatic {
                    self.scroll_pos
                } else {
                    self.anim_target_scroll_pos
                }) + self.scroll_direction as i32 as f32
                    * scroll_unit
                    * self.scroll_speed_multiplier;
                self.scroll_direction = ScrollRelative::None;
                self.scroll_speed_multiplier = 1.0;
            }
        }
    }

    fn update_hot_scroll_region(&self, ui: &mut UiCtx<'_>) {
        let mut region = self.content_area_rect;
        if self.params.scroll_horizontal {
            region.h += self.params.scrollbar_thickness;
        } else {
            region.w += self.params.scrollbar_thickness;
        }
        if ui.ui.enabled() && ui.ui.mouse_hovered(&region) {
            ui.ui.set_hot_scroll_region(Some(self.id));
        }
    }

    fn advance_animation(&mut self, ui: &UiCtx<'_>) {
        if self.request_scroll_pos >= 0.0 {
            self.anim_target_scroll_pos = self.request_scroll_pos;
            self.anim_time = 0.0;
            self.request_scroll_pos = -1.0;
        }

        self.anim_target_scroll_pos = clampf(self.anim_target_scroll_pos, 0.0, self.max_scroll());

        if absolute(self.anim_init_scroll_pos - self.anim_target_scroll_pos) < 0.5 {
            self.anim_time = 0.0;
        }

        if self.anim_time > 0.0 {
            self.anim_time -= ui.client.render_frame_time();
            if self.anim_time < 0.0 {
                self.anim_time = 0.0;
            }
            let progress = 1.0 - (self.anim_time / self.anim_time_max).powf(3.0); // cubic ease out
            self.scroll_pos = self.anim_init_scroll_pos
                + (self.anim_target_scroll_pos - self.anim_init_scroll_pos) * progress;
        } else {
            self.scroll_pos = self.anim_target_scroll_pos;
        }
    }

    fn do_slider(&mut self, ui: &mut UiCtx<'_>) {
        let horizontal = self.params.scroll_horizontal;
        let rail_size = if horizontal {
            self.rail_rect.w
        } else {
            self.rail_rect.h
        };
        let slider_size = maxf(
            self.params.slider_min_size,
            self.content_area_size() / self.content_size * rail_size,
        );

        let mut slider = self.rail_rect;
        if horizontal {
            slider.w = slider_size;
        } else {
            slider.h = slider_size;
        }

        let max_slider = rail_size - slider_size;
        let offset = self.scroll_pos / self.max_scroll() * max_slider;
        if horizontal {
            slider.x += offset;
        } else {
            slider.y += offset;
        }
        let slider_pos = if horizontal { slider.x } else { slider.y };

        let id = self.id;
        let mouse = if horizontal {
            ui.ui.mouse_x()
        } else {
            ui.ui.mouse_y()
        };
        let was_active = ui.ui.active_item() == Some(id);
        let rail = self.rail_rect;
        ui.do_button_logic(id, 0, &rail, BUTTONFLAG_LEFT); // Result ignored, we only care about the button becoming and being active
        if ui.ui.check_active_item(id) {
            if !was_active {
                self.slider_grab_pos = if ui.ui.mouse_hovered(&slider) {
                    mouse - slider_pos
                } else {
                    slider_size / 2.0
                };
                self.slider_grab_pos = clampf(self.slider_grab_pos, 0.0, slider_size);
            }
            self.scroll_pos +=
                (mouse - (slider_pos + self.slider_grab_pos)) / max_slider * self.max_scroll();
            self.anim_target_scroll_pos = self.scroll_pos;
            self.anim_time = 0.0;
        }

        self.scroll_pos = clampf(self.scroll_pos, 0.0, self.max_scroll());
        self.content_scroll_offset = -self.scroll_pos;

        let rounding = if horizontal {
            slider.h / 2.0
        } else {
            slider.w / 2.0
        };
        let active = ui.ui.check_active_item(id);
        let hot = ui.ui.hot_item() == Some(id);
        slider.draw(
            ui.gfx,
            self.params.slider_color(active, hot),
            Corners::ALL,
            rounding,
        );
    }
}
