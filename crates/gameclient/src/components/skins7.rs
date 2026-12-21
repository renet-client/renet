//! `CSkins7` (`components/skins7.cpp`): the 0.7 skin parts and skins.

use renet_engine::serde_json::{self, Map, Value};
use renet_engine::storage::{TYPE_ALL, TYPE_SAVE};
use renet_graphics::{ColorRgba, Graphics, TextureHandle};
use renet_render::render_tools::TeeRenderInfoSixup;

use crate::component::{Component, Ctx};
use crate::localization::localize;
use crate::state::NUM_SKINPARTS;

/// `HAT_NUM`, `HAT_OFFSET_SIDE`.
pub const HAT_NUM: i32 = 2;
pub const HAT_OFFSET_SIDE: i32 = 2;

/// `SKINFLAG_SPECIAL`, `SKINFLAG_STANDARD`.
pub const SKINFLAG_SPECIAL: i32 = 1 << 0;
pub const SKINFLAG_STANDARD: i32 = 1 << 1;

/// `NUM_COLOR_COMPONENTS`.
pub const NUM_COLOR_COMPONENTS: usize = 4;

/// `protocol7::SKINPART_*`.
pub const SKINPART_BODY: usize = 0;
pub const SKINPART_MARKING: usize = 1;
pub const SKINPART_DECORATION: usize = 2;
pub const SKINPART_HANDS: usize = 3;
pub const SKINPART_FEET: usize = 4;
pub const SKINPART_EYES: usize = 5;

/// `ColorHSLA::DARKEST_LGT7`.
pub const DARKEST_LGT7: f32 = 61.0 / 255.0;

/// `ms_apSkinPartNames`.
pub const SKIN_PART_NAMES: [&str; NUM_SKINPARTS] =
    ["body", "marking", "decoration", "hands", "feet", "eyes"];
/// `ms_apSkinPartNamesLocalized` (context "skins").
pub const SKIN_PART_NAMES_LOCALIZED: [&str; NUM_SKINPARTS] =
    ["Body", "Marking", "Decoration", "Hands", "Feet", "Eyes"];
/// `ms_apColorComponents`.
pub const COLOR_COMPONENTS: [&str; NUM_COLOR_COMPONENTS] = ["hue", "sat", "lgt", "alp"];

const SKINS_DIR: &str = "skins7";
/// `sizeof(CSkinPart::m_aName)`, `sizeof(CSkin::m_aName)`.
const NAME_SIZE: usize = 24;

/// `CSkins7::CSkinPart`.
#[derive(Clone, Debug)]
pub struct SkinPart {
    pub type_: usize,
    pub flags: i32,
    pub name: String,
    pub original_texture: TextureHandle,
    pub colorable_texture: TextureHandle,
    pub blood_color: ColorRgba,
}

impl SkinPart {
    /// `ApplyTo(SixupRenderInfo)`.
    pub fn apply_to(&self, info: &mut TeeRenderInfoSixup) {
        info.original_textures[self.type_] = self.original_texture;
        info.colorable_textures[self.type_] = self.colorable_texture;
        if self.type_ == SKINPART_BODY {
            info.blood_color = self.blood_color;
        }
    }
}

/// Where a skin's part lives: an index into the part list, or the
/// placeholder (`m_aPlaceholderSkinParts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PartRef {
    List(usize),
    Placeholder,
}

/// `CSkins7::CSkin`.
#[derive(Clone, Debug)]
pub struct Skin {
    pub flags: i32,
    pub name: String,
    pub parts: [PartRef; NUM_SKINPARTS],
    pub use_custom_colors: [i32; NUM_SKINPARTS],
    pub part_colors: [u32; NUM_SKINPARTS],
}

/// `str_comp_nocase(a, b) < 0` (ASCII).
fn less_nocase(a: &str, b: &str) -> bool {
    let la = a.bytes().map(|c| c.to_ascii_lowercase());
    let lb = b.bytes().map(|c| c.to_ascii_lowercase());
    la.lt(lb)
}

