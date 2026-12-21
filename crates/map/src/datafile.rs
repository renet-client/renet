//! Port of `engine/shared/datafile.{h,cpp}`: the Teeworlds/DDNet datafile
//! container (versions 3 and 4) used for maps.
//!
//! Layout: a 36-byte header, item types, item offsets, data offsets, (v4)
//! uncompressed data sizes, the items, then the raw data blobs (zlib streams in
//! v4). Everything before the data blobs is little-endian `int`s; this port
//! decodes them with `from_le_bytes`, which is what the original's
//! `SwapEndianInPlace` achieves on big-endian hosts.

use crate::uuid::{self, OFFSET_UUID, UUID_INT_SIZE, UUID_ZEROED, Uuid};
use flate2::{Compress, Compression, Decompress, FlushCompress, FlushDecompress, Status};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};

/// `ITEMTYPE_EX`: items of this type map internal type ids to UUIDs.
pub const ITEMTYPE_EX: i32 = 0xFFFF;
const MAX_ITEM_TYPE: i32 = 0xFFFF;
const MAX_ITEM_ID: i32 = 0xFFFF;
const OFFSET_UUID_TYPE: i32 = 0x8000;

const HEADER_SIZE: i64 = 36;
/// `CDatafileHeader::SizeOffset()`: id, version, size and swaplen are not counted in `m_Size`/`m_Swaplen`.
const SIZE_OFFSET: i64 = 16;
const ITEM_TYPE_SIZE: i64 = 12;
const ITEM_HEADER_SIZE: i32 = 8;
const ITEM_EX_SIZE: i32 = (UUID_INT_SIZE * 4) as i32;
/// `sizeof(CDatafile)` on 64-bit targets, part of the original's allocation-size limit.
const SIZEOF_CDATAFILE: i64 = 1200;
const MAX_ALLOC_SIZE: i64 = 2 * 1024 * 1024 * 1024;

/// SHA256 digest of a whole file (`SHA256_DIGEST`).
pub type Sha256Digest = [u8; 32];

/// Why `CDataFileReader::Open` failed. The `Display` text is the original's log message.
#[derive(Debug)]
pub enum OpenError {
    Io(io::Error),
    HeaderTruncated,
    WrongMagic([u8; 4]),
    UnsupportedVersion(i32),
    InvalidHeader {
        num_types: i32,
        num_items: i32,
        num_data: i32,
        item_size: i32,
        data_size: i32,
    },
    InvalidDataSize {
        data_size: i32,
        file_size: i64,
    },
    InvalidSize {
        size: i64,
        actual: i64,
    },
    InvalidSwaplen {
        swaplen: i64,
        actual: i64,
    },
    TooLarge {
        alloc_size: i64,
    },
    ItemDataTruncated {
        wanted: i64,
        got: i64,
    },
    /// `Validate()` rejected the item types, offsets or sizes.
    InvalidInformation(String),
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            OpenError::Io(e) => write!(f, "failed to open file for reading: {e}"),
            OpenError::HeaderTruncated => write!(
                f,
                "could not read file header. file truncated or not a datafile."
            ),
            OpenError::WrongMagic(m) => write!(
                f,
                "wrong header magic. magic={:x}{:x}{:x}{:x}",
                m[0] as i8 as i32, m[1] as i8 as i32, m[2] as i8 as i32, m[3] as i8 as i32
            ),
            OpenError::UnsupportedVersion(v) => {
                write!(f, "unsupported header version. version={v}")
            }
            OpenError::InvalidHeader {
                num_types,
                num_items,
                num_data,
                item_size,
                data_size,
            } => write!(
                f,
                "invalid header information. num_types={num_types} num_items={num_items} num_data={num_data} item_size={item_size} data_size={data_size}"
            ),
            OpenError::InvalidDataSize {
                data_size,
                file_size,
            } => {
                write!(
                    f,
                    "invalid header data size or truncated file. data_size={data_size} file_size={file_size}"
                )
            }
            OpenError::InvalidSize { size, actual } => write!(
                f,
                "invalid header size or truncated file. size={size} actual={actual}"
            ),
            OpenError::InvalidSwaplen { swaplen, actual } => {
                write!(
                    f,
                    "invalid header swaplen or truncated file. swaplen={swaplen} actual={actual}"
                )
            }
            OpenError::TooLarge { alloc_size } => write!(
                f,
                "file too large. alloc_size={alloc_size} max={MAX_ALLOC_SIZE}"
            ),
            OpenError::ItemDataTruncated { wanted, got } => {
                write!(
                    f,
                    "truncation error. could not read all item data. wanted={wanted} got={got}"
                )
            }
            OpenError::InvalidInformation(m) => write!(f, "invalid file information: {m}"),
        }
    }
}

impl std::error::Error for OpenError {}

impl From<io::Error> for OpenError {
    fn from(e: io::Error) -> Self {
        OpenError::Io(e)
    }
}

/// `FDataProcessor`: called once after a data blob is first loaded. Returns the
/// (possibly replaced) data, or `None` to mark the data as invalid.
pub type DataProcessor = Box<dyn FnMut(Vec<u8>) -> Option<Vec<u8>> + Send>;

