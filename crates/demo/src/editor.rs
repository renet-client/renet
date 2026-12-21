//! `CDemoEditor` (demo slicing, `engine/shared/demo.cpp`) and `CDemoEdit`
//! (the slicing job, `engine/client/demoedit.cpp`).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use log::error;
use renet_snapshot::Snapshot;

use crate::clock::Clock;
use crate::player::{DemoPlayer, DemoPlayerListener, PlaybackInfo};
use crate::recorder::{DemoRecorder, MapSource, MessageFilter, StartParams, StopMode};
use crate::storage::DemoStorage;
use crate::{DEMO_VERSION_SHA256, SharedSnapshotDelta, storage_type};

/// `CDemoRecordingListener`
struct RecordingListener {
    recorder: Rc<RefCell<DemoRecorder>>,
    stop: Rc<RefCell<bool>>,
    start_tick: i32,
    end_tick: i32,
}

impl RecordingListener {
    fn in_range(&self, info: &PlaybackInfo) -> bool {
        let tick = info.info.current_tick;
        if self.end_tick != -1 && tick > self.end_tick {
            *self.stop.borrow_mut() = true;
            false
        } else {
            self.start_tick == -1 || tick >= self.start_tick
        }
    }
}

impl DemoPlayerListener for RecordingListener {
    fn on_demo_player_snapshot(&mut self, info: &PlaybackInfo, snap: &Snapshot) {
        if self.in_range(info) {
            self.recorder
                .borrow_mut()
                .record_snapshot(info.info.current_tick, snap);
        }
    }

    fn on_demo_player_message(&mut self, info: &PlaybackInfo, data: &[u8]) {
        if self.in_range(info) {
            self.recorder.borrow_mut().record_message(data);
        }
    }
}

/// `CDemoEditor`
pub struct DemoEditor {
    storage: Arc<dyn DemoStorage>,
    snapshot_delta: SharedSnapshotDelta,
    snapshot_delta_sixup: SharedSnapshotDelta,
    clock: Arc<dyn Clock>,
}

impl DemoEditor {
    /// `Init(pSnapshotDelta, pSnapshotDeltaSixup, pStorage)`; `clock` is
    /// handed to the player and the recorder (timestamp of the new demo).
    pub fn new(
        snapshot_delta: SharedSnapshotDelta,
        snapshot_delta_sixup: SharedSnapshotDelta,
        storage: Arc<dyn DemoStorage>,
        clock: Arc<dyn Clock>,
    ) -> Self {
        DemoEditor {
            storage,
            snapshot_delta,
            snapshot_delta_sixup,
            clock,
        }
    }

    /// `Slice(pDemo, pDst, StartTick, EndTick, pfnFilter, pUser)`: copies the
    /// ticks `start_tick..=end_tick` (-1: unbounded) of `demo` into `dst`.
    ///
    /// Like upstream, a demo whose map SHA256 cannot be determined makes this
    /// return with the player still open, which panics (`dbg_assert` in the
    /// `CDemoPlayer` destructor).
    pub fn slice(
        &self,
        demo: &str,
        dst: &str,
        start_tick: i32,
        end_tick: i32,
        filter: Option<MessageFilter>,
    ) -> bool {
        let mut player = DemoPlayer::new(
            self.snapshot_delta.clone(),
            self.snapshot_delta_sixup.clone(),
            self.clock.clone(),
        );
        if player
            .load(&*self.storage, demo, storage_type::ALL_OR_ABSOLUTE)
            .is_err()
        {
            return false;
        }

        let mut sha256 = player.map_info().sha256;
        if player.info().header.version < DEMO_VERSION_SHA256 && player.extract_map(&*self.storage)
        {
            sha256 = player.map_info().sha256;
        }
        let Some(sha256) = sha256 else {
            error!(target: "demo/slice", "Failed to start demo slicing because map SHA256 could not be determined.");
            return false;
        };

        let delta = if player.is_sixup() {
            self.snapshot_delta_sixup.clone()
        } else {
            self.snapshot_delta.clone()
        };
        let recorder = Rc::new(RefCell::new(DemoRecorder::new(
            delta,
            false,
            self.clock.clone(),
        )));
        let map_data = player.get_map_data();
        let map_info = player.map_info().clone();
        let header = player.info().header;
        let netversion = header.netversion_str();
        let type_ = header.type_str();
        let result = recorder.borrow_mut().start(
            self.storage.clone(),
            StartParams {
                filename: dst,
                netversion: &netversion,
                map_name: &map_info.name,
                sha256,
                map_crc: map_info.crc,
                type_: &type_,
                map_size: map_info.size,
                // pMapData == nullptr with MapFile == nullptr searches the storage
                map: match &map_data {
                    Some(d) => MapSource::Data(d),
                    None => MapSource::Search,
                },
                filter,
            },
        );
        if result.is_err() {
            player.stop("");
            return false;
        }

        let stop = Rc::new(RefCell::new(false));
        player.set_listener(Some(Box::new(RecordingListener {
            recorder: recorder.clone(),
            stop: stop.clone(),
            start_tick,
            end_tick,
        })));

        player.play();

        while player.is_playing() && !*stop.borrow() {
            player.update(false);
            if player.info().info.paused {
                break;
            }
        }

        // Copy timeline markers to sliced demo
        let info = player.info().info;
        for &m in &info.timeline_markers[..info.num_timeline_markers as usize] {
            if (start_tick == -1 || m >= start_tick) && (end_tick == -1 || m <= end_tick) {
                recorder.borrow_mut().add_demo_marker_at(m);
            }
        }

        player.stop("");
        player.set_listener(None);
        let _ = recorder.borrow_mut().stop(StopMode::KeepFile, "");
        true
    }
}

/// `CDemoEdit`: the job that slices `demo` into `dst` and removes `demo`
/// (a temporary file in the save storage) when that worked.
pub struct DemoEdit {
    editor: DemoEditor,
    storage: Arc<dyn DemoStorage>,
    demo: String,
    dst: String,
    start_tick: i32,
    end_tick: i32,
    success: bool,
}

impl DemoEdit {
    /// `CDemoEdit(pNetVersion, pSnapshotDelta, pSnapshotDeltaSixup, pStorage,
    /// pDemo, pDst, StartTick, EndTick)`: the deltas are copied, as upstream.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        snapshot_delta: &SharedSnapshotDelta,
        snapshot_delta_sixup: &SharedSnapshotDelta,
        storage: Arc<dyn DemoStorage>,
        clock: Arc<dyn Clock>,
        demo: &str,
        dst: &str,
        start_tick: i32,
        end_tick: i32,
    ) -> Self {
        let copy = |d: &SharedSnapshotDelta| {
            Arc::new(Mutex::new(
                d.lock().expect("snapshot delta poisoned").clone(),
            ))
        };
        DemoEdit {
            editor: DemoEditor::new(
                copy(snapshot_delta),
                copy(snapshot_delta_sixup),
                storage.clone(),
                clock,
            ),
            storage,
            demo: demo.to_owned(),
            dst: dst.to_owned(),
            start_tick,
            end_tick,
            success: false,
        }
    }

    /// `Run`
    pub fn run(&mut self) {
        // Slice the current demo
        self.success =
            self.editor
                .slice(&self.demo, &self.dst, self.start_tick, self.end_tick, None);
        // We remove the temporary demo file if slicing is successful
        if self.success {
            self.storage.remove_file(&self.demo, storage_type::SAVE);
        }
    }

    pub fn destination(&self) -> &str {
        &self.dst
    }
    pub fn success(&self) -> bool {
        self.success
    }
}
