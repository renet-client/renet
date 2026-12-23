//! `CClient` (`engine/client/client.{h,cpp}`), the engine client: owns the
//! network connections (main, dummy, contact), the snapshots, the inputs,
//! the map download, demo recording/playback, rcon state and the main
//! loop. The parts are split over several modules (`net_packets`,
//! `mapload`, `demo_glue`, `run`, `commands`); this file holds the state
//! and the connection lifecycle.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::fs::File;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use renet_console::config::SharedConfigManager;
use renet_console::{ColorRGBA, Config, Console, OUTPUT_LEVEL_DEBUG, OUTPUT_LEVEL_STANDARD};
use renet_demo::{DemoPlayer, DemoRecorder, GhostLoader, GhostRecorder, SharedSnapshotDelta};
use renet_engine::favorites::Favorites;
use renet_engine::friends::Friends;
use renet_engine::http::{Http, HttpRequest};
use renet_engine::jobs::JobPool;
use renet_engine::serverbrowser::ServerBrowser;
use renet_engine::serverinfo::ServerInfo;
use renet_engine::storage::Storage;
use renet_net::addr::{
    NETTYPE_ALL, NETTYPE_TW7, NETTYPE_WEBSOCKET_IPV4, NETTYPE_WEBSOCKET_IPV6,
    NETTYPE_WEBSOCKET_TLS, NetAddr, net_addr_from_url_lookup, net_addr_url_str, net_host_lookup,
};
use renet_net::network::{NETSENDFLAG_FLUSH, NETSENDFLAG_VITAL, NETSTATE_ONLINE, NetChunk};
use renet_net::socket::{NetSocket, UdpNetSocket, net_udp_create_with_qos};
use renet_net::time::{time_freq, time_get};
use renet_net::{Connectivity, NetClient};
use renet_protocol::message::MsgPacker;
use renet_protocol::system::{
    MAX_INPUT_SIZE, MAX_SERVER_ADDRESSES, MSGFLAG_FLUSH, MSGFLAG_NOSEND, MSGFLAG_RECORD,
    MSGFLAG_VITAL, NETMSG_ENTERGAME, NETMSG_INFO, NETMSG_INPUT, NETMSG_RCON_AUTH, NETMSG_RCON_CMD,
    NETMSG_READY, NETMSG_REQUEST_MAP_DATA, SERVER_TICK_SPEED,
};
use renet_protocol::uuid::{UUID_ZEROED, Uuid, random_uuid};
use renet_snapshot::{SnapshotHolder, SnapshotStorage};

use crate::commands::{PendingQueue, SharedFlags};
use crate::fifo::Fifo;
use crate::graph::Graph;
use crate::input::EngineInput;
use crate::interfaces::{EngineGraphics, EngineSound, GameClient};
use crate::logger as log;
use crate::map::ClientMap;
use crate::sixup::{TranslationContext, player_flags_six_to_seven, repack_msg};
use crate::smooth_time::SmoothTime;
use crate::util::{
    ServerCapabilities, generate_timeout_code, secure_random_password, str_find_nocase,
};

/// `CLIENT_NETWORK_PRINT_COLOR`.
pub const CLIENT_NETWORK_PRINT_COLOR: ColorRGBA = ColorRGBA::new(0.7, 1.0, 0.7, 1.0);
/// `CLIENT_NETWORK_PRINT_ERROR_COLOR`.
pub const CLIENT_NETWORK_PRINT_ERROR_COLOR: ColorRGBA = ColorRGBA::new(1.0, 0.25, 0.25, 1.0);
const DEFAULT_COLOR: ColorRGBA = ColorRGBA::new(1.0, 1.0, 1.0, 1.0);

/// `IClient::CONN_*`.
pub const CONN_MAIN: usize = 0;
pub const CONN_DUMMY: usize = 1;
pub const CONN_CONTACT: usize = 2;
pub const NUM_CONNS: usize = 3;
/// `NUM_DUMMIES`.
pub const NUM_DUMMIES: usize = 2;

/// `RECORDER_*`.
pub const RECORDER_MANUAL: usize = 0;
pub const RECORDER_AUTO: usize = 1;
pub const RECORDER_RACE: usize = 2;
pub const RECORDER_REPLAYS: usize = 3;
pub const RECORDER_MAX: usize = 4;

/// `IClient::SNAP_*`.
pub const SNAP_CURRENT: usize = 0;
pub const SNAP_PREV: usize = 1;
pub const NUM_SNAPSHOT_TYPES: usize = 2;

/// Number of stored inputs per connection (`m_aInputs[..][200]`).
pub const INPUT_HISTORY: usize = 200;

/// `IClient::EClientState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ClientState {
    Offline = 0,
    Connecting,
    Loading,
    Online,
    DemoPlayback,
    Quitting,
    Restarting,
}

/// `IClient::ELoadingStateDetail`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadingStateDetail {
    Initial,
    LoadingMap,
    LoadingDemo,
    SendingReady,
    GettingReady,
}

/// `IClient::EInfoState`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InfoState {
    Loading,
    Success,
    Error,
}

/// `IClient::EConnectivity`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum UdpConnectivity {
    Unknown,
    Checking,
    Unreachable,
    Reachable,
    DifferingUdpTcpIpAddresses,
}

/// `SWarning`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    pub title: String,
    pub message: String,
    pub auto_hide: bool,
}

impl Warning {
    pub fn new(title: &str, message: &str) -> Self {
        Warning {
            title: title.to_owned(),
            message: message.to_owned(),
            auto_hide: true,
        }
    }
}

/// `IClient::CSnapItem` (`m_pData`/`m_DataSize` as a slice).
#[derive(Clone, Copy, Debug)]
pub struct SnapItem<'a> {
    pub type_: i32,
    pub id: i32,
    pub data: &'a [i32],
}

/// One stored input (`m_aInputs[..][..]`).
#[derive(Clone, Copy, Debug)]
pub struct InputEntry {
    /// the input data
    pub data: [i32; MAX_INPUT_SIZE as usize],
    /// the tick that the input is for
    pub tick: i32,
    /// prediction latency when we sent this input
    pub predicted_time: i64,
    /// prediction margin when we sent this input
    pub prediction_margin: i64,
    pub time: i64,
}

impl Default for InputEntry {
    fn default() -> Self {
        InputEntry {
            data: [0; MAX_INPUT_SIZE as usize],
            tick: 0,
            predicted_time: 0,
            prediction_margin: 0,
            time: 0,
        }
    }
}

/// `CClient::CMapDetails` (from `NETMSG_MAP_DETAILS`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapDetails {
    pub name: String,
    pub size: i32,
    pub crc: i32,
    pub sha256: [u8; 32],
    pub url: String,
}

/// Where `m_aapSnapshots[Conn][Type]` points: a holder in the snapshot
/// storage (by tick) or one of the two demo playback holders.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SnapRef {
    Stored(i32),
    Demo(usize),
}

/// The state of a running `save_replay` slicing job.
pub(crate) struct EditJob {
    pub job: Arc<dyn renet_engine::jobs::Job>,
    pub edit: Arc<Mutex<renet_demo::editor::DemoEdit>>,
}

/// Shared client socket QoS values (`net_iptos` / `net_tclass`) read by config save callbacks.
#[derive(Debug, Default)]
pub(crate) struct NetQosState {
    pub iptos: Cell<u32>,
    pub tclass: Cell<u32>,
}

/// `CClient`.
pub struct Client {
    // --- interfaces -------------------------------------------------------
    /// `IConsole`; its `config` is `g_Config`.
    pub console: Console,
    /// `IConfigManager`.
    pub config_manager: SharedConfigManager,
    /// `IStorage`.
    pub storage: Arc<Storage>,
    pub graphics: Box<dyn EngineGraphics>,
    pub sound: Box<dyn EngineSound>,
    pub input: Box<dyn EngineInput>,
    pub(crate) http: Option<Arc<Http>>,
    pub(crate) jobs: Arc<JobPool>,
    /// `IServerBrowser`.
    pub server_browser: Rc<RefCell<ServerBrowser>>,
    /// `IFavorites`.
    pub favorites: Rc<RefCell<Favorites>>,
    /// `IFriends` (friends and foes).
    pub friends: Rc<RefCell<Friends>>,
    pub foes: Rc<RefCell<Friends>>,
    pub(crate) demo_player: DemoPlayer,
    pub(crate) demo_recorders: Vec<DemoRecorder>,
    pub(crate) demo_recorders_sixup: Vec<DemoRecorder>,
    pub ghost_recorder: GhostRecorder,
    pub ghost_loader: GhostLoader,
    pub(crate) demo_storage: Arc<crate::demo_glue::DemoStorageAdapter>,
    pub(crate) demo_events: Rc<RefCell<VecDeque<crate::demo_glue::DemoEvent>>>,
    pub(crate) map: ClientMap,
    pub(crate) net_obj_handler: renet_protocol::game::NetObjHandler,

