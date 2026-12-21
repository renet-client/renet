//! Everything `CSound` keeps under `m_SoundLock`: the sample slots, the voices,
//! the channels, and the algorithms that read and change them (mixing, voice
//! advance, rate conversion, playback control).

use crate::cast::{f32_to_i32, f32_to_u64, f64_to_i32, round_truncate};
use crate::{
    FLAG_LOOP, FLAG_NO_PANNING, FLAG_POS, FLAG_PREVIEW, NUM_CHANNELS, NUM_SAMPLES, NUM_VOICES,
    SHAPE_CIRCLE, SHAPE_RECTANGLE, VoiceHandle,
};

pub(crate) const SAMPLE_INDEX_USED: i32 = -2;
pub(crate) const SAMPLE_INDEX_FULL: i32 = -1;

/// `CSample`.
#[derive(Clone, Debug, Default)]
pub struct Sample {
    pub(crate) index: i32,
    pub(crate) next_free_sample_index: i32,
    /// Interleaved 16-bit PCM; `None` is `m_pData == nullptr`.
    pub(crate) data: Option<Vec<i16>>,
    pub(crate) num_frames: i32,
    pub(crate) rate: i32,
    pub(crate) channels: i32,
    pub(crate) loop_start: i32,
    pub(crate) paused_at: i32,
}

impl Sample {
    /// `CSample::TotalTime`.
    pub fn total_time(&self) -> f32 {
        self.num_frames as f32 / self.rate as f32
    }
    /// `CSample::IsLoaded`.
    pub fn is_loaded(&self) -> bool {
        self.data.is_some()
    }
    pub fn data(&self) -> Option<&[i16]> {
        self.data.as_deref()
    }
    pub fn num_frames(&self) -> i32 {
        self.num_frames
    }
    pub fn rate(&self) -> i32 {
        self.rate
    }
    pub fn channels(&self) -> i32 {
        self.channels
    }
    pub fn loop_start(&self) -> i32 {
        self.loop_start
    }
    pub fn paused_at(&self) -> i32 {
        self.paused_at
    }
}

/// `CChannel`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Channel {
    pub vol: i32,
    pub pan: i32,
}

/// `CVoice`. The shape union keeps both members because the C++ union lets
/// `m_Circle.m_Radius` alias `m_Rectangle.m_Width`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Voice {
    /// Index into the sample slots; `None` is `m_pSample == nullptr`.
    pub sample: Option<usize>,
    /// Index into the channels (`m_pChannel`, only meaningful while playing).
    pub channel: usize,
    pub age: i32,
    pub tick: i32,
    pub vol: i32,
    pub flags: i32,
    pub position: [f32; 2],
    pub falloff: f32,
    pub shape: i32,
    /// `m_Circle.m_Radius` / `m_Rectangle.m_Width` (same storage).
    pub shape_a: f32,
    /// `m_Rectangle.m_Height`.
    pub shape_b: f32,
}

pub(crate) struct State {
    pub(crate) samples: Vec<Sample>,
    pub(crate) first_free_sample_index: i32,
    pub(crate) voices: [Voice; NUM_VOICES],
    pub(crate) channels: [Channel; NUM_CHANNELS],
    pub(crate) next_voice: i32,
}

impl State {
    pub(crate) fn new() -> Self {
        let mut channels = [Channel::default(); NUM_CHANNELS];
        // `m_aChannels[NUM_CHANNELS] = {{255, 0}}` only initialises the first one
        channels[0] = Channel { vol: 255, pan: 0 };
        State {
            samples: vec![Sample::default(); NUM_SAMPLES],
            first_free_sample_index: 0,
            voices: [Voice::default(); NUM_VOICES],
            channels,
            next_voice: 0,
        }
    }

