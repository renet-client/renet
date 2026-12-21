//! `CClient::ProcessServerPacket`, `ProcessConnlessPacket`,
//! `UnpackAndValidateSnapshot` and the snapshot receiving path.

use renet_console::{
    CFGFLAG_SERVER, OUTPUT_LEVEL_ADDINFO, OUTPUT_LEVEL_DEBUG, OUTPUT_LEVEL_STANDARD,
};
use renet_engine::http::{HttpRequest, Timeout};
use renet_engine::serverinfo::{SERVERINFO_EXTENDED, SERVERINFO_EXTENDED_MORE, SERVERINFO_VANILLA};
use renet_engine::storage::TYPE_SAVE;
use renet_net::addr::net_addr_str;
use renet_net::network::{NET_CHUNKFLAG_VITAL, NETSTATE_ONLINE, NetChunk};
use renet_net::time::{time_freq, time_get};
use renet_protocol::ex::*;
use renet_protocol::message::MsgPacker;
use renet_protocol::system::*;
use renet_protocol::uuid::Uuid;
use renet_shared::packer::{Packer, SANITIZE_CC, SKIP_START_WHITESPACES, Unpacker};
use renet_snapshot::{MAX_PARTS, MAX_SIZE, Snapshot, SnapshotBuilder};

use crate::client::*;
use crate::interfaces::GameClient;
use crate::logger as log;
use crate::sixup::translate_sys_msg;
use crate::smooth_time::AdjustDirection;
use crate::util::{format_map_download_filename, get_server_capabilities, str_valid_filename};

impl Client {
    /// `ProcessConnlessPacket(pPacket)`: server info for the browser and the
    /// current server.
    pub(crate) fn process_connless_packet(&mut self, gc: &mut dyn GameClient, packet: &NetChunk) {
        let Some((raw_type, data)) =
            renet_engine::serverbrowser::connless::connless_server_info_type(&packet.data)
        else {
            return;
        };
        let processed = {
            let mut host = crate::run::BrowserHostImpl::new(self);
            let sb = host.browser.clone();

            sb.borrow_mut()
                .process_server_info(raw_type, &packet.address, data, &mut host)
        };
        let Some(p) = processed else {
            return;
        };
        let _ = gc;

        // Player info is irrelevant for the client (while connected), it gets
        // its info from elsewhere. SERVERINFO_EXTENDED_MORE doesn't carry any
        // server information, so just skip it.
        if self.net[CONN_MAIN].state() == NETSTATE_ONLINE
            && self.server_address() == packet.address
            && p.raw_type != SERVERINFO_EXTENDED_MORE
        {
            // Only accept server info that has a type that is newer or equal
            // to something the server already sent us.
            if p.saved_type >= self.current_server_info.type_ && self.map.is_loaded() {
                self.set_current_server_info(&p.info);
                // Discord()->UpdateServerInfo: no Discord integration.
            }

            let mut valid_pong = false;
            if !self.server_capabilities.ping_ex
                && self.current_server_current_ping_time >= 0
                && p.saved_type >= self.current_server_ping_info_type
            {
                if p.raw_type == SERVERINFO_VANILLA {
                    valid_pong = p.token == self.current_server_ping_basic_token;
                } else if p.raw_type == SERVERINFO_EXTENDED {
                    valid_pong = p.token == self.current_server_ping_token;
                }
            }
            if valid_pong {
                let latency_ms = ((time_get() - self.current_server_current_ping_time) * 1000
                    / time_freq()) as i32;
                let addr = self.server_address();
                self.server_browser
                    .borrow_mut()
                    .set_current_server_ping(&addr, latency_ms);
                self.current_server_ping_info_type = p.saved_type;
                self.current_server_current_ping_time = -1;
                self.print(
                    OUTPUT_LEVEL_STANDARD,
                    "client",
                    &format!("got pong from current server, latency={latency_ms}ms"),
                );
            }
        }
    }

