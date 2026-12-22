//! The per-frame work and the main loop: `PumpNetwork`, `Update`, `Render`,
//! `RenderDebug`, `RenderGraphs`, `Run`, `InitInterfaces`, plus small
//! helpers (`CFileCollection`, the server browser host).

use std::sync::Arc;
use std::time::Duration;

use renet_console::{
    CFGFLAG_CLIENT, Config, OUTPUT_LEVEL_ADDINFO, OUTPUT_LEVEL_DEBUG, OUTPUT_LEVEL_STANDARD,
};
use renet_engine::favorites::Favorites;
use renet_engine::http::{Http, HttpConfig, HttpState};
use renet_engine::serverbrowser::{BrowserHost, PingCache, ServerBrowser, ServerBrowserHttp};
use renet_engine::storage::{Storage, TYPE_SAVE};
use renet_net::NetClient;
use renet_net::network::{NET_SECURITY_TOKEN_UNKNOWN, NETSTATE_OFFLINE, NETSTATE_ONLINE, NetChunk};
use renet_net::time::{set_new_tick, time_freq, time_get};
use renet_protocol::ex::NETMSG_PINGEX;
use renet_protocol::message::MsgPacker;
use renet_protocol::system::MSGFLAG_FLUSH;
use renet_protocol::uuid::random_uuid;

use crate::client::*;
use crate::interfaces::GameClient;
use crate::logger as log;

/// The pieces of the client the server browser uses (`CServerBrowser`'s
/// kernel interfaces).
pub(crate) struct BrowserHostImpl<'a> {
    pub browser: std::rc::Rc<std::cell::RefCell<ServerBrowser>>,
    console: &'a mut renet_console::Console,
    net: &'a mut NetClient,
    favorites: std::cell::Ref<'a, Favorites>,
    friends: std::cell::Ref<'a, renet_engine::friends::Friends>,
}

impl<'a> BrowserHostImpl<'a> {
    pub fn new(c: &'a mut Client) -> Self {
        BrowserHostImpl {
            browser: c.server_browser.clone(),
            console: &mut c.console,
            net: &mut c.net[CONN_CONTACT],
            favorites: c.favorites.borrow(),
            friends: c.friends.borrow(),
        }
    }
}

impl BrowserHost for BrowserHostImpl<'_> {
    fn config(&self) -> &Config {
        &self.console.config
    }
    fn config_mut(&mut self) -> &mut Config {
        &mut self.console.config
    }
    fn net_type(&self) -> u32 {
        self.net.net_type()
    }
    fn send(&mut self, chunk: &NetChunk) {
        self.net.send(chunk);
    }
    fn favorites(&self) -> &Favorites {
        &self.favorites
    }
    fn friend_state(&self, name: &str, clan: &str) -> i32 {
        self.friends
            .get_friend_state(name, clan, self.console.config.cl_friends_ignore_clan != 0)
    }
    fn print(&mut self, level: i32, system: &str, line: &str) {
        self.console
            .print(level, system, line, renet_console::CONSOLE_DEFAULT_COLOR);
    }
}

/// `CFileCollection::Init(pStorage, pPath, pFileDesc, pFileExt, MaxEntries)`:
/// deletes the oldest `<desc>_<timestamp><ext>` files above `max_entries`.
pub fn file_collection_cleanup(
    storage: &Storage,
    path: &str,
    desc: &str,
    ext: &str,
    max_entries: i32,
) {
    const TIMESTAMP_LENGTH: usize = 20;
    let parse = |name: &str| -> Option<i64> {
        if !name.ends_with(ext) {
            return None;
        }
        let ts = if desc.is_empty() {
            if ext.len() + TIMESTAMP_LENGTH > name.len() {
                return None;
            }
            &name[name.len() - ext.len() - TIMESTAMP_LENGTH + 1..]
        } else {
            if name.len() != desc.len() + TIMESTAMP_LENGTH + ext.len() || !name.starts_with(desc) {
                return None;
            }
            &name[desc.len() + 1..]
        };
        let ts = ts.get(..TIMESTAMP_LENGTH - 1)?;
        let dt = chrono::NaiveDateTime::parse_from_str(ts, "%Y-%m-%d_%H-%M-%S").ok()?;
        dt.and_local_timezone(chrono::Local)
            .earliest()
            .map(|t| t.timestamp())
    };
    let mut entries: Vec<(i64, String)> = Vec::new();
    storage.list_directory(TYPE_SAVE, path, &mut |name, is_dir, _| {
        if !is_dir && let Some(t) = parse(name) {
            entries.push((t, name.to_owned()));
        }
        false
    });
    entries.sort_by_key(|e| e.0);
    let mut deleted = 0;
    #[allow(clippy::explicit_counter_loop)] // mirrors the C++ loop
    for (t, name) in &entries {
        if entries.len() as i32 - deleted <= max_entries {
            break;
        }
        let file = if desc.is_empty() {
            format!("{path}/{name}")
        } else {
            let time = chrono::DateTime::from_timestamp(*t, 0)
                .map(|d| {
                    d.with_timezone(&chrono::Local)
                        .format("%Y-%m-%d_%H-%M-%S")
                        .to_string()
                })
                .unwrap_or_default();
            format!("{path}/{desc}_{time}{ext}")
        };
        storage.remove_file(&file, TYPE_SAVE);
        deleted += 1;
    }
}

