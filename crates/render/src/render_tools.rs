//! `game/client/render.{h,cpp}` (`CRenderTools`, `CTeeRenderInfo`,
//! `CSkinDescriptor`) with the pieces of `game/client/animstate.{h,cpp}`
//! (`CAnimState`) and `game/client/skin.{h,cpp}` (skin textures and metrics)
//! that tee rendering needs.

use renet_graphics::{ColorRgba, Graphics, QuadItem, TextureHandle, Vec2};
use renet_protocol::data::{self, ANIM_BASE, ANIM_IDLE};
use renet_protocol::data_types::{AnimKeyframe, AnimSequence, Animation};
use renet_protocol::data7;
use renet_protocol::game::{EMOTE_ANGRY, EMOTE_BLINK, EMOTE_HAPPY, EMOTE_PAIN, EMOTE_SURPRISE};
use renet_protocol::game7::{
    NUM_SKINPARTS, SKINPART_BODY, SKINPART_DECORATION, SKINPART_EYES, SKINPART_FEET,
    SKINPART_MARKING,
};

use crate::color::{hsla_to_rgba, hsla_unpack, with_alpha};
use crate::config::RenderConfig;
use crate::render_map::{PI, max_f};

/// `NUM_DUMMIES`.
pub const NUM_DUMMIES: usize = 2;
/// `MAX_SKIN_LENGTH`.
pub const MAX_SKIN_LENGTH: usize = 24;
/// `protocol7::MAX_SKIN_LENGTH`.
pub const MAX_SKIN_LENGTH7: usize = 24;
const NUM_PARTS: usize = NUM_SKINPARTS as usize;

/// `TEE_EFFECT_FROZEN`.
pub const TEE_EFFECT_FROZEN: i32 = 1;
/// `TEE_NO_WEAPON`.
pub const TEE_NO_WEAPON: i32 = 2;
/// `TEE_EFFECT_SPARKLE`.
pub const TEE_EFFECT_SPARKLE: i32 = 4;

/// `IGraphics::SPRITE_FLAG_FLIP_X`.
const SPRITE_FLAG_FLIP_X: i32 = 2;

/// `ColorHSLA::DARKEST_LGT`.
const DARKEST_LGT: f32 = 0.5;

// ---------------------------------------------------------------------------
// animation state

/// `CAnimState`: the body, feet and attachment keyframes of a tee.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AnimState {
    pub body: AnimKeyframe,
    pub back_foot: AnimKeyframe,
    pub front_foot: AnimKeyframe,
    pub attach: AnimKeyframe,
}

const ZERO_FRAME: AnimKeyframe = AnimKeyframe {
    time: 0.0,
    x: 0.0,
    y: 0.0,
    angle: 0.0,
};

impl Default for AnimState {
    /// A state of zeros (the original leaves a fresh state uninitialized).
    fn default() -> Self {
        AnimState {
            body: ZERO_FRAME,
            back_foot: ZERO_FRAME,
            front_foot: ZERO_FRAME,
            attach: ZERO_FRAME,
        }
    }
}

fn mix(a: f32, b: f32, amount: f32) -> f32 {
    a + (b - a) * amount
}

/// `AnimSeqEval`: the keyframe of `seq` at `time`; leaves `frame` unchanged
/// when `time` is outside the frames.
fn anim_seq_eval(seq: &AnimSequence, time: f32, frame: &mut AnimKeyframe) {
    match seq.frames.len() {
        0 => *frame = ZERO_FRAME,
        1 => *frame = seq.frames[0],
        _ => {
            for w in seq.frames.windows(2) {
                let (f1, f2) = (&w[0], &w[1]);
                if f1.time <= time && f2.time >= time {
                    let blend = (time - f1.time) / (f2.time - f1.time);
                    frame.time = time;
                    frame.x = mix(f1.x, f2.x, blend);
                    frame.y = mix(f1.y, f2.y, blend);
                    frame.angle = mix(f1.angle, f2.angle, blend);
                    break;
                }
            }
        }
    }
}

/// `AnimAddKeyframe`.
fn anim_add_keyframe(seq: &mut AnimKeyframe, added: &AnimKeyframe, amount: f32) {
    seq.x += added.x * amount;
    seq.y += added.y * amount;
    seq.angle += added.angle * amount;
}

impl AnimState {
    /// `Set`.
    pub fn set(&mut self, anim: &Animation, time: f32) {
        anim_seq_eval(&anim.body, time, &mut self.body);
        anim_seq_eval(&anim.back_foot, time, &mut self.back_foot);
        anim_seq_eval(&anim.front_foot, time, &mut self.front_foot);
        anim_seq_eval(&anim.attach, time, &mut self.attach);
    }

