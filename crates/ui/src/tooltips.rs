//! `CTooltips` (`game/client/tooltips.{h,cpp}`): tooltips registered while
//! drawing and shown for the hot item after a delay.

use std::collections::HashMap;

use renet_graphics::{ColorRgba, Corners};
use renet_text::{
    DEFAULT_TEXT_COLOR, DEFAULT_TEXT_OUTLINE_COLOR, TEXT_RENDER_FLAG_ONE_TIME_USE,
    TextContainerIndex, TextCursor,
};

use crate::id::UiId;
use crate::rect::UiRect;
use crate::ui::UiCtx;
use crate::util::{clampf, maxf, minf};

/// `CTooltip`.
#[derive(Clone, Debug, PartialEq)]
pub struct Tooltip {
    pub id: UiId,
    pub rect: UiRect,
    pub text: String,
    pub width_hint: f32,
    pub font_size: f32,
    pub truncated: bool,
    /// Whether the tooltip was registered this frame (`m_OnScreen`).
    pub on_screen: bool,
}

impl Tooltip {
    pub fn new(
        id: UiId,
        rect: UiRect,
        text: &str,
        width_hint: f32,
        font_size: f32,
        truncated: bool,
    ) -> Self {
        Tooltip {
            id,
            rect,
            text: text.to_owned(),
            width_hint,
            font_size,
            truncated,
            on_screen: false,
        }
    }
}

/// `CTooltips`.
#[derive(Debug)]
pub(crate) struct Tooltips {
    tooltips: HashMap<UiId, Tooltip>,
    active: Option<UiId>,
    previous: Option<UiId>,
    hover_time: i64,
}

impl Default for Tooltips {
    fn default() -> Self {
        Self::new()
    }
}

impl Tooltips {
    pub(crate) fn new() -> Self {
        Tooltips {
            tooltips: HashMap::new(),
            active: None,
            previous: None,
            hover_time: -1,
        }
    }

    /// `OnReset`.
    pub(crate) fn on_reset(&mut self) {
        self.hover_time = -1;
        self.tooltips.clear();
        self.clear_active();
    }

    fn clear_active(&mut self) {
        self.active = None;
        self.previous = None;
    }

    /// `DoToolTip`: stores the tooltip the first time, updates its rect and
    /// text afterwards, and activates it while its item is hot.
    pub(crate) fn do_tooltip(&mut self, tooltip: Tooltip, hot_item: Option<UiId>) {
        let id = tooltip.id;
        let stored = self.tooltips.entry(id).or_insert_with(|| tooltip.clone());
        // update in case of window resize, language change or changed settings
        stored.rect = tooltip.rect;
        stored.text = tooltip.text;
        stored.on_screen = true;
        if hot_item == Some(stored.id) {
            self.active = Some(id);
        }
    }