impl Client {
    /// `InitInterfaces()` (the part after the game client exists).
    pub fn init_interfaces(&mut self, gc: &dyn GameClient) {
        let ping_cache = PingCache::new(&self.storage, Box::new(log::info));
        self.server_browser
            .borrow_mut()
            .set_base_info(gc.net_version(), ping_cache);
        Favorites::register_save_callback(&self.favorites, &self.config_manager);
        renet_engine::friends::Friends::init(
            &self.friends,
            &mut self.console,
            Some(&self.config_manager),
            false,
        );
        renet_engine::friends::Friends::init(
            &self.foes,
            &mut self.console,
            Some(&self.config_manager),
            true,
        );
        ServerBrowser::register_commands(
            &self.server_browser,
            &mut self.console,
            &self.config_manager,
        );
    }

    /// `PumpNetwork()`.
    pub fn pump_network(&mut self, gc: &mut dyn GameClient) {
        for net in &mut self.net {
            net.update();
        }

        if self.state() != ClientState::DemoPlayback {
            // check for errors of main and dummy
            if self.state() != ClientState::Offline && self.state() < ClientState::Quitting {
                if self.net[CONN_MAIN].state() == NETSTATE_OFFLINE {
                    // This will also disconnect the dummy, so the branch below is an `else if`
                    self.disconnect(gc);
                    let line = format!("offline error='{}'", self.net[CONN_MAIN].error_string());
                    self.print_color(
                        OUTPUT_LEVEL_STANDARD,
                        "client",
                        &line,
                        CLIENT_NETWORK_PRINT_ERROR_COLOR,
                    );
                } else if (self.dummy_connecting() || self.dummy_connected())
                    && self.net[CONN_DUMMY].state() == NETSTATE_OFFLINE
                {
                    let was_connecting = self.dummy_connecting();
                    self.dummy_disconnect(gc, None);
                    let err = self.net[CONN_DUMMY].error_string().to_owned();
                    self.print_color(
                        OUTPUT_LEVEL_STANDARD,
                        "client",
                        &format!("offline dummy error='{err}'"),
                        CLIENT_NETWORK_PRINT_ERROR_COLOR,
                    );
                    if was_connecting {
                        gc.echo(self, &format!("Could not connect dummy: {err}"));
                    }
                }
            }

            // check if main was connected
            if self.state() == ClientState::Connecting
                && self.net[CONN_MAIN].state() == NETSTATE_ONLINE
            {
                // we switched to online
                self.print_color(
                    OUTPUT_LEVEL_STANDARD,
                    "client",
                    "connected, sending info",
                    CLIENT_NETWORK_PRINT_COLOR,
                );
                self.set_state(gc, ClientState::Loading);
                self.set_loading_state_detail(LoadingStateDetail::Initial);
                self.send_info(gc, CONN_MAIN);
            }

            // progress on dummy connect when the connection is online
            if self.dummy_send_conn_info && self.net[CONN_DUMMY].state() == NETSTATE_ONLINE {
                self.dummy_send_conn_info = false;
                self.send_info(gc, CONN_DUMMY);
                self.net[CONN_DUMMY].update();
                self.send_ready(CONN_DUMMY);
                gc.send_dummy_info(self, true);
                self.send_enter_game(CONN_DUMMY);
            }
        }

        // process packets
        for conn in 0..NUM_CONNS {
            loop {
                let mut response_token = NET_SECURITY_TOKEN_UNKNOWN;
                let sixup = self.is_sixup();
                let Some(mut packet) = self.net[conn].recv(&mut response_token, sixup) else {
                    break;
                };
                if packet.client_id == -1 {
                    if response_token != NET_SECURITY_TOKEN_UNKNOWN
                        && !renet_engine::serverbrowser::connless::preprocess_connless_packet7(
                            &mut packet.data,
                        )
                    {
                        continue;
                    }
                    self.process_connless_packet(gc, &packet);
                    continue;
                }
                if conn == CONN_MAIN || conn == CONN_DUMMY {
                    let dummy = (self.cl_dummy() ^ conn) != 0;
                    self.process_server_packet(gc, &packet, conn, dummy);
                }
            }
        }
    }

