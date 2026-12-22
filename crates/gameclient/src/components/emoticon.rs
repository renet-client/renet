//! `CEmoticon` (`components/emoticon.cpp`): the `+emote` and `emote`
//! commands, the selector wheel, sending emoticons and eye emotes.

use renet_client::ClientState;
use renet_client::input::{FLAG_PRESS, InputEvent};
use renet_console::CFGFLAG_CLIENT;
use renet_game::vmath::{Vec2, angle, direction, length, normalize};
use renet_graphics::{QuadItem, Vec2 as GVec2};
use renet_protocol::game::*;
use renet_protocol::message::MsgPacker;
use renet_protocol::system::MSGFLAG_VITAL;
use renet_render::render_tools::AnimState;

use crate::component::{Component, Ctx, CursorType};

/// `CEmoticon` (logic).
#[derive(Default)]
pub struct Emoticon {
    pub was_active: bool,
    pub active: bool,
    pub selector_mouse: Vec2,
    pub selected_emote: i32,
    pub selected_eye_emote: i32,
    pub touch_pressed_outside: bool,
    touch_state: renet_ui::TouchState,
}

impl Emoticon {
    /// `IsActive()`.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// `Emote(Emoticon)`.
    pub fn emote(ctx: &mut Ctx<'_>, emoticon: i32) {
        let msg = NetMsgClEmoticon { emoticon };
        ctx.client.send_pack_msg_active(&msg, MSGFLAG_VITAL, false);
        if ctx.config().cl_dummy_copy_moves != 0 {
            let mut p = MsgPacker::new(NETMSGTYPE_CL_EMOTICON, false, false);
            p.add_int(emoticon);
            let other = 1 - ctx.dummy();
            ctx.client.send_msg(other, &p, MSGFLAG_VITAL);
        }
    }

    /// `EyeEmote(Emote)`.
    pub fn eye_emote(ctx: &mut Ctx<'_>, emote: i32) {
        let d = ctx.config().cl_eye_duration;
        let name = match emote {
            EMOTE_NORMAL => "normal",
            EMOTE_PAIN => "pain",
            EMOTE_HAPPY => "happy",
            EMOTE_SURPRISE => "surprise",
            EMOTE_ANGRY => "angry",
            EMOTE_BLINK => "blink",
            _ => panic!("Invalid Emote: {emote}"),
        };
        let line = format!("/emote {name} {d}");
        crate::with_slot!(ctx, chat, |c, cx| c.send_chat(cx, 0, &line));
    }

    fn reset(&mut self) {
        self.was_active = false;
        self.active = false;
        self.selected_emote = -1;
        self.selected_eye_emote = -1;
        self.touch_state = renet_ui::TouchState::default();
        self.touch_pressed_outside = false;
    }
}

impl Component for Emoticon {
    crate::component_any!();

