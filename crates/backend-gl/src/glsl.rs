//! GLSL source preprocessing: `CGLSLCompiler`
//! (`engine/client/backend/glsl_shader_compiler.{h,cpp}`) and the text part of
//! `CGLSL::LoadShader` (`opengl/opengl_sl.cpp`), which builds the exact
//! source that is passed to `glShaderSource`.
//!
//! Shader files are read the way `CLineReader` (`engine/shared/linereader`)
//! reads them: a UTF-8 BOM is skipped, lines end at `\n` or `\r\n`, lines
//! with invalid UTF-8 or control characters other than `\t` are dropped and
//! a trailing empty line is not returned.

use renet_shared::str::utf8_check;

/// `CGLSLCompiler::EShaderType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShaderType {
    Vertex,
    Fragment,
}

/// `CGLSLCompiler::ETextureReplaceType`: what `texture` becomes for GLSL
/// versions before 3.3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureReplaceType {
    Texture2D,
    Texture3D,
    Texture2DArray,
}

/// `CGLSLCompiler`: target GLSL version, defines and the line rewriting for
/// old OpenGL and OpenGL ES.
#[derive(Clone, Debug)]
pub struct GlslCompiler {
    defines: Vec<(String, String)>,
    gl_major: i32,
    gl_minor: i32,
    gl_patch: i32,
    is_gles: bool,
    texture_lod_bias: f32,
    has_texture_array: bool,
    texture_replace_type: TextureReplaceType,
}

/// `str_isspace`.
fn is_space(c: u8) -> bool {
    matches!(c, b' ' | b'\n' | b'\r' | b'\t')
}

/// `aTmpStr[1024]`: a word holds at most 1023 bytes.
const MAX_WORD: usize = 1023;

/// Reads the next word of `buf` from `*pos`: up to [`MAX_WORD`] bytes that are
/// neither whitespace, `(` nor `.`.
fn read_word<'a>(buf: &'a [u8], pos: &mut usize) -> &'a [u8] {
    let start = *pos;
    while *pos < buf.len()
        && *pos - start < MAX_WORD
        && !is_space(buf[*pos])
        && buf[*pos] != b'('
        && buf[*pos] != b'.'
    {
        *pos += 1;
    }
    &buf[start..*pos]
}

impl GlslCompiler {
    /// `CGLSLCompiler(Major, Minor, Patch, IsOpenGLES, TextureLODBias)`.
    pub fn new(
        gl_major: i32,
        gl_minor: i32,
        gl_patch: i32,
        is_gles: bool,
        texture_lod_bias: f32,
    ) -> Self {
        GlslCompiler {
            defines: Vec::new(),
            gl_major,
            gl_minor,
            gl_patch,
            is_gles,
            texture_lod_bias,
            has_texture_array: false,
            texture_replace_type: TextureReplaceType::Texture2D,
        }
    }

    pub fn set_has_texture_array(&mut self, texture_array: bool) {
        self.has_texture_array = texture_array;
    }

    pub fn set_texture_replace_type(&mut self, ty: TextureReplaceType) {
        self.texture_replace_type = ty;
    }

    pub fn add_define(&mut self, name: &str, value: &str) {
        self.defines.push((name.to_owned(), value.to_owned()));
    }

    pub fn clear_defines(&mut self) {
        self.defines.clear();
    }

    /// GLSL 3.30+ (or GLSL ES 3.00+) is used as written.
    fn is_new_opengl(&self) -> bool {
        if self.is_gles {
            self.gl_major >= 3
        } else {
            self.gl_major >= 4 || (self.gl_major == 3 && self.gl_minor == 3)
        }
    }

    /// `ParseLine`: one source line rewritten for the target version.
    pub fn parse_line(&self, line: &[u8], ty: ShaderType) -> Vec<u8> {
        let mut out = Vec::with_capacity(line.len() + 16);
        self.parse_line_into(&mut out, line, ty);
        out
    }

    fn parse_line_into(&self, out: &mut Vec<u8>, line: &[u8], ty: ShaderType) {
        if !self.is_new_opengl() {
            self.parse_line_old_opengl(out, line, ty);
        } else if self.is_gles {
            self.parse_line_gles(out, line);
        } else {
            out.extend_from_slice(line);
        }
    }