    /// `OnRender`.
    pub(crate) fn on_render(&mut self, ctx: &mut UiCtx<'_>) {
        let Some(active_id) = self.active else {
            return;
        };
        let tooltip = self.tooltips[&active_id].clone();

        if ctx.ui.hot_item() != Some(tooltip.id) || !tooltip.rect.inside(ctx.ui.mouse_pos()) {
            self.tooltips.get_mut(&active_id).expect("stored").on_screen = false;
            self.clear_active();
            return;
        }
        if !tooltip.on_screen {
            return;
        }

        // Reset hover time if a different tooltip is active. (The original
        // compares the text pointers of the previous and the active tooltip;
        // both are the stored entries' current texts, compared here by
        // content.)
        let previous_text = self
            .previous
            .and_then(|p| self.tooltips.get(&p))
            .map(|t| t.text.as_str());
        if previous_text != Some(tooltip.text.as_str()) {
            self.hover_time = ctx.ui.time_get();
        }
        self.previous = Some(active_id);

        // Delay tooltip until 1 second passed. Start fade-in in the last 0.25 seconds.
        const SECONDS_BEFORE_FADE_IN: f32 = 0.75;
        let seconds_since_activation =
            (ctx.ui.time_get() - self.hover_time) as f32 / ctx.ui.time_freq() as f32;
        if seconds_since_activation < SECONDS_BEFORE_FADE_IN {
            return;
        }
        const SECONDS_FADE_IN: f32 = 0.25;
        let alpha_factor = if seconds_since_activation < SECONDS_BEFORE_FADE_IN + SECONDS_FADE_IN {
            (seconds_since_activation - SECONDS_BEFORE_FADE_IN) / SECONDS_FADE_IN
        } else {
            1.0
        };

        const MARGIN: f32 = 5.0;
        const PADDING: f32 = 5.0;

        let screen = ctx.screen();
        // The x-bearing might not be applied without a width, causing 1 px offset
        let line_width = if tooltip.truncated && tooltip.width_hint <= 0.0 {
            screen.w - 4.0 * MARGIN
        } else {
            tooltip.width_hint
        };

        let bb = ctx.text.text_bounding_box(
            ctx.gfx,
            tooltip.font_size,
            &tooltip.text,
            None,
            line_width,
            0.0,
            0,
        );
        let mut rect = UiRect::new(0.0, 0.0, bb.w + 2.0 * PADDING, bb.h + 2.0 * PADDING);
        // (the original leaves x/y uninitialized when no placement matches)

        rect.w = minf(rect.w, screen.w - 2.0 * MARGIN);
        rect.h = minf(rect.h, screen.h - 2.0 * MARGIN);

        let t = &tooltip.rect;
        let mouse = ctx.ui.mouse_pos();
        if tooltip.truncated && t.x + rect.w < screen.w && t.y + rect.h < screen.h {
            rect.x = t.x;
            rect.y = t.y;
            rect.y += (t.h - rect.h) / 2.0;
            rect.x -= MARGIN;
        } else if tooltip.truncated {
            let offscreen_right = maxf(t.x + rect.w - screen.w, 0.0);
            let offscreen_bottom = maxf(t.y + rect.h - screen.h, 0.0);
            rect.x = t.x;
            rect.y = t.y;
            rect.y += (t.h - rect.h) / 2.0;
            rect.x -= MARGIN;
            rect.x = maxf(0.0, rect.x - offscreen_right);
            rect.y = maxf(0.0, rect.y - offscreen_bottom);
        } else if t.y - rect.h - MARGIN > screen.y {
            rect.x = clampf(mouse.x - rect.w / 2.0, MARGIN, screen.w - rect.w - MARGIN);
            rect.y = t.y - rect.h - MARGIN;
        } else if t.y + t.h + MARGIN < screen.h {
            rect.x = clampf(mouse.x - rect.w / 2.0, MARGIN, screen.w - rect.w - MARGIN);
            rect.y = t.y + t.h + MARGIN;
        } else if t.x + t.w + MARGIN + rect.w < screen.w {
            rect.x = t.x + t.w + MARGIN;
            rect.y = clampf(mouse.y - rect.h / 2.0, MARGIN, screen.h - rect.h - MARGIN);
        } else if t.x - rect.w - MARGIN > screen.x {
            rect.x = t.x - rect.w - MARGIN;
            rect.y = clampf(mouse.y - rect.h / 2.0, MARGIN, screen.h - rect.h - MARGIN);
        }

        rect.draw(
            ctx.gfx,
            ColorRgba::new(0.2, 0.2, 0.2, 0.8 * alpha_factor),
            Corners::ALL,
            PADDING,
        );
        let rect = rect.margin(PADDING);

        let mut cursor = TextCursor::default();
        cursor.set_position(rect.top_left());
        cursor.font_size = tooltip.font_size;
        cursor.line_width = line_width;

        let mut index = TextContainerIndex::default();
        let old_flags = ctx.text.render_flags();
        ctx.text
            .set_render_flags(old_flags | TEXT_RENDER_FLAG_ONE_TIME_USE);
        ctx.text
            .create_text_container(ctx.gfx, &mut index, &mut cursor, &tooltip.text, None);
        ctx.text.set_render_flags(old_flags);

        if index.valid() {
            let mut text_color = DEFAULT_TEXT_COLOR;
            text_color.a *= alpha_factor;
            let mut outline_color = DEFAULT_TEXT_OUTLINE_COLOR;
            outline_color.a *= alpha_factor;
            ctx.text
                .render_text_container(ctx.gfx, &index, text_color, outline_color);
        }
        ctx.text.delete_text_container(ctx.gfx, &mut index);

        self.tooltips.get_mut(&active_id).expect("stored").on_screen = false;
    }
}
