//! `CImportantAlert` (`components/important_alert.cpp`): server/moderator
//! alerts, their console lines, rendering and dismissal.

use renet_client::ClientState;
use renet_client::input::{FLAG_PRESS, FLAG_REPEAT, InputEvent};
use renet_graphics::ColorRgba;
use renet_protocol::game::NetMsg;
use renet_text::{DEFAULT_TEXT_COLOR, DEFAULT_TEXT_OUTLINE_COLOR, TextContainerIndex, TextCursor};

use crate::component::{Component, Ctx, TouchFingerState};
use crate::localization::{localize, localize_ctx};
use crate::util::str_copy;

/// `MINIMUM_ACTIVE_SECONDS`.
pub const MINIMUM_ACTIVE_SECONDS: f32 = 5.0;

/// A `CUIRect` in normalized screen coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct NormRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl NormRect {
    /// `CUIRect::Inside`.
    pub fn inside(&self, p: renet_map::math::Vec2) -> bool {
        p.x >= self.x && p.x < self.x + self.w && p.y >= self.y && p.y < self.y + self.h
    }
}

fn with_multiplied_alpha(c: ColorRgba, a: f32) -> ColorRgba {
    ColorRgba::new(c.r, c.g, c.b, c.a * a)
}

/// `CImportantAlert`.
pub struct ImportantAlert {
    pub active: bool,
    pub active_since: f32,
    /// `m_ActiveSinceNanos`.
    active_since_nanos: i64,
    pub fade_out_since: f32,
    pub title_text: String,
    pub message_text: String,
    title_text_container_index: TextContainerIndex,
    message_text_container_index: TextContainerIndex,
    close_hint_text_container_index: TextContainerIndex,
    /// whether the close hint text was created for touch controls
    close_hint_shown_for_touch: bool,
    /// in normalized screen coordinates like the touch finger positions
    dismiss_touch_rect: Option<NormRect>,
    /// the finger that dismissed the alert, ignored until released
    dismiss_touch_finger: Option<renet_client::TouchFinger>,
}

impl Default for ImportantAlert {
    fn default() -> Self {
        ImportantAlert {
            active: false,
            active_since: 0.0,
            active_since_nanos: 0,
            fade_out_since: -1.0,
            title_text: String::new(),
            message_text: String::new(),
            title_text_container_index: TextContainerIndex::default(),
            message_text_container_index: TextContainerIndex::default(),
            close_hint_text_container_index: TextContainerIndex::default(),
            close_hint_shown_for_touch: false,
            dismiss_touch_rect: None,
            dismiss_touch_finger: None,
        }
    }
}

impl ImportantAlert {
    /// `IsActive()`.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// `SecondsActive()`.
    pub fn seconds_active(&self, ctx: &Ctx<'_>) -> f32 {
        ctx.client.global_time() - self.active_since
    }

    /// `DeleteTextContainers`.
    fn delete_text_containers(&mut self, ctx: &Ctx<'_>) {
        let Some(text) = ctx.media.text.clone() else {
            return;
        };
        let mut gfx = ctx.media.graphics.borrow_mut();
        let mut text = text.borrow_mut();
        text.delete_text_container(&mut gfx, &mut self.title_text_container_index);
        text.delete_text_container(&mut gfx, &mut self.message_text_container_index);
        text.delete_text_container(&mut gfx, &mut self.close_hint_text_container_index);
    }

    /// `DoImportantAlert(pTitle, pLogGroup, pMessage)`.
    pub fn do_important_alert(
        &mut self,
        ctx: &mut Ctx<'_>,
        title: &str,
        log_group: &str,
        message: &str,
    ) {
        self.title_text = str_copy(title, 128);
        self.message_text = str_copy(message, 1024);
        self.active = true;
        self.active_since = ctx.client.global_time();
        self.active_since_nanos = crate::components::menus::time_get_nanoseconds();
        self.fade_out_since = -1.0;
        self.dismiss_touch_rect = None;
        self.delete_text_containers(ctx);
        for line in self.message_text.split('\n').filter(|l| !l.is_empty()) {
            // IMPORTANT_ALERT_COLOR
            crate::util::log_info_color([255, 0, 0], log_group, line);
        }
        // `Client()->Notify` (desktop notification) when not in a demo
    }

