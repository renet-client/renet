//! Demo recording/playback, replays, race recording and slicing as the
//! client drives them (`DemoRecorder_*`, `DemoPlayer_Play`,
//! `OnDemoPlayerSnapshot`, `OnDemoPlayerMessage`, `UpdateDemoIntraTimers`,
//! `RaceRecord_*`, `SaveReplay`, `DemoSlice*`), plus the adapters that hand
//! the engine storage, clock and UUID manager to the demo crate.
//!
//! The demo player calls its listener while it advances; the listener here
//! queues the events (with the playback info of that moment) and the
//! client processes them right after the player call returns, in order.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use renet_console::OUTPUT_LEVEL_STANDARD;
use renet_demo::{
    DemoFile, DemoPlayerListener, DemoStorage, MapSource, PlaybackInfo, StartParams, StopMode,
};
use renet_engine::storage::{IOFLAG_READ, IOFLAG_WRITE, Storage, TYPE_SAVE};
use renet_protocol::uuid::{Uuid, global_uuid_manager};
use renet_shared::packer::Unpacker;
use renet_snapshot::{Snapshot, UuidResolver};

use crate::client::*;
use crate::interfaces::GameClient;
use crate::logger as log;
use crate::util::fs_filename;

/// `IVideo::Current()` as the client's demo player sees it (`UseVideo`).
pub(crate) struct VideoGlue {
    /// `cl_video_pausewithdemo`, kept current by the client.
    pub pause_with_demo: Arc<std::sync::atomic::AtomicBool>,
}

impl renet_demo::VideoControl for VideoGlue {
    fn is_current(&self) -> bool {
        renet_video::is_current()
    }
    fn time(&self) -> i64 {
        renet_video::current_time().unwrap_or(0)
    }
    fn pause_with_demo(&self, pause: bool) {
        if self
            .pause_with_demo
            .load(std::sync::atomic::Ordering::Relaxed)
        {
            renet_video::with_current(|v| v.pause(pause));
        }
    }
    fn stop(&self) {
        renet_video::stop();
    }
}

/// `time_get()` / `set_new_tick()` / `str_timestamp()` for the demo crate.
#[derive(Clone, Copy, Debug, Default)]
pub struct EngineClock;

impl renet_demo::Clock for EngineClock {
    fn time_get(&self) -> i64 {
        renet_net::time::time_get()
    }
    fn set_new_tick(&self) {
        renet_net::time::set_new_tick();
    }
}

/// The engine [`Storage`] as the demo crate's [`DemoStorage`].
#[derive(Debug)]
pub struct DemoStorageAdapter(pub Arc<Storage>);

impl DemoStorage for DemoStorageAdapter {
    fn open_read(&self, filename: &str, storage_type: i32) -> Option<Box<dyn DemoFile>> {
        self.0
            .open_file(filename, IOFLAG_READ, storage_type)
            .map(|(f, _)| Box::new(f) as Box<dyn DemoFile>)
    }
    fn open_write(&self, filename: &str, storage_type: i32) -> Option<Box<dyn DemoFile>> {
        self.0
            .open_file(filename, IOFLAG_WRITE, storage_type)
            .map(|(f, _)| Box::new(f) as Box<dyn DemoFile>)
    }
    fn find_file(&self, filename: &str, path: &str, storage_type: i32) -> Option<String> {
        self.0.find_file(filename, path, storage_type)
    }
    fn remove_file(&self, filename: &str, storage_type: i32) -> bool {
        self.0.remove_file(filename, storage_type)
    }
    fn rename_file(&self, old: &str, new: &str, storage_type: i32) -> bool {
        self.0.rename_file(old, new, storage_type)
    }
}

/// `g_UuidManager` for the snapshot crate.
#[derive(Clone, Copy, Debug, Default)]
pub struct GlobalUuids;