    /// `Update()`.
    pub fn update(&mut self, gc: &mut dyn GameClient) {
        self.sync_video_state();
        self.pump_network(gc);

        // update editor/gameclient, before input snapping
        if self.editor_active {
            gc.editor_on_update(self);
        } else {
            gc.on_update(self);
        }

        if self.state() == ClientState::DemoPlayback {
            if self.demo_player.is_playing() {
                if renet_video::is_current() {
                    let sound = &mut self.sound;
                    renet_video::with_current(|v| {
                        v.next_video_frame();
                        v.next_audio_frame_timeline(&mut |out, frames| sound.mix(out, frames));
                    });
                }

                self.demo_player.update(true);
                self.process_demo_events(gc);

                // update timers
                let info = *self.demo_player.info();
                self.cur_game_tick[0] = info.info.current_tick;
                self.prev_game_tick[0] = info.previous_tick;
                self.game_intra_tick[0] = info.intra_tick;
                self.game_tick_time[0] = info.tick_time;
            } else {
                // Disconnect when demo playback stopped, either due to playback
                // error or because the end of the demo was reached when
                // rendering it.
                let err = self.demo_player.error_message().to_owned();
                self.disconnect_with_reason(gc, Some(&err));
                if !err.is_empty() {
                    let mut w = Warning::new("Error playing demo", &err);
                    w.auto_hide = false;
                    self.add_warning(w);
                }
            }
        } else if self.state() == ClientState::Online {
            self.update_online(gc);
        }

        // STRESS TEST: join the server again
        if self.config().dbg_stress != 0 {
            let now = time_get();
            if self.state() == ClientState::Offline {
                if now > self.dbg_stress_action_taken + time_freq() * 2 {
                    self.print(OUTPUT_LEVEL_DEBUG, "stress", "reconnecting!");
                    let server = self.config().dbg_stress_server.clone();
                    self.connect(gc, &server, None);
                    self.dbg_stress_action_taken = now;
                }
            } else if now
                > self.dbg_stress_action_taken
                    + time_freq() * (10 + self.config().dbg_stress as i64)
            {
                self.print(OUTPUT_LEVEL_DEBUG, "stress", "disconnecting!");
                self.disconnect(gc);
                self.dbg_stress_action_taken = now;
            }
        }

        if let Some(task) = self.map_download_task.clone() {
            match task.state() {
                HttpState::Done => self.finish_map_download(gc),
                HttpState::Error | HttpState::Aborted => {
                    log::debug_msg("webdl", "http failed, falling back to gameserver");
                    self.reset_map_download(false);
                    self.send_map_request();
                }
                _ => {}
            }
        }

        if let Some(task) = self.ddnet_info_task.clone() {
            match task.state() {
                HttpState::Done => {
                    if self.server_browser.borrow().ddnet_info_sha256()
                        == Some(task.result_sha256())
                    {
                        log::debug("client/info", "DDNet info already up-to-date");
                        self.info_state = InfoState::Success;
                    } else {
                        log::debug("client/info", "Loading new DDNet info");
                        self.load_ddnet_info();
                    }
                    self.reset_ddnet_info_task();
                }
                HttpState::Error | HttpState::Aborted => {
                    self.reset_ddnet_info_task();
                    self.info_state = InfoState::Error;
                }
                _ => {}
            }
        }

        if self.state() == ClientState::Online && !self.edit_jobs.is_empty() {
            let done = self
                .edit_jobs
                .front()
                .is_some_and(|j| j.job.state() == renet_engine::jobs::JobState::Done);
            if done {
                let j = self.edit_jobs.pop_front().expect("front");
                let (success, dest) = {
                    let e = j.edit.lock().unwrap_or_else(|p| p.into_inner());
                    (e.success(), e.destination().to_owned())
                };
                if success {
                    self.print(
                        OUTPUT_LEVEL_STANDARD,
                        "replay",
                        &format!("Successfully saved the replay to '{dest}'!"),
                    );
                    gc.echo(self, "Successfully saved the replay!");
                } else {
                    self.print(
                        OUTPUT_LEVEL_STANDARD,
                        "replay",
                        &format!("Failed saving the replay to '{dest}'..."),
                    );
                    gc.echo(self, "Failed saving the replay!");
                }
            }
        }

        // update the server browser
        {
            let mut host = BrowserHostImpl::new(self);
            let sb = host.browser.clone();
            sb.borrow_mut().update(&mut host);
        }

        // Discord()/Steam()->Update(): not part of ReNet.

        if self.reconnect_time > 0 && time_get() > self.reconnect_time {
            if self.state() != ClientState::Online {
                let addr = self.connect_address_str.clone();
                self.connect(gc, &addr, None);
            }
            self.reconnect_time = 0;
        }

        self.predicted_time
            .update_margin(self.prediction_margin() as i64 * time_freq() / 1000);
    }

    fn update_online(&mut self, gc: &mut dyn GameClient) {
        let tick_speed = self.game_tick_speed() as i64;
        let cl_dummy = self.cl_dummy();
        if self.last_dummy != (cl_dummy != 0) {
            // Invalidate references to !m_ClDummy snapshots
            gc.invalidate_snapshot(self);
            gc.on_dummy_swap(self);
        }

        let cl_dummy = self.cl_dummy();
        let other = cl_dummy ^ 1;
        if self.snapshots[other][SNAP_CURRENT].is_some() {
            // switch dummy snapshot
            let now = self.game_time[other].get(time_get());
            self.advance_snapshots(other, now, tick_speed, None);
        }

        if self.snapshots[cl_dummy][SNAP_CURRENT].is_some() {
            // switch snapshot
            let mut repredict = false;
            let now = self.game_time[cl_dummy].get(time_get());
            let pred_now = self.predicted_time.get(time_get());

            if self.last_dummy != (cl_dummy != 0) && self.snapshots[cl_dummy][SNAP_PREV].is_some() {
                // Load snapshot for m_ClDummy
                gc.on_new_snapshot(self, true);
                repredict = true;
            }

            if self.advance_snapshots(cl_dummy, now, tick_speed, Some(gc)) {
                repredict = true;
            }

            if let (Some(prev), Some(cur)) = (
                self.snap_holder(cl_dummy, SNAP_PREV),
                self.snap_holder(cl_dummy, SNAP_CURRENT),
            ) {
                let (prev_tick, cur_tick) = (prev.tick, cur.tick);
                let t = crate::timing::intra_ticks(cur_tick, prev_tick, now, pred_now);
                self.game_intra_tick[cl_dummy] = t.game_intra_tick;
                self.game_tick_time[cl_dummy] = t.game_tick_time;
                self.game_intra_tick_since_prev[cl_dummy] = t.game_intra_tick_since_prev;
                self.pred_intra_tick[cl_dummy] = t.pred_intra_tick;

                if (t.new_pred_tick - prev_tick).abs() > self.max_latency_ticks() {
                    self.print(OUTPUT_LEVEL_ADDINFO, "client", "prediction time reset!");
                    let cur_tick_start = cur_tick as i64 * time_freq() / tick_speed;
                    self.predicted_time
                        .init(cur_tick_start + 2 * time_freq() / tick_speed, time_get());
                }

                if t.new_pred_tick > self.pred_tick[cl_dummy] {
                    self.pred_tick[cl_dummy] = t.new_pred_tick;
                    repredict = true;

                    // send input
                    self.send_input(gc);
                }
            }

            // only do sane predictions
            if repredict {
                let d = self.cl_dummy();
                if self.pred_tick[d] > self.cur_game_tick[d]
                    && self.pred_tick[d] < self.cur_game_tick[d] + self.max_latency_ticks()
                {
                    gc.on_predict(self);
                }
            }

            // fetch server info if we don't have it
            if self.current_server_info_request_time >= 0
                && time_get() > self.current_server_info_request_time
            {
                let addr = self.server_address();
                {
                    let mut host = BrowserHostImpl::new(self);
                    let sb = host.browser.clone();
                    sb.borrow_mut().request_current_server(&addr, &mut host);
                }
                self.current_server_info_request_time = time_get() + time_freq() * 2;
            }

            // periodically ping server
            if self.current_server_next_ping_time >= 0
                && time_get() > self.current_server_next_ping_time
            {
                let now_ping = time_get();
                let freq = time_freq();
                let line = format!(
                    "pinging current server{}",
                    if !self.server_capabilities.ping_ex {
                        ", using fallback via server info"
                    } else {
                        ""
                    }
                );
                self.print(OUTPUT_LEVEL_ADDINFO, "client", &line);

                self.current_server_ping_uuid = random_uuid();
                if !self.server_capabilities.ping_ex {
                    let addr = self.server_address();
                    let (basic, token) = {
                        let mut host = BrowserHostImpl::new(self);
                        let sb = host.browser.clone();

                        sb.borrow_mut()
                            .request_current_server_with_random_token(&addr, &mut host)
                    };
                    self.current_server_ping_basic_token = basic;
                    self.current_server_ping_token = token;
                } else {
                    let mut msg = MsgPacker::new(NETMSG_PINGEX, true, false);
                    msg.add_raw(&self.current_server_ping_uuid.0);
                    self.send_msg(CONN_MAIN, &msg, MSGFLAG_FLUSH);
                }
                self.current_server_current_ping_time = now_ping;
                self.current_server_next_ping_time = now_ping + 600 * freq; // ping every 10 minutes
            }
        }

        if self.dummy_deactivate_on_reconnect && self.config().cl_dummy == 1 {
            self.dummy_deactivate_on_reconnect = false;
            self.console.config.cl_dummy = 0;
        } else if !self.dummy_connected
            && !self.dummy_connecting
            && self.dummy_deactivate_on_reconnect
        {
            self.dummy_deactivate_on_reconnect = false;
        }

        self.last_dummy = self.config().cl_dummy != 0;
    }