    /// The sample index initialisation at the start of `CSound::Init`.
    pub(crate) fn init_sample_indices(&mut self) {
        self.first_free_sample_index = 0;
        let n = self.samples.len();
        for (i, s) in self.samples.iter_mut().enumerate().take(n - 1) {
            s.index = i as i32;
            s.next_free_sample_index = i as i32 + 1;
            s.data = None;
        }
        self.samples[n - 1].index = n as i32 - 1;
        self.samples[n - 1].next_free_sample_index = SAMPLE_INDEX_FULL;
    }

    /// `CSound::AllocSample` (the locked part). Returns the slot index.
    pub(crate) fn alloc_sample(&mut self) -> Option<usize> {
        if self.first_free_sample_index == SAMPLE_INDEX_FULL {
            return None;
        }
        let idx = self.first_free_sample_index as usize;
        let s = &mut self.samples[idx];
        assert!(
            s.data.is_none() && s.next_free_sample_index != SAMPLE_INDEX_USED,
            "Sample was not unloaded (index={}, next={}, duration={:.6}, data={})",
            s.index,
            s.next_free_sample_index,
            s.total_time(),
            if s.data.is_some() { "set" } else { "(nil)" }
        );
        self.first_free_sample_index = s.next_free_sample_index;
        s.next_free_sample_index = SAMPLE_INDEX_USED;
        Some(idx)
    }

    /// `CSound::UnloadSample` (after the `-1` early return).
    pub(crate) fn unload_sample(&mut self, sample_id: i32) {
        assert!(
            (0..NUM_SAMPLES as i32).contains(&sample_id),
            "SampleId invalid: {sample_id}"
        );
        let id = sample_id as usize;
        if self.samples[id].is_loaded() {
            for v in self.voices.iter_mut() {
                if v.sample == Some(id) {
                    v.sample = None;
                }
            }
            self.samples[id].data = None;
        }
        if self.samples[id].next_free_sample_index == SAMPLE_INDEX_USED {
            self.samples[id].next_free_sample_index = self.first_free_sample_index;
            self.first_free_sample_index = self.samples[id].index;
        }
    }

    fn assert_loaded(&self, sample_id: i32) -> usize {
        assert!(
            (0..NUM_SAMPLES as i32).contains(&sample_id),
            "SampleId invalid: {sample_id}"
        );
        assert!(
            self.samples[sample_id as usize].is_loaded(),
            "Sample not loaded: {sample_id}"
        );
        sample_id as usize
    }

    pub(crate) fn sample_total_time(&self, sample_id: i32) -> f32 {
        let id = self.assert_loaded(sample_id);
        self.samples[id].total_time()
    }

    pub(crate) fn sample_current_time(&self, sample_id: i32) -> f32 {
        let id = self.assert_loaded(sample_id);
        let s = &self.samples[id];
        for v in &self.voices {
            if v.sample == Some(id) {
                return v.tick as f32 / s.rate as f32;
            }
        }
        s.paused_at as f32 / s.rate as f32
    }

    pub(crate) fn set_sample_current_time(&mut self, sample_id: i32, time: f32) {
        let id = self.assert_loaded(sample_id);
        let tick = f32_to_i32(self.samples[id].num_frames as f32 * time);
        for v in self.voices.iter_mut() {
            if v.sample == Some(id) {
                v.tick = tick;
                return;
            }
        }
        self.samples[id].paused_at = tick;
    }

    pub(crate) fn set_channel(&mut self, channel_id: i32, vol: f32, pan: f32) {
        assert!(
            (0..NUM_CHANNELS as i32).contains(&channel_id),
            "ChannelId invalid: {channel_id}"
        );
        let c = &mut self.channels[channel_id as usize];
        c.vol = f32_to_i32(vol * 255.0);
        c.pan = f32_to_i32(pan * 255.0);
    }

    /// The handle check shared by every `SetVoice*`/`StopVoice`.
    fn voice_mut(&mut self, voice: VoiceHandle) -> Option<&mut Voice> {
        if !voice.is_valid() {
            return None;
        }
        // An id from `Play` is always in range; the C++ does not check.
        let v = self.voices.get_mut(voice.id() as usize)?;
        if v.age != voice.age() {
            return None;
        }
        Some(v)
    }