#[derive(Clone, Copy, Debug, Default)]
struct Header {
    version: i32,
    size: i32,
    swaplen: i32,
    num_item_types: i32,
    num_items: i32,
    num_raw_data: i32,
    item_size: i32,
    data_size: i32,
}

/// One item as `GetItem` returns it.
#[derive(Clone, Copy, Debug)]
pub struct Item<'a> {
    /// External type: an internal type below `0x8000`, or the registered UUID id.
    pub type_: i32,
    pub id: i32,
    /// The extended type's UUID, `UUID_ZEROED` for plain types.
    pub uuid: Uuid,
    pub data: &'a [i32],
}

struct DataSlot {
    loaded: Option<Vec<u8>>,
    /// `m_pDataSizes[Index]`: 0 = not loaded, -1 = failed, else loaded size.
    size: i32,
    processor: Option<DataProcessor>,
}

/// `CDataFileReader` (with its private `CDatafile`).
pub struct DataFileReader {
    file: File,
    full_name: String,
    path: String,
    file_size: u32,
    sha256: Sha256Digest,
    crc: u32,
    header: Header,
    data_start_offset: i64,
    /// Item types, item offsets, data offsets, (v4) data sizes and the items, as ints.
    info: Vec<i32>,
    item_offsets_at: usize,
    data_offsets_at: usize,
    data_sizes_at: Option<usize>,
    item_start_at: usize,
    data: Vec<DataSlot>,
    /// `m_ppOverriddenItems`: replacement item header + data.
    overridden: Vec<Option<Vec<i32>>>,
}

impl fmt::Debug for DataFileReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DataFileReader")
            .field("path", &self.path)
            .field("header", &self.header)
            .finish_non_exhaustive()
    }
}

/// `fs_filename`.
pub fn fs_filename(path: &str) -> &str {
    match path.rfind(['/', '\\']) {
        Some(i) => &path[i + 1..],
        None => path,
    }
}

/// `fs_split_file_extension`, name part only (without the `IO_MAX_PATH_LENGTH` truncation).
pub fn fs_file_stem(filename: &str) -> &str {
    match filename.rfind('.') {
        None | Some(0) => filename,
        Some(i) => &filename[..i],
    }
}