    /// The "switch snapshot" loops of `Update()`: moves `SNAP_PREV`/
    /// `SNAP_CURRENT` forward while the next stored snapshot's tick has
    /// started. With a game client, calls `OnNewSnapshot` per step and
    /// returns whether any step happened.
    fn advance_snapshots(
        &mut self,
        d: usize,
        now: i64,
        tick_speed: i64,
        mut gc: Option<&mut dyn GameClient>,
    ) -> bool {
        let mut moved = false;
        #[allow(clippy::while_let_loop)] // the C++ `while(true)` with two exits
        loop {
            let Some(SnapRef::Stored(cur)) = self.snapshots[d][SNAP_CURRENT] else {
                break;
            };
            let Some(next) = self.snapshot_storage[d].next_after(cur).map(|h| h.tick) else {
                break;
            };
            let tick_start = cur as i64 * time_freq() / tick_speed;
            if tick_start >= now {
                break;
            }
            self.snapshots[d][SNAP_PREV] = Some(SnapRef::Stored(cur));
            self.snapshots[d][SNAP_CURRENT] = Some(SnapRef::Stored(next));

            // set ticks
            self.cur_game_tick[d] = next;
            self.prev_game_tick[d] = cur;

            if let Some(gc) = gc.as_deref_mut() {
                gc.on_new_snapshot(self, false);
            }
            moved = true;
        }
        moved
    }

    /// `Render()`.
    pub fn render(&mut self, gc: &mut dyn GameClient) {
        if self.editor_active {
            gc.editor_on_render(self);
        } else {
            gc.on_render(self);
        }
        self.render_debug(gc);
        self.render_graphs();
    }

