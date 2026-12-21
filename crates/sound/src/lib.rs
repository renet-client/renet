//! Port of DDNet `engine/client/sound.{h,cpp}` and `engine/sound.h`: the
//! client's sound engine.
//!
//! [`Sound`] is `CSound`: 512 sample slots, 256 voices and 16 channels, mixed
//! into signed 16-bit stereo with the same integer arithmetic, panning,
//! falloff and shapes (circle, rectangle) as the original. Samples are loaded
//! from WavPack (`.wv`) and Ogg Opus (`.opus`, with the `LOOP_START` tag) through
//! the same libwavpack/libopusfile calls, and converted to the mixing rate
//! with the original's nearest-frame resampler. Output goes to SDL2 (or to a
//! [`device::NullBackend`]), and while no device is open the voices advance in
//! real time like they do upstream.

mod cast;
pub mod components;
mod decode;
pub mod device;
mod state;

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Instant;

pub use device::{AudioBackend, AudioSpec, MixCallback, NullBackend, default_backend};
pub use state::{Channel, Sample, Voice};

use state::State;

// `ISound` flags.
pub const FLAG_LOOP: i32 = 1 << 0;
pub const FLAG_POS: i32 = 1 << 1;
pub const FLAG_NO_PANNING: i32 = 1 << 2;
pub const FLAG_PREVIEW: i32 = 1 << 3;
pub const FLAG_ALL: i32 = FLAG_LOOP | FLAG_POS | FLAG_NO_PANNING | FLAG_PREVIEW;

// `ISound` shapes.
pub const SHAPE_CIRCLE: i32 = 0;
pub const SHAPE_RECTANGLE: i32 = 1;

// `CSound` limits.
pub const NUM_SAMPLES: usize = 512;
pub const NUM_VOICES: usize = 256;
pub const NUM_CHANNELS: usize = 16;

/// `IStorage::TYPE_ALL`, the default storage type of `LoadOpus`/`LoadWV`.
pub const STORAGE_TYPE_ALL: i32 = -1;

/// A 2D position (`vec2`).
pub type Vec2 = [f32; 2];

/// `ISound::CVoiceHandle`: a voice index and the voice's age when it was started.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct VoiceHandle {
    id: i32,
    age: i32,
}

impl Default for VoiceHandle {
    fn default() -> Self {
        VoiceHandle { id: -1, age: -1 }
    }
}

impl VoiceHandle {
    /// `ISound::CreateVoiceHandle`.
    pub const fn new(id: i32, age: i32) -> Self {
        VoiceHandle { id, age }
    }
    pub fn is_valid(&self) -> bool {
        self.id >= 0 && self.age >= 0
    }
    pub fn id(&self) -> i32 {
        self.id
    }
    pub fn age(&self) -> i32 {
        self.age
    }
}

/// `IStorage::ReadFile` as the sound engine uses it.
pub trait SoundStorage: Send + Sync {
    fn read_file(&self, filename: &str, storage_type: i32) -> Option<Vec<u8>>;
}

/// The config variables the engine reads (`g_Config.m_Snd*`, `m_Debug`,
/// `m_ClVideoSndEnable`). [`Default`] gives DDNet's defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SoundConfig {
    /// `snd_enable`
    pub snd_enable: bool,
    /// `snd_rate`
    pub snd_rate: i32,
    /// `snd_buffer_size`
    pub snd_buffer_size: i32,
    /// `snd_volume`
    pub snd_volume: i32,
    /// `snd_nonactive_mute`
    pub snd_nonactive_mute: bool,
    /// `debug`
    pub debug: bool,
    /// `cl_video_sound_enable`
    pub cl_video_snd_enable: bool,
}

impl Default for SoundConfig {
    fn default() -> Self {
        SoundConfig {
            snd_enable: true,
            snd_rate: 48000,
            snd_buffer_size: 512,
            snd_volume: 30,
            snd_nonactive_mute: false,
            debug: false,
            cl_video_snd_enable: true,
        }
    }
}

/// `time_freq()`: `time_get` counts nanoseconds.
pub const TIME_FREQ: i64 = 1_000_000_000;

