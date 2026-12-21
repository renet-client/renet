//! `CSound::DecodeOpus` and `CSound::DecodeWV`: the same libopusfile and
//! libwavpack calls the original makes, with the same checks and messages.
//!
//! Without the libraries (see build.rs) decoding fails with an error message.

/// What a successful decode writes into the sample slot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Decoded {
    pub data: Vec<i16>,
    pub num_frames: i32,
    pub rate: i32,
    pub channels: i32,
    pub loop_start: i32,
}

/// `str_toint(const char *str, int *out)`: `strtol` base 10 must consume the
/// whole string; the `long` result is narrowed to `int`.
#[cfg_attr(not(renet_opusfile), allow(dead_code))]
pub(crate) fn str_toint(s: &[u8]) -> Option<i32> {
    let s = &s[..s.iter().position(|&c| c == 0).unwrap_or(s.len())];
    let mut i = 0;
    // isspace in the C locale
    while i < s.len() && matches!(s[i], b' ' | b'\t' | b'\n' | b'\x0b' | b'\x0c' | b'\r') {
        i += 1;
    }
    let mut neg = false;
    if i < s.len() && (s[i] == b'+' || s[i] == b'-') {
        neg = s[i] == b'-';
        i += 1;
    }
    let digits_start = i;
    let mut acc: i64 = 0;
    let mut overflow = false;
    while i < s.len() && s[i].is_ascii_digit() {
        let d = (s[i] - b'0') as i64;
        if !overflow {
            match acc.checked_mul(10).and_then(|a| {
                if neg {
                    a.checked_sub(d)
                } else {
                    a.checked_add(d)
                }
            }) {
                Some(a) => acc = a,
                None => overflow = true,
            }
        }
        i += 1;
    }
    if i == digits_start {
        // no conversion: endptr is the start of the string
        return if s.is_empty() { Some(0) } else { None };
    }
    if i != s.len() {
        return None;
    }
    if overflow {
        acc = if neg { i64::MIN } else { i64::MAX };
    }
    Some(acc as i32)
}

#[cfg(renet_opusfile)]
mod opus_ffi {
    use std::os::raw::{c_char, c_int, c_uchar};

    #[repr(C)]
    pub struct OggOpusFile {
        _p: [u8; 0],
    }

    #[repr(C)]
    pub struct OpusTags {
        pub user_comments: *mut *mut c_char,
        pub comment_lengths: *mut c_int,
        pub comments: c_int,
        pub vendor: *mut c_char,
    }

    unsafe extern "C" {
        pub fn op_open_memory(
            data: *const c_uchar,
            size: usize,
            error: *mut c_int,
        ) -> *mut OggOpusFile;
        pub fn op_channel_count(of: *const OggOpusFile, li: c_int) -> c_int;
        pub fn op_pcm_total(of: *const OggOpusFile, li: c_int) -> i64;
        pub fn op_read(
            of: *mut OggOpusFile,
            pcm: *mut i16,
            buf_size: c_int,
            li: *mut c_int,
        ) -> c_int;
        pub fn op_tags(of: *const OggOpusFile, li: c_int) -> *const OpusTags;
        pub fn op_free(of: *mut OggOpusFile);
    }
}

