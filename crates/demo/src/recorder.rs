//! `CDemoRecorder`: writes `.demo` files.

use std::fmt;
use std::io::{Read, Seek, SeekFrom, Write};
use std::sync::Arc;

use log::{error, info};
use renet_snapshot::Snapshot;

use crate::chunk::{
    self, CHUNKTICKFLAG_KEYFRAME, CHUNKTICKFLAG_TICK_COMPRESSED, CHUNKTYPEFLAG_TICKMARKER,
};
use crate::clock::Clock;
use crate::cstr::{copy_into, fs_filename, valid_filename};
use crate::header::{DemoHeader, TimelineMarkers};
use crate::storage::{DemoFile, DemoStorage};
use crate::{
    DEMO_VERSION_CURRENT, HEADER_MARKER, MAX_TIMELINE_MARKERS, SERVER_TICK_SPEED, SHA256_EXTENSION,
    Sha256Digest, SharedSnapshotDelta, sha256_str, storage_type,
};

/// `DEMOFUNC_FILTER` (with its user pointer captured): returns true to drop
/// the message.
pub type MessageFilter = Box<dyn FnMut(&[u8]) -> bool + Send>;

/// `IDemoRecorder::EStopMode`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopMode {
    KeepFile,
    RemoveFile,
}

/// Where `Start` takes the embedded map from (`pMapData` / `MapFile` /
/// neither, which searches the storage).
pub enum MapSource<'a> {
    /// `pMapData`: `map_size` bytes of it are embedded.
    Data(&'a [u8]),
    /// `MapFile`: the whole file is embedded; it is rewound afterwards.
    File(&'a mut dyn DemoFile),
    /// Neither: `downloadedmaps/<map>_<sha256>.map`, `maps/<map>.map`, then
    /// `<map>.map` anywhere below `maps`.
    Search,
}

/// The arguments of `CDemoRecorder::Start`.
pub struct StartParams<'a> {
    pub filename: &'a str,
    pub netversion: &'a str,
    pub map_name: &'a str,
    pub sha256: Sha256Digest,
    pub map_crc: u32,
    pub type_: &'a str,
    /// Only used with [`MapSource::Data`]; a map file's own length wins.
    pub map_size: u32,
    pub map: MapSource<'a>,
    pub filter: Option<MessageFilter>,
}

/// Why `Start` or `Stop` failed (upstream returns -1 and logs).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecordError {
    InvalidFilename(String),
    OpenFailed(String),
    MapNotFound(String),
    NotRecording,
    RemoveFailed(String),
    RenameFailed(String, String),
}

impl fmt::Display for RecordError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RecordError::InvalidFilename(n) => {
                write!(
                    f,
                    "The name '{n}' cannot be used for demos because not all platforms support it"
                )
            }
            RecordError::OpenFailed(n) => write!(f, "Unable to open '{n}' for recording"),
            RecordError::MapNotFound(m) => write!(f, "Unable to open mapfile '{m}'"),
            RecordError::NotRecording => write!(f, "Not recording"),
            RecordError::RemoveFailed(n) => write!(f, "Could not remove demo file '{n}'."),
            RecordError::RenameFailed(a, b) => {
                write!(f, "Could not move demo file '{a}' to '{b}'.")
            }
        }
    }
}

impl std::error::Error for RecordError {}

/// Largest chunk payload `Write` accepts, and its buffer sizes.
const WRITE_BUFFER_SIZE: usize = 64 * 1024;

pub struct DemoRecorder {
    storage: Option<Arc<dyn DemoStorage>>,
    file: Option<Box<dyn DemoFile>>,
    current_filename: String,
    last_tick_marker: i32,
    last_key_frame: i32,
    first_tick: i32,
    last_snapshot_data: Snapshot,
    snapshot_delta: SharedSnapshotDelta,
    num_timeline_markers: usize,
    timeline_markers: [i32; MAX_TIMELINE_MARKERS],
    no_map_data: bool,
    filter: Option<MessageFilter>,
    clock: Arc<dyn Clock>,
}

impl DemoRecorder {
    /// `CDemoRecorder(pSnapshotDelta, NoMapData)`; `clock` gives the header
    /// timestamp.
    pub fn new(
        snapshot_delta: SharedSnapshotDelta,
        no_map_data: bool,
        clock: Arc<dyn Clock>,
    ) -> Self {
        DemoRecorder {
            storage: None,
            file: None,
            current_filename: String::new(),
            last_tick_marker: -1,
            last_key_frame: -1,
            first_tick: -1,
            last_snapshot_data: Snapshot::empty(),
            snapshot_delta,
            num_timeline_markers: 0,
            timeline_markers: [0; MAX_TIMELINE_MARKERS],
            no_map_data,
            filter: None,
            clock,
        }
    }

