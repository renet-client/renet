//! `CScreenRect` and the screen mapping helpers of `engine/graphics.cpp`.

use crate::math::Vec2;

/// `CScreenRect`: the world rectangle mapped onto the screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ScreenRect {
    pub top_left: Vec2,
    pub bottom_right: Vec2,
}

impl ScreenRect {
    /// `CScreenRect(Left, Top, Width, Height)`.
    pub fn new(left: f32, top: f32, width: f32, height: f32) -> Self {
        ScreenRect {
            top_left: Vec2::new(left, top),
            bottom_right: Vec2::new(left + width, top + height),
        }
    }

    /// `CScreenRect(TopLeft, BottomRight)`.
    pub fn from_corners(top_left: Vec2, bottom_right: Vec2) -> Self {
        ScreenRect {
            top_left,
            bottom_right,
        }
    }

    /// `Move`: the rectangle translated by `position`.
    pub fn moved(&self, position: Vec2) -> Self {
        let mut r = *self;
        r.top_left += position;
        r.bottom_right += position;
        r
    }

    pub fn size(&self) -> Vec2 {
        self.bottom_right - self.top_left
    }

    pub fn width(&self) -> f32 {
        self.bottom_right.x - self.top_left.x
    }

    pub fn height(&self) -> f32 {
        self.bottom_right.y - self.top_left.y
    }

    /// `Inside`: both coordinates `in_range` (inclusive, NaN is outside).
    pub fn inside(&self, p: Vec2) -> bool {
        let in_range = |a: f32, lo: f32, hi: f32| lo <= a && a <= hi;
        in_range(p.x, self.top_left.x, self.bottom_right.x)
            && in_range(p.y, self.top_left.y, self.bottom_right.y)
    }

    pub fn expand(&mut self, width: f32, height: f32) {
        self.top_left.x -= width;
        self.bottom_right.x += width;
        self.top_left.y -= height;
        self.bottom_right.y += height;
    }
}

/// `IGraphics::CalcScreenParams`: the world size visible at `aspect` and `zoom`.
pub fn calc_screen_params(aspect: f32, zoom: f32) -> (f32, f32) {
    const AMOUNT: f32 = 1150.0 * 1000.0;
    const W_MAX: f32 = 1500.0;
    const H_MAX: f32 = 1050.0;

    let f = AMOUNT.sqrt() / aspect.sqrt();
    let mut width = f * aspect;
    let mut height = f;

    if width > W_MAX {
        width = W_MAX;
        height = width / aspect;
    }
    if height > H_MAX {
        height = H_MAX;
        width = height * aspect;
    }
    (width * zoom, height * zoom)
}

/// `IGraphics::MapScreenToWorld`.
#[allow(clippy::too_many_arguments)]
pub fn map_screen_to_world(
    mut center_x: f32,
    mut center_y: f32,
    parallax_x: f32,
    parallax_y: f32,
    parallax_zoom: f32,
    offset_x: f32,
    offset_y: f32,
    aspect: f32,
    zoom: f32,
) -> ScreenRect {
    let (mut width, mut height) = calc_screen_params(aspect, zoom);
    let scale = (parallax_zoom * (zoom - 1.0) + 100.0) / 100.0 / zoom;
    width *= scale;
    height *= scale;
    center_x *= parallax_x / 100.0;
    center_y *= parallax_y / 100.0;
    ScreenRect::new(
        offset_x + center_x - width / 2.0,
        offset_y + center_y - height / 2.0,
        width,
        height,
    )
}
