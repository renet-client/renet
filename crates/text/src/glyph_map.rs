//! `CGlyphMap`: font faces, the FreeType glyph rasterizer and the glyph
//! atlas textures (fill and outline).

use std::collections::HashMap;
use std::rc::Rc;

use freetype::face::{KerningMode, LoadFlag};
use freetype::{Face, Library};
use log::{debug, error, warn};
use renet_shared::str::utf8_decode;
use renet_graphics::{Graphics, TextureHandle, Vec2};
use renet_image::ImageInfo;

use crate::FontPreset;
use crate::atlas::Atlas;
use crate::util::{c_truncate, std_clamp};

pub(crate) const FONT_TEXTURE_FILL: usize = 0;
pub(crate) const FONT_TEXTURE_OUTLINE: usize = 1;
const NUM_FONT_TEXTURES: usize = 2;

/// Initial atlas dimension (1 MB per texture).
const INITIAL_ATLAS_DIMENSION: usize = 1024;
/// Maximum atlas dimension (256 MB per texture).
const MAXIMUM_ATLAS_DIMENSION: usize = 16 * 1024;
const MIN_FONT_SIZE: i32 = 6;
const MAX_FONT_SIZE: i32 = 128;
/// White square shown for a missing glyph.
pub(crate) const REPLACEMENT_CHARACTER: i32 = 0x25a1;
/// `FONT_NAME_SIZE`.
pub(crate) const FONT_NAME_SIZE: usize = 128;

/// `FT_PIXEL_MODE_GRAY`.
const PIXEL_MODE_GRAY: u8 = 2;
/// `FT_LOAD_BITMAP_METRICS_ONLY` (FreeType >= 2.7.1), missing from the
/// bindings.
const LOAD_BITMAP_METRICS_ONLY: i32 = 1 << 22;

/// Index into [`GlyphMap::faces`]; stands for the `FT_Face` pointer.
pub(crate) type FaceId = usize;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum GlyphState {
    #[default]
    Uninitialized,
    Rendered,
    Error,
}

/// `SGlyph`. Sizes are in pixels of the font size the glyph was rendered at.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Glyph {
    state: GlyphState,
    pub(crate) font_size: i32,
    pub(crate) face: FaceId,
    pub(crate) chr: i32,
    glyph_index: u32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) char_width: f32,
    pub(crate) char_height: f32,
    pub(crate) offset_x: f32,
    pub(crate) offset_y: f32,
    pub(crate) advance_x: f32,
    pub(crate) uvs: [f32; 4],
}

pub(crate) struct GlyphMap {
    library: Library,
    textures: [TextureHandle; NUM_FONT_TEXTURES],
    /// Width and height of both atlas textures.
    texture_dimension: usize,
    /// Full texture contents, kept because OpenGL can't copy textures.
    texture_data: [Vec<u8>; NUM_FONT_TEXTURES],
    atlas: Atlas,
    glyphs: HashMap<(FaceId, i32, i32), Glyph>,

    default_face: Option<FaceId>,
    icon_face: Option<FaceId>,
    variant_face: Option<FaceId>,
    selected_face: Option<FaceId>,
    fallback_faces: Vec<FaceId>,
    faces: Vec<Face>,
}

/// `AdjustOutlineThicknessToFontSize`.
fn adjust_outline_thickness_to_font_size(outline_thickness: i32, font_size: i32) -> i32 {
    if font_size > 48 {
        outline_thickness * 4
    } else if font_size >= 18 {
        outline_thickness * 2
    } else {
        outline_thickness
    }
}

/// `Grow`: the outline bitmap, `input` dilated by `outline_count` pixels with
/// a soft round brush.
fn grow(input: &[u8], output: &mut [u8], w: i32, h: i32, outline_count: i32) {
    for y in 0..h {
        for x in 0..w {
            let mut c = input[(y * w + x) as usize] as i32;
            for sy in -outline_count..=outline_count {
                for sx in -outline_count..=outline_count {
                    let get_x = x + sx;
                    let get_y = y + sy;
                    if get_x >= 0 && get_y >= 0 && get_x < w && get_y < h {
                        let index = (get_y * w + get_x) as usize;
                        let distance =
                            Vec2::new(sx as f32, sy as f32).length() - outline_count as f32;
                        let mask = 1.0 - std_clamp(distance, 0.0, 1.0);
                        c = c.max((input[index] as f32 * mask) as i32);
                    }
                }
            }
            output[(y * w + x) as usize] = c as u8;
        }
    }
}