    pub(crate) fn set_voice_volume(&mut self, voice: VoiceHandle, volume: f32) {
        if let Some(v) = self.voice_mut(voice) {
            v.vol = f32_to_i32(volume.clamp_cpp(0.0, 1.0) * 255.0);
        }
    }

    pub(crate) fn set_voice_falloff(&mut self, voice: VoiceHandle, falloff: f32) {
        if let Some(v) = self.voice_mut(voice) {
            v.falloff = falloff.clamp_cpp(0.0, 1.0);
        }
    }

    pub(crate) fn set_voice_position(&mut self, voice: VoiceHandle, pos: [f32; 2]) {
        if let Some(v) = self.voice_mut(voice) {
            v.position = pos;
        }
    }

    pub(crate) fn set_voice_time_offset(
        &mut self,
        voice: VoiceHandle,
        time_offset: f32,
        max_frames: u32,
    ) {
        if !voice.is_valid() {
            return;
        }
        let vid = voice.id() as usize;
        let Some(v) = self.voices.get(vid) else {
            return;
        };
        if v.age != voice.age() {
            return;
        }
        let Some(sid) = v.sample else { return };
        let s = &self.samples[sid];

        let tick: i32;
        let is_looping = v.flags & FLAG_LOOP != 0;
        let tick_offset: u64 = f32_to_u64(s.rate as f32 * time_offset);
        if s.num_frames > 0 && is_looping {
            let loop_start = s.loop_start;
            let num_frames = s.num_frames;
            if tick_offset < num_frames as u64 {
                // Still in first playthrough
                tick = tick_offset as i32;
            } else {
                // Past first playthrough, wrap within loop section only
                let loop_length = num_frames.wrapping_sub(loop_start);
                tick = if loop_length > 0 {
                    // int + uint64_t is computed in uint64_t, then narrowed to int
                    (loop_start as i64 as u64).wrapping_add(
                        tick_offset.wrapping_sub(num_frames as u64) % loop_length as u64,
                    ) as i32
                } else {
                    loop_start
                };
            }
        } else {
            // std::clamp<uint64_t>(TickOffset, 0, NumFrames)
            let hi = s.num_frames as i64 as u64;
            tick = (if hi < tick_offset { hi } else { tick_offset }) as i32;
        }

        // at least 200msec off, else depend on buffer size
        let threshold = f32_max_cpp(0.2 * s.rate as f32, max_frames as f32);
        let v_tick = v.tick;
        if abs_i32(v_tick.wrapping_sub(tick)) as f32 > threshold {
            // take care of looping (modulo!)
            let wrapped = v_tick
                .min(tick)
                .wrapping_add(s.num_frames)
                .wrapping_sub(v_tick.max(tick));
            if !(is_looping && wrapped as f32 <= threshold) {
                self.voices[vid].tick = tick;
            }
        }
    }

    pub(crate) fn set_voice_circle(&mut self, voice: VoiceHandle, radius: f32) {
        if let Some(v) = self.voice_mut(voice) {
            v.shape = SHAPE_CIRCLE;
            v.shape_a = f32_max_cpp(0.0, radius);
        }
    }

    pub(crate) fn set_voice_rectangle(&mut self, voice: VoiceHandle, width: f32, height: f32) {
        if let Some(v) = self.voice_mut(voice) {
            v.shape = SHAPE_RECTANGLE;
            v.shape_a = f32_max_cpp(0.0, width);
            v.shape_b = f32_max_cpp(0.0, height);
        }
    }

