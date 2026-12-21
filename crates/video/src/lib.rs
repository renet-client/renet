//! Port of `engine/client/video.{h,cpp}` (`CVideo`) and
//! `engine/shared/video.h` (`IVideo`): renders a playing demo into an mp4
//! file (H.264 + AAC) with FFmpeg.
//!
//! Like `IVideo::Current()` there is at most one recorder per process; it
//! lives in a global ([`with_current`], [`is_current`]) because the demo
//! player, the sound engine, the graphics backend and the game components
//! all ask for it.
//!
//! The FFmpeg calls are in `ffmpeg.c` (they work on FFmpeg's structs). The
//! rest is here: the video clock, the round robin of worker threads that
//! convert frames in parallel and write them in order, and the audio
//! timeline that mixes the sound engine into the file.

use std::ffi::{CStr, CString, c_char, c_int};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

#[cfg(not(renet_video_none))]
mod ffi {
    use std::ffi::{c_char, c_int};

    #[repr(C)]
    pub struct RvVideo {
        _private: [u8; 0],
    }

    pub type LogFn = extern "C" fn(kind: c_int, level: c_int, msg: *const c_char);

    unsafe extern "C" {
        pub fn rv_init(log: LogFn);
        #[allow(clippy::too_many_arguments)]
        pub fn rv_start(
            path: *const c_char,
            width: c_int,
            height: c_int,
            fps: c_int,
            has_audio: c_int,
            mixing_rate: c_int,
            preset: c_int,
            crf: c_int,
            video_threads: c_int,
            audio_threads: c_int,
            ok: *mut c_int,
        ) -> *mut RvVideo;
        pub fn rv_audio_sample_rate(v: *mut RvVideo) -> c_int;
        pub fn rv_audio_dst_nb_samples(v: *mut RvVideo, i: c_int) -> i64;
        pub fn rv_video_fill(v: *mut RvVideo, i: c_int, rgba: *const u8);
        pub fn rv_video_write(v: *mut RvVideo, i: c_int);
        pub fn rv_audio_fill(v: *mut RvVideo, i: c_int, buffer: *const i16);
        pub fn rv_audio_write(v: *mut RvVideo, i: c_int, sample_count_start: i64);
        pub fn rv_finish(v: *mut RvVideo);
    }
}

/// Whether this build can record videos (`CONF_VIDEORECORDER`).
pub const AVAILABLE: bool = cfg!(not(renet_video_none));

/// `CAudioBuffer::m_aBuffer`: 4096 shorts, 1024 stereo frames per mix.
const AUDIO_BUFFER_LEN: usize = 4096;

/// `AV_LOG_*` levels the callback passes on.
const AV_LOG_PANIC: c_int = 0;
const AV_LOG_FATAL: c_int = 8;
const AV_LOG_ERROR: c_int = 16;
const AV_LOG_WARNING: c_int = 24;

#[cfg(not(renet_video_none))]
extern "C" fn log_callback(kind: c_int, level: c_int, msg: *const c_char) {
    // SAFETY: ffmpeg.c passes a NUL terminated buffer.
    let msg = unsafe { CStr::from_ptr(msg) }.to_string_lossy();
    if kind == 1 {
        log::error!(target: "videorecorder", "{msg}");
        return;
    }
    match level {
        AV_LOG_PANIC | AV_LOG_FATAL | AV_LOG_ERROR => {
            log::error!(target: "videorecorder/libav", "{msg}")
        }
        AV_LOG_WARNING => log::warn!(target: "videorecorder/libav", "{msg}"),
        _ => log::info!(target: "videorecorder/libav", "{msg}"),
    }
}

/// `CVideo::Init()`: routes FFmpeg's log into the client's log.
pub fn init() {
    #[cfg(not(renet_video_none))]
    // SAFETY: sets a process-wide callback once.
    unsafe {
        ffi::rv_init(log_callback)
    };
    let _ = (AV_LOG_PANIC, AV_LOG_FATAL, AV_LOG_ERROR, AV_LOG_WARNING);
}

/// The recorder's FFmpeg state, shared with the worker threads.
struct Handle(*mut std::ffi::c_void);
// SAFETY: the FFmpeg state is only touched per slot (a slot's frame and
// conversion context belong to one worker) or under `write_lock`, as in
// video.cpp.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

