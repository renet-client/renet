//! `CMotd` (game/client/components/motd.cpp): the server's message of the
//! day in a box in the middle of the screen.

use renet_client::ClientState;
use renet_console::keys::KEY_ESCAPE;
use renet_graphics::{Corners, Vec2 as GVec2};
use renet_net::time::{time_freq, time_get};
use renet_protocol::game::NetMsg;
use renet_text::{DEFAULT_TEXT_COLOR, DEFAULT_TEXT_OUTLINE_COLOR, TextContainerIndex, TextCursor};

use crate::component::{ActiveApi, Component, Ctx, TouchFingerState};
use crate::components::important_alert::NormRect;
use crate::components::stubs::process_motd;

/// `CMotd`.
pub struct Motd {
    server_motd: String,
    server_motd_time: i64,
    server_motd_update_time: i64,
    rect_quad_container: i32,
    text_container_index: TextContainerIndex,
    /// `m_ShownSince` (nanoseconds).
    shown_since: i64,
    /// `m_TouchRect`, in normalized screen coordinates.
    touch_rect: Option<NormRect>,
    /// `m_DismissTouchFinger`: the finger that dismissed the MOTD, ignored
    /// until released.
    dismiss_touch_finger: Option<renet_client::TouchFinger>,
}

impl Default for Motd {
    fn default() -> Self {
        Self::new()
    }
}

impl Motd {
    pub fn new() -> Self {
        Motd {
            server_motd: String::new(),
            server_motd_time: 0,
            server_motd_update_time: 0,
            rect_quad_container: -1,
            text_container_index: TextContainerIndex::default(),
            shown_since: 0,
            touch_rect: None,
            dismiss_touch_finger: None,
        }
    }

    /// `ServerMotd()`.
    pub fn server_motd(&self) -> &str {
        &self.server_motd
    }

    /// `ServerMotdUpdateTime()`.
    pub fn server_motd_update_time(&self) -> i64 {
        self.server_motd_update_time
    }

    fn delete_containers(&mut self, ctx: &Ctx<'_>) {
        let mut gfx = ctx.media.graphics.borrow_mut();
        gfx.delete_quad_container(&mut self.rect_quad_container);
        if let Some(text) = ctx.media.text.clone() {
            text.borrow_mut()
                .delete_text_container(&mut gfx, &mut self.text_container_index);
        }
    }

    /// `Clear`.
    pub fn clear(&mut self, ctx: &Ctx<'_>) {
        self.server_motd_time = 0;
        self.touch_rect = None;
        self.delete_containers(ctx);
    }
}

impl Component for Motd {
    crate::component_any!();

    fn on_state_change(&mut self, ctx: &mut Ctx<'_>, _new: ClientState, old: ClientState) {
        if old == ClientState::Online || old == ClientState::Offline {
            self.clear(ctx);
        }
    }

    fn on_window_resize(&mut self, ctx: &mut Ctx<'_>) {
        self.delete_containers(ctx);
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let st = ctx.client.state();
        if st != ClientState::Online && st != ClientState::DemoPlayback {
            return;
        }

        if !self.is_active() {
            return;
        }

        if ctx.comps.important_alert().is_active() {
            self.clear(ctx);
            return;
        }

        let Some(text_rc) = ctx.media.text.clone() else {
            return;
        };
        let mut gfx = ctx.media.graphics.borrow_mut();
        let mut text = text_rc.borrow_mut();

        let max_lines = 24;
        let font_size = 32.0; // also the size of the margin and rect rounding
        let screen_height = 40.0 * font_size; // multiple of the font size to get perfect alignment
        let screen_width = screen_height * gfx.screen_aspect();
        gfx.map_screen_to_size(screen_width, screen_height);

        let rect_height = (max_lines + 2) as f32 * font_size;
        let rect_width = 630.0 + 2.0 * font_size;
        let rect_x = screen_width / 2.0 - rect_width / 2.0;
        let rect_y = 160.0;
        self.touch_rect = Some(NormRect {
            x: rect_x / screen_width,
            y: rect_y / screen_height,
            w: rect_width / screen_width,
            h: rect_height / screen_height,
        });

        if self.rect_quad_container == -1 {
            gfx.set_color_rgba(0.0, 0.0, 0.0, 0.5);
            self.rect_quad_container = gfx.create_rect_quad_container(
                rect_x,
                rect_y,
                rect_width,
                rect_height,
                font_size,
                Corners::ALL,
            );
            gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
        }

        if self.rect_quad_container != -1 {
            gfx.texture_clear();
            gfx.render_quad_container(self.rect_quad_container, 0, -1, true);
        }

        if !self.text_container_index.valid() {
            let mut cursor = TextCursor::default();
            cursor.set_position(GVec2::new(rect_x + font_size, rect_y + font_size));
            cursor.font_size = font_size;
            cursor.line_width = rect_width - 2.0 * font_size;
            cursor.max_lines = max_lines;
            text.create_text_container(
                &mut gfx,
                &mut self.text_container_index,
                &mut cursor,
                &self.server_motd,
                None,
            );
        }

        if self.text_container_index.valid() {
            text.render_text_container(
                &mut gfx,
                &self.text_container_index,
                DEFAULT_TEXT_COLOR,
                DEFAULT_TEXT_OUTLINE_COLOR,
            );
        }
    }