    /// `Start`. Panics if already recording (upstream `dbg_assert`).
    pub fn start(
        &mut self,
        storage: Arc<dyn DemoStorage>,
        params: StartParams<'_>,
    ) -> Result<(), RecordError> {
        assert!(self.file.is_none(), "Demo recorder already recording");
        self.storage = Some(storage.clone());
        let StartParams {
            filename,
            netversion,
            map_name,
            sha256,
            map_crc,
            type_,
            mut map_size,
            map,
            filter,
        } = params;

        if !valid_filename(fs_filename(filename)) {
            let e = RecordError::InvalidFilename(filename.to_owned());
            error!(target: "demo_recorder", "{e}");
            return Err(e);
        }

        let Some(mut demo_file) = storage.open_write(filename, storage_type::SAVE) else {
            let e = RecordError::OpenFailed(filename.to_owned());
            error!(target: "demo_recorder", "{e}");
            return Err(e);
        };

        enum Map<'a> {
            Data(&'a [u8]),
            Borrowed(&'a mut dyn DemoFile),
            Owned(Box<dyn DemoFile>),
        }
        let mut map = match map {
            MapSource::Data(d) => Map::Data(d),
            MapSource::File(f) => {
                let _ = f.seek(SeekFrom::Start(0));
                Map::Borrowed(f)
            }
            MapSource::Search => {
                let sha = sha256_str(&sha256);
                let found = storage
                    .open_read(
                        &format!("downloadedmaps/{map_name}_{sha}.map"),
                        storage_type::ALL,
                    )
                    .or_else(|| {
                        storage.open_read(&format!("maps/{map_name}.map"), storage_type::ALL)
                    })
                    .or_else(|| {
                        let path = storage.find_file(
                            &format!("{map_name}.map"),
                            "maps",
                            storage_type::ALL,
                        )?;
                        storage.open_read(&path, storage_type::ALL)
                    });
                match found {
                    Some(f) => Map::Owned(f),
                    None => {
                        let e = RecordError::MapNotFound(map_name.to_owned());
                        error!(target: "demo_recorder", "{e}");
                        return Err(e);
                    }
                }
            }
        };

        if self.no_map_data {
            map_size = 0;
        } else {
            let file: Option<&mut dyn DemoFile> = match &mut map {
                Map::Data(_) => None,
                Map::Borrowed(f) => Some(&mut **f),
                Map::Owned(f) => Some(&mut **f),
            };
            if let Some(f) = file {
                // io_length: seek to the end, tell, seek back to the start
                let len = f
                    .seek(SeekFrom::End(0))
                    .ok()
                    .and_then(|l| f.seek(SeekFrom::Start(0)).ok().map(|_| l as i64))
                    .unwrap_or(-1);
                if len > u32::MAX as i64 {
                    map_size = 0;
                    error!(target: "demo_recorder", "Mapfile '{map_name}' too large for demo, recording without it");
                } else {
                    map_size = len as u32;
                }
            }
        }

        // write header
        let mut header = DemoHeader {
            marker: HEADER_MARKER,
            version: DEMO_VERSION_CURRENT,
            map_size: map_size.to_be_bytes(),
            map_crc: map_crc.to_be_bytes(),
            ..Default::default()
        };
        copy_into(&mut header.netversion, netversion.as_bytes());
        copy_into(&mut header.map_name, map_name.as_bytes());
        copy_into(&mut header.type_, type_.as_bytes());
        // m_aLength is added on stop
        copy_into(&mut header.timestamp, self.clock.str_timestamp().as_bytes());
        let _ = demo_file.write_all(&header.to_bytes());
        // filled on stop
        let _ = demo_file.write_all(&TimelineMarkers::default().to_bytes());

        let _ = demo_file.write_all(&SHA256_EXTENSION);
        let _ = demo_file.write_all(&sha256);

        if map_size != 0 {
            match &mut map {
                Map::Data(d) => {
                    // io_write(pMapData, MapSize): the caller guarantees the size
                    let _ = demo_file.write_all(&d[..(map_size as usize).min(d.len())]);
                }
                Map::Borrowed(f) => {
                    copy_file(&mut **f, &mut demo_file);
                    let _ = f.seek(SeekFrom::Start(0));
                }
                Map::Owned(f) => copy_file(&mut **f, &mut demo_file),
            }
        }

        self.last_key_frame = -1;
        self.last_tick_marker = -1;
        self.first_tick = -1;
        self.num_timeline_markers = 0;

        info!(target: "demo_recorder", "Recording to '{filename}'");

        self.filter = filter;
        self.file = Some(demo_file);
        self.current_filename = filename.to_owned();
        Ok(())
    }

    fn write_tick_marker(&mut self, tick: i32, keyframe: bool) {
        let Some(file) = self.file.as_mut() else {
            return;
        };
        if self.last_tick_marker == -1
            || tick.wrapping_sub(self.last_tick_marker) > chunk::CHUNKMASK_TICK as i32
            || keyframe
        {
            let mut c = [0u8; 5];
            c[0] = CHUNKTYPEFLAG_TICKMARKER;
            c[1..].copy_from_slice(&(tick as u32).to_be_bytes());
            if keyframe {
                c[0] |= CHUNKTICKFLAG_KEYFRAME;
            }
            let _ = file.write_all(&c);
        } else {
            let c = CHUNKTYPEFLAG_TICKMARKER
                | CHUNKTICKFLAG_TICK_COMPRESSED
                | (tick.wrapping_sub(self.last_tick_marker) as u8);
            let _ = file.write_all(&[c]);
        }
        self.last_tick_marker = tick;
        if self.first_tick < 0 {
            self.first_tick = tick;
        }
    }

    /// `Write(Type, pData, Size)`: pads to 4 bytes, compresses, writes the
    /// chunk header and data. False when not recording, too large or the
    /// compression fails.
    fn write(&mut self, ty: i32, data: &[u8]) -> bool {
        let Some(file) = self.file.as_mut() else {
            return false;
        };
        if data.len() > WRITE_BUFFER_SIZE {
            error!(target: "demo_recorder", "Dropped chunk of type {ty}, size {} is too large", data.len());
            return false;
        }
        // pad the data with 0 so we get an alignment of 4,
        // else the compression won't work and miss some bytes
        let mut padded = data.to_vec();
        while padded.len() & 3 != 0 {
            padded.push(0);
        }
        let Ok(out) = chunk::compress(&chunk::words(&padded), WRITE_BUFFER_SIZE, WRITE_BUFFER_SIZE)
        else {
            return false;
        };
        let size = out.len();
        let mut c = [0u8; 3];
        c[0] = ((ty & 0x3) << 5) as u8;
        if size < 30 {
            c[0] |= size as u8;
            let _ = file.write_all(&c[..1]);
        } else if size < 256 {
            c[0] |= 30;
            c[1] = size as u8;
            let _ = file.write_all(&c[..2]);
        } else {
            c[0] |= 31;
            c[1] = size as u8;
            c[2] = (size >> 8) as u8;
            let _ = file.write_all(&c[..3]);
        }
        let _ = file.write_all(&out);
        true
    }

    /// `RecordSnapshot(Tick, pData, Size)`.
    pub fn record_snapshot(&mut self, tick: i32, snap: &Snapshot) {
        // only advance the delta base when the chunk ended up in the file,
        // else playback decodes all following deltas against a snapshot it never saw
        if self.last_key_frame == -1
            || tick.wrapping_sub(self.last_key_frame) > SERVER_TICK_SPEED * 5
        {
            // write full tickmarker
            self.write_tick_marker(tick, true);
            // write snapshot
            if !self.write(chunk::CHUNKTYPE_SNAPSHOT, snap.as_bytes()) {
                return;
            }
            self.last_key_frame = tick;
            self.last_snapshot_data = snap.clone();
        } else {
            // write tickmarker
            self.write_tick_marker(tick, false);
            // create delta
            let delta = self
                .snapshot_delta
                .lock()
                .expect("snapshot delta poisoned")
                .create_delta(&self.last_snapshot_data, snap);
            if !delta.is_empty() && self.write(chunk::CHUNKTYPE_DELTA, &chunk::int_bytes(&delta)) {
                self.last_snapshot_data = snap.clone();
            }
        }
    }

    /// `RecordMessage(pData, Size)`.
    pub fn record_message(&mut self, data: &[u8]) {
        if let Some(filter) = self.filter.as_mut()
            && filter(data)
        {
            return;
        }
        self.write(chunk::CHUNKTYPE_MESSAGE, data);
    }

    /// `Stop(Mode, pTargetFilename)`; an empty target keeps the name.
    pub fn stop(&mut self, mode: StopMode, target_filename: &str) -> Result<(), RecordError> {
        let Some(mut file) = self.file.take() else {
            return Err(RecordError::NotRecording);
        };
        if mode == StopMode::KeepFile {
            // add the demo length to the header
            let _ = file.seek(SeekFrom::Start(DemoHeader::LENGTH_OFFSET));
            let _ = file.write_all(&(self.length() as u32).to_be_bytes());
            // add the timeline markers to the header
            let _ = file.seek(SeekFrom::Start(DemoHeader::SIZE as u64));
            let _ = file.write_all(&(self.num_timeline_markers as u32).to_be_bytes());
            for &m in &self.timeline_markers[..self.num_timeline_markers] {
                let _ = file.write_all(&(m as u32).to_be_bytes());
            }
        }
        let _ = file.flush();
        drop(file);

        let storage = self.storage.clone().expect("recording without storage");
        if mode == StopMode::RemoveFile {
            if !storage.remove_file(&self.current_filename, storage_type::SAVE) {
                let e = RecordError::RemoveFailed(self.current_filename.clone());
                error!(target: "demo_recorder", "{e}");
                return Err(e);
            }
            info!(target: "demo_recorder", "Stopped recording to '{}' (deleted)", self.current_filename);
        } else if !target_filename.is_empty() {
            if !storage.rename_file(&self.current_filename, target_filename, storage_type::SAVE) {
                let e = RecordError::RenameFailed(
                    self.current_filename.clone(),
                    target_filename.to_owned(),
                );
                error!(target: "demo_recorder", "{e}");
                return Err(e);
            }
            info!(target: "demo_recorder", "Stopped recording to '{target_filename}'");
        } else {
            info!(target: "demo_recorder", "Stopped recording to '{}'", self.current_filename);
        }
        Ok(())
    }

    /// `AddDemoMarker()`: at the last written tick.
    pub fn add_demo_marker(&mut self) {
        if self.last_tick_marker < 0 {
            return;
        }
        self.add_demo_marker_at(self.last_tick_marker);
    }

    /// `AddDemoMarker(Tick)`. Panics outside the recorded range (upstream
    /// `dbg_assert`).
    pub fn add_demo_marker_at(&mut self, tick: i32) {
        assert!(
            tick >= self.first_tick && tick <= self.last_tick_marker,
            "Invalid marker tick: {tick}"
        );
        if self.num_timeline_markers >= MAX_TIMELINE_MARKERS {
            error!(target: "demo_recorder", "Too many timeline markers");
            return;
        }
        // not more than 1 marker in a second
        if self.num_timeline_markers > 0 {
            let diff = tick.wrapping_sub(self.timeline_markers[self.num_timeline_markers - 1]);
            if (diff as f32) < SERVER_TICK_SPEED as f32 {
                error!(target: "demo_recorder", "Previous timeline marker too close");
                return;
            }
        }
        self.timeline_markers[self.num_timeline_markers] = tick;
        self.num_timeline_markers += 1;
        info!(target: "demo_recorder", "Added timeline marker");
    }

    pub fn is_recording(&self) -> bool {
        self.file.is_some()
    }
    pub fn current_filename(&self) -> &str {
        &self.current_filename
    }
    pub fn has_markers(&self) -> bool {
        self.num_timeline_markers > 0
    }
    /// `Length()`: whole seconds between the first and the last tick marker.
    pub fn length(&self) -> i32 {
        self.last_tick_marker.wrapping_sub(self.first_tick) / SERVER_TICK_SPEED
    }
}

impl Drop for DemoRecorder {
    fn drop(&mut self) {
        // upstream: dbg_assert(m_File == nullptr, "Demo recorder was not stopped")
        if self.file.is_some() && !std::thread::panicking() {
            panic!("Demo recorder was not stopped");
        }
    }
}

/// The copy loop of `Start`: 64 KiB reads until EOF or error.
fn copy_file(src: &mut dyn DemoFile, dst: &mut Box<dyn DemoFile>) {
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = read_full(src, &mut buf);
        if n == 0 {
            break;
        }
        let _ = dst.write_all(&buf[..n]);
    }
}

/// `io_read`: like `fread`, reads until `buf` is full, EOF or an error.
pub(crate) fn read_full(src: &mut (impl Read + ?Sized), buf: &mut [u8]) -> usize {
    let mut n = 0;
    while n < buf.len() {
        match src.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    n
}
