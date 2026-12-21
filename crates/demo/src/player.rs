//! `CDemoPlayer`: loads, scans, plays back and seeks `.demo` files.

use std::io::{Seek, SeekFrom, Write};
use std::sync::Arc;

use log::{debug, error, info, warn};
use renet_snapshot::Snapshot;

use crate::chunk::{
    self, CHUNKMASK_SIZE, CHUNKMASK_TICK, CHUNKMASK_TICK_LEGACY, CHUNKMASK_TYPE,
    CHUNKTICKFLAG_KEYFRAME, CHUNKTICKFLAG_TICK_COMPRESSED, CHUNKTYPEFLAG_TICKMARKER, CodecError,
};
use crate::clock::{Clock, TIME_FREQ};
use crate::cstr::{fs_filename, split_file_extension_name};
use crate::header::{DemoHeader, MapInfo, TimelineMarkers};
use crate::recorder::read_full;
use crate::storage::{DemoFile, DemoStorage};
use crate::{
    DEMO_SPEED_INDEX_DEFAULT, DEMO_SPEEDS, DEMO_VERSION_OLD, DEMO_VERSION_SHA256,
    DEMO_VERSION_TICK_COMPRESSION, MAX_TICK, MAX_TIMELINE_MARKERS, MIN_TICK, SERVER_TICK_SPEED,
    SHA256_EXTENSION, SharedSnapshotDelta, sha256, sha256_str, storage_type,
};

/// `CSnapshot::MAX_SIZE`: the player's chunk buffers.
const BUFFER_SIZE: usize = renet_snapshot::MAX_SIZE;

/// `CDemoPlayer::IListener`: the client's snapshot and message handlers.
/// They get the playback state (`m_DemoPlayer.Info()` upstream).
pub trait DemoPlayerListener {
    fn on_demo_player_snapshot(&mut self, info: &PlaybackInfo, snap: &Snapshot);
    fn on_demo_player_message(&mut self, info: &PlaybackInfo, data: &[u8]);
}

/// `TUpdateIntraTimesFunc`
pub type UpdateIntraTimesFn = Box<dyn FnMut(&PlaybackInfo)>;

/// `IDemoPlayer::CInfo`
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DemoInfo {
    pub paused: bool,
    pub live_demo: bool,
    pub live_playback: bool,
    pub speed: f32,
    pub first_tick: i32,
    pub current_tick: i32,
    pub last_tick: i32,
    pub num_timeline_markers: i32,
    pub timeline_markers: [i32; MAX_TIMELINE_MARKERS],
}

impl Default for DemoInfo {
    fn default() -> Self {
        DemoInfo {
            paused: false,
            live_demo: false,
            live_playback: false,
            speed: 0.0,
            first_tick: 0,
            current_tick: 0,
            last_tick: 0,
            num_timeline_markers: 0,
            timeline_markers: [0; MAX_TIMELINE_MARKERS],
        }
    }
}

/// `CDemoPlayer::CPlaybackInfo`
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PlaybackInfo {
    pub header: DemoHeader,
    pub timeline_markers: TimelineMarkers,
    pub info: DemoInfo,
    pub last_update: i64,
    pub last_scan: i64,
    pub current_time: i64,
    pub next_tick: i32,
    pub previous_tick: i32,
    pub intra_tick: f32,
    pub intra_tick_since_prev: f32,
    pub tick_time: f32,
    pub live_state_updating: bool,
    pub live_state_failed_count: i32,
    pub live_state_unchanged_count: i32,
}

/// `IDemoPlayer::ETickOffset`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TickOffset {
    /// update the current tick again
    Current,
    /// go to the previous tick
    Previous,
    /// go to the next tick
    Next,
}

/// `CDemoPlayer::CKeyFrame`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyFrame {
    pub filepos: i64,
    pub tick: i32,
}

