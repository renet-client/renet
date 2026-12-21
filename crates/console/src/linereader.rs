//! Port of `src/engine/shared/linereader.cpp`.

use renet_shared::str::utf8_check;

/// `IsValidLine`: valid UTF-8 and no control character except `\t`.
fn is_valid_line(line: &[u8]) -> bool {
    utf8_check(line) && line.iter().all(|&c| c >= b' ' || c == b'\t')
}

/// `CLineReader`: splits a buffer into lines on `\n` and `\r\n`, skipping a
/// UTF-8 BOM, invalid lines and the empty line after a final newline.
pub struct LineReader {
    buf: Vec<u8>,
    pos: usize,
    read_last_line: bool,
}

impl LineReader {
    /// `OpenFile` after `io_read_all_str`: `None` if the data contains a NUL.
    pub fn open(data: Vec<u8>) -> Option<Self> {
        if data.contains(&0) {
            return None;
        }
        Some(Self::open_buffer(data))
    }

    /// `OpenBuffer`. The buffer ends at the first NUL, like a C string.
    pub fn open_buffer(mut buf: Vec<u8>) -> Self {
        if let Some(n) = buf.iter().position(|&b| b == 0) {
            buf.truncate(n);
        }
        let pos = if buf.starts_with(b"\xEF\xBB\xBF") {
            3
        } else {
            0
        };
        LineReader {
            buf,
            pos,
            read_last_line: false,
        }
    }

    /// `Get`: the next line (without line terminator), `None` at the end.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Option<&[u8]> {
        if self.read_last_line {
            return None;
        }
        let at = |b: &Vec<u8>, i: usize| b.get(i).copied().unwrap_or(0);
        let mut line_start = self.pos;
        loop {
            let c = at(&self.buf, self.pos);
            if c == 0 || c == b'\n' || (c == b'\r' && at(&self.buf, self.pos + 1) == b'\n') {
                let line_end = self.pos;
                if c == 0 {
                    self.read_last_line = true;
                } else {
                    self.pos += if c == b'\r' { 2 } else { 1 };
                }
                let line = &self.buf[line_start..line_end];
                if !is_valid_line(line) {
                    if self.read_last_line {
                        return None;
                    }
                    line_start = self.pos;
                    continue;
                }
                if self.read_last_line && line.is_empty() {
                    return None;
                }
                return Some(&self.buf[line_start..line_end]);
            }
            self.pos += 1;
        }
    }
}
