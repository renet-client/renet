//! `CDemoHeader`, `CTimelineMarkers`, `CMapInfo`: the fixed-layout start of
//! a demo file. Multi-byte numbers are big-endian byte arrays, as upstream.

use crate::cstr::{field_str, has_null};
use crate::{HEADER_MARKER, MAX_TIMELINE_MARKERS, Sha256Digest};
use renet_shared::str::utf8_check;

/// `CDemoHeader` (176 bytes on disk).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DemoHeader {
    pub marker: [u8; 7],
    pub version: u8,
    pub netversion: [u8; 64],
    pub map_name: [u8; 64],
    pub map_size: [u8; 4],
    pub map_crc: [u8; 4],
    pub type_: [u8; 8],
    pub length: [u8; 4],
    pub timestamp: [u8; 20],
}

impl Default for DemoHeader {
    /// All zero (`mem_zero`).
    fn default() -> Self {
        DemoHeader {
            marker: [0; 7],
            version: 0,
            netversion: [0; 64],
            map_name: [0; 64],
            map_size: [0; 4],
            map_crc: [0; 4],
            type_: [0; 8],
            length: [0; 4],
            timestamp: [0; 20],
        }
    }
}

impl DemoHeader {
    /// `sizeof(CDemoHeader)`
    pub const SIZE: usize = 176;
    /// `offsetof(CDemoHeader, m_aLength)`
    pub const LENGTH_OFFSET: u64 = 7 + 1 + 64 + 64 + 4 + 4 + 8;

    pub fn to_bytes(&self) -> [u8; Self::SIZE] {
        let mut out = [0u8; Self::SIZE];
        let mut pos = 0;
        for part in [
            &self.marker[..],
            &[self.version],
            &self.netversion,
            &self.map_name,
            &self.map_size,
            &self.map_crc,
            &self.type_,
            &self.length,
            &self.timestamp,
        ] {
            out[pos..pos + part.len()].copy_from_slice(part);
            pos += part.len();
        }
        out
    }

    pub fn from_bytes(b: &[u8; Self::SIZE]) -> Self {
        let mut pos = 0;
        let mut take = |n: usize| {
            let s = &b[pos..pos + n];
            pos += n;
            s
        };
        DemoHeader {
            marker: take(7).try_into().unwrap(),
            version: take(1)[0],
            netversion: take(64).try_into().unwrap(),
            map_name: take(64).try_into().unwrap(),
            map_size: take(4).try_into().unwrap(),
            map_crc: take(4).try_into().unwrap(),
            type_: take(8).try_into().unwrap(),
            length: take(4).try_into().unwrap(),
            timestamp: take(20).try_into().unwrap(),
        }
    }

    /// `CDemoHeader::Valid`: marker matches, the strings are NUL-terminated
    /// and valid UTF-8.
    pub fn valid(&self) -> bool {
        self.marker == HEADER_MARKER
            && has_null(&self.netversion)
            && utf8_check(&self.netversion)
            && has_null(&self.map_name)
            && utf8_check(&self.map_name)
            && has_null(&self.type_)
            && utf8_check(&self.type_)
            && has_null(&self.timestamp)
            && utf8_check(&self.timestamp)
    }

    pub fn netversion_str(&self) -> String {
        field_str(&self.netversion)
    }
    pub fn map_name_str(&self) -> String {
        field_str(&self.map_name)
    }
    pub fn type_str(&self) -> String {
        field_str(&self.type_)
    }
    pub fn timestamp_str(&self) -> String {
        field_str(&self.timestamp)
    }
    /// `bytes_be_to_uint(m_aMapSize)`
    pub fn map_size_value(&self) -> u32 {
        u32::from_be_bytes(self.map_size)
    }
    /// `bytes_be_to_uint(m_aMapCrc)`
    pub fn map_crc_value(&self) -> u32 {
        u32::from_be_bytes(self.map_crc)
    }
    /// `bytes_be_to_uint(m_aLength)` (seconds, as the demo browser reads it).
    pub fn length_value(&self) -> i32 {
        u32::from_be_bytes(self.length) as i32
    }
}

/// `CTimelineMarkers` (260 bytes on disk).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TimelineMarkers {
    pub num_timeline_markers: [u8; 4],
    pub timeline_markers: [[u8; 4]; MAX_TIMELINE_MARKERS],
}

impl Default for TimelineMarkers {
    fn default() -> Self {
        TimelineMarkers {
            num_timeline_markers: [0; 4],
            timeline_markers: [[0; 4]; MAX_TIMELINE_MARKERS],
        }
    }
}

impl TimelineMarkers {
    /// `sizeof(CTimelineMarkers)`
    pub const SIZE: usize = 4 + 4 * MAX_TIMELINE_MARKERS;

    pub fn to_bytes(&self) -> [u8; Self::SIZE] {
        let mut out = [0u8; Self::SIZE];
        out[..4].copy_from_slice(&self.num_timeline_markers);
        for (i, m) in self.timeline_markers.iter().enumerate() {
            out[4 + 4 * i..8 + 4 * i].copy_from_slice(m);
        }
        out
    }

    pub fn from_bytes(b: &[u8; Self::SIZE]) -> Self {
        let mut t = TimelineMarkers {
            num_timeline_markers: b[..4].try_into().unwrap(),
            ..Default::default()
        };
        for (i, m) in t.timeline_markers.iter_mut().enumerate() {
            *m = b[4 + 4 * i..8 + 4 * i].try_into().unwrap();
        }
        t
    }

    /// `bytes_be_to_uint(m_aNumTimelineMarkers)` as `int`.
    pub fn num(&self) -> i32 {
        u32::from_be_bytes(self.num_timeline_markers) as i32
    }

    /// `bytes_be_to_uint(m_aTimelineMarkers[i])` as `int`.
    pub fn marker(&self, i: usize) -> i32 {
        u32::from_be_bytes(self.timeline_markers[i]) as i32
    }
}

/// `CMapInfo`
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MapInfo {
    pub name: String,
    pub sha256: Option<Sha256Digest>,
    pub crc: u32,
    pub size: u32,
}