impl UuidResolver for GlobalUuids {
    fn get_uuid(&self, id: i32) -> renet_snapshot::Uuid {
        global_uuid_manager().get_uuid(id).0
    }
    fn lookup_uuid(&self, uuid: &renet_snapshot::Uuid) -> i32 {
        global_uuid_manager().lookup_uuid(Uuid(*uuid))
    }
}

/// Something the demo player reported while it advanced.
#[derive(Clone, Debug)]
pub(crate) enum DemoEvent {
    Snapshot(PlaybackInfo, Snapshot),
    Message(Vec<u8>),
    IntraTimes(PlaybackInfo),
}

struct QueueListener(Rc<RefCell<VecDeque<DemoEvent>>>);

impl DemoPlayerListener for QueueListener {
    fn on_demo_player_snapshot(&mut self, info: &PlaybackInfo, snap: &Snapshot) {
        self.0
            .borrow_mut()
            .push_back(DemoEvent::Snapshot(*info, snap.clone()));
    }
    fn on_demo_player_message(&mut self, _info: &PlaybackInfo, data: &[u8]) {
        self.0
            .borrow_mut()
            .push_back(DemoEvent::Message(data.to_vec()));
    }
}

impl Client {
    /// Handles what the demo player reported during its last call.
    pub fn process_demo_events(&mut self, gc: &mut dyn GameClient) {
        loop {
            let Some(ev) = self.demo_events.borrow_mut().pop_front() else {
                break;
            };
            match ev {
                DemoEvent::Snapshot(info, snap) => self.on_demo_player_snapshot(gc, &info, &snap),
                DemoEvent::Message(data) => self.on_demo_player_message(gc, &data),
                DemoEvent::IntraTimes(info) => self.update_demo_intra_timers(&info),
            }
        }
    }

    /// `OnDemoPlayerSnapshot(pData, Size)`.
    fn on_demo_player_snapshot(
        &mut self,
        gc: &mut dyn GameClient,
        info: &PlaybackInfo,
        snap: &Snapshot,
    ) {
        // update ticks, they could have changed
        self.cur_game_tick[0] = info.info.current_tick;
        self.prev_game_tick[0] = info.previous_tick;

        // create a verified and unpacked snapshot
        // (`TranslateSnap` may invalidate items of the 0.7 snapshot)
        let mut snap = snap.clone();
        let alt = if self.is_sixup() {
            match gc.translate_snap(self, &mut snap, CONN_MAIN, false) {
                Ok(a) => a,
                Err(e) => {
                    log::debug_msg("sixup", &format!("failed to translate snapshot. error={e}"));
                    return;
                }
            }
        } else {
            match self.unpack_and_validate_snapshot(&snap) {
                Ok(a) => a,
                Err(e) => {
                    log::debug_msg(
                        "client",
                        &format!("unpack snapshot and validate failed. error={e}"),
                    );
                    return;
                }
            }
        };

        // handle snapshots after validation
        self.snapshots[0].swap(SNAP_PREV, SNAP_CURRENT);
        if let Some(SnapRef::Demo(i)) = self.snapshots[0][SNAP_CURRENT] {
            self.demorec_holders[i].snap = snap;
            self.demorec_holders[i].alt_snap = Some(alt);
        }
        gc.on_new_snapshot(self, false);
    }

    /// `OnDemoPlayerMessage(pData, Size)`.
    fn on_demo_player_message(&mut self, gc: &mut dyn GameClient, data: &[u8]) {
        let mut unpacker = Unpacker::new(data);
        // unpack msgid and system flag
        let (msg, sys) = match renet_protocol::ex::unpack_message_id(&mut unpacker) {
            renet_protocol::ex::UnpackMessageId::Error => return,
            renet_protocol::ex::UnpackMessageId::Ok { id, sys } => (id, sys),
            renet_protocol::ex::UnpackMessageId::Answer { id, sys, .. } => (id, sys),
        };
        if !sys {
            gc.on_message(self, msg, &mut unpacker, CONN_MAIN, false);
        }
    }