/// What `GetDemoInfo` reads, with the file positioned after the header
/// (at the map data).
pub struct DemoFileInfo {
    pub header: DemoHeader,
    pub timeline_markers: TimelineMarkers,
    pub map_info: MapInfo,
    pub file: Box<dyn DemoFile>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChunkHeader {
    Success,
    Error,
    Eof,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ScanResult {
    Success,
    ErrorRecoverable,
    ErrorUnrecoverable,
}

pub struct DemoPlayer {
    listener: Option<Box<dyn DemoPlayerListener>>,
    update_intra_times: Option<UpdateIntraTimesFn>,
    key_frames: Vec<KeyFrame>,
    file: Option<CFile>,
    map_offset: i64,
    filename: String,
    error_message: String,
    map_info: MapInfo,
    speed_index: usize,
    info: PlaybackInfo,
    last_snapshot_data: Snapshot,
    last_snapshot_data_size: i32,
    snapshot_delta: SharedSnapshotDelta,
    snapshot_delta_sixup: SharedSnapshotDelta,
    sixup: bool,
    clock: Arc<dyn Clock>,
    /// `m_UseVideo`: the recorder, for the client's own demo player.
    video: Option<Arc<dyn VideoControl>>,
    /// `m_WasRecording`
    was_recording: bool,
}

/// What `CDemoPlayer` asks of `IVideo::Current()` when it was made with
/// `UseVideo`.
pub trait VideoControl: Send + Sync {
    /// `IVideo::Current() != nullptr`
    fn is_current(&self) -> bool;
    /// `IVideo::Current()->Time()`
    fn time(&self) -> i64;
    /// `IVideo::Current()->Pause(Pause)` if `cl_video_pausewithdemo`
    fn pause_with_demo(&self, pause: bool);
    /// `IVideo::Current()->Stop()`
    fn stop(&self);
}

/// The demo file as `IOHANDLE` (a stdio `FILE *`) behaves on glibc: once a
/// read came up short, reads return nothing until the next seek (sticky
/// EOF). This matters for live demos that grow while they are played.
pub(crate) struct CFile {
    inner: Box<dyn DemoFile>,
    eof: bool,
}

impl CFile {
    fn new(inner: Box<dyn DemoFile>) -> Self {
        CFile { inner, eof: false }
    }

    /// `io_read`
    fn read(&mut self, buf: &mut [u8]) -> usize {
        if self.eof {
            return 0;
        }
        let n = read_full(&mut *self.inner, buf);
        if n < buf.len() {
            self.eof = true;
        }
        n
    }

    /// `io_tell`
    fn tell(&mut self) -> i64 {
        self.inner.stream_position().map(|p| p as i64).unwrap_or(-1)
    }

    /// `io_seek` / `io_skip`: true on success (upstream returns 0).
    fn seek(&mut self, pos: SeekFrom) -> bool {
        let ok = self.inner.seek(pos).is_ok();
        if ok {
            self.eof = false;
        }
        ok
    }
}

/// `ReadChunkHeader(pType, pSize, pTick)`: returns the result, type and size.
fn read_chunk_header(f: &mut CFile, version: u8, tick: &mut i32) -> (ChunkHeader, i32, i32) {
    let mut b = [0u8; 1];
    if f.read(&mut b) != 1 {
        return (ChunkHeader::Eof, 0, 0);
    }
    let c = b[0];
    if c & CHUNKTYPEFLAG_TICKMARKER != 0 {
        // decode tick marker
        let tickdelta_legacy = (c & CHUNKMASK_TICK_LEGACY) as i32; // compatibility
        let ty = (c & (CHUNKTYPEFLAG_TICKMARKER | CHUNKTICKFLAG_KEYFRAME)) as i32;
        let new_tick;
        if version < DEMO_VERSION_TICK_COMPRESSION && tickdelta_legacy != 0 {
            if *tick < 0 {
                // initial tick not initialized before a tick delta
                return (ChunkHeader::Error, ty, 0);
            }
            new_tick = tick.wrapping_add(tickdelta_legacy);
        } else if c & CHUNKTICKFLAG_TICK_COMPRESSED != 0 {
            if *tick < 0 {
                return (ChunkHeader::Error, ty, 0);
            }
            new_tick = tick.wrapping_add((c & CHUNKMASK_TICK) as i32);
        } else {
            let mut t = [0u8; 4];
            if f.read(&mut t) != 4 {
                return (ChunkHeader::Error, ty, 0);
            }
            new_tick = u32::from_be_bytes(t) as i32;
        }
        if !(MIN_TICK..MAX_TICK).contains(&new_tick) {
            // invalid tick
            return (ChunkHeader::Error, ty, 0);
        }
        *tick = new_tick;
        (ChunkHeader::Success, ty, 0)
    } else {
        // decode normal chunk
        let ty = ((c & CHUNKMASK_TYPE) >> 5) as i32;
        let mut size = (c & CHUNKMASK_SIZE) as i32;
        if size == 30 {
            let mut s = [0u8; 1];
            if f.read(&mut s) != 1 {
                return (ChunkHeader::Error, ty, size);
            }
            size = s[0] as i32;
        } else if size == 31 {
            let mut s = [0u8; 2];
            if f.read(&mut s) != 2 {
                return (ChunkHeader::Error, ty, size);
            }
            size = ((s[1] as i32) << 8) | s[0] as i32;
        }
        (ChunkHeader::Success, ty, size)
    }
}

/// `round_truncate`
fn round_truncate(f: f32) -> i32 {
    const IMIN: f32 = i32::MIN as f32;
    if (IMIN..-IMIN).contains(&f) {
        f as i32
    } else {
        i32::MIN
    }
}

/// The `float` to `size_t` conversion as GCC emits it on x86-64 (out of
/// range values are undefined behaviour in C++; this reproduces what the
/// original binary does with them).
fn f32_to_size_t(x: f32) -> u64 {
    const TWO63: f32 = 9.223_372e18;
    let cvtt = |v: f32| -> i64 {
        if (-TWO63..TWO63).contains(&v) {
            v as i64
        } else {
            i64::MIN
        }
    };
    // NaN takes the first branch (unordered compare)
    if x >= TWO63 {
        (cvtt(x - TWO63) as u64) ^ (1 << 63)
    } else {
        cvtt(x) as u64
    }
}

impl DemoPlayer {
    /// `CDemoPlayer(pSnapshotDelta, pSnapshotDeltaSixup, UseVideo)`;
    /// `clock` stands for `time_get`, the recorder is set with
    /// [`DemoPlayer::set_video`].
    pub fn new(
        snapshot_delta: SharedSnapshotDelta,
        snapshot_delta_sixup: SharedSnapshotDelta,
        clock: Arc<dyn Clock>,
    ) -> Self {
        DemoPlayer {
            listener: None,
            update_intra_times: None,
            key_frames: Vec::new(),
            file: None,
            map_offset: 0,
            filename: String::new(),
            error_message: String::new(),
            map_info: MapInfo::default(),
            speed_index: DEMO_SPEED_INDEX_DEFAULT,
            info: PlaybackInfo::default(),
            last_snapshot_data: Snapshot::empty(),
            last_snapshot_data_size: -1,
            snapshot_delta,
            snapshot_delta_sixup,
            sixup: false,
            clock,
            video: None,
            was_recording: false,
        }
    }

    /// The constructor's `UseVideo`: the recorder this player drives.
    pub fn set_video(&mut self, video: Option<Arc<dyn VideoControl>>) {
        self.video = video;
    }

    fn video_current(&self) -> Option<&Arc<dyn VideoControl>> {
        self.video.as_ref().filter(|v| v.is_current())
    }

    /// The constructor's `UpdateIntraTimesFunc`.
    pub fn set_update_intra_times(&mut self, f: Option<UpdateIntraTimesFn>) {
        self.update_intra_times = f;
    }

    /// `SetListener`
    pub fn set_listener(&mut self, listener: Option<Box<dyn DemoPlayerListener>>) {
        self.listener = listener;
    }

    pub fn take_listener(&mut self) -> Option<Box<dyn DemoPlayerListener>> {
        self.listener.take()
    }

    fn snapshot_delta(&self) -> &SharedSnapshotDelta {
        if self.sixup {
            &self.snapshot_delta_sixup
        } else {
            &self.snapshot_delta
        }
    }

    fn scan_file(&mut self) -> ScanResult {
        let Some(f) = self.file.as_mut() else {
            return ScanResult::ErrorUnrecoverable;
        };
        let version = self.info.header.version;
        let start_pos = f.tell();
        if start_pos < 0 {
            return ScanResult::ErrorUnrecoverable;
        }
        let key_frames = &mut self.key_frames;
        let info = &mut self.info.info;
        let reset = |f: &mut CFile, key_frames: &mut Vec<KeyFrame>, result: ScanResult| {
            // Cannot play or seek without at least one keyframe, also when the scan stopped early
            if !f.seek(SeekFrom::Start(start_pos as u64)) || key_frames.is_empty() {
                key_frames.clear();
                return ScanResult::ErrorUnrecoverable;
            }
            result
        };

        let mut chunk_tick = -1;
        if let Some(last) = key_frames.last() {
            if !f.seek(SeekFrom::Start(last.filepos as u64)) {
                return reset(f, key_frames, ScanResult::ErrorRecoverable);
            }
            let (r, _, size) = read_chunk_header(f, version, &mut chunk_tick);
            if r != ChunkHeader::Success || (size > 0 && !f.seek(SeekFrom::Current(size as i64))) {
                return reset(f, key_frames, ScanResult::ErrorRecoverable);
            }
        }

        loop {
            let current_pos = f.tell();
            if current_pos < 0 {
                return reset(f, key_frames, ScanResult::ErrorRecoverable);
            }
            let (r, ty, size) = read_chunk_header(f, version, &mut chunk_tick);
            match r {
                ChunkHeader::Eof => break,
                ChunkHeader::Error => return reset(f, key_frames, ScanResult::ErrorRecoverable),
                ChunkHeader::Success => {}
            }
            if ty & CHUNKTYPEFLAG_TICKMARKER as i32 != 0 {
                if ty & CHUNKTICKFLAG_KEYFRAME as i32 != 0 {
                    key_frames.push(KeyFrame {
                        filepos: current_pos,
                        tick: chunk_tick,
                    });
                }
                if info.first_tick == -1 {
                    info.first_tick = chunk_tick;
                }
                info.last_tick = chunk_tick;
            } else if size != 0 && !f.seek(SeekFrom::Current(size as i64)) {
                return reset(f, key_frames, ScanResult::ErrorRecoverable);
            }
        }
        reset(f, key_frames, ScanResult::Success)
    }

    fn do_tick(&mut self) {
        // update ticks
        self.info.previous_tick = self.info.info.current_tick;
        self.info.info.current_tick = self.info.next_tick;
        let mut chunk_tick = self.info.info.current_tick;

        self.update_times();

        let mut got_snapshot = false;
        loop {
            let version = self.info.header.version;
            let (r, ty, size) = match self.file.as_mut() {
                Some(f) => read_chunk_header(f, version, &mut chunk_tick),
                None => (ChunkHeader::Eof, 0, 0),
            };
            match r {
                ChunkHeader::Eof => {
                    if self.info.previous_tick == -1 {
                        self.stop("Empty demo");
                    } else {
                        self.pause();
                        // Stop rendering when reaching end of file
                        if self.video_current().is_some() {
                            self.stop("");
                        }
                    }
                    break;
                }
                ChunkHeader::Error => {
                    self.stop("Error reading chunk header");
                    break;
                }
                ChunkHeader::Success => {}
            }

            // read the chunk
            let mut data: Vec<i32> = Vec::new();
            if size != 0 {
                let mut compressed = vec![0u8; size as usize];
                let f = self.file.as_mut().expect("file open");
                if f.read(&mut compressed) != size as usize {
                    self.stop("Error reading chunk data");
                    break;
                }
                match chunk::decompress(&compressed, BUFFER_SIZE, BUFFER_SIZE / 4) {
                    Ok(d) => data = d,
                    Err(CodecError::Huffman) => {
                        self.stop("Error during network decompression");
                        break;
                    }
                    Err(CodecError::Varint) => {
                        self.stop("Error during intpack decompression");
                        break;
                    }
                }
            }
            let data_size = data.len() * 4;

            if ty == chunk::CHUNKTYPE_DELTA {
                if self.last_snapshot_data_size == -1 {
                    self.stop("Delta snapshot before any full snapshot");
                    break;
                }
                // process delta snapshot
                let result = self
                    .snapshot_delta()
                    .lock()
                    .expect("snapshot delta poisoned")
                    .unpack_delta(&self.last_snapshot_data, &data);
                match result {
                    Err(e) => {
                        debug!(target: "demo_player", "Error unpacking snapshot delta. DataSize={}", e.code());
                    }
                    Ok(snap) if !snap.is_valid(snap.size()) => {
                        debug!(target: "demo_player", "Snapshot delta invalid. DataSize={}", snap.size());
                    }
                    Ok(snap) => {
                        if let Some(l) = self.listener.as_mut() {
                            l.on_demo_player_snapshot(&self.info, &snap);
                        }
                        self.last_snapshot_data_size = snap.size() as i32;
                        self.last_snapshot_data = snap;
                        got_snapshot = true;
                    }
                }
            } else if ty == chunk::CHUNKTYPE_SNAPSHOT {
                // process full snapshot
                let snap = Snapshot::from_words(data);
                if !snap.is_valid(data_size) {
                    debug!(target: "demo_player", "Snapshot invalid. DataSize={data_size}");
                } else {
                    got_snapshot = true;
                    self.last_snapshot_data_size = data_size as i32;
                    self.last_snapshot_data = snap;
                    if let Some(l) = self.listener.as_mut() {
                        l.on_demo_player_snapshot(&self.info, &self.last_snapshot_data);
                    }
                }
            } else {
                // if there were no snapshots in this tick, replay the last one
                if !got_snapshot
                    && self.last_snapshot_data_size != -1
                    && let Some(l) = self.listener.as_mut()
                {
                    got_snapshot = true;
                    l.on_demo_player_snapshot(&self.info, &self.last_snapshot_data);
                }
                // check the remaining types
                if ty & CHUNKTYPEFLAG_TICKMARKER as i32 != 0 {
                    self.info.next_tick = chunk_tick;
                    break;
                } else if ty == chunk::CHUNKTYPE_MESSAGE
                    && let Some(l) = self.listener.as_mut()
                {
                    l.on_demo_player_message(&self.info, &chunk::int_bytes(&data));
                }
            }
        }
    }

    /// `Pause`
    pub fn pause(&mut self) {
        self.info.info.paused = true;
        if let Some(v) = self.video_current() {
            v.pause_with_demo(true);
        }
    }

    /// `Unpause`
    pub fn unpause(&mut self) {
        self.info.info.paused = false;
        if let Some(v) = self.video_current() {
            v.pause_with_demo(false);
        }
    }

    /// `Load(pStorage, pFilename, StorageType)`. On failure the message is
    /// also kept in [`DemoPlayer::error_message`]. Upstream additionally
    /// resets `cl_demo_slice_begin`/`cl_demo_slice_end` to -1 after a
    /// successful load; that config belongs to the caller here.
    pub fn load(
        &mut self,
        storage: &dyn DemoStorage,
        filename: &str,
        storage_type: i32,
    ) -> Result<(), String> {
        assert!(self.file.is_none(), "Demo player already playing");
        self.filename = filename.to_owned();
        self.error_message.clear();

        info!(target: "demo_player", "Loading demo '{filename}'");

        // clear the playback info
        self.info = PlaybackInfo::default();
        self.info.info.first_tick = -1;
        self.info.info.last_tick = -1;
        self.info.next_tick = -1;
        self.info.info.current_tick = -1;
        self.info.previous_tick = -1;
        self.info.info.speed = 1.0;
        self.speed_index = DEMO_SPEED_INDEX_DEFAULT;
        self.last_snapshot_data_size = -1;

        self.map_info = MapInfo::default();
        let file = match Self::read_demo_info(
            storage,
            filename,
            storage_type,
            &mut self.info.header,
            &mut self.info.timeline_markers,
        ) {
            Ok((map_info, file)) => {
                self.map_info = map_info;
                file
            }
            Err(e) => {
                self.error_message = e.clone();
                self.filename.clear();
                return Err(e);
            }
        };
        self.file = Some(CFile::new(file));
        self.sixup = self.info.header.netversion_str().starts_with("0.7");

        // save byte offset of map for later use
        let f = self.file.as_mut().expect("file open");
        self.map_offset = f.tell();
        if self.map_offset < 0 || !f.seek(SeekFrom::Current(self.map_info.size as i64)) {
            return Err(self.stop_with("Error skipping map data"));
        }

        // Scan the file for interesting points
        if self.scan_file() == ScanResult::ErrorUnrecoverable {
            return Err(self.stop_with("Error scanning demo file"));
        }
        self.info.live_state_updating = true;

        if self.info.header.version > DEMO_VERSION_OLD {
            // get timeline markers
            let num = self.info.timeline_markers.num();
            self.info.info.num_timeline_markers = num.clamp(0, MAX_TIMELINE_MARKERS as i32);
            for i in 0..self.info.info.num_timeline_markers as usize {
                let m = self.info.timeline_markers.marker(i);
                self.info.info.timeline_markers[i] = m;
                if !(self.info.info.first_tick <= m && m <= self.info.info.last_tick) {
                    return Err(self.stop_with("Invalid demo timeline marker"));
                }
            }
        }

        // ready for playback
        Ok(())
    }

    fn stop_with(&mut self, message: &str) -> String {
        self.stop(message);
        message.to_owned()
    }

    /// `GetMapData`: the embedded map, `None` if there is none or it cannot be read.
    pub fn get_map_data(&mut self) -> Option<Vec<u8>> {
        if self.map_info.size == 0 {
            return None;
        }
        let f = self.file.as_mut()?;
        let cur = f.tell();
        if cur < 0 || !f.seek(SeekFrom::Start(self.map_offset as u64)) {
            return None;
        }
        let mut data = vec![0u8; self.map_info.size as usize];
        if f.read(&mut data) != data.len() || !f.seek(SeekFrom::Start(cur as u64)) {
            return None;
        }
        Some(data)
    }

    /// `ExtractMap`: writes the embedded map to `downloadedmaps/<map>_<sha256>.map`.
    pub fn extract_map(&mut self, storage: &dyn DemoStorage) -> bool {
        let Some(data) = self.get_map_data() else {
            return false;
        };
        // handle sha256
        let sha = if self.info.header.version >= DEMO_VERSION_SHA256 {
            self.map_info.sha256.unwrap_or_else(|| {
                panic!(
                    "SHA256 missing for version {} demo",
                    self.info.header.version
                )
            })
        } else {
            let s = sha256(&data);
            self.map_info.sha256 = Some(s);
            s
        };
        // construct name
        let filename = format!(
            "downloadedmaps/{}_{}.map",
            self.info.header.map_name_str(),
            sha256_str(&sha)
        );
        // save map
        let Some(mut f) = storage.open_write(&filename, storage_type::SAVE) else {
            return false;
        };
        let _ = f.write_all(&data);
        let _ = f.flush();
        true
    }

    /// `Time()`
    fn time(&mut self) -> i64 {
        if let Some(v) = self.video_current() {
            let t = v.time();
            if !self.was_recording {
                self.was_recording = true;
                self.info.last_update = t;
            }
            return t;
        }
        let now = self.clock.time_get();
        if self.was_recording {
            self.was_recording = false;
            self.info.last_update = now;
        }
        now
    }

    /// `Play`: fills in the previous and the next tick and starts the clock.
    pub fn play(&mut self) {
        // Fill in previous and next tick
        while self.info.previous_tick == -1 {
            self.do_tick();
            if !self.is_playing() {
                // Empty demo or error playing tick
                return;
            }
        }
        // Initialize playback time (set_new_tick so that Time returns the updated time).
        self.clock.set_new_tick();
        self.info.current_time =
            self.info.previous_tick as i64 * TIME_FREQ / SERVER_TICK_SPEED as i64;
        self.info.last_update = self.time();
        if self.info.live_state_updating && self.info.last_scan <= 0 {
            self.info.last_scan = self.info.last_update;
        }
    }

    /// `SeekPercent`
    pub fn seek_percent(&mut self, percent: f32) -> bool {
        let range = self
            .info
            .info
            .last_tick
            .wrapping_sub(self.info.info.first_tick);
        let wanted = self
            .info
            .info
            .first_tick
            .wrapping_add(round_truncate(range as f32 * percent));
        self.set_pos(wanted)
    }

    /// `SeekTime`
    pub fn seek_time(&mut self, seconds: f32) -> bool {
        let wanted = self
            .info
            .info
            .current_tick
            .wrapping_add(round_truncate(seconds * SERVER_TICK_SPEED as f32));
        self.set_pos(wanted)
    }

    /// `SeekTick`
    pub fn seek_tick(&mut self, offset: TickOffset) -> bool {
        let wanted = match offset {
            TickOffset::Current => self.info.info.current_tick,
            TickOffset::Previous => self.info.previous_tick,
            TickOffset::Next => self.info.next_tick,
        };
        // +1 because SetPos will seek until the given tick is the next tick that
        // will be played back, whereas we want the wanted tick to be played now.
        self.set_pos(wanted.wrapping_add(1))
    }

    /// `SetPos`
    pub fn set_pos(&mut self, mut wanted_tick: i32) -> bool {
        if self.file.is_none() {
            return false;
        }
        let first = self.info.info.first_tick;
        let last = self.info.info.last_tick;
        let mut last_seekable = last;
        if self.info.info.live_demo {
            // Make sure we don't seek all the way until the end in a live demo
            // because the chunk data may not be fully written.
            last_seekable = last_seekable.wrapping_sub(2 * SERVER_TICK_SPEED);
        }
        if last_seekable < first {
            wanted_tick = first;
        } else {
            wanted_tick = wanted_tick.clamp(first, last_seekable);
        }

        // Just the next tick
        if wanted_tick == self.info.next_tick.wrapping_add(1) {
            self.do_tick();
            self.play();
            return true;
        }

        // -5 because we have to have a current tick and previous tick when we do the playback
        let key_frame_wanted_tick = wanted_tick.wrapping_sub(5);
        let percent =
            key_frame_wanted_tick.wrapping_sub(first) as f32 / last.wrapping_sub(first) as f32;

        // get correct key frame
        let n = self.key_frames.len();
        let mut kf = (f32_to_size_t(n as f32 * percent).min(n as u64 - 1)) as usize;
        while kf < n - 1 && self.key_frames[kf].tick < key_frame_wanted_tick {
            kf += 1;
        }
        while kf > 0 && self.key_frames[kf].tick > key_frame_wanted_tick {
            kf -= 1;
        }

        let current = self.info.info.current_tick;
        if wanted_tick <= current // seeking backwards (must be <= for high bandwidth demos)
            || wanted_tick <= self.info.next_tick // seeking to current tick
            || current < self.key_frames[kf].tick // we are before the wanted KeyFrame
            || (kf != n - 1 && current >= self.key_frames[kf + 1].tick)
        // we are after the wanted KeyFrame
        {
            let pos = self.key_frames[kf].filepos as u64;
            let f = self.file.as_mut().expect("file open");
            if !f.seek(SeekFrom::Start(pos)) {
                self.stop("Error seeking keyframe position");
                return false;
            }
            self.info.next_tick = -1;
            self.info.info.current_tick = -1;
            self.info.previous_tick = -1;
        }

        // playback everything until we hit our tick
        while self.info.next_tick < wanted_tick {
            self.do_tick();
            if !self.is_playing() {
                return false;
            }
        }
        self.play();
        true
    }

    /// `SetSpeed`: clamped to 0..=256.
    pub fn set_speed(&mut self, speed: f32) {
        // like std::clamp, f32::clamp passes NaN through
        self.info.info.speed = speed.clamp(0.0, 256.0);
    }

    /// `SetSpeedIndex`. Panics on an invalid index (upstream `dbg_assert`).
    pub fn set_speed_index(&mut self, speed_index: i32) {
        assert!(
            speed_index >= 0 && (speed_index as usize) < DEMO_SPEEDS.len(),
            "invalid SpeedIndex"
        );
        self.speed_index = speed_index as usize;
        self.set_speed(DEMO_SPEEDS[self.speed_index] as f32);
    }

    /// `AdjustSpeedIndex`
    pub fn adjust_speed_index(&mut self, offset: i32) {
        let idx = (self.speed_index as i32)
            .wrapping_add(offset)
            .clamp(0, DEMO_SPEEDS.len() as i32 - 1);
        self.set_speed_index(idx);
    }

    /// `Update(RealTime)`: advances the playback clock (and the live-demo
    /// detection), playing back every tick that is due. With `real_time`
    /// false it plays until the end (or a pause).
    pub fn update(&mut self, real_time: bool) {
        let now = self.time();
        let freq = TIME_FREQ;
        let delta_time = now.wrapping_sub(self.info.last_update);
        self.info.last_update = now;

        if self.info.live_state_updating {
            // Determine if demo is live and still being written to, by scanning
            // file again and checking if more ticks are available than before.
            if now.wrapping_sub(self.info.last_scan) > freq {
                let previous_last_tick = self.info.info.last_tick;
                match self.scan_file() {
                    ScanResult::ErrorUnrecoverable => {
                        self.stop("Unrecoverable error on incrementally scanning demo file to determine live state");
                        return;
                    }
                    ScanResult::Success => {
                        // Live state is known when ScanFile succeeded.
                        self.info.live_state_updating = false;
                    }
                    ScanResult::ErrorRecoverable => {
                        self.info.live_state_failed_count += 1;
                        if self.info.live_state_failed_count >= 15 {
                            // probably not a live demo but a regular demo that is truncated at the end.
                            self.info.live_state_updating = false;
                        }
                    }
                }
                // Check if we got more ticks also when ScanFile failed.
                if self.info.info.last_tick > previous_last_tick {
                    self.info.info.live_demo = true;
                    self.info.live_state_updating = false;
                    self.info.live_state_unchanged_count = 0;
                }
                self.info.last_scan = now;
            }
        } else if self.info.info.live_demo {
            // Scan live demo at tick frequency to smoothly update total time.
            if now.wrapping_sub(self.info.last_scan) > freq / SERVER_TICK_SPEED as i64 {
                let previous_last_tick = self.info.info.last_tick;
                let r = self.scan_file();
                if r == ScanResult::ErrorUnrecoverable {
                    self.stop("Unrecoverable error on incrementally scanning live demo file");
                    return;
                } else if r == ScanResult::Success && self.info.info.last_tick == previous_last_tick
                {
                    self.info.live_state_unchanged_count += 1;
                    if self.info.live_state_unchanged_count >= 2 * SERVER_TICK_SPEED {
                        // Assume demo stopped being live if we scanned the demo
                        // successfully for 2 seconds without reading new ticks.
                        self.info.info.live_demo = false;
                    }
                } else {
                    self.info.live_state_unchanged_count = 0;
                }
                self.info.last_scan = now;
            }
        }

        if !self.is_playing() {
            return;
        }

        if !self.info.info.paused {
            let speed = self.info.info.speed as f64;
            if self.info.info.live_demo
                && self.info.info.speed > 1.0
                && (self
                    .info
                    .info
                    .last_tick
                    .wrapping_sub(self.info.info.current_tick) as f64)
                    <= (delta_time as f64 * speed / freq as f64 + 2.0)
                        * SERVER_TICK_SPEED as f32 as f64
            {
                // Reset to default speed if we are fast-forwarding to the end of a live demo.
                self.set_speed_index(DEMO_SPEED_INDEX_DEFAULT as i32);
            }

            let speed = self.info.info.speed as f64;
            self.info.current_time = self
                .info
                .current_time
                .wrapping_add((delta_time as f64 * speed) as i64);

            // Do more ticks until we reach the current time.
            while !self.info.info.paused {
                let current_tick_start =
                    self.info.info.current_tick as i64 * freq / SERVER_TICK_SPEED as i64;
                if real_time && current_tick_start > self.info.current_time {
                    break;
                }
                self.do_tick();
                if !self.is_playing() {
                    return;
                }
            }
        }

        self.update_times();
    }

    fn update_times(&mut self) {
        let freq = TIME_FREQ;
        let tick_speed = SERVER_TICK_SPEED as i64;
        let current_tick_start = self.info.info.current_tick as i64 * freq / tick_speed;
        let previous_tick_start = self.info.previous_tick as i64 * freq / tick_speed;
        let since = self.info.current_time.wrapping_sub(previous_tick_start);
        self.info.intra_tick =
            since as f32 / current_tick_start.wrapping_sub(previous_tick_start) as f32;
        self.info.intra_tick_since_prev = since as f32 / (freq / tick_speed) as f32;
        self.info.tick_time = since as f32 / freq as f32;
        self.info.info.live_playback = self
            .info
            .info
            .last_tick
            .wrapping_sub(self.info.info.current_tick)
            < 3 * SERVER_TICK_SPEED;

        if let Some(f) = self.update_intra_times.as_mut() {
            f(&self.info);
        }
    }

    /// `Stop(pErrorMessage)`; `""` for a regular stop.
    pub fn stop(&mut self, error_message: &str) {
        if let Some(v) = self.video_current() {
            v.stop();
        }
        self.was_recording = false;

        if self.file.is_none() {
            return;
        }
        if error_message.is_empty() {
            info!(target: "demo_player", "Stopped playback");
        } else {
            error!(target: "demo_player", "Stopped playback due to error: {error_message}");
        }
        self.file = None;
        self.key_frames.clear();
        self.filename.clear();
        self.error_message = error_message.to_owned();
    }

    /// `GetDemoName`: the file name without directory and extension.
    pub fn get_demo_name(&self) -> String {
        split_file_extension_name(fs_filename(&self.filename)).to_owned()
    }

    /// `GetDemoInfo`: opens and validates a demo's header, timeline markers
    /// and map info (used by the demo browser). The error is the message
    /// upstream copies into `pErrorMessage`.
    pub fn get_demo_info(
        storage: &dyn DemoStorage,
        filename: &str,
        storage_type: i32,
    ) -> Result<DemoFileInfo, String> {
        let mut header = DemoHeader::default();
        let mut timeline_markers = TimelineMarkers::default();
        let (map_info, file) = Self::read_demo_info(
            storage,
            filename,
            storage_type,
            &mut header,
            &mut timeline_markers,
        )?;
        Ok(DemoFileInfo {
            header,
            timeline_markers,
            map_info,
            file,
        })
    }

    /// `GetDemoInfo` with its output parameters: on failure they hold what
    /// upstream leaves in them (zeroed, except that a short read of the
    /// timeline markers keeps the bytes that were read).
    fn read_demo_info(
        storage: &dyn DemoStorage,
        filename: &str,
        storage_type: i32,
        header: &mut DemoHeader,
        timeline_markers: &mut TimelineMarkers,
    ) -> Result<(MapInfo, Box<dyn DemoFile>), String> {
        *header = DemoHeader::default();
        *timeline_markers = TimelineMarkers::default();
        let Some(mut file) = storage.open_read(filename, storage_type) else {
            return Err("Could not open demo file".to_owned());
        };

        let mut hb = [0u8; DemoHeader::SIZE];
        let n = read_full(&mut *file, &mut hb);
        let read = DemoHeader::from_bytes(&hb);
        if n != DemoHeader::SIZE || !read.valid() {
            return Err("Error reading demo header".to_owned());
        }
        if read.version < DEMO_VERSION_OLD {
            return Err(format!("Demo version '{}' is not supported", read.version));
        } else if read.version > DEMO_VERSION_OLD {
            let mut tb = [0u8; TimelineMarkers::SIZE];
            let n = read_full(&mut *file, &mut tb);
            *timeline_markers = TimelineMarkers::from_bytes(&tb);
            if n != TimelineMarkers::SIZE {
                return Err("Error reading timeline markers".to_owned());
            }
        }

        let mut sha = None;
        if read.version >= DEMO_VERSION_SHA256 {
            let mut uuid = [0u8; 16];
            let n = read_full(&mut *file, &mut uuid);
            if n == uuid.len() && uuid == SHA256_EXTENSION {
                let mut digest = [0u8; 32];
                if read_full(&mut *file, &mut digest) != digest.len() {
                    *timeline_markers = TimelineMarkers::default();
                    return Err("Error reading SHA256".to_owned());
                }
                sha = Some(digest);
            } else {
                // This hopes whatever happened during the version increment didn't add something here
                warn!(target: "demo_player", "Demo version incremented, but not by DDNet");
                if file.seek(SeekFrom::Current(-(n as i64))).is_err() {
                    *timeline_markers = TimelineMarkers::default();
                    return Err("Error rewinding SHA256 extension UUID".to_owned());
                }
            }
        }
        *header = read;

        let map_info = MapInfo {
            name: header.map_name_str(),
            sha256: sha,
            crc: header.map_crc_value(),
            size: header.map_size_value(),
        };
        Ok((map_info, file))
    }

    pub fn filename(&self) -> &str {
        &self.filename
    }
    /// `ErrorMessage`
    pub fn error_message(&self) -> &str {
        &self.error_message
    }
    pub fn is_sixup(&self) -> bool {
        self.sixup
    }
    /// `Info()`
    pub fn info(&self) -> &PlaybackInfo {
        &self.info
    }
    /// `BaseInfo()`
    pub fn base_info(&self) -> &DemoInfo {
        &self.info.info
    }
    pub fn is_playing(&self) -> bool {
        self.file.is_some()
    }
    /// `GetMapInfo()`
    pub fn map_info(&self) -> &MapInfo {
        &self.map_info
    }
    /// The key frames found by the scan (private upstream; for inspection).
    pub fn key_frames(&self) -> &[KeyFrame] {
        &self.key_frames
    }
    /// Index into [`DEMO_SPEEDS`].
    pub fn speed_index(&self) -> usize {
        self.speed_index
    }
}

impl Drop for DemoPlayer {
    fn drop(&mut self) {
        // upstream: dbg_assert(m_File == nullptr, "Demo player not stopped")
        if self.file.is_some() && !std::thread::panicking() {
            panic!("Demo player not stopped");
        }
    }
}