    // --- IClient protected state ------------------------------------------
    pub(crate) state: ClientState,
    pub(crate) loading_state_detail: LoadingStateDetail,
    pub(crate) state_start_time: i64,
    pub(crate) prev_game_tick: [i32; NUM_DUMMIES],
    pub(crate) cur_game_tick: [i32; NUM_DUMMIES],
    pub(crate) game_intra_tick: [f32; NUM_DUMMIES],
    pub(crate) game_tick_time: [f32; NUM_DUMMIES],
    pub(crate) game_intra_tick_since_prev: [f32; NUM_DUMMIES],
    pub(crate) pred_tick: [i32; NUM_DUMMIES],
    pub(crate) pred_intra_tick: [f32; NUM_DUMMIES],
    pub(crate) local_time: f32,
    pub(crate) global_time: f32,
    pub(crate) render_frame_time: f32,
    pub(crate) frame_time_average: f32,
    pub(crate) netstats_prev: renet_net::socket::NetStats,
    pub(crate) netstats_current: renet_net::socket::NetStats,
    pub(crate) netstats_last_update: i64,
    pub(crate) news: String,
    pub(crate) points: i32,
    pub(crate) reconnect_time: i64,
    pub translation_context: TranslationContext,

    // --- CClient ----------------------------------------------------------
    pub(crate) net: [NetClient; NUM_CONNS],
    pub(crate) net_sockets: [Option<Arc<UdpNetSocket>>; NUM_CONNS],
    pub(crate) net_qos: Rc<NetQosState>,
    pub(crate) snapshot_delta: SharedSnapshotDelta,
    pub(crate) snapshot_delta_sixup: SharedSnapshotDelta,
    pub(crate) connect_address_str: String,
    pub(crate) connection_id: Uuid,
    pub(crate) sixup: bool,
    pub(crate) have_global_tcp_addr: bool,
    pub(crate) global_tcp_addr: NetAddr,
    pub(crate) snapshot_parts: [u64; NUM_DUMMIES],
    pub(crate) local_start_time: i64,
    /// `cl_video_pausewithdemo` for the demo player's recorder glue.
    pub(crate) video_pause_with_demo: Arc<std::sync::atomic::AtomicBool>,
    pub(crate) global_start_time: i64,
    pub(crate) last_render_time: i64,
    pub(crate) snap_crc_errors: i32,
    pub(crate) auto_screenshot_recycle: bool,
    pub(crate) auto_stat_screenshot_recycle: bool,
    pub(crate) auto_csv_recycle: bool,
    pub(crate) editor_active: bool,
    pub(crate) ack_game_tick: [i32; NUM_DUMMIES],
    pub(crate) current_recv_tick: [i32; NUM_DUMMIES],
    pub(crate) rcon_authed: [i32; NUM_DUMMIES],
    pub(crate) rcon_username: String,
    pub(crate) rcon_password: String,
    pub(crate) use_temp_rcon_commands: i32,
    pub(crate) expected_rcon_commands: i32,
    pub(crate) got_rcon_commands: i32,
    pub(crate) password: String,
    pub(crate) send_password: bool,
    pub(crate) expected_maplist_entries: i32,
    pub(crate) maplist_entries: Vec<String>,
    pub(crate) version_str: String,
    pub(crate) ping_start_time: i64,
    pub(crate) timeout_codes: [String; NUM_DUMMIES],
    pub(crate) did_post_connect: [bool; NUM_DUMMIES],
    pub(crate) cmd_connect: String,
    pub(crate) cmd_play_demo: String,
    pub(crate) cmd_edit_map: String,

    // map download
    pub(crate) map_download_url: String,
    pub(crate) map_download_task: Option<Arc<HttpRequest>>,
    pub(crate) map_download_filename: String,
    pub(crate) map_download_filename_temp: String,
    pub(crate) map_download_name: String,
    pub(crate) map_download_file_temp: Option<File>,
    pub(crate) map_download_chunk: i32,
    pub(crate) map_download_crc: i32,
    pub(crate) map_download_amount: i32,
    pub(crate) map_download_total_size: i32,
    pub(crate) map_download_sha256: Option<[u8; 32]>,
    pub(crate) map_details: Option<MapDetails>,

    pub(crate) info_state: InfoState,
    pub(crate) ddnet_info_task: Option<Arc<HttpRequest>>,

    // time
    pub(crate) game_time: [SmoothTime; NUM_DUMMIES],
    pub(crate) predicted_time: SmoothTime,

    // input
    pub(crate) inputs: Box<[[InputEntry; INPUT_HISTORY]; NUM_DUMMIES]>,
    pub(crate) current_input: [usize; NUM_DUMMIES],
    pub(crate) last_dummy: bool,
    pub(crate) dummy_send_conn_info: bool,
    pub(crate) dummy_connecting: bool,
    pub(crate) dummy_connected: bool,
    pub(crate) last_dummy_connect_time: f32,
    pub(crate) dummy_reconnect_on_reload: bool,
    pub(crate) dummy_deactivate_on_reconnect: bool,

    // graphs
    pub(crate) inputtime_margin_graphs: [Graph; NUM_DUMMIES],
    pub(crate) gametime_margin_graphs: [Graph; NUM_DUMMIES],
    pub(crate) fps_graph: Graph,

    // snapshots
    pub(crate) snapshot_storage: [SnapshotStorage; NUM_DUMMIES],
    pub(crate) snapshots: [[Option<SnapRef>; NUM_SNAPSHOT_TYPES]; NUM_DUMMIES],
    pub(crate) received_snapshots: [i32; NUM_DUMMIES],
    pub(crate) snapshot_incoming_data: Vec<Vec<u8>>,
    pub(crate) snapshot_incoming_data_size: [i32; NUM_DUMMIES],
    pub(crate) demorec_holders: [SnapshotHolder; NUM_SNAPSHOT_TYPES],

    pub(crate) edit_jobs: VecDeque<EditJob>,

    pub(crate) can_receive_server_capabilities: bool,
    pub(crate) server_sent_capabilities: bool,
    pub(crate) server_capabilities: ServerCapabilities,

    pub(crate) current_server_info: ServerInfo,
    pub(crate) current_server_info_request_time: i64,
    pub(crate) current_server_ping_info_type: i32,
    pub(crate) current_server_ping_basic_token: i32,
    pub(crate) current_server_ping_token: i32,
    pub(crate) current_server_ping_uuid: Uuid,
    pub(crate) current_server_current_ping_time: i64,
    pub(crate) current_server_next_ping_time: i64,

    pub(crate) warnings: Mutex<Vec<Warning>>,
    pub(crate) quitting_warnings: Vec<Warning>,

    pub(crate) fifo: Fifo,
    pub(crate) benchmark_file: Option<File>,
    pub(crate) benchmark_stop_time: i64,
    pub(crate) checksum: crate::checksum::Checksum,

    // favorite command handling
    pub(crate) favorites_group: bool,
    pub(crate) favorites_group_allow_ping: bool,
    pub(crate) favorites_group_addresses: Vec<NetAddr>,

    pub(crate) automatic_dummy_name: String,
    pub(crate) dbg_stress_action_taken: i64,

    /// Console commands of the engine client waiting to run (see `commands`).
    pub(crate) pending: PendingQueue,
    pub(crate) flags: SharedFlags,
}