    /// `UpdateDemoIntraTimers()`.
    fn update_demo_intra_timers(&mut self, info: &PlaybackInfo) {
        self.cur_game_tick[0] = info.info.current_tick;
        self.prev_game_tick[0] = info.previous_tick;
        self.game_intra_tick[0] = info.intra_tick;
        self.game_tick_time[0] = info.tick_time;
        self.game_intra_tick_since_prev[0] = info.intra_tick_since_prev;
    }

    /// `DemoPlayer_Render(pFilename, StorageType, pVideoName, SpeedIndex,
    /// StartPaused)`.
    pub fn demo_player_render(
        &mut self,
        gc: &mut dyn GameClient,
        filename: &str,
        storage_type: i32,
        video_name: &str,
        speed_index: i32,
        start_paused: bool,
    ) -> Result<(), String> {
        self.demo_player_play(gc, filename, storage_type)?;
        self.start_video(gc, video_name, false);
        self.demo_player.set_speed_index(speed_index);
        if start_paused {
            self.demo_player.pause();
        }
        Ok(())
    }

    /// `StartVideo(pFilename, WithTimestamp)`.
    pub fn start_video(&mut self, gc: &mut dyn GameClient, filename: &str, with_timestamp: bool) {
        let _ = gc;
        if self.state() != ClientState::DemoPlayback {
            crate::logger::error(
                "videorecorder",
                "Video can only be recorded in demo player.",
            );
            return;
        }
        if renet_video::is_current() {
            crate::logger::error("videorecorder", "Already recording.");
            return;
        }
        let name = if with_timestamp {
            format!("videos/{filename}_{}.mp4", crate::util::str_timestamp())
        } else {
            format!("videos/{filename}.mp4")
        };

        // wait for idle, so there is no data race
        self.graphics.wait_for_idle();
        // pause the sound device while creating the video instance
        self.sound.pause_audio_device();
        let opened = self.storage.open_file(
            &name,
            renet_engine::storage::IOFLAG_WRITE,
            renet_engine::storage::TYPE_SAVE,
        );
        self.sound.unpause_audio_device();
        let started = match opened {
            Some((file, whole_path)) => {
                drop(file);
                let config = &self.console.config;
                renet_video::start(renet_video::Params {
                    path: whole_path,
                    width: self.graphics.screen_width(),
                    height: self.graphics.screen_height(),
                    local_start_time: self.local_start_time,
                    fps: config.cl_video_recorder_fps,
                    has_audio: self.sound.is_sound_enabled() && config.cl_video_sound_enable != 0,
                    mixing_rate: self.sound.mixing_rate(),
                    preset: config.cl_video_preset,
                    crf: config.cl_video_crf,
                    time_get: renet_net::time::time_get,
                    time_freq: renet_net::time::time_freq(),
                })
            }
            None => {
                crate::logger::error(
                    "videorecorder",
                    &format!(
                        "Could not open file '{}'",
                        self.storage
                            .get_complete_path(renet_engine::storage::TYPE_SAVE, &name)
                    ),
                );
                false
            }
        };
        if !started {
            crate::logger::error(
                "videorecorder",
                &format!("Failed to start recording to '{name}'"),
            );
            self.demo_player
                .stop("Failed to start video recording. See local console for details.");
            return;
        }
        if self.demo_player.info().info.paused {
            renet_video::with_current(|v| v.pause(true));
        }
        self.sync_video_state();
        crate::logger::info("videorecorder", &format!("Recording to '{name}'"));
    }

    /// What the original reads from `IVideo::Current()` and `g_Config` on
    /// its own: the sound callback's silence while recording and
    /// `cl_video_pausewithdemo` for the demo player.
    pub(crate) fn sync_video_state(&mut self) {
        let config = &self.console.config;
        self.video_pause_with_demo.store(
            config.cl_video_pausewithdemo != 0,
            std::sync::atomic::Ordering::Relaxed,
        );
        let capture = renet_video::is_current() && config.cl_video_sound_enable != 0;
        self.sound.set_video_capture(capture);
    }

