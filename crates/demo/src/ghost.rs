//! `CGhostRecorder` / `CGhostLoader` (`engine/client/ghost.cpp`): race
//! ghost files. Items are runs of 32-bit words; consecutive items of the
//! same type are stored as word-wise differences, 50 items per chunk, each
//! chunk varint + Huffman compressed.

use std::io::{Seek, SeekFrom, Write};
use std::sync::Arc;

use log::{error, info};

use crate::chunk;
use crate::cstr::{copy_into, field_str, has_null};
use crate::recorder::read_full;
use crate::storage::{DemoFile, DemoStorage};
use crate::{MAX_TICK, MIN_TICK, Sha256Digest, sha256_str, storage_type};
use renet_shared::str::utf8_check;

/// `MAX_ITEM_SIZE`
pub const MAX_ITEM_SIZE: usize = 128;
/// `NUM_ITEMS_PER_CHUNK`
pub const NUM_ITEMS_PER_CHUNK: usize = 50;
/// `MAX_CHUNK_SIZE`
pub const MAX_CHUNK_SIZE: usize = MAX_ITEM_SIZE * NUM_ITEMS_PER_CHUNK;
/// `MAX_NAME_LENGTH`
pub const MAX_NAME_LENGTH: usize = 16;

/// `gs_aHeaderMarker` of ghost.cpp.
pub const GHOST_HEADER_MARKER: [u8; 8] = *b"TWGHOST\0";
/// `gs_CurVersion` of ghost.cpp.
pub const GHOST_VERSION_CURRENT: u8 = 6;

/// `CGhostInfo`
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GhostInfo {
    pub owner: String,
    pub map: String,
    pub num_ticks: i32,
    pub time: i32,
}

/// `CGhostHeader` (versions 4-6; 133 bytes on disk).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GhostHeader {
    pub marker: [u8; 8],
    pub version: u8,
    pub owner: [u8; MAX_NAME_LENGTH],
    pub map: [u8; 64],
    /// Map CRC before version 6.
    pub zeroes: [u8; 4],
    pub num_ticks: [u8; 4],
    pub time: [u8; 4],
    pub map_sha256: Sha256Digest,
}

impl Default for GhostHeader {
    fn default() -> Self {
        GhostHeader {
            marker: [0; 8],
            version: 0,
            owner: [0; MAX_NAME_LENGTH],
            map: [0; 64],
            zeroes: [0; 4],
            num_ticks: [0; 4],
            time: [0; 4],
            map_sha256: [0; 32],
        }
    }
}

impl GhostHeader {
    /// `sizeof(CGhostHeader)`
    pub const SIZE: usize = 8 + 1 + MAX_NAME_LENGTH + 64 + 4 + 4 + 4 + 32;
    /// `offsetof(CGhostHeader, m_aNumTicks)`
    pub const NUM_TICKS_OFFSET: u64 = 8 + 1 + MAX_NAME_LENGTH as u64 + 64 + 4;

    pub fn to_bytes(&self) -> [u8; Self::SIZE] {
        let mut out = [0u8; Self::SIZE];
        let mut pos = 0;
        for part in [
            &self.marker[..],
            &[self.version],
            &self.owner,
            &self.map,
            &self.zeroes,
            &self.num_ticks,
            &self.time,
            &self.map_sha256,
        ] {
            out[pos..pos + part.len()].copy_from_slice(part);
            pos += part.len();
        }
        out
    }

    /// From the first `SIZE - 32` bytes (everything but the SHA256).
    fn from_bytes_without_sha(b: &[u8]) -> Self {
        let mut h = GhostHeader::default();
        let mut pos = 0;
        let mut take = |dst: &mut [u8]| {
            dst.copy_from_slice(&b[pos..pos + dst.len()]);
            pos += dst.len();
        };
        take(&mut h.marker);
        let mut v = [0u8; 1];
        take(&mut v);
        h.version = v[0];
        take(&mut h.owner);
        take(&mut h.map);
        take(&mut h.zeroes);
        take(&mut h.num_ticks);
        take(&mut h.time);
        h
    }

    /// `GetTicks`
    pub fn get_ticks(&self) -> i32 {
        u32::from_be_bytes(self.num_ticks) as i32
    }
    /// `GetTime`
    pub fn get_time(&self) -> i32 {
        u32::from_be_bytes(self.time) as i32
    }
    /// `ToGhostInfo`
    pub fn to_ghost_info(&self) -> GhostInfo {
        GhostInfo {
            owner: field_str(&self.owner),
            map: field_str(&self.map),
            num_ticks: self.get_ticks(),
            time: self.get_time(),
        }
    }
}