    fn parse_line_old_opengl(&self, out: &mut Vec<u8>, buf: &[u8], ty: ShaderType) {
        let mut pos = 0;
        while pos < buf.len() {
            while pos < buf.len() && is_space(buf[pos]) {
                out.push(buf[pos]);
                pos += 1;
            }

            let word = read_word(buf, &mut pos);
            if !word.is_empty() {
                match word {
                    b"layout" => {
                        // search for ' in'
                        while pos < buf.len() && !buf[pos..].starts_with(b" in") {
                            pos += 1;
                        }
                        if buf[pos..].starts_with(b" in") {
                            out.extend_from_slice(b"attribute");
                            out.extend_from_slice(&buf[pos + 3..]);
                            return;
                        }
                        log::info!(target: "shadercompiler", "Fix shader for older OpenGL versions.");
                    }
                    b"noperspective" | b"smooth" | b"flat" => {
                        // search for 'in' or 'out', keeping what is in between
                        while pos < buf.len()
                            && !buf[pos..].starts_with(b"in")
                            && !buf[pos..].starts_with(b"out")
                        {
                            out.push(buf[pos]);
                            pos += 1;
                        }
                        if buf[pos..].starts_with(b"in") {
                            pos += 2;
                        } else if buf[pos..].starts_with(b"out") {
                            pos += 3;
                        } else {
                            log::info!(target: "shadercompiler", "Fix shader for older OpenGL versions.");
                        }
                        out.extend_from_slice(b"varying");
                        out.extend_from_slice(&buf[pos..]);
                        return;
                    }
                    b"out" | b"in" => {
                        if ty == ShaderType::Fragment && word == b"out" {
                            return;
                        }
                        out.extend_from_slice(b"varying");
                        out.extend_from_slice(&buf[pos..]);
                        return;
                    }
                    b"FragClr" => {
                        out.extend_from_slice(b"gl_FragColor");
                        out.extend_from_slice(&buf[pos..]);
                        return;
                    }
                    b"texture" => {
                        out.extend_from_slice(match self.texture_replace_type {
                            TextureReplaceType::Texture2D => b"texture2D".as_slice(),
                            TextureReplaceType::Texture3D => b"texture3D",
                            TextureReplaceType::Texture2DArray => b"texture2DArray",
                        });
                        self.parse_line_into(out, &buf[pos..], ty);
                        return;
                    }
                    _ => out.extend_from_slice(word),
                }
            }

            if pos < buf.len() {
                out.push(buf[pos]);
                pos += 1;
            }
        }
    }

    fn parse_line_gles(&self, out: &mut Vec<u8>, buf: &[u8]) {
        let mut pos = 0;
        while pos < buf.len() {
            while pos < buf.len() && is_space(buf[pos]) {
                out.push(buf[pos]);
                pos += 1;
            }

            let word = read_word(buf, &mut pos);
            if !word.is_empty() {
                if word == b"noperspective" {
                    // GLES has no noperspective; the centroid qualifier is
                    // dropped with it so that vertex outputs and fragment
                    // inputs keep matching.
                    let mut skip = pos;
                    while skip < buf.len() && is_space(buf[skip]) {
                        skip += 1;
                    }
                    if buf[skip..].starts_with(b"centroid") {
                        pos = skip + b"centroid".len();
                    }
                    out.extend_from_slice(&buf[pos..]);
                    return;
                } else if word == b"texture" {
                    // the LOD bias is not global state on GLES: pass it to
                    // every texture() call
                    out.extend_from_slice(b"texture");
                    let mut brackets = 1;
                    while pos < buf.len() && buf[pos] != b'(' {
                        out.push(buf[pos]);
                        pos += 1;
                    }
                    if pos < buf.len() {
                        out.push(buf[pos]);
                        pos += 1;
                    }
                    while pos < buf.len() {
                        if buf[pos] == b'(' {
                            brackets += 1;
                        }
                        if buf[pos] == b')' {
                            brackets -= 1;
                        }
                        if brackets == 0 {
                            // `std::to_string(float)` is `%f`
                            out.extend_from_slice(
                                format!(", {:.6})", self.texture_lod_bias).as_bytes(),
                            );
                            pos += 1;
                            break;
                        }
                        out.push(buf[pos]);
                        pos += 1;
                    }
                    out.extend_from_slice(&buf[pos..]);
                    return;
                } else {
                    out.extend_from_slice(word);
                }
            }

            if pos < buf.len() {
                out.push(buf[pos]);
                pos += 1;
            }
        }
    }