impl Client {
    /// `CClient()` + `RegisterInterfaces` + the interface wiring of
    /// `InitInterfaces` that does not need the game client.
    pub fn new(
        console: Console,
        config_manager: SharedConfigManager,
        storage: Arc<Storage>,
        graphics: Box<dyn EngineGraphics>,
        sound: Box<dyn EngineSound>,
        input: Box<dyn EngineInput>,
    ) -> Self {
        let now = time_get();
        let snapshot_delta: SharedSnapshotDelta =
            Arc::new(Mutex::new(renet_snapshot::SnapshotDelta::new()));
        let snapshot_delta_sixup: SharedSnapshotDelta =
            Arc::new(Mutex::new(renet_snapshot::SnapshotDelta::new()));
        let clock: Arc<dyn renet_demo::Clock> = Arc::new(crate::demo_glue::EngineClock);
        let demo_storage = Arc::new(crate::demo_glue::DemoStorageAdapter(storage.clone()));
        let recorders = |d: &SharedSnapshotDelta| {
            (0..RECORDER_MAX)
                .map(|_| DemoRecorder::new(d.clone(), false, clock.clone()))
                .collect::<Vec<_>>()
        };
        let random: Arc<dyn renet_net::random::RandomSource> =
            Arc::new(renet_net::random::SecureRandom);
        let demo_events = Rc::new(RefCell::new(VecDeque::new()));
        let mut demo_player = DemoPlayer::new(
            snapshot_delta.clone(),
            snapshot_delta_sixup.clone(),
            clock.clone(),
        );
        let video_pause_with_demo = Arc::new(std::sync::atomic::AtomicBool::new(true));
        demo_player.set_video(Some(Arc::new(crate::demo_glue::VideoGlue {
            pause_with_demo: video_pause_with_demo.clone(),
        })));
        {
            let events = demo_events.clone();
            demo_player.set_update_intra_times(Some(Box::new(
                move |info: &renet_demo::PlaybackInfo| {
                    events
                        .borrow_mut()
                        .push_back(crate::demo_glue::DemoEvent::IntraTimes(*info));
                },
            )));
        }
        let mut jobs = JobPool::new();
        jobs.init(
            std::thread::available_parallelism()
                .map_or(1, |n| n.get())
                .max(1),
        );

        let empty_holder = || SnapshotHolder {
            tick: -1,
            tagtime: 0,
            snap: renet_snapshot::Snapshot::empty(),
            alt_snap: Some(renet_snapshot::Snapshot::empty()),
        };

        let mut c = Client {
            console,
            config_manager,
            demo_storage: demo_storage.clone(),
            storage,
            graphics,
            sound,
            input,
            http: None,
            jobs: Arc::new(jobs),
            server_browser: Rc::new(RefCell::new(ServerBrowser::new(random))),
            favorites: Rc::new(RefCell::new(Favorites::new())),
            friends: Rc::new(RefCell::new(Friends::new(false))),
            foes: Rc::new(RefCell::new(Friends::new(true))),
            demo_player,
            demo_recorders: recorders(&snapshot_delta),
            demo_recorders_sixup: recorders(&snapshot_delta_sixup),
            ghost_recorder: GhostRecorder::new(demo_storage.clone()),
            ghost_loader: GhostLoader::new(demo_storage),
            demo_events,
            map: ClientMap::default(),
            net_obj_handler: renet_protocol::game::NetObjHandler::new(),
            state: ClientState::Offline,
            loading_state_detail: LoadingStateDetail::Initial,
            state_start_time: now,
            prev_game_tick: [0; 2],
            cur_game_tick: [0; 2],
            game_intra_tick: [0.0; 2],
            game_tick_time: [0.0; 2],
            game_intra_tick_since_prev: [0.0; 2],
            pred_tick: [0; 2],
            pred_intra_tick: [0.0; 2],
            local_time: 0.0,
            global_time: 0.0,
            render_frame_time: 0.0001,
            frame_time_average: 0.0001,
            netstats_prev: Default::default(),
            netstats_current: Default::default(),
            netstats_last_update: 0,
            news: String::new(),
            points: -1,
            reconnect_time: 0,
            translation_context: TranslationContext::default(),
            net: [
                NetClient::default(),
                NetClient::default(),
                NetClient::default(),
            ],
            net_sockets: [None, None, None],
            net_qos: Rc::new(NetQosState::default()),
            snapshot_delta,
            snapshot_delta_sixup,
            connect_address_str: String::new(),
            connection_id: UUID_ZEROED,
            sixup: false,
            have_global_tcp_addr: false,
            global_tcp_addr: NetAddr::default(),
            snapshot_parts: [0; 2],
            local_start_time: 0,
            video_pause_with_demo,
            global_start_time: 0,
            last_render_time: now,
            snap_crc_errors: 0,
            auto_screenshot_recycle: false,
            auto_stat_screenshot_recycle: false,
            auto_csv_recycle: false,
            editor_active: false,
            ack_game_tick: [-1; 2],
            current_recv_tick: [0; 2],
            rcon_authed: [0; 2],
            rcon_username: String::new(),
            rcon_password: String::new(),
            use_temp_rcon_commands: 0,
            expected_rcon_commands: -1,
            got_rcon_commands: 0,
            password: String::new(),
            send_password: false,
            expected_maplist_entries: -1,
            maplist_entries: Vec::new(),
            version_str: "0".to_owned(),
            ping_start_time: 0,
            timeout_codes: [String::new(), String::new()],
            did_post_connect: [false; 2],
            cmd_connect: String::new(),
            cmd_play_demo: String::new(),
            cmd_edit_map: String::new(),
            map_download_url: String::new(),
            map_download_task: None,
            map_download_filename: String::new(),
            map_download_filename_temp: String::new(),
            map_download_name: String::new(),
            map_download_file_temp: None,
            map_download_chunk: 0,
            map_download_crc: 0,
            map_download_amount: -1,
            map_download_total_size: -1,
            map_download_sha256: None,
            map_details: None,
            info_state: InfoState::Error,
            ddnet_info_task: None,
            game_time: [SmoothTime::default(); 2],
            predicted_time: SmoothTime::default(),
            inputs: Box::new([[InputEntry::default(); INPUT_HISTORY]; NUM_DUMMIES]),
            current_input: [0; 2],
            last_dummy: false,
            dummy_send_conn_info: false,
            dummy_connecting: false,
            dummy_connected: false,
            last_dummy_connect_time: 0.0,
            dummy_reconnect_on_reload: false,
            dummy_deactivate_on_reconnect: false,
            inputtime_margin_graphs: [Graph::new(128, 2, true), Graph::new(128, 2, true)],
            gametime_margin_graphs: [Graph::new(128, 2, true), Graph::new(128, 2, true)],
            fps_graph: Graph::new(4096, 0, true),
            snapshot_storage: [SnapshotStorage::new(), SnapshotStorage::new()],
            snapshots: [[None; 2]; 2],
            received_snapshots: [0; 2],
            snapshot_incoming_data: vec![vec![0u8; renet_snapshot::MAX_SIZE]; NUM_DUMMIES],
            snapshot_incoming_data_size: [0; 2],
            demorec_holders: [empty_holder(), empty_holder()],
            edit_jobs: VecDeque::new(),
            can_receive_server_capabilities: false,
            server_sent_capabilities: false,
            server_capabilities: ServerCapabilities::default(),
            current_server_info: ServerInfo::default(),
            current_server_info_request_time: -1,
            current_server_ping_info_type: -1,
            current_server_ping_basic_token: -1,
            current_server_ping_token: -1,
            current_server_ping_uuid: UUID_ZEROED,
            current_server_current_ping_time: -1,
            current_server_next_ping_time: -1,
            warnings: Mutex::new(Vec::new()),
            quitting_warnings: Vec::new(),
            fifo: Fifo::default(),
            benchmark_file: None,
            benchmark_stop_time: 0,
            checksum: crate::checksum::Checksum::default(),
            favorites_group: false,
            favorites_group_allow_ping: false,
            favorites_group_addresses: Vec::new(),
            automatic_dummy_name: String::new(),
            dbg_stress_action_taken: 0,
            pending: PendingQueue::default(),
            flags: SharedFlags::default(),
        };
        for g in &mut c.game_time {
            g.init(0, now);
        }
        c.predicted_time.init(0, now);
        c
    }

    // ----- quick access -----------------------------------------------------

    /// `g_Config`.
    pub fn config(&self) -> &Config {
        &self.console.config
    }

    /// Merges the `gfx_*` variables with the graphics frontend's copy (see
    /// [`crate::EngineGraphics::sync_config`]).
    pub fn sync_graphics_config(&mut self) {
        self.graphics.sync_config(&mut self.console.config);
    }

    /// `Engine()` job pool (`Engine()->AddJob`).
    pub fn jobs(&self) -> &Arc<JobPool> {
        &self.jobs
    }

    /// `Http()`, once initialized.
    pub fn http(&self) -> Option<&Arc<Http>> {
        self.http.as_ref()
    }

    /// The demo storage (`IDemoPlayer`'s view of `IStorage`).
    pub fn demo_storage(&self) -> Arc<crate::demo_glue::DemoStorageAdapter> {
        self.demo_storage.clone()
    }

    pub fn config_mut(&mut self) -> &mut Config {
        &mut self.console.config
    }

    /// `g_Config.m_ClDummy` as an index.
    pub fn cl_dummy(&self) -> usize {
        (self.console.config.cl_dummy != 0) as usize
    }

    pub(crate) fn print(&self, level: i32, from: &str, s: &str) {
        self.console.print(level, from, s, DEFAULT_COLOR);
    }

    pub(crate) fn print_color(&self, level: i32, from: &str, s: &str, color: ColorRGBA) {
        self.console.print(level, from, s, color);
    }