/// The skin variables of a dummy (`ms_apSkinNameVariables`,
/// `ms_apSkinVariables`, `ms_apUCCVariables`, `ms_apColorVariables`).
pub fn skin_name_var(cfg: &mut renet_console::Config, dummy: usize) -> &mut String {
    if dummy == 0 {
        &mut cfg.player7_skin
    } else {
        &mut cfg.dummy7_skin
    }
}

pub fn skin_part_var(cfg: &mut renet_console::Config, dummy: usize, part: usize) -> &mut String {
    match (dummy, part) {
        (0, SKINPART_BODY) => &mut cfg.player7_skin_body,
        (0, SKINPART_MARKING) => &mut cfg.player7_skin_marking,
        (0, SKINPART_DECORATION) => &mut cfg.player7_skin_decoration,
        (0, SKINPART_HANDS) => &mut cfg.player7_skin_hands,
        (0, SKINPART_FEET) => &mut cfg.player7_skin_feet,
        (0, _) => &mut cfg.player7_skin_eyes,
        (_, SKINPART_BODY) => &mut cfg.dummy7_skin_body,
        (_, SKINPART_MARKING) => &mut cfg.dummy7_skin_marking,
        (_, SKINPART_DECORATION) => &mut cfg.dummy7_skin_decoration,
        (_, SKINPART_HANDS) => &mut cfg.dummy7_skin_hands,
        (_, SKINPART_FEET) => &mut cfg.dummy7_skin_feet,
        (_, _) => &mut cfg.dummy7_skin_eyes,
    }
}

pub fn ucc_var(cfg: &mut renet_console::Config, dummy: usize, part: usize) -> &mut i32 {
    match (dummy, part) {
        (0, SKINPART_BODY) => &mut cfg.player7_use_custom_color_body,
        (0, SKINPART_MARKING) => &mut cfg.player7_use_custom_color_marking,
        (0, SKINPART_DECORATION) => &mut cfg.player7_use_custom_color_decoration,
        (0, SKINPART_HANDS) => &mut cfg.player7_use_custom_color_hands,
        (0, SKINPART_FEET) => &mut cfg.player7_use_custom_color_feet,
        (0, _) => &mut cfg.player7_use_custom_color_eyes,
        (_, SKINPART_BODY) => &mut cfg.dummy7_use_custom_color_body,
        (_, SKINPART_MARKING) => &mut cfg.dummy7_use_custom_color_marking,
        (_, SKINPART_DECORATION) => &mut cfg.dummy7_use_custom_color_decoration,
        (_, SKINPART_HANDS) => &mut cfg.dummy7_use_custom_color_hands,
        (_, SKINPART_FEET) => &mut cfg.dummy7_use_custom_color_feet,
        (_, _) => &mut cfg.dummy7_use_custom_color_eyes,
    }
}

pub fn color_var(cfg: &mut renet_console::Config, dummy: usize, part: usize) -> &mut u32 {
    match (dummy, part) {
        (0, SKINPART_BODY) => &mut cfg.player7_color_body,
        (0, SKINPART_MARKING) => &mut cfg.player7_color_marking,
        (0, SKINPART_DECORATION) => &mut cfg.player7_color_decoration,
        (0, SKINPART_HANDS) => &mut cfg.player7_color_hands,
        (0, SKINPART_FEET) => &mut cfg.player7_color_feet,
        (0, _) => &mut cfg.player7_color_eyes,
        (_, SKINPART_BODY) => &mut cfg.dummy7_color_body,
        (_, SKINPART_MARKING) => &mut cfg.dummy7_color_marking,
        (_, SKINPART_DECORATION) => &mut cfg.dummy7_color_decoration,
        (_, SKINPART_HANDS) => &mut cfg.dummy7_color_hands,
        (_, SKINPART_FEET) => &mut cfg.dummy7_color_feet,
        (_, _) => &mut cfg.dummy7_color_eyes,
    }
}

