//! `CBroadcast` (game/client/components/broadcast.cpp): the server
//! broadcast text in the upper middle of the screen.

use renet_client::ClientState;
use renet_graphics::Vec2 as GVec2;
use renet_protocol::game::NetMsg;
use renet_text::{DEFAULT_TEXT_COLOR, DEFAULT_TEXT_OUTLINE_COLOR, TextContainerIndex, TextCursor};

use crate::component::{BroadcastApi, Component, Ctx};

/// `CBroadcast`.
pub struct Broadcast {
    broadcast_text: String,
    broadcast_tick: i32,
    broadcast_render_offset: f32,
    text_container_index: TextContainerIndex,
}

impl Default for Broadcast {
    fn default() -> Self {
        Self::new()
    }
}

impl Broadcast {
    pub fn new() -> Self {
        Broadcast {
            broadcast_text: String::new(),
            broadcast_tick: 0,
            broadcast_render_offset: -1.0,
            text_container_index: TextContainerIndex::default(),
        }
    }

    fn delete_text_container(&mut self, ctx: &Ctx<'_>) {
        if let Some(text) = ctx.media.text.clone() {
            let mut gfx = ctx.media.graphics.borrow_mut();
            text.borrow_mut()
                .delete_text_container(&mut gfx, &mut self.text_container_index);
        }
    }

    /// `RenderServerBroadcast`.
    fn render_server_broadcast(&mut self, ctx: &mut Ctx<'_>) {
        if crate::components::scoreboard::is_active(ctx)
            || ctx.comps.motd().is_active()
            || ctx.comps.important_alert().is_active()
            || ctx.config().cl_show_broadcasts == 0
        {
            return;
        }

        let seconds_remaining = (self.broadcast_tick - ctx.client.game_tick(ctx.dummy())) as f32
            / ctx.client.game_tick_speed() as f32;
        if seconds_remaining <= 0.0 {
            self.delete_text_container(ctx);
            return;
        }

        let Some(text_rc) = ctx.media.text.clone() else {
            return;
        };
        let mut gfx = ctx.media.graphics.borrow_mut();
        let mut text = text_rc.borrow_mut();

        let height = 300.0;
        let width = height * gfx.screen_aspect();
        gfx.map_screen_to_size(width, height);

        if self.broadcast_render_offset < 0.0 {
            self.broadcast_render_offset = width / 2.0
                - text.text_width(&mut gfx, 12.0, &self.broadcast_text, None, width, 0) / 2.0;
        }

        if !self.text_container_index.valid() {
            let mut cursor = TextCursor::default();
            cursor.set_position(GVec2::new(self.broadcast_render_offset, 40.0));
            cursor.font_size = 12.0;
            cursor.line_width = width;
            text.create_text_container(
                &mut gfx,
                &mut self.text_container_index,
                &mut cursor,
                &self.broadcast_text,
                None,
            );
        }
        if self.text_container_index.valid() {
            let alpha = if seconds_remaining >= 1.0 {
                1.0
            } else {
                seconds_remaining
            };
            let mut text_color = DEFAULT_TEXT_COLOR;
            text_color.a *= alpha;
            let mut outline_color = DEFAULT_TEXT_OUTLINE_COLOR;
            outline_color.a *= alpha;
            text.render_text_container(
                &mut gfx,
                &self.text_container_index,
                text_color,
                outline_color,
            );
        }
    }
}

impl Component for Broadcast {
    crate::component_any!();

    fn on_reset(&mut self, ctx: &mut Ctx<'_>) {
        self.broadcast_tick = 0;
        self.broadcast_render_offset = -1.0;
        self.delete_text_container(ctx);
    }

    fn on_window_resize(&mut self, ctx: &mut Ctx<'_>) {
        self.broadcast_render_offset = -1.0;
        self.delete_text_container(ctx);
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let st = ctx.client.state();
        if st != ClientState::Online && st != ClientState::DemoPlayback {
            return;
        }
        self.render_server_broadcast(ctx);
    }

    fn on_message(&mut self, ctx: &mut Ctx<'_>, msg: &NetMsg) {
        if let NetMsg::SvBroadcast(m) = msg {
            self.do_broadcast(ctx, &m.message);
        }
    }
}

impl BroadcastApi for Broadcast {
    /// `DoBroadcast(pText)`.
    fn do_broadcast(&mut self, ctx: &mut Ctx<'_>, text: &str) {
        self.broadcast_text = crate::util::str_copy(text, 1024);
        self.broadcast_tick = ctx.client.game_tick(ctx.dummy()) + ctx.client.game_tick_speed() * 10;
        self.broadcast_render_offset = -1.0;
        self.delete_text_container(ctx);

        if ctx.config().cl_print_broadcasts != 0 {
            let log_color = crate::util::log_color_hsla(ctx.config().cl_message_highlight_color);
            for line in self.broadcast_text.split('\n').filter(|l| !l.is_empty()) {
                crate::util::log_info_color(log_color, "broadcast", line);
            }
        }
    }
}