enum Job {
    Video(Vec<u8>),
    Audio {
        buffer: Box<[i16; AUDIO_BUFFER_LEN]>,
        sample_count_start: i64,
    },
}

#[derive(Default)]
struct SlotState {
    /// `m_HasVideoFrame` / `m_HasAudioFrame`
    busy: bool,
    job: Option<(u64, Job)>,
    finished: bool,
}

/// `CVideoRecorderThread` / `CAudioRecorderThread`.
#[derive(Default)]
struct Slot {
    state: Mutex<SlotState>,
    cond: Condvar,
}

/// The order in which frames of one stream are written (the parent thread
/// chain of video.cpp: a thread writes only after the previous frame).
#[derive(Default)]
struct Turn {
    next: Mutex<u64>,
    cond: Condvar,
}

struct Shared {
    handle: Handle,
    /// `m_WriteLock`
    write_lock: Mutex<()>,
    video_slots: Vec<Slot>,
    audio_slots: Vec<Slot>,
    video_turn: Turn,
    audio_turn: Turn,
    processing_video: AtomicI32,
    processing_audio: AtomicI32,
}

/// What [`start`] needs from the client.
pub struct Params {
    /// The whole path of the file, already created by the storage.
    pub path: String,
    pub width: i32,
    pub height: i32,
    pub local_start_time: i64,
    /// `cl_video_recorder_fps`
    pub fps: i32,
    /// `m_pSound->IsSoundEnabled() && cl_video_sound_enable`
    pub has_audio: bool,
    pub mixing_rate: i32,
    /// `cl_video_preset`
    pub preset: i32,
    /// `cl_video_crf`
    pub crf: i32,
    /// `time_get()` / `time_freq()`
    pub time_get: fn() -> i64,
    pub time_freq: i64,
}

/// `CVideo`.
pub struct Video {
    shared: Option<Arc<Shared>>,
    workers: Vec<JoinHandle<()>>,
    path: String,
    width: i32,
    height: i32,
    fps: i32,
    tick_time: i64,
    local_start_time: i64,
    time: i64,
    local_time: f32,
    recording: bool,
    started: bool,
    has_audio: bool,
    mixing_rate: i32,
    preset: i32,
    crf: i32,
    time_get: fn() -> i64,
    time_freq: i64,
    video_threads: usize,
    audio_threads: usize,
    cur_video_thread: usize,
    cur_audio_thread: usize,
    video_frame_index: u64,
    audio_frame_index: u64,
    video_seq: u64,
    audio_seq: u64,
    sample_rate: i32,
    /// `m_AudioStream.m_SamplesCount`
    samples_count: i64,
    /// `m_AudioStream.m_SamplesFrameCount`
    samples_frame_count: f64,
}

static CURRENT: Mutex<Option<Video>> = Mutex::new(None);
static IS_CURRENT: AtomicBool = AtomicBool::new(false);

/// `IVideo::Current() != nullptr`.
pub fn is_current() -> bool {
    IS_CURRENT.load(Ordering::Relaxed)
}

/// Runs `f` on `IVideo::Current()`, if any.
pub fn with_current<R>(f: impl FnOnce(&mut Video) -> R) -> Option<R> {
    let mut guard = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
    guard.as_mut().map(f)
}

/// `IVideo::Current()->Time()`.
pub fn current_time() -> Option<i64> {
    with_current(|v| v.time())
}

/// `IVideo::Current()->LocalTime()`.
pub fn current_local_time() -> Option<f32> {
    with_current(|v| v.local_time())
}

/// `new CVideo(...)` followed by `Start()`: the recorder becomes current
/// either way; `false` when it failed to start (the caller stops it then,
/// as `CClient::StartVideo` does through the demo player).
pub fn start(params: Params) -> bool {
    {
        let mut guard = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
        assert!(
            guard.is_none(),
            "ms_pCurrentVideo is NOT set to nullptr while creating a new Video."
        );
        *guard = Some(Video::new(params));
        IS_CURRENT.store(true, Ordering::Relaxed);
    }
    with_current(|v| v.start()).unwrap_or(false)
}