/// `time_get_impl()`: a monotonic clock in nanoseconds.
pub fn time_get() -> i64 {
    static EPOCH: OnceLock<Instant> = OnceLock::new();
    let epoch = *EPOCH.get_or_init(Instant::now);
    // never 0: that value means "not started" in AdvancePlayback
    epoch.elapsed().as_nanos() as i64 + 1
}

/// The state the audio callback shares with the engine (`m_SoundLock` and the atomics).
struct Shared {
    state: Mutex<State>,
    mix_buffer: Mutex<Vec<i32>>,
    max_frames: AtomicU32,
    listener_x: AtomicU32,
    listener_y: AtomicU32,
    sound_volume: AtomicI32,
    device_changed: Arc<AtomicBool>,
    /// `IVideo::Current() && g_Config.m_ClVideoSndEnable`
    video_capture: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

impl Shared {
    /// `CSound::Mix`.
    fn mix(&self, out: &mut [i16], frames: u32) {
        let mut buf = lock(&self.mix_buffer);
        let frames = frames
            .min(self.max_frames.load(Ordering::Relaxed))
            .min((buf.len() / 2) as u32) as usize;
        assert!(
            out.len() >= frames * 2,
            "Mix output holds {} shorts, {} needed",
            out.len(),
            frames * 2
        );
        let mix = &mut buf[..frames * 2];
        mix.fill(0);

        // acquire lock while we are mixing
        let master_vol;
        {
            let mut st = lock(&self.state);
            master_vol = self.sound_volume.load(Ordering::Relaxed);
            let listener = [
                f32::from_bits(self.listener_x.load(Ordering::Relaxed)),
                f32::from_bits(self.listener_y.load(Ordering::Relaxed)),
            ];
            st.mix_voices(mix, frames as u32, listener);
        }

        // clamp accumulated values
        let out = &mut out[..frames * 2];
        state::finalize(mix, out, master_vol);
        if cfg!(target_endian = "big") {
            for s in out.iter_mut() {
                *s = s.swap_bytes();
            }
        }
    }
}

/// A handle that can mix from another thread (the video recorder calls
/// `ISound::Mix` itself).
#[derive(Clone)]
pub struct Mixer(Arc<Shared>);

impl Mixer {
    /// `ISound::Mix(pFinalOut, Frames)`: writes `min(frames, max frames) * 2` shorts.
    pub fn mix(&self, out: &mut [i16], frames: u32) {
        self.0.mix(out, frames)
    }
}

/// `CSound`.
pub struct Sound {
    shared: Arc<Shared>,
    backend: Box<dyn AudioBackend>,
    storage: Option<Arc<dyn SoundStorage>>,
    sound_enabled: bool,
    audio_spec: AudioSpec,
    device_paused: bool,
    mixing_rate: i32,
    playback_time: i64,
    debug: bool,
    watching: bool,
}

impl Sound {
    /// `CreateEngineSound()` with its kernel interfaces: the audio backend
    /// (SDL) and the storage used by [`Sound::load_opus`]/[`Sound::load_wv`].
    pub fn new(backend: Box<dyn AudioBackend>, storage: Option<Arc<dyn SoundStorage>>) -> Self {
        Sound {
            shared: Arc::new(Shared {
                state: Mutex::new(State::new()),
                mix_buffer: Mutex::new(Vec::new()),
                max_frames: AtomicU32::new(0),
                listener_x: AtomicU32::new(0f32.to_bits()),
                listener_y: AtomicU32::new(0f32.to_bits()),
                sound_volume: AtomicI32::new(100),
                device_changed: Arc::new(AtomicBool::new(false)),
                video_capture: AtomicBool::new(false),
            }),
            backend,
            storage,
            sound_enabled: false,
            audio_spec: AudioSpec {
                freq: 0,
                samples: 0,
            },
            device_paused: false,
            mixing_rate: 48000,
            playback_time: 0,
            debug: false,
            watching: false,
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.shared.state)
    }

