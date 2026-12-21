//! Map loading and downloading (`LoadMap`, `LoadMapSearch`,
//! `ResetMapDownload`, `FinishMapDownload`) and the DDNet info file
//! (`RequestDDNetInfo`, `LoadDDNetInfo`).

use std::sync::Arc;

use renet_console::OUTPUT_LEVEL_ADDINFO;
use renet_engine::http::{HttpRequest, IpResolve, Timeout};
use renet_engine::serde_json::Value;
use renet_engine::serverbrowser::{DDNET_INFO_FILE, DDNET_INFO_URL};
use renet_engine::storage::{TYPE_ALL, TYPE_SAVE};
use renet_net::addr::net_addr_from_str;

use crate::client::*;
use crate::interfaces::GameClient;
use crate::logger as log;
use crate::util::{format_map_download_filename, sha256_str, to_version};

impl Client {
    /// `LoadMap(pName, pFilename, WantedSha256, WantedCrc)`: `None` on
    /// success, else the error message.
    pub(crate) fn load_map(
        &mut self,
        gc: &mut dyn GameClient,
        name: &str,
        filename: &str,
        wanted_sha256: Option<&[u8; 32]>,
        wanted_crc: u32,
    ) -> Option<String> {
        self.set_state(gc, ClientState::Loading);
        self.set_loading_state_detail(LoadingStateDetail::LoadingMap);

        // Stop demo recording before loading a new map.
        for recorder in 0..RECORDER_MAX {
            let mode = if recorder == RECORDER_REPLAYS {
                renet_demo::StopMode::RemoveFile
            } else {
                renet_demo::StopMode::KeepFile
            };
            let _ = self.demo_recorder_mut(recorder).stop(mode, "");
        }

        // Unload the current map and reset all snapshots before loading a new
        // map, because the snapshots are only valid for the old map.
        self.map.unload();
        for dummy in 0..NUM_DUMMIES {
            self.snapshots[dummy] = [None; 2];
            self.snapshot_storage[dummy].purge_all();
            self.received_snapshots[dummy] = 0;
            self.snapshot_parts[dummy] = 0;
            self.snapshot_incoming_data_size[dummy] = 0;
        }
        self.snap_crc_errors = 0;
        gc.invalidate_snapshot(self);

        if !self.map.load(name, &self.storage, filename, TYPE_ALL) {
            // s_aErrorMsg[128]
            return Some(renet_console::cstr::copy_trunc_str(
                &format!("map '{filename}' not found"),
                128,
            ));
        }

        if let Some(wanted) = wanted_sha256
            && self.map.sha256() != *wanted
        {
            let msg = renet_console::cstr::copy_trunc_str(
                &format!(
                    "map differs from the server. {} != {}",
                    sha256_str(&self.map.sha256()),
                    sha256_str(wanted)
                ),
                128,
            );
            self.print(OUTPUT_LEVEL_ADDINFO, "client", &msg);
            self.map.unload();
            return Some(msg);
        }

        // Only check CRC if we don't have the secure SHA256.
        if wanted_sha256.is_none() && self.map.crc() != wanted_crc {
            let msg = format!(
                "map differs from the server. {:08x} != {:08x}",
                self.map.crc(),
                wanted_crc
            );
            self.print(OUTPUT_LEVEL_ADDINFO, "client", &msg);
            self.map.unload();
            return Some(msg);
        }

        self.print(
            OUTPUT_LEVEL_ADDINFO,
            "client",
            &format!("loaded map '{filename}'"),
        );
        None
    }

    /// `LoadMapSearch(pMapName, WantedSha256, WantedCrc)`.
    pub(crate) fn load_map_search(
        &mut self,
        gc: &mut dyn GameClient,
        map_name: &str,
        wanted_sha256: Option<&[u8; 32]>,
        wanted_crc: i32,
    ) -> Option<String> {
        let wanted = match wanted_sha256 {
            Some(s) => format!("sha256={} ", sha256_str(s)),
            None => String::new(),
        };
        self.print(
            OUTPUT_LEVEL_ADDINFO,
            "client",
            &format!("loading map, map={map_name} wanted {wanted}crc={wanted_crc:08x}"),
        );

        // try the normal maps folder
        let path = format!("maps/{map_name}.map");
        self.load_map(gc, map_name, &path, wanted_sha256, wanted_crc as u32)?;

        // try the downloaded maps
        let path = format_map_download_filename(map_name, wanted_sha256, wanted_crc, false);
        self.load_map(gc, map_name, &path, wanted_sha256, wanted_crc as u32)?;

        // backward compatibility with old names
        if wanted_sha256.is_some() {
            let path = format_map_download_filename(map_name, None, wanted_crc, false);
            self.load_map(gc, map_name, &path, wanted_sha256, wanted_crc as u32)?;
        }

        // search for the map within subfolders
        let filename = format!("{map_name}.map");
        if let Some(path) = self.storage.find_file(&filename, "maps", TYPE_ALL) {
            self.load_map(gc, map_name, &path, wanted_sha256, wanted_crc as u32)?;
        }

        Some(renet_console::cstr::copy_trunc_str(
            &format!("Could not find map '{map_name}'"),
            256,
        ))
    }

