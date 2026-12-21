//! Port of `packer.h/.cpp`: `CPacker` and `CUnpacker`.

use crate::compression;
use crate::str as bstr;

/// `CPacker::PACKER_BUFFER_SIZE`.
pub const PACKER_BUFFER_SIZE: usize = 1024 * 2;

/// `CAbstractPacker` with a fixed capacity (default `PACKER_BUFFER_SIZE`).
#[derive(Clone, Debug)]
pub struct Packer {
    buf: Vec<u8>,
    capacity: usize,
    error: bool,
}

impl Default for Packer {
    fn default() -> Self {
        Self::with_capacity(PACKER_BUFFER_SIZE)
    }
}

impl Packer {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_capacity(capacity: usize) -> Self {
        Packer {
            buf: Vec::with_capacity(capacity),
            capacity,
            error: false,
        }
    }

    pub fn reset(&mut self) {
        self.error = false;
        self.buf.clear();
    }

    pub fn add_int(&mut self, i: i32) {
        if self.error {
            return;
        }
        let mut tmp = [0u8; compression::MAX_BYTES_PACKED];
        let room = (self.capacity - self.buf.len()).min(tmp.len());
        match compression::pack(&mut tmp[..room], i) {
            Some(n) => self.buf.extend_from_slice(&tmp[..n]),
            None => self.error = true,
        }
    }

    /// `AddString(pStr, Limit, AllowTruncation)`; `limit <= 0` means no limit.
    pub fn add_string_ex(&mut self, s: &[u8], limit: i32, allow_truncation: bool) {
        if self.error {
            return;
        }
        let prev = self.buf.len();
        let mut limit = if limit <= 0 {
            self.capacity as i32
        } else {
            limit
        };
        let end = bstr::c_len(s);
        let s = &s[..end];
        let mut pos = 0;
        while pos < s.len() {
            let mut cp = bstr::utf8_decode(s, &mut pos);
            if cp == -1 {
                cp = 0xfffd;
            }
            let mut enc = [0u8; 4];
            let len = bstr::utf8_encode(&mut enc, cp);
            if limit < len as i32 {
                if allow_truncation {
                    break;
                }
                self.error = true;
                self.buf.truncate(prev);
                return;
            }
            if self.buf.len() + len + 1 > self.capacity {
                self.error = true;
                self.buf.truncate(prev);
                return;
            }
            self.buf.extend_from_slice(&enc[..len]);
            limit -= len as i32;
        }
        self.buf.push(0);
    }

    pub fn add_string(&mut self, s: &str) {
        self.add_string_ex(s.as_bytes(), 0, true);
    }

    pub fn add_raw(&mut self, data: &[u8]) {
        if self.error {
            return;
        }
        if self.buf.len() + data.len() > self.capacity {
            self.error = true;
            return;
        }
        self.buf.extend_from_slice(data);
    }

    pub fn size(&self) -> usize {
        self.buf.len()
    }

    pub fn data(&self) -> &[u8] {
        &self.buf
    }

    pub fn error(&self) -> bool {
        self.error
    }
}

/// Sanitize flags of `CUnpacker::GetString`.
pub const SANITIZE: i32 = 1;
pub const SANITIZE_CC: i32 = 2;
pub const SKIP_START_WHITESPACES: i32 = 4;

/// `CUnpacker`.
#[derive(Clone, Debug)]
pub struct Unpacker<'a> {
    data: &'a [u8],
    pos: usize,
    error: bool,
}

impl<'a> Unpacker<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Unpacker {
            data,
            pos: 0,
            error: false,
        }
    }

    pub fn get_int(&mut self) -> i32 {
        if self.error {
            return 0;
        }
        if self.pos >= self.data.len() {
            self.error = true;
            return 0;
        }
        match compression::unpack(&self.data[self.pos..]) {
            Some((v, n)) => {
                self.pos += n;
                v
            }
            None => {
                self.error = true;
                0
            }
        }
    }

    pub fn get_int_or_default(&mut self, default: i32) -> i32 {
        if self.error {
            return 0;
        }
        if self.pos == self.data.len() {
            return default;
        }
        self.get_int()
    }

    pub fn get_uncompressed_int(&mut self) -> i32 {
        if self.error {
            return 0;
        }
        if self.pos + 4 > self.data.len() {
            self.error = true;
            return 0;
        }
        let v = i32::from_ne_bytes(self.data[self.pos..self.pos + 4].try_into().unwrap());
        self.pos += 4;
        v
    }

    pub fn get_uncompressed_int_or_default(&mut self, default: i32) -> i32 {
        if self.error {
            return 0;
        }
        if self.pos == self.data.len() {
            return default;
        }
        self.get_uncompressed_int()
    }

    /// `GetString(SanitizeType)`. Returns an empty string on error.
    pub fn get_string_ex(&mut self, sanitize_type: i32) -> String {
        if self.error {
            return String::new();
        }
        if self.pos >= self.data.len() {
            self.error = true;
            return String::new();
        }
        let start = self.pos;
        while self.data[self.pos] != 0 {
            self.pos += 1;
            if self.pos == self.data.len() {
                self.error = true;
                return String::new();
            }
        }
        let mut bytes = self.data[start..self.pos].to_vec();
        self.pos += 1;
        if !bstr::utf8_check(&bytes) {
            self.error = true;
            return String::new();
        }
        if sanitize_type & SANITIZE != 0 {
            bstr::sanitize(&mut bytes);
        } else if sanitize_type & SANITIZE_CC != 0 {
            bstr::sanitize_cc(&mut bytes);
        }
        if sanitize_type & SKIP_START_WHITESPACES != 0 {
            let skip = bstr::utf8_skip_whitespaces(&bytes);
            bytes.drain(..skip);
        }
        String::from_utf8(bytes).expect("checked by str_utf8_check")
    }

    pub fn get_string(&mut self) -> String {
        self.get_string_ex(SANITIZE)
    }

    pub fn get_raw(&mut self, size: i32) -> Option<&'a [u8]> {
        if self.error {
            return None;
        }
        if size < 0 || self.pos + size as usize > self.data.len() {
            self.error = true;
            return None;
        }
        let r = &self.data[self.pos..self.pos + size as usize];
        self.pos += size as usize;
        Some(r)
    }

    pub fn error(&self) -> bool {
        self.error
    }

    pub fn complete_data(&self) -> &'a [u8] {
        self.data
    }

    /// Bytes not consumed yet (used by callers that index `CompleteData()`).
    pub fn remaining(&self) -> &'a [u8] {
        &self.data[self.pos.min(self.data.len())..]
    }

    pub fn position(&self) -> usize {
        self.pos
    }
}