    /// `Add`.
    pub fn add(&mut self, anim: &Animation, time: f32, amount: f32) {
        let mut added = AnimState::default();
        added.set(anim, time);
        anim_add_keyframe(&mut self.body, &added.body, amount);
        anim_add_keyframe(&mut self.back_foot, &added.back_foot, amount);
        anim_add_keyframe(&mut self.front_foot, &added.front_foot, amount);
        anim_add_keyframe(&mut self.attach, &added.attach, amount);
    }

    /// `GetIdle`: the base animation plus the idle animation at time 0.
    pub fn idle() -> AnimState {
        let mut state = AnimState::default();
        state.set(&data::DATA.animations[ANIM_BASE as usize], 0.0);
        state.add(&data::DATA.animations[ANIM_IDLE as usize], 0.0, 1.0);
        state
    }
}

// ---------------------------------------------------------------------------
// skins

/// `CSkin::CSkinTextures`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkinTextures {
    pub body: TextureHandle,
    pub body_outline: TextureHandle,
    pub feet: TextureHandle,
    pub feet_outline: TextureHandle,
    pub hands: TextureHandle,
    pub hands_outline: TextureHandle,
    pub eyes: [TextureHandle; 6],
}

impl SkinTextures {
    /// `Reset`.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// `Unload`.
    pub fn unload(&mut self, gfx: &mut Graphics) {
        gfx.unload_texture(&mut self.body);
        gfx.unload_texture(&mut self.body_outline);
        gfx.unload_texture(&mut self.feet);
        gfx.unload_texture(&mut self.feet_outline);
        gfx.unload_texture(&mut self.hands);
        gfx.unload_texture(&mut self.hands_outline);
        for eye in &mut self.eyes {
            gfx.unload_texture(eye);
        }
    }
}

/// `CSkin::CSkinMetricVariable`: the bounding box of a skin part in its image
/// (`m_Width`, `m_Height` and `m_MaxWidth`, `m_MaxHeight` only grow and
/// `m_OffsetX`, `m_OffsetY` only shrink when assigned, see the setters).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SkinMetricVariable {
    pub width: i32,
    pub height: i32,
    pub offset_x: i32,
    pub offset_y: i32,
    pub max_width: i32,
    pub max_height: i32,
}

impl Default for SkinMetricVariable {
    /// `Reset`: sizes `INT_MIN`, offsets `INT_MAX`.
    fn default() -> Self {
        SkinMetricVariable {
            width: i32::MIN,
            height: i32::MIN,
            offset_x: i32::MAX,
            offset_y: i32::MAX,
            max_width: i32::MIN,
            max_height: i32::MIN,
        }
    }
}

impl SkinMetricVariable {
    /// `Reset`.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    /// `CSkinMetricVariableSize::operator=`: keeps the maximum.
    pub fn assign_size(target: &mut i32, value: i32) {
        *target = (*target).max(value);
    }
    /// `CSkinMetricVariableInt::operator=`: keeps the minimum.
    pub fn assign_offset(target: &mut i32, value: i32) {
        *target = (*target).min(value);
    }
    /// `WidthNormalized`.
    pub fn width_normalized(&self) -> f32 {
        self.width as f32 / self.max_width as f32
    }
    /// `HeightNormalized`.
    pub fn height_normalized(&self) -> f32 {
        self.height as f32 / self.max_height as f32
    }
    /// `OffsetXNormalized`.
    pub fn offset_x_normalized(&self) -> f32 {
        self.offset_x as f32 / self.max_width as f32
    }
    /// `OffsetYNormalized`.
    pub fn offset_y_normalized(&self) -> f32 {
        self.offset_y as f32 / self.max_height as f32
    }
}

/// `CSkin::CSkinMetrics`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SkinMetrics {
    pub body: SkinMetricVariable,
    pub feet: SkinMetricVariable,
}

impl SkinMetrics {
    /// `Reset`.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// The parts of `CSkin` that `CTeeRenderInfo::Apply` copies.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Skin {
    pub original_skin: SkinTextures,
    pub colorable_skin: SkinTextures,
    pub blood_color: ColorRgba,
    pub metrics: SkinMetrics,
}

/// `CSkinDescriptor::CSixup`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SkinDescriptorSixup {
    /// `m_aaSkinPartNames` (compared as C strings).
    pub skin_part_names: [String; NUM_PARTS],
    pub bot_decoration: bool,
    pub xmas_hat: bool,
}

impl SkinDescriptorSixup {
    /// `Reset`.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// `CSkinDescriptor`: which skin a tee uses (0.6 name and/or 0.7 parts).
#[derive(Clone, Debug, Default)]
pub struct SkinDescriptor {
    pub flags: u32,
    pub skin_name: String,
    pub sixup: [SkinDescriptorSixup; NUM_DUMMIES],
}

impl SkinDescriptor {
    /// `FLAG_SIX`.
    pub const FLAG_SIX: u32 = 1;
    /// `FLAG_SEVEN`.
    pub const FLAG_SEVEN: u32 = 2;

