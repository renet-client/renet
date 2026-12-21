//! The audio output device. The original talks to SDL2 directly; here the same
//! calls sit behind [`AudioBackend`] so the engine also runs headless.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

/// The fields of `SDL_AudioSpec` the engine sets (format is always signed
/// 16-bit little-endian stereo, `AUDIO_S16` with 2 channels).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioSpec {
    pub freq: i32,
    pub samples: u16,
}

/// Fills one device buffer (interleaved stereo `i16`), like `SdlCallback`.
pub type MixCallback = Box<dyn FnMut(&mut [i16]) + Send>;

/// The SDL audio calls `CSound` makes, in the order it makes them.
pub trait AudioBackend: Send {
    /// `SDL_InitSubSystem(SDL_INIT_AUDIO)`; the error is `SDL_GetError()`.
    fn init(&mut self) -> Result<(), String>;
    /// `SDL_QuitSubSystem(SDL_INIT_AUDIO)`.
    fn quit(&mut self);
    /// `SDL_AddEventWatch(HandleAudioDeviceEvent)`: set `changed` whenever an
    /// output device is added or removed.
    fn add_device_watch(&mut self, changed: Arc<AtomicBool>);
    /// `SDL_DelEventWatch(HandleAudioDeviceEvent)`.
    fn remove_device_watch(&mut self);
    /// `SDL_OpenAudioDevice(nullptr, 0, spec, &obtained, allow ? SDL_AUDIO_ALLOW_FREQUENCY_CHANGE : 0)`;
    /// returns the obtained frequency, or the error (`SDL_GetError()`).
    fn open(
        &mut self,
        spec: &AudioSpec,
        allow_frequency_change: bool,
        callback: MixCallback,
    ) -> Result<i32, String>;
    /// `SDL_CloseAudioDevice`; waits for a running callback.
    fn close(&mut self);
    /// `m_Device != 0`.
    fn is_open(&self) -> bool;
    /// `SDL_PauseAudioDevice(m_Device, paused)`.
    fn pause(&mut self, paused: bool);
    /// `SDL_GetAudioDeviceStatus(m_Device) == SDL_AUDIO_STOPPED`.
    fn is_stopped(&self) -> bool;
    /// `SDL_GetNumAudioDevices(0)`.
    fn num_devices(&self) -> i32;
    /// `SDL_GetCurrentAudioDriver()` (`"(null)"` when there is none).
    fn driver_name(&self) -> String;
}

/// A backend without any output device: initialisation succeeds, opening
/// fails, so the engine advances its voices in real time (as the original does
/// while no device is connected).
#[derive(Default)]
pub struct NullBackend;

impl AudioBackend for NullBackend {
    fn init(&mut self) -> Result<(), String> {
        Ok(())
    }
    fn quit(&mut self) {}
    fn add_device_watch(&mut self, _changed: Arc<AtomicBool>) {}
    fn remove_device_watch(&mut self) {}
    fn open(
        &mut self,
        _spec: &AudioSpec,
        _allow: bool,
        _callback: MixCallback,
    ) -> Result<i32, String> {
        Err("No audio device".to_string())
    }
    fn close(&mut self) {}
    fn is_open(&self) -> bool {
        false
    }
    fn pause(&mut self, _paused: bool) {}
    fn is_stopped(&self) -> bool {
        true
    }
    fn num_devices(&self) -> i32 {
        0
    }
    fn driver_name(&self) -> String {
        "(null)".to_string()
    }
}

/// The backend the original uses: SDL2's audio subsystem.
#[cfg(renet_sdl2)]
pub use sdl::SdlBackend;

/// The SDL2 backend when the crate was built with SDL2, otherwise [`NullBackend`].
pub fn default_backend() -> Box<dyn AudioBackend> {
    #[cfg(renet_sdl2)]
    {
        Box::new(SdlBackend::default())
    }
    #[cfg(not(renet_sdl2))]
    {
        Box::new(NullBackend)
    }
}

#[cfg(renet_sdl2)]
mod sdl {
    use super::{AudioBackend, AudioSpec, MixCallback};
    use std::ffi::CStr;
    use std::os::raw::{c_char, c_int, c_void};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    const SDL_INIT_AUDIO: u32 = 0x0000_0010;
    const AUDIO_S16LSB: u16 = 0x8010;
    const SDL_AUDIO_ALLOW_FREQUENCY_CHANGE: c_int = 0x0000_0001;
    const SDL_AUDIO_STOPPED: c_int = 0;
    const SDL_AUDIODEVICEADDED: u32 = 0x1100;
    const SDL_AUDIODEVICEREMOVED: u32 = 0x1101;

    type AudioCallback = Option<unsafe extern "C" fn(*mut c_void, *mut u8, c_int)>;
    type EventFilter = Option<unsafe extern "C" fn(*mut c_void, *mut SdlEvent) -> c_int>;

    #[repr(C)]
    struct SdlAudioSpec {
        freq: c_int,
        format: u16,
        channels: u8,
        silence: u8,
        samples: u16,
        padding: u16,
        size: u32,
        callback: AudioCallback,
        userdata: *mut c_void,
    }

    /// `SDL_Event` is a 56-byte union; only `type` and `adevice.iscapture` are read.
    #[repr(C)]
    struct SdlEvent {
        kind: u32,
        timestamp: u32,
        which: u32,
        iscapture: u8,
        _rest: [u8; 43],
    }