impl GlyphMap {
    /// `CGlyphMap()`: empty atlas textures, uploaded.
    pub(crate) fn new(gfx: &mut Graphics, library: Library) -> Self {
        let dim = INITIAL_ATLAS_DIMENSION;
        let mut map = GlyphMap {
            library,
            textures: [TextureHandle::default(); NUM_FONT_TEXTURES],
            texture_dimension: dim,
            texture_data: [vec![0; dim * dim], vec![0; dim * dim]],
            atlas: Atlas::default(),
            glyphs: HashMap::new(),
            default_face: None,
            icon_face: None,
            variant_face: None,
            selected_face: None,
            fallback_faces: Vec::new(),
            faces: Vec::new(),
        };
        map.atlas.clear(dim);
        map.upload_textures(gfx);
        map
    }

    /// `~CGlyphMap()`.
    pub(crate) fn shutdown(&mut self, gfx: &mut Graphics) {
        self.unload_textures(gfx);
    }

    pub(crate) fn library(&self) -> &Library {
        &self.library
    }

    /// `GetFaceByName`: a face whose "family style" matches, else the first
    /// whose family matches.
    fn face_by_name(&self, family_name: Option<&str>) -> Option<FaceId> {
        let family_name = family_name.filter(|n| !n.is_empty())?;
        let mut family_name_match = None;
        for (id, face) in self.faces.iter().enumerate() {
            let family = face.family_name();
            let style = face.style_name();
            let family_style = c_truncate(
                format!(
                    "{} {}",
                    family.as_deref().unwrap_or("(null)"),
                    style.as_deref().unwrap_or("(null)")
                ),
                FONT_NAME_SIZE,
            );
            if family_name == family_style {
                return Some(id);
            }
            if family_name_match.is_none() && family.as_deref() == Some(family_name) {
                family_name_match = Some(id);
            }
        }
        family_name_match
    }

    /// `IncreaseGlyphMapSize`: doubles both atlas textures, keeping their
    /// contents, and uploads them again.
    fn increase_glyph_map_size(&mut self, gfx: &mut Graphics) -> bool {
        if self.texture_dimension >= MAXIMUM_ATLAS_DIMENSION {
            return false;
        }
        let new_dim = self.texture_dimension * 2;
        debug!(
            target: "textrender",
            "Increasing atlas dimension to {} ({} MB used for textures)",
            new_dim,
            (new_dim / 1024) * (new_dim / 1024) * NUM_FONT_TEXTURES
        );
        self.unload_textures(gfx);
        let old_dim = self.texture_dimension;
        for data in &mut self.texture_data {
            let mut grown = vec![0u8; new_dim * new_dim];
            for (dst, src) in grown
                .chunks_exact_mut(new_dim)
                .zip(data.chunks_exact(old_dim))
            {
                dst[..old_dim].copy_from_slice(src);
            }
            *data = grown;
        }
        self.atlas.increase_dimension(new_dim);
        self.texture_dimension = new_dim;
        self.upload_textures(gfx);
        true
    }

    /// `UploadTextures`: creates the atlas textures from copies of the data.
    fn upload_textures(&mut self, gfx: &mut Graphics) {
        let dim = self.texture_dimension;
        let fill = self.texture_data[FONT_TEXTURE_FILL].clone();
        let outline = self.texture_data[FONT_TEXTURE_OUTLINE].clone();
        if let Some((fill, outline)) = gfx.load_text_textures(dim, dim, fill, outline) {
            self.textures = [fill, outline];
        }
    }

    /// `UnloadTextures`.
    fn unload_textures(&mut self, gfx: &mut Graphics) {
        let [fill, outline] = &mut self.textures;
        gfx.unload_text_textures(fill, outline);
    }

    fn has_charmap(&self, face: FaceId) -> bool {
        !self.faces[face].raw().charmap.is_null()
    }

    /// `FT_Get_Char_Index` with the original's `(FT_ULong)Chr` conversion.
    fn char_index(&self, face: FaceId, chr: i32) -> u32 {
        self.faces[face]
            .get_char_index(chr as isize as usize)
            .unwrap_or(0)
    }