/// `DetermineBloodColor(PartType, Info)`.
fn determine_blood_color(part_type: usize, info: &renet_image::ImageInfo) -> ColorRgba {
    if part_type != SKINPART_BODY {
        return ColorRgba::new(1.0, 1.0, 1.0, 1.0);
    }

    let step = info.pixel_size();
    let pitch = info.width * step;
    let part_x = info.width / 2;
    let part_y = 0;
    let part_width = info.width / 2;
    let part_height = info.height / 2;

    let mut colors = [0i64; 3];
    for y in part_y..part_y + part_height {
        for x in part_x..part_x + part_width {
            let offset = y * pitch + x * step;
            if info.data[offset + 3] > 128 {
                for (c, color) in colors.iter_mut().enumerate() {
                    *color += info.data[offset + c] as i64;
                }
            }
        }
    }

    // `normalize(vec3(...))`
    let (x, y, z) = (colors[0] as f32, colors[1] as f32, colors[2] as f32);
    let divisor = (x * x + y * y + z * z).sqrt();
    if divisor == 0.0 {
        return ColorRgba::new(0.0, 0.0, 0.0, 1.0);
    }
    let l = 1.0 / divisor;
    ColorRgba::new(x * l, y * l, z * l, 1.0)
}

/// `CSkins7`.
pub struct Skins7 {
    last_refresh_time: i64,
    skin_parts: [Vec<SkinPart>; NUM_SKINPARTS],
    placeholder_skin_parts: [SkinPart; NUM_SKINPARTS],
    skins: Vec<Skin>,
    xmas_hat_texture: TextureHandle,
    bot_texture: TextureHandle,
}

impl Default for Skins7 {
    fn default() -> Self {
        Skins7 {
            last_refresh_time: 0,
            skin_parts: Default::default(),
            placeholder_skin_parts: std::array::from_fn(|part| SkinPart {
                type_: part,
                flags: SKINFLAG_STANDARD,
                name: "dummy".to_owned(),
                original_texture: TextureHandle::default(),
                colorable_texture: TextureHandle::default(),
                blood_color: ColorRgba::new(1.0, 1.0, 1.0, 1.0),
            }),
            skins: Vec::new(),
            xmas_hat_texture: TextureHandle::default(),
            bot_texture: TextureHandle::default(),
        }
    }
}

impl Skins7 {
    /// `IsSpecialSkin(pName)`.
    pub fn is_special_skin(name: &str) -> bool {
        name.starts_with("x_")
    }

    /// `LastRefreshTime()`.
    pub fn last_refresh_time(&self) -> i64 {
        self.last_refresh_time
    }

    /// `GetSkins()`.
    pub fn skins(&self) -> &[Skin] {
        &self.skins
    }

    /// `GetSkinParts(Part)`.
    pub fn skin_parts(&self, part: usize) -> &[SkinPart] {
        &self.skin_parts[part]
    }

    /// The part a [`PartRef`] of `part` points to.
    pub fn part(&self, part: usize, r: PartRef) -> &SkinPart {
        match r {
            PartRef::List(i) => &self.skin_parts[part][i],
            PartRef::Placeholder => &self.placeholder_skin_parts[part],
        }
    }

    /// `XmasHatTexture()`.
    pub fn xmas_hat_texture(&self) -> TextureHandle {
        self.xmas_hat_texture
    }

    /// `BotDecorationTexture()`.
    pub fn bot_decoration_texture(&self) -> TextureHandle {
        self.bot_texture
    }