    fn on_console_init(&mut self, ctx: &mut Ctx<'_>) {
        ctx.register(
            "+emote",
            "",
            CFGFLAG_CLIENT,
            "Open emote selector",
            |_c, r| {
                let on = r.get_integer(0) != 0;
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    if crate::components::scoreboard::is_active(ctx) {
                        return;
                    }
                    if !ctx.gs.snap.spec_info.active
                        && ctx.client.state() != ClientState::DemoPlayback
                    {
                        ctx.comps.emoticon().active = on;
                    }
                }))
            },
        );
        ctx.register(
            "emote",
            "i[emote-id]",
            CFGFLAG_CLIENT,
            "Use emote",
            |_c, r| {
                let e = r.get_integer(0);
                Some(Box::new(move |ctx: &mut Ctx<'_>| Emoticon::emote(ctx, e)))
            },
        );
    }

    fn on_reset(&mut self, _ctx: &mut Ctx<'_>) {
        self.reset();
    }

    fn on_release(&mut self, _ctx: &mut Ctx<'_>) {
        self.reset();
    }

    fn on_cursor_move(&mut self, ctx: &mut Ctx<'_>, x: f32, y: f32, ty: CursorType) -> bool {
        if !self.active {
            return false;
        }
        let (mut x, mut y) = (x, y);
        let ty = match ty {
            CursorType::None => renet_ui::CursorType::None,
            CursorType::Mouse => renet_ui::CursorType::Mouse,
            CursorType::Joystick => renet_ui::CursorType::Joystick,
        };
        ctx.media.ui.borrow().convert_mouse_move(&mut x, &mut y, ty);
        self.selector_mouse += Vec2::new(x, y);
        true
    }

    fn on_input(&mut self, _ctx: &mut Ctx<'_>, event: &InputEvent) -> bool {
        if self.is_active()
            && event.flags & FLAG_PRESS != 0
            && event.key == renet_console::keys::KEY_ESCAPE
        {
            self.reset();
            return true;
        }
        false
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let state = ctx.client.state();
        if state != ClientState::Online && state != ClientState::DemoPlayback {
            return;
        }
        if !self.active {
            if self.touch_pressed_outside {
                self.selected_emote = -1;
                self.selected_eye_emote = -1;
                self.touch_pressed_outside = false;
            }
            if self.was_active && self.selected_emote != -1 {
                Emoticon::emote(ctx, self.selected_emote);
            }
            if self.was_active && self.selected_eye_emote != -1 {
                Emoticon::eye_emote(ctx, self.selected_eye_emote);
            }
            self.was_active = false;
            return;
        }
        if ctx.gs.snap.spec_info.active
            || ctx.gs.snap.local_character_id.is_none()
            || crate::components::scoreboard::is_active(ctx)
        {
            self.reset();
            return;
        }
        self.was_active = true;

        let gfx_rc = ctx.media.graphics.clone();
        let screen = ctx.media.ui.borrow_mut().screen(&gfx_rc.borrow());

        let was_touch_pressed = self.touch_state.any_pressed;
        if let Some(text) = ctx.media.text.clone() {
            let ui_client = crate::ui_glue::EngineUiClient::from_client(ctx.client);
            let mut ui = ctx.media.ui.borrow_mut();
            let mut gfx = gfx_rc.borrow_mut();
            let mut text = text.borrow_mut();
            let mut ui_input = crate::ui_glue::EngineUiInput(&mut *ctx.client.input);
            ui.ctx(&mut gfx, &mut text, &mut ui_input, &ui_client)
                .update_touch_state(&mut self.touch_state);
        }
        if self.touch_state.any_pressed {
            let p = self.touch_state.primary_position;
            let s = screen.size();
            let touch_pos = Vec2::new((p.x - 0.5) * s.x, (p.y - 0.5) * s.y);
            let touch_center_distance = length(touch_pos);
            if touch_center_distance <= 170.0 {
                self.selector_mouse = touch_pos;
            } else if touch_center_distance > 190.0 {
                self.touch_pressed_outside = true;
            }
        } else if was_touch_pressed {
            self.active = false;
            return;
        }

        if length(self.selector_mouse) > 170.0 {
            self.selector_mouse = normalize(self.selector_mouse) * 170.0;
        }

        let pi = std::f32::consts::PI;
        self.selected_emote = -1;
        self.selected_eye_emote = -1;
        if length(self.selector_mouse) > 110.0 {
            self.selected_emote =
                (((angle(self.selector_mouse) + 2.0 * pi + pi / NUM_EMOTICONS as f32) % (2.0 * pi))
                    / (2.0 * pi)
                    * NUM_EMOTICONS as f32) as i32;
        } else if length(self.selector_mouse) > 40.0 {
            self.selected_eye_emote =
                (((angle(self.selector_mouse) + 2.0 * pi + pi / NUM_EMOTES as f32) % (2.0 * pi))
                    / (2.0 * pi)
                    * NUM_EMOTES as f32) as i32;
        }

        let c = screen.center();
        let screen_center = Vec2::new(c.x, c.y);

        let mut gfx = gfx_rc.borrow_mut();
        gfx.map_screen_to_size(screen.w, screen.h);

        gfx.texture_clear();
        gfx.quads_begin();
        gfx.set_color_rgba(0.0, 0.0, 0.0, 0.3);
        gfx.draw_circle(screen_center.x, screen_center.y, 190.0, 64);
        gfx.quads_end();

        gfx.wrap_clamp();
        for emote in 0..NUM_EMOTICONS {
            let mut a = 2.0 * pi * emote as f32 / NUM_EMOTICONS as f32;
            if a > pi {
                a -= 2.0 * pi;
            }
            gfx.texture_set(ctx.gs.emoticons_skin.sprite_emoticons[emote as usize]);
            gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
            gfx.quads_begin();
            let nudge = direction(a) * 150.0;
            let size = if self.selected_emote == emote {
                80.0
            } else {
                50.0
            };
            gfx.quads_draw(&mut [QuadItem::new(
                screen_center.x + nudge.x,
                screen_center.y + nudge.y,
                size,
                size,
            )]);
            gfx.quads_end();
        }
        gfx.wrap_normal();

        let dummy = ctx.dummy();
        let local_id = ctx.gs.local_ids[dummy];
        if ctx.gs.game_info.allow_eye_wheel && ctx.config().cl_eye_wheel != 0 && local_id >= 0 {
            gfx.texture_clear();
            gfx.quads_begin();
            gfx.set_color_rgba(1.0, 1.0, 1.0, 0.3);
            gfx.draw_circle(screen_center.x, screen_center.y, 100.0, 64);
            gfx.quads_end();

            let mut tee_info = ctx.gs.clients[local_id as usize].render_info.clone();
            let config = crate::components::map_layers::render_config(ctx);
            let rt = ctx.media.render_tools.borrow();
            let rt = rt.as_ref().expect("render tools not initialized");
            for emote in 0..NUM_EMOTES {
                let mut a = 2.0 * pi * emote as f32 / NUM_EMOTES as f32;
                if a > pi {
                    a -= 2.0 * pi;
                }
                let nudge = direction(a) * 70.0;
                tee_info.size = if self.selected_eye_emote == emote {
                    64.0
                } else {
                    48.0
                };
                let pos = screen_center + nudge;
                rt.render_tee(
                    &mut gfx,
                    &config,
                    &AnimState::idle(),
                    &tee_info,
                    emote,
                    GVec2::new(-1.0, 0.0),
                    GVec2::new(pos.x, pos.y),
                    1.0,
                );
            }

            gfx.texture_clear();
            gfx.quads_begin();
            gfx.set_color_rgba(0.0, 0.0, 0.0, 0.3);
            gfx.draw_circle(screen_center.x, screen_center.y, 30.0, 64);
            gfx.quads_end();
        } else {
            self.selected_eye_emote = -1;
        }

        if !cfg!(any(target_os = "android", target_os = "ios")) {
            let cursor = ctx
                .gs
                .image_textures
                .get(renet_protocol::data::IMAGE_CURSOR as usize)
                .copied()
                .unwrap_or_default();
            let p = screen_center + self.selector_mouse;
            let rt = ctx.media.render_tools.borrow();
            let rt = rt.as_ref().expect("render tools not initialized");
            rt.render_cursor(&mut gfx, cursor, GVec2::new(p.x, p.y), 24.0);
        }
    }
}