    /// `GetCharGlyph`: the face and glyph index for `chr`: the selected,
    /// default and variant faces first, then the fallbacks, then (if
    /// allowed) the default face's replacement character.
    fn char_glyph(&self, chr: i32, allow_replacement_character: bool) -> (Option<FaceId>, u32) {
        for face in [self.selected_face, self.default_face, self.variant_face]
            .into_iter()
            .flatten()
        {
            if self.has_charmap(face) {
                let glyph_index = self.char_index(face, chr);
                if glyph_index != 0 {
                    return (Some(face), glyph_index);
                }
            }
        }
        for &face in &self.fallback_faces {
            if self.has_charmap(face) {
                let glyph_index = self.char_index(face, chr);
                if glyph_index != 0 {
                    return (Some(face), glyph_index);
                }
            }
        }
        let default_face = match self.default_face {
            Some(face) if self.has_charmap(face) && allow_replacement_character => face,
            _ => return (None, 0),
        };
        let glyph_index = self.char_index(default_face, REPLACEMENT_CHARACTER);
        if glyph_index == 0 {
            debug!(
                target: "textrender",
                "Default font has no glyph for either {chr} or replacement char {REPLACEMENT_CHARACTER}."
            );
        }
        (Some(default_face), glyph_index)
    }

    /// `UploadGlyph`: writes the glyph into the texture copy and the texture.
    #[allow(clippy::too_many_arguments)]
    fn upload_glyph(
        &mut self,
        gfx: &mut Graphics,
        texture: usize,
        x: i32,
        y: i32,
        w: usize,
        h: usize,
        data: &[u8],
    ) {
        let dim = self.texture_dimension;
        for row in 0..h {
            let dst = x as usize + (row + y as usize) * dim;
            self.texture_data[texture][dst..dst + w].copy_from_slice(&data[row * w..row * w + w]);
        }
        gfx.update_text_texture(self.textures[texture], x, y, w, h, data);
    }

    /// `RenderGlyph`: rasterizes the glyph, places and uploads it with its
    /// outline, and fills in its metrics.
    fn render_glyph(&mut self, gfx: &mut Graphics, glyph: &mut Glyph) -> bool {
        let face = &self.faces[glyph.face];
        let _ = face.set_pixel_sizes(0, glyph.font_size as u32);
        if face
            .load_glyph(glyph.glyph_index, LoadFlag::RENDER | LoadFlag::NO_BITMAP)
            .is_err()
        {
            debug!(target: "textrender", "Error loading glyph. Chr={} GlyphIndex={}", glyph.chr, glyph.glyph_index);
            return false;
        }
        let slot = face.glyph();
        let bitmap = slot.bitmap();
        let raw = bitmap.raw();
        if raw.pixel_mode as u8 != PIXEL_MODE_GRAY {
            debug!(
                target: "textrender",
                "Error loading glyph, unsupported pixel mode. Chr={} GlyphIndex={} PixelMode={}",
                glyph.chr,
                glyph.glyph_index,
                raw.pixel_mode
            );
            return false;
        }
        let real_width = raw.width as u32;
        let real_height = raw.rows as u32;
        let metrics = slot.metrics();
        let advance = slot.advance();

        // spacing for the outline
        let mut outline_thickness = 0;
        let mut pad = 0;
        if real_width > 0 {
            outline_thickness = adjust_outline_thickness_to_font_size(1, glyph.font_size);
            pad = outline_thickness + 1;
        }
        let width = real_width.wrapping_add((pad * 2) as u32);
        let height = real_height.wrapping_add((pad * 2) as u32);

        let mut pos = (0, 0);
        if width > 0 && height > 0 {
            let (w, h) = (width as usize, height as usize);
            let mut fill = vec![0u8; w * h];
            let src = bitmap.buffer();
            let bw = real_width as usize;
            for py in 0..real_height as usize {
                let dst = (py + pad as usize) * w + pad as usize;
                fill[dst..dst + bw].copy_from_slice(&src[py * bw..py * bw + bw]);
            }
            let mut outline = vec![0u8; w * h];
            grow(
                &fill,
                &mut outline,
                width as i32,
                height as i32,
                outline_thickness,
            );

            // find space in the atlas, or grow it
            pos = loop {
                if let Some(pos) = self.atlas.add(w, h) {
                    break pos;
                }
                if !self.increase_glyph_map_size(gfx) {
                    debug!(
                        target: "textrender",
                        "Cannot fit glyph into atlas, which is already at maximum size. Chr={} GlyphIndex={}",
                        glyph.chr,
                        glyph.glyph_index
                    );
                    return false;
                }
            };
            self.upload_glyph(gfx, FONT_TEXTURE_FILL, pos.0, pos.1, w, h, &fill);
            self.upload_glyph(gfx, FONT_TEXTURE_OUTLINE, pos.0, pos.1, w, h, &outline);
        }

        glyph.height = height as f32;
        glyph.width = width as f32;
        glyph.char_height = real_height as f32;
        glyph.char_width = real_width as f32;
        glyph.offset_x = (metrics.horiBearingX >> 6) as f32;
        glyph.offset_y = (-((metrics.height >> 6) - (metrics.horiBearingY >> 6))) as f32;
        glyph.advance_x = (advance.x >> 6) as f32;
        glyph.uvs[0] = pos.0 as f32;
        glyph.uvs[1] = pos.1 as f32;
        glyph.uvs[2] = glyph.uvs[0] + width as f32;
        glyph.uvs[3] = glyph.uvs[1] + height as f32;
        glyph.state = GlyphState::Rendered;
        true
    }