/// `CGhostItem`
#[derive(Clone, Debug)]
struct GhostItem {
    data: Vec<u32>,
    ty: i32,
}

fn to_words(data: &[u8]) -> Vec<u32> {
    data.chunks_exact(4)
        .map(|c| u32::from_ne_bytes(c.try_into().unwrap()))
        .collect()
}

fn assert_item(ty: i32, size: usize) {
    assert!((0..=u8::MAX as i32).contains(&ty), "Type invalid");
    assert!(
        size > 0 && size <= MAX_ITEM_SIZE && size.is_multiple_of(4),
        "Size invalid"
    );
}

/// `CGhostRecorder`
pub struct GhostRecorder {
    storage: Arc<dyn DemoStorage>,
    file: Option<Box<dyn DemoFile>>,
    filename: String,
    /// The chunk being filled, as words (`m_aBuffer` .. `m_pBufferPos`).
    buffer: Vec<u32>,
    buffer_num_items: usize,
    last_item: Option<GhostItem>,
}

impl GhostRecorder {
    /// `CGhostRecorder()` + `Init()`.
    pub fn new(storage: Arc<dyn DemoStorage>) -> Self {
        GhostRecorder {
            storage,
            file: None,
            filename: String::new(),
            buffer: Vec::new(),
            buffer_num_items: 0,
            last_item: None,
        }
    }

    /// `Start(pFilename, pMap, MapSha256, pName)`. Panics if already recording.
    pub fn start(
        &mut self,
        filename: &str,
        map: &str,
        map_sha256: &Sha256Digest,
        name: &str,
    ) -> bool {
        assert!(self.file.is_none(), "File already open");
        let Some(mut file) = self.storage.open_write(filename, storage_type::SAVE) else {
            info!(target: "ghost_recorder|color=a59999", "Unable to open '{filename}' for recording");
            return false;
        };
        self.filename = filename.to_owned();

        // write header
        let mut header = GhostHeader {
            marker: GHOST_HEADER_MARKER,
            version: GHOST_VERSION_CURRENT,
            map_sha256: *map_sha256,
            ..Default::default()
        };
        copy_into(&mut header.owner, name.as_bytes());
        copy_into(&mut header.map, map.as_bytes());
        let _ = file.write_all(&header.to_bytes());
        self.file = Some(file);

        self.last_item = None;
        self.reset_buffer();

        info!(target: "ghost_recorder|color=a59999", "Recording to '{filename}'");
        true
    }

    fn reset_buffer(&mut self) {
        self.buffer.clear();
        self.buffer_num_items = 0;
    }

    /// `WriteData(Type, pData, Size)`: `data` is the item's raw bytes (a
    /// multiple of 4, at most [`MAX_ITEM_SIZE`]). Panics when not recording
    /// or on an invalid type/size (upstream `dbg_assert`).
    pub fn write_data(&mut self, ty: i32, data: &[u8]) {
        assert!(self.file.is_some(), "File not open");
        assert_item(ty, data.len());
        // Upstream checks the space left with `m_pBufferEnd`, which the
        // recorder never moves: the check only triggers on an empty buffer
        // (flushing nothing). 50 items of at most 128 bytes always fit.

        let item = GhostItem {
            data: to_words(data),
            ty,
        };
        match &self.last_item {
            Some(last) if last.ty == item.ty => {
                assert!(
                    last.data.len() == item.data.len(),
                    "Size mismatch between current and last item"
                );
                self.buffer.extend(
                    item.data
                        .iter()
                        .zip(&last.data)
                        .map(|(c, p)| c.wrapping_sub(*p)),
                );
            }
            _ => {
                self.flush_chunk();
                self.buffer.extend_from_slice(&item.data);
            }
        }

        self.last_item = Some(item);
        self.buffer_num_items += 1;
        if self.buffer_num_items >= NUM_ITEMS_PER_CHUNK {
            self.flush_chunk();
        }
    }

