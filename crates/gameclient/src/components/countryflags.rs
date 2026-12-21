//! `CCountryFlags` (`components/countryflags.cpp`): loads
//! `countryflags/index.txt` and the flag images, and draws a flag.

use renet_console::linereader::LineReader;
use renet_engine::storage::TYPE_ALL;
use renet_graphics::{ColorRgba, Graphics, TextureHandle};
use renet_protocol::system::country_code;

use crate::component::{Component, Ctx};

/// `CCountryFlags::CCountryFlag`.
#[derive(Clone, Debug, Default)]
pub struct CountryFlag {
    /// Country code in ISO 3166-1 numeric.
    pub country_code: i32,
    pub country_code_string: String,
    pub texture: TextureHandle,
}

const TABLE_SIZE: usize = (country_code::MAXIMUM - country_code::MINIMUM + 1) as usize;

/// `CCountryFlags`.
#[derive(Clone)]
pub struct CountryFlags {
    pub flags: Vec<CountryFlag>,
    country_code_to_index_table: Vec<usize>,
    flags_quad_container_index: i32,
}

impl Default for CountryFlags {
    fn default() -> Self {
        CountryFlags {
            flags: Vec::new(),
            country_code_to_index_table: vec![0; TABLE_SIZE],
            flags_quad_container_index: -1,
        }
    }
}

fn error(line: &str) {
    renet_client::logger::error("countryflags", line);
}

/// `m_aCountryCodeString` is `char[8]`.
const CODE_STRING_SIZE: usize = 8;

/// `ValidateCountryCodeString`.
fn validate_country_code_string(s: &str) -> bool {
    if s.len() >= CODE_STRING_SIZE {
        error(&format!(
            "Country name '{s}' is too long (max. {} characters)",
            CODE_STRING_SIZE - 1
        ));
        return false;
    }
    if !s.bytes().all(|c| c == b'-' || c.is_ascii_alphabetic()) {
        error(&format!(
            "Country name '{s}' must only contain letters and dash characters"
        ));
        return false;
    }
    true
}

impl CountryFlags {
    /// `LoadCountryflagsIndexfile`.
    fn load_countryflags_indexfile(&mut self, ctx: &mut Ctx<'_>) {
        self.flags.clear();

        let filename = "countryflags/index.txt";
        let storage = ctx.client.storage.clone();
        match storage
            .read_file(filename, TYPE_ALL)
            .and_then(LineReader::open)
        {
            Some(mut reader) => {
                let mut gfx = ctx.media.graphics.borrow_mut();
                while let Some(line) = reader.next() {
                    let line = String::from_utf8_lossy(line).into_owned();
                    if line.is_empty() || line.starts_with('#') {
                        // Skip empty lines and comments
                        continue;
                    }
                    if !validate_country_code_string(&line) {
                        continue;
                    }
                    let mut flag = CountryFlag {
                        country_code_string: line,
                        ..Default::default()
                    };

                    let Some(code_line) = reader.next() else {
                        error(&format!(
                            "Unexpected end of index file after country '{}'",
                            flag.country_code_string
                        ));
                        break;
                    };
                    let code_line = String::from_utf8_lossy(code_line).into_owned();
                    let Some(code) = code_line.strip_prefix("== ") else {
                        error(&format!(
                            "Malformed country code for country '{}'",
                            flag.country_code_string
                        ));
                        continue;
                    };
                    let Some(code_value) = renet_console::cstr::str_toint(code.as_bytes()) else {
                        error(&format!(
                            "Country code '{code}' for country '{}' is not a number",
                            flag.country_code_string
                        ));
                        continue;
                    };
                    flag.country_code = code_value;
                    if !(country_code::MINIMUM..=country_code::MAXIMUM).contains(&flag.country_code)
                    {
                        error(&format!(
                            "Country code '{}' for country '{}' is not within valid code range [{}..{}]",
                            flag.country_code,
                            flag.country_code_string,
                            country_code::MINIMUM,
                            country_code::MAXIMUM
                        ));
                        continue;
                    }
                    if flag.country_code == country_code::DEFAULT
                        && flag.country_code_string != "default"
                    {
                        error(&format!(
                            "Country code '{}' for country '{}' is only allowed for the default country",
                            flag.country_code, flag.country_code_string
                        ));
                        continue;
                    }

                    let flag_path = format!("countryflags/{}.png", flag.country_code_string);
                    let Some(image) = gfx.load_png(&flag_path, TYPE_ALL) else {
                        error(&format!("Failed to load country flag from '{flag_path}'"));
                        continue;
                    };
                    flag.texture = gfx.load_texture_raw_move(image, 0, Some(&flag_path));
                    if ctx.config().debug != 0 {
                        renet_client::logger::trace(
                            "countryflags",
                            &format!("Loaded country flag '{}'", flag.country_code_string),
                        );
                    }
                    self.flags.push(flag);
                }
            }
            None => error(&format!(
                "Failed to open country flags index file '{filename}'"
            )),
        }

        // Ensure a default flag exists
        if !self
            .flags
            .iter()
            .any(|f| f.country_code == country_code::DEFAULT)
        {
            self.flags.push(CountryFlag {
                country_code: country_code::DEFAULT,
                country_code_string: "default".to_owned(),
                texture: TextureHandle::default(),
            });
        }

        // std::sort by str_comp of the code strings (not stable; the
        // strings are unique in practice)
        self.flags.sort_by(|a, b| {
            a.country_code_string
                .as_bytes()
                .cmp(b.country_code_string.as_bytes())
        });

        let default_index = self
            .flags
            .iter()
            .position(|f| f.country_code == country_code::DEFAULT)
            .unwrap_or(0);
        self.country_code_to_index_table.fill(default_index);
        for (i, f) in self.flags.iter().enumerate() {
            self.country_code_to_index_table[(f.country_code - country_code::MINIMUM) as usize] = i;
        }

        renet_client::logger::debug(
            "countryflags",
            &format!("Loaded {} country flags", self.flags.len()),
        );
    }