    /// `LoadSkinPart(PartType, pName, DirType)`.
    fn load_skin_part(
        &mut self,
        gfx: &mut Graphics,
        debug: bool,
        part_type: usize,
        name: &str,
        dir_type: i32,
    ) -> bool {
        let stem = &name[..name.len() - ".png".len()];
        let part_name_size = stem.len();
        let part_name_count = stem.chars().count();
        if part_name_size >= renet_protocol::system7::MAX_SKIN_ARRAY_SIZE as usize
            || part_name_count > renet_protocol::system7::MAX_SKIN_LENGTH as usize
        {
            log::error!(target: "skins7", "Failed to load skin part '{}/{}': name too long", SKIN_PART_NAMES[part_type], name);
            return false;
        }

        let filename = format!("{SKINS_DIR}/{}/{name}", SKIN_PART_NAMES[part_type]);
        let Some(mut info) = gfx.load_png(&filename, dir_type) else {
            log::error!(target: "skins7", "Failed to load skin part '{}/{}': failed to load PNG file", SKIN_PART_NAMES[part_type], name);
            return false;
        };
        if !gfx.is_image_format_rgba(&filename, &info) {
            log::error!(target: "skins7", "Failed to load skin part '{}/{}': must be RGBA format", SKIN_PART_NAMES[part_type], name);
            return false;
        }

        let mut flags = 0;
        if Self::is_special_skin(name) {
            flags |= SKINFLAG_SPECIAL;
        }
        if dir_type != TYPE_SAVE {
            flags |= SKINFLAG_STANDARD;
        }
        let part_name = crate::util::str_copy(name, (part_name_size + 1).min(NAME_SIZE));
        let original_texture = gfx.load_texture_raw(&info, 0, Some(&filename));
        let blood_color = determine_blood_color(part_type, &info);
        renet_image::manipulation::convert_to_grayscale(&mut info);
        let colorable_texture = gfx.load_texture_raw_move(info, 0, Some(&filename));

        if debug {
            log::trace!(target: "skins7", "Loaded skin part '{}/{}'", SKIN_PART_NAMES[part_type], part_name);
        }
        self.skin_parts[part_type].push(SkinPart {
            type_: part_type,
            flags,
            name: part_name,
            original_texture,
            colorable_texture,
            blood_color,
        });
        true
    }

    /// `LoadSkin(pName, DirType)`.
    fn load_skin(
        &mut self,
        storage: &renet_engine::storage::Storage,
        debug: bool,
        name: &str,
        dir_type: i32,
    ) -> bool {
        let filename = format!("{SKINS_DIR}/{name}.json");
        let Some(file_data) = storage.read_file(&filename, dir_type) else {
            log::error!(target: "skins7", "Failed to read skin json file '{filename}'");
            return false;
        };

        let special_skin = Self::is_special_skin(name);
        let mut flags = 0;
        if special_skin {
            flags |= SKINFLAG_SPECIAL;
        }
        if dir_type != TYPE_SAVE {
            flags |= SKINFLAG_STANDARD;
        }

        let json = match renet_engine::parse_json(&file_data) {
            Ok(j) => j,
            Err(e) => {
                log::error!(target: "skins7", "Failed to parse skin json file '{filename}': {e}");
                return false;
            }
        };

        let Some(start) = json.get("skin").filter(|v| v.is_object()) else {
            log::error!(target: "skins7", "Failed to parse skin json file '{filename}': root must be an object");
            return false;
        };

        let mut skin = Skin {
            flags,
            name: crate::util::str_copy(name, NAME_SIZE),
            parts: [PartRef::Placeholder; NUM_SKINPARTS],
            use_custom_colors: [0; NUM_SKINPARTS],
            part_colors: [0; NUM_SKINPARTS],
        };

        for part_index in 0..NUM_SKINPARTS {
            skin.use_custom_colors[part_index] = 0;
            skin.part_colors[part_index] = (if part_index == SKINPART_MARKING {
                0xFF000000u32
            } else {
                0
            })
            .wrapping_add(0x00FF80);

            let Some(part) = start.get(SKIN_PART_NAMES[part_index]) else {
                skin.parts[part_index] = self.find_default_skin_part(part_index);
                continue;
            };
            if !part.is_object() {
                log::error!(target: "skins7", "Failed to parse skin json file '{filename}': attribute '{}' must specify an object", SKIN_PART_NAMES[part_index]);
                return false;
            }

            if let Some(filename_value) = part.get("filename").and_then(Value::as_str) {
                let part_file = c_str(filename_value);
                skin.parts[part_index] = self.find_skin_part(part_index, &part_file, special_skin);
            } else {
                log::error!(target: "skins7", "Failed to parse skin json file '{filename}': part '{}' attribute 'filename' must specify a string", SKIN_PART_NAMES[part_index]);
                return false;
            }

            let use_custom_colors = match part.get("custom_colors") {
                Some(Value::String(s)) => c_str(s) == "true",
                Some(Value::Bool(b)) => *b,
                _ => false,
            };
            skin.use_custom_colors[part_index] = use_custom_colors as i32;

            if !use_custom_colors {
                continue;
            }

            for (i, comp_name) in COLOR_COMPONENTS.iter().enumerate() {
                if part_index != SKINPART_MARKING && i == 3 {
                    continue;
                }

                if let Some(v) = part.get(comp_name).and_then(Value::as_i64) {
                    // `Component.u.integer << n` on the json_int_t (int64),
                    // stored into the unsigned
                    let c = &mut skin.part_colors[part_index];
                    *c = match i {
                        0 => ((*c as i64 & 0xFF00FFFF) | (v << 16)) as u32,
                        1 => ((*c as i64 & 0xFFFF00FF) | (v << 8)) as u32,
                        2 => ((*c as i64 & 0xFFFFFF00) | v) as u32,
                        _ => ((*c as i64 & 0x00FFFFFF) | (v << 24)) as u32,
                    };
                }
            }
        }

        if debug {
            log::trace!(target: "skins7", "Loaded skin '{}'", skin.name);
        }
        let pos = self
            .skins
            .partition_point(|s| less_nocase(&s.name, &skin.name));
        self.skins.insert(pos, skin);
        true
    }