    #[link(name = "SDL2")]
    unsafe extern "C" {
        fn SDL_InitSubSystem(flags: u32) -> c_int;
        fn SDL_QuitSubSystem(flags: u32);
        fn SDL_GetError() -> *const c_char;
        fn SDL_OpenAudioDevice(
            device: *const c_char,
            iscapture: c_int,
            desired: *const SdlAudioSpec,
            obtained: *mut SdlAudioSpec,
            allowed_changes: c_int,
        ) -> u32;
        fn SDL_CloseAudioDevice(dev: u32);
        fn SDL_PauseAudioDevice(dev: u32, pause_on: c_int);
        fn SDL_GetAudioDeviceStatus(dev: u32) -> c_int;
        fn SDL_GetNumAudioDevices(iscapture: c_int) -> c_int;
        fn SDL_GetCurrentAudioDriver() -> *const c_char;
        fn SDL_AddEventWatch(filter: EventFilter, userdata: *mut c_void);
        fn SDL_DelEventWatch(filter: EventFilter, userdata: *mut c_void);
    }

    fn sdl_error() -> String {
        // SAFETY: SDL_GetError always returns a valid C string.
        unsafe { CStr::from_ptr(SDL_GetError()) }
            .to_string_lossy()
            .into_owned()
    }

    unsafe extern "C" fn sdl_callback(user: *mut c_void, stream: *mut u8, len: c_int) {
        // SAFETY: `user` is the boxed callback kept alive until the device is closed.
        let cb = unsafe { &mut *(user as *mut MixCallback) };
        let shorts = len.max(0) as usize / 2;
        // SAFETY: SDL hands out a buffer of `len` bytes, aligned for the format.
        let buf = unsafe { std::slice::from_raw_parts_mut(stream as *mut i16, shorts) };
        cb(buf);
    }

    unsafe extern "C" fn handle_audio_device_event(
        user: *mut c_void,
        event: *mut SdlEvent,
    ) -> c_int {
        // SAFETY: SDL passes a valid event; `user` is the Arc from add_device_watch.
        let e = unsafe { &*event };
        if (e.kind == SDL_AUDIODEVICEADDED || e.kind == SDL_AUDIODEVICEREMOVED) && e.iscapture == 0
        {
            let changed = unsafe { &*(user as *const AtomicBool) };
            changed.store(true, Ordering::Relaxed);
        }
        0
    }

    /// SDL2 audio output, exactly as `CSound` drives it.
    #[derive(Default)]
    pub struct SdlBackend {
        device: u32,
        callback: Option<Box<MixCallback>>,
        watch: Option<*const AtomicBool>,
    }

    // SAFETY: the raw pointers are only handed to SDL, which is thread safe for these calls.
    unsafe impl Send for SdlBackend {}

    impl AudioBackend for SdlBackend {
        fn init(&mut self) -> Result<(), String> {
            if unsafe { SDL_InitSubSystem(SDL_INIT_AUDIO) } < 0 {
                Err(sdl_error())
            } else {
                Ok(())
            }
        }

        fn quit(&mut self) {
            unsafe { SDL_QuitSubSystem(SDL_INIT_AUDIO) };
        }

        fn add_device_watch(&mut self, changed: Arc<AtomicBool>) {
            let p = Arc::into_raw(changed);
            self.watch = Some(p);
            unsafe { SDL_AddEventWatch(Some(handle_audio_device_event), p as *mut c_void) };
        }

        fn remove_device_watch(&mut self) {
            if let Some(p) = self.watch.take() {
                unsafe {
                    SDL_DelEventWatch(Some(handle_audio_device_event), p as *mut c_void);
                    drop(Arc::from_raw(p));
                }
            }
        }

        fn open(
            &mut self,
            spec: &AudioSpec,
            allow_frequency_change: bool,
            callback: MixCallback,
        ) -> Result<i32, String> {
            assert!(self.device == 0, "Audio device already open");
            let mut boxed = Box::new(callback);
            let desired = SdlAudioSpec {
                freq: spec.freq,
                format: AUDIO_S16LSB,
                channels: 2,
                silence: 0,
                samples: spec.samples,
                padding: 0,
                size: 0,
                callback: Some(sdl_callback),
                userdata: &mut *boxed as *mut MixCallback as *mut c_void,
            };
            let mut obtained = SdlAudioSpec {
                userdata: std::ptr::null_mut(),
                callback: None,
                ..desired
            };
            let flags = if allow_frequency_change {
                SDL_AUDIO_ALLOW_FREQUENCY_CHANGE
            } else {
                0
            };
            let dev =
                unsafe { SDL_OpenAudioDevice(std::ptr::null(), 0, &desired, &mut obtained, flags) };
            if dev == 0 {
                return Err(sdl_error());
            }
            self.device = dev;
            self.callback = Some(boxed);
            Ok(obtained.freq)
        }

        fn close(&mut self) {
            if self.device == 0 {
                return;
            }
            unsafe { SDL_CloseAudioDevice(self.device) };
            self.device = 0;
            self.callback = None;
        }

        fn is_open(&self) -> bool {
            self.device != 0
        }

        fn pause(&mut self, paused: bool) {
            unsafe { SDL_PauseAudioDevice(self.device, paused as c_int) };
        }

        fn is_stopped(&self) -> bool {
            unsafe { SDL_GetAudioDeviceStatus(self.device) == SDL_AUDIO_STOPPED }
        }

        fn num_devices(&self) -> i32 {
            unsafe { SDL_GetNumAudioDevices(0) }
        }

        fn driver_name(&self) -> String {
            let p = unsafe { SDL_GetCurrentAudioDriver() };
            if p.is_null() {
                "(null)".to_string()
            } else {
                unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
            }
        }
    }

    impl Drop for SdlBackend {
        fn drop(&mut self) {
            self.close();
            self.remove_device_watch();
        }
    }
}