    /// `CSound::Init`. Returns 0, or -1 when the audio subsystem can't start.
    pub fn init(&mut self, config: &SoundConfig, window_active: bool) -> i32 {
        self.sound_enabled = false;
        self.debug = config.debug;

        // Initialize sample indices. We always need them to load sounds in
        // the editor even if sound is disabled or failed to be enabled.
        self.state().init_sample_indices();

        if !config.snd_enable {
            return 0;
        }

        if let Err(e) = self.backend.init() {
            log::error!(target: "sound", "Unable to init SDL audio: {e}");
            return -1;
        }

        self.audio_spec = AudioSpec {
            freq: config.snd_rate,
            samples: config.snd_buffer_size as u16,
        };

        self.mixing_rate = self.audio_spec.freq;
        #[allow(unused_mut)]
        let mut max_frames = self.audio_spec.samples as u32 * 2;
        #[cfg(feature = "videorecorder")]
        {
            max_frames = max_frames.max(1024 * 2); // make the buffer bigger just in case
        }
        self.shared.max_frames.store(max_frames, Ordering::Relaxed);
        *lock(&self.shared.mix_buffer) = vec![0; max_frames as usize * 2];

        self.sound_enabled = true;
        self.update_volume(config, window_active);

        self.backend
            .add_device_watch(self.shared.device_changed.clone());
        self.watching = true;
        match self.open_device(true) {
            Ok(()) => {
                log::info!(target: "sound", "Sound init successful using audio driver '{}'", self.backend.driver_name())
            }
            Err(e) => {
                log::error!(target: "sound", "Unable to open audio device ({e}), waiting for one to become available")
            }
        }
        0
    }

    fn open_device(&mut self, allow_frequency_change: bool) -> Result<(), String> {
        assert!(!self.backend.is_open(), "Audio device already open");
        let shared = self.shared.clone();
        let callback: MixCallback = Box::new(move |stream: &mut [i16]| {
            let frames = (stream.len() / 2) as u32;
            if cfg!(feature = "videorecorder") && shared.video_capture.load(Ordering::Relaxed) {
                stream.fill(0);
            } else {
                shared.mix(stream, frames);
            }
        });
        let freq = self
            .backend
            .open(&self.audio_spec, allow_frequency_change, callback)?;
        if allow_frequency_change {
            // Samples are converted to this rate when they are loaded, so later devices are asked for it
            self.mixing_rate = freq;
            self.audio_spec.freq = freq;
        }
        self.backend.pause(self.device_paused);
        Ok(())
    }

    fn close_device(&mut self) {
        if self.backend.is_open() {
            self.backend.close();
        }
    }

    fn update_device(&mut self) {
        if !self.sound_enabled {
            return;
        }
        if self.backend.is_open() {
            if !self.backend.is_stopped() {
                return;
            }
            log::info!(target: "sound", "Audio device was disconnected");
            self.close_device();
        }

        // Opening the device when the system has none blocks for up to eight seconds
        // in SDL's WASAPI backend, which would stall the main loop
        if self.backend.num_devices() <= 0 {
            return;
        }
        if !self.shared.device_changed.swap(false, Ordering::Relaxed) {
            return;
        }
        if self.open_device(false).is_ok() {
            log::info!(target: "sound", "Audio device connected, using audio driver '{}'", self.backend.driver_name());
        }
    }

    fn has_audio_output(&self) -> bool {
        if cfg!(feature = "videorecorder") && self.shared.video_capture.load(Ordering::Relaxed) {
            return true;
        }
        self.backend.is_open()
    }

    /// `CSound::Update`, called once per client frame.
    pub fn update(&mut self, config: &SoundConfig, window_active: bool) -> i32 {
        self.update_at(config, window_active, time_get())
    }

    /// [`Sound::update`] with the frame's `time_get()` value (nanoseconds).
    pub fn update_at(&mut self, config: &SoundConfig, window_active: bool, now: i64) -> i32 {
        self.debug = config.debug;
        self.update_volume(config, window_active);
        self.update_device();
        self.advance_playback(now);
        0
    }