    /// `ProcessServerPacket(pPacket, Conn, Dummy)`.
    pub(crate) fn process_server_packet(
        &mut self,
        gc: &mut dyn GameClient,
        packet: &NetChunk,
        conn: usize,
        dummy: bool,
    ) {
        let packer6_data: Vec<u8>;
        let mut unpacker = Unpacker::new(&packet.data);

        // unpack msgid and system flag
        let (mut msg, sys) = match unpack_message_id(&mut unpacker) {
            UnpackMessageId::Error => return,
            UnpackMessageId::Ok { id, sys } => (id, sys),
            UnpackMessageId::Answer { id, sys, packer } => {
                self.send_msg(conn, &packer, MSGFLAG_VITAL);
                (id, sys)
            }
        };

        // allocates the memory for the translated data
        if self.is_sixup() {
            let mut packer6 = Packer::new();
            let mut info = std::mem::take(&mut self.current_server_info);
            let t = translate_sys_msg(
                &mut msg,
                sys,
                &mut unpacker,
                &mut packer6,
                &packet.address,
                &mut self.translation_context,
                &mut info,
            );
            self.current_server_info = info;
            if msg < 0 {
                return;
            }
            if t.result == 0 && !t.is_ex_msg {
                packer6_data = packer6.data().to_vec();
                unpacker = Unpacker::new(&packer6_data);
            }
        }

        let vital = packet.flags & NET_CHUNKFLAG_VITAL != 0;

        if sys {
            self.process_system_message(gc, packet, msg, &mut unpacker, conn, dummy, vital);
        }
        // the client handles only vital messages https://github.com/ddnet/ddnet/issues/11178
        else if vital || msg == renet_protocol::game::NETMSGTYPE_SV_PREINPUT {
            // game message
            if !dummy {
                for recorder in self.demo_recorders_mut() {
                    if recorder.is_recording() {
                        recorder.record_message(&packet.data);
                    }
                }
            }
            gc.on_message(self, msg, &mut unpacker, conn, dummy);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn process_system_message(
        &mut self,
        gc: &mut dyn GameClient,
        packet: &NetChunk,
        msg: i32,
        unpacker: &mut Unpacker<'_>,
        conn: usize,
        dummy: bool,
        vital: bool,
    ) {
        if conn == CONN_MAIN && vital && msg == NETMSG_MAP_DETAILS {
            let map = unpacker.get_string_ex(SANITIZE_CC | SKIP_START_WHITESPACES);
            let sha = unpacker.get_raw(32);
            let map_crc = unpacker.get_int();
            let map_size = unpacker.get_int();
            if unpacker.error() {
                return;
            }
            let sha: [u8; 32] = sha.expect("checked").try_into().expect("32 bytes");
            let mut url = unpacker.get_string_ex(SANITIZE_CC);
            if unpacker.error() {
                url = String::new();
            }
            self.map_details = Some(MapDetails {
                name: renet_console::cstr::copy_trunc_str(&map, 256),
                size: map_size,
                crc: map_crc,
                sha256: sha,
                url: renet_console::cstr::copy_trunc_str(&url, 256),
            });
        } else if conn == CONN_MAIN && vital && msg == NETMSG_CAPABILITIES {
            if !self.can_receive_server_capabilities {
                return;
            }
            let version = unpacker.get_int();
            let flags = unpacker.get_int();
            if unpacker.error() || version <= 0 {
                return;
            }
            self.server_capabilities = get_server_capabilities(version, flags, self.is_sixup());
            self.can_receive_server_capabilities = false;
            self.server_sent_capabilities = true;
        } else if conn == CONN_MAIN && vital && msg == NETMSG_MAP_CHANGE {
            if self.can_receive_server_capabilities {
                self.server_capabilities = get_server_capabilities(0, 0, self.is_sixup());
                self.can_receive_server_capabilities = false;
            }
            let map_details = self.map_details.take();

            let map = unpacker.get_string_ex(SANITIZE_CC | SKIP_START_WHITESPACES);
            let map_crc = unpacker.get_int();
            let map_size = unpacker.get_int();
            if unpacker.error() {
                return;
            }
            if !(0..=1024 * 1024 * 1024).contains(&map_size) {
                // 1 GiB
                self.disconnect_with_reason(gc, Some("invalid map size"));
                return;
            }
            if !str_valid_filename(&map) {
                self.disconnect_with_reason(gc, Some("map name is not a valid filename"));
                return;
            }

            if self.dummy_connected && !self.dummy_reconnect_on_reload {
                self.dummy_disconnect(gc, None);
            }

            self.reset_map_download(true);

            let mut map_sha256 = None;
            let mut map_url: Option<String> = None;
            if let Some(d) = &map_details
                && d.name == map
                && d.size == map_size
                && d.crc == map_crc
            {
                map_sha256 = Some(d.sha256);
                map_url = (!d.url.is_empty()).then(|| d.url.clone());
            }

            if self
                .load_map_search(gc, &map, map_sha256.as_ref(), map_crc)
                .is_none()
            {
                self.print(OUTPUT_LEVEL_ADDINFO, "client/network", "loading done");
                self.set_loading_state_detail(LoadingStateDetail::SendingReady);
                self.send_ready(CONN_MAIN);
            } else {
                // start map download
                self.map_download_filename =
                    format_map_download_filename(&map, map_sha256.as_ref(), map_crc, false);
                self.map_download_filename_temp =
                    format_map_download_filename(&map, map_sha256.as_ref(), map_crc, true);

                self.print(
                    OUTPUT_LEVEL_ADDINFO,
                    "client/network",
                    &format!(
                        "starting to download map to '{}'",
                        self.map_download_filename_temp
                    ),
                );

                self.map_download_name = renet_console::cstr::copy_trunc_str(&map, 256);
                self.map_download_sha256 = map_sha256;
                self.map_download_crc = map_crc;
                self.map_download_total_size = map_size;

                if let Some(sha) = map_sha256 {
                    let rest = self
                        .map_download_filename
                        .strip_prefix("downloadedmaps/")
                        .unwrap_or("");
                    let escaped = renet_engine::http::escape_url(256, rest);
                    let cfg = self.config();
                    let use_config_url = cfg.cl_map_download_url != "https://maps.ddnet.org"
                        || self.map_download_url.is_empty();
                    let base = if use_config_url {
                        cfg.cl_map_download_url.clone()
                    } else {
                        self.map_download_url.clone()
                    };
                    let url =
                        renet_console::cstr::copy_trunc_str(&format!("{base}/{escaped}"), 256);

                    let mut task = HttpRequest::get_file(
                        map_url.as_deref().unwrap_or(&url),
                        &self.storage,
                        &self.map_download_filename_temp,
                        TYPE_SAVE,
                    );
                    task.set_timeout(Timeout::new(
                        cfg.cl_map_download_connect_timeout_ms as i64,
                        0,
                        cfg.cl_map_download_low_speed_limit as i64,
                        cfg.cl_map_download_low_speed_time as i64,
                    ));
                    task.set_max_response_size(map_size as i64);
                    task.expect_sha256(sha);
                    let task = std::sync::Arc::new(task);
                    self.map_download_task = Some(task.clone());
                    match &self.http {
                        Some(http) => http.run(task),
                        None => task.abort(),
                    }
                } else {
                    self.send_map_request();
                }
            }
        } else if conn == CONN_MAIN && msg == NETMSG_MAP_DATA {
            self.on_map_data(gc, unpacker);
        } else if conn == CONN_MAIN && vital && msg == NETMSG_MAP_RELOAD {
            if self.dummy_connected {
                self.dummy_reconnect_on_reload = true;
                self.dummy_deactivate_on_reconnect = self.config().cl_dummy == 0;
                self.console.config.cl_dummy = 0;
            } else {
                self.dummy_deactivate_on_reconnect = false;
            }
        } else if conn == CONN_MAIN && vital && msg == NETMSG_CON_READY {
            if !self.map.is_loaded() {
                return;
            }
            gc.on_connected(self);
            if self.dummy_reconnect_on_reload {
                self.dummy_send_conn_info = true;
                self.dummy_reconnect_on_reload = false;
            }
        } else if conn == CONN_DUMMY && msg == NETMSG_CON_READY {
            self.dummy_connected = true;
            self.dummy_connecting = false;
            self.console.config.cl_dummy = 1;
            self.rcon("crashmeplx");
            if self.rcon_authed[0] != 0 && self.rcon_authed[1] == 0 {
                let (u, p) = (self.rcon_username.clone(), self.rcon_password.clone());
                self.rcon_auth(&u, &p, self.cl_dummy());
            }
        } else if msg == NETMSG_PING {
            let m = MsgPacker::new(NETMSG_PING_REPLY, true, false);
            let v = if vital { MSGFLAG_VITAL } else { 0 };
            self.send_msg(conn, &m, MSGFLAG_FLUSH | v);
        } else if msg == NETMSG_PINGEX {
            let Some(id) = unpacker.get_raw(16) else {
                return;
            };
            let mut m = MsgPacker::new(NETMSG_PONGEX, true, false);
            m.add_raw(id);
            let v = if vital { MSGFLAG_VITAL } else { 0 };
            self.send_msg(conn, &m, MSGFLAG_FLUSH | v);
        } else if conn == CONN_MAIN && msg == NETMSG_PONGEX {
            let Some(id) = unpacker.get_raw(16) else {
                return;
            };
            if self.server_capabilities.ping_ex
                && self.current_server_current_ping_time >= 0
                && id == self.current_server_ping_uuid.0
            {
                let latency_ms = ((time_get() - self.current_server_current_ping_time) * 1000
                    / time_freq()) as i32;
                let addr = self.server_address();
                self.server_browser
                    .borrow_mut()
                    .set_current_server_ping(&addr, latency_ms);
                self.current_server_current_ping_time = -1;
                self.print(
                    OUTPUT_LEVEL_STANDARD,
                    "client",
                    &format!("got pong from current server, latency={latency_ms}ms"),
                );
            }
        } else if msg == NETMSG_CHECKSUM_REQUEST {
            let Some(uuid) = unpacker.get_raw(16) else {
                return;
            };
            let uuid = Uuid(uuid.try_into().expect("16 bytes"));
            let result = self.handle_checksum(conn, uuid, unpacker);
            if result != 0 {
                let mut m = MsgPacker::new(NETMSG_CHECKSUM_ERROR, true, false);
                m.add_raw(&uuid.0);
                m.add_int(result);
                self.send_msg(conn, &m, MSGFLAG_VITAL);
            }
        } else if msg == NETMSG_RECONNECT {
            if conn == CONN_MAIN {
                let addr = self.connect_address_str.clone();
                self.connect(gc, &addr, None);
            } else {
                self.dummy_disconnect(gc, Some("reconnect"));
                // Reset dummy connect time to allow immediate reconnect
                self.last_dummy_connect_time = 0.0;
                self.dummy_connect();
            }
        } else if msg == NETMSG_REDIRECT {
            let redirect_port = unpacker.get_int();
            if unpacker.error() {
                return;
            }
            if conn == CONN_MAIN {
                let mut addr = self.server_address();
                addr.port = redirect_port as u16;
                let a = net_addr_str(&addr, true);
                self.connect(gc, &a, None);
            } else {
                self.dummy_disconnect(gc, Some("redirect"));
                if self.server_address().port as i32 != redirect_port {
                    // Only allow redirecting to the same port to reconnect. The
                    // dummy should not be connected to a different server than
                    // the main, as the client assumes that main and dummy use
                    // the same map.
                    return;
                }
                // Reset dummy connect time to allow immediate reconnect
                self.last_dummy_connect_time = 0.0;
                self.dummy_connect();
            }
        } else if conn == CONN_MAIN && vital && msg == NETMSG_RCON_CMD_ADD {
            let name = unpacker.get_string_ex(SANITIZE_CC);
            let help = unpacker.get_string_ex(SANITIZE_CC);
            let params = unpacker.get_string_ex(SANITIZE_CC);
            if !unpacker.error() {
                self.console
                    .register_temp(&name, &params, CFGFLAG_SERVER, &help);
                gc.force_update_console_remote_completion_suggestions(self);
            }
            self.got_rcon_commands += 1;
        } else if conn == CONN_MAIN && vital && msg == NETMSG_RCON_CMD_REM {
            let name = unpacker.get_string_ex(SANITIZE_CC);
            if !unpacker.error() {
                self.console.deregister_temp(&name);
                gc.force_update_console_remote_completion_suggestions(self);
            }
        } else if vital && msg == NETMSG_RCON_AUTH_STATUS {
            let result = unpacker.get_int();
            if !unpacker.error() {
                self.rcon_authed[conn] = result;
                if self.rcon_authed[conn] != 0 {
                    let (u, p) = (self.rcon_username.clone(), self.rcon_password.clone());
                    self.rcon_auth(&u, &p, self.cl_dummy() ^ 1);
                }
            }
            if conn == CONN_MAIN {
                let old = self.use_temp_rcon_commands;
                self.use_temp_rcon_commands = unpacker.get_int();
                if unpacker.error() {
                    self.use_temp_rcon_commands = 0;
                }
                if old != 0 && self.use_temp_rcon_commands == 0 {
                    self.console.deregister_temp_all();
                    self.expected_rcon_commands = -1;
                    self.maplist_entries.clear();
                    gc.force_update_console_remote_completion_suggestions(self);
                    self.expected_maplist_entries = -1;
                }
            }
        } else if !dummy && vital && msg == NETMSG_RCON_LINE {
            let line = unpacker.get_string();
            if !unpacker.error() {
                gc.on_rcon_line(self, &line);
            }
        } else if conn == CONN_MAIN && msg == NETMSG_PING_REPLY {
            self.print(
                OUTPUT_LEVEL_STANDARD,
                "client/network",
                &format!(
                    "latency {:.2}",
                    ((time_get() - self.ping_start_time) * 1000) as f32 / time_freq() as f32
                ),
            );
        } else if msg == NETMSG_INPUTTIMING {
            let input_pred_tick = unpacker.get_int();
            let time_left = unpacker.get_int();
            if unpacker.error() {
                return;
            }
            let now = time_get();
            // adjust our prediction time
            let mut target = 0i64;
            for k in 0..INPUT_HISTORY {
                let e = &self.inputs[conn][k];
                if e.tick == input_pred_tick {
                    target = crate::timing::input_timing_target(
                        e.predicted_time,
                        now,
                        e.time,
                        time_left,
                    );
                    break;
                }
            }
            if target != 0 {
                self.predicted_time.update(
                    &mut self.inputtime_margin_graphs[conn],
                    target,
                    time_left,
                    AdjustDirection::Up,
                    now,
                );
            }
        } else if msg == NETMSG_SNAP || msg == NETMSG_SNAPSINGLE || msg == NETMSG_SNAPEMPTY {
            self.on_snapshot_message(gc, msg, unpacker, conn, dummy);
        } else if conn == CONN_MAIN && msg == NETMSG_RCONTYPE {
            let username_req = unpacker.get_int() & 1 != 0;
            if !unpacker.error() {
                gc.on_rcon_type(self, username_req);
            }
        } else if conn == CONN_MAIN && vital && msg == NETMSG_RCON_CMD_GROUP_START {
            let expected = unpacker.get_int();
            if unpacker.error() || expected < 0 {
                return;
            }
            self.expected_rcon_commands = expected;
            self.got_rcon_commands = 0;
        } else if conn == CONN_MAIN && vital && msg == NETMSG_RCON_CMD_GROUP_END {
            self.expected_rcon_commands = -1;
        } else if conn == CONN_MAIN && vital && msg == NETMSG_MAPLIST_ADD {
            loop {
                let name = unpacker.get_string_ex(SANITIZE_CC | SKIP_START_WHITESPACES);
                if unpacker.error() {
                    return;
                }
                if !name.is_empty() {
                    self.maplist_entries.push(name);
                    gc.force_update_console_remote_completion_suggestions(self);
                }
            }
        } else if conn == CONN_MAIN && vital && msg == NETMSG_MAPLIST_GROUP_START {
            let expected = unpacker.get_int();
            if unpacker.error() || expected < 0 {
                return;
            }
            self.maplist_entries.clear();
            gc.force_update_console_remote_completion_suggestions(self);
            self.expected_maplist_entries = expected;
        } else if conn == CONN_MAIN && vital && msg == NETMSG_MAPLIST_GROUP_END {
            self.expected_maplist_entries = -1;
        }
        let _ = packet;
    }

    /// The `NETMSG_MAP_DATA` branch: one chunk of the map download over the
    /// game connection.
    fn on_map_data(&mut self, gc: &mut dyn GameClient, unpacker: &mut Unpacker<'_>) {
        if self.map_download_file_temp.is_none() {
            return;
        }
        let mut last;
        let map_crc;
        let chunk;
        let size;
        if self.is_sixup() {
            let t = self.translation_context;
            if t.map_download_total_size <= 0
                || t.map_download_chunk_size <= 0
                || t.map_download_chunks_per_request <= 0
            {
                return;
            }
            map_crc = self.map_download_crc;
            chunk = self.map_download_chunk;
            size = t
                .map_download_chunk_size
                .min(t.map_download_total_size - self.map_download_amount);
            last = 0;
        } else {
            last = unpacker.get_int();
            map_crc = unpacker.get_int();
            chunk = unpacker.get_int();
            size = unpacker.get_int();
        }

        let data = unpacker.get_raw(size);
        if unpacker.error()
            || size <= 0
            || map_crc != self.map_download_crc
            || chunk != self.map_download_chunk
        {
            return;
        }
        let data = data.expect("checked");

        if let Some(f) = self.map_download_file_temp.as_mut() {
            use std::io::Write;
            let _ = f.write_all(data);
        }
        self.map_download_amount += size;

        if self.is_sixup() {
            last = (self.map_download_amount == self.translation_context.map_download_total_size)
                as i32;
        }

        if last != 0 {
            self.map_download_file_temp = None;
            self.finish_map_download(gc);
        } else {
            // request new chunk
            self.map_download_chunk += 1;

            if self.is_sixup()
                && self.map_download_chunk
                    % self.translation_context.map_download_chunks_per_request
                    == 0
            {
                let m =
                    MsgPacker::new(renet_protocol::system7::NETMSG_REQUEST_MAP_DATA, true, true);
                self.send_msg(CONN_MAIN, &m, MSGFLAG_VITAL | MSGFLAG_FLUSH);
            } else {
                let mut m = MsgPacker::new(NETMSG_REQUEST_MAP_DATA, true, false);
                m.add_int(self.map_download_chunk);
                self.send_msg(CONN_MAIN, &m, MSGFLAG_VITAL | MSGFLAG_FLUSH);
            }

            if self.config().debug != 0 {
                self.print(
                    OUTPUT_LEVEL_DEBUG,
                    "client/network",
                    &format!("requested chunk {}", self.map_download_chunk),
                );
            }
        }
    }

    /// The `NETMSG_SNAP`/`SNAPSINGLE`/`SNAPEMPTY` branch.
    fn on_snapshot_message(
        &mut self,
        gc: &mut dyn GameClient,
        msg: i32,
        unpacker: &mut Unpacker<'_>,
        conn: usize,
        dummy: bool,
    ) {
        // We are not allowed to process snapshots yet.
        if self.state() < ClientState::Loading || !self.map.is_loaded() {
            return;
        }

        let game_tick = unpacker.get_int();
        let delta_tick = game_tick.wrapping_sub(unpacker.get_int());

        let mut num_parts = 1;
        let mut part = 0;
        if msg == NETMSG_SNAP {
            num_parts = unpacker.get_int();
            part = unpacker.get_int();
        }

        let mut crc: u32 = 0;
        let mut part_size = 0;
        if msg != NETMSG_SNAPEMPTY {
            crc = unpacker.get_int() as u32;
            part_size = unpacker.get_int();
        }

        let data = unpacker.get_raw(part_size);
        if unpacker.error()
            || num_parts < 1
            || num_parts > MAX_PARTS as i32
            || part < 0
            || part >= num_parts
            || !(0..=MAX_SNAPSHOT_PACKSIZE).contains(&part_size)
        {
            return;
        }
        let data = data.unwrap_or(&[]);

        // Check m_aAckGameTick to see if we already got a snapshot for that tick
        if !(game_tick >= self.current_recv_tick[conn] && game_tick > self.ack_game_tick[conn]) {
            return;
        }
        if game_tick != self.current_recv_tick[conn] {
            self.snapshot_parts[conn] = 0;
            self.current_recv_tick[conn] = game_tick;
            self.snapshot_incoming_data_size[conn] = 0;
        }

        let off = part as usize * MAX_SNAPSHOT_PACKSIZE as usize;
        let n = (part_size as usize).min(MAX_SIZE - off);
        self.snapshot_incoming_data[conn][off..off + n].copy_from_slice(&data[..n]);
        self.snapshot_parts[conn] |= 1u64 << part;

        if part == num_parts - 1 {
            self.snapshot_incoming_data_size[conn] =
                (num_parts - 1) * MAX_SNAPSHOT_PACKSIZE + part_size;
        }

        let complete = if (num_parts as usize) < MAX_PARTS {
            self.snapshot_parts[conn] == (1u64 << num_parts) - 1
        } else {
            self.snapshot_parts[conn] == u64::MAX
        };
        if !complete {
            return;
        }

        // reset snapshotting
        self.snapshot_parts[conn] = 0;

        // find snapshot that we should use as delta
        let empty = Snapshot::empty();
        let delta_shot = if delta_tick >= 0 {
            match self.snapshot_storage[conn].get(delta_tick) {
                Some(h) => h.snap.clone(),
                None => {
                    // couldn't find the delta snapshots that the server used
                    // to compress this snapshot. force the server to resync
                    if self.config().debug != 0 {
                        self.print(
                            OUTPUT_LEVEL_DEBUG,
                            "client",
                            "error, couldn't find the delta snapshot",
                        );
                    }
                    // ack snapshot
                    self.ack_game_tick[conn] = -1;
                    self.send_input(gc);
                    return;
                }
            }
        } else {
            empty
        };

        // decompress snapshot
        let incoming_size = self.snapshot_incoming_data_size[conn];
        let mut delta_ints = vec![0i32; renet_snapshot::MAX_SIZE * 2 / 4];
        let delta: &[i32] = if incoming_size != 0 {
            let src = &self.snapshot_incoming_data[conn][..incoming_size as usize];
            match renet_shared::compression::decompress(src, &mut delta_ints) {
                Some(n) => &delta_ints[..n],
                None => return, // failure during decompression
            }
        } else {
            &renet_snapshot::SnapshotDelta::EMPTY_DELTA
        };
        let delta_size = delta.len() * 4;

        // unpack delta
        let delta_obj = self.snapshot_delta_active().clone();
        let unpacked = delta_obj
            .lock()
            .expect("snapshot delta")
            .unpack_delta(&delta_shot, delta);
        let mut snap = match unpacked {
            Ok(s) => s,
            Err(e) => {
                log::debug_msg(
                    "client",
                    &format!("delta unpack failed. error={}", e.code()),
                );
                return;
            }
        };
        let snap_size = snap.size();
        if !snap.is_valid(snap_size) {
            log::debug_msg(
                "client",
                &format!("snapshot invalid. SnapSize={snap_size}, DeltaSize={delta_size}"),
            );
            return;
        }

        if msg != NETMSG_SNAPEMPTY && snap.crc() != crc {
            log::error(
                "client",
                &format!(
                    "snapshot crc error #{} - tick={} wantedcrc={} gotcrc={} compressed_size={} delta_tick={}",
                    self.snap_crc_errors,
                    game_tick,
                    crc as i32,
                    snap.crc() as i32,
                    incoming_size,
                    delta_tick
                ),
            );
            self.snap_crc_errors += 1;
            if self.snap_crc_errors > 10 {
                // to many errors, send reset
                self.ack_game_tick[conn] = -1;
                self.send_input(gc);
                self.snap_crc_errors = 0;
            }
            return;
        } else if self.snap_crc_errors != 0 {
            self.snap_crc_errors -= 1;
        }

        // purge old snapshots
        let mut purge_tick = delta_tick;
        for t in [SNAP_PREV, SNAP_CURRENT] {
            if let Some(h) = self.snap_holder(conn, t)
                && h.tick < purge_tick
            {
                purge_tick = h.tick;
            }
        }
        self.snapshot_storage[conn].purge_until(purge_tick);

        // create a verified and unpacked snapshot
        let alt = if self.is_sixup() {
            gc.translate_snap(self, &mut snap, conn, dummy)
        } else {
            self.unpack_and_validate_snapshot(&snap)
        };
        let alt = match alt {
            Ok(a) => a,
            Err(e) => {
                log::debug_msg(
                    "client",
                    &format!("unpack snapshot and validate failed. error={e}"),
                );
                return;
            }
        };

        // add new
        self.snapshot_storage[conn].add(game_tick, time_get(), snap.clone(), Some(alt));

        if !dummy {
            gc.process_demo_snapshot(self, &mut snap);

            let demo_snap = if self.is_sixup() {
                match gc.on_demo_rec_snap7(self, &snap, conn) {
                    Ok(s) => Some(s),
                    Err(e) => {
                        log::debug_msg("sixup", &format!("demo snapshot failed. error={e}"));
                        None
                    }
                }
            } else {
                Some(snap)
            };
            if let Some(demo_snap) = demo_snap {
                // add snapshot to demo
                for recorder in self.demo_recorders_mut() {
                    if recorder.is_recording() {
                        recorder.record_snapshot(game_tick, &demo_snap);
                    }
                }
            }
        }

        // apply snapshot, cycle pointers
        self.received_snapshots[conn] += 1;

        // we got two snapshots until we see us self as connected
        if self.received_snapshots[conn] == 2 {
            let now = time_get();
            // start at 200ms and work from there
            if !dummy {
                self.predicted_time.init(
                    game_tick as i64 * time_freq() / self.game_tick_speed() as i64,
                    now,
                );
                self.predicted_time
                    .set_adjust_speed(AdjustDirection::Up, 1000.0);
                self.predicted_time
                    .update_margin(self.prediction_margin() as i64 * time_freq() / 1000);
            }
            self.game_time[conn].init(
                (game_tick as i64 - 1) * time_freq() / self.game_tick_speed() as i64,
                now,
            );
            let first = self.snapshot_storage[conn].first().expect("stored").tick;
            let last = self.snapshot_storage[conn].last().expect("stored").tick;
            self.snapshots[conn][SNAP_PREV] = Some(SnapRef::Stored(first));
            self.snapshots[conn][SNAP_CURRENT] = Some(SnapRef::Stored(last));
            self.prev_game_tick[conn] = first;
            self.cur_game_tick[conn] = last;
            if conn == CONN_MAIN {
                self.local_start_time = time_get();
                let start = self.local_start_time;
                renet_video::with_current(|v| v.set_local_start_time(start));
            }
            if !dummy {
                gc.on_new_snapshot(self, false);
            }
            self.set_state(gc, ClientState::Online);
            if conn == CONN_MAIN {
                self.demo_recorder_handle_auto_start();
            }
        }

        // adjust game time
        if self.received_snapshots[conn] > 2 {
            let t = time_get();
            let now = self.game_time[conn].get(t);
            let time_left = crate::timing::snapshot_time_left(game_tick, now);
            let target = (game_tick as i64 - 1) * time_freq() / self.game_tick_speed() as i64;
            self.game_time[conn].update(
                &mut self.gametime_margin_graphs[conn],
                target,
                time_left as i32,
                AdjustDirection::Down,
                t,
            );
        }

        if self.received_snapshots[conn] > self.game_tick_speed() && !self.did_post_connect[conn] {
            self.on_post_connect(conn);
            self.did_post_connect[conn] = true;
        }

        // ack snapshot
        self.ack_game_tick[conn] = game_tick;
    }

    /// `UnpackAndValidateSnapshot(pFrom, pTo)`: the snapshot with every item
    /// run through `CNetObjHandler::SecureUnpackObj`; `Err(-4)` if the
    /// builder overflows.
    pub fn unpack_and_validate_snapshot(&mut self, from: &Snapshot) -> Result<Snapshot, i32> {
        let uuids = crate::demo_glue::GlobalUuids;
        let mut builder = SnapshotBuilder::new();
        builder.init(false);
        let num = from.num_items();
        for index in 0..num {
            let item = from.get_item(index);
            let item_size = from.get_item_size(index);
            let item_type = from.get_item_type(index, &uuids);
            let bytes: Vec<u8> = item.data()[..(item_size.max(0) / 4) as usize]
                .iter()
                .flat_map(|w| w.to_ne_bytes())
                .chain(std::iter::repeat_n(0u8, (item_size.max(0) % 4) as usize))
                .collect();
            let bytes = &bytes[..item_size.max(0) as usize];
            let mut up = Unpacker::new(bytes);

            if item_type <= 0 {
                // Don't add extended item type descriptions, they get added
                // implicitly (== 0). Don't add items of unknown item types
                // either (< 0).
                continue;
            }

            let id = item.id();
            let secured = self
                .net_obj_handler
                .secure_unpack_obj(item_type, &mut up)
                .map(<[i32]>::to_vec);
            let Some(secured) = secured else {
                if self.config().debug != 0 && item_type != renet_protocol::uuid::UUID_UNKNOWN {
                    let line = format!(
                        "dropped weird object '{}' ({}), failed on '{}'",
                        renet_protocol::game::NetObjHandler::get_obj_name(item_type),
                        item_type,
                        self.net_obj_handler.failed_obj_on()
                    );
                    self.print(OUTPUT_LEVEL_ADDINFO, "client", &line);
                }
                continue;
            };
            if !builder.new_item(item_type, id, &secured, &uuids) {
                return Err(-4);
            }
        }
        Ok(builder.finish())
    }
}