    /// `Num`.
    pub fn num(&self) -> usize {
        self.flags.len()
    }

    /// `GetByCountryCode`.
    ///
    /// # Panics
    /// For a code outside the valid range, like the original's assertion.
    pub fn get_by_country_code(&self, code: i32) -> &CountryFlag {
        assert!(
            (country_code::MINIMUM..=country_code::MAXIMUM).contains(&code),
            "Invalid CountryCode: {code}"
        );
        self.get_by_index(self.country_code_to_index_table[(code - country_code::MINIMUM) as usize])
    }

    /// `GetByIndex`.
    pub fn get_by_index(&self, index: usize) -> &CountryFlag {
        assert!(index < self.flags.len(), "Invalid Index: {index}");
        &self.flags[index]
    }

    /// `Render(const CCountryFlag &Flag, ...)`.
    pub fn render_flag(
        &self,
        gfx: &mut Graphics,
        flag: &CountryFlag,
        color: ColorRgba,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) {
        if flag.texture.is_valid() {
            gfx.texture_set(flag.texture);
            gfx.set_color(color);
            gfx.quads_set_rotation(0.0);
            gfx.render_quad_container_ex(self.flags_quad_container_index, 0, -1, x, y, w, h);
        }
    }

    /// `Render(int CountryCode, ...)`.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &self,
        gfx: &mut Graphics,
        code: i32,
        color: ColorRgba,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    ) {
        self.render_flag(gfx, self.get_by_country_code(code), color, x, y, w, h);
    }
}

impl Component for CountryFlags {
    crate::component_any!();

    fn on_init(&mut self, ctx: &mut Ctx<'_>) {
        self.load_countryflags_indexfile(ctx);

        let mut gfx = ctx.media.graphics.borrow_mut();
        self.flags_quad_container_index = gfx.create_quad_container(false);
        gfx.set_color_rgba(1.0, 1.0, 1.0, 1.0);
        gfx.quads_set_subset(0.0, 0.0, 1.0, 1.0);
        gfx.quad_container_add_sprite_rect(self.flags_quad_container_index, 0.0, 0.0, 1.0, 1.0);
        gfx.quad_container_upload(self.flags_quad_container_index);
    }
}