/// `CSound::DecodeOpus`.
#[cfg(renet_opusfile)]
pub(crate) fn decode_opus(data: &[u8], context_name: &str) -> Option<Decoded> {
    use opus_ffi::*;
    use std::ffi::CStr;

    let mut opus_error = 0;
    // SAFETY: `data` outlives the OggOpusFile, which is freed on every path below.
    let of = unsafe { op_open_memory(data.as_ptr(), data.len(), &mut opus_error) };
    if of.is_null() {
        log::error!(target: "sound/opus", "Failed to decode sample, error {opus_error}. Filename='{context_name}'");
        return None;
    }
    let free = || unsafe { op_free(of) };

    // SAFETY: `of` is a valid open file.
    let num_channels = unsafe { op_channel_count(of, -1) };
    if num_channels > 2 {
        free();
        log::error!(target: "sound/opus", "File is not mono or stereo. Filename='{context_name}'");
        return None;
    }

    // per channel! (the 64-bit total is narrowed to int)
    let num_samples = unsafe { op_pcm_total(of, -1) } as i32;
    if num_samples < 0 {
        free();
        log::error!(target: "sound/opus", "Failed to get number of samples, error {num_samples}. Filename='{context_name}'");
        return None;
    }

    let mut pcm = vec![0i16; num_samples as usize * num_channels as usize];
    let mut pos: i32 = 0;
    while pos < num_samples {
        let off = pos as usize * num_channels as usize;
        let buf_size = (num_samples - pos) * num_channels;
        // SAFETY: `pcm[off..]` holds `buf_size` samples.
        let read = unsafe {
            op_read(
                of,
                pcm.as_mut_ptr().add(off),
                buf_size,
                std::ptr::null_mut(),
            )
        };
        if read < 0 {
            free();
            log::error!(target: "sound/opus", "op_read error {read} at {pos}. Filename='{context_name}'");
            return None;
        } else if read == 0 {
            // EOF
            break;
        }
        pos += read;
    }

    let mut out = Decoded {
        data: pcm,
        num_frames: pos,
        rate: 48000,
        channels: num_channels,
        loop_start: 0,
    };

    // SAFETY: tags are owned by `of` and read before it is freed.
    let tags = unsafe { op_tags(of, -1) };
    if !tags.is_null() {
        let tags = unsafe { &*tags };
        for i in 0..tags.comments.max(0) as usize {
            let p = unsafe { *tags.user_comments.add(i) };
            if p.is_null() {
                continue;
            }
            let comment = unsafe { CStr::from_ptr(p) }.to_bytes();
            const KEY: &[u8] = b"LOOP_START=";
            if !comment.starts_with(KEY) {
                continue;
            }
            let value = &comment[KEY.len()..];
            let Some(loop_start) = str_toint(value) else {
                log::error!(target: "sound/opus", "Invalid LOOP_START tag. Value='{}' Filename='{context_name}'", String::from_utf8_lossy(value));
                break;
            };
            if loop_start < 0 || loop_start >= out.num_frames {
                log::error!(
                    target: "sound/opus",
                    "Tag LOOP_START out of range. Value={loop_start} Min=0 Max={} Filename='{context_name}'",
                    out.num_frames.wrapping_sub(1)
                );
                break;
            }
            out.loop_start = loop_start;
            break;
        }
    }

    free();
    Some(out)
}

#[cfg(not(renet_opusfile))]
pub(crate) fn decode_opus(_data: &[u8], context_name: &str) -> Option<Decoded> {
    log::error!(target: "sound/opus", "Failed to decode sample, renet-sound was built without libopusfile. Filename='{context_name}'");
    None
}

#[cfg(renet_wavpack)]
mod wv_ffi {
    use std::os::raw::{c_char, c_int, c_void};

    #[repr(C)]
    pub struct WavpackContext {
        _p: [u8; 0],
    }

    #[repr(C)]
    pub struct WavpackStreamReader {
        pub read_bytes: Option<unsafe extern "C" fn(*mut c_void, *mut c_void, i32) -> i32>,
        pub get_pos: Option<unsafe extern "C" fn(*mut c_void) -> u32>,
        pub set_pos_abs: Option<unsafe extern "C" fn(*mut c_void, u32) -> c_int>,
        pub set_pos_rel: Option<unsafe extern "C" fn(*mut c_void, i32, c_int) -> c_int>,
        pub push_back_byte: Option<unsafe extern "C" fn(*mut c_void, c_int) -> c_int>,
        pub get_length: Option<unsafe extern "C" fn(*mut c_void) -> u32>,
        pub can_seek: Option<unsafe extern "C" fn(*mut c_void) -> c_int>,
        pub write_bytes: Option<unsafe extern "C" fn(*mut c_void, *mut c_void, i32) -> i32>,
    }