fn read_full(file: &mut File, buf: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < buf.len() {
        match file.read(&mut buf[n..]) {
            Ok(0) => break,
            Ok(k) => n += k,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(n)
}

fn le_ints(bytes: &[u8]) -> Vec<i32> {
    bytes
        .chunks_exact(4)
        .map(|c| i32::from_le_bytes(c.try_into().unwrap()))
        .collect()
}

impl DataFileReader {
    /// `Open(pStorage, pPath, StorageType)`: opens `path` from the file system,
    /// naming it after its file name without extension.
    pub fn open(path: &str) -> Result<Self, OpenError> {
        let full_name = fs_file_stem(fs_filename(path)).to_owned();
        let file = File::open(path)?;
        Self::open_file(&full_name, path, file)
    }

    /// `Open(pFullName, pStorage, pPath, StorageType)` with the file already opened by the storage.
    pub fn open_file(full_name: &str, path: &str, mut file: File) -> Result<Self, OpenError> {
        log::trace!(target: "datafile", "loading '{full_name}' from '{path}'");

        // determine size and hashes of the file
        let mut file_size: i64 = 0;
        let mut crc = crc32fast::Hasher::new();
        let mut sha = Sha256::new();
        {
            let mut buf = vec![0u8; 64 * 1024];
            loop {
                let n = read_full(&mut file, &mut buf)?;
                if n == 0 {
                    break;
                }
                file_size += n as i64;
                crc.update(&buf[..n]);
                sha.update(&buf[..n]);
            }
        }
        let crc = crc.finalize();
        let sha256: Sha256Digest = sha.finalize().into();
        file.seek(SeekFrom::Start(0))?;

        // read header
        let mut raw = [0u8; HEADER_SIZE as usize];
        if read_full(&mut file, &mut raw)? != raw.len() {
            return Err(OpenError::HeaderTruncated);
        }
        let magic: [u8; 4] = raw[0..4].try_into().unwrap();
        if &magic != b"ATAD" && &magic != b"DATA" {
            return Err(OpenError::WrongMagic(magic));
        }
        let ints = le_ints(&raw[4..]);
        let mut header = Header {
            version: ints[0],
            size: ints[1],
            swaplen: ints[2],
            num_item_types: ints[3],
            num_items: ints[4],
            num_raw_data: ints[5],
            item_size: ints[6],
            data_size: ints[7],
        };

        if header.version != 3 && header.version != 4 {
            return Err(OpenError::UnsupportedVersion(header.version));
        }

        if header.num_item_types < 0
            || header.num_item_types > MAX_ITEM_TYPE + 1
            || header.num_items < 0
            || header.num_raw_data < 0
            || header.item_size < 0
            || header.item_size % 4 != 0
            || header.data_size < 0
        {
            return Err(OpenError::InvalidHeader {
                num_types: header.num_item_types,
                num_items: header.num_items,
                num_data: header.num_raw_data,
                item_size: header.item_size,
                data_size: header.data_size,
            });
        }

        // calculate and validate sizes
        let mut size: i64 = 0;
        size += header.num_item_types as i64 * ITEM_TYPE_SIZE;
        size += header.num_items as i64 * 4;
        size += header.num_raw_data as i64 * 4;
        let mut size_fix: i64 = 0;
        if header.version == 4 {
            // v4 has uncompressed data sizes as well. Their size was not included in
            // m_Size and m_Swaplen of version 4 maps before upstream commit 3dd1ea0d;
            // such maps are fixed transparently below.
            size_fix = header.num_raw_data as i64 * 4;
            size += size_fix;
        }
        size += header.item_size as i64;

        if HEADER_SIZE + size + header.data_size as i64 != file_size {
            return Err(OpenError::InvalidDataSize {
                data_size: header.data_size,
                file_size,
            });
        }

        let header_file_size = header.size as i64 + SIZE_OFFSET;
        if header_file_size != file_size {
            if size_fix != 0 && header_file_size + size_fix == file_size {
                log::warn!(target: "datafile", "fixing invalid header size. size={} fix=+{size_fix}", header.size);
                header.size = (header.size as i64 + size_fix) as i32;
            } else {
                return Err(OpenError::InvalidSize {
                    size: header_file_size,
                    actual: file_size,
                });
            }
        }

        let header_swaplen = header.swaplen as i64 + SIZE_OFFSET;
        let file_size_swaplen = file_size - header.data_size as i64;
        if header_swaplen != file_size_swaplen {
            // `m_Swaplen % sizeof(int)` is computed on the value converted to size_t.
            if (header.swaplen as u32).is_multiple_of(4)
                && size_fix != 0
                && header_swaplen + size_fix == file_size_swaplen
            {
                log::warn!(target: "datafile", "fixing invalid header swaplen. swaplen={} fix=+{size_fix}", header.swaplen);
                header.swaplen = (header.swaplen as i64 + size_fix) as i32;
            } else {
                return Err(OpenError::InvalidSwaplen {
                    swaplen: header_swaplen,
                    actual: file_size_swaplen,
                });
            }
        }

        let mut alloc_size = size;
        alloc_size += SIZEOF_CDATAFILE;
        alloc_size += header.num_raw_data as i64 * 8; // data pointers
        alloc_size += header.num_raw_data as i64 * 8; // data processors
        alloc_size += header.num_items as i64 * 8; // item overrides
        alloc_size += header.num_raw_data as i64 * 4; // data sizes
        if alloc_size > MAX_ALLOC_SIZE {
            return Err(OpenError::TooLarge { alloc_size });
        }

        // read types, offsets, sizes and item data
        let mut region = vec![0u8; size as usize];
        let read = read_full(&mut file, &mut region)?;
        if read as i64 != size {
            return Err(OpenError::ItemDataTruncated {
                wanted: size,
                got: read as i64,
            });
        }
        debug_assert_eq!(
            header.swaplen as i64 - (HEADER_SIZE - SIZE_OFFSET),
            size,
            "Swap len and file size mismatch"
        );
        let info = le_ints(&region);

        let item_offsets_at = header.num_item_types as usize * 3;
        let data_offsets_at = item_offsets_at + header.num_items as usize;
        let after_data_offsets = data_offsets_at + header.num_raw_data as usize;
        let (data_sizes_at, item_start_at) = if header.version == 4 {
            (
                Some(after_data_offsets),
                after_data_offsets + header.num_raw_data as usize,
            )
        } else {
            (None, after_data_offsets)
        };

        let reader = DataFileReader {
            file,
            full_name: full_name.to_owned(),
            path: path.to_owned(),
            file_size: file_size as u32,
            sha256,
            crc,
            header,
            data_start_offset: HEADER_SIZE + size,
            info,
            item_offsets_at,
            data_offsets_at,
            data_sizes_at,
            item_start_at,
            data: (0..header.num_raw_data)
                .map(|_| DataSlot {
                    loaded: None,
                    size: 0,
                    processor: None,
                })
                .collect(),
            overridden: vec![None; header.num_items as usize],
        };
        reader.validate().map_err(OpenError::InvalidInformation)?;
        log::trace!(target: "datafile", "loading done. name='{full_name}' path='{path}'");
        Ok(reader)
    }

    fn item_type_entry(&self, index: i32) -> (i32, i32, i32) {
        let at = index as usize * 3;
        (self.info[at], self.info[at + 1], self.info[at + 2])
    }

    fn item_offset(&self, index: i32) -> i32 {
        self.info[self.item_offsets_at + index as usize]
    }

    fn data_offset(&self, index: i32) -> i32 {
        self.info[self.data_offsets_at + index as usize]
    }

    fn header_data_size(&self, index: i32) -> Option<i32> {
        self.data_sizes_at.map(|at| self.info[at + index as usize])
    }

    /// Int index of a file item's header inside `info`.
    fn file_item_at(&self, index: i32) -> usize {
        self.item_start_at + (self.item_offset(index) / 4) as usize
    }

    /// `CDatafileItem` header of an item: `(m_TypeAndId, m_Size)`.
    fn item_header(&self, index: i32) -> (u32, i32) {
        assert!(
            index >= 0 && index < self.header.num_items,
            "Invalid Index: {index}"
        );
        match &self.overridden[index as usize] {
            Some(o) => (o[0] as u32, o[1]),
            None => {
                let at = self.file_item_at(index);
                (self.info[at] as u32, self.info[at + 1])
            }
        }
    }

    fn file_data_size(&self, index: i32) -> i32 {
        assert!(
            index >= 0 && index < self.header.num_raw_data,
            "Invalid Index: {index}"
        );
        if index == self.header.num_raw_data - 1 {
            return self.header.data_size.wrapping_sub(self.data_offset(index));
        }
        self.data_offset(index + 1)
            .wrapping_sub(self.data_offset(index))
    }

    fn file_item_size(&self, index: i32) -> i32 {
        assert!(
            index >= 0 && index < self.header.num_items,
            "Invalid Index: {index}"
        );
        if let Some(o) = &self.overridden[index as usize] {
            return o[1].wrapping_add(ITEM_HEADER_SIZE);
        }
        if index == self.header.num_items - 1 {
            return self.header.item_size.wrapping_sub(self.item_offset(index));
        }
        self.item_offset(index + 1)
            .wrapping_sub(self.item_offset(index))
    }

    fn validate(&self) -> Result<(), String> {
        macro_rules! check {
            ($test:expr, $($msg:tt)*) => {
                if !($test) {
                    let message = format!($($msg)*);
                    log::error!(target: "datafile", "invalid file information: {message}");
                    return Err(message);
                }
            };
        }
        let h = &self.header;

        // validate item types
        let mut counted_items: i64 = 0;
        let mut used_item_types = HashSet::new();
        for index in 0..h.num_item_types {
            let (type_, start, num) = self.item_type_entry(index);
            check!(
                (0..=MAX_ITEM_TYPE).contains(&type_),
                "item type has invalid type. index={index} type={type_}"
            );
            check!(
                used_item_types.insert(type_),
                "item type has duplicate type. index={index} type={type_}"
            );
            check!(
                num > 0,
                "item type has invalid number of items. index={index} type={type_} num={num}"
            );
            check!(
                start as i64 == counted_items,
                "item type has invalid start. index={index} type={type_} start={start}"
            );
            counted_items += num as i64;
            if counted_items > h.num_items as i64 {
                break;
            }
        }
        check!(
            counted_items == h.num_items as i64,
            "mismatched number of items in item types. counted={counted_items} header={}",
            h.num_items
        );

        // validate item offsets
        let mut prev_item_offset = -1;
        for index in 0..h.num_items {
            let offset = self.item_offset(index);
            if index == 0 {
                check!(
                    offset == 0,
                    "first item offset is not zero. offset={offset}"
                );
            } else {
                check!(
                    (offset as u32).is_multiple_of(4),
                    "item offset not integer aligned. index={index} offset={offset}"
                );
                check!(
                    offset > prev_item_offset,
                    "item offset not greater than previous. index={index} offset={offset} previous={prev_item_offset}"
                );
            }
            check!(
                offset < h.item_size,
                "item offset larger than total item size. index={index} offset={offset} total={}",
                h.item_size
            );
            prev_item_offset = offset;
        }

        // validate item sizes, types and IDs
        let mut total_item_size: i64 = 0;
        for type_index in 0..h.num_item_types {
            let mut used_item_ids = HashSet::new();
            let (type_, start, num) = self.item_type_entry(type_index);
            for item_index in start..start + num {
                let file_item_size = self.file_item_size(item_index);
                check!(
                    file_item_size >= ITEM_HEADER_SIZE,
                    "map item too small for header. type_index={type_index} item_index={item_index} size={file_item_size} header={ITEM_HEADER_SIZE}"
                );
                let (type_and_id, item_size) = self.item_header(item_index);
                let item_type = ((type_and_id >> 16) & MAX_ITEM_TYPE as u32) as i32;
                let item_id = (type_and_id & MAX_ITEM_ID as u32) as i32;
                check!(
                    item_type == type_,
                    "mismatched item type. type_index={type_index} item_index={item_index} type={item_type} expected={type_}"
                );
                // Many old maps contain duplicate map items of type ITEMTYPE_EX due to a bug in DDNet tools.
                if item_type != ITEMTYPE_EX {
                    check!(
                        used_item_ids.insert(item_id),
                        "map item has duplicate ID. type_index={type_index} item_index={item_index} type={item_type} ID={item_id}"
                    );
                }
                check!(
                    item_size >= 0,
                    "map item size invalid. type_index={type_index} item_index={item_index} size={item_size}"
                );
                check!(
                    item_size % 4 == 0,
                    "map item size not integer aligned. type_index={type_index} item_index={item_index} size={item_size}"
                );
                let get_item_size = self.file_item_size(item_index) - ITEM_HEADER_SIZE;
                check!(
                    item_size == get_item_size,
                    "map item size does not match file. type_index={type_index} item_index={item_index} size={item_size} file_size={get_item_size}"
                );
                total_item_size += file_item_size as i64;
                if total_item_size > h.item_size as i64 {
                    break;
                }
            }
        }
        check!(
            total_item_size == h.item_size as i64,
            "mismatched total item size. expected={total_item_size} header={}",
            h.item_size
        );

        // validate data offsets
        let mut prev_data_offset = -1;
        for index in 0..h.num_raw_data {
            let offset = self.data_offset(index);
            if index == 0 {
                check!(
                    offset == 0,
                    "first data offset must be zero. offset={offset}"
                );
            } else {
                check!(
                    offset > prev_data_offset,
                    "data offset not greater than previous. index={index} offset={offset} previous={prev_data_offset}"
                );
            }
            check!(
                offset < h.data_size,
                "data offset larger than total data size. index={index} offset={offset} total={}",
                h.data_size
            );
            prev_data_offset = offset;
        }

        // validate data sizes
        if self.data_sizes_at.is_some() {
            for index in 0..h.num_raw_data {
                let size = self.header_data_size(index).unwrap();
                check!(size >= 0, "data size invalid. index={index} size={size}");
                if size == 0 {
                    // Not allowed, but existing maps have this quirk: the file loads and
                    // loading this data fails in GetData instead.
                    log::warn!(target: "datafile", "invalid file information: data size invalid. index={index} size={size}");
                }
            }
        }
        Ok(())
    }

    /// The datafile header version (3 or 4).
    pub fn version(&self) -> i32 {
        self.header.version
    }

    /// `File()`: the open file handle.
    pub fn file(&self) -> &File {
        &self.file
    }

    /// `GetDataSize`. Invalid indices (they appear in map items) give 0.
    pub fn data_size(&self, index: i32) -> i32 {
        if index < 0 || index >= self.header.num_raw_data {
            return 0;
        }
        let slot = &self.data[index as usize];
        if slot.loaded.is_none() {
            return match self.header_data_size(index) {
                Some(size) => size,
                None => self.file_data_size(index),
            };
        }
        // Summarize all errors as zero size.
        slot.size.max(0)
    }

    fn fail_data(&mut self, index: i32) -> Option<&mut [u8]> {
        let slot = &mut self.data[index as usize];
        slot.loaded = None;
        slot.size = -1;
        None
    }

    fn read_file_data(&mut self, index: i32, len: usize) -> Option<Vec<u8>> {
        let mut buf = vec![0u8; len];
        let pos = self.data_start_offset + self.data_offset(index) as i64;
        let got = match self.file.seek(SeekFrom::Start(pos as u64)) {
            Ok(_) => read_full(&mut self.file, &mut buf).unwrap_or(0),
            Err(_) => 0,
        };
        if got != len {
            log::error!(target: "datafile", "truncation error. could not read all data. index={index} wanted={len} got={got}");
            return None;
        }
        Some(buf)
    }

    /// `GetData` / `GetDataSwapped` (the same on little-endian data): loads,
    /// decompresses and post-processes a data blob on first use.
    pub fn data_mut(&mut self, index: i32) -> Option<&mut [u8]> {
        if index < 0 || index >= self.header.num_raw_data {
            return None;
        }
        let i = index as usize;
        if self.data[i].loaded.is_some() {
            return self.data[i].loaded.as_deref_mut();
        }
        // Don't try to load the data again if it previously failed.
        if self.data[i].size < 0 {
            return None;
        }

        let data_size = self.file_data_size(index) as u32;
        let loaded = if let Some(original_uncompressed_size) = self.header_data_size(index) {
            // v4 has compressed data
            let original_uncompressed_size = original_uncompressed_size as u32;
            log::trace!(target: "datafile", "loading data. index={index} size={data_size} uncompressed={original_uncompressed_size}");
            if original_uncompressed_size == 0 {
                log::error!(target: "datafile", "data size invalid. data will be ignored. index={index} size={data_size} uncompressed=0");
                return self.fail_data(index);
            }
            let Some(compressed) = self.read_file_data(index, data_size as usize) else {
                return self.fail_data(index);
            };
            let mut out = vec![0u8; original_uncompressed_size as usize];
            let mut inflate = Decompress::new(true);
            let result = inflate.decompress(&compressed, &mut out, FlushDecompress::Finish);
            let written = inflate.total_out();
            if !matches!(result, Ok(Status::StreamEnd))
                || written != original_uncompressed_size as u64
            {
                log::error!(target: "datafile", "failed to uncompress data. index={index} result={result:?} wanted={original_uncompressed_size} got={written}");
                return self.fail_data(index);
            }
            out
        } else {
            log::trace!(target: "datafile", "loading data. index={index} size={data_size}");
            let Some(raw) = self.read_file_data(index, data_size as usize) else {
                return self.fail_data(index);
            };
            raw
        };
        self.data[i].size = loaded.len() as i32;

        let loaded = match self.data[i].processor.as_mut() {
            Some(processor) => match processor(loaded) {
                Some(new) => new,
                None => return self.fail_data(index),
            },
            None => loaded,
        };
        self.data[i].size = loaded.len() as i32;
        self.data[i].loaded = Some(loaded);
        self.data[i].loaded.as_deref_mut()
    }

    /// `GetData`.
    pub fn data(&mut self, index: i32) -> Option<&[u8]> {
        self.data_mut(index).map(|d| &*d)
    }

    /// `GetDataString`: `Some("")` for index -1; `None` unless the data is a
    /// single NUL-terminated valid UTF-8 string.
    pub fn data_string(&mut self, index: i32) -> Option<&str> {
        if index == -1 {
            return Some("");
        }
        let data_size = self.data_size(index);
        if data_size == 0 {
            return None;
        }
        let data = self.data(index)?;
        let n = data_size as usize;
        if data.len() < n || data[..n - 1].contains(&0) || data[n - 1] != 0 {
            return None;
        }
        // str_utf8_check implements the WHATWG decoder, the same strict UTF-8 as `std::str`.
        std::str::from_utf8(&data[..n - 1]).ok()
    }

    /// `AddDataProcessor`.
    pub fn add_data_processor(&mut self, index: i32, processor: DataProcessor) {
        assert!(
            index >= 0 && index < self.header.num_raw_data,
            "Index invalid: {index}"
        );
        let slot = &mut self.data[index as usize];
        assert!(
            slot.processor.is_none(),
            "Data already intercepted: {index}"
        );
        slot.processor = Some(processor);
    }

    /// `UnloadData`.
    pub fn unload_data(&mut self, index: i32) {
        if index < 0 || index >= self.header.num_raw_data {
            return;
        }
        let slot = &mut self.data[index as usize];
        // Don't try to load the data again if it previously failed.
        if slot.size < 0 {
            return;
        }
        slot.loaded = None;
        slot.size = 0;
    }

    /// `NumData`.
    pub fn num_data(&self) -> i32 {
        self.header.num_raw_data
    }

    /// `GetItemSize`.
    pub fn item_size(&self, index: i32) -> i32 {
        self.file_item_size(index) - ITEM_HEADER_SIZE
    }

    fn item_ints(&self, index: i32) -> &[i32] {
        let len = (self.item_size(index) / 4) as usize;
        match &self.overridden[index as usize] {
            Some(o) => &o[2..2 + len],
            None => {
                let at = self.file_item_at(index) + 2;
                &self.info[at..at + len]
            }
        }
    }

    /// Item data as `GetItem` exposes it, extended past the item's end up to the
    /// end of the item region: the original hands out a raw pointer and callers
    /// read (and write) struct fields beyond short items.
    pub fn item_ints_extended(&self, index: i32) -> &[i32] {
        assert!(
            index >= 0 && index < self.header.num_items,
            "Invalid Index: {index}"
        );
        match &self.overridden[index as usize] {
            Some(o) => &o[2..],
            None => &self.info[self.file_item_at(index) + 2..],
        }
    }

    /// Mutable form of [`Self::item_ints_extended`].
    pub fn item_ints_extended_mut(&mut self, index: i32) -> &mut [i32] {
        assert!(
            index >= 0 && index < self.header.num_items,
            "Invalid Index: {index}"
        );
        if self.overridden[index as usize].is_some() {
            return &mut self.overridden[index as usize].as_mut().unwrap()[2..];
        }
        let at = self.file_item_at(index) + 2;
        &mut self.info[at..]
    }

    /// `GetItem`'s data, exactly `GetItemSize` bytes.
    pub fn item_data_mut(&mut self, index: i32) -> &mut [i32] {
        let len = (self.item_size(index) / 4) as usize;
        &mut self.item_ints_extended_mut(index)[..len]
    }

    fn external_item_type(&self, internal_type: i32) -> (i32, Uuid) {
        if internal_type <= OFFSET_UUID_TYPE || internal_type == ITEMTYPE_EX {
            return (internal_type, UUID_ZEROED);
        }
        let type_index = self.find_item_index(ITEMTYPE_EX, internal_type);
        if type_index < 0 || self.item_size(type_index) < ITEM_EX_SIZE {
            return (internal_type, UUID_ZEROED);
        }
        let uuid = uuid::uuid_from_ints(self.item_ints(type_index));
        // Propagate UUID_UNKNOWN, it doesn't hurt.
        (uuid::GLOBAL_UUID_MANAGER.lookup_uuid(uuid), uuid)
    }

    fn internal_item_type(&self, external_type: i32) -> i32 {
        if external_type < OFFSET_UUID {
            return external_type;
        }
        let uuid = uuid::GLOBAL_UUID_MANAGER.get_uuid(external_type);
        let (start, num) = self.get_type(ITEMTYPE_EX);
        for index in start..start + num {
            if self.item_size(index) < ITEM_EX_SIZE {
                continue;
            }
            if uuid == uuid::uuid_from_ints(self.item_ints(index)) {
                return (self.item_header(index).0 & MAX_ITEM_ID as u32) as i32;
            }
        }
        -1
    }

    /// `GetItem`.
    pub fn item(&self, index: i32) -> Item<'_> {
        let (type_and_id, _) = self.item_header(index);
        let (type_, uuid) =
            self.external_item_type(((type_and_id >> 16) & MAX_ITEM_TYPE as u32) as i32);
        Item {
            type_,
            id: (type_and_id & MAX_ITEM_ID as u32) as i32,
            uuid,
            data: self.item_ints(index),
        }
    }

    /// `GetType`: `(start, num)` of the items of an external type, `(0, 0)` if none.
    pub fn get_type(&self, type_: i32) -> (i32, i32) {
        let internal_type = self.internal_item_type(type_);
        for index in 0..self.header.num_item_types {
            let (t, start, num) = self.item_type_entry(index);
            if t == internal_type {
                return (start, num);
            }
        }
        (0, 0)
    }

    /// `FindItemIndex`: -1 if not found.
    pub fn find_item_index(&self, type_: i32, id: i32) -> i32 {
        let (start, num) = self.get_type(type_);
        for index in start..start + num {
            if (self.item_header(index).0 & MAX_ITEM_ID as u32) as i32 == id {
                return index;
            }
        }
        -1
    }

    /// `FindItem`.
    pub fn find_item(&self, type_: i32, id: i32) -> Option<&[i32]> {
        let index = self.find_item_index(type_, id);
        if index < 0 {
            None
        } else {
            Some(self.item_ints(index))
        }
    }

    /// `OverrideItemData`: replaces an item's data, keeping its type and id.
    pub fn override_item_data(&mut self, index: i32, data: &[i32]) {
        let (type_and_id, _) = self.item_header(index);
        assert!(
            self.overridden[index as usize].is_none(),
            "Item already overridden: {index}"
        );
        let mut item = Vec::with_capacity(data.len() + 2);
        item.push(type_and_id as i32);
        item.push((data.len() * 4) as i32);
        item.extend_from_slice(data);
        self.overridden[index as usize] = Some(item);
    }

    /// `NumItems`.
    pub fn num_items(&self) -> i32 {
        self.header.num_items
    }

    /// `FullName`, e.g. `subfolder/my_map`.
    pub fn full_name(&self) -> &str {
        &self.full_name
    }

    /// `BaseName`, e.g. `my_map`.
    pub fn base_name(&self) -> &str {
        fs_filename(&self.full_name)
    }

    /// `Path`.
    pub fn path(&self) -> &str {
        &self.path
    }

    /// `Sha256` of the whole file.
    pub fn sha256(&self) -> Sha256Digest {
        self.sha256
    }

    /// `Crc`: zlib crc32 of the whole file.
    pub fn crc(&self) -> u32 {
        self.crc
    }

    /// `Size` of the file in bytes.
    pub fn size(&self) -> i32 {
        self.file_size as i32
    }
}

/// `CDataFileWriter::ECompressionLevel`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CompressionLevel {
    #[default]
    Default,
    Best,
}