    /// `RenderImportantAlert`.
    fn render_important_alert(&mut self, ctx: &mut Ctx<'_>) {
        if self.fade_out_since >= 0.0 && ctx.client.global_time() - self.fade_out_since >= 1.0 {
            self.on_reset(ctx);
            return;
        }

        let seconds = self.seconds_active(ctx);
        let global_time = ctx.client.global_time();
        let touch_active = ctx.config().cl_touch_controls != 0;
        let Some(text_rc) = ctx.media.text.clone() else {
            return;
        };
        let mut gfx = ctx.media.graphics.borrow_mut();
        let mut text = text_rc.borrow_mut();

        let height = 300.0;
        let width = height * gfx.screen_aspect();
        gfx.map_screen_to_size(width, height);

        let title_font_size = 20.0;
        let message_font_size = 16.0;
        let close_hint_font_size = 6.0;
        let alpha = if self.fade_out_since >= 0.0 {
            1.0 - (global_time - self.fade_out_since)
        } else {
            1.0
        };

        if !self.title_text_container_index.valid() {
            let mut cursor = TextCursor::default();
            cursor.font_size = title_font_size;
            cursor.line_width = width;
            text.create_text_container(
                &mut gfx,
                &mut self.title_text_container_index,
                &mut cursor,
                &self.title_text,
                None,
            );
        }
        if self.title_text_container_index.valid() {
            let w = text
                .bounding_box_text_container(&self.title_text_container_index)
                .w;
            text.render_text_container_at(
                &mut gfx,
                &self.title_text_container_index,
                ColorRgba::new(1.0, 0.0, 0.0, alpha),
                with_multiplied_alpha(DEFAULT_TEXT_OUTLINE_COLOR, alpha),
                width / 2.0 - w / 2.0,
                40.0,
            );
        }

        if !self.message_text_container_index.valid() {
            let mut cursor = TextCursor::default();
            cursor.font_size = message_font_size;
            cursor.line_width = width;
            text.create_text_container(
                &mut gfx,
                &mut self.message_text_container_index,
                &mut cursor,
                &self.message_text,
                None,
            );
        }
        if self.message_text_container_index.valid() {
            let w = text
                .bounding_box_text_container(&self.message_text_container_index)
                .w;
            text.render_text_container_at(
                &mut gfx,
                &self.message_text_container_index,
                with_multiplied_alpha(DEFAULT_TEXT_COLOR, alpha),
                with_multiplied_alpha(DEFAULT_TEXT_OUTLINE_COLOR, alpha),
                width / 2.0 - w / 2.0,
                40.0 + title_font_size + 10.0,
            );
        }

        if seconds > MINIMUM_ACTIVE_SECONDS {
            let close_alpha = alpha
                * if seconds < MINIMUM_ACTIVE_SECONDS + 1.0 {
                    seconds - MINIMUM_ACTIVE_SECONDS
                } else {
                    1.0
                };
            let close_hint_y = 40.0 - close_hint_font_size - 2.0;
            if self.close_hint_text_container_index.valid()
                && self.close_hint_shown_for_touch != touch_active
            {
                text.delete_text_container(&mut gfx, &mut self.close_hint_text_container_index);
            }
            if !self.close_hint_text_container_index.valid() {
                let mut cursor = TextCursor::default();
                cursor.font_size = close_hint_font_size;
                cursor.line_width = width;
                let hint = if touch_active {
                    localize_ctx("Tap to dismiss…", "Important alert message")
                } else {
                    localize_ctx("Press Esc or Tab to dismiss…", "Important alert message")
                };
                text.create_text_container(
                    &mut gfx,
                    &mut self.close_hint_text_container_index,
                    &mut cursor,
                    &hint,
                    None,
                );
                self.close_hint_shown_for_touch = touch_active;
            }
            if self.close_hint_text_container_index.valid() {
                let w = text
                    .bounding_box_text_container(&self.close_hint_text_container_index)
                    .w;
                text.render_text_container_at(
                    &mut gfx,
                    &self.close_hint_text_container_index,
                    with_multiplied_alpha(DEFAULT_TEXT_COLOR, close_alpha),
                    with_multiplied_alpha(DEFAULT_TEXT_OUTLINE_COLOR, close_alpha),
                    width / 2.0 - w / 2.0,
                    close_hint_y,
                );
            }
            if touch_active {
                // The dismiss touch area covers the hint, title and message text with some padding.
                let touch_padding = 10.0;
                let mut text_width = 0.0f32;
                let mut text_bottom = 40.0;
                if self.title_text_container_index.valid() {
                    let bb = text.bounding_box_text_container(&self.title_text_container_index);
                    text_width = bb.w;
                    text_bottom = 40.0 + bb.h;
                }
                if self.message_text_container_index.valid() {
                    let bb = text.bounding_box_text_container(&self.message_text_container_index);
                    text_width = text_width.max(bb.w);
                    text_bottom = 40.0 + title_font_size + 10.0 + bb.h;
                }
                self.dismiss_touch_rect = Some(NormRect {
                    x: (width / 2.0 - text_width / 2.0 - touch_padding) / width,
                    y: (close_hint_y - touch_padding) / height,
                    w: (text_width + 2.0 * touch_padding) / width,
                    h: (text_bottom - close_hint_y + 2.0 * touch_padding) / height,
                });
            }
        }
    }
}