    /// `DemoPlayer_Play(pFilename, StorageType)`: `Err` with the message on
    /// failure.
    pub fn demo_player_play(
        &mut self,
        gc: &mut dyn GameClient,
        filename: &str,
        storage_type: i32,
    ) -> Result<(), String> {
        // Don't disconnect unless the file exists (only for play command)
        if !self.storage.file_exists(filename, storage_type) {
            return Err("No demo with this filename exists".to_owned());
        }

        self.disconnect(gc);
        self.net[CONN_MAIN].reset_error_string();

        self.set_state(gc, ClientState::Loading);
        self.set_loading_state_detail(LoadingStateDetail::LoadingDemo);

        // try to start playback
        self.demo_player
            .set_listener(Some(Box::new(QueueListener(self.demo_events.clone()))));
        if let Err(e) = self
            .demo_player
            .load(&*self.demo_storage, filename, storage_type)
        {
            self.disconnect_with_reason(gc, Some(&e));
            return Err(e);
        }
        // CDemoPlayer::Load resets the slice markers
        self.console.config.cl_demo_slice_begin = -1;
        self.console.config.cl_demo_slice_end = -1;

        self.sixup = self.demo_player.is_sixup();

        // load map
        let map_info = self.demo_player.map_info().clone();
        if let Some(err) = self.load_map_search(
            gc,
            &map_info.name,
            map_info.sha256.as_ref(),
            map_info.crc as i32,
        ) {
            if !self.demo_player.extract_map(&*self.demo_storage) {
                self.disconnect_with_reason(gc, Some(&err));
                return Err(err);
            }
            if let Some(err) = self.load_map_search(
                gc,
                &map_info.name,
                map_info.sha256.as_ref(),
                map_info.crc as i32,
            ) {
                self.disconnect_with_reason(gc, Some(&err));
                return Err(err);
            }
        }

        // setup current server info
        self.current_server_info = Default::default();
        self.current_server_info.map = map_info.name.clone();
        self.current_server_info.map_crc = map_info.crc as i32;
        self.current_server_info.map_size = map_info.size as i32;

        // enter demo playback state
        self.set_state(gc, ClientState::DemoPlayback);

        gc.on_connected(self);

        // setup buffers
        for t in 0..NUM_SNAPSHOT_TYPES {
            self.snapshots[0][t] = Some(SnapRef::Demo(t));
            let h = &mut self.demorec_holders[t];
            h.snap = Snapshot::empty();
            h.alt_snap = Some(Snapshot::empty());
            h.tick = -1;
        }

        self.demo_player.play();
        self.process_demo_events(gc);
        gc.on_enter_game(self);
        Ok(())
    }

    /// `DemoRecorder_Start(pFilename, WithTimestamp, Recorder)`.
    pub fn demo_recorder_start(&mut self, filename: &str, with_timestamp: bool, recorder: usize) {
        assert!(
            self.state() == ClientState::Online,
            "Client must be online to record demo"
        );
        let name = if with_timestamp {
            format!("demos/{filename}_{}.demo", crate::util::str_timestamp())
        } else {
            format!("demos/{filename}.demo")
        };
        self.start_recorder(recorder, &name);
    }

    fn start_recorder(&mut self, recorder: usize, filename: &str) {
        let netversion = if self.is_sixup() {
            renet_protocol::version::GAME_NETVERSION7
        } else {
            renet_protocol::version::GAME_NETVERSION
        };
        let map_name = self.map.base_name().to_owned();
        let sha256 = self.map.sha256();
        let crc = self.map.crc();
        let size = self.map.size() as u32;
        let mut file = self.map.file().and_then(|f| f.try_clone().ok());
        let storage: Arc<dyn DemoStorage> = self.demo_storage.clone();
        let source = match file.as_mut() {
            Some(f) => MapSource::File(f),
            None => MapSource::Search,
        };
        let params = StartParams {
            filename,
            netversion,
            map_name: &map_name,
            sha256,
            map_crc: crc,
            type_: "client",
            map_size: size,
            map: source,
            filter: None,
        };
        let recorders = if self.sixup {
            &mut self.demo_recorders_sixup
        } else {
            &mut self.demo_recorders
        };
        if let Err(e) = recorders[recorder].start(storage, params) {
            log::error("demo_recorder", &e.to_string());
        }
    }