    /// `State()`.
    pub fn state(&self) -> ClientState {
        self.state
    }
    /// `LoadingStateDetail()`.
    pub fn loading_state_detail(&self) -> LoadingStateDetail {
        self.loading_state_detail
    }
    /// `SetLoadingStateDetail`.
    pub fn set_loading_state_detail(&mut self, detail: LoadingStateDetail) {
        self.loading_state_detail = detail;
    }
    /// `StateStartTime()`.
    pub fn state_start_time(&self) -> i64 {
        self.state_start_time
    }
    /// `PrevGameTick(Conn)`.
    pub fn prev_game_tick(&self, conn: usize) -> i32 {
        self.prev_game_tick[conn]
    }
    /// `GameTick(Conn)`.
    pub fn game_tick(&self, conn: usize) -> i32 {
        self.cur_game_tick[conn]
    }
    /// `PredGameTick(Conn)`.
    pub fn pred_game_tick(&self, conn: usize) -> i32 {
        self.pred_tick[conn]
    }
    /// `IntraGameTick(Conn)`.
    pub fn intra_game_tick(&self, conn: usize) -> f32 {
        self.game_intra_tick[conn]
    }
    /// `PredIntraGameTick(Conn)`.
    pub fn pred_intra_game_tick(&self, conn: usize) -> f32 {
        self.pred_intra_tick[conn]
    }
    /// `IntraGameTickSincePrev(Conn)`.
    pub fn intra_game_tick_since_prev(&self, conn: usize) -> f32 {
        self.game_intra_tick_since_prev[conn]
    }
    /// `GameTickTime(Conn)`.
    pub fn game_tick_time(&self, conn: usize) -> f32 {
        self.game_tick_time[conn]
    }
    /// `GameTickSpeed()`.
    pub fn game_tick_speed(&self) -> i32 {
        SERVER_TICK_SPEED
    }
    /// `LocalTime()`.
    pub fn local_time(&self) -> f32 {
        self.local_time
    }
    /// `GlobalTime()`.
    pub fn global_time(&self) -> f32 {
        self.global_time
    }
    /// `RenderFrameTime()`.
    pub fn render_frame_time(&self) -> f32 {
        self.render_frame_time
    }
    /// `FrameTimeAverage()`.
    pub fn frame_time_average(&self) -> f32 {
        self.frame_time_average
    }
    /// `News()`.
    pub fn news(&self) -> &str {
        &self.news
    }
    /// `Points()`.
    pub fn points(&self) -> i32 {
        self.points
    }
    /// `ReconnectTime()`.
    pub fn reconnect_time(&self) -> i64 {
        self.reconnect_time
    }
    /// `SetReconnectTime`.
    pub fn set_reconnect_time(&mut self, t: i64) {
        self.reconnect_time = t;
    }
    /// `IsSixup()`.
    pub fn is_sixup(&self) -> bool {
        self.sixup
    }
    /// The loaded map (`GameClient()->Map()` upstream).
    pub fn map(&self) -> &ClientMap {
        &self.map
    }
    pub fn map_mut(&mut self) -> &mut ClientMap {
        &mut self.map
    }
    /// `ServerInfo()`.
    pub fn server_info(&self) -> &ServerInfo {
        &self.current_server_info
    }
    /// `ServerCapAnyPlayerFlag()`.
    pub fn server_cap_any_player_flag(&self) -> bool {
        self.server_capabilities.any_player_flag
    }
    /// The server capabilities (`m_ServerCapabilities`).
    pub fn server_capabilities(&self) -> &ServerCapabilities {
        &self.server_capabilities
    }
    /// `ServerAddress()`.
    pub fn server_address(&self) -> NetAddr {
        *self.net[CONN_MAIN].server_address()
    }
    /// `ConnectAddressString()`.
    pub fn connect_address_string(&self) -> &str {
        &self.connect_address_str
    }
    /// `MapDownloadName()`.
    pub fn map_download_name(&self) -> &str {
        &self.map_download_name
    }
    /// `MapDownloadAmount()`.
    pub fn map_download_amount(&self) -> i32 {
        match &self.map_download_task {
            None => self.map_download_amount,
            Some(t) => t.current() as i32,
        }
    }
    /// `MapDownloadTotalsize()`.
    pub fn map_download_total_size(&self) -> i32 {
        match &self.map_download_task {
            None => self.map_download_total_size,
            Some(t) => t.size() as i32,
        }
    }
    /// `RconAuthed()`.
    pub fn rcon_authed(&self) -> bool {
        self.rcon_authed[self.cl_dummy()] != 0
    }
    /// `UseTempRconCommands()`.
    pub fn use_temp_rcon_commands(&self) -> bool {
        self.use_temp_rcon_commands != 0
    }
    /// `ReceivingRconCommands()`.
    pub fn receiving_rcon_commands(&self) -> bool {
        self.expected_rcon_commands > 0
    }
    /// `ReceivingMaplist()`.
    pub fn receiving_maplist(&self) -> bool {
        self.expected_maplist_entries > 0
    }
    /// `MaplistEntries()`.
    pub fn maplist_entries(&self) -> &[String] {
        &self.maplist_entries
    }
    /// `InfoState()`.
    pub fn info_state(&self) -> InfoState {
        self.info_state
    }
    /// `LatestVersion()`.
    pub fn latest_version(&self) -> &str {
        &self.version_str
    }
    /// `DummyConnected()`.
    pub fn dummy_connected(&self) -> bool {
        self.dummy_connected
    }
    /// `DummyConnecting()`.
    pub fn dummy_connecting(&self) -> bool {
        self.dummy_connecting
    }
    /// `DummyAllowed()`.
    pub fn dummy_allowed(&self) -> bool {
        self.server_capabilities.allow_dummy
    }
    /// `DummyConnectingDelayed()`.
    pub fn dummy_connecting_delayed(&self) -> bool {
        !self.dummy_connected()
            && !self.dummy_connecting()
            && self.last_dummy_connect_time > 0.0
            && self.last_dummy_connect_time + 5.0 > self.global_time()
    }
    /// `ErrorString()`.
    pub fn error_string(&self) -> &str {
        self.net[CONN_MAIN].error_string()
    }
    /// The demo player (`IDemoPlayer`).
    pub fn demo_player(&self) -> &DemoPlayer {
        &self.demo_player
    }
    pub fn demo_player_mut(&mut self) -> &mut DemoPlayer {
        &mut self.demo_player
    }
    /// The network client of a connection.
    pub fn net_client(&self, conn: usize) -> &NetClient {
        &self.net[conn]
    }

    /// `SnapshotDelta()`.
    pub(crate) fn snapshot_delta_active(&self) -> &SharedSnapshotDelta {
        if self.is_sixup() {
            &self.snapshot_delta_sixup
        } else {
            &self.snapshot_delta
        }
    }

    /// `DemoRecorders()`.
    pub(crate) fn demo_recorders_mut(&mut self) -> &mut [DemoRecorder] {
        if self.sixup {
            &mut self.demo_recorders_sixup
        } else {
            &mut self.demo_recorders
        }
    }

    /// `DemoRecorder(Recorder)`.
    pub fn demo_recorder(&self, recorder: usize) -> &DemoRecorder {
        if self.sixup {
            &self.demo_recorders_sixup[recorder]
        } else {
            &self.demo_recorders[recorder]
        }
    }

    pub fn demo_recorder_mut(&mut self, recorder: usize) -> &mut DemoRecorder {
        &mut self.demo_recorders_mut()[recorder]
    }

    // ----- send functions ---------------------------------------------------

    /// `SendMsg(Conn, pMsg, Flags)`.
    pub fn send_msg(&mut self, conn: usize, msg: &MsgPacker, flags: i32) -> i32 {
        if self.state() == ClientState::Offline {
            return 0;
        }

        // repack message (inefficient)
        let Some(pack) = repack_msg(msg, self.is_sixup()) else {
            return 0;
        };

        let mut packet = NetChunk {
            client_id: 0,
            data: pack.data().to_vec(),
            ..Default::default()
        };
        if flags & MSGFLAG_VITAL != 0 {
            packet.flags |= NETSENDFLAG_VITAL;
        }
        if flags & MSGFLAG_FLUSH != 0 {
            packet.flags |= NETSENDFLAG_FLUSH;
        }

        if flags & MSGFLAG_RECORD != 0 && conn == self.cl_dummy() {
            for recorder in self.demo_recorders_mut() {
                if recorder.is_recording() {
                    recorder.record_message(&packet.data);
                }
            }
        }

        if flags & MSGFLAG_NOSEND == 0 {
            self.net[conn].send(&packet);
        }
        0
    }

    /// `SendMsgActive`: via the currently active connection (main/dummy).
    pub fn send_msg_active(&mut self, msg: &MsgPacker, flags: i32) -> i32 {
        self.send_msg(self.cl_dummy(), msg, flags)
    }

    /// `SendPackMsg(Conn, pMsg, Flags, NoTranslate)`.
    pub fn send_pack_msg<T: renet_protocol::NetMessage>(
        &mut self,
        conn: usize,
        msg: &T,
        flags: i32,
        no_translate: bool,
    ) -> i32 {
        let mut packer = MsgPacker::new(T::MSG_ID, false, no_translate);
        if msg.pack(&mut packer) {
            return -1;
        }
        self.send_msg(conn, &packer, flags)
    }

    /// `SendPackMsgActive`.
    pub fn send_pack_msg_active<T: renet_protocol::NetMessage>(
        &mut self,
        msg: &T,
        flags: i32,
        no_translate: bool,
    ) -> i32 {
        self.send_pack_msg(self.cl_dummy(), msg, flags, no_translate)
    }

