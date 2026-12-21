//! `CMapSounds` on a real map: the embedded sound loads, the sound layer's
//! sources are queued, and rendering starts them with the map's shape,
//! falloff and position (parallax and group offset applied).
#![cfg(renet_opusfile)]

use renet_map::layers::Layers;
use renet_map::map::Map;
use renet_sound::components::{
    EnvelopeEval, GameSounds, GameSoundsConfig, MapSounds, MapSoundsFrame,
};
use renet_sound::{NullBackend, Sound};

struct NoEnv;
impl EnvelopeEval for NoEnv {
    fn update(&mut self) {}
    fn eval(&mut self, _t: i32, _env: i32, _r: &mut [f32; 4], _c: usize) {}
}

#[test]
fn sunny_side_up_sources() {
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../build/ddnet-resources/data/maps/Sunny Side Up.map");
    let mut map = Map::load(path.to_str().unwrap()).unwrap();
    let layers = Layers::new(&mut map, false, true);
    let mut sound = Sound::new(Box::new(NullBackend), None);
    sound.init_headless(48000, 2048, 100);
    let sounds = GameSounds::new();
    let cfg = GameSoundsConfig::default();
    let mut ms = MapSounds::new();
    assert!(!ms.on_map_load(&sound, &mut map, &layers));
    assert_eq!(ms.sample_ids().len(), 1);
    assert!(ms.sample_ids()[0] >= 0);
    assert!(ms.num_sources() > 0, "the map has a sound layer");
    let frame = MapSoundsFrame {
        online_or_demo: true,
        demo_paused: false,
        game_ticks: Some((100, 101, 0)),
        game_tick_speed: 50,
        intra_game_tick: 0.5,
        snd_enable: true,
        snd_game: true,
        gfx_high_detail: true,
        camera_center: [0.0, 0.0],
    };
    ms.on_render(&sound, &sounds, &cfg, &frame, &mut NoEnv);
    let playing = sound.voices().iter().filter(|v| v.sample.is_some()).count();
    eprintln!(
        "Sunny Side Up: {} sources queued, {playing} voices started",
        ms.num_sources()
    );
    assert!(playing > 0);
    ms.stop_all(&sound);
    assert_eq!(
        sound.voices().iter().filter(|v| v.sample.is_some()).count(),
        0
    );
    ms.clear(&sound);
    assert!(sound.sample(0).is_some_and(|s| !s.is_loaded()));
}