#[derive(Default)]
struct ItemTypeInfo {
    num: i32,
    first: i32,
    last: i32,
}

struct WriterItem {
    type_: i32,
    id: i32,
    data: Vec<i32>,
    next: i32,
}

/// `CDataFileWriter`: collects items and data and writes a version 4 datafile.
pub struct DataFileWriter {
    file: File,
    item_types: BTreeMap<u16, ItemTypeInfo>,
    items: Vec<WriterItem>,
    datas: Vec<(Vec<u8>, CompressionLevel)>,
    extended_item_types: Vec<(i32, Uuid)>,
}

impl DataFileWriter {
    /// `Open`: creates (truncates) the file.
    pub fn create(path: &str) -> io::Result<Self> {
        Ok(Self::from_file(File::create(path)?))
    }

    /// Writer over a file already opened for writing by the storage.
    pub fn from_file(file: File) -> Self {
        DataFileWriter {
            file,
            item_types: BTreeMap::new(),
            items: Vec::new(),
            datas: Vec::new(),
            extended_item_types: Vec::new(),
        }
    }

    fn type_from_index(index: i32) -> i32 {
        ITEMTYPE_EX - index - 1
    }

    fn extended_item_type_index(&mut self, type_: i32, uuid: Option<&Uuid>) -> i32 {
        let found = if type_ == -1 {
            let uuid = uuid.expect("Data missing");
            self.extended_item_types.iter().position(|(_, u)| u == uuid)
        } else {
            self.extended_item_types
                .iter()
                .position(|(t, _)| *t == type_)
        };
        if let Some(index) = found {
            return index as i32;
        }
        let index = self.extended_item_types.len() as i32;
        let uuid = if type_ == -1 {
            *uuid.unwrap()
        } else {
            uuid::GLOBAL_UUID_MANAGER.get_uuid(type_)
        };
        self.extended_item_types.push((type_, uuid));
        let ints = uuid::uuid_to_ints(&uuid);
        self.add_item(ITEMTYPE_EX, Self::type_from_index(index), &ints, None);
        index
    }