    /// `Refresh(SkinLoadedCallback)`.
    pub fn refresh(&mut self, ctx: &mut Ctx<'_>, skin_loaded: &mut dyn FnMut(&mut Ctx<'_>)) {
        self.skins.clear();
        let debug = ctx.config().debug != 0;
        let storage = ctx.client.storage.clone();

        for part in 0..NUM_SKINPARTS {
            {
                let mut gfx = ctx.media.graphics.borrow_mut();
                for skin_part in &mut self.skin_parts[part] {
                    gfx.unload_texture(&mut skin_part.original_texture);
                    gfx.unload_texture(&mut skin_part.colorable_texture);
                }
            }
            self.skin_parts[part].clear();

            if part == SKINPART_MARKING || part == SKINPART_DECORATION {
                self.skin_parts[part].push(SkinPart {
                    type_: part,
                    flags: SKINFLAG_STANDARD,
                    name: String::new(),
                    original_texture: TextureHandle::default(),
                    colorable_texture: TextureHandle::default(),
                    blood_color: ColorRgba::new(1.0, 1.0, 1.0, 1.0),
                });
            }

            let dir = format!("{SKINS_DIR}/{}", SKIN_PART_NAMES[part]);
            let mut found = Vec::new();
            storage.list_directory(TYPE_ALL, &dir, &mut |name, is_dir, dir_type| {
                // `SkinPartScan`
                if !is_dir && name.ends_with(".png") {
                    found.push((name.to_owned(), dir_type));
                }
                false
            });
            for (name, dir_type) in found {
                {
                    let mut gfx = ctx.media.graphics.borrow_mut();
                    self.load_skin_part(&mut gfx, debug, part, &name, dir_type);
                }
                skin_loaded(ctx);
            }
        }

        let mut found = Vec::new();
        storage.list_directory(TYPE_ALL, SKINS_DIR, &mut |name, is_dir, dir_type| {
            // `SkinScan`
            if is_dir {
                return false;
            }
            let Some(skin_name) = name.strip_suffix(".json") else {
                return false;
            };
            if skin_name.len() >= NAME_SIZE || !renet_client::util::str_valid_filename(skin_name) {
                log::error!(target: "skins7", "Skin name is not valid: {skin_name}");
                log::error!(target: "skins7", "Skin names must be valid filenames shorter than {NAME_SIZE} characters.");
                return false;
            }
            found.push((skin_name.to_owned(), dir_type));
            false
        });
        for (name, dir_type) in found {
            self.load_skin(&storage, debug, &name, dir_type);
            skin_loaded(ctx);
        }

        {
            let mut gfx = ctx.media.graphics.borrow_mut();
            self.load_xmas_hat(&mut gfx, debug);
            self.load_bot_decoration(&mut gfx, debug);
        }
        skin_loaded(ctx);

        self.last_refresh_time = crate::components::menus::time_get_nanoseconds();
    }

    /// `LoadXmasHat()`.
    fn load_xmas_hat(&mut self, gfx: &mut Graphics, debug: bool) {
        gfx.unload_texture(&mut self.xmas_hat_texture);

        let filename = "skins7/xmas_hat.png";
        let loaded = gfx.load_png(filename, TYPE_ALL).and_then(|mut info| {
            (gfx.is_image_format_rgba(filename, &info)
                && gfx.check_image_divisibility(filename, &mut info, 1, 4, false))
            .then_some(info)
        });
        match loaded {
            Some(info) => {
                if debug {
                    log::trace!(target: "skins7", "Loaded xmas hat '{filename}'");
                }
                self.xmas_hat_texture = gfx.load_texture_raw_move(info, 0, Some(filename));
            }
            _ => {
                log::error!(target: "skins7", "Failed to load xmas hat '{filename}'");
            }
        }
    }

    /// `LoadBotDecoration()`.
    fn load_bot_decoration(&mut self, gfx: &mut Graphics, debug: bool) {
        gfx.unload_texture(&mut self.bot_texture);

        let filename = "skins7/bot.png";
        let loaded = gfx.load_png(filename, TYPE_ALL).and_then(|mut info| {
            (gfx.is_image_format_rgba(filename, &info)
                && gfx.check_image_divisibility(filename, &mut info, 12, 5, false))
            .then_some(info)
        });
        match loaded {
            Some(info) => {
                if debug {
                    log::trace!(target: "skins7", "Loaded bot decoration '{filename}'");
                }
                self.bot_texture = gfx.load_texture_raw_move(info, 0, Some(filename));
            }
            _ => {
                log::error!(target: "skins7", "Failed to load bot decoration '{filename}'");
            }
        }
    }

    /// `AddSkinFromConfigVariables(pName, Dummy)`.
    fn add_skin_from_config_variables(
        &mut self,
        cfg: &mut renet_console::Config,
        name: &str,
        dummy: usize,
    ) {
        if let Some(i) = self.skins.iter().position(|s| s.name == name) {
            self.skins.remove(i);
        }

        let mut new_skin = Skin {
            flags: 0,
            name: crate::util::str_copy(name, NAME_SIZE),
            parts: [PartRef::Placeholder; NUM_SKINPARTS],
            use_custom_colors: [0; NUM_SKINPARTS],
            part_colors: [0; NUM_SKINPARTS],
        };
        for part_index in 0..NUM_SKINPARTS {
            let part_name = skin_part_var(cfg, dummy, part_index).clone();
            new_skin.parts[part_index] = self.find_skin_part(part_index, &part_name, false);
            new_skin.use_custom_colors[part_index] = *ucc_var(cfg, dummy, part_index);
            new_skin.part_colors[part_index] = *color_var(cfg, dummy, part_index);
        }
        let pos = self
            .skins
            .partition_point(|s| less_nocase(&s.name, &new_skin.name));
        self.skins.insert(pos, new_skin);
        self.last_refresh_time = crate::components::menus::time_get_nanoseconds();
    }

    /// `RemoveSkin(pSkin)`.
    pub fn remove_skin(&mut self, storage: &renet_engine::storage::Storage, name: &str) -> bool {
        let path = format!("{SKINS_DIR}/{name}.json");
        if !storage.remove_file(&path, TYPE_SAVE) {
            return false;
        }

        let found = self.skins.iter().position(|s| s.name == name);
        let found = found.expect("Skin not found");
        self.skins.remove(found);
        self.last_refresh_time = crate::components::menus::time_get_nanoseconds();
        true
    }

    /// `FindSkinPartOrNullptr(Part, pName, AllowSpecialPart)`.
    pub fn find_skin_part_or_none(
        &self,
        part: usize,
        name: &str,
        allow_special_part: bool,
    ) -> Option<usize> {
        let i = self.skin_parts[part].iter().position(|p| p.name == name)?;
        if self.skin_parts[part][i].flags & SKINFLAG_SPECIAL != 0 && !allow_special_part {
            return None;
        }
        Some(i)
    }

    /// `FindDefaultSkinPart(Part)`.
    pub fn find_default_skin_part(&self, part: usize) -> PartRef {
        let default_part_name = if part == SKINPART_MARKING || part == SKINPART_DECORATION {
            ""
        } else {
            "standard"
        };
        match self.find_skin_part_or_none(part, default_part_name, false) {
            Some(i) => PartRef::List(i),
            None => PartRef::Placeholder,
        }
    }

    /// `FindSkinPart(Part, pName, AllowSpecialPart)`.
    pub fn find_skin_part(&self, part: usize, name: &str, allow_special_part: bool) -> PartRef {
        match self.find_skin_part_or_none(part, name, allow_special_part) {
            Some(i) => PartRef::List(i),
            None => self.find_default_skin_part(part),
        }
    }

    /// `FindSkinPart(...)` as the part itself.
    pub fn find_skin_part_ref(
        &self,
        part: usize,
        name: &str,
        allow_special_part: bool,
    ) -> &SkinPart {
        let r = self.find_skin_part(part, name, allow_special_part);
        self.part(part, r)
    }

    /// `RandomizeSkin(Dummy)`.
    pub fn randomize_skin(&self, cfg: &mut renet_console::Config, dummy: usize) {
        use crate::rand::rand;
        for part in 0..NUM_SKINPARTS {
            let hue = rand() % 255;
            let sat = rand() % 255;
            let lgt = rand() % 255;
            let mut alp = 0;
            if part == SKINPART_MARKING {
                alp = rand() % 255;
            }
            let color_variable = (alp << 24) | (hue << 16) | (sat << 8) | lgt;
            *ucc_var(cfg, dummy, part) = 1;
            *color_var(cfg, dummy, part) = color_variable as u32;
        }

        for part in 0..NUM_SKINPARTS {
            let considered: Vec<&SkinPart> = self
                .skin_parts(part)
                .iter()
                .filter(|p| p.flags & SKINFLAG_SPECIAL == 0)
                .collect();
            let random_part = if considered.is_empty() {
                self.part(part, self.find_default_skin_part(part))
            } else {
                considered[(rand() as usize) % considered.len()]
            };
            *skin_part_var(cfg, dummy, part) = crate::util::str_copy(
                &random_part.name,
                renet_protocol::system7::MAX_SKIN_ARRAY_SIZE as usize,
            );
        }

        skin_name_var(cfg, dummy).clear();
    }

    /// `ValidateSkinParts(apPartNames, pUseCustomColors, pPartColors,
    /// GameFlags)`: forces standard eyes on team skins.
    pub fn validate_skin_parts(
        &self,
        part_names: &mut [String; NUM_SKINPARTS],
        _use_custom_colors: &mut [i32; NUM_SKINPARTS],
        _part_colors: &mut [i32; NUM_SKINPARTS],
        game_flags: i32,
    ) -> bool {
        // force standard (black) eyes on team skins
        if game_flags & renet_protocol::game::GAMEFLAG_TEAMS != 0
            && (part_names[SKINPART_EYES] == "colorable" || part_names[SKINPART_EYES] == "negative")
        {
            part_names[SKINPART_EYES] = "standard".to_owned();
            return false;
        }
        true
    }

    /// `SaveSkinfile(pName, Dummy)`.
    pub fn save_skinfile(
        &mut self,
        storage: &renet_engine::storage::Storage,
        cfg: &mut renet_console::Config,
        name: &str,
        dummy: usize,
    ) -> bool {
        assert!(!Self::is_special_skin(name), "Cannot save special skins");

        let path = format!("{SKINS_DIR}/{name}.json");
        let Some((mut file, _)) =
            storage.open_file(&path, renet_engine::storage::IOFLAG_WRITE, TYPE_SAVE)
        else {
            return false;
        };

        let mut skin_obj = Map::new();
        for part_index in 0..NUM_SKINPARTS {
            let part_name = skin_part_var(cfg, dummy, part_index).clone();
            if part_name.is_empty() {
                continue;
            }

            let mut part_obj = Map::new();
            part_obj.insert("filename".to_owned(), Value::String(part_name));

            let custom_colors = *ucc_var(cfg, dummy, part_index) != 0;
            part_obj.insert("custom_colors".to_owned(), Value::Bool(custom_colors));

            if custom_colors {
                let color = *color_var(cfg, dummy, part_index);
                for (component, comp_name) in COLOR_COMPONENTS
                    .iter()
                    .enumerate()
                    .take(NUM_COLOR_COMPONENTS - 1)
                {
                    let val = (color >> ((2 - component) * 8)) & 0xff;
                    part_obj.insert((*comp_name).to_owned(), Value::from(val));
                }
                if part_index == SKINPART_MARKING {
                    let val = (color >> 24) & 0xff;
                    part_obj.insert(COLOR_COMPONENTS[3].to_owned(), Value::from(val));
                }
            }
            skin_obj.insert(
                SKIN_PART_NAMES[part_index].to_owned(),
                Value::Object(part_obj),
            );
        }
        let mut root = Map::new();
        root.insert("skin".to_owned(), Value::Object(skin_obj));
        let _ = serde_json::to_writer_pretty(&mut file, &Value::Object(root));
        let _ = std::io::Write::write_all(&mut file, b"\n");

        self.add_skin_from_config_variables(cfg, name, dummy);
        true
    }

    /// `GetColor(Value, UseAlpha)`.
    pub fn get_color(value: i32, use_alpha: bool) -> ColorRgba {
        let c = renet_console::ColorHSLA::from_packed(value as u32, use_alpha)
            .unclamp_lighting(DARKEST_LGT7)
            .to_rgba();
        ColorRgba::new(c.x, c.y, c.z, c.a)
    }

    /// `GetTeamColor(UseCustomColors, PartColor, Team, Part)`.
    pub fn get_team_color(
        use_custom_colors: bool,
        part_color: i32,
        team: i32,
        part: i32,
    ) -> ColorRgba {
        const TEAM_COLORS: [i32; 3] = [0xC4C34E, 0x00FF6B, 0x9BFF6B];

        let team_hue = (TEAM_COLORS[(team + 1) as usize] >> 16) & 0xff;
        let team_sat = (TEAM_COLORS[(team + 1) as usize] >> 8) & 0xff;
        let team_lgt = TEAM_COLORS[(team + 1) as usize] & 0xff;
        let mut part_sat = (part_color >> 8) & 0xff;
        let mut part_lgt = part_color & 0xff;

        if !use_custom_colors {
            part_sat = 255;
            part_lgt = 255;
        }

        let min_sat = 160;
        let max_sat = 255;

        // `mix(int, int, 0.2)`: computed in double, truncated back to int
        let mix = |a: i32, b: i32| (a as f64 + (b - a) as f64 * 0.2) as i32;
        let h = team_hue;
        let s = mix(team_sat, part_sat).clamp(min_sat, max_sat);
        let l = mix(team_lgt, part_lgt).clamp(DARKEST_LGT7 as i32, 200);

        let color_val = (h << 16) + (s << 8) + l;

        Self::get_color(color_val, part == renet_protocol::game7::SKINPART_MARKING)
    }

    /// `ApplyColorTo(SixupRenderInfo, UseCustomColors, Value, Part)`.
    pub fn apply_color_to(
        info: &mut TeeRenderInfoSixup,
        use_custom_colors: bool,
        value: i32,
        part: usize,
    ) {
        info.use_custom_colors[part] = use_custom_colors;
        info.colors[part] = if use_custom_colors {
            Self::get_color(value, part == SKINPART_MARKING)
        } else {
            ColorRgba::new(1.0, 1.0, 1.0, 1.0)
        };
    }
}

/// A json string as a C string (up to the first NUL).
fn c_str(s: &str) -> String {
    s.split('\0').next().unwrap_or("").to_owned()
}

impl Component for Skins7 {
    crate::component_any!();

    fn on_init(&mut self, ctx: &mut Ctx<'_>) {
        // `InitPlaceholderSkinParts()` is done by `Default`
        self.refresh(ctx, &mut |ctx| {
            let (c, s) = (
                localize("Loading DDNet Client"),
                localize("Loading skin files"),
            );
            crate::with_slot!(ctx, menus, |m, cx| m.render_loading(cx, &c, &s, 0));
        });
    }
}