    /// `RenderDebug()`.
    fn render_debug(&mut self, gc: &dyn GameClient) {
        if self.config().debug == 0 {
            return;
        }
        const FONT: f32 = 16.0;
        let d = self.cl_dummy();
        let (w, h) = (
            self.graphics.screen_width() as f32,
            self.graphics.screen_height() as f32,
        );
        let mut lines: Vec<(f32, f32, String)> = vec![
            (
                2.0,
                2.0,
                format!(
                    "Game/predicted tick: {}/{}",
                    self.cur_game_tick[d], self.pred_tick[d]
                ),
            ),
            (
                2.0,
                2.0 + FONT,
                format!("Prediction time: {} ms", self.get_prediction_time()),
            ),
            (
                20.0 * FONT,
                2.0,
                format!(
                    "FPS: {:3}",
                    crate::graph::round_to_int(1.0 / self.frame_time_average)
                ),
            ),
            (
                20.0 * FONT,
                2.0 + FONT,
                format!(
                    "Frametime: {:4} us",
                    crate::graph::round_to_int(self.frame_time_average * 1_000_000.0)
                ),
            ),
        ];
        let mem = [
            ("Texture memory", self.graphics.texture_memory_usage()),
            ("Buffer memory", self.graphics.buffer_memory_usage()),
            ("Streamed memory", self.graphics.streamed_memory_usage()),
            ("Staging memory", self.graphics.staging_memory_usage()),
        ];
        for (i, (name, v)) in mem.iter().enumerate() {
            lines.push((
                32.0 * FONT,
                2.0 + i as f32 * FONT,
                format!("{name:>16}: {} KiB", v / 1024),
            ));
        }
        let now = renet_net::time::time_get_impl(); // time_get_nanoseconds()
        if now - self.netstats_last_update > 1_000_000_000 {
            self.netstats_last_update = now;
            self.netstats_prev = self.netstats_current;
            self.netstats_current = renet_net::socket::net_stats();
        }
        {
            const OVERHEAD: u64 = 14 + 20 + 8; // ETH + IP + UDP
            let (cur, prev) = (self.netstats_current, self.netstats_prev);
            let st = cur.sent_packets.wrapping_sub(prev.sent_packets);
            let sb = cur.sent_bytes.wrapping_sub(prev.sent_bytes);
            let rt = cur.recv_packets.wrapping_sub(prev.recv_packets);
            let rb = cur.recv_bytes.wrapping_sub(prev.recv_bytes);
            let row = |p: u64, b: u64| {
                let total = b + p * OVERHEAD;
                format!(
                    "{:3} {:5}+{:4}={:5} ({:3} Kibit/s) average: {:5}",
                    p,
                    b,
                    p * OVERHEAD,
                    total,
                    (total * 8) / 1024,
                    b.checked_div(p).unwrap_or(0)
                )
            };
            lines.push((2.0, 2.0 + 3.0 * FONT, format!("Send: {}", row(st, sb))));
            lines.push((2.0, 2.0 + 4.0 * FONT, format!("Recv: {}", row(rt, rb))));
        }
        let offset_y = 2.0 + 6.0 * FONT;
        let mut row = 0;
        lines.push((
            2.0,
            offset_y,
            format!(
                "{:>5} {:>20}: {:>8} {:>8} {:>8}",
                "ID", "Name", "Rate", "Updates", "R/U"
            ),
        ));
        row += 1;
        let delta = self.snapshot_delta_active().clone();
        let delta = delta.lock().expect("delta");
        for i in 0..renet_protocol::game::NUM_NETOBJTYPES as usize {
            let rate = delta.get_data_rate(i);
            if rate != 0 {
                let upd = delta.get_data_updates(i);
                lines.push((
                    2.0,
                    offset_y + row as f32 * 12.0,
                    format!(
                        "{:5} {:>20}: {:8} {:8} {:8}",
                        i,
                        gc.get_item_name(i as i32),
                        rate / 8,
                        upd,
                        (rate / upd) / 8
                    ),
                ));
                row += 1;
            }
        }
        drop(delta);
        self.graphics.texture_set_debug_font();
        self.graphics.map_screen_to_size(w, h);
        self.graphics.quads_begin();
        for (x, y, text) in lines {
            self.graphics.quads_text(x, y, FONT, &text);
        }
        self.graphics.quads_end();
    }

    /// `RenderGraphs()`.
    fn render_graphs(&mut self) {
        if self.config().dbg_graphs == 0 {
            return;
        }
        // Make sure graph positions and sizes are aligned with pixels to
        // avoid lines overlapping graph edges
        let (sw, sh) = (
            self.graphics.screen_width() as f32,
            self.graphics.screen_height() as f32,
        );
        self.graphics.map_screen_to_size(sw, sh);
        let graph_w = (sw / 4.0).round();
        let graph_h = (sh / 6.0).round();
        let spacing = (sw / 100.0).round();
        let graph_x = sw - graph_w - spacing;

        self.graphics.text(
            graph_x,
            spacing * 5.0 - 12.0 - 10.0,
            12.0,
            "Press Ctrl+Shift+G to disable debug graphs.",
        );
        let d = self.cl_dummy();
        self.fps_graph.scale(time_freq());
        self.fps_graph.render(
            &mut *self.graphics,
            graph_x,
            spacing * 5.0,
            graph_w,
            graph_h,
            "FPS",
        );
        self.inputtime_margin_graphs[d].scale(5 * time_freq());
        self.inputtime_margin_graphs[d].render(
            &mut *self.graphics,
            graph_x,
            spacing * 6.0 + graph_h,
            graph_w,
            graph_h,
            "Prediction Margin",
        );
        self.gametime_margin_graphs[d].scale(5 * time_freq());
        self.gametime_margin_graphs[d].render(
            &mut *self.graphics,
            graph_x,
            spacing * 7.0 + graph_h * 2.0,
            graph_w,
            graph_h,
            "Gametime Margin",
        );
    }

    /// `CtrlShiftKey(Key, Last)`.
    fn ctrl_shift_key(&self, key: i32, last: &mut bool) -> bool {
        let input = &*self.input;
        if input.modifier_is_pressed()
            && input.shift_is_pressed()
            && !*last
            && input.key_is_pressed(key)
        {
            *last = true;
            return true;
        } else if *last && !input.key_is_pressed(key) {
            *last = false;
        }
        false
    }

    /// `AutoScreenshot_Start()`.
    pub fn auto_screenshot_start(&mut self) {
        if self.config().cl_auto_screenshot != 0 {
            self.graphics.take_screenshot(Some("auto/autoscreen"));
            self.auto_screenshot_recycle = true;
        }
    }

    /// `AutoStatScreenshot_Start()`.
    pub fn auto_stat_screenshot_start(&mut self) {
        if self.config().cl_auto_statboard_screenshot != 0 {
            self.graphics.take_screenshot(Some("auto/stats/autoscreen"));
            self.auto_stat_screenshot_recycle = true;
        }
    }

    /// `AutoCSV_Start()`.
    pub fn auto_csv_start(&mut self) {
        if self.config().cl_auto_csv != 0 {
            self.auto_csv_recycle = true;
        }
    }

