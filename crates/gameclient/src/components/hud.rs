//! `CHud` (game/client/components/hud.cpp): the in-game overlay with
//! health, armor and ammo, the DDRace player state (jumps, weapons,
//! capabilities, freeze), the game timer, the score display, warmup,
//! FPS/prediction info, the spectator box, movement information, the
//! local time, race times and records, and the cursor.
//!
//! Quirks kept from the original:
//! - `OnNewSnapshot` mixes the integer velocities with an `ivec2` mix, so
//!   the float amount is truncated to an int and the result is the
//!   previous velocity unless the intra tick is exactly 1.
//! - The "gun hit disabled" icon is shown when *grenade* hit is disabled
//!   and drawn with the laser-hit-disabled quad.
//! - The `static float s_TextWidth*` caches are computed once per process
//!   in C++; here they live in the component and are computed on first use.

use renet_client::ClientState;
use renet_game::gamecore::{PHYSICAL_SIZE, velocity_ramp};
use renet_game::prediction::WorldCtx;
use renet_game::vmath::{Vec2, length, mix};
use renet_graphics::{ColorRgba, Corners, Graphics, QuadItem, Vec2 as GVec2};
use renet_protocol::data::DATA;
use renet_protocol::game::*;
use renet_protocol::game7;
use renet_protocol::system::finish_time;
use renet_text::{
    DEFAULT_TEXT_COLOR, DEFAULT_TEXT_OUTLINE_COLOR, FontPreset, TEXT_RENDER_FLAG_ONE_TIME_USE,
    TextContainerIndex, TextCursor, TextRender,
};

use crate::component::{Component, ComponentId, Ctx};
use crate::components::camera::CameraEnv;
use crate::components::players::Players;
use crate::gameclient::is_team_play;
use crate::localization::{localize, localize_ctx};
use crate::util::{TimeFormat, str_time, str_time_float};

const MAX_CLIENTS: i32 = renet_protocol::system::MAX_CLIENTS;
const NUM_W: usize = NUM_WEAPONS as usize;
const PI: f32 = std::f32::consts::PI;
const MOVEMENT_INFORMATION_LINE_HEIGHT: f32 = 8.0;
/// `FontIcon::EYE`.
const ICON_EYE: &str = "\u{F06E}";
/// `FontIcon::CAMERA`.
const ICON_CAMERA: &str = "\u{F030}";

fn rgba(r: f32, g: f32, b: f32, a: f32) -> ColorRgba {
    ColorRgba::new(r, g, b, a)
}

fn draw_hud_weapon_slot(
    gfx: &mut Graphics,
    quad_container: i32,
    offset: i32,
    texture: renet_graphics::TextureHandle,
    slot: &renet_extented::HudWeaponSlot,
    y: f32,
    anim_enabled: bool,
) {
    if slot.alpha <= 0.0 {
        return;
    }
    gfx.set_color_rgba(1.0, 1.0, 1.0, slot.alpha);
    gfx.texture_set(texture);
    let scale = if anim_enabled { slot.scale } else { 1.0 };
    gfx.render_quad_container_as_sprite(quad_container, offset, slot.pos_x, y, scale, scale);
}

/// `SScoreInfo`.
#[derive(Default)]
struct ScoreInfo {
    text_rank_container_index: TextContainerIndex,
    text_score_container_index: TextContainerIndex,
    score_text_width: f32,
    score_text: String,
    rank_text: String,
    player_name_text: String,
    round_rect_quad_container_index: i32,
    optional_name_text_container_index: TextContainerIndex,
    initialized: bool,
    player_name_gradient: bool,
    last_gradient_phase: f32,
}