    /// `CSound::Play(ChannelId, SampleId, Flags, Volume, Position)`.
    pub(crate) fn play(
        &mut self,
        channel_id: i32,
        sample_id: i32,
        flags: i32,
        volume: f32,
        pos: [f32; 2],
    ) -> VoiceHandle {
        assert!(
            (0..NUM_CHANNELS as i32).contains(&channel_id),
            "ChannelId invalid: {channel_id}"
        );
        assert!(
            (0..NUM_SAMPLES as i32).contains(&sample_id),
            "SampleId invalid: {sample_id}"
        );
        let sid = sample_id as usize;

        let mut voice_id = -1;
        for i in 0..NUM_VOICES as i32 {
            let next_id = (self.next_voice + i) % NUM_VOICES as i32;
            if self.voices[next_id as usize].sample.is_none() {
                voice_id = next_id;
                self.next_voice = next_id + 1;
                break;
            }
        }
        if voice_id == -1 {
            return VoiceHandle::new(-1, -1);
        }

        let paused_at = self.samples[sid].paused_at;
        let v = &mut self.voices[voice_id as usize];
        v.sample = Some(sid);
        v.channel = channel_id as usize;
        if flags & FLAG_LOOP != 0 {
            v.tick = paused_at;
        } else if flags & FLAG_PREVIEW != 0 {
            v.tick = paused_at;
            self.samples[sid].paused_at = 0;
        } else {
            v.tick = 0;
        }
        let v = &mut self.voices[voice_id as usize];
        v.vol = f32_to_i32(volume.clamp_cpp(0.0, 1.0) * 255.0);
        v.flags = flags;
        v.position = pos;
        v.falloff = 0.0;
        v.shape = SHAPE_CIRCLE;
        v.shape_a = 1500.0;
        VoiceHandle::new(voice_id, v.age)
    }

    pub(crate) fn pause(&mut self, sample_id: i32) {
        let id = self.assert_loaded(sample_id);
        for i in 0..NUM_VOICES {
            if self.voices[i].sample == Some(id) {
                self.samples[id].paused_at = self.voices[i].tick;
                self.voices[i].sample = None;
            }
        }
    }

    pub(crate) fn stop(&mut self, sample_id: i32) {
        let id = self.assert_loaded(sample_id);
        for i in 0..NUM_VOICES {
            if self.voices[i].sample == Some(id) {
                self.samples[id].paused_at = if self.voices[i].flags & FLAG_LOOP != 0 {
                    self.voices[i].tick
                } else {
                    0
                };
                self.voices[i].sample = None;
            }
        }
    }

    pub(crate) fn stop_all(&mut self) {
        for i in 0..NUM_VOICES {
            if let Some(sid) = self.voices[i].sample {
                self.samples[sid].paused_at = if self.voices[i].flags & FLAG_LOOP != 0 {
                    self.voices[i].tick
                } else {
                    0
                };
            }
            self.voices[i].sample = None;
        }
    }

    pub(crate) fn stop_voice(&mut self, voice: VoiceHandle) {
        if let Some(v) = self.voice_mut(voice) {
            v.sample = None;
            v.age = v.age.wrapping_add(1);
        }
    }

    pub(crate) fn is_playing(&self, sample_id: i32) -> bool {
        let id = self.assert_loaded(sample_id);
        self.voices.iter().any(|v| v.sample == Some(id))
    }

    /// `CSound::AdvanceVoice`: how many frames the voice advanced, looping or
    /// freeing it at the end of its sample.
    pub(crate) fn advance_voice(samples: &[Sample], voice: &mut Voice, frames: u32) -> u32 {
        let s = &samples[voice.sample.expect("advance of a free voice")];
        // make sure that we don't go outside the sound data
        let advanced = frames.min(s.num_frames.wrapping_sub(voice.tick) as u32);
        voice.tick = voice.tick.wrapping_add(advanced as i32);

        // free voice if not used any more
        if voice.tick == s.num_frames {
            if voice.flags & FLAG_LOOP != 0 {
                voice.tick = s.loop_start;
            } else {
                voice.sample = None;
                voice.age = voice.age.wrapping_add(1);
            }
        }
        advanced
    }