impl Component for ImportantAlert {
    crate::component_any!();

    fn on_reset(&mut self, ctx: &mut Ctx<'_>) {
        self.active = false;
        self.dismiss_touch_rect = None;
        self.delete_text_containers(ctx);
    }

    fn on_window_resize(&mut self, ctx: &mut Ctx<'_>) {
        self.delete_text_containers(ctx);
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let state = ctx.client.state();
        if state != ClientState::Online && state != ClientState::DemoPlayback {
            return;
        }
        if !self.active {
            return;
        }
        if renet_video::is_current() && ctx.config().cl_video_show_important_alerts == 0 {
            return;
        }
        self.render_important_alert(ctx);
    }

    fn on_message(&mut self, ctx: &mut Ctx<'_>, msg: &NetMsg) {
        match msg {
            NetMsg::SvServerAlert(m) => {
                let t = localize("Server alert");
                self.do_important_alert(ctx, &t, "server_alert", &m.message);
            }
            NetMsg::SvModeratorAlert(m) => {
                let t = localize("Moderator alert");
                self.do_important_alert(ctx, &t, "moderator_alert", &m.message);
            }
            _ => {}
        }
    }

    fn on_input(&mut self, ctx: &mut Ctx<'_>, event: &InputEvent) -> bool {
        use renet_console::keys::{KEY_ESCAPE, KEY_TAB};
        if self.is_active()
            && !ctx.comps.menus().is_active()
            && self.seconds_active(ctx) >= MINIMUM_ACTIVE_SECONDS
            && self.fade_out_since < 0.0
            && event.flags & FLAG_PRESS != 0
            && event.flags & FLAG_REPEAT == 0
            && (event.key == KEY_ESCAPE || event.key == KEY_TAB)
        {
            self.fade_out_since = ctx.client.global_time();
            return true;
        }
        false
    }

    fn on_touch_state(&mut self, ctx: &mut Ctx<'_>, states: &mut Vec<TouchFingerState>) -> bool {
        // Remove the finger that dismissed the alert so it does not activate other components until it is released.
        if let Some(finger) = self.dismiss_touch_finger {
            match states.iter().position(|s| s.finger == finger) {
                None => self.dismiss_touch_finger = None,
                Some(pos) => {
                    states.remove(pos);
                }
            }
        }

        if ctx.config().cl_touch_controls == 0
            || !self.is_active()
            || self.seconds_active(ctx) < MINIMUM_ACTIVE_SECONDS
            || self.fade_out_since >= 0.0
            || ctx.comps.chat().is_active()
            || ctx.comps.game_console().is_active()
            || ctx.comps.menus().is_active()
            || ctx.comps.emoticon().is_active()
            || ctx.comps.spectator().is_active()
        {
            return false;
        }

        let Some(rect) = self.dismiss_touch_rect else {
            return false;
        };
        // Only fingers pressed down after the alert appeared can dismiss it.
        let Some(pos) = states
            .iter()
            .position(|s| s.press_time > self.active_since_nanos && rect.inside(s.position))
        else {
            return false;
        };
        self.fade_out_since = ctx.client.global_time();
        self.dismiss_touch_finger = Some(states[pos].finger);
        states.remove(pos);
        false
    }
}