    /// `ResetMapDownload(ResetActive)`.
    pub(crate) fn reset_map_download(&mut self, reset_active: bool) {
        if let Some(task) = self.map_download_task.take() {
            task.abort();
        }
        self.map_download_file_temp = None;

        if !self.map_download_filename_temp.is_empty()
            && self
                .storage
                .file_exists(&self.map_download_filename_temp, TYPE_SAVE)
        {
            self.storage
                .remove_file(&self.map_download_filename_temp, TYPE_SAVE);
        }

        if reset_active {
            self.map_download_chunk = 0;
            self.map_download_sha256 = None;
            self.map_download_crc = 0;
            self.map_download_total_size = -1;
            self.map_download_amount = 0;
            self.map_download_filename.clear();
            self.map_download_filename_temp.clear();
            self.map_download_name.clear();
        }
    }

    /// `FinishMapDownload()`.
    pub(crate) fn finish_map_download(&mut self, gc: &mut dyn GameClient) {
        self.print(
            OUTPUT_LEVEL_ADDINFO,
            "client/network",
            "download complete, loading map",
        );

        if !self.storage.rename_file(
            &self.map_download_filename_temp,
            &self.map_download_filename,
            TYPE_SAVE,
        ) {
            let err = format!(
                "Could not save downloaded map. Try manually deleting this file: {}",
                self.map_download_filename
            );
            self.disconnect_with_reason(gc, Some(&err));
            return;
        }

        let (name, file, sha, crc) = (
            self.map_download_name.clone(),
            self.map_download_filename.clone(),
            self.map_download_sha256,
            self.map_download_crc,
        );
        match self.load_map(gc, &name, &file, sha.as_ref(), crc as u32) {
            None => {
                self.reset_map_download(true);
                self.print(OUTPUT_LEVEL_ADDINFO, "client/network", "loading done");
                self.send_ready(CONN_MAIN);
            }
            Some(_) if self.map_download_task.is_some() => {
                // fallback
                self.reset_map_download(false);
                self.send_map_request();
            }
            Some(err) => self.disconnect_with_reason(gc, Some(&err)),
        }
    }

    /// `ResetDDNetInfoTask()`.
    pub(crate) fn reset_ddnet_info_task(&mut self) {
        if let Some(t) = self.ddnet_info_task.take() {
            t.abort();
        }
    }

    /// `RequestDDNetInfo()`.
    pub fn request_ddnet_info(&mut self) {
        if self.ddnet_info_task.as_ref().is_some_and(|t| !t.done()) {
            return;
        }
        let mut url = DDNET_INFO_URL.to_owned();
        if self.config().br_indicate_finished != 0 {
            let escaped = renet_engine::http::escape_url(128, self.player_name());
            url.push_str("?name=");
            url.push_str(&escaped);
        }
        let mut task = HttpRequest::get_file(&url, &self.storage, DDNET_INFO_FILE, TYPE_SAVE);
        task.set_timeout(Timeout::new(10000, 0, 500, 10));
        task.set_skip_by_file_time(false); // Always re-download.
        // Use ipv4 so we can know the ingame ip addresses of players before
        // they join game servers
        task.set_ip_resolve(IpResolve::V4);
        let task = Arc::new(task);
        if let Some(http) = &self.http {
            http.run(task.clone());
        } else {
            task.abort();
        }
        self.ddnet_info_task = Some(task);
        self.info_state = InfoState::Loading;
    }

    /// `LoadDDNetInfo()`.
    pub fn load_ddnet_info(&mut self) {
        let info = {
            let cfg = self.console.config.clone();
            let mut sb = self.server_browser.borrow_mut();
            sb.load_ddnet_info(&self.storage, &cfg).cloned()
        };
        let Some(info) = info else {
            self.info_state = InfoState::Error;
            return;
        };

        if let Some(current_version) = info.get("version").and_then(Value::as_str) {
            let new = renet_console::cstr::copy_trunc_str(current_version, 64);
            if to_version(&new) > to_version(renet_protocol::version::GAME_RELEASE_VERSION) {
                self.version_str = renet_console::cstr::copy_trunc_str(current_version, 10);
            } else {
                self.version_str = "0".to_owned();
            }
        }

        if let Some(news) = info.get("news").and_then(Value::as_str) {
            // Only mark news button if something new was added to the news
            if !self.news.is_empty() && !self.news.contains(news) {
                self.console.config.ui_unread_news = 1;
            }
            self.news = renet_console::cstr::copy_trunc_str(news, 3000);
        }

        if let Some(map_download_url) = info.get("map-download-url").and_then(Value::as_str) {
            self.map_download_url = renet_console::cstr::copy_trunc_str(map_download_url, 256);
        }

        if let Some(points) = info.get("points").and_then(Value::as_i64) {
            self.points = points as i32;
        }

        for key in ["stun-servers-ipv6", "stun-servers-ipv4"] {
            if let Some(first) = info
                .get(key)
                .and_then(Value::as_array)
                .and_then(|arr| arr.first())
                .and_then(Value::as_str)
                && let Ok(addr) = net_addr_from_str(first)
            {
                self.net[CONN_MAIN].feed_stun_server(addr);
            }
        }
        if let Some(connecting_ip) = info.get("connecting-ip").and_then(Value::as_str)
            && let Ok(addr) = net_addr_from_str(connecting_ip)
        {
            self.have_global_tcp_addr = true;
            self.global_tcp_addr = addr;
            log::debug(
                "info",
                &format!("got global tcp ip address: {connecting_ip}"),
            );
        }
        let warn = info
            .get("warn-pnglite-incompatible-images")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        self.graphics.warn_pnglite_incompatible_images(warn);
        self.info_state = InfoState::Success;
    }
}