/// `IVideo::Current()->Stop()`, which also deletes the recorder.
pub fn stop() {
    let video = {
        let mut guard = CURRENT.lock().unwrap_or_else(|e| e.into_inner());
        guard.take()
    };
    if let Some(mut v) = video {
        v.stop();
        IS_CURRENT.store(false, Ordering::Relaxed);
    }
}

impl Video {
    fn new(p: Params) -> Video {
        let fps = p.fps.max(1);
        Video {
            shared: None,
            workers: Vec::new(),
            path: p.path,
            width: p.width,
            height: p.height,
            fps,
            tick_time: p.time_freq / fps as i64,
            local_start_time: p.local_start_time,
            time: 0,
            local_time: 0.0,
            recording: false,
            started: false,
            has_audio: p.has_audio,
            mixing_rate: p.mixing_rate,
            preset: p.preset,
            crf: p.crf,
            time_get: p.time_get,
            time_freq: p.time_freq,
            video_threads: 0,
            audio_threads: 0,
            cur_video_thread: 0,
            cur_audio_thread: 0,
            video_frame_index: 0,
            audio_frame_index: 0,
            video_seq: 0,
            audio_seq: 0,
            sample_rate: 0,
            samples_count: 0,
            samples_frame_count: 0.0,
        }
    }

    /// `Start()`.
    fn start(&mut self) -> bool {
        assert!(!self.started, "Already started");
        let concurrency = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        if cfg!(any(target_pointer_width = "32", target_arch = "wasm32")) {
            // use only the minimum of 2 threads on 32-bit to save memory
            self.video_threads = 2;
            self.audio_threads = 2;
        } else {
            self.video_threads = concurrency + 2;
            // audio gets a bit less
            self.audio_threads = concurrency / 2 + 2;
        }
        self.cur_video_thread = 0;
        self.cur_audio_thread = 0;

        #[cfg(renet_video_none)]
        {
            log::error!(target: "videorecorder", "This client was built without the video recorder");
            false
        }
        #[cfg(not(renet_video_none))]
        {
            let Ok(path) = CString::new(self.path.clone()) else {
                return false;
            };
            let mut ok: c_int = 0;
            // SAFETY: plain arguments; the returned pointer is freed by
            // `rv_finish` in `stop`.
            let handle = unsafe {
                ffi::rv_start(
                    path.as_ptr(),
                    self.width,
                    self.height,
                    self.fps,
                    self.has_audio as c_int,
                    self.mixing_rate,
                    self.preset,
                    self.crf,
                    self.video_threads as c_int,
                    self.audio_threads as c_int,
                    &mut ok,
                )
            };
            let shared = Arc::new(Shared {
                handle: Handle(handle.cast()),
                write_lock: Mutex::new(()),
                video_slots: (0..self.video_threads).map(|_| Slot::default()).collect(),
                audio_slots: (0..self.audio_threads).map(|_| Slot::default()).collect(),
                video_turn: Turn::default(),
                audio_turn: Turn::default(),
                processing_video: AtomicI32::new(0),
                processing_audio: AtomicI32::new(0),
            });
            self.shared = Some(shared.clone());
            if ok == 0 {
                return false;
            }
            if self.has_audio {
                // SAFETY: the handle is valid until `rv_finish`.
                self.sample_rate = unsafe { ffi::rv_audio_sample_rate(handle) };
            }
            for i in 0..self.video_threads {
                let s = shared.clone();
                self.workers.push(
                    std::thread::Builder::new()
                        .name("video recorder".into())
                        .spawn(move || run_thread(&s, true, i))
                        .expect("failed to spawn video thread"),
                );
            }
            if self.has_audio {
                for i in 0..self.audio_threads {
                    let s = shared.clone();
                    self.workers.push(
                        std::thread::Builder::new()
                            .name("audio recorder".into())
                            .spawn(move || run_thread(&s, false, i))
                            .expect("failed to spawn audio thread"),
                    );
                }
            }

            self.recording = true;
            self.started = true;
            self.time = (self.time_get)();
            self.local_time = (self.time - self.local_start_time) as f32 / self.time_freq as f32;
            true
        }
    }