    /// The source `CGLSL::LoadShader` passes to `glShaderSource` for a shader
    /// file, as its list of lines (each ending in `\r\n`). `None` when the
    /// file cannot be read as text (`io_read_all_str` refuses files with NUL
    /// bytes).
    pub fn shader_lines(&self, file: &[u8], ty: ShaderType) -> Option<Vec<String>> {
        let lines = read_lines(file)?;
        let is_new = self.is_new_opengl();
        let postfix = if self.is_gles { " es\r\n" } else { " core\r\n" };
        let mut out: Vec<String> = Vec::with_capacity(lines.len() + 16);

        if is_new {
            out.push(format!(
                "#version {}{}{}{postfix}",
                self.gl_major, self.gl_minor, self.gl_patch
            ));
        } else if self.gl_major == 3 {
            match self.gl_minor {
                0 => out.push("#version 130 \r\n".into()),
                1 => out.push("#version 140 \r\n".into()),
                2 => out.push("#version 150 \r\n".into()),
                _ => {}
            }
        } else if self.gl_major == 2 {
            match self.gl_minor {
                0 => out.push("#version 110 \r\n".into()),
                1 => out.push("#version 120 \r\n".into()),
                _ => {}
            }
        }

        if self.is_gles && ty == ShaderType::Fragment {
            for sampler in [
                "float",
                "sampler2D",
                "sampler3D",
                "samplerCube",
                "samplerCubeShadow",
                "sampler2DShadow",
                "sampler2DArray",
                "sampler2DArrayShadow",
            ] {
                out.push(format!("precision highp {sampler}; \r\n"));
            }
        }

        for (name, value) in &self.defines {
            out.push(format!("#define {name} {value}\r\n"));
        }

        if ty == ShaderType::Fragment && !is_new && self.gl_major <= 3 && self.has_texture_array {
            out.push("#extension GL_EXT_texture_array : enable\r\n".into());
        }

        for line in lines {
            let mut parsed = self.parse_line(line, ty);
            parsed.extend_from_slice(b"\r\n");
            // the input lines are valid UTF-8 and the rewriting only splits
            // and inserts at ASCII bytes
            out.push(String::from_utf8_lossy(&parsed).into_owned());
        }
        Some(out)
    }
}

/// `CLineReader::IsValidLine`.
fn is_valid_line(line: &[u8]) -> bool {
    utf8_check(line) && line.iter().all(|&c| c >= b' ' || c == b'\t')
}

/// `io_read_all_str` + `CLineReader::OpenBuffer`/`Get` until it returns null.
fn read_lines(data: &[u8]) -> Option<Vec<&[u8]>> {
    if data.contains(&0) {
        return None;
    }
    let mut pos = if data.starts_with(b"\xEF\xBB\xBF") {
        3
    } else {
        0
    };
    let mut lines = Vec::new();
    loop {
        let start = pos;
        let mut last = false;
        let end;
        loop {
            if pos >= data.len() {
                last = true;
                end = pos;
                break;
            }
            if data[pos] == b'\n' {
                end = pos;
                pos += 1;
                break;
            }
            if data[pos] == b'\r' && data.get(pos + 1) == Some(&b'\n') {
                end = pos;
                pos += 2;
                break;
            }
            pos += 1;
        }
        let line = &data[start..end];
        if !is_valid_line(line) {
            if last {
                return Some(lines);
            }
            continue;
        }
        if last && line.is_empty() {
            return Some(lines);
        }
        lines.push(line);
        if last {
            return Some(lines);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_reader_rules() {
        let l = read_lines(b"\xEF\xBB\xBFa\r\nb\n\nc\rd\ne\x01\nf\tg\n").unwrap();
        assert_eq!(l, vec![b"a".as_slice(), b"b", b"", b"f\tg"]);
        assert_eq!(read_lines(b"x\0y"), None);
        assert_eq!(read_lines(b"").unwrap(), Vec::<&[u8]>::new());
        assert_eq!(read_lines(b"last").unwrap(), vec![b"last".as_slice()]);
    }

    #[test]
    fn old_gl_rewrites() {
        let c = GlslCompiler::new(2, 1, 0, false, -0.5);
        let p = |s: &str, t| String::from_utf8(c.parse_line(s.as_bytes(), t)).unwrap();
        assert_eq!(
            p("layout (location = 0) in vec2 inPos;", ShaderType::Vertex),
            "attribute vec2 inPos;"
        );
        assert_eq!(
            p("noperspective out vec4 c;", ShaderType::Vertex),
            " varying vec4 c;"
        );
        assert_eq!(p("out vec4 FragClr;", ShaderType::Fragment), "");
        assert_eq!(
            p("\tFragClr = texture(gS, t.xy);", ShaderType::Fragment),
            "\tgl_FragColor = texture(gS, t.xy);"
        );
        assert_eq!(
            p("v = texture(gS, t.xy);", ShaderType::Fragment),
            "v = texture2D(gS, t.xy);"
        );
    }

    #[test]
    fn gles_rewrites() {
        let c = GlslCompiler::new(3, 0, 0, true, -0.5);
        let p =
            |s: &str| String::from_utf8(c.parse_line(s.as_bytes(), ShaderType::Fragment)).unwrap();
        assert_eq!(p("noperspective centroid in vec4 c;"), " in vec4 c;");
        assert_eq!(
            p("v = texture(s, vec2(a, b)) * c;"),
            "v = texture(s, vec2(a, b), -0.500000) * c;"
        );
    }
}