    /// `SendInfo(Conn)`.
    pub fn send_info(&mut self, gc: &dyn GameClient, conn: usize) {
        let mut ver = MsgPacker::new(renet_protocol::ex::NETMSG_CLIENTVER, true, false);
        ver.add_raw(&self.connection_id.0);
        ver.add_int(gc.ddnet_version());
        ver.add_string(&gc.ddnet_version_str());
        self.send_msg(conn, &ver, MSGFLAG_VITAL);

        if self.is_sixup() {
            let mut msg = MsgPacker::new(NETMSG_INFO, true, false);
            msg.add_string_ex(
                renet_protocol::version::GAME_NETVERSION7.as_bytes(),
                128,
                true,
            );
            let pw = self.config().password.clone();
            msg.add_string(&pw);
            msg.add_int(gc.client_version7());
            self.send_msg(conn, &msg, MSGFLAG_VITAL | MSGFLAG_FLUSH);
            return;
        }

        let mut msg = MsgPacker::new(NETMSG_INFO, true, false);
        msg.add_string(gc.net_version());
        let pw = self.password.clone();
        msg.add_string(&pw);
        self.send_msg(conn, &msg, MSGFLAG_VITAL | MSGFLAG_FLUSH);
    }

    /// `SendEnterGame(Conn)`.
    pub fn send_enter_game(&mut self, conn: usize) {
        let msg = MsgPacker::new(NETMSG_ENTERGAME, true, false);
        self.send_msg(conn, &msg, MSGFLAG_VITAL | MSGFLAG_FLUSH);
    }

    /// `SendReady(Conn)`.
    pub fn send_ready(&mut self, conn: usize) {
        let msg = MsgPacker::new(NETMSG_READY, true, false);
        self.send_msg(conn, &msg, MSGFLAG_VITAL | MSGFLAG_FLUSH);
    }

    /// `SendMapRequest()`.
    pub(crate) fn send_map_request(&mut self) {
        assert!(
            self.map_download_file_temp.is_none(),
            "Map download already in progress"
        );
        self.map_download_file_temp = self
            .storage
            .open_file(
                &self.map_download_filename_temp,
                renet_engine::storage::IOFLAG_WRITE,
                renet_engine::storage::TYPE_SAVE,
            )
            .map(|(f, _)| f);
        if self.is_sixup() {
            let msg = MsgPacker::new(renet_protocol::system7::NETMSG_REQUEST_MAP_DATA, true, true);
            self.send_msg(CONN_MAIN, &msg, MSGFLAG_VITAL | MSGFLAG_FLUSH);
        } else {
            let mut msg = MsgPacker::new(NETMSG_REQUEST_MAP_DATA, true, false);
            msg.add_int(self.map_download_chunk);
            self.send_msg(CONN_MAIN, &msg, MSGFLAG_VITAL | MSGFLAG_FLUSH);
        }
    }

    /// `RconAuth(pName, pPassword, Dummy)`.
    pub fn rcon_auth(&mut self, name: &str, password: &str, dummy: usize) {
        if self.rcon_authed[dummy] != 0 {
            return;
        }
        // m_aRconUsername[64], m_aRconPassword[sizeof(sv_rcon_password)]
        self.rcon_username = renet_console::cstr::copy_trunc_str(name, 64);
        self.rcon_password = renet_console::cstr::copy_trunc_str(password, 128);

        if self.is_sixup() {
            let mut msg7 = MsgPacker::new(renet_protocol::system7::NETMSG_RCON_AUTH, true, true);
            msg7.add_string(password);
            self.send_msg(dummy, &msg7, MSGFLAG_VITAL);
            return;
        }

        let mut msg = MsgPacker::new(NETMSG_RCON_AUTH, true, false);
        msg.add_string(name);
        msg.add_string(password);
        msg.add_int(1);
        self.send_msg(dummy, &msg, MSGFLAG_VITAL);
    }

    /// `Rcon(pCmd)`.
    pub fn rcon(&mut self, cmd: &str) {
        let mut msg = MsgPacker::new(NETMSG_RCON_CMD, true, false);
        msg.add_string(cmd);
        self.send_msg_active(&msg, MSGFLAG_VITAL);
    }

    /// `ServerBrowser()->Refresh(Type, Force)`.
    pub fn server_browser_refresh(&mut self, ty: i32, force: bool) {
        let b = self.server_browser.clone();
        let mut host = crate::run::BrowserHostImpl::new(self);
        b.borrow_mut().refresh(ty, force, &mut host);
    }

    /// `ServerBrowser()->CommunityCache().Update(Force)`.
    pub fn server_browser_community_cache_update(&mut self, force: bool) {
        let b = self.server_browser.clone();
        let mut host = crate::run::BrowserHostImpl::new(self);
        b.borrow_mut().community_cache_update(force, &mut host);
    }

    /// `GotRconCommandsPercentage()`.
    pub fn got_rcon_commands_percentage(&self) -> f32 {
        if self.expected_rcon_commands <= 0 || self.got_rcon_commands > self.expected_rcon_commands
        {
            return -1.0;
        }
        self.got_rcon_commands as f32 / self.expected_rcon_commands as f32
    }

    /// `GotMaplistPercentage()`.
    pub fn got_maplist_percentage(&self) -> f32 {
        if self.expected_maplist_entries <= 0
            || self.maplist_entries.len() > self.expected_maplist_entries as usize
        {
            return -1.0;
        }
        self.maplist_entries.len() as f32 / self.expected_maplist_entries as f32
    }

    /// `ConnectionProblems()`.
    pub fn connection_problems(&self) -> bool {
        self.net[self.cl_dummy()].got_problems(
            self.max_latency_ticks() as i64 * time_freq() / self.game_tick_speed() as i64,
        )
    }

    /// `SendInput()`.
    pub fn send_input(&mut self, gc: &mut dyn GameClient) {
        let now = time_get();
        let cl_dummy = self.cl_dummy();
        if self.pred_tick[cl_dummy] <= 0 {
            return;
        }

        let mut force = false;
        // fetch input
        for dummy in 0..NUM_DUMMIES {
            if !self.dummy_connected() && dummy != 0 {
                break;
            }
            let i = self.cl_dummy() ^ dummy;
            let cur = self.current_input[i];
            let mut data = self.inputs[i][cur].data;
            let size = gc.on_snap_input(self, &mut data, dummy != 0, force);
            self.inputs[i][cur].data = data;

            if size != 0 {
                let cl_dummy = self.cl_dummy();
                // pack input
                let mut msg = MsgPacker::new(NETMSG_INPUT, true, false);
                msg.add_int(self.ack_game_tick[i]);
                msg.add_int(self.pred_tick[cl_dummy]);
                msg.add_int(size);

                let margin = self.prediction_margin() as i64 * time_freq() / 1000;
                let entry = &mut self.inputs[i][cur];
                entry.tick = self.pred_tick[cl_dummy];
                entry.predicted_time = self.predicted_time.get(now);
                entry.prediction_margin = margin;
                entry.time = now;

                // pack it
                const FLAGS_OFFSET: usize =
                    std::mem::offset_of!(renet_protocol::game::NetObjPlayerInput, player_flags) / 4;
                for k in 0..(size / 4) as usize {
                    let v = self.inputs[i][cur].data[k];
                    if k == FLAGS_OFFSET && self.is_sixup() {
                        msg.add_int(player_flags_six_to_seven(v));
                    } else {
                        msg.add_int(v);
                    }
                }

                self.current_input[i] += 1;
                self.current_input[i] %= INPUT_HISTORY;

                self.send_msg(i, &msg, MSGFLAG_FLUSH);
                // ugly workaround for dummy. we need to send input with dummy to prevent
                // prediction time resets. but if we do it too often, then it's
                // impossible to use grenade with frozen dummy that gets hammered...
                if self.config().cl_dummy_copy_moves != 0
                    || !self.current_input[i].is_multiple_of(2)
                {
                    force = true;
                }
            }
        }
    }

    /// `GetInput(Tick, IsDummy)`: the newest stored input for a tick at or
    /// before `tick`.
    pub fn get_input(&self, tick: i32, is_dummy: bool) -> Option<&[i32; MAX_INPUT_SIZE as usize]> {
        let d = (is_dummy as usize) ^ self.cl_dummy();
        let mut best: Option<usize> = None;
        for i in 0..INPUT_HISTORY {
            let e = &self.inputs[d][i];
            if e.tick != -1
                && e.tick <= tick
                && best.is_none_or(|b| self.inputs[d][b].tick < e.tick)
            {
                best = Some(i);
            }
        }
        best.map(|b| &self.inputs[d][b].data)
    }

    // ----- state handling ---------------------------------------------------