    fn auto_cleanups(&mut self) {
        if self.auto_screenshot_recycle {
            if self.config().cl_auto_screenshot_max != 0 {
                file_collection_cleanup(
                    &self.storage,
                    "screenshots/auto",
                    "autoscreen",
                    ".png",
                    self.config().cl_auto_screenshot_max,
                );
            }
            self.auto_screenshot_recycle = false;
        }
        if self.auto_stat_screenshot_recycle {
            if self.config().cl_auto_statboard_screenshot_max != 0 {
                file_collection_cleanup(
                    &self.storage,
                    "screenshots/auto/stats",
                    "autoscreen",
                    ".png",
                    self.config().cl_auto_statboard_screenshot_max,
                );
            }
            self.auto_stat_screenshot_recycle = false;
        }
        if self.auto_csv_recycle {
            if self.config().cl_auto_csv_max != 0 {
                file_collection_cleanup(
                    &self.storage,
                    "record/csv",
                    "autorecord",
                    ".csv",
                    self.config().cl_auto_csv_max,
                );
            }
            self.auto_csv_recycle = false;
        }
    }

    /// `UpdateAndSwap()`.
    pub fn update_and_swap(&mut self) {
        self.input.sync_config(&self.console.config);
        self.input.update();
        self.graphics.swap();
        self.graphics.clear(0.0, 0.0, 0.0);
        self.global_time = (time_get() - self.global_start_time) as f32 / time_freq() as f32;
    }

    /// `Notify(pTitle, pMessage)`: no desktop notifications in ReNet; only
    /// the window is flashed.
    pub fn notify(&mut self, _title: &str, _message: &str) {
        if self.graphics.window_active() || self.config().cl_shownotifications == 0 {
            return;
        }
        self.graphics.notify_window();
    }

    /// `OnWindowResize()`.
    pub fn on_window_resize(&mut self, gc: &mut dyn GameClient) {
        gc.on_window_resize(self);
        gc.editor_on_window_resize(self);
    }

    /// `ViewLink(pLink)`: only https links are opened.
    pub fn view_link(&self, link: &str) -> bool {
        if !link.starts_with("https://") {
            log::error(
                "client",
                &format!("Failed to open link '{link}': only https-links are allowed"),
            );
            return false;
        }
        if cfg!(any(target_os = "android", target_os = "ios")) {
            let ok = self.input.open_url(link);
            if !ok {
                log::error("client", &format!("Failed to open link '{link}'"));
            }
            return ok;
        }
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        let ok = std::process::Command::new(opener).arg(link).spawn().is_ok();
        if !ok {
            log::error("client", &format!("Failed to open link '{link}'"));
        }
        ok
    }

    /// `ViewFile(pFilename)`: opens a local file or directory through a
    /// `file://` link.
    pub fn view_file(&self, filename: &str) -> bool {
        if cfg!(target_os = "android") {
            log::warn("client", &format!("Opening local files is not supported on Android: '{filename}'"));
            return false;
        }
        // Create a file link so the path can contain forward and
        // backward slashes. But the file link must be absolute.
        let working_dir = if std::path::Path::new(filename).is_relative() {
            match std::env::current_dir() {
                Ok(d) => format!("{}/", d.display()),
                Err(_) => {
                    log::error(
                        "client",
                        &format!(
                            "Failed to open file '{filename}' (failed to get working directory)"
                        ),
                    );
                    return false;
                }
            }
        } else {
            String::new()
        };
        let link = format!("file://{working_dir}{filename}");
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else {
            "xdg-open"
        };
        let ok = std::process::Command::new(opener)
            .arg(&link)
            .spawn()
            .is_ok();
        if !ok {
            log::error("client", &format!("Failed to open link '{link}'"));
        }
        ok
    }