    /// `CSound::AdvancePlayback`.
    pub fn advance_playback(&mut self, now: i64) {
        if !self.sound_enabled || self.has_audio_output() {
            self.playback_time = 0;
            return;
        }

        // Advance the voices in real time while there is no device, so that sounds
        // end and loop like they would during playback
        if self.playback_time == 0 {
            self.playback_time = now;
            return;
        }

        // Drop the backlog after the client was blocked for a long time
        self.playback_time = self.playback_time.max(now - TIME_FREQ);

        let mut frames = ((now - self.playback_time) * self.mixing_rate as i64) / TIME_FREQ;
        if frames <= 0 {
            return;
        }
        // Only count the whole frames, keeping the remainder for the next update
        self.playback_time += (frames * TIME_FREQ) / self.mixing_rate as i64;

        let max_frames = self.shared.max_frames.load(Ordering::Relaxed);
        let mut st = self.state();
        while frames > 0 {
            // Advance in the same chunks as the mixer, so voices loop at the same points
            let chunk = (frames as u32).min(max_frames);
            st.advance_all(chunk);
            frames -= chunk as i64;
        }
    }

    fn update_volume(&mut self, config: &SoundConfig, window_active: bool) {
        let mut wanted = config.snd_volume;
        if !window_active && config.snd_nonactive_mute {
            wanted = 0;
        }
        self.shared.sound_volume.store(wanted, Ordering::Relaxed);
    }

    /// `CSound::Shutdown`.
    pub fn shutdown(&mut self) {
        self.stop_all();

        // Stop sound callback before freeing sample data
        if self.watching {
            self.backend.remove_device_watch();
            self.watching = false;
        }
        self.close_device();
        self.backend.quit();

        for s in self.state().samples.iter_mut() {
            s.data = None;
        }
        *lock(&self.shared.mix_buffer) = Vec::new();
        self.sound_enabled = false;
    }

    /// `IsSoundEnabled`.
    pub fn is_sound_enabled(&self) -> bool {
        self.sound_enabled
    }

    /// `MixingRate`.
    pub fn mixing_rate(&self) -> i32 {
        self.mixing_rate
    }

    /// `m_MaxFrames`.
    pub fn max_frames(&self) -> u32 {
        self.shared.max_frames.load(Ordering::Relaxed)
    }

    /// A handle for mixing from another thread.
    pub fn mixer(&self) -> Mixer {
        Mixer(self.shared.clone())
    }

    /// `Mix`.
    pub fn mix(&self, out: &mut [i16], frames: u32) {
        self.shared.mix(out, frames)
    }

    /// Whether the video recorder takes the sound (`IVideo::Current() &&
    /// cl_video_sound_enable`): the device callback then outputs silence and
    /// voices are not advanced in real time. Only has an effect with the
    /// `videorecorder` feature, like `CONF_VIDEORECORDER`.
    pub fn set_video_capture(&self, active: bool) {
        self.shared.video_capture.store(active, Ordering::Relaxed);
    }

    fn alloc_sample(&self) -> Option<usize> {
        self.state().alloc_sample()
    }

    fn store_decoded(&self, idx: usize, d: decode::Decoded) {
        let mut st = self.state();
        let s = &mut st.samples[idx];
        s.data = Some(d.data);
        s.num_frames = d.num_frames;
        s.rate = d.rate;
        s.channels = d.channels;
        s.loop_start = d.loop_start;
        s.paused_at = 0;
    }

    fn rate_convert(&self, idx: usize) {
        let rate = self.mixing_rate;
        state::rate_convert(&mut self.state().samples[idx], rate);
    }

    fn decode_wv(&self, data: &[u8], context_name: &str) -> Option<decode::Decoded> {
        // no need to load sound when we are running with no sound
        if !self.sound_enabled {
            return None;
        }
        decode::decode_wv(data, context_name)
    }

    fn load_file(&self, filename: &str, storage_type: i32, target: &str, wv: bool) -> i32 {
        // no need to load sound when we are running with no sound
        if !self.sound_enabled {
            return -1;
        }
        let Some(idx) = self.alloc_sample() else {
            log::error!(target: target, "Failed to allocate sample ID. Filename='{filename}'");
            return -1;
        };
        let Some(data) = self
            .storage
            .as_ref()
            .and_then(|s| s.read_file(filename, storage_type))
        else {
            self.unload_sample(idx as i32);
            log::error!(target: target, "Failed to open file. Filename='{filename}'");
            return -1;
        };
        let decoded = if wv {
            self.decode_wv(&data, filename)
        } else {
            decode::decode_opus(&data, filename)
        };
        drop(data);
        let Some(decoded) = decoded else {
            self.unload_sample(idx as i32);
            return -1;
        };
        self.store_decoded(idx, decoded);
        if self.debug {
            log::trace!(target: target, "Loaded '{filename}' (index {idx})");
        }
        self.rate_convert(idx);
        idx as i32
    }