    /// `SetState(State)`.
    pub fn set_state(&mut self, gc: &mut dyn GameClient, state: ClientState) {
        if self.state == ClientState::Quitting || self.state == ClientState::Restarting {
            return;
        }
        if self.state == state {
            return;
        }

        if self.config().debug != 0 {
            self.print(
                OUTPUT_LEVEL_DEBUG,
                "client",
                &format!(
                    "state change. last={} current={}",
                    self.state as i32, state as i32
                ),
            );
        }

        let old_state = self.state;
        self.state = state;

        self.state_start_time = time_get();
        gc.on_state_change(self, self.state, old_state);

        if state == ClientState::Offline && self.reconnect_time == 0 {
            let err = self.error_string().to_owned();
            let cfg = self.config();
            if cfg.cl_reconnect_full > 0
                && (str_find_nocase(&err, "full") || str_find_nocase(&err, "reserved"))
            {
                self.reconnect_time = time_get() + time_freq() * cfg.cl_reconnect_full as i64;
            } else if cfg.cl_reconnect_timeout > 0
                && (str_find_nocase(&err, "Timeout")
                    || str_find_nocase(&err, "Too weak connection"))
            {
                self.reconnect_time = time_get() + time_freq() * cfg.cl_reconnect_timeout as i64;
            }
        }
        // Discord()/Steam()->SetGameInfo/ClearGameInfo: no Discord or Steam
        // integration in ReNet.
    }

    /// `OnEnterGame(Dummy)`: called when the map is loaded and we should
    /// init for a new round.
    pub(crate) fn on_enter_game(&mut self, gc: &mut dyn GameClient, dummy: usize) {
        let now = time_get();
        // reset input
        for e in self.inputs[dummy].iter_mut() {
            e.tick = -1;
        }
        self.current_input[dummy] = 0;

        // reset snapshots
        self.snapshots[dummy] = [None; 2];
        self.snapshot_storage[dummy].purge_all();
        self.received_snapshots[dummy] = 0;
        self.snapshot_parts[dummy] = 0;
        self.snapshot_incoming_data_size[dummy] = 0;
        self.snap_crc_errors = 0;
        // Also make gameclient aware that snapshots have been purged
        gc.invalidate_snapshot(self);

        // reset times
        self.ack_game_tick[dummy] = -1;
        self.current_recv_tick[dummy] = 0;
        self.prev_game_tick[dummy] = 0;
        self.cur_game_tick[dummy] = 0;
        self.game_intra_tick[dummy] = 0.0;
        self.game_tick_time[dummy] = 0.0;
        self.game_intra_tick_since_prev[dummy] = 0.0;
        self.pred_tick[dummy] = 0;
        self.pred_intra_tick[dummy] = 0.0;
        self.game_time[dummy].init(0, now);
        self.predicted_time.init(0, now);

        if dummy == 0 {
            self.last_dummy_connect_time = 0.0;
        }

        gc.on_enter_game(self);
    }

    /// `EnterGame(Conn)`.
    pub fn enter_game(&mut self, gc: &mut dyn GameClient, conn: usize) {
        if self.state() == ClientState::DemoPlayback {
            return;
        }
        self.did_post_connect[conn] = false;

        // now we will wait for two snapshots to finish the connection
        self.send_enter_game(conn);
        self.on_enter_game(gc, conn);

        self.server_info_request(); // fresh one for timeout protection
        self.current_server_next_ping_time = time_get() + time_freq() / 2;
    }

    /// `OnPostConnect(Conn)`: called once after being ingame for 1 second.
    pub(crate) fn on_post_connect(&mut self, conn: usize) {
        if !self.server_capabilities.chat_timeout_code {
            return;
        }
        let cfg = self.config();
        let mut msg = if cfg.cl_run_on_join.is_empty()
            && cfg.dummy_default_eyes == 0
            && cfg.player_default_eyes == 0
        {
            format!("/timeout {}", self.timeout_codes[conn])
        } else {
            format!("/mc;timeout {}", self.timeout_codes[conn])
        };
        if cfg.dummy_default_eyes != 0 || cfg.player_default_eyes != 0 {
            let emote = if conn == CONN_DUMMY {
                cfg.dummy_default_eyes
            } else {
                cfg.player_default_eyes
            };
            if emote != renet_protocol::game::EMOTE_NORMAL {
                const EMOTE_NAMES: [&str; 5] = ["pain", "happy", "surprise", "angry", "blink"];
                msg.push(';');
                msg.push_str(&renet_console::cstr::copy_trunc_str(
                    &format!(
                        "emote {} {}",
                        EMOTE_NAMES[(emote - 1) as usize],
                        cfg.cl_eye_duration
                    ),
                    32,
                ));
            }
        }
        if !cfg.cl_run_on_join.is_empty() {
            msg.push(';');
            msg.push_str(&cfg.cl_run_on_join);
        }
        let msg = renet_console::cstr::copy_trunc_str(&msg, 256);
        if self.is_sixup() {
            let m7 = renet_protocol::game7::NetMsgClSay {
                mode: renet_protocol::game7::CHAT_ALL,
                target: -1,
                message: msg,
            };
            self.send_pack_msg(conn, &m7, MSGFLAG_VITAL, true);
        } else {
            let m = renet_protocol::game::NetMsgClSay {
                team: 0,
                message: msg,
            };
            let mut packer = MsgPacker::for_msg::<renet_protocol::game::NetMsgClSay>(false, false);
            renet_protocol::NetMessage::pack(&m, &mut packer);
            self.send_msg(conn, &packer, MSGFLAG_VITAL);
        }
    }

    /// `GenerateTimeoutSeed()`.
    pub fn generate_timeout_seed(&mut self) {
        self.console.config.cl_timeout_seed = secure_random_password(16);
    }

    /// `GenerateTimeoutCodes(pAddrs, NumAddrs)`.
    pub(crate) fn generate_timeout_codes(&mut self, addrs: &[NetAddr]) {
        if self.config().cl_timeout_seed.is_empty() {
            self.generate_timeout_seed();
        }
        for dummy in 0..NUM_DUMMIES {
            self.timeout_codes[dummy] =
                generate_timeout_code(&self.config().cl_timeout_seed, addrs, dummy != 0);
            log::debug(
                "client",
                &format!(
                    "timeout code '{}' ({})",
                    self.timeout_codes[dummy],
                    if dummy == 0 { "normal" } else { "dummy" }
                ),
            );
        }
    }

    /// `Connect(pAddress, pPassword)`.
    pub fn connect(&mut self, gc: &mut dyn GameClient, address: &str, password: Option<&str>) {
        // Disconnect will not change the state if we are already quitting/restarting
        if self.state == ClientState::Quitting || self.state == ClientState::Restarting {
            return;
        }
        self.disconnect(gc);
        assert!(
            self.state == ClientState::Offline,
            "Disconnect must ensure that client is offline"
        );

        let last_addr = self.server_address();
        // m_aConnectAddressStr[MAX_SERVER_ADDRESSES * NETADDR_MAXSTRSIZE]
        self.connect_address_str = renet_console::cstr::copy_trunc_str(
            address,
            MAX_SERVER_ADDRESSES as usize * crate::sixup::NETADDR_MAXSTRSIZE,
        );

        self.print_color(
            OUTPUT_LEVEL_STANDARD,
            "client",
            &format!("connecting to '{}'", self.connect_address_str),
            CLIENT_NETWORK_PRINT_COLOR,
        );

        let mut connect_addrs: Vec<NetAddr> = Vec::new();
        let mut only_sixup = true;
        let bytes = address.as_bytes();
        let mut pos = Some(0usize);
        while let Some(start) = pos {
            let (token, after) = renet_console::binds::str_next_token(bytes, start, b',', 128);
            if after.is_none() {
                break;
            }
            pos = after;
            let buffer = String::from_utf8_lossy(&token).into_owned();
            let Some(mut next_addr) =
                net_addr_from_url_lookup(&buffer, self.net[CONN_MAIN].net_type())
            else {
                log::error("client", &format!("could not find address of {buffer}"));
                continue;
            };
            if next_addr.type_ & NETTYPE_WEBSOCKET_TLS != 0 {
                log::error(
                    "client",
                    "secure websockets (ddnet-20+wss://) are not supported by this client",
                );
                continue;
            }
            if next_addr.type_ & (NETTYPE_WEBSOCKET_IPV4 | NETTYPE_WEBSOCKET_IPV6) != 0
                && self.net[CONN_MAIN].net_type()
                    & (NETTYPE_WEBSOCKET_IPV4 | NETTYPE_WEBSOCKET_IPV6)
                    == 0
            {
                log::error(
                    "client",
                    "websockets (ddnet-20+ws://) are not supported by this client",
                );
                continue;
            }
            let sixup = next_addr.type_ & NETTYPE_TW7 != 0;
            if connect_addrs.len() == MAX_SERVER_ADDRESSES as usize {
                log::warn(
                    "client",
                    &format!("too many connect addresses, ignoring {buffer}"),
                );
                continue;
            }
            if next_addr.port == 0 {
                next_addr.port = 8303;
            }
            if !sixup {
                only_sixup = false;
            }
            log::debug(
                "client",
                &format!(
                    "resolved connect address '{buffer}' to {}",
                    net_addr_url_str(&next_addr, true)
                ),
            );
            if next_addr == last_addr {
                self.send_password = true;
            }
            connect_addrs.push(next_addr);
        }

        if connect_addrs.is_empty() {
            log::error("client", "could not find any connect address");
            let msg = format!(
                "Could not resolve connect address '{}'. See local console for details.",
                self.connect_address_str
            );
            let mut warning = Warning::new("Connect address error", &msg);
            warning.auto_hide = false;
            self.add_warning(warning);
            return;
        }

        self.connection_id = random_uuid();
        self.server_info_request();

        if self.send_password {
            self.password = self.config().password.clone();
            self.send_password = false;
        } else if let Some(pw) = password {
            self.password = renet_console::cstr::copy_trunc_str(pw, 256);
        } else {
            self.password.clear();
        }

        self.can_receive_server_capabilities = true;

        self.sixup = only_sixup;
        if self.sixup {
            self.net[CONN_MAIN].connect7(&connect_addrs);
        } else {
            self.net[CONN_MAIN].connect(&connect_addrs);
        }

        self.net[CONN_MAIN].refresh_stun();
        self.set_state(gc, ClientState::Connecting);

        self.inputtime_margin_graphs[CONN_MAIN].init(-150.0, 150.0);
        self.gametime_margin_graphs[CONN_MAIN].init(-150.0, 150.0);

        self.generate_timeout_codes(&connect_addrs);
    }