impl ScoreInfo {
    fn new() -> Self {
        ScoreInfo {
            round_rect_quad_container_index: -1,
            ..Default::default()
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum SpeedChange {
    #[default]
    None,
    Increase,
    Decrease,
}

/// `CHud::CMovementInformation`.
#[derive(Default, Clone, Copy)]
struct MovementInformation {
    pos: Vec2,
    speed: Vec2,
    angle: f32,
}

#[derive(Default)]
struct FpsHistory {
    samples: std::collections::VecDeque<(f32, f32)>,
    total_dt: f32,
}

impl FpsHistory {
    fn push(&mut self, frame_time: f32) -> (i32, i32) {
        let dt = frame_time.clamp(1e-4, 0.25);
        let fps = 1.0 / dt;
        self.samples.push_back((fps, dt));
        self.total_dt += dt;
        while self.total_dt > 5.0 && self.samples.len() > 1 {
            if let Some((_, old_dt)) = self.samples.pop_front() {
                self.total_dt -= old_dt;
            }
        }
        let avg = if self.total_dt > 0.0 {
            (self.samples.len() as f32 / self.total_dt).round() as i32
        } else {
            fps.round() as i32
        };
        let max = self
            .samples
            .iter()
            .fold(0.0f32, |m, &(f, _)| m.max(f))
            .round() as i32;
        (avg, max)
    }
}

/// The `static float s_TextWidth*` values of the original.
#[derive(Default)]
struct StaticWidths {
    timer: Option<[f32; 5]>,
    score100: Option<f32>,
    score10: Option<f32>,
    fps: Option<[f32; 5]>,
}

/// `CHud`.
pub struct Hud {
    width: f32,
    height: f32,

    hud_quad_container_index: i32,
    score_info: [ScoreInfo; 2],
    fps_text_container_index: TextContainerIndex,
    ddrace_effects_text_container_index: TextContainerIndex,
    player_angle_text_container_index: TextContainerIndex,
    player_prev_angle: f32,
    player_speed_text_containers: [TextContainerIndex; 2],
    player_prev_speed: [f32; 2],
    player_speed: [i32; 2],
    last_player_speed_change: [SpeedChange; 2],
    player_position_containers: [TextContainerIndex; 2],
    player_prev_position: [f32; 2],

    last_spectator_count_tick: i32,
    last_local_client_id: i32,

    time_cp_diff: f32,
    player_record: [f32; 2],
    finish_time_diff: f32,
    ddrace_time: i32,
    finish_time_last_received_tick: i32,
    time_cp_last_received_tick: i32,
    show_finish_time: bool,

    // quad offsets
    ammo_offset: [i32; NUM_W],
    health_offset: i32,
    empty_health_offset: i32,
    armor_offset: i32,
    empty_armor_offset: i32,
    cursor_offset: [i32; NUM_W],
    flag_offset: i32,
    airjump_offset: i32,
    airjump_empty_offset: i32,
    weapon_offset: [i32; NUM_W],
    endless_jump_offset: i32,
    endless_hook_offset: i32,
    jetpack_offset: i32,
    teleport_grenade_offset: i32,
    teleport_gun_offset: i32,
    teleport_laser_offset: i32,
    solo_offset: i32,
    collision_disabled_offset: i32,
    hook_hit_disabled_offset: i32,
    hammer_hit_disabled_offset: i32,
    gun_hit_disabled_offset: i32,
    shotgun_hit_disabled_offset: i32,
    grenade_hit_disabled_offset: i32,
    laser_hit_disabled_offset: i32,
    deep_frozen_offset: i32,
    live_frozen_offset: i32,
    dummy_hammer_offset: i32,
    dummy_copy_offset: i32,
    practice_mode_offset: i32,
    team0_mode_offset: i32,
    lock_mode_offset: i32,

    ext_info_panel_bottom_reserved: f32,
    ext_fps_history: FpsHistory,
    ext_weapon_bar_anim: renet_extented::HudWeaponBarAnim,
    ext_gores_hammer_toast: renet_extented::features::gores::GoresHammerToastState,
    ext_last_notify_anim: renet_extented::LastNotifyAnimator,
    widths: StaticWidths,
}

impl Default for Hud {
    fn default() -> Self {
        Self::new()
    }
}

/// `GetDigitsIndex`.
fn get_digits_index(mut value: i32, max: i32) -> usize {
    if value < 0 {
        value *= -1;
    }
    let mut digits_index = ((if value != 0 { value } else { 1 }) as f64).log10() as i32;
    if digits_index > max {
        digits_index = max;
    }
    if digits_index < 0 {
        digits_index = 0;
    }
    digits_index as usize
}

fn char_pos(c: &NetObjCharacter) -> Vec2 {
    Vec2::new(c.character_core.x as f32, c.character_core.y as f32)
}

fn char_vel(c: &NetObjCharacter) -> Vec2 {
    Vec2::new(c.character_core.vel_x as f32, c.character_core.vel_y as f32)
}

impl Hud {
    pub fn new() -> Self {
        Hud {
            width: 0.0,
            height: 0.0,
            hud_quad_container_index: -1,
            score_info: [ScoreInfo::new(), ScoreInfo::new()],
            fps_text_container_index: TextContainerIndex::default(),
            ddrace_effects_text_container_index: TextContainerIndex::default(),
            player_angle_text_container_index: TextContainerIndex::default(),
            player_prev_angle: f32::NEG_INFINITY,
            player_speed_text_containers: Default::default(),
            player_prev_speed: [f32::NEG_INFINITY; 2],
            player_speed: [0; 2],
            last_player_speed_change: [SpeedChange::None; 2],
            player_position_containers: Default::default(),
            player_prev_position: [f32::NEG_INFINITY; 2],
            last_spectator_count_tick: 0,
            last_local_client_id: -1,
            time_cp_diff: 0.0,
            player_record: [-1.0; 2],
            finish_time_diff: 0.0,
            ddrace_time: 0,
            finish_time_last_received_tick: 0,
            time_cp_last_received_tick: 0,
            show_finish_time: false,
            ammo_offset: [0; NUM_W],
            health_offset: 0,
            empty_health_offset: 0,
            armor_offset: 0,
            empty_armor_offset: 0,
            cursor_offset: [0; NUM_W],
            flag_offset: 0,
            airjump_offset: 0,
            airjump_empty_offset: 0,
            weapon_offset: [0; NUM_W],
            endless_jump_offset: 0,
            endless_hook_offset: 0,
            jetpack_offset: 0,
            teleport_grenade_offset: 0,
            teleport_gun_offset: 0,
            teleport_laser_offset: 0,
            solo_offset: 0,
            collision_disabled_offset: 0,
            hook_hit_disabled_offset: 0,
            hammer_hit_disabled_offset: 0,
            gun_hit_disabled_offset: 0,
            shotgun_hit_disabled_offset: 0,
            grenade_hit_disabled_offset: 0,
            laser_hit_disabled_offset: 0,
            deep_frozen_offset: 0,
            live_frozen_offset: 0,
            dummy_hammer_offset: 0,
            dummy_copy_offset: 0,
            practice_mode_offset: 0,
            team0_mode_offset: 0,
            lock_mode_offset: 0,
            ext_info_panel_bottom_reserved: 0.0,
            ext_fps_history: FpsHistory::default(),
            ext_weapon_bar_anim: renet_extented::HudWeaponBarAnim::default(),
            ext_gores_hammer_toast: renet_extented::features::gores::GoresHammerToastState::default(),
            ext_last_notify_anim: renet_extented::LastNotifyAnimator::default(),
            widths: StaticWidths::default(),
        }
    }

    /// `ResetHudContainers`.
    pub fn reset_hud_containers(&mut self, ctx: &mut Ctx<'_>) {
        let gfx_rc = ctx.media.graphics.clone();
        let mut gfx = gfx_rc.borrow_mut();
        let text_rc = ctx.media.text.clone();
        let mut text = text_rc.as_ref().map(|t| t.borrow_mut());
        for score_info in &mut self.score_info {
            if let Some(text) = text.as_mut() {
                text.delete_text_container(
                    &mut gfx,
                    &mut score_info.optional_name_text_container_index,
                );
                text.delete_text_container(&mut gfx, &mut score_info.text_rank_container_index);
                text.delete_text_container(&mut gfx, &mut score_info.text_score_container_index);
            }
            gfx.delete_quad_container(&mut score_info.round_rect_quad_container_index);
            *score_info = ScoreInfo::new();
        }

        if let Some(text) = text.as_mut() {
            text.delete_text_container(&mut gfx, &mut self.fps_text_container_index);
            text.delete_text_container(&mut gfx, &mut self.ddrace_effects_text_container_index);
            text.delete_text_container(&mut gfx, &mut self.player_angle_text_container_index);
        }
        self.player_prev_angle = f32::NEG_INFINITY;
        for i in 0..2 {
            if let Some(text) = text.as_mut() {
                text.delete_text_container(&mut gfx, &mut self.player_speed_text_containers[i]);
                text.delete_text_container(&mut gfx, &mut self.player_position_containers[i]);
            }
            self.player_prev_speed[i] = f32::NEG_INFINITY;
            self.player_prev_position[i] = f32::NEG_INFINITY;
        }
    }

    /// `RenderGameTimer`.
    fn render_game_timer(&mut self, ctx: &Ctx<'_>, gfx: &mut Graphics, text: &mut TextRender) {
        let half = self.width / 2.0;
        let gi = ctx.gs.snap.game_info_obj.expect("game info");
        if gi.game_state_flags & GAMESTATEFLAG_SUDDENDEATH != 0 {
            return;
        }
        let dummy = ctx.dummy();
        let tick = ctx.client.game_tick(dummy);
        let speed = ctx.client.game_tick_speed();
        let mut time;
        if gi.time_limit != 0 && gi.warmup_timer <= 0 {
            time = gi.time_limit * 60 - ((tick - gi.round_start_tick) / speed);
            if gi.game_state_flags & GAMESTATEFLAG_GAMEOVER != 0 {
                time = 0;
            }
        } else if gi.game_state_flags & GAMESTATEFLAG_RACETIME != 0 {
            // The Warmup timer is negative in this case to make sure that incompatible clients will not see a warmup timer
            time = (tick + gi.warmup_timer) / speed;
        } else {
            time = (tick - gi.round_start_tick) / speed;
        }

        let buf = str_time(time as i64 * 100, TimeFormat::Days);
        let font_size = 10.0;
        let widths = *self.widths.timer.get_or_insert_with(|| {
            [
                text.text_width(gfx, font_size, "00:00", None, -1.0, 0),
                text.text_width(gfx, font_size, "00:00:00", None, -1.0, 0),
                text.text_width(gfx, font_size, "0d 00:00:00", None, -1.0, 0),
                text.text_width(gfx, font_size, "00d 00:00:00", None, -1.0, 0),
                text.text_width(gfx, font_size, "000d 00:00:00", None, -1.0, 0),
            ]
        });
        let w = if time >= 3600 * 24 * 100 {
            widths[4]
        } else if time >= 3600 * 24 * 10 {
            widths[3]
        } else if time >= 3600 * 24 {
            widths[2]
        } else if time >= 3600 {
            widths[1]
        } else {
            widths[0]
        };
        // last 60 sec red, last 10 sec blink
        if gi.time_limit != 0 && time <= 60 && gi.warmup_timer <= 0 {
            let now = renet_net::time::time_get();
            let alpha = if time <= 10 && (2 * now / renet_net::time::time_freq()) % 2 != 0 {
                0.5
            } else {
                1.0
            };
            text.set_text_color(rgba(1.0, 0.25, 0.25, alpha));
        }
        text.text(gfx, half - w / 2.0, 2.0, font_size, &buf, -1.0);
        text.set_text_color(rgba(1.0, 1.0, 1.0, 1.0));
    }

    /// `RenderPauseNotification`.
    fn render_pause_notification(&self, ctx: &Ctx<'_>, gfx: &mut Graphics, text: &mut TextRender) {
        let gi = ctx.gs.snap.game_info_obj.expect("game info");
        if gi.game_state_flags & GAMESTATEFLAG_PAUSED != 0
            && gi.game_state_flags & GAMESTATEFLAG_GAMEOVER == 0
        {
            let t = localize("Game paused");
            let font_size = 20.0;
            let w = text.text_width(gfx, font_size, &t, None, -1.0, 0);
            let x = 150.0 * gfx.screen_aspect() + -w / 2.0;
            text.text(gfx, x, 50.0, font_size, &t, -1.0);
        }
    }

    /// `RenderSuddenDeath`.
    fn render_sudden_death(&self, ctx: &Ctx<'_>, gfx: &mut Graphics, text: &mut TextRender) {
        let gi = ctx.gs.snap.game_info_obj.expect("game info");
        if gi.game_state_flags & GAMESTATEFLAG_SUDDENDEATH != 0 {
            let half = self.width / 2.0;
            let t = localize("Sudden Death");
            let font_size = 12.0;
            let w = text.text_width(gfx, font_size, &t, None, -1.0, 0);
            text.text(gfx, half - w / 2.0, 2.0, font_size, &t, -1.0);
        }
    }

    fn render_score_text(text: &mut TextRender, gfx: &mut Graphics, idx: &TextContainerIndex) {
        if idx.valid() {
            text.render_text_container(
                gfx,
                idx,
                rgba(1.0, 1.0, 1.0, 1.0),
                rgba(0.0, 0.0, 0.0, 0.3),
            );
        }
    }

    /// `RenderScoreHud`.
    fn render_score_hud(&mut self, ctx: &Ctx<'_>, gfx: &mut Graphics, text: &mut TextRender) {
        let gi = ctx.gs.snap.game_info_obj.expect("game info");
        // render small score hud
        if gi.game_state_flags & GAMESTATEFLAG_GAMEOVER != 0 {
            return;
        }
        let mut start_y = 229.0; // the height of this display is 56, so EndY is 285

        let score_single_box_height = 18.0;
        let dummy = ctx.dummy();
        let tick = ctx.client.game_tick(dummy);
        let tick_speed = ctx.client.game_tick_speed();
        let width = self.width;

        let force_score_info_init =
            !self.score_info[0].initialized || !self.score_info[1].initialized;
        self.score_info[0].initialized = true;
        self.score_info[1].initialized = true;

        let rc = ctx.media.render_tools.borrow();
        let render_config = crate::components::map_layers::render_config(ctx);

        if is_team_play(ctx.gs) && ctx.gs.snap.game_data_obj.is_some() {
            let gd = ctx.gs.snap.game_data_obj.expect("game data");
            let score_team = [gd.teamscore_red.to_string(), gd.teamscore_blue.to_string()];

            let recreate_team_score = [
                score_team[0] != self.score_info[0].score_text,
                score_team[1] != self.score_info[1].score_text,
            ];

            let flag_carrier = [gd.flag_carrier_red, gd.flag_carrier_blue];

            let mut recreate_rect = force_score_info_init;
            for t in 0..2 {
                if recreate_team_score[t] {
                    self.score_info[t].score_text_width =
                        text.text_width(gfx, 14.0, &score_team[t], None, -1.0, 0);
                    self.score_info[t].score_text = crate::util::str_copy(&score_team[t], 16);
                    recreate_rect = true;
                }
            }

            let text_width100 = *self
                .widths
                .score100
                .get_or_insert_with(|| text.text_width(gfx, 14.0, "100", None, -1.0, 0));
            let score_width_max = self.score_info[0]
                .score_text_width
                .max(self.score_info[1].score_text_width)
                .max(text_width100);
            let split = 3.0;
            let image_size = if gi.game_flags & GAMEFLAG_FLAGS != 0 {
                16.0
            } else {
                split
            };
            for t in 0..2 {
                let si = &mut self.score_info[t];
                // draw box
                if recreate_rect {
                    gfx.delete_quad_container(&mut si.round_rect_quad_container_index);

                    if t == 0 {
                        gfx.set_color_rgba(0.975, 0.17, 0.17, 0.3);
                    } else {
                        gfx.set_color_rgba(0.17, 0.46, 0.975, 0.3);
                    }
                    si.round_rect_quad_container_index = gfx.create_rect_quad_container(
                        width - score_width_max - image_size - 2.0 * split,
                        start_y + t as f32 * 20.0,
                        score_width_max + image_size + 2.0 * split,
                        score_single_box_height,
                        5.0,
                        Corners::L,
                    );
                }
                gfx.texture_clear();
                gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
                if si.round_rect_quad_container_index != -1 {
                    gfx.render_quad_container(si.round_rect_quad_container_index, 0, -1, true);
                }

                // draw score
                if recreate_team_score[t] {
                    let mut cursor = TextCursor::default();
                    cursor.set_position(GVec2::new(
                        width - score_width_max + (score_width_max - si.score_text_width) / 2.0
                            - split,
                        start_y + t as f32 * 20.0 + (18.0 - 14.0) / 2.0,
                    ));
                    cursor.font_size = 14.0;
                    text.recreate_text_container(
                        gfx,
                        &mut si.text_score_container_index,
                        &mut cursor,
                        &score_team[t],
                        None,
                    );
                }
                Self::render_score_text(text, gfx, &si.text_score_container_index);

                if gi.game_flags & GAMEFLAG_FLAGS != 0 {
                    let drop_tick = ctx.gs.flag_drop_tick[t];
                    let blink_timer = if drop_tick != 0 && (tick - drop_tick) / tick_speed >= 25 {
                        10
                    } else {
                        20
                    };
                    if flag_carrier[t] == FLAG_ATSTAND
                        || (flag_carrier[t] == FLAG_TAKEN && ((tick / blink_timer) & 1) != 0)
                    {
                        // draw flag
                        gfx.texture_set(if t == 0 {
                            ctx.gs.game_skin.sprite_flag_red
                        } else {
                            ctx.gs.game_skin.sprite_flag_blue
                        });
                        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
                        gfx.render_quad_container_as_sprite(
                            self.hud_quad_container_index,
                            self.flag_offset,
                            width - score_width_max - image_size,
                            start_y + 1.0 + t as f32 * 20.0,
                            1.0,
                            1.0,
                        );
                    } else if flag_carrier[t] >= 0 {
                        // draw name of the flag holder
                        let id = (flag_carrier[t] % MAX_CLIENTS) as usize;
                        let name = crate::gameclient::mask_identity_str(ctx, &ctx.gs.clients[id].name);
                        let grad = crate::gameclient::gradient_splits_for_client(
                            ctx,
                            id as i32,
                            &name,
                            false,
                        );
                        let grad_active = grad.is_some();
                        let grad_refresh = grad.as_ref().is_some_and(|(_, ph)| {
                            renet_extented::phase_changed_enough(
                                si.last_gradient_phase,
                                *ph,
                                ctx.gs.extented.nameplate_gradient_animate_speed,
                            )
                        });
                        if name != si.player_name_text
                            || recreate_rect
                            || si.player_name_gradient != grad_active
                            || grad_refresh
                        {
                            let can_soft = si.optional_name_text_container_index.valid()
                                && name == si.player_name_text
                                && !recreate_rect
                                && si.player_name_gradient
                                && grad_active;
                            si.player_name_text = name.clone();
                            si.player_name_gradient = grad_active;
                            let w = text.text_width(gfx, 8.0, &name, None, -1.0, 0);

                            let mut cursor = TextCursor::default();
                            cursor.set_position(GVec2::new(
                                (width - w - 1.0)
                                    .min(width - score_width_max - image_size - 2.0 * split),
                                start_y + (t + 1) as f32 * 20.0 - 2.0,
                            ));
                            cursor.font_size = 8.0;
                            if let Some((splits, ph)) = grad {
                                cursor.color_splits = splits;
                                si.last_gradient_phase = ph;
                            } else {
                                si.last_gradient_phase = -1.0;
                            }
                            if can_soft {
                                text.recreate_text_container_soft(
                                    gfx,
                                    &mut si.optional_name_text_container_index,
                                    &mut cursor,
                                    &name,
                                    None,
                                );
                            } else {
                                text.recreate_text_container(
                                    gfx,
                                    &mut si.optional_name_text_container_index,
                                    &mut cursor,
                                    &name,
                                    None,
                                );
                            }
                        }

                        Self::render_score_text(text, gfx, &si.optional_name_text_container_index);

                        // draw tee of the flag holder
                        let mut tee_info = ctx.gs.clients[id].render_info.clone();
                        crate::gameclient::apply_identity_hide_tee(ctx, id as i32, &mut tee_info);
                        tee_info.size = score_single_box_height;

                        if let Some(rt) = rc.as_ref() {
                            rt.render_idle_tee_at_center(
                                gfx,
                                &render_config,
                                &tee_info,
                                GVec2::new(
                                    width - score_width_max - tee_info.size / 2.0 - split,
                                    start_y + (t as f32 * 20.0) + score_single_box_height / 2.0,
                                ),
                                EMOTE_NORMAL,
                                GVec2::new(1.0, 0.0),
                                1.0,
                            );
                        }
                    }
                }
                start_y += 8.0;
            }
        } else {
            let mut local = -1i32;
            let mut pos = [1i32, 2];
            let mut player_info: [Option<NetObjPlayerInfo>; 2] = [None, None];
            let by_score = &ctx.gs.snap.info_by_score;
            let local_client_id = ctx.gs.snap.local_client_id;
            let mut i = 0usize;
            let mut t = 0usize;
            while t < 2 && i < MAX_CLIENTS as usize && by_score[i].is_some() {
                let info = by_score[i].expect("info");
                if info.team != TEAM_SPECTATORS {
                    player_info[t] = Some(info);
                    if info.client_id == local_client_id {
                        local = t as i32;
                    }
                    t += 1;
                }
                i += 1;
            }
            // search local player info if not a spectator, nor within top2 scores
            if local == -1
                && ctx
                    .gs
                    .snap
                    .local_info
                    .is_some_and(|l| l.team != TEAM_SPECTATORS)
            {
                while i < MAX_CLIENTS as usize && by_score[i].is_some() {
                    let info = by_score[i].expect("info");
                    if info.team != TEAM_SPECTATORS {
                        pos[1] += 1;
                    }
                    if info.client_id == local_client_id {
                        player_info[1] = Some(info);
                        local = 1;
                        break;
                    }
                    i += 1;
                }
            }
            let mut score: [String; 2] = Default::default();
            for t in 0..2 {
                if let Some(info) = player_info[t] {
                    if ctx.client.is_sixup() && gi.game_flags & game7::GAMEFLAG_RACE != 0 {
                        score[t] =
                            str_time((info.score as i64).abs() / 10, TimeFormat::MinsCentisecs);
                    } else if ctx.gs.game_info.time_score {
                        let client_data = &ctx.gs.clients[info.client_id as usize];
                        if ctx.gs.received_ddnet_player_finish_times
                            && client_data.finish_time_seconds != finish_time::NOT_FINISHED_MILLIS
                        {
                            let time_millis = client_data.finish_time_seconds as i64 * 1000
                                + (client_data.finish_time_millis % 1000) as i64;
                            score[t] = str_time(time_millis / 10, TimeFormat::Hours);
                        } else if info.score != finish_time::NOT_FINISHED_TIMESCORE {
                            score[t] = str_time((info.score as i64).abs() * 100, TimeFormat::Hours);
                        } else {
                            score[t].clear();
                        }
                    } else {
                        score[t] = info.score.to_string();
                    }
                }
            }

            let recreate_scores = score[0] != self.score_info[0].score_text
                || score[1] != self.score_info[1].score_text
                || self.last_local_client_id != local_client_id;
            self.last_local_client_id = local_client_id;

            let mut recreate_rect = force_score_info_init;
            for t in 0..2 {
                if recreate_scores {
                    self.score_info[t].score_text_width =
                        text.text_width(gfx, 14.0, &score[t], None, -1.0, 0);
                    self.score_info[t].score_text = crate::util::str_copy(&score[t], 16);
                    recreate_rect = true;
                }

                if let Some(info) = player_info[t] {
                    let id = info.client_id;
                    if (0..MAX_CLIENTS).contains(&id) {
                        let name =
                            crate::gameclient::mask_identity_str(ctx, &ctx.gs.clients[id as usize].name);
                        if name != self.score_info[t].player_name_text {
                            recreate_rect = true;
                        }
                    }
                } else if !self.score_info[t].player_name_text.is_empty() {
                    recreate_rect = true;
                }

                let buf = format!("{}.", pos[t]);
                if buf != self.score_info[t].rank_text {
                    recreate_rect = true;
                }
            }

            let text_width10 = *self
                .widths
                .score10
                .get_or_insert_with(|| text.text_width(gfx, 14.0, "10", None, -1.0, 0));
            let score_width_max = self.score_info[0]
                .score_text_width
                .max(self.score_info[1].score_text_width)
                .max(text_width10);
            let split = 3.0;
            let image_size = 16.0;
            let pos_size = 16.0;

            for t in 0..2 {
                let si = &mut self.score_info[t];
                // draw box
                if recreate_rect {
                    gfx.delete_quad_container(&mut si.round_rect_quad_container_index);

                    if t as i32 == local {
                        gfx.set_color_rgba(1.0, 1.0, 1.0, 0.25);
                    } else {
                        gfx.set_color_rgba(0.0, 0.0, 0.0, 0.25);
                    }
                    si.round_rect_quad_container_index = gfx.create_rect_quad_container(
                        width - score_width_max - image_size - 2.0 * split - pos_size,
                        start_y + t as f32 * 20.0,
                        score_width_max + image_size + 2.0 * split + pos_size,
                        score_single_box_height,
                        5.0,
                        Corners::L,
                    );
                }
                gfx.texture_clear();
                gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
                if si.round_rect_quad_container_index != -1 {
                    gfx.render_quad_container(si.round_rect_quad_container_index, 0, -1, true);
                }

                if recreate_scores {
                    let mut cursor = TextCursor::default();
                    cursor.set_position(GVec2::new(
                        width - score_width_max + (score_width_max - si.score_text_width) - split,
                        start_y + t as f32 * 20.0 + (18.0 - 14.0) / 2.0,
                    ));
                    cursor.font_size = 14.0;
                    text.recreate_text_container(
                        gfx,
                        &mut si.text_score_container_index,
                        &mut cursor,
                        &score[t],
                        None,
                    );
                }
                // draw score
                Self::render_score_text(text, gfx, &si.text_score_container_index);

                if let Some(info) = player_info[t] {
                    // draw name
                    let id = info.client_id;
                    if (0..MAX_CLIENTS).contains(&id) {
                        let name =
                            crate::gameclient::mask_identity_str(ctx, &ctx.gs.clients[id as usize].name);
                        let grad =
                            crate::gameclient::gradient_splits_for_client(ctx, id, &name, false);
                        let grad_active = grad.is_some();
                        let grad_refresh = grad.as_ref().is_some_and(|(_, ph)| {
                            renet_extented::phase_changed_enough(
                                si.last_gradient_phase,
                                *ph,
                                ctx.gs.extented.nameplate_gradient_animate_speed,
                            )
                        });
                        if recreate_rect || si.player_name_gradient != grad_active || grad_refresh {
                            let can_soft = si.optional_name_text_container_index.valid()
                                && name == si.player_name_text
                                && !recreate_rect
                                && si.player_name_gradient
                                && grad_active;
                            si.player_name_text = name.clone();
                            si.player_name_gradient = grad_active;

                            let mut cursor = TextCursor::default();
                            let w = text.text_width(gfx, 8.0, &name, None, -1.0, 0);
                            cursor.set_position(GVec2::new(
                                (width - w - 1.0).min(
                                    width - score_width_max - image_size - 2.0 * split - pos_size,
                                ),
                                start_y + (t + 1) as f32 * 20.0 - 2.0,
                            ));
                            cursor.font_size = 8.0;
                            if let Some((splits, ph)) = grad {
                                cursor.color_splits = splits;
                                si.last_gradient_phase = ph;
                            } else {
                                si.last_gradient_phase = -1.0;
                            }
                            if can_soft {
                                text.recreate_text_container_soft(
                                    gfx,
                                    &mut si.optional_name_text_container_index,
                                    &mut cursor,
                                    &name,
                                    None,
                                );
                            } else {
                                text.recreate_text_container(
                                    gfx,
                                    &mut si.optional_name_text_container_index,
                                    &mut cursor,
                                    &name,
                                    None,
                                );
                            }
                        }

                        Self::render_score_text(text, gfx, &si.optional_name_text_container_index);

                        // draw tee
                        let mut tee_info = ctx.gs.clients[id as usize].render_info.clone();
                        crate::gameclient::apply_identity_hide_tee(ctx, id, &mut tee_info);
                        tee_info.size = score_single_box_height;

                        if let Some(rt) = rc.as_ref() {
                            rt.render_idle_tee_at_center(
                                gfx,
                                &render_config,
                                &tee_info,
                                GVec2::new(
                                    width - score_width_max - tee_info.size / 2.0 - split,
                                    start_y + (t as f32 * 20.0) + score_single_box_height / 2.0,
                                ),
                                EMOTE_NORMAL,
                                GVec2::new(1.0, 0.0),
                                1.0,
                            );
                        }
                    }
                } else {
                    si.player_name_text.clear();
                }

                // draw position
                let buf = format!("{}.", pos[t]);
                if recreate_rect {
                    si.rank_text = buf.clone();

                    let mut cursor = TextCursor::default();
                    cursor.set_position(GVec2::new(
                        width - score_width_max - image_size - split - pos_size,
                        start_y + t as f32 * 20.0 + (18.0 - 10.0) / 2.0,
                    ));
                    cursor.font_size = 10.0;
                    text.recreate_text_container(
                        gfx,
                        &mut si.text_rank_container_index,
                        &mut cursor,
                        &buf,
                        None,
                    );
                }
                Self::render_score_text(text, gfx, &si.text_rank_container_index);

                start_y += 8.0;
            }
        }
    }

    /// `RenderWarmupTimer`.
    fn render_warmup_timer(&self, ctx: &Ctx<'_>, gfx: &mut Graphics, text: &mut TextRender) {
        let gi = ctx.gs.snap.game_info_obj.expect("game info");
        if gi.warmup_timer <= 0 || (gi.game_state_flags & GAMESTATEFLAG_RACETIME) != 0 {
            return;
        }

        let font_size = 20.0;
        let title = localize("Warmup");
        let x = 150.0 * gfx.screen_aspect()
            - text.text_width(gfx, font_size, &title, None, -1.0, 0) / 2.0;
        text.text(gfx, x, 50.0, font_size, &title, -1.0);

        let speed = ctx.client.game_tick_speed();
        let seconds = gi.warmup_timer / speed;
        let warmup_time;
        let text_width;
        if seconds < 5 {
            warmup_time = format!("{}.{}", seconds, (gi.warmup_timer * 10 / speed) % 10);
            // Calculate width with fixed string to avoid slight changes when using aWarmupTime
            text_width = text.text_width(gfx, font_size, "0.0", None, -1.0, 0);
        } else {
            warmup_time = seconds.to_string();
            text_width = text.text_width(gfx, font_size, &warmup_time, None, -1.0, 0);
        }
        let x = 150.0 * gfx.screen_aspect() - text_width / 2.0;
        text.text(gfx, x, 75.0, font_size, &warmup_time, -1.0);
    }

    /// `RenderTextInfo`.
    fn render_text_info(&mut self, ctx: &Ctx<'_>, gfx: &mut Graphics, text: &mut TextRender) {
        let cfg = ctx.config();
        let mut show_fps = cfg.cl_showfps;
        if renet_video::is_current() {
            show_fps = 0;
        }
        if show_fps != 0 {
            let frames_per_second = (1.0 / ctx.client.frame_time_average()).round() as i32;
            let buf = frames_per_second.to_string();

            let widths = *self.widths.fps.get_or_insert_with(|| {
                [
                    text.text_width(gfx, 12.0, "0", None, -1.0, 0),
                    text.text_width(gfx, 12.0, "00", None, -1.0, 0),
                    text.text_width(gfx, 12.0, "000", None, -1.0, 0),
                    text.text_width(gfx, 12.0, "0000", None, -1.0, 0),
                    text.text_width(gfx, 12.0, "00000", None, -1.0, 0),
                ]
            });

            let digit_index = get_digits_index(frames_per_second, 4);

            let mut cursor = TextCursor::default();
            cursor.set_position(GVec2::new(self.width - 10.0 - widths[digit_index], 5.0));
            cursor.font_size = 12.0;
            let old_flags = text.render_flags();
            text.set_render_flags(old_flags | TEXT_RENDER_FLAG_ONE_TIME_USE);
            if self.fps_text_container_index.valid() {
                text.recreate_text_container_soft(
                    gfx,
                    &mut self.fps_text_container_index,
                    &mut cursor,
                    &buf,
                    None,
                );
            } else {
                text.create_text_container(
                    gfx,
                    &mut self.fps_text_container_index,
                    &mut cursor,
                    "0",
                    None,
                );
            }
            text.set_render_flags(old_flags);
            if self.fps_text_container_index.valid() {
                text.render_text_container(
                    gfx,
                    &self.fps_text_container_index,
                    DEFAULT_TEXT_COLOR,
                    DEFAULT_TEXT_OUTLINE_COLOR,
                );
            }
        }
        if cfg.cl_showpred != 0 && ctx.client.state() != ClientState::DemoPlayback {
            let buf = ctx.client.get_prediction_time().to_string();
            let x = self.width - 10.0 - text.text_width(gfx, 12.0, &buf, None, -1.0, 0);
            text.text(
                gfx,
                x,
                if show_fps != 0 { 20.0 } else { 5.0 },
                12.0,
                &buf,
                -1.0,
            );
        }
    }

    /// `RenderConnectionWarning`.
    fn render_connection_warning(&self, ctx: &Ctx<'_>, gfx: &mut Graphics, text: &mut TextRender) {
        if ctx.client.connection_problems() {
            let t = localize("Connection Problems…");
            let w = text.text_width(gfx, 24.0, &t, None, -1.0, 0);
            let x = 150.0 * gfx.screen_aspect() - w / 2.0;
            text.text(gfx, x, 50.0, 24.0, &t, -1.0);
        }
    }

    /// `RenderTeambalanceWarning`.
    fn render_teambalance_warning(&self, ctx: &Ctx<'_>, gfx: &mut Graphics, text: &mut TextRender) {
        // render prompt about team-balance
        let flash = renet_net::time::time_get() / (renet_net::time::time_freq() / 2) % 2 == 0;
        if is_team_play(ctx.gs) {
            let team_diff = ctx.gs.snap.team_size[TEAM_RED as usize]
                - ctx.gs.snap.team_size[TEAM_BLUE as usize];
            if ctx.config().cl_warning_teambalance != 0 && (team_diff >= 2 || team_diff <= -2) {
                let t = localize("Please balance teams!");
                if flash {
                    text.set_text_color(rgba(1.0, 1.0, 0.5, 1.0));
                } else {
                    text.set_text_color(rgba(0.7, 0.7, 0.2, 1.0));
                }
                text.text(gfx, 5.0, 50.0, 6.0, &t, -1.0);
                text.set_text_color(DEFAULT_TEXT_COLOR);
            }
        }
    }

    /// `RenderCursor`.
    fn render_cursor(&self, ctx: &mut Ctx<'_>) {
        let mut alpha = 1.0;

        let center = ctx.comps.camera().center;
        let zoom = ctx.comps.camera().zoom;
        let dummy = ctx.dummy();
        let target_pos_local = ctx.comps.controls().target_pos[dummy];
        let gfx_rc = ctx.media.graphics.clone();
        let mut gfx = gfx_rc.borrow_mut();
        let aspect = gfx.screen_aspect();
        let screen_rect = renet_graphics::screen::map_screen_to_world(
            center.x, center.y, 100.0, 100.0, 100.0, 0.0, 0.0, aspect, 1.0,
        );
        gfx.map_screen(screen_rect);

        let cur_weapon;
        let target_pos;
        if ctx.client.state() != ClientState::DemoPlayback
            && ctx.gs.snap.local_character_id.is_some()
        {
            // Render local cursor
            cur_weapon = 0.max(
                ctx.gs.clients[ctx.gs.snap.local_client_id as usize]
                    .predicted
                    .active_weapon,
            );
            target_pos = target_pos_local;
        } else {
            // Render spec cursor
            if ctx.config().cl_spec_cursor == 0 || !ctx.gs.cursor_info.is_available() {
                return;
            }

            let render_spec_cursor = (ctx.gs.snap.spec_info.active
                && ctx.gs.snap.spec_info.spectator_id != SPEC_FREEVIEW)
                || ctx.client.state() == ClientState::DemoPlayback;

            if !render_spec_cursor {
                return;
            }

            // Calculate factor to keep cursor on screen
            let half_size = center - Vec2::new(screen_rect.top_left.x, screen_rect.top_left.y);
            let screen_pos = (ctx.gs.cursor_info.world_target() - center) / zoom;
            let clamp_factor = 1.0f32
                .max((screen_pos.x / half_size.x).abs())
                .max((screen_pos.y / half_size.y).abs());

            cur_weapon = 0.max(ctx.gs.cursor_info.weapon() % NUM_WEAPONS);
            target_pos = screen_pos / clamp_factor + center;
            if clamp_factor != 1.0 {
                alpha /= 2.0;
            }
        }

        gfx.set_color_rgba(1.0, 1.0, 1.0, alpha);
        gfx.texture_set(ctx.gs.game_skin.sprite_weapon_cursors[cur_weapon as usize]);
        gfx.render_quad_container_as_sprite(
            self.hud_quad_container_index,
            self.cursor_offset[cur_weapon as usize],
            target_pos.x,
            target_pos.y,
            1.0,
            1.0,
        );
    }

    /// `PrepareAmmoHealthAndArmorQuads`.
    fn prepare_ammo_health_and_armor_quads(&mut self, gfx: &mut Graphics) {
        let x = 5.0;
        let y = 5.0;
        let idx = self.hud_quad_container_index;
        let row = |dx: f32, dy: f32, s: f32| -> Vec<QuadItem> {
            (0..10)
                .map(|n| QuadItem::new(dx + x + n as f32 * 12.0, y + dy, s, s))
                .collect()
        };

        // ammo of the different weapons
        for i in 0..NUM_W {
            // 0.6
            self.ammo_offset[i] = gfx.quad_container_add_quads(idx, &row(0.0, 0.0, 10.0));

            // 0.7
            if i as i32 == WEAPON_GRENADE {
                // special case for 0.7 grenade
                gfx.quad_container_add_quads(idx, &row(1.0, 0.0, 10.0));
            } else {
                gfx.quad_container_add_quads(idx, &row(0.0, 0.0, 12.0));
            }
        }

        // health
        self.health_offset = gfx.quad_container_add_quads(idx, &row(0.0, 0.0, 10.0));
        // 0.7
        gfx.quad_container_add_quads(idx, &row(0.0, 0.0, 12.0));

        // empty health
        self.empty_health_offset = gfx.quad_container_add_quads(idx, &row(0.0, 0.0, 10.0));
        // 0.7
        gfx.quad_container_add_quads(idx, &row(0.0, 0.0, 12.0));

        // armor meter
        self.armor_offset = gfx.quad_container_add_quads(idx, &row(0.0, 12.0, 10.0));
        // 0.7
        gfx.quad_container_add_quads(idx, &row(0.0, 12.0, 12.0));

        // empty armor meter
        self.empty_armor_offset = gfx.quad_container_add_quads(idx, &row(0.0, 12.0, 10.0));
        // 0.7
        gfx.quad_container_add_quads(idx, &row(0.0, 12.0, 12.0));
    }

    /// `RenderAmmoHealthAndArmor`.
    fn render_ammo_health_and_armor(
        &self,
        ctx: &Ctx<'_>,
        gfx: &mut Graphics,
        character: Option<&NetObjCharacter>,
    ) {
        let Some(ch) = character else { return };

        let is_sixup_game_skin = ctx.gs.game_skin.is_sixup();
        let quad_offset_sixup = if is_sixup_game_skin { 10 } else { 0 };
        let info = &ctx.gs.game_info;
        let idx = self.hud_quad_container_index;

        if info.hud_ammo {
            // ammo display
            let ammo_offset_y = if info.hud_health_armor { 24.0 } else { 0.0 };
            let cur_weapon = ch.weapon % NUM_WEAPONS;
            // 0.7 only
            if cur_weapon == WEAPON_NINJA {
                if !info.hud_ddrace && ctx.client.is_sixup() {
                    let max = DATA.weapons.ninja.duration * ctx.client.game_tick_speed() / 1000;
                    let ninja_progress = (ch.ammo_count - ctx.client.game_tick(ctx.dummy()))
                        .clamp(0, max) as f32
                        / max as f32;
                    self.render_ninja_bar_pos(
                        ctx,
                        gfx,
                        5.0 + 10.0 * 12.0,
                        5.0,
                        6.0,
                        24.0,
                        ninja_progress,
                        1.0,
                    );
                }
            } else if cur_weapon >= 0
                && ctx.gs.game_skin.sprite_weapon_projectiles[cur_weapon as usize].is_valid()
            {
                gfx.texture_set(ctx.gs.game_skin.sprite_weapon_projectiles[cur_weapon as usize]);
                if ammo_offset_y > 0.0 {
                    gfx.render_quad_container_ex(
                        idx,
                        self.ammo_offset[cur_weapon as usize] + quad_offset_sixup,
                        ch.ammo_count.clamp(0, 10),
                        0.0,
                        ammo_offset_y,
                        1.0,
                        1.0,
                    );
                } else {
                    gfx.render_quad_container(
                        idx,
                        self.ammo_offset[cur_weapon as usize] + quad_offset_sixup,
                        ch.ammo_count.clamp(0, 10),
                        true,
                    );
                }
            }
        }

        if info.hud_health_armor {
            let skin = &ctx.gs.game_skin;
            // health display
            let display_health = ch.health.min(10);
            gfx.texture_set(skin.sprite_health_full);
            gfx.render_quad_container(
                idx,
                self.health_offset + quad_offset_sixup,
                display_health,
                true,
            );
            gfx.texture_set(skin.sprite_health_empty);
            gfx.render_quad_container(
                idx,
                self.empty_health_offset + quad_offset_sixup + display_health,
                10 - display_health,
                true,
            );

            // armor display
            let display_armor = ch.armor.min(10);
            gfx.texture_set(skin.sprite_armor_full);
            gfx.render_quad_container(
                idx,
                self.armor_offset + quad_offset_sixup,
                display_armor,
                true,
            );
            gfx.texture_set(skin.sprite_armor_empty);
            gfx.render_quad_container(
                idx,
                self.armor_offset + quad_offset_sixup + display_armor,
                10 - display_armor,
                true,
            );
        }
    }

    /// `PreparePlayerStateQuads`.
    fn prepare_player_state_quads(&mut self, gfx: &mut Graphics) {
        let x = 5.0;
        let y = 5.0 + 24.0;
        let idx = self.hud_quad_container_index;
        let row: Vec<QuadItem> = (0..10)
            .map(|i| QuadItem::new(x + i as f32 * 12.0, y, 12.0, 12.0))
            .collect();

        // Quads for displaying the available and used jumps
        self.airjump_offset = gfx.quad_container_add_quads(idx, &row);
        self.airjump_empty_offset = gfx.quad_container_add_quads(idx, &row);

        // Quads for displaying weapons
        for weapon in 0..NUM_W {
            let weapon_spec = &DATA.weapons.id[weapon];
            let scale = Graphics::sprite_scale_of(weapon_spec.sprite_body);
            const HUD_WEAPON_SCALE: f32 = 0.25;
            let width = weapon_spec.visual_size as f32 * scale.x * HUD_WEAPON_SCALE;
            let height = weapon_spec.visual_size as f32 * scale.y * HUD_WEAPON_SCALE;
            self.weapon_offset[weapon] = gfx.quad_container_add_sprite_wh(idx, width, height);
        }

        let add =
            |gfx: &mut Graphics| gfx.quad_container_add_sprite_rect(idx, 0.0, 0.0, 12.0, 12.0);
        // Quads for displaying capabilities
        self.endless_jump_offset = add(gfx);
        self.endless_hook_offset = add(gfx);
        self.jetpack_offset = add(gfx);
        self.teleport_grenade_offset = add(gfx);
        self.teleport_gun_offset = add(gfx);
        self.teleport_laser_offset = add(gfx);

        // Quads for displaying prohibited capabilities
        self.solo_offset = add(gfx);
        self.collision_disabled_offset = add(gfx);
        self.hook_hit_disabled_offset = add(gfx);
        self.hammer_hit_disabled_offset = add(gfx);
        self.gun_hit_disabled_offset = add(gfx);
        self.shotgun_hit_disabled_offset = add(gfx);
        self.grenade_hit_disabled_offset = add(gfx);
        self.laser_hit_disabled_offset = add(gfx);

        // Quads for displaying freeze status
        self.deep_frozen_offset = add(gfx);
        self.live_frozen_offset = add(gfx);

        // Quads for displaying dummy actions
        self.dummy_hammer_offset = add(gfx);
        self.dummy_copy_offset = add(gfx);

        // Quads for displaying team modes
        self.practice_mode_offset = add(gfx);
        self.lock_mode_offset = add(gfx);
        self.team0_mode_offset = add(gfx);
    }

    /// `RenderPlayerState`.
    fn render_player_state(&mut self, ctx: &Ctx<'_>, gfx: &mut Graphics, client_id: i32) {
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
        let cfg = ctx.config();
        let ci = client_id as usize;
        let idx = self.hud_quad_container_index;
        let hud = &ctx.gs.hud_skin;
        let info = &ctx.gs.game_info;
        let snap_char = &ctx.gs.snap.characters[ci];

        // pCharacter contains the predicted character for local players or the last snap for players who are spectated
        let character = &ctx.gs.clients[ci].predicted;
        let player = &ctx.gs.clients[ci].render_cur;
        let mut total_jumps_to_display = 0;
        if cfg.cl_showhud_jumps_indicator != 0 {
            let available_jumps_to_display;
            if snap_char.has_extended_display_info {
                let grounded = ctx
                    .gs
                    .collision
                    .is_on_ground(char_pos(player), PHYSICAL_SIZE);
                let mut used_jumps = character.jumped_total;
                if character.jumps > 1 {
                    used_jumps += (!grounded) as i32;
                } else if character.jumps == 1 {
                    // If the player has only one jump, each jump is the last one
                    used_jumps = player.character_core.jumped & 2;
                } else if character.jumps == -1 {
                    // The player has only one ground jump
                    used_jumps = (!grounded) as i32;
                }

                if character.endless_jump && used_jumps >= character.jumps.abs() {
                    used_jumps = character.jumps.abs() - 1;
                }

                let mut unused_jumps = character.jumps.abs() - used_jumps;
                if (player.character_core.jumped & 2) == 0 && unused_jumps <= 0 {
                    // In some edge cases when the player just got another number of jumps, UnusedJumps is not correct
                    unused_jumps = 1;
                }
                total_jumps_to_display = character.jumps.abs().clamp(0, 10);
                available_jumps_to_display = unused_jumps.clamp(0, total_jumps_to_display);
            } else {
                total_jumps_to_display = snap_char.extended_data.jumps.abs().clamp(0, 10);
                available_jumps_to_display = total_jumps_to_display;
            }

            // render available and used jumps
            let jumps_offset_y = (if info.hud_health_armor && cfg.cl_showhud_healthammo != 0 {
                24
            } else {
                0
            }) + (if info.hud_ammo && cfg.cl_showhud_healthammo != 0 {
                12
            } else {
                0
            });
            if jumps_offset_y > 0 {
                gfx.texture_set(hud.sprite_hud_airjump);
                gfx.render_quad_container_ex(
                    idx,
                    self.airjump_offset,
                    available_jumps_to_display,
                    0.0,
                    jumps_offset_y as f32,
                    1.0,
                    1.0,
                );
                gfx.texture_set(hud.sprite_hud_airjump_empty);
                gfx.render_quad_container_ex(
                    idx,
                    self.airjump_empty_offset + available_jumps_to_display,
                    total_jumps_to_display - available_jumps_to_display,
                    0.0,
                    jumps_offset_y as f32,
                    1.0,
                    1.0,
                );
            } else {
                gfx.texture_set(hud.sprite_hud_airjump);
                gfx.render_quad_container(
                    idx,
                    self.airjump_offset,
                    available_jumps_to_display,
                    true,
                );
                gfx.texture_set(hud.sprite_hud_airjump_empty);
                gfx.render_quad_container(
                    idx,
                    self.airjump_empty_offset + available_jumps_to_display,
                    total_jumps_to_display - available_jumps_to_display,
                    true,
                );
            }
        }

        let mut x = 5.0 + 12.0;
        let mut y = 5.0
            + 12.0
            + (if info.hud_health_armor && cfg.cl_showhud_healthammo != 0 {
                24.0
            } else {
                0.0
            })
            + (if info.hud_ammo && cfg.cl_showhud_healthammo != 0 {
                12.0
            } else {
                0.0
            });

        // render weapons
        {
            const WEAPON_WIDTH: [f32; NUM_W] = [16.0, 12.0, 12.0, 12.0, 12.0, 12.0];
            const WEAPON_INITIAL_OFFSET: [f32; NUM_W] = [-3.0, -4.0, -1.0, -1.0, -2.0, -4.0];
            let comparison_weapon = if ctx.gs.extented.gores_mode != 0
                && ctx.client.state() == ClientState::Online
                && !ctx.gs.snap.spec_info.active
                && client_id == ctx.gs.snap.local_client_id
                && client_id == ctx.gs.local_ids[ctx.dummy()]
            {
                ctx.comps.controls.as_ref().expect("controls is busy").gores[ctx.dummy()]
                    .hud_weapon(player.weapon, ctx.gs.extented.gores_hud_hammer != 0)
            } else {
                player.weapon
            };
            let mut targets = [renet_extented::HudWeaponTarget::default(); NUM_W];
            let mut initial_offset_added = false;
            for weapon in 0..NUM_W {
                if !character.weapons[weapon].got {
                    continue;
                }
                if !initial_offset_added {
                    x += WEAPON_INITIAL_OFFSET[weapon];
                    initial_offset_added = true;
                }
                targets[weapon] = renet_extented::HudWeaponTarget {
                    held: true,
                    pos_x: x,
                };
                x += WEAPON_WIDTH[weapon];
            }
            let anim_mode = ctx.gs.extented.hud_weapon_anim;
            self.ext_weapon_bar_anim.update(
                client_id,
                comparison_weapon,
                &targets,
                anim_mode,
                ctx.client.render_frame_time(),
            );
            let anim_enabled = anim_mode != renet_extented::HUD_WEAPON_ANIM_OFF;
            let active_weapon = self.ext_weapon_bar_anim.active_weapon();
            gfx.quads_set_rotation(PI * 7.0 / 4.0);
            for weapon in 0..NUM_W {
                if weapon as i32 != active_weapon {
                    draw_hud_weapon_slot(
                        gfx,
                        idx,
                        self.weapon_offset[weapon],
                        ctx.gs.game_skin.sprite_pickup_weapons[weapon],
                        self.ext_weapon_bar_anim.slot(weapon),
                        y,
                        anim_enabled,
                    );
                }
            }
            if active_weapon >= 0 {
                let w = active_weapon as usize;
                draw_hud_weapon_slot(
                    gfx,
                    idx,
                    self.weapon_offset[w],
                    ctx.gs.game_skin.sprite_pickup_weapons[w],
                    self.ext_weapon_bar_anim.slot(w),
                    y,
                    anim_enabled,
                );
            }
            gfx.quads_set_rotation(0.0);
            gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
            if character.weapons[WEAPON_NINJA as usize].got {
                let speed = ctx.client.game_tick_speed();
                let max = DATA.weapons.ninja.duration * speed / 1000;
                let ninja_progress = (character.ninja.activation_tick
                    + DATA.weapons.ninja.duration * speed / 1000
                    - ctx.client.game_tick(ctx.dummy()))
                .clamp(0, max) as f32
                    / max as f32;
                if ninja_progress > 0.0 && snap_char.has_extended_display_info {
                    self.render_ninja_bar_pos(
                        ctx,
                        gfx,
                        x,
                        y - 12.0,
                        6.0,
                        24.0,
                        ninja_progress,
                        1.0,
                    );
                }
            }
        }

        let sprite = |gfx: &mut Graphics, tex, offset: i32, x: f32, y: f32| {
            gfx.texture_set(tex);
            gfx.render_quad_container_as_sprite(idx, offset, x, y, 1.0, 1.0);
        };
        let weapons = &character.weapons;

        // render capabilities
        x = 5.0;
        y += 12.0;
        if total_jumps_to_display > 0 {
            y += 12.0;
        }
        let mut has_capabilities = false;
        if character.endless_jump {
            has_capabilities = true;
            sprite(
                gfx,
                hud.sprite_hud_endless_jump,
                self.endless_jump_offset,
                x,
                y,
            );
            x += 12.0;
        }
        if character.endless_hook {
            has_capabilities = true;
            sprite(
                gfx,
                hud.sprite_hud_endless_hook,
                self.endless_hook_offset,
                x,
                y,
            );
            x += 12.0;
        }
        if character.jetpack {
            has_capabilities = true;
            sprite(gfx, hud.sprite_hud_jetpack, self.jetpack_offset, x, y);
            x += 12.0;
        }
        if character.has_telegun_gun && weapons[WEAPON_GUN as usize].got {
            has_capabilities = true;
            sprite(
                gfx,
                hud.sprite_hud_teleport_gun,
                self.teleport_gun_offset,
                x,
                y,
            );
            x += 12.0;
        }
        if character.has_telegun_grenade && weapons[WEAPON_GRENADE as usize].got {
            has_capabilities = true;
            sprite(
                gfx,
                hud.sprite_hud_teleport_grenade,
                self.teleport_grenade_offset,
                x,
                y,
            );
            x += 12.0;
        }
        if character.has_telegun_laser && weapons[WEAPON_LASER as usize].got {
            has_capabilities = true;
            sprite(
                gfx,
                hud.sprite_hud_teleport_laser,
                self.teleport_laser_offset,
                x,
                y,
            );
        }

        // render prohibited capabilities
        x = 5.0;
        if has_capabilities {
            y += 12.0;
        }
        let mut has_prohibited_capabilities = false;
        if character.solo {
            has_prohibited_capabilities = true;
            sprite(gfx, hud.sprite_hud_solo, self.solo_offset, x, y);
            x += 12.0;
        }
        if character.collision_disabled {
            has_prohibited_capabilities = true;
            sprite(
                gfx,
                hud.sprite_hud_collision_disabled,
                self.collision_disabled_offset,
                x,
                y,
            );
            x += 12.0;
        }
        if character.hook_hit_disabled {
            has_prohibited_capabilities = true;
            sprite(
                gfx,
                hud.sprite_hud_hook_hit_disabled,
                self.hook_hit_disabled_offset,
                x,
                y,
            );
            x += 12.0;
        }
        if character.hammer_hit_disabled {
            has_prohibited_capabilities = true;
            sprite(
                gfx,
                hud.sprite_hud_hammer_hit_disabled,
                self.hammer_hit_disabled_offset,
                x,
                y,
            );
            x += 12.0;
        }
        if character.grenade_hit_disabled
            && character.has_telegun_gun
            && weapons[WEAPON_GUN as usize].got
        {
            has_prohibited_capabilities = true;
            sprite(
                gfx,
                hud.sprite_hud_gun_hit_disabled,
                self.laser_hit_disabled_offset,
                x,
                y,
            );
            x += 12.0;
        }
        if character.shotgun_hit_disabled && weapons[WEAPON_SHOTGUN as usize].got {
            has_prohibited_capabilities = true;
            sprite(
                gfx,
                hud.sprite_hud_shotgun_hit_disabled,
                self.shotgun_hit_disabled_offset,
                x,
                y,
            );
            x += 12.0;
        }
        if character.grenade_hit_disabled && weapons[WEAPON_GRENADE as usize].got {
            has_prohibited_capabilities = true;
            sprite(
                gfx,
                hud.sprite_hud_grenade_hit_disabled,
                self.grenade_hit_disabled_offset,
                x,
                y,
            );
            x += 12.0;
        }
        if character.laser_hit_disabled && weapons[WEAPON_LASER as usize].got {
            has_prohibited_capabilities = true;
            sprite(
                gfx,
                hud.sprite_hud_laser_hit_disabled,
                self.laser_hit_disabled_offset,
                x,
                y,
            );
        }

        // render dummy actions and freeze state
        x = 5.0;
        if has_prohibited_capabilities {
            y += 12.0;
        }
        let ext_flags = snap_char.extended_data.flags;
        if snap_char.has_extended_display_info && ext_flags & CHARACTERFLAG_LOCK_MODE != 0 {
            sprite(gfx, hud.sprite_hud_lock_mode, self.lock_mode_offset, x, y);
            x += 12.0;
        }
        if snap_char.has_extended_display_info && ext_flags & CHARACTERFLAG_PRACTICE_MODE != 0 {
            sprite(
                gfx,
                hud.sprite_hud_practice_mode,
                self.practice_mode_offset,
                x,
                y,
            );
            x += 12.0;
        }
        if snap_char.has_extended_display_info && ext_flags & CHARACTERFLAG_TEAM0_MODE != 0 {
            sprite(gfx, hud.sprite_hud_team0_mode, self.team0_mode_offset, x, y);
            x += 12.0;
        }
        if character.deep_frozen {
            sprite(
                gfx,
                hud.sprite_hud_deep_frozen,
                self.deep_frozen_offset,
                x,
                y,
            );
            x += 12.0;
        }
        if character.live_frozen {
            sprite(
                gfx,
                hud.sprite_hud_live_frozen,
                self.live_frozen_offset,
                x,
                y,
            );
        }
    }

    /// `RenderNinjaBarPos`.
    #[allow(clippy::too_many_arguments)]
    pub fn render_ninja_bar_pos(
        &self,
        ctx: &Ctx<'_>,
        gfx: &mut Graphics,
        x: f32,
        mut y: f32,
        width: f32,
        height: f32,
        progress: f32,
        alpha: f32,
    ) {
        let progress = progress.clamp(0.0, 1.0);
        let hud = &ctx.gs.hud_skin;

        // what percentage of the end pieces is used for the progress indicator and how much is the rest
        // half of the ends are used for the progress display
        let rest_pct = 0.5f32;
        let prog_pct = 0.5f32;

        let end_height = width; // to keep the correct scale - the width of the sprite is as long as the height
        let bar_width = width;
        let whole_bar_height = height;
        let middle_bar_height = whole_bar_height - (end_height * 2.0);
        let end_progress_height = end_height * prog_pct;
        let end_rest_height = end_height * rest_pct;
        let progress_bar_height = whole_bar_height - (end_progress_height * 2.0);
        let end_progress_proportion = end_progress_height / progress_bar_height;
        let middle_progress_proportion = middle_bar_height / progress_bar_height;

        let draw = |gfx: &mut Graphics, tex, s: [f32; 8], q: QuadItem| {
            gfx.texture_set(tex);
            gfx.quads_begin();
            gfx.set_color_rgba(1.0, 1.0, 1.0, alpha);
            gfx.quads_set_subset_free(s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7], -1);
            gfx.quads_draw_tl(&[q]);
            gfx.quads_end();
        };

        // beginning piece
        let mut beginning_piece_progress = 1.0;
        if progress <= 1.0 {
            if progress <= (end_progress_proportion + middle_progress_proportion) {
                beginning_piece_progress = 0.0;
            } else {
                beginning_piece_progress =
                    (progress - end_progress_proportion - middle_progress_proportion)
                        / end_progress_proportion;
            }
        }
        // empty
        gfx.wrap_clamp();
        // Subset: btm_r, top_r, top_m, btm_m | it is mirrored on the horizontal axe and rotated 90 degrees counterclockwise
        let m = prog_pct - prog_pct * (1.0 - beginning_piece_progress);
        draw(
            gfx,
            hud.sprite_hud_ninja_bar_empty_right,
            [1.0, 1.0, 1.0, 0.0, m, 0.0, m, 1.0],
            QuadItem::new(
                x,
                y,
                bar_width,
                end_rest_height + end_progress_height * (1.0 - beginning_piece_progress),
            ),
        );
        // full
        if beginning_piece_progress > 0.0 {
            // Subset: btm_m, top_m, top_r, btm_r | it is rotated 90 degrees clockwise
            let m = rest_pct + prog_pct * (1.0 - beginning_piece_progress);
            draw(
                gfx,
                hud.sprite_hud_ninja_bar_full_left,
                [m, 1.0, m, 0.0, 1.0, 0.0, 1.0, 1.0],
                QuadItem::new(
                    x,
                    y + (end_rest_height + end_progress_height * (1.0 - beginning_piece_progress)),
                    bar_width,
                    end_progress_height * beginning_piece_progress,
                ),
            );
        }

        // middle piece
        y += end_height;

        let mut middle_piece_progress = 1.0;
        if progress <= end_progress_proportion + middle_progress_proportion {
            if progress <= end_progress_proportion {
                middle_piece_progress = 0.0;
            } else {
                middle_piece_progress =
                    (progress - end_progress_proportion) / middle_progress_proportion;
            }
        }

        let full_middle_bar_height = middle_bar_height * middle_piece_progress;
        let empty_middle_bar_height = middle_bar_height - full_middle_bar_height;

        // empty ninja bar
        if empty_middle_bar_height > 0.0 {
            // select the middle portion of the sprite so we don't get edge bleeding
            let s = if empty_middle_bar_height <= end_height {
                // prevent pixel puree, select only a small slice
                // Subset: btm_r, top_r, top_m, btm_m | it is mirrored on the horizontal axe and rotated 90 degrees counterclockwise
                let m = 1.0 - (empty_middle_bar_height / end_height);
                [1.0, 1.0, 1.0, 0.0, m, 0.0, m, 1.0]
            } else {
                // Subset: btm_r, top_r, top_l, btm_l | it is mirrored on the horizontal axe and rotated 90 degrees counterclockwise
                [1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]
            };
            draw(
                gfx,
                hud.sprite_hud_ninja_bar_empty,
                s,
                QuadItem::new(x, y, bar_width, empty_middle_bar_height),
            );
        }

        // full ninja bar
        // select the middle portion of the sprite so we don't get edge bleeding
        let s = if full_middle_bar_height <= end_height {
            // prevent pixel puree, select only a small slice
            // Subset: btm_m, top_m, top_r, btm_r | it is rotated 90 degrees clockwise
            let m = 1.0 - (full_middle_bar_height / end_height);
            [m, 1.0, m, 0.0, 1.0, 0.0, 1.0, 1.0]
        } else {
            // Subset: btm_l, top_l, top_r, btm_r | it is rotated 90 degrees clockwise
            [0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0]
        };
        draw(
            gfx,
            hud.sprite_hud_ninja_bar_full,
            s,
            QuadItem::new(
                x,
                y + empty_middle_bar_height,
                bar_width,
                full_middle_bar_height,
            ),
        );

        // ending piece
        y += middle_bar_height;
        let mut ending_piece_progress = 1.0;
        if progress <= end_progress_proportion {
            ending_piece_progress = progress / end_progress_proportion;
        }
        // empty
        if ending_piece_progress < 1.0 {
            // Subset: btm_l, top_l, top_m, btm_m | it is rotated 90 degrees clockwise
            let m = prog_pct - prog_pct * ending_piece_progress;
            draw(
                gfx,
                hud.sprite_hud_ninja_bar_empty_right,
                [0.0, 1.0, 0.0, 0.0, m, 0.0, m, 1.0],
                QuadItem::new(
                    x,
                    y,
                    bar_width,
                    end_progress_height * (1.0 - ending_piece_progress),
                ),
            );
        }
        // full
        // Subset: btm_m, top_m, top_l, btm_l | it is mirrored on the horizontal axe and rotated 90 degrees counterclockwise
        let m = rest_pct + prog_pct * ending_piece_progress;
        draw(
            gfx,
            hud.sprite_hud_ninja_bar_full_left,
            [m, 1.0, m, 0.0, 0.0, 0.0, 0.0, 1.0],
            QuadItem::new(
                x,
                y + (end_progress_height * (1.0 - ending_piece_progress)),
                bar_width,
                end_rest_height + end_progress_height * ending_piece_progress,
            ),
        );

        gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
        gfx.wrap_normal();
    }

    /// `RenderSpectatorCount`.
    fn render_spectator_count(&mut self, ctx: &Ctx<'_>, gfx: &mut Graphics, text: &mut TextRender) {
        let cfg = ctx.config();
        if cfg.cl_showhud_spectator_count == 0 {
            return;
        }
        let dummy = ctx.dummy();
        let tick = ctx.client.game_tick(dummy);

        let mut count = 0;
        if ctx.client.is_sixup() {
            for i in 0..MAX_CLIENTS {
                if i == ctx.gs.local_ids[0]
                    || (ctx.client.dummy_connected() && i == ctx.gs.local_ids[1])
                {
                    continue;
                }

                if ctx.gs.translation_context.clients[i as usize].player_flags7
                    & game7::PLAYERFLAG_WATCHING
                    != 0
                {
                    count += 1;
                }
            }
        } else {
            let Some(spectator_count) = ctx.gs.snap.spectator_count else {
                self.last_spectator_count_tick = tick;
                return;
            };
            count = spectator_count.num_spectators;
        }

        if count == 0 {
            self.last_spectator_count_tick = tick;
            return;
        }

        // 1 second delay
        if tick < self.last_spectator_count_tick + ctx.client.game_tick_speed() {
            return;
        }

        let buf = count.to_string();

        let font_size = 6.0;
        let box_height = 14.0;
        let box_width = 13.0 + text.text_width(gfx, font_size, &buf, None, -1.0, 0);

        let start_x = self.width - box_width;
        let mut start_y = 285.0 - box_height - 4.0; // 4 units distance to the next display;
        start_y -= self.right_info_panel_reserved_height(ctx);

        if cfg.cl_showhud_score != 0 {
            start_y -= 56.0;
        }

        let gi = ctx.gs.snap.game_info_obj.expect("game info");
        if cfg.cl_showhud_dummy_actions != 0
            && gi.game_state_flags & GAMESTATEFLAG_GAMEOVER == 0
            && ctx.client.dummy_connected()
        {
            start_y = start_y - 29.0 - 4.0; // dummy actions height and padding
        }

        gfx.draw_rect(
            start_x,
            start_y,
            box_width,
            box_height,
            rgba(0.0, 0.0, 0.0, 0.4),
            Corners::L,
            5.0,
        );

        let y = start_y + box_height / 3.0;
        let x = start_x + 2.0;

        text.set_font_preset(FontPreset::IconFont);
        text.text(gfx, x, y, font_size, ICON_EYE, -1.0);
        text.set_font_preset(FontPreset::DefaultFont);
        text.text(gfx, x + font_size + 3.0, y, font_size, &buf, -1.0);
    }

    /// `RenderDummyActions`.
    fn render_dummy_actions(&self, ctx: &Ctx<'_>, gfx: &mut Graphics) {
        let cfg = ctx.config();
        let gi = ctx.gs.snap.game_info_obj.expect("game info");
        if cfg.cl_showhud_dummy_actions == 0
            || (gi.game_state_flags & GAMESTATEFLAG_GAMEOVER) != 0
            || !ctx.client.dummy_connected()
        {
            return;
        }
        // render small dummy actions hud
        let box_height = 29.0;
        let box_width = 16.0;

        let start_x = self.width - box_width;
        let mut start_y = 285.0 - box_height - 4.0; // 4 units distance to the next display;
        start_y -= self.right_info_panel_reserved_height(ctx);

        if cfg.cl_showhud_score != 0 {
            start_y -= 56.0;
        }

        gfx.draw_rect(
            start_x,
            start_y,
            box_width,
            box_height,
            rgba(0.0, 0.0, 0.0, 0.4),
            Corners::L,
            5.0,
        );

        let mut y = start_y + 2.0;
        let x = start_x + 2.0;
        let hud = &ctx.gs.hud_skin;
        gfx.set_color_rgba(1.0, 1.0, 1.0, 0.4);
        if cfg.cl_dummy_hammer != 0 {
            gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
        }
        gfx.texture_set(hud.sprite_hud_dummy_hammer);
        gfx.render_quad_container_as_sprite(
            self.hud_quad_container_index,
            self.dummy_hammer_offset,
            x,
            y,
            1.0,
            1.0,
        );
        y += 13.0;
        gfx.set_color_rgba(1.0, 1.0, 1.0, 0.4);
        if cfg.cl_dummy_copy_moves != 0 {
            gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
        }
        gfx.texture_set(hud.sprite_hud_dummy_copy);
        gfx.render_quad_container_as_sprite(
            self.hud_quad_container_index,
            self.dummy_copy_offset,
            x,
            y,
            1.0,
            1.0,
        );
    }

    fn right_info_panel_reserved_height(&self, ctx: &Ctx<'_>) -> f32 {
        let cfg = ctx.config();
        if ctx.gs.extented.info_panel != 0 {
            return self.ext_info_panel_bottom_reserved;
        }
        let mut h = self.get_movement_information_box_height(ctx);
        if cfg.cl_showhud_player_position != 0
            || cfg.cl_showhud_player_speed != 0
            || cfg.cl_showhud_player_angle != 0
        {
            h += 4.0;
        }
        h
    }

    /// `GetMovementInformationBoxHeight`.
    fn get_movement_information_box_height(&self, ctx: &Ctx<'_>) -> f32 {
        let cfg = ctx.config();
        let spec = &ctx.gs.snap.spec_info;
        if spec.active
            && (spec.spectator_id == SPEC_FREEVIEW
                || ctx.gs.clients[spec.spectator_id as usize].spec_char_present)
        {
            return if cfg.cl_showhud_player_position != 0 {
                3.0 * MOVEMENT_INFORMATION_LINE_HEIGHT + 2.0
            } else {
                0.0
            };
        }
        let mut box_height = 3.0
            * MOVEMENT_INFORMATION_LINE_HEIGHT
            * (cfg.cl_showhud_player_position + cfg.cl_showhud_player_speed) as f32
            + 2.0 * MOVEMENT_INFORMATION_LINE_HEIGHT * cfg.cl_showhud_player_angle as f32;
        if cfg.cl_showhud_player_position != 0
            || cfg.cl_showhud_player_speed != 0
            || cfg.cl_showhud_player_angle != 0
        {
            box_height += 2.0;
        }
        box_height
    }

    /// `UpdateMovementInformationTextContainer`.
    fn update_movement_information_text_container(
        text: &mut TextRender,
        gfx: &mut Graphics,
        container: &mut TextContainerIndex,
        font_size: f32,
        value: f32,
        prev_value: &mut f32,
    ) {
        let value = (value * 100.0).round() / 100.0; // Round to 2dp
        if container.valid() && *prev_value == value {
            return;
        }
        *prev_value = value;

        let buf = format!("{value:.2}");

        let mut cursor = TextCursor::default();
        cursor.font_size = font_size;
        text.recreate_text_container(gfx, container, &mut cursor, &buf, None);
    }

    /// `RenderMovementInformationTextContainer`.
    fn render_movement_information_text_container(
        text: &mut TextRender,
        gfx: &mut Graphics,
        container: &TextContainerIndex,
        color: ColorRgba,
        x: f32,
        y: f32,
    ) {
        if container.valid() {
            let w = text.bounding_box_text_container(container).w;
            text.render_text_container_at(
                gfx,
                container,
                color,
                DEFAULT_TEXT_OUTLINE_COLOR,
                x - w,
                y,
            );
        }
    }

    /// `GetMovementInformation`.
    fn get_movement_information(
        ctx: &mut Ctx<'_>,
        client_id: i32,
        conn: usize,
    ) -> MovementInformation {
        let mut out = MovementInformation::default();
        if client_id == SPEC_FREEVIEW {
            out.pos = ctx.comps.camera().center / 32.0;
        } else if ctx.gs.clients[client_id as usize].spec_char_present {
            out.pos = ctx.gs.clients[client_id as usize].spec_char / 32.0;
        } else {
            let prev_char = ctx.gs.snap.characters[client_id as usize].prev;
            let cur_char = ctx.gs.snap.characters[client_id as usize].cur;
            let intra_tick = ctx.client.intra_game_tick(conn);
            let tick_speed = ctx.client.game_tick_speed() as f32;

            // To make the player position relative to blocks we need to divide by the block size
            out.pos = mix(char_pos(&prev_char), char_pos(&cur_char), intra_tick) / 32.0;

            let vel = mix(char_vel(&prev_char), char_vel(&cur_char), intra_tick);

            let mut velspeed_x = vel.x / 256.0 * tick_speed;
            if (-1.0..=1.0).contains(&vel.x) {
                velspeed_x = 0.0;
            }
            let mut velspeed_y = vel.y / 256.0 * tick_speed;
            if (-128.0..=128.0).contains(&vel.y) {
                velspeed_y = 0.0;
            }
            // We show the speed in Blocks per Second (Bps) and therefore have to divide by the block size
            out.speed.x = velspeed_x / 32.0;
            let velspeed_length = length(Vec2::new(vel.x, vel.y) / 256.0) * tick_speed;
            // Todo: Use Velramp tuning of each individual player
            // Since these tuning parameters are almost never changed, the default values are sufficient in most cases
            let tuning = &ctx.gs.tuning[conn];
            let ramp = velocity_ramp(
                velspeed_length,
                tuning.velramp_start.get(),
                tuning.velramp_range.get(),
                tuning.velramp_curvature.get(),
            );
            out.speed.x *= ramp;
            out.speed.y = velspeed_y / 32.0;

            let mut angle = ctx.with_component(ComponentId::Players, |c, cx| {
                c.as_any()
                    .downcast_ref::<Players>()
                    .map(|p| {
                        p.get_player_target_angle(cx, &prev_char, &cur_char, client_id, intra_tick)
                    })
                    .unwrap_or(0.0)
            });
            if angle < 0.0 {
                angle += 2.0 * PI;
            }
            out.angle = angle * 180.0 / PI;
        }
        out
    }

    /// Extended right-side info panel replacing `render_movement_information`
    /// when `re_info_panel` is enabled.
    fn prepare_extented_info_panel(
        &mut self,
        ctx: &mut Ctx<'_>,
    ) -> (Vec<renet_extented::InfoPanelRow>, f32, f32) {
        let ext = ctx.gs.extented.clone();
        if ext.info_panel == 0 {
            self.ext_info_panel_bottom_reserved = 0.0;
            return (Vec::new(), 0.0, 0.0);
        }

        let dummy = ctx.dummy();
        let spec = ctx.gs.snap.spec_info;
        let client_id = if spec.active {
            spec.spectator_id
        } else {
            ctx.gs.snap.local_client_id
        };

        let time_fmt = if ext.info_panel_12h != 0 {
            if ext.info_panel_seconds != 0 {
                "%I:%M:%S %p"
            } else {
                "%I:%M %p"
            }
        } else if ext.info_panel_seconds != 0 {
            "%H:%M:%S"
        } else {
            "%H:%M"
        };
        let now = chrono::Local::now();
        let mut local_time = now.format(time_fmt).to_string();
        if ext.info_panel_12h != 0 && local_time.starts_with('0') {
            local_time.remove(0);
        }
        let utc_offset_secs = now.offset().local_minus_utc();

        let race_time = ctx.gs.snap.game_info_obj.map(|gi| {
            let tick = ctx.client.game_tick(dummy);
            let speed = ctx.client.game_tick_speed().max(1);
            let mut time = if gi.time_limit != 0 && gi.warmup_timer <= 0 {
                let t = gi.time_limit * 60 - ((tick - gi.round_start_tick) / speed);
                if gi.game_state_flags & GAMESTATEFLAG_GAMEOVER != 0 {
                    0
                } else {
                    t
                }
            } else if gi.game_state_flags & GAMESTATEFLAG_RACETIME != 0 {
                (tick + gi.warmup_timer) / speed
            } else {
                (tick - gi.round_start_tick) / speed
            };
            time = time.max(0);
            let urgent = gi.time_limit != 0 && gi.warmup_timer <= 0 && time <= 60;
            (str_time(time as i64 * 100, TimeFormat::Days), urgent)
        });

        let fps_cur = (1.0 / ctx.client.frame_time_average().max(1e-5)).round() as i32;
        let (fps_avg, fps_max) = self.ext_fps_history.push(ctx.client.render_frame_time());
        let ping = usize::try_from(client_id)
            .ok()
            .and_then(|cid| ctx.gs.snap.player_infos.get(cid).copied().flatten())
            .map(|info| {
                (
                    info.latency,
                    renet_render::render_tools::RenderTools::ping_text_color(info.latency),
                )
            });

        let text_alpha = ext.info_panel_text_alpha.clamp(0, 100) as f32 / 100.0;
        let base_text = renet_extented::unpack_hsla_color(ext.info_panel_text_color, text_alpha);
        let speed_color = |change: SpeedChange| match change {
            SpeedChange::Increase => rgba(0.0, 1.0, 0.0, 1.0),
            SpeedChange::Decrease => rgba(1.0, 0.5, 0.5, 1.0),
            SpeedChange::None => base_text,
        };

        let mut pos = None;
        let mut vel = None;
        let mut angle = None;
        if client_id == SPEC_FREEVIEW {
            let info = Self::get_movement_information(ctx, SPEC_FREEVIEW, dummy);
            pos = Some((info.pos.x, info.pos.y));
        } else if let Ok(cid) = usize::try_from(client_id)
            && cid < MAX_CLIENTS as usize
        {
            let spec_char = ctx.gs.clients[cid].spec_char_present;
            let active_char = ctx.gs.snap.characters[cid].active;
            if spec_char || active_char {
                let info = Self::get_movement_information(ctx, client_id, dummy);
                pos = Some((info.pos.x, info.pos.y));
                if !spec_char && active_char {
                    vel = Some((
                        (info.speed.x, speed_color(self.last_player_speed_change[0])),
                        (info.speed.y, speed_color(self.last_player_speed_change[1])),
                    ));
                    angle = Some(info.angle);
                }
            }
        }

        let sample = renet_extented::InfoPanelSample {
            local_time,
            utc_offset_secs,
            race_time,
            fps_cur,
            fps_avg,
            fps_max,
            ping,
            prediction_ms: ctx.client.get_prediction_time(),
            pos,
            vel,
            angle,
            zoom: renet_extented::camera_zoom_to_console_units(ctx.comps.camera().zoom),
        };
        let rows = renet_extented::build_info_panel_rows(&ext, &sample, localize);
        let Some(text_rc) = ctx.media.text.clone() else {
            self.ext_info_panel_bottom_reserved = 0.0;
            return (Vec::new(), 0.0, 0.0);
        };
        let gfx_rc = ctx.media.graphics.clone();
        let mut gfx = gfx_rc.borrow_mut();
        let mut text = text_rc.borrow_mut();
        let (box_w, box_h) =
            renet_extented::measure_info_panel_card(&mut gfx, &mut text, &ext, &rows, 1.0);

        self.ext_info_panel_bottom_reserved = if box_h > 0.0
            && ext.info_panel_anchor == renet_extented::INFO_PANEL_ANCHOR_BOTTOM
        {
            (box_h + 4.0 - (ext.info_panel_offset_y as f32).min(0.0)).max(0.0)
        } else {
            0.0
        };

        (rows, box_w, box_h)
    }

    fn render_extented_info_panel(
        &self,
        ctx: &Ctx<'_>,
        rows: &[renet_extented::InfoPanelRow],
        box_w: f32,
        box_h: f32,
    ) {
        if rows.is_empty() || box_w <= 0.0 || box_h <= 0.0 {
            return;
        }
        let Some(text_rc) = ctx.media.text.clone() else {
            return;
        };
        let gfx_rc = ctx.media.graphics.clone();
        let mut gfx = gfx_rc.borrow_mut();
        let mut text = text_rc.borrow_mut();

        let ext = &ctx.gs.extented;
        let show_score = ctx.config().cl_showhud_score != 0;
        let base_y = match ext.info_panel_anchor {
            renet_extented::INFO_PANEL_ANCHOR_TOP => 36.0,
            renet_extented::INFO_PANEL_ANCHOR_CENTER => (self.height - box_h) * 0.5,
            _ => {
                let mut y = 285.0 - box_h - 4.0;
                if show_score {
                    y -= 56.0;
                }
                y
            }
        };
        let max_y = (self.height - box_h - 2.0).max(2.0);
        let start_y = (base_y + ext.info_panel_offset_y as f32).clamp(2.0, max_y);
        let start_x = self.width - box_w;

        renet_extented::render_info_panel_card(
            &mut gfx,
            &mut text,
            ext,
            rows,
            start_x,
            start_y,
            box_w,
            box_h,
            1.0,
            Corners::L,
        );
    }

    /// `RenderMovementInformation`.
    fn render_movement_information(&mut self, ctx: &mut Ctx<'_>) {
        let spec = ctx.gs.snap.spec_info;
        let client_id = if spec.active {
            spec.spectator_id
        } else {
            ctx.gs.snap.local_client_id
        };
        let pos_only =
            client_id == SPEC_FREEVIEW || ctx.gs.clients[client_id as usize].spec_char_present;
        // Draw the information depending on settings: Position, speed and target angle
        // This display is only to present the available information from the last snapshot, not to interpolate or predict
        let (show_pos, show_speed, show_angle, show_score) = {
            let cfg = ctx.config();
            (
                cfg.cl_showhud_player_position != 0,
                cfg.cl_showhud_player_speed != 0,
                cfg.cl_showhud_player_angle != 0,
                cfg.cl_showhud_score != 0,
            )
        };
        if !show_pos && (pos_only || (!show_speed && !show_angle)) {
            return;
        }
        let line_spacer = 1.0; // above and below each entry
        let font_size = 6.0;

        let box_height = self.get_movement_information_box_height(ctx);
        let box_width = 62.0;

        let start_x = self.width - box_width;
        let mut start_y = 285.0 - box_height - 4.0; // 4 units distance to the next display;
        if show_score {
            start_y -= 56.0;
        }

        let dummy = ctx.dummy();
        let info = Self::get_movement_information(ctx, client_id, dummy);

        let gfx_rc = ctx.media.graphics.clone();
        let mut gfx = gfx_rc.borrow_mut();
        let Some(text_rc) = ctx.media.text.clone() else {
            return;
        };
        let mut text = text_rc.borrow_mut();
        let gfx = &mut *gfx;
        let text = &mut *text;

        gfx.draw_rect(
            start_x,
            start_y,
            box_width,
            box_height,
            rgba(0.0, 0.0, 0.0, 0.4),
            Corners::L,
            5.0,
        );

        let mut y = start_y + line_spacer * 2.0;
        let left_x = start_x + 2.0;
        let right_x = self.width - 2.0;

        if show_pos {
            text.text(gfx, left_x, y, font_size, &localize("Position:"), -1.0);
            y += MOVEMENT_INFORMATION_LINE_HEIGHT;

            text.text(gfx, left_x, y, font_size, "X:", -1.0);
            Self::update_movement_information_text_container(
                text,
                gfx,
                &mut self.player_position_containers[0],
                font_size,
                info.pos.x,
                &mut self.player_prev_position[0],
            );
            Self::render_movement_information_text_container(
                text,
                gfx,
                &self.player_position_containers[0],
                DEFAULT_TEXT_COLOR,
                right_x,
                y,
            );
            y += MOVEMENT_INFORMATION_LINE_HEIGHT;

            text.text(gfx, left_x, y, font_size, "Y:", -1.0);
            Self::update_movement_information_text_container(
                text,
                gfx,
                &mut self.player_position_containers[1],
                font_size,
                info.pos.y,
                &mut self.player_prev_position[1],
            );
            Self::render_movement_information_text_container(
                text,
                gfx,
                &self.player_position_containers[1],
                DEFAULT_TEXT_COLOR,
                right_x,
                y,
            );
            y += MOVEMENT_INFORMATION_LINE_HEIGHT;
        }

        if pos_only {
            return;
        }

        if show_speed {
            text.text(gfx, left_x, y, font_size, &localize("Speed:"), -1.0);
            y += MOVEMENT_INFORMATION_LINE_HEIGHT;

            const COORDINATES: [&str; 2] = ["X:", "Y:"];
            for i in 0..2 {
                let mut color = rgba(1.0, 1.0, 1.0, 1.0);
                if self.last_player_speed_change[i] == SpeedChange::Increase {
                    color = rgba(0.0, 1.0, 0.0, 1.0);
                }
                if self.last_player_speed_change[i] == SpeedChange::Decrease {
                    color = rgba(1.0, 0.5, 0.5, 1.0);
                }
                text.text(gfx, left_x, y, font_size, COORDINATES[i], -1.0);
                Self::update_movement_information_text_container(
                    text,
                    gfx,
                    &mut self.player_speed_text_containers[i],
                    font_size,
                    if i == 0 { info.speed.x } else { info.speed.y },
                    &mut self.player_prev_speed[i],
                );
                Self::render_movement_information_text_container(
                    text,
                    gfx,
                    &self.player_speed_text_containers[i],
                    color,
                    right_x,
                    y,
                );
                y += MOVEMENT_INFORMATION_LINE_HEIGHT;
            }

            text.set_text_color(rgba(1.0, 1.0, 1.0, 1.0));
        }

        if show_angle {
            text.text(gfx, left_x, y, font_size, &localize("Angle:"), -1.0);
            y += MOVEMENT_INFORMATION_LINE_HEIGHT;

            Self::update_movement_information_text_container(
                text,
                gfx,
                &mut self.player_angle_text_container_index,
                font_size,
                info.angle,
                &mut self.player_prev_angle,
            );
            Self::render_movement_information_text_container(
                text,
                gfx,
                &self.player_angle_text_container_index,
                DEFAULT_TEXT_COLOR,
                right_x,
                y,
            );
        }
    }

    /// `RenderSpectatorHud`.
    fn render_spectator_hud(&self, ctx: &mut Ctx<'_>) {
        if ctx.config().cl_showhud_spectator == 0 {
            return;
        }

        // the camera info needs the camera component
        let env = CameraEnv::from_ctx(ctx);
        let multi_view_active = ctx.comps.multi_view().is_activated();
        let (spectating_player, can_use_auto_spec_camera, auto_spec_camera_enabled) = {
            let cfg = ctx.client.config();
            let camera = ctx.comps.camera();
            (
                camera.spectating_player(),
                camera.can_use_auto_spec_camera(cfg, &env),
                camera.auto_spec_camera,
            )
        };

        let gfx_rc = ctx.media.graphics.clone();
        let mut gfx = gfx_rc.borrow_mut();
        let Some(text_rc) = ctx.media.text.clone() else {
            return;
        };
        let mut text = text_rc.borrow_mut();
        let gfx = &mut *gfx;
        let text = &mut *text;
        let (w, h) = (self.width, self.height);

        // draw the box
        gfx.draw_rect(
            w - 180.0,
            h - 15.0,
            180.0,
            15.0,
            rgba(0.0, 0.0, 0.0, 0.4),
            Corners::TL,
            5.0,
        );

        // draw the text
        let spec_id = ctx.gs.snap.spec_info.spectator_id;
        let buf = if multi_view_active {
            localize("Multi-View")
        } else if spec_id != SPEC_FREEVIEW {
            let player = &ctx.gs.clients[spec_id as usize];
            if ctx.config().cl_show_ids != 0 {
                localize_ctx("Following %d: %s", "Spectating")
                    .replacen("%d", &player.client_id.to_string(), 1)
                    .replacen("%s", &player.name, 1)
            } else {
                localize_ctx("Following %s", "Spectating").replacen("%s", &player.name, 1)
            }
        } else {
            localize("Free-View")
        };
        let buf = crate::util::str_copy(&buf, 128);
        let mut cursor = TextCursor {
            font_size: 8.0,
            ..TextCursor::default()
        };
        cursor.set_position(GVec2::new(w - 174.0, h - 15.0 + (15.0 - 8.0) / 2.0));
        if !multi_view_active && spec_id != SPEC_FREEVIEW {
            let player_name = &ctx.gs.clients[spec_id as usize].name;
            if let Some((mut splits, _)) =
                crate::gameclient::gradient_splits_for_client(ctx, spec_id, player_name, false)
                && let Some(offset) = buf.rfind(player_name)
            {
                let shift = offset as i32;
                for sp in &mut splits {
                    sp.char_index += shift;
                }
                if shift > 0 {
                    splits.insert(
                        0,
                        renet_text::TextColorSplit::new(0, shift, DEFAULT_TEXT_COLOR),
                    );
                }
                cursor.color_splits = splits;
            }
        }
        text.text_ex(gfx, &mut cursor, &buf, None);

        // draw the camera info
        if ctx.client.state() != ClientState::DemoPlayback
            && spectating_player
            && can_use_auto_spec_camera
            && ctx.config().cl_spec_auto_sync != 0
        {
            let label_text = localize_ctx("AUTO", "Spectating Camera Mode Icon");
            let text_width = text.text_width(gfx, 6.0, &label_text, None, -1.0, 0);

            const RIGHT_MARGIN: f32 = 4.0;
            const ICON_WIDTH: f32 = 6.0;
            const PADDING: f32 = 3.0;
            let tag_width = ICON_WIDTH + text_width + PADDING * 3.0;
            let tag_x = w - RIGHT_MARGIN - tag_width;
            gfx.draw_rect(
                tag_x,
                h - 12.0,
                tag_width,
                10.0,
                rgba(
                    1.0,
                    1.0,
                    1.0,
                    if auto_spec_camera_enabled { 0.50 } else { 0.10 },
                ),
                Corners::ALL,
                2.5,
            );
            text.set_text_color(rgba(
                1.0,
                1.0,
                1.0,
                if auto_spec_camera_enabled { 1.0 } else { 0.65 },
            ));
            text.set_font_preset(FontPreset::IconFont);
            text.text(gfx, tag_x + PADDING, h - 10.0, 6.0, ICON_CAMERA, -1.0);
            text.set_font_preset(FontPreset::DefaultFont);
            text.text(
                gfx,
                tag_x + PADDING + ICON_WIDTH + PADDING,
                h - 10.0,
                6.0,
                &label_text,
                -1.0,
            );
            text.set_text_color(rgba(1.0, 1.0, 1.0, 1.0));
        }
    }

    /// `RenderLocalTime`.
    fn render_local_time(&self, ctx: &mut Ctx<'_>, x: f32) {
        if ctx.config().cl_show_local_time_always == 0
            && !crate::components::scoreboard::is_active(ctx)
        {
            return;
        }
        let gfx_rc = ctx.media.graphics.clone();
        let mut gfx = gfx_rc.borrow_mut();
        let Some(text_rc) = ctx.media.text.clone() else {
            return;
        };
        let mut text = text_rc.borrow_mut();

        // draw the box
        gfx.draw_rect(
            x - 30.0,
            0.0,
            25.0,
            12.5,
            rgba(0.0, 0.0, 0.0, 0.4),
            Corners::B,
            3.75,
        );

        // draw the text
        let time_str = chrono::Local::now().format("%H:%M").to_string();
        text.text(&mut gfx, x - 25.0, (12.5 - 5.0) / 2.0, 5.0, &time_str, -1.0);
    }

    /// `RenderDDRaceEffects`.
    fn render_ddrace_effects(&mut self, ctx: &Ctx<'_>, gfx: &mut Graphics, text: &mut TextRender) {
        if self.ddrace_time == 0 {
            return;
        }
        let tick = ctx.client.game_tick(ctx.dummy());
        let speed = ctx.client.game_tick_speed();
        let aspect = gfx.screen_aspect();
        if self.show_finish_time && self.finish_time_last_received_tick + speed * 6 > tick {
            let time = str_time(self.ddrace_time as i64, TimeFormat::HoursCentisecs);
            let mut buf = format!("Finish time: {time}");

            // calculate alpha (4 sec 1 than get lower the next 2 sec)
            let mut alpha = 1.0;
            if self.finish_time_last_received_tick + speed * 4 < tick
                && self.finish_time_last_received_tick + speed * 6 > tick
            {
                // lower the alpha slowly to blend text out
                alpha = ((self.finish_time_last_received_tick + speed * 6) as f32 - tick as f32)
                    / (speed * 2) as f32;
            }

            text.set_text_color(rgba(1.0, 1.0, 1.0, alpha));
            let mut cursor = TextCursor::default();
            cursor.set_position(GVec2::new(
                150.0 * aspect - text.text_width(gfx, 12.0, &buf, None, -1.0, 0) / 2.0,
                20.0,
            ));
            cursor.font_size = 12.0;
            text.recreate_text_container(
                gfx,
                &mut self.ddrace_effects_text_container_index,
                &mut cursor,
                &buf,
                None,
            );
            if self.finish_time_diff != 0.0 && self.ddrace_effects_text_container_index.valid() {
                if self.finish_time_diff < 0.0 {
                    let time = str_time_float(-self.finish_time_diff, TimeFormat::HoursCentisecs);
                    buf = format!("-{time}");
                    text.set_text_color(rgba(0.5, 1.0, 0.5, alpha)); // green
                } else {
                    let time = str_time_float(self.finish_time_diff, TimeFormat::HoursCentisecs);
                    buf = format!("+{time}");
                    text.set_text_color(rgba(1.0, 0.5, 0.5, alpha)); // red
                }
                let mut diff_cursor = TextCursor::default();
                diff_cursor.set_position(GVec2::new(
                    150.0 * aspect - text.text_width(gfx, 10.0, &buf, None, -1.0, 0) / 2.0,
                    34.0,
                ));
                diff_cursor.font_size = 10.0;
                text.append_text_container(
                    gfx,
                    &self.ddrace_effects_text_container_index,
                    &mut diff_cursor,
                    &buf,
                    None,
                );
            }
            if self.ddrace_effects_text_container_index.valid() {
                let mut outline_color = DEFAULT_TEXT_OUTLINE_COLOR;
                outline_color.a *= alpha;
                text.render_text_container(
                    gfx,
                    &self.ddrace_effects_text_container_index,
                    DEFAULT_TEXT_COLOR,
                    outline_color,
                );
            }
            text.set_text_color(DEFAULT_TEXT_COLOR);
        } else if ctx.config().cl_showhud_time_cp_diff != 0
            && !self.show_finish_time
            && self.time_cp_last_received_tick + speed * 6 > tick
        {
            let buf = if self.time_cp_diff < 0.0 {
                format!(
                    "-{}",
                    str_time_float(-self.time_cp_diff, TimeFormat::HoursCentisecs)
                )
            } else {
                format!(
                    "+{}",
                    str_time_float(self.time_cp_diff, TimeFormat::HoursCentisecs)
                )
            };

            // calculate alpha (4 sec 1 than get lower the next 2 sec)
            let mut alpha = 1.0;
            if self.time_cp_last_received_tick + speed * 4 < tick
                && self.time_cp_last_received_tick + speed * 6 > tick
            {
                // lower the alpha slowly to blend text out
                alpha = ((self.time_cp_last_received_tick + speed * 6) as f32 - tick as f32)
                    / (speed * 2) as f32;
            }

            if self.time_cp_diff > 0.0 {
                text.set_text_color(rgba(1.0, 0.5, 0.5, alpha)); // red
            } else if self.time_cp_diff < 0.0 {
                text.set_text_color(rgba(0.5, 1.0, 0.5, alpha)); // green
            } else if self.time_cp_diff == 0.0 {
                text.set_text_color(rgba(1.0, 1.0, 1.0, alpha)); // white
            }

            let mut cursor = TextCursor::default();
            cursor.set_position(GVec2::new(
                150.0 * aspect - text.text_width(gfx, 10.0, &buf, None, -1.0, 0) / 2.0,
                20.0,
            ));
            cursor.font_size = 10.0;
            text.recreate_text_container(
                gfx,
                &mut self.ddrace_effects_text_container_index,
                &mut cursor,
                &buf,
                None,
            );

            if self.ddrace_effects_text_container_index.valid() {
                let mut outline_color = DEFAULT_TEXT_OUTLINE_COLOR;
                outline_color.a *= alpha;
                text.render_text_container(
                    gfx,
                    &self.ddrace_effects_text_container_index,
                    DEFAULT_TEXT_COLOR,
                    outline_color,
                );
            }
            text.set_text_color(DEFAULT_TEXT_COLOR);
        }
    }

    /// `RenderRecord`.
    fn render_record(&self, ctx: &Ctx<'_>, gfx: &mut Graphics, text: &mut TextRender) {
        let gs = &ctx.gs;
        if gs.map_best_time_seconds != finish_time::UNSET
            && gs.map_best_time_seconds != finish_time::NOT_FINISHED_MILLIS
        {
            text.text(gfx, 5.0, 75.0, 6.0, &localize("Server best:"), -1.0);
            let time_centiseconds =
                gs.map_best_time_seconds as i64 * 100 + gs.map_best_time_millis as i64 / 10;
            let time = str_time(time_centiseconds, TimeFormat::HoursCentisecs);
            let buf = format!(
                "{}{}",
                if gs.map_best_time_seconds > 3600 {
                    ""
                } else {
                    "   "
                },
                time
            );
            text.text(gfx, 53.0, 75.0, 6.0, &buf, -1.0);
        }

        let dummy = ctx.dummy();
        if gs.received_ddnet_player_finish_times {
            let local = &gs.clients[gs.local_ids[dummy] as usize];
            let player_time_seconds = local.finish_time_seconds;
            if player_time_seconds != finish_time::NOT_FINISHED_MILLIS {
                text.text(gfx, 5.0, 82.0, 6.0, &localize("Personal best:"), -1.0);
                let player_time_millis = local.finish_time_millis;
                let time_centiseconds =
                    player_time_seconds as i64 * 100 + player_time_millis as i64 / 10;
                let time = str_time(time_centiseconds, TimeFormat::HoursCentisecs);
                let buf = format!(
                    "{}{}",
                    if player_time_seconds > 3600 {
                        ""
                    } else {
                        "   "
                    },
                    time
                );
                text.text(gfx, 53.0, 82.0, 6.0, &buf, -1.0);
            }
        } else {
            let player_record = self.player_record[dummy];
            if player_record > 0.0 {
                text.text(gfx, 5.0, 82.0, 6.0, &localize("Personal best:"), -1.0);
                let time = str_time_float(player_record, TimeFormat::HoursCentisecs);
                let buf = format!(
                    "{}{}",
                    if player_record > 3600.0 { "" } else { "   " },
                    time
                );
                text.text(gfx, 53.0, 82.0, 6.0, &buf, -1.0);
            }
        }
    }

    /// The parts of `OnRender` between `MapScreenToSize` and
    /// `RenderCursor` that only draw.
    fn render_hud(&mut self, ctx: &mut Ctx<'_>) {
        let gi = ctx.gs.snap.game_info_obj.expect("game info");
        let local_client_id = ctx.gs.snap.local_client_id;
        let spec_active = ctx.gs.snap.spec_info.active;
        let gfx_rc = ctx.media.graphics.clone();
        let Some(text_rc) = ctx.media.text.clone() else {
            return;
        };

        let use_ext_panel = ctx.gs.extented.info_panel != 0;
        let (ext_rows, ext_w, ext_h) = if use_ext_panel {
            self.prepare_extented_info_panel(ctx)
        } else {
            self.ext_info_panel_bottom_reserved = 0.0;
            (Vec::new(), 0.0, 0.0)
        };

        let mut weapon_bar_rendered = false;
        if ctx.gs.snap.local_character_id.is_some()
            && !spec_active
            && gi.game_state_flags & GAMESTATEFLAG_GAMEOVER == 0
        {
            {
                let mut gfx = gfx_rc.borrow_mut();
                let mut text = text_rc.borrow_mut();
                let cfg = ctx.config();
                if cfg.cl_showhud_healthammo != 0 {
                    let ch = ctx
                        .gs
                        .snap
                        .local_character_id
                        .map(|i| ctx.gs.snap.characters[i].cur);
                    self.render_ammo_health_and_armor(ctx, &mut gfx, ch.as_ref());
                }
                if ctx.gs.snap.characters[local_client_id as usize].has_extended_data
                    && cfg.cl_showhud_ddrace != 0
                    && ctx.gs.game_info.hud_ddrace
                {
                    self.render_player_state(ctx, &mut gfx, local_client_id);
                    weapon_bar_rendered = true;
                }
                self.render_spectator_count(ctx, &mut gfx, &mut text);
            }
            if !use_ext_panel {
                self.render_movement_information(ctx);
            }
            let mut gfx = gfx_rc.borrow_mut();
            let mut text = text_rc.borrow_mut();
            self.render_ddrace_effects(ctx, &mut gfx, &mut text);
        } else if spec_active {
            let spectator_id = ctx.gs.snap.spec_info.spectator_id;
            let multi_view_ok =
                !ctx.comps.multi_view().is_activated() || ctx.comps.multi_view().show_hud();
            {
                let mut gfx = gfx_rc.borrow_mut();
                let cfg = ctx.config();
                if spectator_id != SPEC_FREEVIEW && cfg.cl_showhud_healthammo != 0 {
                    let ch = ctx.gs.snap.characters[spectator_id as usize].cur;
                    self.render_ammo_health_and_armor(ctx, &mut gfx, Some(&ch));
                }
                if spectator_id != SPEC_FREEVIEW
                    && ctx.gs.snap.characters[spectator_id as usize].has_extended_data
                    && cfg.cl_showhud_ddrace != 0
                    && multi_view_ok
                    && ctx.gs.game_info.hud_ddrace
                {
                    self.render_player_state(ctx, &mut gfx, spectator_id);
                    weapon_bar_rendered = true;
                }
            }
            if !use_ext_panel {
                self.render_movement_information(ctx);
            }
            self.render_spectator_hud(ctx);
        }
        if !weapon_bar_rendered {
            self.ext_weapon_bar_anim.reset();
        }
        if use_ext_panel {
            self.render_extented_info_panel(ctx, &ext_rows, ext_w, ext_h);
        }

        {
            let mut gfx = gfx_rc.borrow_mut();
            let mut text = text_rc.borrow_mut();
            let (gfx, text) = (&mut *gfx, &mut *text);
            let cfg = ctx.config();
            if cfg.cl_showhud_timer != 0 {
                self.render_game_timer(ctx, gfx, text);
            }
            self.render_pause_notification(ctx, gfx, text);
            self.render_sudden_death(ctx, gfx, text);
            if cfg.cl_showhud_score != 0 {
                self.render_score_hud(ctx, gfx, text);
            }
            self.render_dummy_actions(ctx, gfx);
            self.render_warmup_timer(ctx, gfx, text);
            self.render_text_info(ctx, gfx, text);
        }
        if gi.game_state_flags & GAMESTATEFLAG_GAMEOVER == 0
            && !crate::components::scoreboard::is_active(ctx)
        {
            self.render_frozen_tees(ctx);
        }
        self.render_local_time(ctx, (self.width / 7.0) * 3.0);
        {
            let mut gfx = gfx_rc.borrow_mut();
            let mut text = text_rc.borrow_mut();
            let (gfx, text) = (&mut *gfx, &mut *text);
            self.render_gores_hammer_toast(ctx, gfx, text);
            self.render_last_notify_bubble(ctx, gfx, text);
            if ctx.client.state() != ClientState::DemoPlayback {
                self.render_connection_warning(ctx, gfx, text);
            }
            self.render_teambalance_warning(ctx, gfx, text);
        }
        crate::ui_glue::with_ui(ctx, |ui, ctx| {
            crate::with_slot!(ctx, voting, |v, cx| v.render(ui, cx))
        });
        if ctx.config().cl_showrecord != 0 {
            let mut gfx = gfx_rc.borrow_mut();
            let mut text = text_rc.borrow_mut();
            self.render_record(ctx, &mut gfx, &mut text);
        }
        self.render_notification_center(ctx);
        self.render_mention_bubbles(ctx);
    }

    fn render_last_notify_bubble(&mut self, ctx: &Ctx<'_>, gfx: &mut Graphics, text: &mut TextRender) {
        let gi = ctx.gs.snap.game_info_obj;
        let spec = ctx.gs.snap.spec_info;
        let target_id = if spec.active && spec.spectator_id != SPEC_FREEVIEW {
            spec.spectator_id
        } else {
            ctx.gs.snap.local_client_id
        };
        let active = ctx.gs.extented.hud_last_notify != 0
            && ctx.gs.game_info.entities_ddrace
            && gi.is_some_and(|g| g.game_state_flags & GAMESTATEFLAG_GAMEOVER == 0)
            && target_id >= 0
            && ctx.gs.snap.characters.get(target_id as usize).is_some_and(|c| c.active)
            && {
                let local_team = ctx.gs.teams.team(target_id);
                let (entries, _) = collect_team_freeze_entries(ctx.gs, local_team);
                let dummy_id = crate::gameclient::active_dummy_client_id(ctx, target_id);
                renet_extented::should_show_last_notify(
                    &ctx.gs.extented,
                    local_team,
                    &entries,
                    Some(target_id as usize),
                    dummy_id,
                )
            };
        let factor = self
            .ext_last_notify_anim
            .update(active, ctx.client.render_frame_time());
        let timer_visible = ctx.config().cl_showhud_timer != 0
            || gi.is_some_and(|g| g.game_state_flags & GAMESTATEFLAG_SUDDENDEATH != 0);
        renet_extented::render_last_notify_bubble(
            gfx,
            text,
            &ctx.gs.extented,
            factor,
            self.width,
            self.height,
            timer_visible,
        );
    }

    fn render_frozen_tees(&self, ctx: &mut Ctx<'_>) {
        let ext = ctx.gs.extented.clone();
        if ext.frozen_tees == 0 {
            return;
        }
        let spec = ctx.gs.snap.spec_info;
        let local_id = if spec.active && spec.spectator_id != SPEC_FREEVIEW {
            spec.spectator_id
        } else {
            ctx.gs.snap.local_client_id
        };
        let local_team = if local_id >= 0 {
            ctx.gs.teams.team(local_id)
        } else {
            0
        };
        if ext.frozen_tees_team_only != 0 && local_team == 0 {
            return;
        }

        let (entries, num_frozen) = collect_team_freeze_entries(ctx.gs, local_team);
        let show_fps_or_pred = ctx.config().cl_showfps != 0
            || (ctx.config().cl_showpred != 0 && ctx.client.state() != ClientState::DemoPlayback);
        let Some(layout) = renet_extented::compute_frozen_tees_layout(
            &ext,
            self.width,
            self.height,
            show_fps_or_pred,
            &entries,
        ) else {
            return;
        };

        let ninja_ri = crate::with_slot!(ctx, players, |p, _cx| {
            let players = p
                .as_any()
                .downcast_ref::<Players>()
                .expect("players component");
            players
                .ninja_tee_render_info()
                .map(|n| n.borrow().tee_render_info)
        });
        let config = crate::components::map_layers::render_config(ctx);
        let dummy = ctx.dummy();
        let is_team = is_team_play(ctx.gs);
        let Some(rt_rc) = ctx.media.render_tools.clone().into() else {
            return;
        };
        let gfx_rc = ctx.media.graphics.clone();
        let Some(text_rc) = ctx.media.text.clone() else {
            return;
        };
        {
            let mut gfx = gfx_rc.borrow_mut();
            gfx.draw_rect(
                layout.box_x,
                layout.box_y,
                layout.box_w,
                layout.box_h,
                rgba(0.0, 0.0, 0.0, 0.4),
                layout.corners,
                5.0,
            );
            if let Some(rt) = rt_rc.borrow().as_ref() {
                for slot in &layout.slots {
                    let mut ri = ctx.gs.clients[slot.client_id].render_info;
                    crate::gameclient::apply_identity_hide_tee(ctx, slot.client_id as i32, &mut ri);
                    if slot.frozen && ext.frozen_tees_skins == 0
                        && let Some(ninja) = ninja_ri
                    {
                        ri.sixup[dummy].reset();
                        ri.apply_skin(&ninja);
                        ri.custom_colored_skin = is_team;
                        if !is_team {
                            ri.color_body = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
                            ri.color_feet = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
                        }
                    }
                    ri.size = ext.frozen_tees_size.clamp(8, 27) as f32;
                    let alpha = if slot.frozen && ext.frozen_tees_skins != 0 {
                        0.45
                    } else {
                        1.0
                    };
                    let emote = if slot.frozen { EMOTE_PAIN } else { EMOTE_NORMAL };
                    rt.render_tee(
                        &mut gfx,
                        &config,
                        &renet_render::render_tools::AnimState::idle(),
                        &ri,
                        emote,
                        GVec2::new(1.0, 0.0),
                        GVec2::new(slot.x, slot.y),
                        alpha,
                    );
                }
            }
        }
        if let Some(counter) =
            renet_extented::format_frozen_counter(ext.frozen_tees_text, entries.len(), num_frozen)
        {
            let mut gfx = gfx_rc.borrow_mut();
            let mut text = text_rc.borrow_mut();
            let font_size = 7.0;
            let tw = text.text_width(&mut gfx, font_size, &counter, None, -1.0, 0);
            let tx = (layout.box_x + (layout.box_w - tw) * 0.5).clamp(1.0, self.width - tw - 1.0);
            let ty = layout.box_y + layout.box_h + 1.0;
            text.set_text_color(rgba(1.0, 1.0, 1.0, 1.0));
            text.text(&mut gfx, tx, ty, font_size, &counter, -1.0);
        }
    }

    fn resolve_gores_hammer_notify(&self, ctx: &Ctx<'_>) -> Option<bool> {
        let local_id = ctx.gs.snap.local_client_id;
        let gi = ctx.gs.snap.game_info_obj;
        if ctx.gs.extented.gores_mode == 0
            || ctx.gs.extented.gores_notify_hammer == 0
            || ctx.client.state() != ClientState::Online
            || ctx.gs.snap.spec_info.active
            || ctx.gs.snap.local_character_id.is_none()
            || local_id < 0
            || !gi.is_some_and(|g| g.game_state_flags & GAMESTATEFLAG_GAMEOVER == 0)
        {
            return None;
        }
        let ch = &ctx.gs.clients[local_id as usize].predicted;
        let supports = ch.weapons[WEAPON_HAMMER as usize].got
            && ch.weapons[WEAPON_GUN as usize].got
            && !ch.weapons[WEAPON_NINJA as usize].got;
        if !supports {
            return None;
        }
        let controls = ctx.comps.controls.as_ref().expect("controls is busy");
        Some(controls.gores[ctx.dummy()].logical_hammer_selected())
    }

    fn render_gores_hammer_toast(&mut self, ctx: &Ctx<'_>, gfx: &mut Graphics, text: &mut TextRender) {
        let current = self.resolve_gores_hammer_notify(ctx);
        self.ext_gores_hammer_toast.update(
            current,
            ctx.gs.extented.gores_notify_hammer_ms,
            ctx.client.render_frame_time(),
        );
        let Some((hammer_active, factor)) = self.ext_gores_hammer_toast.frame() else {
            return;
        };
        let label = if hammer_active {
            localize("Hammer active")
        } else {
            localize("Hammer inactive")
        };
        let font_size = 7.0;
        let text_w = text.text_width(gfx, font_size, &label, None, -1.0, 0);
        let box_w = text_w + 27.0;
        let box_h = 14.5;
        let box_x = (self.width - box_w) * 0.5;
        let box_y = self.height * 0.25 - box_h * 0.5 - (1.0 - factor) * 4.0;
        gfx.draw_rect(
            box_x,
            box_y,
            box_w,
            box_h,
            rgba(0.08, 0.10, 0.14, 0.72 * factor),
            Corners::ALL,
            4.0,
        );
        let accent = if hammer_active {
            rgba(0.30, 0.86, 0.48, 0.92 * factor)
        } else {
            rgba(0.86, 0.40, 0.40, 0.92 * factor)
        };
        gfx.draw_rect(
            box_x + 3.5,
            box_y + 3.0,
            2.2,
            box_h - 6.0,
            accent,
            Corners::ALL,
            1.1,
        );
        text.set_text_color(rgba(1.0, 1.0, 1.0, factor));
        text.set_text_outline_color(rgba(0.0, 0.0, 0.0, 0.45 * factor));
        let text_x = box_x + 3.0 + (box_w - 3.0 - text_w) * 0.5;
        let text_y = box_y + (box_h - font_size) * 0.5 - 0.6;
        text.text(gfx, text_x, text_y, font_size, &label, -1.0);
        text.set_text_color(DEFAULT_TEXT_COLOR);
        text.set_text_outline_color(DEFAULT_TEXT_OUTLINE_COLOR);
    }

    fn render_notification_center(&self, ctx: &mut Ctx<'_>) {
        if ctx.client.state() != ClientState::Online || ctx.gs.extented.notify_center == 0 {
            return;
        }
        if ctx.gs.notifications.items().is_empty() {
            return;
        }
        let Some(text_rc) = ctx.media.text.clone() else {
            return;
        };
        let gfx_rc = ctx.media.graphics.clone();

        struct HudNotifyHost<'a, 'b> {
            ctx: &'a Ctx<'b>,
        }

        impl renet_extented::NotificationRenderHost<renet_render::render_tools::TeeRenderInfo>
            for HudNotifyHost<'_, '_>
        {
            fn render_tee(
                &mut self,
                gfx: &mut Graphics,
                tee: &renet_render::render_tools::TeeRenderInfo,
                pos: GVec2,
                size: f32,
                emote: i32,
                dir: GVec2,
                alpha: f32,
            ) {
                let rt = self.ctx.media.render_tools.borrow();
                if let Some(rt) = rt.as_ref() {
                    let mut ri = *tee;
                    ri.size = size;
                    let config = crate::components::map_layers::render_config(self.ctx);
                    rt.render_idle_tee_at_center(gfx, &config, &ri, pos, emote, dir, alpha);
                }
            }

            fn render_race_flag(&mut self, gfx: &mut Graphics, x: f32, y: f32, size: f32, alpha: f32) {
                if let Some(tex) = self
                    .ctx
                    .gs
                    .image_textures
                    .get(renet_protocol::data::IMAGE_RACEFLAG as usize)
                    .copied()
                {
                    gfx.texture_set(tex);
                    gfx.quads_begin();
                    gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
                    gfx.set_color_rgba(1.0, 1.0, 1.0, alpha);
                    gfx.quads_draw_tl(&[QuadItem::new(x, y, size, size)]);
                    gfx.quads_end();
                }
            }

            fn render_weapon(
                &mut self,
                gfx: &mut Graphics,
                weapon: i32,
                x: f32,
                y: f32,
                size: f32,
                alpha: f32,
            ) {
                let Ok(idx) = usize::try_from(weapon) else {
                    return;
                };
                if let (Some(&tex), Some(spec)) = (
                    self.ctx.gs.game_skin.sprite_weapons.get(idx),
                    DATA.weapons.id.get(idx),
                ) {
                    let scale = Graphics::sprite_scale_of(spec.sprite_body);
                    let max_dim = scale.x.max(scale.y).max(0.001);
                    let w = size * (scale.x / max_dim);
                    let h = size * (scale.y / max_dim);
                    gfx.texture_set(tex);
                    gfx.quads_begin();
                    gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
                    gfx.set_color_rgba(1.0, 1.0, 1.0, alpha);
                    gfx.quads_draw_tl(&[QuadItem::new(x - w * 0.5, y - h * 0.5, w, h)]);
                    gfx.quads_end();
                }
            }
        }

        let cfg_ext = ctx.gs.extented.clone();
        let show_fps = if renet_video::is_current() {
            0
        } else {
            ctx.config().cl_showfps
        };
        let show_pred = ctx.config().cl_showpred;
        let base_top_y = 5.0
            + if show_fps != 0 { 16.7 } else { 0.0 }
            + if show_pred != 0 { 16.7 } else { 0.0 };
        let dt_s = ctx.client.render_frame_time().max(0.0);

        let mut center = std::mem::take(&mut ctx.gs.notifications);
        {
            let mut gfx = gfx_rc.borrow_mut();
            let mut text = text_rc.borrow_mut();
            let host = &mut HudNotifyHost { ctx };
            renet_extented::render_notifications(
                &mut gfx,
                &mut text,
                &cfg_ext,
                &mut center,
                host,
                self.width,
                base_top_y,
                dt_s,
            );
        }
        ctx.gs.notifications = center;
    }

    fn render_mention_bubbles(&self, ctx: &mut Ctx<'_>) {
        if ctx.gs.extented.mention_bubbles == 0 || ctx.gs.mention_bubbles.is_empty() {
            return;
        }
        let Some(text_rc) = ctx.media.text.clone() else {
            return;
        };
        let gfx_rc = ctx.media.graphics.clone();
        let rt_rc = ctx.media.render_tools.clone();

        let ext = ctx.gs.extented.clone();
        let font_size = ext.mention_bubbles_size.clamp(6, 30) as f32;
        let tee_size = font_size * (7.0 / 6.0);
        let bubble_height = font_size.max(tee_size) + 8.0;
        let gap = 3.0;
        let duration_s = ext.mention_bubbles_duration.clamp(1, 15) as f32;
        let now_s = renet_net::time::time_get() as f64 / renet_net::time::time_freq().max(1) as f64;
        let dt_s = ctx.client.render_frame_time();

        let frames = ctx.gs.mention_bubbles.step_and_collect(
            now_s,
            dt_s,
            duration_s,
            bubble_height,
            gap,
        );
        if frames.is_empty() {
            return;
        }

        let cfg = ctx.config();
        let old_chat = cfg.cl_chat_old != 0;
        let team_colors = cfg.cl_chat_teamcolors != 0;
        let bg_packed = cfg.cl_chat_background_color;
        let msg_team_packed = cfg.cl_message_team_color;
        let msg_highlight_packed = cfg.cl_message_highlight_color;
        let render_cfg = crate::components::map_layers::render_config(ctx);

        let max_bubble_width = self.width * 0.62;
        let center_x = self.width * (ext.mention_bubbles_x.clamp(0, 100) as f32 / 100.0);
        let anchor_y = self.height * (ext.mention_bubbles_y.clamp(0, 100) as f32 / 100.0);

        let mut gfx = gfx_rc.borrow_mut();
        let mut text = text_rc.borrow_mut();
        let rt = rt_rc.borrow();
        text.set_font_preset(FontPreset::DefaultFont);
        let colon_w = text.text_width(&mut gfx, font_size, ": ", None, -1.0, 0);

        for b in &frames {
            let masked_name = crate::gameclient::mask_identity_str(ctx, &b.name);
            let masked_text = crate::gameclient::mask_identity_str(ctx, &b.text);
            let name_w = text.text_width(&mut gfx, font_size, &masked_name, None, -1.0, 0);
            let msg_w = text.text_width(&mut gfx, font_size, &masked_text, None, -1.0, 0);
            let text_offset = if old_chat || b.client_id < 0 {
                7.0
            } else {
                tee_size + 8.0
            };
            let bubble_w = (text_offset + name_w + colon_w + msg_w + 14.0).clamp(40.0, max_bubble_width);
            let y = anchor_y + b.y_offset;
            let x = center_x - bubble_w * 0.5;

            if !old_chat {
                let bg = renet_console::ColorHSLA::from_packed(bg_packed, true).to_rgba();
                gfx.draw_rect(
                    x,
                    y,
                    bubble_w,
                    bubble_height,
                    rgba(bg.x, bg.y, bg.z, bg.a * b.alpha),
                    Corners::ALL,
                    4.0,
                );
            }

            let mut text_x = x + 7.0;
            if !old_chat
                && b.client_id >= 0
                && let Some(rt_ref) = rt.as_ref()
            {
                let mut ri = ctx.gs.clients[b.client_id as usize].render_info;
                crate::gameclient::apply_identity_hide_tee(ctx, b.client_id, &mut ri);
                ri.size = tee_size;
                rt_ref.render_idle_tee_at_center(
                    &mut gfx,
                    &render_cfg,
                    &ri,
                    GVec2::new(x + tee_size * 0.5 + 3.0, y + bubble_height * 0.5),
                    EMOTE_NORMAL,
                    GVec2::new(1.0, 0.1),
                    b.alpha,
                );
                text_x = x + tee_size + 7.0;
            }

            let name_color = if b.is_team {
                let c = renet_console::ColorHSLA::from_packed(msg_team_packed, false).to_rgba();
                rgba(c.x, c.y, c.z, b.alpha)
            } else if b.client_id >= 0
                && team_colors
                && ctx.gs.teams.team(b.client_id) != 0
            {
                let c = crate::gameclient::get_dd_team_color(ctx.gs.teams.team(b.client_id), 0.75);
                rgba(c.x, c.y, c.z, b.alpha)
            } else if b.is_whisper {
                rgba(1.0, 0.5, 0.5, b.alpha)
            } else {
                rgba(0.8, 0.8, 0.8, b.alpha)
            };

            text.set_text_color(name_color);
            text.text(&mut gfx, text_x, y + 4.0, font_size, &masked_name, -1.0);
            text_x += name_w;
            text.text(&mut gfx, text_x, y + 4.0, font_size, ": ", -1.0);
            text_x += colon_w;

            let msg_packed = if b.is_team {
                msg_team_packed
            } else {
                msg_highlight_packed
            };
            let mc = renet_console::ColorHSLA::from_packed(msg_packed, false).to_rgba();
            text.set_text_color(rgba(mc.x, mc.y, mc.z, b.alpha));
            let avail_w = (x + bubble_w - 7.0 - text_x).max(0.0);
            text.text(&mut gfx, text_x, y + 4.0, font_size, &masked_text, avail_w);
        }
        text.set_text_color(DEFAULT_TEXT_COLOR);
    }
}

pub(crate) fn collect_team_freeze_entries(
    gs: &crate::state::GameState,
    local_team: i32,
) -> (Vec<renet_extented::FrozenTeeEntry>, usize) {
    let mut entries = Vec::new();
    let mut num_frozen = 0usize;
    for cid in 0..MAX_CLIENTS {
        let idx = cid as usize;
        if !gs.snap.characters[idx].active || gs.snap.player_infos[idx].is_none() {
            continue;
        }
        if gs.teams.team(cid) != local_team {
            continue;
        }
        let c = &gs.clients[idx];
        let ch = &gs.snap.characters[idx];
        let frozen = if cid == gs.local_ids[0] || cid == gs.local_ids[1] {
            c.predicted.freeze_end != 0
        } else {
            c.freeze_end != 0 || (ch.has_extended_data && ch.extended_data.freeze_end != 0)
        };
        if frozen {
            num_frozen += 1;
        }
        entries.push(renet_extented::FrozenTeeEntry {
            client_id: idx,
            frozen,
        });
    }
    (entries, num_frozen)
}

impl Component for Hud {
    crate::component_any!();

    fn on_window_resize(&mut self, ctx: &mut Ctx<'_>) {
        self.reset_hud_containers(ctx);
    }

    fn on_reset(&mut self, ctx: &mut Ctx<'_>) {
        self.time_cp_diff = 0.0;
        self.ddrace_time = 0;
        self.finish_time_last_received_tick = 0;
        self.time_cp_last_received_tick = 0;
        self.show_finish_time = false;
        self.player_record = [-1.0; 2];
        self.player_speed = [0; 2];
        self.last_player_speed_change = [SpeedChange::None; 2];
        self.last_spectator_count_tick = 0;
        self.ext_weapon_bar_anim.reset();
        self.ext_gores_hammer_toast.reset();
        self.ext_last_notify_anim.reset();

        self.reset_hud_containers(ctx);
    }

    fn on_init(&mut self, ctx: &mut Ctx<'_>) {
        self.on_reset(ctx);

        let gfx_rc = ctx.media.graphics.clone();
        let mut gfx = gfx_rc.borrow_mut();
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);

        self.hud_quad_container_index = gfx.create_quad_container(false);
        gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
        self.prepare_ammo_health_and_armor_quads(&mut gfx);

        // all cursors for the different weapons
        for i in 0..NUM_W {
            let s = Graphics::sprite_scale_of(DATA.weapons.id[i].sprite_cursor);
            self.cursor_offset[i] = gfx.quad_container_add_sprite_wh(
                self.hud_quad_container_index,
                64.0 * s.x,
                64.0 * s.y,
            );
        }

        // the flags
        self.flag_offset =
            gfx.quad_container_add_sprite_rect(self.hud_quad_container_index, 0.0, 0.0, 8.0, 16.0);

        self.prepare_player_state_quads(&mut gfx);

        gfx.quad_container_upload(self.hud_quad_container_index);
    }

    fn on_new_snapshot(&mut self, ctx: &mut Ctx<'_>) {
        let st = ctx.client.state();
        if st != ClientState::Online && st != ClientState::DemoPlayback {
            return;
        }
        let Some(gi) = ctx.gs.snap.game_info_obj else {
            return;
        };

        let mut client_id = -1;
        if ctx.gs.snap.local_character_id.is_some()
            && !ctx.gs.snap.spec_info.active
            && gi.game_state_flags & GAMESTATEFLAG_GAMEOVER == 0
        {
            client_id = ctx.gs.snap.local_client_id;
        } else if ctx.gs.snap.spec_info.active {
            client_id = ctx.gs.snap.spec_info.spectator_id;
        }

        if client_id == -1 {
            return;
        }

        let prev_char = ctx.gs.snap.characters[client_id as usize]
            .prev
            .character_core;
        let cur_char = ctx.gs.snap.characters[client_id as usize]
            .cur
            .character_core;
        let intra_tick = ctx.client.intra_game_tick(ctx.dummy());
        // `mix(ivec2, ivec2, float)`: the amount is truncated to an int
        let amount = intra_tick as i32;
        let mut vel = [
            prev_char
                .vel_x
                .wrapping_add((cur_char.vel_x.wrapping_sub(prev_char.vel_x)).wrapping_mul(amount)),
            prev_char
                .vel_y
                .wrapping_add((cur_char.vel_y.wrapping_sub(prev_char.vel_y)).wrapping_mul(amount)),
        ];

        let gc = crate::prediction::game_config(ctx.client.config());
        let gs = &mut *ctx.gs;
        if let Some(id) = gs.predicted_world.character_by_id(client_id) {
            let wctx = WorldCtx {
                collision: &mut gs.collision,
                tuning: &gs.tuning_list[..],
                config: &gc,
            };
            if gs.predicted_world.chr_is_grounded(&wctx, id) {
                vel[1] = 0;
            }
        }

        for i in 0..2 {
            let abs_vel = vel[i].wrapping_abs();
            if abs_vel > self.player_speed[i] {
                self.last_player_speed_change[i] = SpeedChange::Increase;
            }
            if abs_vel < self.player_speed[i] {
                self.last_player_speed_change[i] = SpeedChange::Decrease;
            }
            if abs_vel < 2 {
                self.last_player_speed_change[i] = SpeedChange::None;
            }
            self.player_speed[i] = abs_vel;
        }
    }

    fn on_render(&mut self, ctx: &mut Ctx<'_>) {
        let st = ctx.client.state();
        if st != ClientState::Online && st != ClientState::DemoPlayback {
            return;
        }
        if ctx.gs.snap.game_info_obj.is_none() {
            return;
        }
        if ctx.media.text.is_none() {
            return;
        }

        {
            let mut gfx = ctx.media.graphics.borrow_mut();
            self.width = 300.0 * gfx.screen_aspect();
            self.height = 300.0;
            gfx.map_screen_to_size(self.width, self.height);
        }

        let video = renet_video::is_current();
        if (video && ctx.config().cl_video_showhud != 0) || (!video && ctx.config().cl_showhud != 0)
        {
            self.render_hud(ctx);
        }
        {
            let world_aspect = renet_extented::stretch_aspect_for_scope(
                &ctx.gs.extented,
                renet_extented::StretchScope::World,
            );
            let hud_aspect = renet_extented::stretch_aspect_for_scope(
                &ctx.gs.extented,
                renet_extented::StretchScope::Hud,
            );
            ctx.media
                .graphics
                .borrow_mut()
                .set_aspect_override(world_aspect);
            self.render_cursor(ctx);
            ctx.media
                .graphics
                .borrow_mut()
                .set_aspect_override(hud_aspect);
        }
    }

    fn on_message(&mut self, ctx: &mut Ctx<'_>, msg: &NetMsg) {
        let dummy = ctx.dummy();
        match msg {
            NetMsg::SvDDRaceTime(NetMsgSvDDRaceTime {
                time,
                check,
                finish,
            })
            | NetMsg::SvDDRaceTimeLegacy(NetMsgSvDDRaceTimeLegacy {
                time,
                check,
                finish,
            }) => {
                self.ddrace_time = *time;

                self.show_finish_time = *finish != 0;

                if !self.show_finish_time {
                    self.time_cp_diff = *check as f32 / 100.0;
                    self.time_cp_last_received_tick = ctx.client.game_tick(dummy);
                } else {
                    self.finish_time_diff = *check as f32 / 100.0;
                    self.finish_time_last_received_tick = ctx.client.game_tick(dummy);
                }
            }
            NetMsg::SvRecordLegacy(m) if ctx.gs.game_info.ddrace_record_message => {
                // NETMSGTYPE_SV_RACETIME on old race servers
                self.ddrace_time = m.server_time_best; // First value: m_Time

                self.finish_time_last_received_tick = ctx.client.game_tick(dummy);

                if m.player_time_best != 0 {
                    // Second value: m_Check
                    self.time_cp_diff = m.player_time_best as f32 / 100.0;
                    self.time_cp_last_received_tick = ctx.client.game_tick(dummy);
                }
            }
            NetMsg::SvRecord(NetMsgSvRecord {
                player_time_best, ..
            }) => {
                // ignore m_ServerTimeBest, it's handled by the game client
                self.player_record[dummy] = *player_time_best as f32 / 100.0;
            }
            NetMsg::SvRecordLegacy(m) if ctx.gs.game_info.race_record_message => {
                self.player_record[dummy] = m.player_time_best as f32 / 100.0;
            }
            _ => {}
        }
    }
}