    /// The voice loop of `CSound::Mix`, accumulating into `mix` (`Frames * 2` ints,
    /// already zeroed).
    pub(crate) fn mix_voices(&mut self, mix: &mut [i32], frames: u32, listener: [f32; 2]) {
        let samples = &self.samples;
        for voice in self.voices.iter_mut() {
            let Some(sid) = voice.sample else { continue };
            let sample = &samples[sid];
            let step = sample.channels;
            let start_tick = voice.tick;
            let channel = self.channels[voice.channel];

            let end = Self::advance_voice(samples, voice, frames);

            let mut volume_r = round_truncate(channel.vol as f32 * (voice.vol as f32 / 255.0));
            let mut volume_l = volume_r;

            // pInL = &m_pData[Tick * Step], pInR = &m_pData[Tick * Step + 1]
            let base = start_tick as i64 * step as i64;
            let right_off: i64 = if sample.channels == 1 { 0 } else { 1 };

            // volume calculation
            if voice.flags & FLAG_POS != 0 && channel.pan != 0 {
                // TODO: we should respect the channel panning value
                let delta = [
                    voice.position[0] - listener[0],
                    voice.position[1] - listener[1],
                ];
                let mut falloff = [0.0f32, 0.0f32];
                let mut range_x = 0.0f32; // for panning
                let mut in_voice_field = false;

                match voice.shape {
                    SHAPE_CIRCLE => {
                        let radius = voice.shape_a;
                        range_x = radius;
                        let dist = (delta[0] * delta[0] + delta[1] * delta[1]).sqrt();
                        if dist < radius {
                            in_voice_field = true;
                            let falloff_distance = radius * voice.falloff;
                            let f = if dist > falloff_distance {
                                (radius - dist) / (radius - falloff_distance)
                            } else {
                                1.0
                            };
                            falloff = [f, f];
                        }
                    }
                    SHAPE_RECTANGLE => {
                        let abs_delta = [abs_f32(delta[0]), abs_f32(delta[1])];
                        let w = voice.shape_a / 2.0;
                        let h = voice.shape_b / 2.0;
                        range_x = w;
                        if abs_delta[0] < w && abs_delta[1] < h {
                            in_voice_field = true;
                            let fd = [w * voice.falloff, h * voice.falloff];
                            falloff[0] = if abs_delta[0] > fd[0] {
                                (w - abs_delta[0]) / (w - fd[0])
                            } else {
                                1.0
                            };
                            falloff[1] = if abs_delta[1] > fd[1] {
                                (h - abs_delta[1]) / (h - fd[1])
                            } else {
                                1.0
                            };
                        }
                    }
                    _ => {}
                }

                if in_voice_field {
                    // panning
                    if voice.flags & FLAG_NO_PANNING == 0 {
                        if delta[0] > 0.0 {
                            volume_l = f32_to_i32(
                                ((range_x - abs_f32(delta[0])) * volume_l as f32) / range_x,
                            );
                        } else {
                            volume_r = f32_to_i32(
                                ((range_x - abs_f32(delta[0])) * volume_r as f32) / range_x,
                            );
                        }
                    }
                    let f = falloff[0] * falloff[1];
                    volume_l = f32_to_i32(volume_l as f32 * f);
                    volume_r = f32_to_i32(volume_r as f32 * f);
                } else {
                    volume_l = 0;
                    volume_r = 0;
                }
            }

            // process all frames
            let data = sample.data.as_deref().unwrap_or(&[]);
            let read = |idx: i64| -> i32 {
                // Reads outside the sample are undefined behaviour in the
                // original; here they read silence.
                if idx >= 0 && (idx as usize) < data.len() {
                    data[idx as usize] as i32
                } else {
                    0
                }
            };
            let mut in_l = base;
            let mut in_r = base + right_off;
            for s in 0..end as usize {
                let o = s * 2;
                mix[o] = mix[o].wrapping_add(read(in_l).wrapping_mul(volume_l));
                mix[o + 1] = mix[o + 1].wrapping_add(read(in_r).wrapping_mul(volume_r));
                in_l += step as i64;
                in_r += step as i64;
            }
        }
    }