    unsafe extern "C" {
        pub fn WavpackOpenFileInputEx(
            reader: *mut WavpackStreamReader,
            wv_id: *mut c_void,
            wvc_id: *mut c_void,
            error: *mut c_char,
            flags: c_int,
            norm_offset: c_int,
        ) -> *mut WavpackContext;
        pub fn WavpackGetBitsPerSample(ctx: *mut WavpackContext) -> c_int;
        pub fn WavpackGetSampleRate(ctx: *mut WavpackContext) -> u32;
        pub fn WavpackGetNumChannels(ctx: *mut WavpackContext) -> c_int;
        pub fn WavpackGetNumSamples64(ctx: *mut WavpackContext) -> i64;
        pub fn WavpackUnpackSamples(
            ctx: *mut WavpackContext,
            buffer: *mut i32,
            samples: u32,
        ) -> u32;
        pub fn WavpackCloseFile(ctx: *mut WavpackContext) -> *mut WavpackContext;
    }

    /// `CWavpackReader`: the buffer being decoded, passed as the callbacks' id.
    pub struct Reader<'a> {
        pub buffer: &'a [u8],
        pub size: i32,
        pub position: i32,
    }

    unsafe fn reader<'a, 'b>(id: *mut c_void) -> &'b mut Reader<'a> {
        // SAFETY: `id` is the `&mut Reader` passed to WavpackOpenFileInputEx.
        unsafe { &mut *(id as *mut Reader<'a>) }
    }

    pub unsafe extern "C" fn read_data(id: *mut c_void, buf: *mut c_void, size: i32) -> i32 {
        let r = unsafe { reader(id) };
        let chunk = size.min(r.size - r.position);
        // A negative chunk (position past the end) is undefined in the original.
        let n = chunk.max(0) as usize;
        let start = r.position.max(0) as usize;
        let n = n.min(r.buffer.len().saturating_sub(start));
        unsafe { std::ptr::copy_nonoverlapping(r.buffer.as_ptr().add(start), buf as *mut u8, n) };
        r.position += chunk;
        chunk
    }

    pub unsafe extern "C" fn can_seek(_id: *mut c_void) -> c_int {
        1
    }

    pub unsafe extern "C" fn set_pos_abs(id: *mut c_void, position: u32) -> c_int {
        let r = unsafe { reader(id) };
        if position > r.size as u32 {
            return -1;
        }
        r.position = position as i32;
        0
    }

    pub unsafe extern "C" fn set_pos_rel(id: *mut c_void, delta: i32, mode: c_int) -> c_int {
        const SEEK_SET: c_int = 0;
        const SEEK_CUR: c_int = 1;
        let r = unsafe { reader(id) };
        let base: i64 = if mode == SEEK_SET {
            0
        } else if mode == SEEK_CUR {
            r.position as i64
        } else {
            r.size as i64
        };
        let position = base + delta as i64;
        if position < 0 || position > r.size as i64 {
            return -1;
        }
        r.position = position as i32;
        0
    }

    pub unsafe extern "C" fn get_pos(id: *mut c_void) -> u32 {
        unsafe { reader(id) }.position as u32
    }

    pub unsafe extern "C" fn get_length(id: *mut c_void) -> u32 {
        unsafe { reader(id) }.size as u32
    }

    pub unsafe extern "C" fn push_back_byte(id: *mut c_void, _c: c_int) -> c_int {
        unsafe { reader(id) }.position -= 1;
        0
    }
}

/// `CSound::DecodeWV` after its `m_SoundEnabled` check.
#[cfg(renet_wavpack)]
pub(crate) fn decode_wv(data: &[u8], context_name: &str) -> Option<Decoded> {
    use std::ffi::CStr;
    use std::os::raw::{c_char, c_void};
    use wv_ffi::*;

    let mut error = [0 as c_char; 100];
    let mut reader = Reader {
        buffer: data,
        size: data.len() as u32 as i32,
        position: 0,
    };
    let mut callback = WavpackStreamReader {
        read_bytes: Some(read_data),
        get_pos: Some(get_pos),
        set_pos_abs: Some(set_pos_abs),
        set_pos_rel: Some(set_pos_rel),
        push_back_byte: Some(push_back_byte),
        get_length: Some(get_length),
        can_seek: Some(can_seek),
        write_bytes: None,
    };
    // SAFETY: `callback` and `reader` outlive the context, closed on every path.
    let ctx = unsafe {
        WavpackOpenFileInputEx(
            &mut callback,
            &mut reader as *mut Reader as *mut c_void,
            std::ptr::null_mut(),
            error.as_mut_ptr(),
            0,
            0,
        )
    };
    if ctx.is_null() {
        let msg = unsafe { CStr::from_ptr(error.as_ptr()) }.to_string_lossy();
        log::error!(target: "sound/wv", "Failed to decode sample ({msg}). Filename='{context_name}'");
        return None;
    }
    let close = || unsafe {
        WavpackCloseFile(ctx);
    };

    let bits_per_sample = unsafe { WavpackGetBitsPerSample(ctx) };
    let sample_rate = unsafe { WavpackGetSampleRate(ctx) };
    let num_channels = unsafe { WavpackGetNumChannels(ctx) };

    if num_channels > 2 {
        log::error!(target: "sound/wv", "File is not mono or stereo. Filename='{context_name}'");
        close();
        return None;
    }
    if bits_per_sample != 16 {
        log::error!(target: "sound/wv", "Bits per sample is {bits_per_sample}, not 16. Filename='{context_name}'");
        close();
        return None;
    }

    // wavpack reports -1 when the length of the stream is unknown
    let num_samples = unsafe { WavpackGetNumSamples64(ctx) };
    if num_samples <= 0 || num_samples > i32::MAX as i64 {
        log::error!(target: "sound/wv", "Number of samples is {num_samples}, not supported. Filename='{context_name}'");
        close();
        return None;
    }

    let total = num_samples as usize * num_channels.max(0) as usize;
    let mut buffer = vec![0i32; total];
    if unsafe { WavpackUnpackSamples(ctx, buffer.as_mut_ptr(), num_samples as u32) } == 0 {
        log::error!(
            target: "sound/wv",
            "WavpackUnpackSamples failed. NumSamples={num_samples} NumChannels={num_channels} Filename='{context_name}'"
        );
        close();
        return None;
    }

    let pcm: Vec<i16> = buffer.iter().map(|&s| s as i16).collect();
    close();

    Some(Decoded {
        data: pcm,
        num_frames: num_samples as i32,
        rate: sample_rate as i32,
        channels: num_channels,
        loop_start: 0,
    })
}

#[cfg(not(renet_wavpack))]
pub(crate) fn decode_wv(_data: &[u8], context_name: &str) -> Option<Decoded> {
    log::error!(target: "sound/wv", "Failed to decode sample (renet-sound was built without libwavpack). Filename='{context_name}'");
    None
}

#[cfg(test)]
mod tests {
    use super::str_toint;

    #[test]
    fn toint() {
        assert_eq!(str_toint(b""), Some(0));
        assert_eq!(str_toint(b"12"), Some(12));
        assert_eq!(str_toint(b"  -7"), Some(-7));
        assert_eq!(str_toint(b"+"), None);
        assert_eq!(str_toint(b" "), None);
        assert_eq!(str_toint(b"12 "), None);
        assert_eq!(str_toint(b"4294967297"), Some(1));
        assert_eq!(str_toint(b"99999999999999999999"), Some(-1));
    }
}