    pub(crate) fn default_face(&self) -> Option<&Face> {
        self.default_face.map(|f| &self.faces[f])
    }

    /// `AddFace`.
    pub(crate) fn add_face(&mut self, face: Face) {
        self.faces.push(face);
    }

    /// `SetDefaultFaceByName`: falls back to the first face when not found.
    pub(crate) fn set_default_face_by_name(&mut self, family_name: &str) -> bool {
        self.default_face = self.face_by_name(Some(family_name));
        if self.default_face.is_none() {
            if !self.faces.is_empty() {
                self.default_face = Some(0);
            }
            error!(target: "textrender", "The default font face '{family_name}' could not be found");
            return false;
        }
        true
    }

    /// `SetIconFaceByName`.
    pub(crate) fn set_icon_face_by_name(&mut self, family_name: &str) -> bool {
        self.icon_face = self.face_by_name(Some(family_name));
        if self.icon_face.is_none() {
            error!(target: "textrender", "The icon font face '{family_name}' could not be found");
            return false;
        }
        true
    }

    /// `AddFallbackFaceByName`.
    pub(crate) fn add_fallback_face_by_name(&mut self, family_name: &str) -> bool {
        let Some(face) = self.face_by_name(Some(family_name)) else {
            error!(target: "textrender", "The fallback font face '{family_name}' could not be found");
            return false;
        };
        if self.fallback_faces.contains(&face) {
            warn!(target: "textrender", "The fallback font face '{family_name}' was specified multiple times");
            return true;
        }
        self.fallback_faces.push(face);
        true
    }

    /// `SetVariantFaceByName`: changing the variant clears the atlas.
    pub(crate) fn set_variant_face_by_name(
        &mut self,
        gfx: &mut Graphics,
        family_name: Option<&str>,
    ) -> bool {
        let face = self.face_by_name(family_name);
        if self.variant_face != face {
            self.variant_face = face;
            self.clear(gfx);
            if let (None, Some(name)) = (face, family_name) {
                error!(target: "textrender", "The variant font face '{name}' could not be found");
                return false;
            }
        }
        true
    }

    /// `SetFontPreset`.
    pub(crate) fn set_font_preset(&mut self, preset: FontPreset) {
        self.selected_face = match preset {
            FontPreset::DefaultFont => None,
            FontPreset::IconFont => self.icon_face,
        };
    }

    /// `Clear`: empties the atlas and forgets all glyphs.
    fn clear(&mut self, gfx: &mut Graphics) {
        let dim = self.texture_dimension;
        for texture in 0..NUM_FONT_TEXTURES {
            self.texture_data[texture].fill(0);
            gfx.update_text_texture(
                self.textures[texture],
                0,
                0,
                dim,
                dim,
                &self.texture_data[texture],
            );
        }
        self.atlas.clear(dim);
        self.glyphs.clear();
    }

    /// `GetGlyph`: the glyph for `chr` at `font_size` (clamped to 6..=128),
    /// rendered on first use; the replacement character if it has none or
    /// it can't be rendered.
    pub(crate) fn get_glyph(
        &mut self,
        gfx: &mut Graphics,
        chr: i32,
        font_size: i32,
    ) -> Option<Glyph> {
        let font_size = font_size.clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);

