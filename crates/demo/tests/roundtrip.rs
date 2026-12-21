//! Rust-only round trips; the differential tests against the C++ are in
//! `crates/parity/tests/demo.rs`.

use renet_demo::*;
use renet_snapshot::{Snapshot, SnapshotBuilder, SnapshotDelta, UuidResolver};
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

struct NoUuids;
impl UuidResolver for NoUuids {
    fn get_uuid(&self, _: i32) -> [u8; 16] {
        [0; 16]
    }
    fn lookup_uuid(&self, _: &[u8; 16]) -> i32 {
        -1
    }
}

fn snap(tick: i32) -> Snapshot {
    let mut b = SnapshotBuilder::new();
    b.init(false);
    b.new_item(1, 0, &[tick, tick * 2], &NoUuids);
    b.new_item(2, 3, &[7, 8, 9], &NoUuids);
    b.finish()
}

type Delivered = Rc<RefCell<Vec<(i32, Vec<u8>)>>>;

struct Collect(Delivered);
impl DemoPlayerListener for Collect {
    fn on_demo_player_snapshot(&mut self, info: &PlaybackInfo, snap: &Snapshot) {
        self.0
            .borrow_mut()
            .push((info.info.current_tick, snap.as_bytes().to_vec()));
    }
    fn on_demo_player_message(&mut self, _: &PlaybackInfo, _: &[u8]) {}
}

fn setup(
    name: &str,
) -> (
    Arc<DirStorage>,
    std::path::PathBuf,
    SharedSnapshotDelta,
    Arc<ManualClock>,
) {
    let dir = std::env::temp_dir().join(format!("renet-demo-rt-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("downloadedmaps")).unwrap();
    (
        Arc::new(DirStorage::new(&dir)),
        dir,
        Arc::new(Mutex::new(SnapshotDelta::new())),
        Arc::new(ManualClock::new(0, "2026-01-01_00-00-00")),
    )
}

fn record(
    storage: &Arc<DirStorage>,
    delta: &SharedSnapshotDelta,
    clock: &Arc<ManualClock>,
    name: &str,
) {
    let mut rec = DemoRecorder::new(delta.clone(), false, clock.clone());
    rec.start(
        storage.clone(),
        StartParams {
            filename: name,
            netversion: "0.6 626fce9a778df4d4",
            map_name: "dm1",
            sha256: [1; 32],
            map_crc: 5,
            type_: "client",
            map_size: 3,
            map: MapSource::Data(&[1, 2, 3]),
            filter: None,
        },
    )
    .unwrap();
    for t in 100..700 {
        rec.record_snapshot(t, &snap(t));
        rec.record_message(&[1, 2, 3]);
        if t == 200 {
            rec.add_demo_marker();
        }
    }
    assert_eq!(rec.length(), 11);
    rec.stop(StopMode::KeepFile, "").unwrap();
}

#[test]
fn record_and_play() {
    let (storage, _dir, delta, clock) = setup("play");
    record(&storage, &delta, &clock, "a.demo");
    let info = DemoPlayer::get_demo_info(&*storage, "a.demo", storage_type::SAVE).unwrap();
    assert_eq!(info.header.version, 6);
    assert_eq!(info.header.length_value(), 11);
    assert_eq!(info.map_info.sha256, Some([1; 32]));
    assert_eq!(info.timeline_markers.num(), 1);

    let got = Rc::new(RefCell::new(Vec::new()));
    let mut p = DemoPlayer::new(delta.clone(), delta.clone(), clock.clone());
    p.set_listener(Some(Box::new(Collect(got.clone()))));
    p.load(&*storage, "a.demo", storage_type::SAVE).unwrap();
    assert_eq!(
        (p.info().info.first_tick, p.info().info.last_tick),
        (100, 699)
    );
    assert_eq!(p.key_frames().len(), 3);
    assert_eq!(p.get_map_data(), Some(vec![1, 2, 3]));
    assert_eq!(p.get_demo_name(), "a");
    p.play();
    clock.set(1_000_000_000);
    p.update(true);
    assert_eq!(p.info().info.current_tick, 151);
    assert!(p.set_pos(500));
    assert_eq!(p.info().next_tick, 500);
    p.update(false);
    assert!(p.info().info.paused);
    let got = got.borrow();
    // after a seek the key frame's snapshot is delivered while the current
    // tick is still -1 (as upstream)
    for (tick, bytes) in got.iter().filter(|(t, _)| *t >= 0) {
        assert_eq!(bytes, snap(*tick).as_bytes(), "tick {tick}");
    }
    p.stop("");
}

#[test]
fn slice_job_removes_source() {
    let (storage, dir, delta, clock) = setup("slice");
    record(&storage, &delta, &clock, "tmp.demo");
    let mut job = DemoEdit::new(
        &delta,
        &delta,
        storage.clone(),
        clock.clone(),
        "tmp.demo",
        "cut.demo",
        150,
        400,
    );
    job.run();
    assert!(job.success());
    assert!(!dir.join("tmp.demo").exists());
    let info = DemoPlayer::get_demo_info(&*storage, "cut.demo", storage_type::SAVE).unwrap();
    assert_eq!(info.header.length_value(), 5);
    assert_eq!(info.timeline_markers.num(), 1);
}

#[test]
fn ghost_roundtrip() {
    let (storage, _dir, _, _) = setup("ghost");
    let mut rec = GhostRecorder::new(storage.clone());
    assert!(rec.start("g.gho", "dm1", &[2; 32], "me"));
    let items: Vec<Vec<u8>> = (0..120u32)
        .map(|i| [i, i * 3, 7].iter().flat_map(|w| w.to_ne_bytes()).collect())
        .collect();
    for it in &items {
        rec.write_data(1, it);
    }
    rec.stop(120, 2400);
    let mut l = GhostLoader::new(storage);
    assert!(l.load("g.gho", "dm1", &[2; 32], 0));
    assert_eq!(l.info().num_ticks, 120);
    for it in &items {
        assert_eq!(l.read_next_type(), Some(1));
        let mut out = vec![0; 12];
        assert!(l.read_data(1, &mut out));
        assert_eq!(&out, it);
    }
    assert_eq!(l.read_next_type(), None);
}