    /// `CSkinDescriptor()`.
    pub fn new() -> Self {
        Self::default()
    }
    /// `Reset`.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    /// `IsValid`.
    pub fn is_valid(&self) -> bool {
        self.flags & (Self::FLAG_SIX | Self::FLAG_SEVEN) != 0
    }
}

impl PartialEq for SkinDescriptor {
    /// `operator==`: only the parts the flags select are compared.
    fn eq(&self, other: &Self) -> bool {
        if self.flags != other.flags {
            return false;
        }
        if self.flags & Self::FLAG_SIX != 0 && self.skin_name != other.skin_name {
            return false;
        }
        if self.flags & Self::FLAG_SEVEN != 0 && self.sixup != other.sixup {
            return false;
        }
        true
    }
}

/// `CTeeRenderInfo::CSixup`: the 0.7 skin part textures and colours.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TeeRenderInfoSixup {
    pub original_textures: [TextureHandle; NUM_PARTS],
    pub colorable_textures: [TextureHandle; NUM_PARTS],
    pub use_custom_colors: [bool; NUM_PARTS],
    pub colors: [ColorRgba; NUM_PARTS],
    pub blood_color: ColorRgba,
    pub hat_texture: TextureHandle,
    pub bot_texture: TextureHandle,
    pub hat_sprite_index: i32,
    pub bot_color: ColorRgba,
}

impl Default for TeeRenderInfoSixup {
    fn default() -> Self {
        let white = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
        TeeRenderInfoSixup {
            original_textures: [TextureHandle::default(); NUM_PARTS],
            colorable_textures: [TextureHandle::default(); NUM_PARTS],
            use_custom_colors: [false; NUM_PARTS],
            colors: [white; NUM_PARTS],
            blood_color: white,
            hat_texture: TextureHandle::default(),
            bot_texture: TextureHandle::default(),
            hat_sprite_index: 0,
            bot_color: ColorRgba::new(0.0, 0.0, 0.0, 0.0),
        }
    }
}

impl TeeRenderInfoSixup {
    /// `Reset`.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    /// `PartTexture`.
    pub fn part_texture(&self, part: i32) -> TextureHandle {
        let p = part as usize;
        if self.use_custom_colors[p] {
            self.colorable_textures[p]
        } else {
            self.original_textures[p]
        }
    }
}

/// `CTeeRenderInfo`: how to draw a tee.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TeeRenderInfo {
    pub original_render_skin: SkinTextures,
    pub colorable_render_skin: SkinTextures,
    pub skin_metrics: SkinMetrics,
    pub custom_colored_skin: bool,
    pub blood_color: ColorRgba,
    pub color_body: ColorRgba,
    pub color_feet: ColorRgba,
    pub size: f32,
    pub stretch: Vec2,
    pub got_air_jump: bool,
    pub tee_render_flags: i32,
    pub feet_flipped: bool,
    pub sixup: [TeeRenderInfoSixup; NUM_DUMMIES],
}

impl Default for TeeRenderInfo {
    /// `CTeeRenderInfo()` (`Reset`).
    fn default() -> Self {
        let white = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
        TeeRenderInfo {
            original_render_skin: SkinTextures::default(),
            colorable_render_skin: SkinTextures::default(),
            skin_metrics: SkinMetrics::default(),
            custom_colored_skin: false,
            blood_color: white,
            color_body: white,
            color_feet: white,
            size: 1.0,
            stretch: Vec2::new(1.0, 1.0),
            got_air_jump: true,
            tee_render_flags: 0,
            feet_flipped: false,
            sixup: [TeeRenderInfoSixup::default(); NUM_DUMMIES],
        }
    }
}

impl TeeRenderInfo {
    pub fn new() -> Self {
        Self::default()
    }
    /// `Reset`.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    /// `Apply(const CSkin *)`.
    pub fn apply(&mut self, skin: &Skin) {
        self.original_render_skin = skin.original_skin;
        self.colorable_render_skin = skin.colorable_skin;
        self.blood_color = skin.blood_color;
        self.skin_metrics = skin.metrics;
    }
    /// `ApplySkin`.
    pub fn apply_skin(&mut self, other: &TeeRenderInfo) {
        self.original_render_skin = other.original_render_skin;
        self.colorable_render_skin = other.colorable_render_skin;
        self.blood_color = other.blood_color;
        self.skin_metrics = other.skin_metrics;
    }
    /// `ApplyColors`: packed HSL body and feet colours (lightness unclamped
    /// from `DARKEST_LGT`).
    pub fn apply_colors(&mut self, custom_colored_skin: bool, color_body: i32, color_feet: i32) {
        self.custom_colored_skin = custom_colored_skin;
        if custom_colored_skin {
            let convert = |packed: i32| {
                let (h, s, l, a) = hsla_unpack(packed as u32, false);
                hsla_to_rgba(h, s, DARKEST_LGT + l * (1.0 - DARKEST_LGT), a)
            };
            self.color_body = convert(color_body);
            self.color_feet = convert(color_feet);
        } else {
            self.color_body = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
            self.color_feet = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
        }
    }
    /// `Valid`.
    pub fn valid(&self) -> bool {
        if self.custom_colored_skin {
            self.colorable_render_skin.body.is_valid()
        } else {
            self.original_render_skin.body.is_valid()
        }
    }
}