    /// `Run()`: initialises networking, HTTP, graphics, sound, input and the
    /// game client, then runs the main loop until quit or restart.
    pub fn run(&mut self, gc: &mut dyn GameClient) {
        request_precise_wakeups();
        self.local_start_time = time_get();
        self.global_start_time = self.local_start_time;
        self.snapshot_parts = [0; 2];

        if self.flags.generate_timeout_seed.get() {
            self.generate_timeout_seed();
        }

        if self.config().debug != 0 {
            for line in renet_protocol::uuid::global_uuid_manager().debug_dump() {
                log::debug_msg("uuid", &line);
            }
        }

        if let Err(e) = self.init_network_client() {
            log::error("client", &e);
            return;
        }

        let http_config = HttpConfig {
            dbg_http: self.config().dbg_http != 0,
            http_allow_insecure: self.config().http_allow_insecure != 0,
            bindaddr: self.config().bindaddr.clone(),
        };
        match Http::init(Duration::from_secs(1), http_config) {
            Some(h) => self.http = Some(Arc::new(h)),
            None => {
                log::error("client", "Failed to initialize the HTTP client.");
                return;
            }
        }

        // init graphics
        if self.graphics.init() != 0 {
            log::error(
                "client",
                "Failed to initialize the graphics (see details above)",
            );
            return;
        }
        self.flags.graphics_ready.set(true);
        self.sync_graphics_config();
        // make sure the first frame just clears everything to prevent undesired colors when waiting for io
        self.graphics.clear(0.0, 0.0, 0.0);
        self.graphics.swap();

        // init localization first, making sure all errors during init can be localized
        gc.initialize_language(self);

        // init sound, allowed to fail
        let window_active = self.graphics.window_active();
        let sound_init_failed = self.sound.init(&self.console.config, window_active) != 0;

        // init video recorder aka ffmpeg
        renet_video::init();

        // init the input
        self.input.sync_config(&self.console.config);
        self.input.init();

        {
            let http = self.http.clone().expect("http");
            let prev_best = self.config().br_cached_best_serverinfo_url.clone();
            let source = ServerBrowserHttp::new(
                self.jobs.clone(),
                &self.storage,
                http,
                Arc::new(renet_net::random::SecureRandom),
                &prev_best,
            );
            self.server_browser.borrow_mut().on_init(Box::new(source));
        }
        // loads the existing ddnet info file if it exists
        self.load_ddnet_info();

        gc.on_init(self);

        let fifo_path = self.config().cl_input_fifo.clone();
        self.fifo.init(&fifo_path, CFGFLAG_CLIENT);

        self.print_color(
            OUTPUT_LEVEL_STANDARD,
            "client",
            &format!(
                "version {} on {} {}",
                renet_protocol::version::GAME_RELEASE_VERSION,
                renet_engine::http::CONF_PLATFORM_STRING,
                renet_engine::http::CONF_ARCH_STRING
            ),
            renet_console::ColorRGBA::new(0.7, 0.7, 1.0, 1.0),
        );
        if let Some(hash) = renet_protocol::version::GIT_SHORTREV_HASH {
            self.print_color(
                OUTPUT_LEVEL_STANDARD,
                "client",
                &format!("git revision hash: {hash}"),
                renet_console::ColorRGBA::new(0.7, 0.7, 1.0, 1.0),
            );
        }

        self.fps_graph.init(0.0, 120.0);

        // never start with the editor
        self.console.config.cl_editor = 0;

        // process pending commands
        self.console.store_commands(false);
        self.process_pending(gc);

        self.init_checksum(gc);

        // request the new ddnet info from server if already past the welcome dialog
        if self.config().cl_show_welcome != 0 {
            self.console.config.cl_show_welcome = 0;
        } else {
            self.request_ddnet_info();
        }

        if sound_init_failed {
            let mut w = Warning::new("Sound error", "The audio device couldn't be initialised.");
            w.auto_hide = false;
            self.add_warning(w);
        }

        let (mut last_d, mut last_e, mut last_g) = (false, false, false);
        let mut next_update_time = time_get();
        let mut next_render_time = time_get();

        loop {
            set_new_tick();
            self.sync_graphics_config();

            // engine commands queued by console lines run during the last
            // frame (the original runs them right inside the console call)
            self.process_pending(gc);

            // handle pending connects
            if !self.cmd_connect.is_empty() {
                let addr = std::mem::take(&mut self.cmd_connect);
                self.console.config.ui_server_address =
                    renet_console::cstr::copy_trunc_str(&addr, 1024);
                self.connect(gc, &addr, None);
            }

            // handle pending demo play
            if !self.cmd_play_demo.is_empty() {
                let demo = std::mem::take(&mut self.cmd_play_demo);
                if let Err(e) =
                    self.demo_player_play(gc, &demo, renet_engine::storage::TYPE_ALL_OR_ABSOLUTE)
                {
                    log::error(
                        "demo_player",
                        &format!("playing passed demo file '{demo}' failed: {e}"),
                    );
                }
            }

            // handle pending map edits
            if !self.cmd_edit_map.is_empty() {
                let map = std::mem::take(&mut self.cmd_edit_map);
                if gc.editor_handle_map_drop(
                    self,
                    &map,
                    renet_engine::storage::TYPE_ALL_OR_ABSOLUTE,
                ) {
                    self.console.config.cl_editor = 1;
                } else {
                    log::error("editor", &format!("editing passed map file '{map}' failed"));
                }
            }

            // update input
            self.input.sync_config(&self.console.config);
            if self.input.update() {
                if self.state() == ClientState::Quitting {
                    break;
                }
                self.set_state(gc, ClientState::Quitting); // SDL_QUIT
            }
            if self.input.take_save_config_request() {
                self.config_manager
                    .borrow()
                    .save(&self.console, &*self.storage, std::process::id());
            }

            if let Some(file) = self.input.take_drop_file() {
                if file.starts_with(crate::commands::CONNECTLINK_NO_SLASH) {
                    self.handle_connect_link(&file);
                } else if file.ends_with(".demo") {
                    self.handle_demo_path(&file);
                } else if file.ends_with(".map") {
                    self.handle_map_path(&file);
                }
            }

            // window events can resize the window
            self.sync_graphics_config();

            // update sound
            let window_active = self.graphics.window_active();
            self.sound.update(&self.console.config, window_active);

            if self.ctrl_shift_key(renet_console::keys::KEY_D, &mut last_d) {
                self.console.config.debug ^= 1;
            }
            if self.ctrl_shift_key(renet_console::keys::KEY_G, &mut last_g) {
                self.console.config.dbg_graphs ^= 1;
            }
            if self.ctrl_shift_key(renet_console::keys::KEY_E, &mut last_e) {
                if self.console.config.cl_editor != 0 {
                    gc.editor_on_close(self);
                }
                self.console.config.cl_editor ^= 1;
            }

            let inactive;
            let mut wake_time = i64::MAX;

            // render
            {
                if self.config().cl_editor != 0 {
                    if !self.editor_active {
                        self.input.mouse_mode_relative();
                        gc.on_activate_editor(self);
                        gc.editor_on_activate(self);
                        self.editor_active = true;
                    }
                } else if self.editor_active {
                    self.editor_active = false;
                }

                self.update(gc);
                self.process_pending(gc);
                for net in 0..NUM_CONNS {
                    self.apply_net_config(net);
                }
                let now = time_get();

                let is_render_active =
                    self.config().gfx_backgroundrender != 0 || self.graphics.window_open();
                let mut async_render_old = self.config().gfx_asyncrender_old != 0;

                // Update at cl_refresh_rate, or at cl_refresh_rate_inactive while the window is inactive.
                inactive =
                    self.config().cl_refresh_rate_inactive != 0 && !self.graphics.window_active();
                let refresh_rate = if inactive {
                    self.config().cl_refresh_rate_inactive
                } else {
                    self.config().cl_refresh_rate
                };
                let mut update_due = true;
                if refresh_rate != 0 {
                    update_due = now >= next_update_time;
                    if update_due {
                        // Stay on the grid so that late wakeups do not lower the rate, unless a whole interval was missed.
                        next_update_time =
                            (next_update_time + time_freq() / refresh_rate as i64).max(now);
                    }
                }

                // Render on the updates, unless gfx_refresh_rate is lower.
                let mut gfx_refresh_rate = self.config().gfx_refresh_rate;
                if refresh_rate != 0 && gfx_refresh_rate >= refresh_rate {
                    gfx_refresh_rate = 0;
                }

                // keep rendering synced
                if renet_video::is_current() {
                    async_render_old = false;
                    gfx_refresh_rate = 0;
                }

                let render_due = if gfx_refresh_rate != 0 {
                    now >= next_render_time
                } else {
                    update_due
                };
                if is_render_active && (!async_render_old || self.graphics.is_idle()) && render_due
                {
                    // update frametime
                    self.render_frame_time =
                        (now - self.last_render_time) as f32 / time_freq() as f32;
                    self.fps_graph.insert_at(
                        now,
                        1.0 / self.render_frame_time,
                        crate::graph_default_color(),
                    );

                    if self.benchmark_file.is_some() {
                        use std::io::Write;
                        let line = format!(
                            "Frametime {} us\n",
                            (self.render_frame_time * 1_000_000.0) as i32
                        );
                        if let Some(f) = self.benchmark_file.as_mut() {
                            let _ = f.write_all(line.as_bytes());
                        }
                        if time_get() > self.benchmark_stop_time {
                            self.benchmark_file = None;
                            self.quit(gc);
                        }
                    }

                    self.frame_time_average =
                        self.frame_time_average * 0.9 + self.render_frame_time * 0.1;

                    if gfx_refresh_rate != 0 {
                        next_render_time =
                            (next_render_time + time_freq() / gfx_refresh_rate as i64).max(now);
                    }
                    self.last_render_time = now;

                    self.render(gc);
                    self.graphics.swap();
                }

                // Wake up for the next update or frame, whichever comes first. While playing, also wake up for
                // the next prediction tick to send its input without delay, unless the window is inactive or
                // the loop is not rate limited at all.
                if refresh_rate != 0 {
                    wake_time = next_update_time;
                    if is_render_active && gfx_refresh_rate != 0 && next_render_time > now {
                        wake_time = wake_time.min(next_render_time);
                    }
                    let d = self.cl_dummy();
                    if self.state() == ClientState::Online && self.pred_tick[d] > 0 && !inactive {
                        wake_time = wake_time.min(
                            now + (self.pred_tick[d] as i64 * time_freq()
                                / self.game_tick_speed() as i64
                                - self.predicted_time.get(now)),
                        );
                    }
                }
            }

            self.auto_cleanups();

            for line in self.fifo.update() {
                let flag = self.fifo.flag();
                if std::str::from_utf8(line.as_bytes()).is_ok() {
                    self.execute_line_flag(gc, &line, flag);
                }
            }

            if self.state() == ClientState::Quitting || self.state() == ClientState::Restarting {
                break;
            }

            // beNice
            if wake_time != i64::MAX {
                let mut wait = wake_time - renet_net::time::time_get_impl();
                if inactive {
                    // Without focus, save power by not waking up for packets.
                    if wait > 0 {
                        std::thread::sleep(Duration::from_nanos(wait as u64));
                    }
                } else {
                    // Packets end the wait early. The wait can overshoot by a
                    // fraction of its duration, so approach the deadline in
                    // halving steps.
                    while wait > 0 {
                        let step = if wait > 1_000_000 { wait / 2 } else { 0 };
                        let got = match &self.net_sockets[CONN_MAIN] {
                            Some(s) => renet_net::socket::net_socket_read_wait(
                                s,
                                Duration::from_nanos(step as u64),
                            ),
                            None => {
                                std::thread::sleep(Duration::from_nanos(step as u64));
                                false
                            }
                        };
                        if got {
                            break;
                        }
                        wait = wake_time - renet_net::time::time_get_impl();
                    }
                }
            }

            // update local and global time
            self.local_time = (time_get() - self.local_start_time) as f32 / time_freq() as f32;
            self.global_time = (time_get() - self.global_start_time) as f32 / time_freq() as f32;
        }

        gc.render_shutdown_message(self);
        self.disconnect(gc);

        let pid = std::process::id();
        if !self
            .config_manager
            .borrow()
            .save(&self.console, &*self.storage, pid)
        {
            let err = format!(
                "Saving settings to '{}' failed",
                renet_console::config::CONFIG_FILE
            );
            self.quitting_warnings
                .push(Warning::new("Error saving settings", &err));
        }

        self.server_browser.borrow_mut().shutdown();
        self.fifo.shutdown();
        if let Some(http) = &self.http {
            http.shutdown();
        }

        gc.render_shutdown_message(self);
        gc.on_shutdown(self);

        // close sockets
        for net in &mut self.net {
            net.close();
        }
        self.net_sockets = [None, None, None];
        self.graphics.shutdown();
        self.sound.shutdown();
        self.input.shutdown();
    }
}

fn request_precise_wakeups() {
    #[cfg(any(target_os = "linux", target_os = "android"))]
    {
        const PR_SET_TIMERSLACK: std::os::raw::c_int = 29;
        unsafe extern "C" {
            fn prctl(option: std::os::raw::c_int, ...) -> std::os::raw::c_int;
        }
        // SAFETY: PR_SET_TIMERSLACK takes one unsigned long argument (1 ns).
        unsafe {
            prctl(PR_SET_TIMERSLACK, 1 as std::os::raw::c_ulong, 0, 0, 0);
        }
    }
}