    /// `Pause(Pause)`.
    pub fn pause(&mut self, pause: bool) {
        self.recording = !pause;
    }

    /// `IsRecording()`.
    pub fn is_recording(&self) -> bool {
        self.recording
    }

    /// `Stop()`: waits for the workers and finishes the file.
    fn stop(&mut self) {
        if let Some(shared) = self.shared.take() {
            for slots in [&shared.video_slots, &shared.audio_slots] {
                for slot in slots {
                    let mut st = slot.state.lock().unwrap();
                    st.finished = true;
                    slot.cond.notify_all();
                }
            }
            for w in self.workers.drain(..) {
                let _ = w.join();
            }
            while shared.processing_video.load(Ordering::SeqCst) > 0
                || shared.processing_audio.load(Ordering::SeqCst) > 0
            {
                std::thread::sleep(std::time::Duration::from_micros(10));
            }
            self.recording = false;
            #[cfg(not(renet_video_none))]
            // SAFETY: all workers are joined; the handle is freed here.
            unsafe {
                ffi::rv_finish(shared.handle.0.cast())
            };
        }
        self.recording = false;
    }

    /// `NextVideoFrameThread()`: called after each command buffer the
    /// backend ran; `read` reads the presented image (RGBA, top row first).
    pub fn next_video_frame_thread(&mut self, read: impl FnOnce() -> Option<(u32, u32, Vec<u8>)>) {
        if !self.recording {
            return;
        }
        self.video_frame_index += 1;
        if self.video_frame_index < 2 {
            return;
        }
        let Some(shared) = self.shared.clone() else {
            return;
        };
        shared.processing_video.fetch_add(1, Ordering::SeqCst);

        let mut next = self.cur_video_thread + 1;
        if next == self.video_threads {
            next = 0;
        }
        // always wait for the next video thread too, to prevent a dead lock
        wait_free(&shared.video_slots[next]);

        let slot = &shared.video_slots[self.cur_video_thread];
        wait_free(slot);
        let data = match read() {
            Some((w, h, data)) => {
                assert!(
                    w as i32 == self.width && h as i32 == self.height,
                    "Size mismatch between video ({} x {}) and graphics ({} x {})",
                    self.width,
                    self.height,
                    w,
                    h
                );
                data
            }
            None => vec![0; self.width as usize * self.height as usize * 4],
        };
        {
            let mut st = slot.state.lock().unwrap();
            st.busy = true;
            st.job = Some((self.video_seq, Job::Video(data)));
            slot.cond.notify_all();
        }
        self.video_seq += 1;

        self.cur_video_thread += 1;
        if self.cur_video_thread == self.video_threads {
            self.cur_video_thread = 0;
        }
    }

    /// `NextVideoFrame()`: advances the video clock by one frame.
    pub fn next_video_frame(&mut self) {
        if self.recording {
            self.time += self.tick_time;
            self.local_time = (self.time - self.local_start_time) as f32 / self.time_freq as f32;
        }
    }

    /// `NextAudioFrameTimeline(Mix)`: mixes as many audio frames as the
    /// video has reached.
    pub fn next_audio_frame_timeline(&mut self, mix: &mut dyn FnMut(&mut [i16], u32)) {
        if self.recording && self.has_audio {
            let samples_per_frame = self.sample_rate as f64 / self.fps as f64;
            while self.samples_frame_count >= self.samples_count as f64 {
                self.next_audio_frame(mix);
            }
            self.samples_frame_count += samples_per_frame;
        }
    }