    /// `DisconnectWithReason(pReason)`.
    pub fn disconnect_with_reason(&mut self, gc: &mut dyn GameClient, reason: Option<&str>) {
        let reason = reason.filter(|r| !r.is_empty());

        self.dummy_disconnect(gc, reason);

        self.print_color(
            OUTPUT_LEVEL_STANDARD,
            "client",
            &format!("disconnecting. reason='{}'", reason.unwrap_or("unknown")),
            CLIENT_NETWORK_PRINT_COLOR,
        );

        // stop demo playback and recorder; make sure to remove replay tmp demo
        self.demo_player.stop("");
        for recorder in 0..RECORDER_MAX {
            self.demo_recorder_stop(recorder);
        }

        self.rcon_authed[0] = 0;
        // Make sure to clear credentials completely from memory
        self.rcon_username.clear();
        self.rcon_password.clear();
        self.map_details = None;
        self.server_sent_capabilities = false;
        self.use_temp_rcon_commands = 0;
        self.expected_rcon_commands = -1;
        self.got_rcon_commands = 0;
        self.console.deregister_temp_all();
        self.expected_maplist_entries = -1;
        self.maplist_entries.clear();
        gc.force_update_console_remote_completion_suggestions(self);
        self.net[CONN_MAIN].disconnect(reason);
        self.set_state(gc, ClientState::Offline);
        self.map.unload();
        self.current_server_ping_info_type = -1;
        self.current_server_ping_basic_token = -1;
        self.current_server_ping_token = -1;
        self.current_server_ping_uuid = UUID_ZEROED;
        self.current_server_current_ping_time = -1;
        self.current_server_next_ping_time = -1;

        self.reset_map_download(true);

        // clear the current server info
        self.current_server_info = ServerInfo::default();

        // clear snapshots
        self.snapshots[0] = [None; 2];
        self.received_snapshots[0] = 0;
        self.last_dummy = false;

        // 0.7
        self.translation_context = TranslationContext::default();
        self.sixup = false;
    }

    /// `Disconnect()`.
    pub fn disconnect(&mut self, gc: &mut dyn GameClient) {
        if self.state != ClientState::Offline {
            self.disconnect_with_reason(gc, None);
        }
    }

    /// `DummyConnect()`.
    pub fn dummy_connect(&mut self) {
        if self.net[CONN_MAIN].state() != NETSTATE_ONLINE {
            log::info("client", "Not online.");
            return;
        }
        if !self.dummy_allowed() {
            log::info("client", "Dummy is not allowed on this server.");
            return;
        }
        if self.dummy_connecting() {
            log::info("client", "Dummy is already connecting.");
            return;
        }
        if self.dummy_connected() {
            // causes log spam with connect+swap binds
            return;
        }
        if self.dummy_connecting_delayed() {
            log::info("client", "Wait before connecting dummy again.");
            return;
        }

        self.last_dummy_connect_time = self.global_time();
        self.rcon_authed[1] = 0;
        self.dummy_send_conn_info = true;

        self.console.config.cl_dummy_copy_moves = 0;
        self.console.config.cl_dummy_hammer = 0;

        self.dummy_connecting = true;
        // connect to the server
        let addr = [self.server_address()];
        if self.is_sixup() {
            self.net[CONN_DUMMY].connect7(&addr);
        } else {
            self.net[CONN_DUMMY].connect(&addr);
        }

        self.inputtime_margin_graphs[CONN_DUMMY].init(-150.0, 150.0);
        self.gametime_margin_graphs[CONN_DUMMY].init(-150.0, 150.0);
    }

    /// `DummyDisconnect(pReason)`.
    pub fn dummy_disconnect(&mut self, gc: &mut dyn GameClient, reason: Option<&str>) {
        self.net[CONN_DUMMY].disconnect(reason);
        self.console.config.cl_dummy = 0;

        self.rcon_authed[1] = 0;
        self.snapshots[1] = [None; 2];
        self.received_snapshots[1] = 0;
        self.dummy_connected = false;
        self.dummy_connecting = false;
        self.dummy_reconnect_on_reload = false;
        self.dummy_deactivate_on_reconnect = false;
        gc.on_dummy_disconnect(self);
    }

    /// `ServerInfoRequest()`.
    pub(crate) fn server_info_request(&mut self) {
        self.current_server_info = ServerInfo::default();
        self.current_server_info_request_time = 0;
    }

    /// `SetCurrentServerInfo(ServerInfo)`.
    pub(crate) fn set_current_server_info(&mut self, info: &ServerInfo) {
        self.current_server_info = info.clone();
        self.current_server_info_request_time = -1;
        self.current_server_info.map = self.map.base_name().to_owned();
        self.current_server_info.map_crc = self.map.crc() as i32;
        self.current_server_info.map_size = self.map.size();
    }

    // ---- snapshot interface --------------------------------------------------

    pub(crate) fn snap_holder(&self, dummy: usize, snap_id: usize) -> Option<&SnapshotHolder> {
        match self.snapshots[dummy][snap_id]? {
            SnapRef::Stored(tick) => self.snapshot_storage[dummy].get(tick),
            SnapRef::Demo(i) => Some(&self.demorec_holders[i]),
        }
    }

    /// The holder `m_aapSnapshots[ClDummy][SnapId]` points to.
    pub fn snapshot(&self, snap_id: usize) -> Option<&SnapshotHolder> {
        self.snap_holder(self.cl_dummy(), snap_id)
    }

    /// `SnapNumItems(SnapId)`.
    pub fn snap_num_items(&self, snap_id: usize) -> i32 {
        assert!(snap_id < NUM_SNAPSHOT_TYPES, "invalid SnapId");
        self.snapshot(snap_id)
            .and_then(|h| h.alt_snap.as_ref())
            .map_or(0, |s| s.num_items())
    }

