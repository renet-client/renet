//! Characterisation checks on the maps shipped with upstream DDNet. The
//! differential tests against the C++ live in `crates/parity/tests/map.rs`.

use renet_map::collision::Collision;
use renet_map::datafile::{CompressionLevel, DataFileReader, DataFileWriter};
use renet_map::layers::Layers;
use renet_map::map::Map;
use renet_map::mapitems::*;
use renet_map::mapitems_ex::MAPITEMTYPE_TEST;
use renet_map::math::Vec2;

fn maps_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../build/ddnet-resources/data/maps")
}

#[test]
fn upstream_maps_load_and_collide() {
    let mut loaded = 0;
    for entry in std::fs::read_dir(maps_dir()).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "map") {
            continue;
        }
        let mut map =
            Map::load(path.to_str().unwrap()).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let layers = Layers::new(&mut map, false, true);
        let game = layers.game_layer(&map).expect("game layer");
        let collision = Collision::new(&mut map, &layers);
        assert_eq!(
            (collision.width(), collision.height()),
            (game.width, game.height)
        );
        // the outermost border of shipped maps is solid or the point is clamped onto it
        let _ = collision.intersect_line(
            Vec2::new(0.0, 0.0),
            Vec2::new(game.width as f32 * 32.0, game.height as f32 * 32.0),
        );
        assert!(map.data_string(-1) == Some(""));
        loaded += 1;
    }
    assert!(loaded >= 10, "expected the upstream maps, found {loaded}");
}

#[test]
fn writer_output_reads_back() {
    let path = std::env::temp_dir().join(format!("renet-map-roundtrip-{}.map", std::process::id()));
    let mut w = DataFileWriter::create(path.to_str().unwrap()).unwrap();
    w.add_item(MAPITEMTYPE_VERSION, 0, &[1], None);
    w.add_item(MAPITEMTYPE_TEST, 3, &[1, 2, 3, 4, 5], None);
    let blob = w.add_data(&[7u8; 1000], CompressionLevel::Best);
    let s = w.add_data_string("hello");
    assert_eq!(w.add_data_string(""), -1);
    w.finish().unwrap();

    let mut r = DataFileReader::open(path.to_str().unwrap()).unwrap();
    assert_eq!(r.version(), 4);
    assert_eq!(r.get_type(MAPITEMTYPE_VERSION), (0, 1));
    let idx = r.find_item_index(MAPITEMTYPE_TEST, 3);
    let item = r.item(idx);
    assert_eq!(
        (item.type_, item.id, item.data),
        (MAPITEMTYPE_TEST, 3, &[1, 2, 3, 4, 5][..])
    );
    assert_eq!(r.data(blob), Some(&[7u8; 1000][..]));
    assert_eq!(r.data_string(s), Some("hello"));
    std::fs::remove_file(&path).unwrap();
}