    fn load_mem(&self, data: &[u8], force_load: bool, context_name: &str, wv: bool) -> i32 {
        // no need to load sound when we are running with no sound
        if !self.sound_enabled && !force_load {
            return -1;
        }
        let Some(idx) = self.alloc_sample() else {
            return -1;
        };
        let decoded = if wv {
            self.decode_wv(data, context_name)
        } else {
            decode::decode_opus(data, context_name)
        };
        let Some(decoded) = decoded else {
            self.unload_sample(idx as i32);
            return -1;
        };
        self.store_decoded(idx, decoded);
        self.rate_convert(idx);
        idx as i32
    }

    /// `LoadOpus`: sample id or -1.
    pub fn load_opus(&self, filename: &str, storage_type: i32) -> i32 {
        self.load_file(filename, storage_type, "sound/opus", false)
    }

    /// `LoadWV`: sample id or -1.
    pub fn load_wv(&self, filename: &str, storage_type: i32) -> i32 {
        self.load_file(filename, storage_type, "sound/wv", true)
    }

    /// `LoadOpusFromMem`: sample id or -1.
    pub fn load_opus_from_mem(&self, data: &[u8], force_load: bool, context_name: &str) -> i32 {
        self.load_mem(data, force_load, context_name, false)
    }

    /// `LoadWVFromMem`: sample id or -1. Like the original it fails while sound
    /// is disabled even with `force_load`.
    pub fn load_wv_from_mem(&self, data: &[u8], force_load: bool, context_name: &str) -> i32 {
        self.load_mem(data, force_load, context_name, true)
    }

    /// `UnloadSample` (-1 is ignored).
    pub fn unload_sample(&self, sample_id: i32) {
        if sample_id == -1 {
            return;
        }
        self.state().unload_sample(sample_id);
    }

    /// `GetSampleTotalTime`, in seconds.
    pub fn sample_total_time(&self, sample_id: i32) -> f32 {
        self.state().sample_total_time(sample_id)
    }

    /// `GetSampleCurrentTime`, in seconds.
    pub fn sample_current_time(&self, sample_id: i32) -> f32 {
        self.state().sample_current_time(sample_id)
    }

    /// `SetSampleCurrentTime`; `time` is a fraction of the sample length.
    pub fn set_sample_current_time(&self, sample_id: i32, time: f32) {
        self.state().set_sample_current_time(sample_id, time)
    }

    /// `SetChannel`.
    pub fn set_channel(&self, channel_id: i32, vol: f32, pan: f32) {
        self.state().set_channel(channel_id, vol, pan)
    }

    /// `SetListenerPosition`.
    pub fn set_listener_position(&self, position: Vec2) {
        self.shared
            .listener_x
            .store(position[0].to_bits(), Ordering::Relaxed);
        self.shared
            .listener_y
            .store(position[1].to_bits(), Ordering::Relaxed);
    }

    /// `SetVoiceVolume`.
    pub fn set_voice_volume(&self, voice: VoiceHandle, volume: f32) {
        self.state().set_voice_volume(voice, volume)
    }

    /// `SetVoiceFalloff`.
    pub fn set_voice_falloff(&self, voice: VoiceHandle, falloff: f32) {
        self.state().set_voice_falloff(voice, falloff)
    }

    /// `SetVoicePosition`.
    pub fn set_voice_position(&self, voice: VoiceHandle, position: Vec2) {
        self.state().set_voice_position(voice, position)
    }

    /// `SetVoiceTimeOffset`, in seconds.
    pub fn set_voice_time_offset(&self, voice: VoiceHandle, time_offset: f32) {
        let max_frames = self.max_frames();
        self.state()
            .set_voice_time_offset(voice, time_offset, max_frames)
    }

    /// `SetVoiceCircle`.
    pub fn set_voice_circle(&self, voice: VoiceHandle, radius: f32) {
        self.state().set_voice_circle(voice, radius)
    }