    /// `AddItem`: `type_` is a plain type (0..=0xFFFF), a registered UUID type
    /// (>= `OFFSET_UUID`), or -1 with an explicit `uuid`. Returns the item's index.
    pub fn add_item(&mut self, type_: i32, id: i32, data: &[i32], uuid: Option<&Uuid>) -> i32 {
        assert!(
            (0..=MAX_ITEM_TYPE).contains(&type_)
                || type_ >= OFFSET_UUID
                || (type_ == -1 && uuid.is_some()),
            "Invalid Type: {type_}"
        );
        assert!((0..=MAX_ITEM_ID).contains(&id), "Invalid Id: {id}");
        let type_ = if type_ == -1 || type_ >= OFFSET_UUID {
            Self::type_from_index(self.extended_item_type_index(type_, uuid))
        } else {
            type_
        };

        let num_items = self.items.len() as i32;
        let info = self.item_types.entry(type_ as u16).or_insert(ItemTypeInfo {
            num: 0,
            first: -1,
            last: -1,
        });
        let prev = info.last;
        info.last = num_items;
        if info.first == -1 {
            info.first = num_items;
        }
        info.num += 1;
        if prev != -1 {
            self.items[prev as usize].next = num_items;
        }
        self.items.push(WriterItem {
            type_,
            id,
            data: data.to_vec(),
            next: -1,
        });
        num_items
    }

