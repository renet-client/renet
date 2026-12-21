//! End-to-end through SDL2 when the crate was built with it: SDL's "disk"
//! audio driver writes the device stream to a file; a played sound must
//! reach it and its voice must end while the device runs.
#![cfg(all(renet_sdl2, renet_wavpack))]

use renet_sound::{Sound, SoundConfig, SoundStorage, default_backend};
use std::sync::Arc;

struct Dir(std::path::PathBuf);
impl SoundStorage for Dir {
    fn read_file(&self, name: &str, _ty: i32) -> Option<Vec<u8>> {
        std::fs::read(self.0.join(name)).ok()
    }
}

#[test]
fn disk_driver_receives_the_mix() {
    let out = std::env::temp_dir().join(format!("renet-sound-sdl-{}.raw", std::process::id()));
    // SAFETY: set before SDL starts, no other thread reads the environment here.
    unsafe {
        std::env::set_var("SDL_AUDIODRIVER", "disk");
        std::env::set_var("SDL_DISKAUDIOFILE", &out);
        std::env::set_var("SDL_DISKAUDIODELAY", "1");
    }
    let data = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/ddnet-resources/data");
    let mut s = Sound::new(default_backend(), Some(Arc::new(Dir(data))));
    let cfg = SoundConfig {
        snd_volume: 100,
        ..SoundConfig::default()
    };
    assert_eq!(s.init(&cfg, true), 0);
    assert!(s.is_sound_enabled());
    assert_eq!(s.mixing_rate(), 48000);
    let id = s.load_wv("audio/sfx_skid-01.wv", -1);
    assert!(id >= 0);
    s.set_channel(0, 1.0, 0.0);
    let v = s.play(0, id, 0, 1.0);
    assert!(v.is_valid());
    for _ in 0..100 {
        s.update(&cfg, true);
        if !s.is_playing(id) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert!(!s.is_playing(id), "voice should end while the device plays");
    s.shutdown();
    let raw = std::fs::read(&out).unwrap();
    let _ = std::fs::remove_file(&out);
    let shorts: Vec<i16> = raw
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();
    assert!(shorts.iter().any(|&x| x != 0), "device stream is silent");
    eprintln!(
        "SDL disk driver got {} frames, {} non-zero samples",
        shorts.len() / 2,
        shorts.iter().filter(|&&x| x != 0).count()
    );
}