    /// `SnapGetItem(SnapId, Index)`.
    pub fn snap_get_item(&self, snap_id: usize, index: i32) -> SnapItem<'_> {
        assert!(snap_id < NUM_SNAPSHOT_TYPES, "invalid SnapId");
        let snap = self
            .snapshot(snap_id)
            .and_then(|h| h.alt_snap.as_ref())
            .expect("SnapGetItem without snapshot");
        let item = snap.get_item(index);
        SnapItem {
            type_: snap.get_item_type(index, &crate::demo_glue::GlobalUuids),
            id: item.id(),
            data: &item.data()[..(snap.get_item_size(index).max(0) / 4) as usize],
        }
    }

    /// `SnapFindItem(SnapId, Type, Id)`.
    pub fn snap_find_item(&self, snap_id: usize, ty: i32, id: i32) -> Option<&[i32]> {
        self.snapshot(snap_id)?
            .alt_snap
            .as_ref()?
            .find_item(ty, id, &crate::demo_glue::GlobalUuids)
    }

    /// `SnapSetStaticsize(ItemType, Size)`.
    pub fn snap_set_staticsize(&mut self, item_type: i32, size: usize) {
        self.snapshot_delta
            .lock()
            .expect("delta")
            .set_staticsize(item_type, size);
    }

    /// `SnapSetStaticsize7(ItemType, Size)`.
    pub fn snap_set_staticsize7(&mut self, item_type: i32, size: usize) {
        self.snapshot_delta_sixup
            .lock()
            .expect("delta")
            .set_staticsize(item_type, size);
    }

    /// `Restart()`.
    pub fn restart(&mut self, gc: &mut dyn GameClient) {
        self.set_state(gc, ClientState::Restarting);
    }

    /// `Quit()`.
    pub fn quit(&mut self, gc: &mut dyn GameClient) {
        self.set_state(gc, ClientState::Quitting);
    }

    /// `ResetSocket()`.
    pub(crate) fn reset_socket(&mut self) {
        let Some(mut bind) = self.bind_addr() else {
            log::error(
                "client",
                &format!(
                    "The configured bindaddr '{}' cannot be resolved.",
                    self.config().bindaddr
                ),
            );
            return;
        };
        bind.type_ = NETTYPE_ALL;
        for conn in 0..NUM_CONNS {
            if let Err(e) = self.init_network_client_impl(bind, conn) {
                log::error("client", &e);
            }
        }
    }

    fn bind_addr(&self) -> Option<NetAddr> {
        if self.config().bindaddr.is_empty() {
            Some(NetAddr::default())
        } else {
            net_host_lookup(&self.config().bindaddr, NETTYPE_ALL).ok()
        }
    }

    /// `InitNetworkClient(pError, ErrorSize)`.
    pub fn init_network_client(&mut self) -> Result<(), String> {
        let Some(mut bind) = self.bind_addr() else {
            return Err(format!(
                "The configured bindaddr '{}' cannot be resolved.",
                self.config().bindaddr
            ));
        };
        bind.type_ = NETTYPE_ALL;
        for conn in 0..NUM_CONNS {
            self.init_network_client_impl(bind, conn)?;
        }
        Ok(())
    }

    /// `InitNetworkClientImpl(BindAddr, Conn, pError, ErrorSize)`.
    fn init_network_client_impl(&mut self, mut bind: NetAddr, conn: usize) -> Result<(), String> {
        let name = ["main", "dummy", "contact"][conn];
        if self.net[conn].state() != renet_net::network::NETSTATE_OFFLINE {
            return Err(format!(
                "Could not open network client '{name}' while already connected."
            ));
        }
        let cfg = &mut self.console.config;
        let port = match conn {
            CONN_MAIN => &mut cfg.cl_port,
            CONN_DUMMY => &mut cfg.cl_dummy_port,
            _ => &mut cfg.cl_contact_port,
        };
        if *port < 1024 {
            // Reject users setting ports that we don't want to use
            *port = 0;
        }
        bind.port = *port as u16;

        let mut remaining = 25u32;
        let iptos = self.net_qos.iptos.get();
        let tclass = self.net_qos.tclass.get();
        loop {
            if let Some(socket) = net_udp_create_with_qos(bind, iptos, tclass) {
                let socket = Arc::new(socket);
                self.net[conn].open_with_socket(socket.clone() as Arc<dyn NetSocket>);
                self.net_sockets[conn] = Some(socket);
                self.apply_net_config(conn);
                return Ok(());
            }
            remaining -= 1;
            if remaining == 0 {
                return Err(if !self.config().bindaddr.is_empty() {
                    format!(
                        "Could not open network client '{name}', try changing or unsetting the bindaddr '{}'.",
                        self.config().bindaddr
                    )
                } else {
                    format!("Could not open network client '{name}'.")
                });
            }
            if bind.port != 0 {
                log::warn(
                    "client",
                    &format!(
                        "Could not open network client '{name}' with port {}, choosing random port instead.",
                        bind.port
                    ),
                );
                bind.port = 0;
            }
        }
    }

    /// Copies the `conn_*` config values `CNetConnection` reads from
    /// `g_Config` into the network clients.
    pub(crate) fn apply_net_config(&mut self, conn: usize) {
        let cfg = &self.console.config;
        let nc = self.net[conn].config_mut();
        nc.conn_timeout = cfg.conn_timeout;
        nc.conn_timeout_protection = cfg.conn_timeout_protection;
        nc.conn_resend_requests_per_second = cfg.conn_resend_requests_per_second;
        nc.debug = cfg.debug;
    }

    /// `PlayerName()`.
    pub fn player_name(&self) -> &str {
        let cfg = self.config();
        if !cfg.player_name.is_empty() {
            &cfg.player_name
        } else if !cfg.steam_name.is_empty() {
            &cfg.steam_name
        } else {
            "nameless tee"
        }
    }

    /// `DummyName()`.
    pub fn dummy_name(&mut self) -> &str {
        let cfg = &self.console.config;
        if !cfg.dummy_name.is_empty() {
            return &self.console.config.dummy_name;
        }
        let base = if !cfg.player_name.is_empty() {
            Some(cfg.player_name.clone())
        } else if !cfg.steam_name.is_empty() {
            Some(cfg.steam_name.clone())
        } else {
            None
        };
        match base {
            Some(b) => {
                self.automatic_dummy_name =
                    renet_console::cstr::copy_trunc_str(&format!("[D] {b}"), 16);
                &self.automatic_dummy_name
            }
            None => "brainless tee",
        }
    }

    /// `ConnectNetTypes()`.
    pub fn connect_net_types(&self) -> u32 {
        self.net[CONN_MAIN]
            .connect_addresses()
            .iter()
            .fold(0, |t, a| t | a.type_)
    }

    /// `AddWarning`.
    pub fn add_warning(&self, warning: Warning) {
        self.warnings
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(warning);
    }

    /// `CurrentWarning`: takes the oldest pending warning.
    pub fn current_warning(&self) -> Option<Warning> {
        let mut w = self.warnings.lock().unwrap_or_else(|e| e.into_inner());
        if w.is_empty() {
            None
        } else {
            Some(w.remove(0))
        }
    }

    /// `QuittingWarnings()`.
    pub fn take_quitting_warnings(&mut self) -> Vec<Warning> {
        std::mem::take(&mut self.quitting_warnings)
    }

    /// `MaxLatencyTicks()`.
    pub fn max_latency_ticks(&self) -> i32 {
        self.game_tick_speed() + (self.prediction_margin() * self.game_tick_speed()) / 1000
    }

    /// `PredictionMargin()`.
    pub fn prediction_margin(&self) -> i32 {
        if self.server_capabilities.sync_weapon_input {
            self.config().cl_prediction_margin
        } else {
            10
        }
    }

    /// `GetPredictionTime()` in ms.
    pub fn get_prediction_time(&self) -> i32 {
        let now = time_get();
        crate::timing::prediction_time(
            self.predicted_time.get(now),
            self.game_time[self.cl_dummy()].get(now),
        )
    }

    /// `GetPredictionTick()`.
    pub fn get_prediction_tick(&self) -> i32 {
        let d = self.cl_dummy();
        crate::timing::prediction_tick(
            self.get_prediction_time(),
            self.config().cl_antiping_limit,
            self.config().cl_antiping_percent,
            self.pred_game_tick(d),
            self.game_tick(d),
        )
    }

    /// `GetSmoothTick(&SmoothTick, &SmoothIntraTick, MixAmount)`.
    pub fn get_smooth_tick(&self, mix_amount: f32) -> (i32, f32) {
        let now = time_get();
        crate::timing::smooth_tick(
            self.game_time[self.cl_dummy()].get(now),
            self.predicted_time.get(now),
            mix_amount,
        )
    }

    /// `UdpConnectivity(NetType)`.
    pub fn udp_connectivity(&self, net_type: u32) -> UdpConnectivity {
        use renet_net::addr::{NETTYPE_IPV4, NETTYPE_IPV6};
        let mut connectivity = UdpConnectivity::Unknown;
        for possible in [NETTYPE_IPV6, NETTYPE_IPV4] {
            if net_type & possible == 0 {
                continue;
            }
            let (c, addr) = self.net[CONN_MAIN].get_connectivity(possible);
            let new = match c {
                Connectivity::Unknown => UdpConnectivity::Unknown,
                Connectivity::Checking => UdpConnectivity::Checking,
                Connectivity::Unreachable => UdpConnectivity::Unreachable,
                Connectivity::Reachable => UdpConnectivity::Reachable,
                Connectivity::AddressKnown => {
                    let mut global = addr.unwrap_or_default();
                    global.port = 0;
                    if self.have_global_tcp_addr
                        && net_type == self.global_tcp_addr.type_
                        && renet_net::addr::net_addr_comp(&self.global_tcp_addr, &global) != 0
                    {
                        UdpConnectivity::DifferingUdpTcpIpAddresses
                    } else {
                        UdpConnectivity::Reachable
                    }
                }
            };
            connectivity = connectivity.max(new);
        }
        connectivity
    }

    /// `HandleConnectAddress(pAddr)`.
    pub fn handle_connect_address(&mut self, addr: &NetAddr) {
        self.cmd_connect = renet_net::addr::net_addr_str(addr, true);
    }

    /// `HandleConnectLink(pLink)`.
    pub fn handle_connect_link(&mut self, link: &str) {
        self.cmd_connect = crate::commands::connect_link_target(link);
    }

    /// `HandleDemoPath(pPath)`.
    pub fn handle_demo_path(&mut self, path: &str) {
        self.cmd_play_demo = renet_console::cstr::copy_trunc_str(path, 512);
    }

    /// `HandleMapPath(pPath)`.
    pub fn handle_map_path(&mut self, path: &str) {
        self.cmd_edit_map = renet_console::cstr::copy_trunc_str(path, 512);
    }
}