    /// `AddData`. Returns the data index.
    pub fn add_data(&mut self, data: &[u8], level: CompressionLevel) -> i32 {
        assert!(!data.is_empty(), "Data missing");
        self.datas.push((data.to_vec(), level));
        self.datas.len() as i32 - 1
    }

    /// `AddDataSwapped`: `int` data, stored little-endian.
    pub fn add_data_swapped(&mut self, data: &[i32]) -> i32 {
        let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_le_bytes()).collect();
        self.add_data(&bytes, CompressionLevel::Default)
    }

    /// `AddDataString`: -1 for an empty string, else the index of the NUL-terminated string.
    pub fn add_data_string(&mut self, s: &str) -> i32 {
        if s.is_empty() {
            return -1;
        }
        let mut bytes = s.as_bytes().to_vec();
        bytes.push(0);
        self.add_data(&bytes, CompressionLevel::Default)
    }

    /// `Finish`: compresses the data and writes the file.
    pub fn finish(mut self) -> io::Result<()> {
        let compressed: Vec<Vec<u8>> = self
            .datas
            .iter()
            .map(|(data, level)| {
                let level = match level {
                    CompressionLevel::Default => Compression::default(),
                    CompressionLevel::Best => Compression::best(),
                };
                let mut deflate = Compress::new(level, true);
                // compressBound
                let bound =
                    data.len() + (data.len() >> 12) + (data.len() >> 14) + (data.len() >> 25) + 13;
                let mut out = Vec::with_capacity(bound);
                let status = deflate.compress_vec(data, &mut out, FlushCompress::Finish);
                assert!(
                    matches!(status, Ok(Status::StreamEnd)),
                    "datafile zlib compression failed"
                );
                out
            })
            .collect();

        let item_size: i64 = self
            .items
            .iter()
            .map(|i| i.data.len() as i64 * 4 + ITEM_HEADER_SIZE as i64)
            .sum();
        let data_size: i64 = compressed.iter().map(|d| d.len() as i64).sum();
        let types_size = self.item_types.len() as i64 * ITEM_TYPE_SIZE;
        let offset_size = (self.items.len() as i64 + self.datas.len() as i64 * 2) * 4;
        let swap_size = HEADER_SIZE + types_size + offset_size + item_size;
        let file_size = swap_size + data_size;
        assert!(file_size <= i32::MAX as i64, "File size too large");

        let mut out: Vec<u8> = Vec::with_capacity(file_size as usize);
        fn put(out: &mut Vec<u8>, v: i32) {
            out.extend_from_slice(&v.to_le_bytes());
        }
        out.extend_from_slice(b"DATA");
        for v in [
            4,
            (file_size - SIZE_OFFSET) as i32,
            (swap_size - SIZE_OFFSET) as i32,
            self.item_types.len() as i32,
            self.items.len() as i32,
            self.datas.len() as i32,
            item_size as i32,
            data_size as i32,
        ] {
            put(&mut out, v);
        }
        let mut item_count = 0;
        for (type_, info) in &self.item_types {
            assert!(info.num > 0, "Invalid ItemType.m_Num: {}", info.num);
            put(&mut out, *type_ as i32);
            put(&mut out, item_count);
            put(&mut out, info.num);
            item_count += info.num;
        }
        let mut item_offset = 0;
        for info in self.item_types.values() {
            let mut index = info.first;
            while index != -1 {
                put(&mut out, item_offset);
                item_offset += self.items[index as usize].data.len() as i32 * 4 + ITEM_HEADER_SIZE;
                index = self.items[index as usize].next;
            }
        }
        let mut data_offset = 0;
        for c in &compressed {
            put(&mut out, data_offset);
            data_offset += c.len() as i32;
        }
        for (data, _) in &self.datas {
            put(&mut out, data.len() as i32);
        }
        for (type_, info) in &self.item_types {
            let mut index = info.first;
            while index != -1 {
                let item = &self.items[index as usize];
                debug_assert_eq!(item.type_, *type_ as i32);
                put(&mut out, (((*type_ as u32) << 16) | item.id as u32) as i32);
                put(&mut out, item.data.len() as i32 * 4);
                for v in &item.data {
                    put(&mut out, *v);
                }
                index = item.next;
            }
        }
        for c in &compressed {
            out.extend_from_slice(c);
        }
        self.file.write_all(&out)
    }
}