        let (face, glyph_index) = self.char_glyph(chr, false);
        let face = match face {
            Some(face) if glyph_index != 0 => face,
            _ => {
                return if chr == REPLACEMENT_CHARACTER {
                    None
                } else {
                    self.get_glyph(gfx, REPLACEMENT_CHARACTER, font_size)
                };
            }
        };

        let key = (face, chr, font_size);
        match self.glyphs.get(&key) {
            Some(g) if g.state == GlyphState::Rendered => return Some(*g),
            Some(g) if g.state == GlyphState::Error => return None,
            _ => {}
        }

        let mut glyph = Glyph {
            font_size,
            face,
            chr,
            glyph_index,
            ..Glyph::default()
        };
        if self.render_glyph(gfx, &mut glyph) {
            self.glyphs.insert(key, glyph);
            return Some(glyph);
        }

        // use (and cache) the replacement character if rendering failed
        let replacement = if chr == REPLACEMENT_CHARACTER {
            None
        } else {
            self.get_glyph(gfx, REPLACEMENT_CHARACTER, font_size)
        };
        if let Some(replacement) = replacement {
            self.glyphs.insert(key, replacement);
            return Some(replacement);
        }

        // keep the failure cached so it isn't rendered again
        glyph.state = GlyphState::Error;
        self.glyphs.insert(key, glyph);
        None
    }

    /// `Kerning`: FreeType's kerning between two glyphs of the same face and
    /// size, queried (like the original) with their character codes.
    pub(crate) fn kerning(&self, left: Option<&Glyph>, right: Option<&Glyph>) -> Vec2 {
        if let (Some(l), Some(r)) = (left, right)
            && l.face == r.face
            && l.font_size == r.font_size
        {
            let face = &self.faces[l.face];
            let _ = face.set_pixel_sizes(0, l.font_size as u32);
            let k = face
                .get_kerning(l.chr as u32, r.chr as u32, KerningMode::KerningDefault)
                .unwrap_or(freetype::Vector { x: 0, y: 0 });
            return Vec2::new((k.x >> 6) as f32, (k.y >> 6) as f32);
        }
        Vec2::new(0.0, 0.0)
    }

    /// `UploadEntityLayerText`: draws `text` into an image (white, the glyph
    /// coverage in the last channel), for the entities overlay.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn upload_entity_layer_text(
        &self,
        image: &mut ImageInfo,
        tex_sub_width: i32,
        tex_sub_height: i32,
        text: &[u8],
        length: usize,
        x: f32,
        y: f32,
        font_size: i32,
    ) {
        if font_size < 1 {
            return;
        }
        let pixel_size = image.pixel_size();
        let mut current = 0;
        let mut width_last_chars: i32 = 0;
        while current < length {
            let mut tmp = current;
            let next_character = utf8_decode(text, &mut tmp);
            if next_character != 0 {
                let (face, glyph_index) = self.char_glyph(next_character, true);
                let face = match face {
                    Some(face) if glyph_index != 0 => &self.faces[face],
                    _ => {
                        current = tmp;
                        continue;
                    }
                };
                let _ = face.set_pixel_sizes(0, font_size as u32);
                if face
                    .load_char(
                        next_character as isize as usize,
                        LoadFlag::RENDER | LoadFlag::NO_BITMAP,
                    )
                    .is_err()
                {
                    debug!(target: "textrender", "Error loading glyph. Chr={next_character} GlyphIndex={glyph_index}");
                    current = tmp;
                    continue;
                }
                let bitmap = face.glyph().bitmap();
                let raw = bitmap.raw();
                if raw.pixel_mode as u8 != PIXEL_MODE_GRAY {
                    debug!(
                        target: "textrender",
                        "Error loading glyph, unsupported pixel mode. Chr={next_character} GlyphIndex={glyph_index} PixelMode={}",
                        raw.pixel_mode
                    );
                    current = tmp;
                    continue;
                }
                let buffer = bitmap.buffer();
                let (rows, bitmap_width) = (raw.rows as u32, raw.width as u32);
                for off_y in 0..rows {
                    for off_x in 0..bitmap_width {
                        let img_off_x = std_clamp(
                            x + off_x as f32 + width_last_chars as f32,
                            x,
                            (x + tex_sub_width as f32) - 1.0,
                        ) as i32;
                        let img_off_y =
                            std_clamp(y + off_y as f32, y, (y + tex_sub_height as f32) - 1.0)
                                as i32;
                        let offset = (img_off_y as isize as usize)
                            .wrapping_mul(image.width * pixel_size)
                            .wrapping_add((img_off_x as isize as usize).wrapping_mul(pixel_size));
                        image.data[offset..offset + pixel_size - 1].fill(255);
                        image.data[offset + pixel_size - 1] =
                            buffer[(off_y * bitmap_width + off_x) as usize];
                    }
                }
                width_last_chars =
                    width_last_chars.wrapping_add(bitmap_width.wrapping_add(1) as i32);
            }
            current = tmp;
        }
    }

    /// `GetGlyphOffsetX`: the default face's x bearing of a character.
    pub(crate) fn glyph_offset_x(&self, font_size: i32, text_character: u8) -> f32 {
        let Some(face) = self.default_face() else {
            return -1.0;
        };
        let _ = face.set_pixel_sizes(0, font_size as u32);
        let mut pos = 0;
        let next_character = utf8_decode(&[text_character], &mut pos);
        if next_character != 0 {
            let flags = LoadFlag::from_bits_retain(LOAD_BITMAP_METRICS_ONLY) | LoadFlag::NO_BITMAP;
            if face
                .load_char(next_character as isize as usize, flags)
                .is_err()
            {
                debug!(target: "textrender", "Error loading glyph. Chr={next_character}");
                return -1.0;
            }
            return (face.glyph().metrics().horiBearingX >> 6) as f32;
        }
        0.0
    }

    /// `CalculateTextWidth`: the sum of the default face's glyph widths
    /// (plus one pixel each) at the given pixel size.
    pub(crate) fn calculate_text_width(
        &self,
        text: &[u8],
        text_length: usize,
        font_width: i32,
        font_height: i32,
    ) -> i32 {
        let Some(face) = self.default_face() else {
            return 0;
        };
        let mut width_of_text: i32 = 0;
        let _ = face.set_pixel_sizes(font_width as u32, font_height as u32);
        let mut current = 0;
        while current < text_length {
            let mut tmp = current;
            let next_character = utf8_decode(text, &mut tmp);
            if next_character != 0 {
                let flags =
                    LoadFlag::from_bits_retain(LOAD_BITMAP_METRICS_ONLY) | LoadFlag::NO_BITMAP;
                if face
                    .load_char(next_character as isize as usize, flags)
                    .is_err()
                {
                    debug!(target: "textrender", "Error loading glyph. Chr={next_character}");
                    current = tmp;
                    continue;
                }
                width_of_text =
                    width_of_text.wrapping_add(((face.glyph().metrics().width >> 6) + 1) as i32);
            }
            current = tmp;
        }
        width_of_text
    }

    pub(crate) fn texture_dimension(&self) -> usize {
        self.texture_dimension
    }

    pub(crate) fn texture(&self, index: usize) -> TextureHandle {
        self.textures[index]
    }
}

/// Faces of one font file: `LoadFontCollection`'s FreeType part.
pub(crate) fn load_font_collection(
    library: &Library,
    font_name: &str,
    data: Rc<Vec<u8>>,
) -> Option<Vec<Face>> {
    let num_faces = match library.new_memory_face(data.clone(), -1) {
        Ok(collection) => collection.raw().num_faces,
        Err(e) => {
            error!(target: "textrender", "Failed to load font file '{font_name}': {e}");
            return None;
        }
    };
    let mut faces = Vec::new();
    for face_index in 0..num_faces {
        match library.new_memory_face(data.clone(), face_index as isize) {
            Ok(face) => {
                debug!(
                    target: "textrender",
                    "Loaded font face {face_index} '{} {}' from font file '{font_name}'",
                    face.family_name().unwrap_or_default(),
                    face.style_name().unwrap_or_default()
                );
                faces.push(face);
            }
            Err(e) => {
                error!(target: "textrender", "Failed to load font face {face_index} from font file '{font_name}': {e}");
            }
        }
    }
    if faces.is_empty() {
        error!(target: "textrender", "Failed to load font file '{font_name}': no font faces could be loaded");
        return None;
    }
    Some(faces)
}