    /// `NextAudioFrame(Mix)`.
    pub fn next_audio_frame(&mut self, mix: &mut dyn FnMut(&mut [i16], u32)) {
        if !(self.recording && self.has_audio) {
            return;
        }
        let Some(shared) = self.shared.clone() else {
            return;
        };
        self.audio_frame_index += 1;
        shared.processing_audio.fetch_add(1, Ordering::SeqCst);

        let mut next = self.cur_audio_thread + 1;
        if next == self.audio_threads {
            next = 0;
        }
        // always wait for the next audio thread too, to prevent a dead lock
        wait_free(&shared.audio_slots[next]);

        let slot = &shared.audio_slots[self.cur_audio_thread];
        wait_free(slot);

        let mut buffer = Box::new([0i16; AUDIO_BUFFER_LEN]);
        mix(&mut buffer[..], (AUDIO_BUFFER_LEN / 2 / 2) as u32); // two channels

        #[cfg(not(renet_video_none))]
        // SAFETY: the slot's resampler is idle (waited above).
        let dst_nb_samples = unsafe {
            ffi::rv_audio_dst_nb_samples(shared.handle.0.cast(), self.cur_audio_thread as c_int)
        };
        #[cfg(renet_video_none)]
        let dst_nb_samples = 0;

        let sample_count_start = self.samples_count;
        self.samples_count += dst_nb_samples;
        {
            let mut st = slot.state.lock().unwrap();
            st.busy = true;
            st.job = Some((
                self.audio_seq,
                Job::Audio {
                    buffer,
                    sample_count_start,
                },
            ));
            slot.cond.notify_all();
        }
        self.audio_seq += 1;

        self.cur_audio_thread += 1;
        if self.cur_audio_thread == self.audio_threads {
            self.cur_audio_thread = 0;
        }
    }

    /// `Time()`: the video clock.
    pub fn time(&self) -> i64 {
        self.time
    }

    /// `LocalTime()`.
    pub fn local_time(&self) -> f32 {
        self.local_time
    }

    /// `SetLocalStartTime(LocalStartTime)`.
    pub fn set_local_start_time(&mut self, local_start_time: i64) {
        self.local_start_time = local_start_time;
    }

    /// The file being written.
    pub fn path(&self) -> &str {
        &self.path
    }
}

/// Waits until a worker has no frame (`!m_HasVideoFrame`).
fn wait_free(slot: &Slot) {
    let mut st = slot.state.lock().unwrap();
    while st.busy {
        st = slot.cond.wait(st).unwrap();
    }
}

/// `RunVideoThread` / `RunAudioThread`: converts the frame, waits for the
/// previous frame to be written, then writes it under the write lock.
fn run_thread(shared: &Shared, video: bool, index: usize) {
    let slots = if video {
        &shared.video_slots
    } else {
        &shared.audio_slots
    };
    let turn = if video {
        &shared.video_turn
    } else {
        &shared.audio_turn
    };
    let slot = &slots[index];
    loop {
        let (seq, job) = {
            let mut st = slot.state.lock().unwrap();
            while st.job.is_none() && !st.finished {
                st = slot.cond.wait(st).unwrap();
            }
            match st.job.take() {
                Some(j) => j,
                None => return,
            }
        };
        #[cfg(not(renet_video_none))]
        let h: *mut ffi::RvVideo = shared.handle.0.cast();
        // fill (in parallel with the other workers)
        #[cfg(not(renet_video_none))]
        // SAFETY: this worker owns the slot's frame and conversion context.
        unsafe {
            match &job {
                Job::Video(data) => ffi::rv_video_fill(h, index as c_int, data.as_ptr()),
                Job::Audio { buffer, .. } => ffi::rv_audio_fill(h, index as c_int, buffer.as_ptr()),
            }
        }
        // wait for the previous frame to be written
        {
            let mut next = turn.next.lock().unwrap();
            while *next != seq {
                next = turn.cond.wait(next).unwrap();
            }
        }
        {
            let _lock = shared.write_lock.lock().unwrap();
            #[cfg(not(renet_video_none))]
            // SAFETY: muxer and encoder are only used under the write lock.
            unsafe {
                match &job {
                    Job::Video(_) => ffi::rv_video_write(h, index as c_int),
                    Job::Audio {
                        sample_count_start, ..
                    } => ffi::rv_audio_write(h, index as c_int, *sample_count_start),
                }
            }
        }
        {
            let mut next = turn.next.lock().unwrap();
            *next += 1;
            turn.cond.notify_all();
        }
        if video {
            shared.processing_video.fetch_sub(1, Ordering::SeqCst);
        } else {
            shared.processing_audio.fetch_sub(1, Ordering::SeqCst);
        }
        let mut st = slot.state.lock().unwrap();
        st.busy = false;
        slot.cond.notify_all();
    }
}