    fn flush_chunk(&mut self) {
        assert!(self.file.is_some(), "File not open");
        if self.buffer.is_empty() || self.buffer_num_items == 0 {
            return;
        }
        let last_ty = self
            .last_item
            .as_ref()
            .expect("Tried to flush chunk without last item")
            .ty;

        let ints: Vec<i32> = self.buffer.iter().map(|&w| w as i32).collect();
        let out = match chunk::compress(&ints, MAX_CHUNK_SIZE, MAX_CHUNK_SIZE) {
            Ok(out) => out,
            Err(e) => {
                let step = match e {
                    chunk::CodecError::Varint => "intpack",
                    chunk::CodecError::Huffman => "network",
                };
                info!(target: "ghost_recorder|color=a59999", "Failed to write chunk to '{}': error during {step} compression", self.filename);
                self.last_item = None;
                self.reset_buffer();
                return;
            }
        };
        let size = out.len();
        let header = [
            (last_ty & 0xff) as u8,
            (self.buffer_num_items & 0xff) as u8,
            ((size >> 8) & 0xff) as u8,
            (size & 0xff) as u8,
        ];
        let file = self.file.as_mut().expect("File not open");
        let _ = file.write_all(&header);
        let _ = file.write_all(&out);

        self.last_item = None;
        self.reset_buffer();
    }

    /// `Stop(Ticks, Time)`: writes the tick count and time, or deletes the
    /// file when either is not positive.
    pub fn stop(&mut self, ticks: i32, time: i32) {
        if self.file.is_none() {
            return;
        }
        let discard = ticks <= 0 || time <= 0;
        if !discard {
            self.flush_chunk();
            let file = self.file.as_mut().expect("file open");
            // write number of ticks and time
            let _ = file.seek(SeekFrom::Start(GhostHeader::NUM_TICKS_OFFSET));
            let _ = file.write_all(&(ticks as u32).to_be_bytes());
            let _ = file.write_all(&(time as u32).to_be_bytes());
        }
        if let Some(mut f) = self.file.take() {
            let _ = f.flush();
        }
        if discard {
            self.storage.remove_file(&self.filename, storage_type::SAVE);
        }
        info!(target: "ghost_recorder|color=a59999", "Stopped recording to '{}'", self.filename);
        self.filename.clear();
    }

    pub fn is_recording(&self) -> bool {
        self.file.is_some()
    }
}

/// `CGhostLoader`
pub struct GhostLoader {
    storage: Arc<dyn DemoStorage>,
    /// `g_Config.m_ClRaceGhostStrictMap` (default 0).
    pub strict_map: bool,
    file: Option<Box<dyn DemoFile>>,
    filename: String,
    header: GhostHeader,
    info: GhostInfo,
    /// Decoded words of the current chunk (`m_aBuffer` .. `m_pBufferEnd`).
    buffer: Vec<u32>,
    /// Read position in `buffer`, in words.
    buffer_pos: usize,
    buffer_num_items: i32,
    buffer_cur_item: i32,
    buffer_prev_item: i32,
    last_item: Option<GhostItem>,
}

impl GhostLoader {
    /// `CGhostLoader()` + `Init()`.
    pub fn new(storage: Arc<dyn DemoStorage>) -> Self {
        GhostLoader {
            storage,
            strict_map: false,
            file: None,
            filename: String::new(),
            header: GhostHeader::default(),
            info: GhostInfo::default(),
            buffer: Vec::new(),
            buffer_pos: 0,
            buffer_num_items: 0,
            buffer_cur_item: 0,
            buffer_prev_item: -1,
            last_item: None,
        }
    }

    fn reset_buffer(&mut self) {
        self.buffer.clear();
        self.buffer_pos = 0;
        self.buffer_num_items = 0;
        self.buffer_cur_item = 0;
        self.buffer_prev_item = -1;
    }