    /// The voice advance of `CSound::AdvancePlayback` for one chunk.
    pub(crate) fn advance_all(&mut self, chunk_frames: u32) {
        let samples = &self.samples;
        for voice in self.voices.iter_mut() {
            if voice.sample.is_some() {
                Self::advance_voice(samples, voice, chunk_frames);
            }
        }
    }
}

/// The final clamp of `CSound::Mix`.
pub(crate) fn finalize(mix: &[i32], out: &mut [i16], master_vol: i32) {
    for (o, &m) in out.iter_mut().zip(mix) {
        *o = ((m.wrapping_mul(master_vol) / 101) >> 8).clamp(i16::MIN as i32, i16::MAX as i32)
            as i16;
    }
}

/// `CSound::RateConvert`.
pub(crate) fn rate_convert(sample: &mut Sample, mixing_rate: i32) {
    assert!(sample.is_loaded(), "Sample not loaded: {}", sample.index);
    // make sure that we need to convert this sound
    if sample.rate == mixing_rate {
        return;
    }

    // allocate new data
    let num_frames =
        f32_to_i32((sample.num_frames as f32 / sample.rate as f32) * mixing_rate as f32);
    let old = sample.data.take().unwrap_or_default();
    let new_len = num_frames as i64 * sample.channels as i64;
    // calloc() of a negative (huge) size fails and leaves the sample unloaded
    let mut new_data = if new_len >= 0 {
        Some(vec![0i16; new_len as usize])
    } else {
        None
    };

    if let Some(nd) = new_data.as_mut() {
        for i in 0..num_frames {
            // resample TODO: this should be done better, like linear at least
            let a = i as f32 / num_frames as f32;
            let mut f = f32_to_i32(a * sample.num_frames as f32);
            if f >= sample.num_frames {
                f = sample.num_frames - 1;
            }
            let get = |idx: i64| -> i16 {
                if idx >= 0 && (idx as usize) < old.len() {
                    old[idx as usize]
                } else {
                    0
                }
            };
            let (i, f) = (i as usize, f as i64);
            if sample.channels == 1 {
                nd[i] = get(f);
            } else if sample.channels == 2 {
                nd[i * 2] = get(f * 2);
                nd[i * 2 + 1] = get(f * 2 + 1);
            }
        }
    }

    // adjust looping position, note that this is not precise
    let factor = mixing_rate as f64 / sample.rate as f64;
    sample.loop_start = f64_to_i32((sample.loop_start as f64 * factor).round());

    sample.data = new_data;
    sample.num_frames = num_frames;
    sample.rate = mixing_rate;
}

#[inline]
fn abs_f32(a: f32) -> f32 {
    // `absolute`: a < 0 ? -a : a (keeps -0.0 and NaN as they are)
    if a < 0.0 { -a } else { a }
}

#[inline]
fn abs_i32(a: i32) -> i32 {
    if a < 0 { a.wrapping_neg() } else { a }
}

/// `std::max(a, b)` for floats: returns `a` unless `a < b`.
#[inline]
fn f32_max_cpp(a: f32, b: f32) -> f32 {
    if a < b { b } else { a }
}

pub(crate) trait ClampCpp {
    fn clamp_cpp(self, lo: Self, hi: Self) -> Self;
}

impl ClampCpp for f32 {
    /// `std::clamp(v, lo, hi)`: `v < lo ? lo : hi < v ? hi : v` (NaN passes through).
    #[inline]
    fn clamp_cpp(self, lo: f32, hi: f32) -> f32 {
        if self < lo {
            lo
        } else if hi < self {
            hi
        } else {
            self
        }
    }
}