    /// `SetVoiceRectangle`.
    pub fn set_voice_rectangle(&self, voice: VoiceHandle, width: f32, height: f32) {
        self.state().set_voice_rectangle(voice, width, height)
    }

    /// The five-argument `CSound::Play`.
    pub fn play_with_position(
        &self,
        channel_id: i32,
        sample_id: i32,
        flags: i32,
        volume: f32,
        position: Vec2,
    ) -> VoiceHandle {
        self.state()
            .play(channel_id, sample_id, flags, volume, position)
    }

    /// `PlayAt`: `Play` with `FLAG_POS` added.
    pub fn play_at(
        &self,
        channel_id: i32,
        sample_id: i32,
        flags: i32,
        volume: f32,
        position: Vec2,
    ) -> VoiceHandle {
        self.play_with_position(channel_id, sample_id, flags | FLAG_POS, volume, position)
    }

    /// `Play`.
    pub fn play(&self, channel_id: i32, sample_id: i32, flags: i32, volume: f32) -> VoiceHandle {
        self.play_with_position(channel_id, sample_id, flags, volume, [0.0, 0.0])
    }

    /// `Pause`.
    pub fn pause(&self, sample_id: i32) {
        self.state().pause(sample_id)
    }

    /// `Stop`.
    pub fn stop(&self, sample_id: i32) {
        self.state().stop(sample_id)
    }

    /// `StopAll`.
    pub fn stop_all(&self) {
        self.state().stop_all()
    }

    /// `StopVoice`.
    pub fn stop_voice(&self, voice: VoiceHandle) {
        self.state().stop_voice(voice)
    }

    /// `IsPlaying`.
    pub fn is_playing(&self, sample_id: i32) -> bool {
        self.state().is_playing(sample_id)
    }

    /// `PauseAudioDevice`.
    pub fn pause_audio_device(&mut self) {
        self.device_paused = true;
        if self.backend.is_open() {
            self.backend.pause(true);
        }
    }

    /// `UnpauseAudioDevice`.
    pub fn unpause_audio_device(&mut self) {
        self.device_paused = false;
        if self.backend.is_open() {
            self.backend.pause(false);
        }
    }

    /// A copy of a sample slot (for the editor and tests).
    pub fn sample(&self, sample_id: i32) -> Option<Sample> {
        self.state()
            .samples
            .get(usize::try_from(sample_id).ok()?)
            .cloned()
    }

    /// A copy of all voices (for tests and debugging).
    pub fn voices(&self) -> Vec<Voice> {
        self.state().voices.to_vec()
    }

    /// A copy of all channels.
    pub fn channels(&self) -> [Channel; NUM_CHANNELS] {
        self.state().channels
    }

    /// `m_FirstFreeSampleIndex` and `m_NextVoice` (for tests).
    #[doc(hidden)]
    pub fn debug_indices(&self) -> (i32, i32) {
        let st = self.state();
        (st.first_free_sample_index, st.next_voice)
    }

    /// Sets the engine up without a device, as `Init` with an audio subsystem
    /// whose device never opens (for tests): `max_frames` and the mixing rate
    /// are given directly.
    #[doc(hidden)]
    pub fn init_headless(&mut self, mixing_rate: i32, max_frames: u32, master_volume: i32) {
        self.state().init_sample_indices();
        self.mixing_rate = mixing_rate;
        self.audio_spec = AudioSpec {
            freq: mixing_rate,
            samples: (max_frames / 2) as u16,
        };
        self.shared.max_frames.store(max_frames, Ordering::Relaxed);
        *lock(&self.shared.mix_buffer) = vec![0; max_frames as usize * 2];
        self.shared
            .sound_volume
            .store(master_volume, Ordering::Relaxed);
        self.sound_enabled = true;
    }

    /// Clears `m_SoundEnabled` (as when `Init` ran with `snd_enable 0`), for tests.
    #[doc(hidden)]
    pub fn debug_set_enabled(&mut self, enabled: bool) {
        self.sound_enabled = enabled;
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        if self.watching {
            self.backend.remove_device_watch();
        }
        self.close_device();
    }
}