    fn read_header(
        &self,
        filename: &str,
        map: &str,
        map_sha256: &Sha256Digest,
        map_crc: u32,
        log_map_mismatch: bool,
    ) -> Option<(GhostHeader, Box<dyn DemoFile>)> {
        let Some(mut file) = self.storage.open_read(filename, storage_type::SAVE) else {
            error!(target: "ghost_loader|color=a59999", "Failed to open ghost file '{filename}' for reading");
            return None;
        };
        // io_length
        let file_size = file
            .seek(SeekFrom::End(0))
            .ok()
            .and_then(|l| file.seek(SeekFrom::Start(0)).ok().map(|_| l as i64))
            .unwrap_or(-1);

        let mut b = [0u8; GhostHeader::SIZE - 32];
        if read_full(&mut *file, &mut b) != b.len() {
            error!(target: "ghost_loader|color=a59999", "Failed to read ghost file '{filename}': failed to read header");
            return None;
        }
        let mut header = GhostHeader::from_bytes_without_sha(&b);
        if !validate_header(&header, filename, file_size) {
            return None;
        }
        if header.version >= 6 && read_full(&mut *file, &mut header.map_sha256) != 32 {
            error!(target: "ghost_loader|color=a59999", "Failed to read ghost file '{filename}': failed to read header map SHA256");
            return None;
        }
        if !self.check_header_map(
            &header,
            filename,
            map,
            map_sha256,
            map_crc,
            log_map_mismatch,
        ) {
            return None;
        }
        Some((header, file))
    }

    fn check_header_map(
        &self,
        header: &GhostHeader,
        filename: &str,
        map: &str,
        map_sha256: &Sha256Digest,
        map_crc: u32,
        log_map_mismatch: bool,
    ) -> bool {
        let ghost_map = &header.map[..renet_shared::str::c_len(&header.map)];
        if ghost_map != map.as_bytes() {
            if log_map_mismatch {
                error!(target: "ghost_loader|color=a59999", "Failed to read ghost file '{filename}': ghost map name '{}' does not match current map '{map}'", field_str(&header.map));
            }
            return false;
        }
        if header.version >= 6 {
            if header.map_sha256 != *map_sha256 && self.strict_map {
                if log_map_mismatch {
                    error!(target: "ghost_loader|color=a59999", "Failed to read ghost file '{filename}': ghost map SHA256 mismatch (wanted='{}', ghost='{}')", sha256_str(map_sha256), sha256_str(&header.map_sha256));
                }
                return false;
            }
        } else {
            let ghost_crc = u32::from_be_bytes(header.zeroes);
            if ghost_crc != map_crc && self.strict_map {
                if log_map_mismatch {
                    error!(target: "ghost_loader|color=a59999", "Failed to read ghost file '{filename}': ghost map CRC mismatch (wanted='{map_crc:08x}', ghost='{ghost_crc:08x}')");
                }
                return false;
            }
        }
        true
    }

    /// `Load(pFilename, pMap, MapSha256, MapCrc)`. Panics if a file is open.
    pub fn load(
        &mut self,
        filename: &str,
        map: &str,
        map_sha256: &Sha256Digest,
        map_crc: u32,
    ) -> bool {
        assert!(self.file.is_none(), "File already open");
        let Some((header, file)) = self.read_header(filename, map, map_sha256, map_crc, true)
        else {
            return false;
        };
        self.file = Some(file);
        self.filename = filename.to_owned();
        self.header = header;
        self.info = header.to_ghost_info();
        self.last_item = None;
        self.reset_buffer();
        true
    }

    fn read_chunk(&mut self) -> Option<i32> {
        if self.header.version != 4 {
            self.last_item = None;
        }
        self.reset_buffer();

        let file = self.file.as_mut().expect("File not open");
        let mut h = [0u8; 4];
        let n = read_full(&mut **file, &mut h);
        if n != h.len() {
            if n != 0 {
                error!(target: "ghost_loader|color=a59999", "Failed to read ghost file '{}': chunk header truncated", self.filename);
            }
            return None; // EOF
        }
        let ty = h[0] as i32;
        let size = ((h[2] as usize) << 8) | h[3] as usize;
        self.buffer_num_items = h[1] as i32;

        if size == 0 || size > MAX_CHUNK_SIZE {
            error!(target: "ghost_loader|color=a59999", "Failed to read ghost file '{}': invalid chunk header size", self.filename);
            return None;
        }
        let mut data = vec![0u8; size];
        if read_full(&mut **file, &mut data) != size {
            error!(target: "ghost_loader|color=a59999", "Failed to read ghost file '{}': error reading chunk data", self.filename);
            return None;
        }
        match chunk::decompress(&data, MAX_CHUNK_SIZE, MAX_CHUNK_SIZE / 4) {
            Ok(ints) => self.buffer = ints.into_iter().map(|i| i as u32).collect(),
            Err(chunk::CodecError::Huffman) => {
                error!(target: "ghost_loader|color=a59999", "Failed to read ghost file '{}': error during network decompression", self.filename);
                return None;
            }
            Err(chunk::CodecError::Varint) => {
                error!(target: "ghost_loader|color=a59999", "Failed to read ghost file '{}': error during intpack decompression", self.filename);
                return None;
            }
        }
        Some(ty)
    }