// ---------------------------------------------------------------------------
// render tools

/// `CRenderTools`: tee rendering over the quad container created by `init`.
#[derive(Clone, Copy, Debug)]
pub struct RenderTools {
    tee_quad_container_index: i32,
}

/// `absolute`.
fn absolute(a: f32) -> f32 {
    if a < 0.0 { -a } else { a }
}

impl RenderTools {
    /// `Init`: creates the tee quad container (body, eyes and feet sprites).
    pub fn init(gfx: &mut Graphics) -> Self {
        let index = gfx.create_quad_container(false);
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);

        for _ in 0..2 {
            gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
            gfx.quad_container_add_sprite(index, 64.0);
        }
        for _ in 0..5 {
            gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
            gfx.quad_container_add_sprite(index, 64.0 * 0.4);
        }
        // feet
        for _ in 0..2 {
            gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
            gfx.quad_container_add_sprite_rect(index, -32.0, -16.0, 64.0, 32.0);
        }
        // mirrored feet
        for _ in 0..2 {
            gfx.quads_set_subset_free(1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, -1);
            gfx.quad_container_add_sprite_rect(index, -32.0, -16.0, 64.0, 32.0);
        }
        gfx.quad_container_upload(index);
        RenderTools {
            tee_quad_container_index: index,
        }
    }

    /// The tee quad container.
    pub fn tee_quad_container_index(&self) -> i32 {
        self.tee_quad_container_index
    }

    /// `RenderCursor`: the cursor image (`g_pData->m_aImages[IMAGE_CURSOR]`,
    /// `cursor_texture`) with its top left corner at `center`.
    pub fn render_cursor(
        &self,
        gfx: &mut Graphics,
        cursor_texture: TextureHandle,
        center: Vec2,
        size: f32,
    ) {
        gfx.wrap_clamp();
        gfx.texture_set(cursor_texture);
        gfx.quads_begin();
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
        gfx.quads_draw_tl(&[QuadItem::new(center.x, center.y, size, size)]);
        gfx.quads_end();
        gfx.wrap_normal();
    }

    /// `RenderIcon`: sprite `sprite_id` of the image whose texture is
    /// `image_texture` (`g_pData->m_aImages[ImageId].m_Id`) in `rect`
    /// (x, y, w, h), with a premultiplied colour if given.
    pub fn render_icon(
        &self,
        gfx: &mut Graphics,
        image_texture: TextureHandle,
        sprite_id: i32,
        rect: [f32; 4],
        color: Option<ColorRgba>,
    ) {
        gfx.texture_set(image_texture);
        gfx.quads_begin();
        gfx.select_sprite(sprite_id, 0);
        if let Some(c) = color {
            gfx.set_color_rgba(c.r * c.a, c.g * c.a, c.b * c.a, c.a);
        }
        gfx.quads_draw_tl(&[QuadItem::new(rect[0], rect[1], rect[2], rect[3])]);
        gfx.quads_end();
    }

    /// `GetRenderTeeAnimScaleAndBaseSize`: `(anim_scale, base_size)`.
    pub fn render_tee_anim_scale_and_base_size(info: &TeeRenderInfo) -> (f32, f32) {
        (info.size * 1.0 / 64.0, info.size)
    }

    /// `GetRenderTeeBodyScale`.
    fn render_tee_body_scale(config: &RenderConfig, base_size: f32) -> f32 {
        let body_scale = if config.cl_fat_skins != 0 {
            base_size * 1.3
        } else {
            base_size
        };
        body_scale / 64.0
    }

    /// `GetRenderTeeFeetScale`: `(width, height)`.
    fn render_tee_feet_scale(base_size: f32) -> (f32, f32) {
        (base_size / 64.0, (base_size / 2.0) / 32.0)
    }

    /// `GetRenderTeeBodySize`: `(offset, width, height)`.
    pub fn render_tee_body_size(
        config: &RenderConfig,
        _anim: &AnimState,
        info: &TeeRenderInfo,
    ) -> (Vec2, f32, f32) {
        let (_, base_size) = Self::render_tee_anim_scale_and_base_size(info);
        let body_scale = Self::render_tee_body_scale(config, base_size);
        let m = &info.skin_metrics.body;
        let width = m.width_normalized() * 64.0 * body_scale;
        let height = m.height_normalized() * 64.0 * body_scale;
        let offset = Vec2::new(
            m.offset_x_normalized() * 64.0 * body_scale,
            m.offset_y_normalized() * 64.0 * body_scale,
        );
        (offset, width, height)
    }

    /// `GetRenderTeeFeetSize`: `(offset, width, height)`.
    pub fn render_tee_feet_size(_anim: &AnimState, info: &TeeRenderInfo) -> (Vec2, f32, f32) {
        let (_, base_size) = Self::render_tee_anim_scale_and_base_size(info);
        let (scale_w, scale_h) = Self::render_tee_feet_scale(base_size);
        let m = &info.skin_metrics.feet;
        let width = m.width_normalized() * 64.0 * scale_w;
        let height = m.height_normalized() * 32.0 * scale_h;
        let offset = Vec2::new(
            m.offset_x_normalized() * 64.0 * scale_w,
            m.offset_y_normalized() * 32.0 * scale_h,
        );
        (offset, width, height)
    }

    /// `GetRenderTeeOffsetToRenderedTee`: the offset that centers the
    /// rendered tee (only y is computed).
    pub fn render_tee_offset_to_rendered_tee(
        config: &RenderConfig,
        anim: &AnimState,
        info: &TeeRenderInfo,
    ) -> Vec2 {
        if info.sixup[config.cl_dummy as usize]
            .part_texture(SKINPART_BODY)
            .is_valid()
        {
            return Vec2::new(0.0, info.size * 0.12);
        }

        let (anim_scale, base_size) = Self::render_tee_anim_scale_and_base_size(info);
        let body_pos = Vec2::new(anim.body.x, anim.body.y) * anim_scale;
        let assumed_scale = base_size / 64.0;

        // the lowest foot
        let front = &anim.front_foot;
        let feet_pos = Vec2::new(front.x * anim_scale, front.y * anim_scale);
        let feet_pos = Vec2::new(feet_pos.x, max_f(feet_pos.y, anim.back_foot.y * anim_scale));

        let (body_offset, _, body_height) = Self::render_tee_body_size(config, anim, info);

        // -32 is the assumed min relative position of the quad
        let mut min_y = -32.0 * assumed_scale;
        // the body position shifts the body away from the center
        min_y += body_pos.y;
        // the actual body is smaller, it does not fill the skin image
        min_y += body_offset.y;

        let (feet_offset, _, feet_height) = Self::render_tee_feet_size(anim, info);

        // MaxY builds up from MinY; the feet if they reach lower than the body
        let mut max_y = min_y + body_height;
        max_y = max_f(
            max_y,
            (-16.0 * assumed_scale + feet_pos.y) + feet_offset.y + feet_height,
        );

        let full_height = max_y - min_y;
        let mid_of_rendered = min_y + full_height / 2.0;
        // negative, the offset is added
        Vec2::new(0.0, -mid_of_rendered)
    }

    /// `RenderTee`: a 0.7 tee if its body part has a texture, else a 0.6 tee.
    #[allow(clippy::too_many_arguments)]
    pub fn render_tee(
        &self,
        gfx: &mut Graphics,
        config: &RenderConfig,
        anim: &AnimState,
        info: &TeeRenderInfo,
        emote: i32,
        dir: Vec2,
        pos: Vec2,
        alpha: f32,
    ) {
        if info.sixup[config.cl_dummy as usize]
            .part_texture(SKINPART_BODY)
            .is_valid()
        {
            self.render_tee7(gfx, config, anim, info, emote, dir, pos, alpha);
        } else {
            self.render_tee6(gfx, config, anim, info, emote, dir, pos, alpha);
        }
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
        gfx.quads_set_rotation(0.0);
    }

    /// `RenderIdleTeeAtCenter`.
    #[allow(clippy::too_many_arguments)]
    pub fn render_idle_tee_at_center(
        &self,
        gfx: &mut Graphics,
        config: &RenderConfig,
        info: &TeeRenderInfo,
        center: Vec2,
        emote: i32,
        dir: Vec2,
        alpha: f32,
    ) {
        let idle = AnimState::idle();
        let offset = Self::render_tee_offset_to_rendered_tee(config, &idle, info);
        self.render_tee(
            gfx,
            config,
            &idle,
            info,
            emote,
            dir,
            center + Vec2::new(0.0, offset.y),
            alpha,
        );
    }

    /// `RenderTee7`.
    #[allow(clippy::too_many_arguments)]
    fn render_tee7(
        &self,
        gfx: &mut Graphics,
        config: &RenderConfig,
        anim: &AnimState,
        info: &TeeRenderInfo,
        mut emote: i32,
        direction: Vec2,
        position: Vec2,
        alpha: f32,
    ) {
        let sixup = &info.sixup[config.cl_dummy as usize];
        let is_bot = sixup.bot_texture.is_valid();
        let body_rotation = anim.body.angle * PI * 2.0;
        let sx = info.stretch.x;
        let sy = info.stretch.y;

        // first pass the outline, second pass the filling
        for pass in 0..2 {
            let outline = pass == 0;
            for filling in 0..2 {
                let anim_scale = info.size * 1.0 / 64.0;
                let base_size = info.size;
                if filling == 1 {
                    let body_pos =
                        position + Vec2::new(anim.body.x * sx, anim.body.y * sy) * anim_scale;
                    let body_item = QuadItem::new(body_pos.x, body_pos.y, base_size * sx, base_size * sy);

                    if is_bot && !outline {
                        // x+0.66, y+0.66 to correct a rendering bug
                        let bot_item = QuadItem::new(
                            body_pos.x + (2.0 / 3.0) * anim_scale * sx,
                            body_pos.y + (-16.0 + 2.0 / 3.0) * anim_scale * sy,
                            base_size * sx,
                            base_size * sy,
                        );
                        // bot background
                        gfx.texture_set(sixup.bot_texture);
                        gfx.quads_begin();
                        gfx.set_color_rgba(1.0, 1.0, 1.0, alpha);
                        gfx.select_sprite7(data7::SPRITE_TEE_BOT_BACKGROUND, 0);
                        gfx.quads_draw(&mut [bot_item]);
                        gfx.quads_end();

                        // bot foreground
                        gfx.texture_set(sixup.bot_texture);
                        gfx.quads_begin();
                        gfx.set_color_rgba(1.0, 1.0, 1.0, alpha);
                        gfx.select_sprite7(data7::SPRITE_TEE_BOT_FOREGROUND, 0);
                        gfx.quads_draw(&mut [bot_item]);
                        gfx.set_color(with_alpha(sixup.bot_color, alpha));
                        gfx.select_sprite7(data7::SPRITE_TEE_BOT_GLOW, 0);
                        gfx.quads_draw(&mut [bot_item]);
                        gfx.quads_end();
                    }

                    // decoration
                    let decoration = sixup.part_texture(SKINPART_DECORATION);
                    if decoration.is_valid() {
                        gfx.texture_set(decoration);
                        gfx.quads_begin();
                        gfx.quads_set_rotation(body_rotation);
                        gfx.set_color(with_alpha(
                            sixup.colors[SKINPART_DECORATION as usize],
                            alpha,
                        ));
                        gfx.select_sprite7(
                            if outline {
                                data7::SPRITE_TEE_DECORATION_OUTLINE
                            } else {
                                data7::SPRITE_TEE_DECORATION
                            },
                            0,
                        );
                        gfx.quads_draw(&mut [body_item]);
                        gfx.quads_end();
                    }

                    // body (behind the marking)
                    let body = sixup.part_texture(SKINPART_BODY);
                    gfx.texture_set(body);
                    gfx.quads_begin();
                    gfx.quads_set_rotation(body_rotation);
                    if outline {
                        gfx.set_color_rgba(1.0, 1.0, 1.0, alpha);
                        gfx.select_sprite7(data7::SPRITE_TEE_BODY_OUTLINE, 0);
                    } else {
                        gfx.set_color(with_alpha(sixup.colors[SKINPART_BODY as usize], alpha));
                        gfx.select_sprite7(data7::SPRITE_TEE_BODY, 0);
                    }
                    gfx.quads_draw(&mut [body_item]);
                    gfx.quads_end();

                    // marking
                    let marking = sixup.part_texture(SKINPART_MARKING);
                    if marking.is_valid() && !outline {
                        gfx.texture_set(marking);
                        gfx.quads_begin();
                        gfx.quads_set_rotation(body_rotation);
                        let c = sixup.colors[SKINPART_MARKING as usize];
                        gfx.set_color_rgba(c.r * c.a, c.g * c.a, c.b * c.a, c.a * alpha);
                        gfx.select_sprite7(data7::SPRITE_TEE_MARKING, 0);
                        gfx.quads_draw(&mut [body_item]);
                        gfx.quads_end();
                    }

                    // body (in front of the marking)
                    if !outline {
                        gfx.texture_set(body);
                        gfx.quads_begin();
                        gfx.quads_set_rotation(body_rotation);
                        gfx.set_color_rgba(1.0, 1.0, 1.0, alpha);
                        for t in 0..2 {
                            gfx.select_sprite7(
                                if t == 0 {
                                    data7::SPRITE_TEE_BODY_SHADOW
                                } else {
                                    data7::SPRITE_TEE_BODY_UPPER_OUTLINE
                                },
                                0,
                            );
                            gfx.quads_draw(&mut [body_item]);
                        }
                        gfx.quads_end();
                    }

                    // eyes
                    gfx.texture_set(sixup.part_texture(SKINPART_EYES));
                    gfx.quads_begin();
                    gfx.quads_set_rotation(body_rotation);
                    if is_bot {
                        gfx.set_color(with_alpha(sixup.bot_color, alpha));
                        emote = EMOTE_SURPRISE;
                    } else {
                        gfx.set_color(with_alpha(sixup.colors[SKINPART_EYES as usize], alpha));
                    }
                    if pass == 1 {
                        let sprite = match emote {
                            EMOTE_PAIN => data7::SPRITE_TEE_EYES_PAIN,
                            EMOTE_HAPPY => data7::SPRITE_TEE_EYES_HAPPY,
                            EMOTE_SURPRISE => data7::SPRITE_TEE_EYES_SURPRISE,
                            EMOTE_ANGRY => data7::SPRITE_TEE_EYES_ANGRY,
                            _ => data7::SPRITE_TEE_EYES_NORMAL,
                        };
                        gfx.select_sprite7(sprite, 0);

                        let eye_scale = base_size * 0.60;
                        let h = if emote == EMOTE_BLINK {
                            base_size * 0.15 / 2.0
                        } else {
                            eye_scale / 2.0
                        };
                        let offset =
                            Vec2::new(direction.x * 0.125, -0.05 + direction.y * 0.10) * base_size;
                        gfx.quads_draw(&mut [QuadItem::new(
                            body_pos.x + offset.x * sx,
                            body_pos.y + offset.y * sy,
                            eye_scale * sx,
                            h * sy,
                        )]);
                    }
                    gfx.quads_end();

                    // xmas hat
                    if !outline && sixup.hat_texture.is_valid() {
                        gfx.texture_set(sixup.hat_texture);
                        gfx.quads_begin();
                        gfx.quads_set_rotation(body_rotation);
                        gfx.set_color_rgba(1.0, 1.0, 1.0, alpha);
                        let flag = if direction.x < 0.0 {
                            SPRITE_FLAG_FLIP_X
                        } else {
                            0
                        };
                        let sprite = match sixup.hat_sprite_index {
                            0 => Some(data7::SPRITE_TEE_HATS_TOP1),
                            1 => Some(data7::SPRITE_TEE_HATS_TOP2),
                            2 => Some(data7::SPRITE_TEE_HATS_SIDE1),
                            3 => Some(data7::SPRITE_TEE_HATS_SIDE2),
                            _ => None,
                        };
                        if let Some(sprite) = sprite {
                            gfx.select_sprite7(sprite, flag);
                        }
                        gfx.quads_draw(&mut [body_item]);
                        gfx.quads_end();
                    }
                }

                // feet
                gfx.texture_set(sixup.part_texture(SKINPART_FEET));
                gfx.quads_begin();
                let foot = if filling != 0 {
                    &anim.front_foot
                } else {
                    &anim.back_foot
                };
                let w = base_size / 2.1;
                let h = w;
                gfx.quads_set_rotation(foot.angle * PI * 2.0);

                if outline {
                    gfx.set_color_rgba(1.0, 1.0, 1.0, alpha);
                    gfx.select_sprite7(data7::SPRITE_TEE_FOOT_OUTLINE, 0);
                } else {
                    let indicate = !info.got_air_jump && config.cl_airjumpindicator != 0;
                    let color_scale = if indicate { 0.5 } else { 1.0 };
                    let c = sixup.colors[SKINPART_FEET as usize];
                    gfx.set_color_rgba(
                        c.r * color_scale,
                        c.g * color_scale,
                        c.b * color_scale,
                        c.a * alpha,
                    );
                    gfx.select_sprite7(data7::SPRITE_TEE_FOOT, 0);
                }

                gfx.quads_draw(&mut [QuadItem::new(
                    position.x + foot.x * anim_scale * sx,
                    position.y + foot.y * anim_scale * sy,
                    w * sx,
                    h * sy,
                )]);
                gfx.quads_end();
            }
        }
    }

    /// `RenderTee6`.
    #[allow(clippy::too_many_arguments)]
    fn render_tee6(
        &self,
        gfx: &mut Graphics,
        config: &RenderConfig,
        anim: &AnimState,
        info: &TeeRenderInfo,
        emote: i32,
        direction: Vec2,
        position: Vec2,
        alpha: f32,
    ) {
        let skin = if info.custom_colored_skin {
            &info.colorable_render_skin
        } else {
            &info.original_render_skin
        };
        let container = self.tee_quad_container_index;

        let sx = info.stretch.x;
        let sy = info.stretch.y;

        // first pass the outline, second pass the filling
        for pass in 0..2 {
            let outline = pass == 0;
            for filling in 0..2 {
                let (anim_scale, base_size) = Self::render_tee_anim_scale_and_base_size(info);
                if filling == 1 {
                    gfx.quads_set_rotation(anim.body.angle * PI * 2.0);

                    // body
                    gfx.set_color_rgba(
                        info.color_body.r,
                        info.color_body.g,
                        info.color_body.b,
                        alpha,
                    );
                    let body_pos =
                        position + Vec2::new(anim.body.x * sx, anim.body.y * sy) * anim_scale;
                    let body_scale = Self::render_tee_body_scale(config, base_size);
                    gfx.texture_set(if outline {
                        skin.body_outline
                    } else {
                        skin.body
                    });
                    gfx.render_quad_container_as_sprite(
                        container,
                        outline as i32,
                        body_pos.x,
                        body_pos.y,
                        body_scale * sx,
                        body_scale * sy,
                    );

                    // eyes
                    if pass == 1 {
                        let quad_offset = 2;
                        let (eye_quad_offset, tee_eye) = match emote {
                            EMOTE_PAIN => {
                                (0, data::SPRITE_TEE_EYE_PAIN - data::SPRITE_TEE_EYE_NORMAL)
                            }
                            EMOTE_HAPPY => {
                                (1, data::SPRITE_TEE_EYE_HAPPY - data::SPRITE_TEE_EYE_NORMAL)
                            }
                            EMOTE_SURPRISE => (
                                2,
                                data::SPRITE_TEE_EYE_SURPRISE - data::SPRITE_TEE_EYE_NORMAL,
                            ),
                            EMOTE_ANGRY => {
                                (3, data::SPRITE_TEE_EYE_ANGRY - data::SPRITE_TEE_EYE_NORMAL)
                            }
                            _ => (4, 0),
                        };

                        let eye_scale = base_size * 0.40;
                        let h = if emote == EMOTE_BLINK {
                            base_size * 0.15
                        } else {
                            eye_scale
                        };
                        let eye_separation = (0.075 - 0.010 * absolute(direction.x)) * base_size;
                        let offset =
                            Vec2::new(direction.x * 0.125, -0.05 + direction.y * 0.10) * base_size;

                        gfx.texture_set(skin.eyes[tee_eye as usize]);
                        gfx.render_quad_container_as_sprite(
                            container,
                            quad_offset + eye_quad_offset,
                            body_pos.x + (-eye_separation + offset.x) * sx,
                            body_pos.y + offset.y * sy,
                            (eye_scale / (64.0 * 0.4)) * sx,
                            (h / (64.0 * 0.4)) * sy,
                        );
                        gfx.render_quad_container_as_sprite(
                            container,
                            quad_offset + eye_quad_offset,
                            body_pos.x + (eye_separation + offset.x) * sx,
                            body_pos.y + offset.y * sy,
                            (-eye_scale / (64.0 * 0.4)) * sx,
                            (h / (64.0 * 0.4)) * sy,
                        );
                    }
                }

                // feet
                let foot = if filling != 0 {
                    &anim.front_foot
                } else {
                    &anim.back_foot
                };
                let w = base_size;
                let h = base_size / 2.0;

                let mut quad_offset = 7;
                if direction.x < 0.0 && info.feet_flipped {
                    quad_offset += 2;
                }

                gfx.quads_set_rotation(foot.angle * PI * 2.0);

                let indicate = !info.got_air_jump && config.cl_airjumpindicator != 0;
                let mut color_scale = 1.0;
                if !outline {
                    quad_offset += 1;
                    if indicate {
                        color_scale = 0.5;
                    }
                }

                gfx.set_color_rgba(
                    info.color_feet.r * color_scale,
                    info.color_feet.g * color_scale,
                    info.color_feet.b * color_scale,
                    alpha,
                );
                gfx.texture_set(if outline {
                    skin.feet_outline
                } else {
                    skin.feet
                });
                gfx.render_quad_container_as_sprite(
                    container,
                    quad_offset,
                    position.x + foot.x * anim_scale * sx,
                    position.y + foot.y * anim_scale * sy,
                    (w / 64.0) * sx,
                    (h / 32.0) * sy,
                );
            }
        }
    }

    /// `GetPingTextColor`: green to red over 0..300 ms.
    pub fn ping_text_color(latency: i32) -> ColorRgba {
        hsla_to_rgba(
            (300.0 - latency.clamp(0, 300) as f32) / 1000.0,
            1.0,
            0.5,
            1.0,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skin_descriptor_compares_only_selected_parts() {
        let mut a = SkinDescriptor::new();
        let mut b = SkinDescriptor::new();
        assert!(!a.is_valid());
        a.flags = SkinDescriptor::FLAG_SIX;
        b.flags = SkinDescriptor::FLAG_SIX;
        a.skin_name = "default".into();
        b.skin_name = "default".into();
        b.sixup[0].xmas_hat = true;
        assert_eq!(a, b);
        a.flags |= SkinDescriptor::FLAG_SEVEN;
        b.flags |= SkinDescriptor::FLAG_SEVEN;
        assert_ne!(a, b);
    }

    #[test]
    fn idle_state_is_base_plus_idle() {
        let idle = AnimState::idle();
        let mut s = AnimState::default();
        s.set(&data::DATA.animations[ANIM_BASE as usize], 0.0);
        s.add(&data::DATA.animations[ANIM_IDLE as usize], 0.0, 1.0);
        assert_eq!(idle, s);
    }
}