    /// `DemoRecorder_Stop(Recorder)`.
    pub fn demo_recorder_stop(&mut self, recorder: usize) {
        let r = self.demo_recorder(recorder);
        if recorder == RECORDER_AUTO && r.is_recording() && r.has_markers() {
            let target = format!("demos/auto/marked/{}", fs_filename(r.current_filename()));
            let _ = self
                .demo_recorder_mut(recorder)
                .stop(StopMode::KeepFile, &target);
        } else if recorder == RECORDER_REPLAYS {
            let _ = self
                .demo_recorder_mut(recorder)
                .stop(StopMode::RemoveFile, "");
        } else {
            let _ = self
                .demo_recorder_mut(recorder)
                .stop(StopMode::KeepFile, "");
        }
    }

    /// `DemoRecorder(Recorder)->Stop(KEEP_FILE)`.
    pub fn demo_recorder_stop_keep(&mut self, recorder: usize) {
        let _ = self
            .demo_recorder_mut(recorder)
            .stop(StopMode::KeepFile, "");
    }

    /// `DemoRecorder_HandleAutoStart()`.
    pub fn demo_recorder_handle_auto_start(&mut self) {
        if self.state() != ClientState::Online {
            return;
        }
        if self.config().cl_auto_demo_record != 0 {
            self.demo_recorder_stop_keep(RECORDER_AUTO);
            let name = format!("auto/{}", self.map.base_name());
            self.demo_recorder_start(&name, true, RECORDER_AUTO);
            if self.config().cl_auto_demo_max != 0 {
                // clean up auto recorded demos
                crate::run::file_collection_cleanup(
                    &self.storage,
                    "demos/auto",
                    "",
                    ".demo",
                    self.config().cl_auto_demo_max,
                );
            }
        }
        self.demo_recorder_update_replay_recorder();
    }

    /// `DemoRecorder_UpdateReplayRecorder()`.
    pub fn demo_recorder_update_replay_recorder(&mut self) {
        if self.config().cl_replays == 0 && self.demo_recorder(RECORDER_REPLAYS).is_recording() {
            let _ = self
                .demo_recorder_mut(RECORDER_REPLAYS)
                .stop(StopMode::RemoveFile, "");
        }
        if self.config().cl_replays != 0 && !self.demo_recorder(RECORDER_REPLAYS).is_recording() {
            let name = format!("replays/replay_tmp_{}", self.map.base_name());
            self.demo_recorder_start(&name, true, RECORDER_REPLAYS);
        }
    }

    /// `DemoRecorder_AddDemoMarker(Recorder)`.
    pub fn demo_recorder_add_demo_marker(&mut self, recorder: usize) {
        let r = self.demo_recorder_mut(recorder);
        if r.is_recording() {
            r.add_demo_marker();
        }
    }

    /// `RaceRecord_Start(pFilename)`.
    pub fn race_record_start(&mut self, filename: &str) {
        assert!(
            self.state() == ClientState::Online,
            "Client must be online to record demo"
        );
        self.start_recorder(RECORDER_RACE, filename);
    }

    /// `RaceRecord_Stop()`.
    pub fn race_record_stop(&mut self) {
        if self.demo_recorder(RECORDER_RACE).is_recording() {
            self.demo_recorder_stop_keep(RECORDER_RACE);
        }
    }

    /// `RaceRecord_IsRecording()`.
    pub fn race_record_is_recording(&self) -> bool {
        self.demo_recorder(RECORDER_RACE).is_recording()
    }

