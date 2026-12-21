//! `CUIRect` (`game/client/ui_rect.{h,cpp}`): the layout rectangle with its
//! split and margin helpers.
//!
//! The original writes the parts through optional out-pointers (which may
//! alias `this`); here each split returns both parts and the caller keeps
//! what it needs.

use renet_graphics::{ColorRgba, Graphics, LineItem, Vec2};

/// `CUIRect`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct UiRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl UiRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        UiRect { x, y, w, h }
    }

    /// `HSplitMid`: (top, bottom), each `h / 2 - spacing / 2` high.
    pub fn h_split_mid(&self, spacing: f32) -> (UiRect, UiRect) {
        let r = *self;
        let cut = r.h / 2.0;
        let half_spacing = spacing / 2.0;
        (
            UiRect::new(r.x, r.y, r.w, cut - half_spacing),
            UiRect::new(r.x, r.y + cut + half_spacing, r.w, cut - half_spacing),
        )
    }

    /// `HSplitTop`: (top of height `cut`, rest).
    pub fn h_split_top(&self, cut: f32) -> (UiRect, UiRect) {
        let r = *self;
        (
            UiRect::new(r.x, r.y, r.w, cut),
            UiRect::new(r.x, r.y + cut, r.w, r.h - cut),
        )
    }

    /// `HSplitBottom`: (rest, bottom of height `cut`).
    pub fn h_split_bottom(&self, cut: f32) -> (UiRect, UiRect) {
        let r = *self;
        (
            UiRect::new(r.x, r.y, r.w, r.h - cut),
            UiRect::new(r.x, r.y + r.h - cut, r.w, cut),
        )
    }

    /// `VSplitMid`: (left, right), each `w / 2 - spacing / 2` wide.
    pub fn v_split_mid(&self, spacing: f32) -> (UiRect, UiRect) {
        let r = *self;
        let cut = r.w / 2.0;
        let half_spacing = spacing / 2.0;
        (
            UiRect::new(r.x, r.y, cut - half_spacing, r.h),
            UiRect::new(r.x + cut + half_spacing, r.y, cut - half_spacing, r.h),
        )
    }

    /// `VSplitLeft`: (left of width `cut`, rest).
    pub fn v_split_left(&self, cut: f32) -> (UiRect, UiRect) {
        let r = *self;
        (
            UiRect::new(r.x, r.y, cut, r.h),
            UiRect::new(r.x + cut, r.y, r.w - cut, r.h),
        )
    }

    /// `VSplitRight`: (rest, right of width `cut`).
    pub fn v_split_right(&self, cut: f32) -> (UiRect, UiRect) {
        let r = *self;
        (
            UiRect::new(r.x, r.y, r.w - cut, r.h),
            UiRect::new(r.x + r.w - cut, r.y, cut, r.h),
        )
    }

    /// `Margin(vec2)`.
    pub fn margin_xy(&self, cut: Vec2) -> UiRect {
        let r = *self;
        UiRect::new(
            r.x + cut.x,
            r.y + cut.y,
            r.w - 2.0 * cut.x,
            r.h - 2.0 * cut.y,
        )
    }

    /// `Margin(float)`.
    pub fn margin(&self, cut: f32) -> UiRect {
        self.margin_xy(Vec2::new(cut, cut))
    }

    /// `VMargin`.
    pub fn v_margin(&self, cut: f32) -> UiRect {
        self.margin_xy(Vec2::new(cut, 0.0))
    }

    /// `HMargin`.
    pub fn h_margin(&self, cut: f32) -> UiRect {
        self.margin_xy(Vec2::new(0.0, cut))
    }

    /// `Inside`.
    pub fn inside(&self, point: Vec2) -> bool {
        point.x >= self.x
            && point.x < self.x + self.w
            && point.y >= self.y
            && point.y < self.y + self.h
    }

    /// `Draw`.
    pub fn draw(&self, gfx: &mut Graphics, color: ColorRgba, corners: i32, rounding: f32) {
        gfx.draw_rect(self.x, self.y, self.w, self.h, color, corners, rounding);
    }

    /// `Draw4`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw4(
        &self,
        gfx: &mut Graphics,
        top_left: ColorRgba,
        top_right: ColorRgba,
        bottom_left: ColorRgba,
        bottom_right: ColorRgba,
        corners: i32,
        rounding: f32,
    ) {
        gfx.draw_rect4(
            self.x,
            self.y,
            self.w,
            self.h,
            top_left,
            top_right,
            bottom_left,
            bottom_right,
            corners,
            rounding,
        );
    }

    /// `DrawOutline`.
    pub fn draw_outline(&self, gfx: &mut Graphics, color: ColorRgba) {
        let (x, y, w, h) = (self.x, self.y, self.w, self.h);
        let items = [
            LineItem::new(x, y, x + w, y),
            LineItem::new(x + w, y, x + w, y + h),
            LineItem::new(x + w, y + h, x, y + h),
            LineItem::new(x, y + h, x, y),
        ];
        gfx.texture_clear();
        gfx.lines_begin();
        gfx.set_color(color);
        gfx.lines_draw(&items);
        gfx.lines_end();
    }

    /// `TopLeft`.
    pub fn top_left(&self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }

    /// `Size`.
    pub fn size(&self) -> Vec2 {
        Vec2::new(self.w, self.h)
    }

    /// `Center`: `TopLeft() + Size() / 2`.
    pub fn center(&self) -> Vec2 {
        let s = self.size();
        self.top_left() + Vec2::new(s.x / 2.0, s.y / 2.0)
    }
}