    /// `ReadNextType`: the type of the next item, `None` at EOF or on error.
    pub fn read_next_type(&mut self) -> Option<i32> {
        assert!(self.file.is_some(), "File not open");
        let ty = if self.buffer_cur_item != self.buffer_prev_item
            && self.buffer_cur_item < self.buffer_num_items
        {
            self.last_item
                .as_ref()
                .expect("Buffer contains items but last item is unset")
                .ty
        } else {
            self.read_chunk()? // error or EOF
        };
        self.buffer_prev_item = self.buffer_cur_item;
        Some(ty)
    }

    /// `ReadData(Type, pData, Size)`: fills `out` (a multiple of 4, at most
    /// [`MAX_ITEM_SIZE`] bytes) with the next item.
    pub fn read_data(&mut self, ty: i32, out: &mut [u8]) -> bool {
        assert!(self.file.is_some(), "File not open");
        assert_item(ty, out.len());
        let words = out.len() / 4;
        let left = self.buffer.len() - self.buffer_pos;
        if left < words {
            error!(target: "ghost_loader|color=a59999", "Failed to read ghost file '{}': not enough data (type='{ty}', got='{}', wanted='{}')", self.filename, left * 4, out.len());
            return false;
        }
        let src = &self.buffer[self.buffer_pos..self.buffer_pos + words];
        let data: Vec<u32> = match &self.last_item {
            Some(last) if last.ty == ty => {
                assert!(
                    last.data.len() == words,
                    "Size mismatch between current and last item"
                );
                last.data
                    .iter()
                    .zip(src)
                    .map(|(p, d)| p.wrapping_add(*d))
                    .collect()
            }
            _ => src.to_vec(),
        };
        for (o, w) in out.chunks_exact_mut(4).zip(&data) {
            o.copy_from_slice(&w.to_ne_bytes());
        }
        self.last_item = Some(GhostItem { data, ty });
        self.buffer_pos += words;
        self.buffer_cur_item += 1;
        true
    }

    /// `Close`
    pub fn close(&mut self) {
        if self.file.take().is_none() {
            return;
        }
        self.filename.clear();
    }

    /// `GetInfo`
    pub fn info(&self) -> &GhostInfo {
        &self.info
    }

    /// `GetGhostInfo`: the header of a ghost file for this map, without
    /// logging map mismatches.
    pub fn get_ghost_info(
        &self,
        filename: &str,
        map: &str,
        map_sha256: &Sha256Digest,
        map_crc: u32,
    ) -> Option<GhostInfo> {
        let (header, _file) = self.read_header(filename, map, map_sha256, map_crc, false)?;
        Some(header.to_ghost_info())
    }
}

fn validate_header(header: &GhostHeader, filename: &str, file_size: i64) -> bool {
    if header.marker != GHOST_HEADER_MARKER {
        error!(target: "ghost_loader|color=a59999", "Failed to read ghost file '{filename}': invalid header marker");
        return false;
    }
    if header.version < 4 || header.version > GHOST_VERSION_CURRENT {
        error!(target: "ghost_loader|color=a59999", "Failed to read ghost file '{filename}': ghost version '{}' is not supported", header.version);
        return false;
    }
    if !has_null(&header.owner) || !utf8_check(&header.owner) {
        error!(target: "ghost_loader|color=a59999", "Failed to read ghost file '{filename}': owner name is invalid");
        return false;
    }
    if !has_null(&header.map) || !utf8_check(&header.map) {
        error!(target: "ghost_loader|color=a59999", "Failed to read ghost file '{filename}': map name is invalid");
        return false;
    }
    let num_ticks = header.get_ticks();
    if num_ticks <= 0 || num_ticks > MAX_TICK - MIN_TICK || num_ticks as i64 > file_size {
        error!(target: "ghost_loader|color=a59999", "Failed to read ghost file '{filename}': number of ticks '{num_ticks}' is invalid");
        return false;
    }
    let time = header.get_time();
    if time <= 0 {
        error!(target: "ghost_loader|color=a59999", "Failed to read ghost file '{filename}': time '{time}' is invalid");
        return false;
    }
    true
}