    /// `DemoSliceBegin()`.
    pub fn demo_slice_begin(&mut self) {
        self.console.config.cl_demo_slice_begin = self.demo_player.info().info.current_tick;
    }

    /// `DemoSliceEnd()`.
    pub fn demo_slice_end(&mut self) {
        self.console.config.cl_demo_slice_end = self.demo_player.info().info.current_tick;
    }

    /// `DemoSlice(pDstPath, pfnFilter, pUser)`.
    pub fn demo_slice(&mut self, dst_path: &str, filter: Option<renet_demo::MessageFilter>) {
        if self.demo_player.is_playing() {
            let editor = renet_demo::DemoEditor::new(
                self.snapshot_delta.clone(),
                self.snapshot_delta_sixup.clone(),
                self.demo_storage.clone(),
                Arc::new(EngineClock),
            );
            let (b, e) = (
                self.config().cl_demo_slice_begin,
                self.config().cl_demo_slice_end,
            );
            editor.slice(self.demo_player.filename(), dst_path, b, e, filter);
        }
    }

    /// `SaveReplay(Length, pFilename)`.
    pub fn save_replay(&mut self, gc: &mut dyn GameClient, length: i32, filename: &str) {
        if self.config().cl_replays == 0 {
            self.print(
                OUTPUT_LEVEL_STANDARD,
                "replay",
                "Feature is disabled. Please enable it via configuration.",
            );
            gc.echo(self, "Replay feature is disabled!");
            return;
        }

        if !self.demo_recorder(RECORDER_REPLAYS).is_recording() {
            self.print(
                OUTPUT_LEVEL_STANDARD,
                "replay",
                "ERROR: demorecorder isn't recording. Try to rejoin to fix that.",
            );
        } else if self.demo_recorder(RECORDER_REPLAYS).length() < 1 {
            self.print(
                OUTPUT_LEVEL_STANDARD,
                "replay",
                "ERROR: demorecorder isn't recording for at least 1 second.",
            );
        } else {
            let dst = if filename.is_empty() {
                format!(
                    "demos/replays/{}_{}_(replay).demo",
                    self.map.base_name(),
                    crate::util::str_timestamp()
                )
            } else {
                let dst = format!("demos/replays/{filename}.demo");
                if self
                    .storage
                    .open_file(&dst, IOFLAG_WRITE, TYPE_SAVE)
                    .is_none()
                {
                    self.print(
                        OUTPUT_LEVEL_STANDARD,
                        "replay",
                        "ERROR: invalid filename. Try a different one!",
                    );
                    return;
                }
                self.storage.remove_file(&dst, TYPE_SAVE);
                dst
            };

            // Stop the recorder to correctly slice the demo after
            self.demo_recorder_stop_keep(RECORDER_REPLAYS);

            // Slice the demo to get only the last cl_replay_length seconds
            let src = self
                .demo_recorder(RECORDER_REPLAYS)
                .current_filename()
                .to_owned();
            let end_tick = self.game_tick(self.cl_dummy());
            let start_tick = end_tick - length * self.game_tick_speed();

            self.print(OUTPUT_LEVEL_STANDARD, "replay", "Saving replay...");

            // Create a job to do this slicing in background because it can be
            // a bit long depending on the file size
            let edit = Arc::new(Mutex::new(renet_demo::DemoEdit::new(
                &self.snapshot_delta,
                &self.snapshot_delta_sixup,
                self.demo_storage.clone(),
                Arc::new(EngineClock),
                &src,
                &dst,
                start_tick,
                end_tick,
            )));
            let e = edit.clone();
            let job = renet_engine::jobs::FnJob::new(move || {
                e.lock().unwrap_or_else(|p| p.into_inner()).run();
            });
            self.jobs.add(job.clone());
            self.edit_jobs.push_back(EditJob { job, edit });

            // And we restart the recorder
            self.demo_recorder_update_replay_recorder();
        }
    }
}