    fn on_message(&mut self, ctx: &mut Ctx<'_>, msg: &NetMsg) {
        if ctx.client.state() == ClientState::DemoPlayback {
            return;
        }
        if let NetMsg::SvMotd(m) = msg {
            let (motd, lines) = process_motd(m.message.as_bytes());
            if ctx.config().cl_print_motd != 0 {
                let log_color =
                    crate::util::log_color_hsla(ctx.config().cl_message_highlight_color);
                for l in lines {
                    crate::util::log_info_color(log_color, "motd", &String::from_utf8_lossy(&l));
                }
            }
            self.server_motd = String::from_utf8_lossy(&motd).into_owned();

            if !self.is_active() {
                self.shown_since = crate::components::menus::time_get_nanoseconds();
            }
            self.server_motd_update_time = time_get();
            let motd_time = ctx.config().cl_motd_time;
            if !self.server_motd.is_empty() && motd_time != 0 {
                self.server_motd_time =
                    self.server_motd_update_time + time_freq() * motd_time as i64;
            } else {
                self.server_motd_time = 0;
            }
            if let Some(text) = ctx.media.text.clone() {
                let mut gfx = ctx.media.graphics.borrow_mut();
                text.borrow_mut()
                    .delete_text_container(&mut gfx, &mut self.text_container_index);
            }
        }
    }

    fn on_input(&mut self, ctx: &mut Ctx<'_>, event: &renet_client::input::InputEvent) -> bool {
        if self.is_active()
            && event.flags & renet_client::input::FLAG_PRESS != 0
            && event.key == KEY_ESCAPE
        {
            self.clear(ctx);
            return true;
        }
        false
    }

    fn on_touch_state(&mut self, ctx: &mut Ctx<'_>, states: &mut Vec<TouchFingerState>) -> bool {
        // Remove the finger that dismissed the MOTD so it does not activate other components until it is released.
        if let Some(finger) = self.dismiss_touch_finger {
            match states.iter().position(|s| s.finger == finger) {
                None => self.dismiss_touch_finger = None,
                Some(pos) => {
                    states.remove(pos);
                }
            }
        }

        if !self.is_active() {
            return false;
        }
        if ctx.comps.chat().is_active()
            || ctx.comps.game_console().is_active()
            || ctx.comps.menus().is_active()
            || ctx.comps.emoticon().is_active()
            || ctx.comps.spectator().is_active()
        {
            return false;
        }

        let Some(rect) = self.touch_rect else {
            return false;
        };
        // Only fingers pressed down after the MOTD appeared and outside of its rect dismiss it.
        let Some(pos) = states
            .iter()
            .position(|s| s.press_time > self.shown_since && !rect.inside(s.position))
        else {
            return false;
        };
        self.clear(ctx);
        self.dismiss_touch_finger = Some(states[pos].finger);
        states.remove(pos);
        false
    }
}

impl ActiveApi for Motd {
    /// `IsActive`.
    fn is_active(&self) -> bool {
        time_get() < self.server_motd_time
    }
}
