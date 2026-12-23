//! `CClient::RegisterCommands` and the `Con_*`/`Conchain*` handlers.
//!
//! The console owns its callbacks and calls them with `&mut Console`, so a
//! callback cannot borrow the [`Client`] that owns the console. The engine
//! client's commands therefore record what they were asked to do in a
//! queue ([`PendingQueue`]) that the client works off right after the
//! console line that issued them ([`Client::execute_line`],
//! [`Client::process_pending`]); config chains that only flip a flag use
//! shared cells ([`SharedFlags`]). Commands that only read or write config
//! values act immediately, as upstream.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use renet_console::config::SharedConfigManager;
use renet_console::{
    CFGFLAG_CLIENT, CFGFLAG_SERVER, CFGFLAG_STORE, CLIENT_ID_UNSPECIFIED, ConResult, Console,
    OUTPUT_LEVEL_STANDARD,
};
use renet_net::addr::{net_addr_from_str, net_addr_from_url, net_addr_str};

use crate::client::{Client, ClientState, NetQosState, RECORDER_MANUAL, RECORDER_MAX};
use crate::interfaces::GameClient;
use crate::logger as log;

/// `CONNECTLINK_DOUBLE_SLASH`.
pub const CONNECTLINK_DOUBLE_SLASH: &str = "ddnet://";
/// `CONNECTLINK_NO_SLASH`.
pub const CONNECTLINK_NO_SLASH: &str = "ddnet:";

/// A command of the engine client waiting to run.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Cmd {
    DummyConnect,
    DummyDisconnect,
    DummyReset,
    Quit,
    Restart,
    Minimize,
    Connect(String),
    Disconnect,
    Ping,
    Screenshot,
    NetReset,
    NetIpTos(Option<i32>),
    NetTclass(Option<i32>),
    Rcon(String),
    RconAuth(String),
    RconLogin(String, String),
    Play(String),
    Record(Option<String>),
    StartVideo(Option<String>),
    StopVideo,
    StopRecord,
    AddDemoMarker,
    BeginFavoriteGroup,
    EndFavoriteGroup,
    AddFavorite(String, Option<String>),
    RemoveFavorite(String),
    DemoSliceStart,
    DemoSliceEnd,
    DemoPlay,
    DemoSpeed(f32),
    SaveReplay(Option<(i32, Option<String>)>),
    BenchmarkQuit(i32, String),
    // chains
    ReplaysChanged,
    InputFifoChanged,
    NetResetChain,
    PasswordSet,
    ServerBrowserUpdate,
    GfxScreen(i32),
    GfxResize,
    GfxFullscreen(i32),
    GfxBorderless(i32),
    GfxVsync(i32),
    LogLevel,
    StdoutOutputLevel,
    // command line / unknown arguments
    ConnectLink(String),
    DemoPath(String),
    MapPath(String),
}

/// The queue of [`Cmd`]s, shared with the console callbacks.
#[derive(Clone, Debug, Default)]
pub(crate) struct PendingQueue(Rc<RefCell<VecDeque<Cmd>>>);

impl PendingQueue {
    fn push(&self, cmd: Cmd) {
        self.0.borrow_mut().push_back(cmd);
    }
    fn pop(&self) -> Option<Cmd> {
        self.0.borrow_mut().pop_front()
    }
}

/// State the chains change directly.
#[derive(Clone, Debug)]
pub(crate) struct SharedFlags {
    /// `m_GenerateTimeoutSeed`.
    pub generate_timeout_seed: Rc<Cell<bool>>,
    /// `Graphics() != nullptr` (the chains of the window settings only act
    /// once graphics exist).
    pub graphics_ready: Rc<Cell<bool>>,
}

impl Default for SharedFlags {
    fn default() -> Self {
        SharedFlags {
            generate_timeout_seed: Rc::new(Cell::new(true)),
            graphics_ready: Rc::new(Cell::new(false)),
        }
    }
}

/// `HandleConnectLink` without the buffer: the address to connect to.
pub fn connect_link_target(link: &str) -> String {
    // Chrome works fine with ddnet:// but not with ddnet:
    // Check ddnet:// before ddnet: because we don't want the // as part of connect command
    let s = if let Some(r) = link.strip_prefix(CONNECTLINK_DOUBLE_SLASH) {
        r
    } else if let Some(r) = link.strip_prefix(CONNECTLINK_NO_SLASH) {
        r
    } else {
        link
    };
    let mut s = renet_console::cstr::copy_trunc_str(s, 256);
    // Edge appends / to the URL
    if s.ends_with('/') {
        s.pop();
    }
    s
}

impl Client {
    /// `RegisterCommands()`.
    pub fn register_commands(&mut self) {
        let q = self.pending.clone();
        let reg = |console: &mut Console,
                   name: &str,
                   params: &str,
                   flags: i32,
                   help: &str,
                   f: Box<dyn Fn(&ConResult) -> Cmd>| {
            let q = q.clone();
            console.register(
                name,
                params,
                flags,
                Rc::new(move |_c, r| q.push(f(r))),
                help,
            );
        };
        let c = &mut self.console;
        let cl = CFGFLAG_CLIENT;
        let st = CFGFLAG_CLIENT | CFGFLAG_STORE;
        reg(
            c,
            "dummy_connect",
            "",
            cl,
            "Connect dummy",
            Box::new(|_| Cmd::DummyConnect),
        );
        reg(
            c,
            "dummy_disconnect",
            "",
            cl,
            "Disconnect dummy",
            Box::new(|_| Cmd::DummyDisconnect),
        );
        reg(
            c,
            "dummy_reset",
            "",
            cl,
            "Reset dummy",
            Box::new(|_| Cmd::DummyReset),
        );
        reg(
            c,
            "quit",
            "",
            st,
            "Quit the client",
            Box::new(|_| Cmd::Quit),
        );
        reg(
            c,
            "exit",
            "",
            st,
            "Quit the client",
            Box::new(|_| Cmd::Quit),
        );
        reg(
            c,
            "restart",
            "",
            st,
            "Restart the client",
            Box::new(|_| Cmd::Restart),
        );
        reg(
            c,
            "minimize",
            "",
            st,
            "Minimize the client",
            Box::new(|_| Cmd::Minimize),
        );
        reg(
            c,
            "connect",
            "r[host|ip]",
            cl,
            "Connect to the specified host/ip",
            Box::new(|r| Cmd::Connect(r.get_string(0).to_owned())),
        );
        reg(
            c,
            "disconnect",
            "",
            cl,
            "Disconnect from the server",
            Box::new(|_| Cmd::Disconnect),
        );
        reg(
            c,
            "ping",
            "",
            cl,
            "Ping the current server",
            Box::new(|_| Cmd::Ping),
        );
        reg(
            c,
            "screenshot",
            "",
            st,
            "Take a screenshot",
            Box::new(|_| Cmd::Screenshot),
        );
        reg(
            c,
            "net_reset",
            "",
            cl,
            "Rebinds the client's listening address and port",
            Box::new(|_| Cmd::NetReset),
        );
        reg(
            c,
            "net_iptos",
            "?i[value]",
            st,
            "Get or set IPv4 IP_TOS decimal value (0-255, default: 0)",
            Box::new(|r| Cmd::NetIpTos((r.num_arguments() > 0).then(|| r.get_integer(0)))),
        );
        reg(
            c,
            "net_tclass",
            "?i[value]",
            st,
            "Get or set IPv6 IPV6_TCLASS decimal value (0-255, default: 0)",
            Box::new(|r| Cmd::NetTclass((r.num_arguments() > 0).then(|| r.get_integer(0)))),
        );
        if renet_video::AVAILABLE {
            reg(
                c,
                "start_video",
                "?r[file]",
                cl,
                "Start recording a video",
                Box::new(|r| {
                    Cmd::StartVideo((r.num_arguments() > 0).then(|| r.get_string(0).to_owned()))
                }),
            );
            reg(
                c,
                "stop_video",
                "",
                cl,
                "Stop recording a video",
                Box::new(|_| Cmd::StopVideo),
            );
        }
        reg(
            c,
            "rcon",
            "r[rcon-command]",
            cl,
            "Send specified command to rcon",
            Box::new(|r| Cmd::Rcon(r.get_string(0).to_owned())),
        );
        reg(
            c,
            "rcon_auth",
            "r[password]",
            cl,
            "Authenticate to rcon",
            Box::new(|r| Cmd::RconAuth(r.get_string(0).to_owned())),
        );
        reg(
            c,
            "rcon_login",
            "s[username] r[password]",
            cl,
            "Authenticate to rcon with a username",
            Box::new(|r| Cmd::RconLogin(r.get_string(0).to_owned(), r.get_string(1).to_owned())),
        );
        reg(
            c,
            "play",
            "r[file]",
            st,
            "Play back a demo",
            Box::new(|r| Cmd::Play(r.get_string(0).to_owned())),
        );
        reg(
            c,
            "record",
            "?r[file]",
            cl,
            "Start recording a demo",
            Box::new(|r| Cmd::Record((r.num_arguments() > 0).then(|| r.get_string(0).to_owned()))),
        );
        reg(
            c,
            "stoprecord",
            "",
            cl,
            "Stop recording a demo",
            Box::new(|_| Cmd::StopRecord),
        );
        reg(
            c,
            "add_demomarker",
            "",
            cl,
            "Add demo timeline marker",
            Box::new(|_| Cmd::AddDemoMarker),
        );
        reg(
            c,
            "begin_favorite_group",
            "",
            cl,
            "Use this before `add_favorite` to group favorites. End with `end_favorite_group`",
            Box::new(|_| Cmd::BeginFavoriteGroup),
        );
        reg(
            c,
            "end_favorite_group",
            "",
            cl,
            "Use this after `add_favorite` to group favorites. Start with `begin_favorite_group`",
            Box::new(|_| Cmd::EndFavoriteGroup),
        );
        reg(
            c,
            "add_favorite",
            "s[host|ip] ?s['allow_ping']",
            cl,
            "Add a server as a favorite",
            Box::new(|r| {
                Cmd::AddFavorite(
                    r.get_string(0).to_owned(),
                    (r.num_arguments() > 1).then(|| r.get_string(1).to_owned()),
                )
            }),
        );
        reg(
            c,
            "remove_favorite",
            "r[host|ip]",
            cl,
            "Remove a server from favorites",
            Box::new(|r| Cmd::RemoveFavorite(r.get_string(0).to_owned())),
        );
        reg(
            c,
            "demo_slice_start",
            "",
            cl,
            "Mark the beginning of a demo cut",
            Box::new(|_| Cmd::DemoSliceStart),
        );
        reg(
            c,
            "demo_slice_end",
            "",
            cl,
            "Mark the end of a demo cut",
            Box::new(|_| Cmd::DemoSliceEnd),
        );
        reg(
            c,
            "demo_play",
            "",
            cl,
            "Play/pause the current demo",
            Box::new(|_| Cmd::DemoPlay),
        );
        reg(
            c,
            "demo_speed",
            "f[speed]",
            cl,
            "Set current demo speed",
            Box::new(|r| Cmd::DemoSpeed(r.get_float(0))),
        );
        reg(
            c,
            "save_replay",
            "?i[length] ?r[filename]",
            cl,
            "Save a replay of the last defined amount of seconds",
            Box::new(|r| {
                Cmd::SaveReplay((r.num_arguments() > 0).then(|| {
                    (
                        r.get_integer(0),
                        (r.num_arguments() >= 2).then(|| r.get_string(1).to_owned()),
                    )
                }))
            }),
        );
        reg(
            c,
            "benchmark_quit",
            "i[seconds] r[file]",
            st,
            "Benchmark frame times for number of seconds to file, then quit",
            Box::new(|r| Cmd::BenchmarkQuit(r.get_integer(0), r.get_string(1).to_owned())),
        );

        // RustVersionRegister
        c.register(
            "rust_version",
            "",
            CFGFLAG_CLIENT | CFGFLAG_SERVER,
            Rc::new(|c, _r| {
                c.print(
                    OUTPUT_LEVEL_STANDARD,
                    "rust_version",
                    include_str!(concat!(env!("OUT_DIR"), "/rustc-version")),
                    renet_console::CONSOLE_DEFAULT_COLOR,
                );
            }),
            "Prints the Rust version used to compile DDNet",
        );

        // chains: next(), then queue an event when it had arguments
        let chain_after = |c: &mut Console, name: &str, cmd: Cmd| {
            let q = q.clone();
            c.chain(
                name,
                Rc::new(move |c, r, next| {
                    next(c, r);
                    if r.num_arguments() > 0 {
                        q.push(cmd.clone());
                    }
                }),
            );
        };

        let flags = self.flags.clone();
        {
            let seed = flags.generate_timeout_seed.clone();
            c.chain(
                "cl_timeout_seed",
                Rc::new(move |c, r, next| {
                    next(c, r);
                    if r.num_arguments() > 0 {
                        seed.set(false);
                    }
                }),
            );
        }
        chain_after(c, "cl_replays", Cmd::ReplaysChanged);
        {
            let q = q.clone();
            c.chain(
                "cl_input_fifo",
                Rc::new(move |c, r, next| {
                    next(c, r);
                    q.push(Cmd::InputFifoChanged);
                }),
            );
        }
        for name in ["cl_port", "cl_dummy_port", "cl_contact_port", "bindaddr"] {
            chain_after(c, name, Cmd::NetResetChain);
        }
        chain_after(c, "password", Cmd::PasswordSet);

        // used for server browser update
        for name in [
            "br_filter_string",
            "br_exclude_string",
            "br_filter_full",
            "br_filter_empty",
            "br_filter_spectators",
            "br_filter_friends",
            "br_filter_country",
            "br_filter_country_index",
            "br_filter_pw",
            "br_filter_gametype",
            "br_filter_gametype_strict",
            "br_filter_connecting_players",
            "br_filter_serveraddress",
            "br_filter_unfinished_map",
            "br_filter_login",
            "add_favorite",
            "remove_favorite",
            "end_favorite_group",
        ] {
            chain_after(c, name, Cmd::ServerBrowserUpdate);
        }

        // window settings: with graphics and an argument the change goes to
        // the graphics (which sets the variable), else the variable is set.
        let window_chain = |c: &mut Console, name: &str, make: fn(i32) -> Cmd| {
            let q = q.clone();
            let ready = flags.graphics_ready.clone();
            c.chain(
                name,
                Rc::new(move |c, r, next| {
                    if ready.get() && r.num_arguments() > 0 {
                        q.push(make(r.get_integer(0)));
                    } else {
                        next(c, r);
                    }
                }),
            );
        };
        window_chain(c, "gfx_screen", Cmd::GfxScreen);
        window_chain(c, "gfx_fullscreen", Cmd::GfxFullscreen);
        window_chain(c, "gfx_borderless", Cmd::GfxBorderless);
        window_chain(c, "gfx_vsync", Cmd::GfxVsync);
        for name in [
            "gfx_screen_width",
            "gfx_screen_height",
            "gfx_screen_refresh_rate",
        ] {
            let q = q.clone();
            let ready = flags.graphics_ready.clone();
            c.chain(
                name,
                Rc::new(move |c, r, next| {
                    next(c, r);
                    if ready.get() && r.num_arguments() > 0 {
                        q.push(Cmd::GfxResize);
                    }
                }),
            );
        }

        chain_after(c, "loglevel", Cmd::LogLevel);
        chain_after(c, "stdout_output_level", Cmd::StdoutOutputLevel);
    }

    /// Unknown command line words: connect links, demos and maps
    /// (`UnknownArgumentCallback`).
    pub fn set_unknown_argument_callback(&mut self, enabled: bool) {
        if !enabled {
            self.console.set_unknown_command_callback(None);
            return;
        }
        let q = self.pending.clone();
        self.console
            .set_unknown_command_callback(Some(Rc::new(move |_c, command| {
                if command.starts_with(CONNECTLINK_NO_SLASH) {
                    q.push(Cmd::ConnectLink(command.to_owned()));
                    true
                } else if command.ends_with(".demo") {
                    q.push(Cmd::DemoPath(command.to_owned()));
                    true
                } else if command.ends_with(".map") {
                    q.push(Cmd::MapPath(command.to_owned()));
                    true
                } else {
                    false
                }
            })));

        register_net_qos_save_callback(&self.config_manager, &self.net_qos);
    }

    /// `SaveUnknownCommandCallback`: unknown settings lines are kept and
    /// written back when the config is saved.
    pub fn set_save_unknown_command_callback(&mut self, enabled: bool) {
        if !enabled {
            self.console.set_unknown_command_callback(None);
            return;
        }
        let cfg = self.config_manager.clone();
        self.console
            .set_unknown_command_callback(Some(Rc::new(move |_c, command| {
                cfg.borrow_mut().store_unknown_command(command);
                true
            })));
    }

    /// `IConsole::ExecuteLine` for the client: runs `line`, then the engine
    /// commands it queued.
    pub fn execute_line(&mut self, gc: &mut dyn GameClient, line: &str) {
        self.console.execute_line(line, CLIENT_ID_UNSPECIFIED, true);
        self.process_pending(gc);
    }

    /// `ExecuteLineFlag`.
    pub fn execute_line_flag(&mut self, gc: &mut dyn GameClient, line: &str, flag_mask: i32) {
        self.console
            .execute_line_flag(line, flag_mask, CLIENT_ID_UNSPECIFIED, true);
        self.process_pending(gc);
    }

    /// Runs the engine commands queued by console callbacks.
    pub fn process_pending(&mut self, gc: &mut dyn GameClient) {
        while let Some(cmd) = self.pending.pop() {
            self.run_cmd(gc, cmd);
        }
    }

    fn run_cmd(&mut self, gc: &mut dyn GameClient, cmd: Cmd) {
        match cmd {
            Cmd::DummyConnect => self.dummy_connect(),
            Cmd::DummyDisconnect => self.dummy_disconnect(gc, None),
            Cmd::DummyReset => gc.dummy_reset_input(self),
            Cmd::Quit => self.quit(gc),
            Cmd::Restart => self.restart(gc),
            Cmd::Minimize => self.graphics.minimize(),
            Cmd::Connect(link) | Cmd::ConnectLink(link) => self.handle_connect_link(&link),
            Cmd::DemoPath(p) | Cmd::Play(p) => self.handle_demo_path(&p),
            Cmd::MapPath(p) => self.handle_map_path(&p),
            Cmd::Disconnect => self.disconnect(gc),
            Cmd::Ping => {
                let msg = renet_protocol::message::MsgPacker::new(
                    renet_protocol::system::NETMSG_PING,
                    true,
                    false,
                );
                self.send_msg(
                    crate::client::CONN_MAIN,
                    &msg,
                    renet_protocol::system::MSGFLAG_FLUSH,
                );
                self.ping_start_time = renet_net::time::time_get();
            }
            Cmd::Screenshot => self.graphics.take_screenshot(None),
            Cmd::NetReset => {
                if self.local_start_time > 0 {
                    self.reset_socket();
                }
            }
            Cmd::NetIpTos(val) => self.apply_socket_qos(val, false),
            Cmd::NetTclass(val) => self.apply_socket_qos(val, true),
            Cmd::NetResetChain => {
                if self.local_start_time > 0 {
                    self.reset_socket();
                }
            }
            Cmd::Rcon(line) => self.rcon(&line),
            Cmd::RconAuth(pw) => self.rcon_auth("", &pw, self.cl_dummy()),
            Cmd::RconLogin(user, pw) => self.rcon_auth(&user, &pw, self.cl_dummy()),
            Cmd::StartVideo(file) => match file {
                Some(f) => self.start_video(gc, &f, false),
                None => self.start_video(gc, "video", true),
            },
            Cmd::StopVideo => {
                if !renet_video::is_current() {
                    log::error("videorecorder", "Not recording.");
                    return;
                }
                renet_video::stop();
                log::info("videorecorder", "Stopped recording.");
            }
            Cmd::Record(file) => {
                if self.state() != ClientState::Online {
                    log::error("demo_recorder", "Client is not online.");
                    return;
                }
                if self.demo_recorder(RECORDER_MANUAL).is_recording() {
                    log::error(
                        "demo_recorder",
                        &format!(
                            "Demo recorder already recording to '{}'.",
                            self.demo_recorder(RECORDER_MANUAL).current_filename()
                        ),
                    );
                    return;
                }
                match file {
                    Some(f) => self.demo_recorder_start(&f, false, RECORDER_MANUAL),
                    None => {
                        let name = self.map.base_name().to_owned();
                        self.demo_recorder_start(&name, true, RECORDER_MANUAL);
                    }
                }
            }
            Cmd::StopRecord => self.demo_recorder_stop_keep(RECORDER_MANUAL),
            Cmd::AddDemoMarker => {
                for r in 0..RECORDER_MAX {
                    self.demo_recorder_add_demo_marker(r);
                }
            }
            Cmd::BeginFavoriteGroup => {
                if self.favorites_group {
                    log::error(
                        "client",
                        "opening favorites group while there is already one, discarding old one",
                    );
                    for a in &self.favorites_group_addresses {
                        log::warn("client", &format!("discarding {}", net_addr_str(a, true)));
                    }
                }
                self.favorites_group = true;
                self.favorites_group_allow_ping = false;
                self.favorites_group_addresses.clear();
            }
            Cmd::EndFavoriteGroup => {
                if !self.favorites_group {
                    log::error(
                        "client",
                        "closing favorites group while there is none, ignoring",
                    );
                    return;
                }
                log::info(
                    "client",
                    &format!(
                        "adding group of {} favorites",
                        self.favorites_group_addresses.len()
                    ),
                );
                let addrs = self.favorites_group_addresses.clone();
                self.favorites.borrow_mut().add(&addrs);
                if self.favorites_group_allow_ping {
                    self.favorites.borrow_mut().allow_ping(&addrs, true);
                }
                self.favorites_group = false;
            }
            Cmd::AddFavorite(addr_str, second) => {
                let addr = match net_addr_from_url(&addr_str) {
                    Ok(u) => Some(u.addr),
                    Err(_) => net_addr_from_str(&addr_str).ok(),
                };
                let Some(addr) = addr else {
                    self.print(
                        OUTPUT_LEVEL_STANDARD,
                        "client",
                        &format!("invalid address '{addr_str}'"),
                    );
                    return;
                };
                let allow_ping = second.is_some_and(|s| s.contains("allow_ping"));
                let a = net_addr_str(&addr, true);
                if self.favorites_group {
                    if self.favorites_group_addresses.len()
                        == renet_protocol::system::MAX_SERVER_ADDRESSES as usize
                    {
                        log::error(
                            "client",
                            &format!(
                                "discarding {a} because groups can have at most a size of {}",
                                self.favorites_group_addresses.len()
                            ),
                        );
                        return;
                    }
                    log::info("client", &format!("adding {a} to favorites group"));
                    self.favorites_group_addresses.push(addr);
                    self.favorites_group_allow_ping = self.favorites_group_allow_ping || allow_ping;
                } else {
                    log::info("client", &format!("adding {a} to favorites"));
                    self.favorites.borrow_mut().add(&[addr]);
                    if allow_ping {
                        self.favorites.borrow_mut().allow_ping(&[addr], true);
                    }
                }
            }
            Cmd::RemoveFavorite(addr_str) => {
                if let Ok(addr) = net_addr_from_str(&addr_str) {
                    self.favorites.borrow_mut().remove(&[addr]);
                }
            }
            Cmd::DemoSliceStart => self.demo_slice_begin(),
            Cmd::DemoSliceEnd => self.demo_slice_end(),
            Cmd::DemoPlay => {
                if self.demo_player.is_playing() {
                    if self.demo_player.base_info().paused {
                        self.demo_player.unpause();
                    } else {
                        self.demo_player.pause();
                    }
                }
            }
            Cmd::DemoSpeed(s) => self.demo_player.set_speed(s),
            Cmd::SaveReplay(args) => match args {
                Some((length, filename)) => {
                    if length <= 0 {
                        self.print(
                            OUTPUT_LEVEL_STANDARD,
                            "replay",
                            "ERROR: length must be greater than 0 second.",
                        );
                    } else {
                        self.save_replay(gc, length, filename.as_deref().unwrap_or(""));
                    }
                }
                None => {
                    let len = self.config().cl_replay_length;
                    self.save_replay(gc, len, "");
                }
            },
            Cmd::BenchmarkQuit(seconds, file) => self.benchmark_quit(seconds, &file),
            Cmd::ReplaysChanged => {
                if self.state() == ClientState::Online {
                    self.demo_recorder_update_replay_recorder();
                }
            }
            Cmd::InputFifoChanged => {
                if self.fifo.is_init() {
                    self.fifo.shutdown();
                    let path = self.config().cl_input_fifo.clone();
                    self.fifo.init(&path, CFGFLAG_CLIENT);
                }
            }
            Cmd::PasswordSet => {
                // won't set m_SendPassword before game has started
                if self.local_start_time != 0 {
                    self.send_password = true;
                }
            }
            Cmd::ServerBrowserUpdate => self.server_browser_update(),
            Cmd::GfxScreen(v) => {
                self.sync_graphics_config();
                if self.config().gfx_screen != v {
                    self.graphics.switch_window_screen(v, true);
                }
                self.sync_graphics_config();
            }
            Cmd::GfxFullscreen(v) => {
                self.sync_graphics_config();
                if self.config().gfx_fullscreen != v {
                    let borderless = self.config().gfx_borderless != 0;
                    self.graphics.set_window_params(v, borderless);
                }
                self.sync_graphics_config();
            }
            Cmd::GfxBorderless(v) => {
                self.sync_graphics_config();
                let cfg = self.config();
                if cfg.gfx_fullscreen == 0 && cfg.gfx_borderless != v {
                    let (fs, bl) = (cfg.gfx_fullscreen, cfg.gfx_borderless == 0);
                    self.graphics.set_window_params(fs, bl);
                }
                self.sync_graphics_config();
            }
            Cmd::GfxVsync(v) => {
                self.sync_graphics_config();
                if self.config().gfx_vsync != v {
                    self.graphics.set_vsync(v != 0);
                }
                self.sync_graphics_config();
            }
            Cmd::GfxResize => {
                self.sync_graphics_config();
                self.graphics.resize_to_screen();
                self.sync_graphics_config();
            }
            Cmd::LogLevel => {
                log::set_file_filter(renet_console::to_log_level_filter(self.config().loglevel))
            }
            Cmd::StdoutOutputLevel => log::set_stdout_filter(renet_console::to_log_level_filter(
                self.config().stdout_output_level,
            )),
        }
    }

    /// `ServerBrowserUpdate()`.
    pub fn server_browser_update(&mut self) {
        self.server_browser.borrow_mut().request_resort();
    }

    /// Updates `net_iptos` or `net_tclass`, or prints the current value when `val` is `None`.
    pub(crate) fn apply_socket_qos(&mut self, val: Option<i32>, is_tclass: bool) {
        let slot = if is_tclass {
            &self.net_qos.tclass
        } else {
            &self.net_qos.iptos
        };
        let Some(raw) = val else {
            self.console.log_info("net", &format!("Value: {}", slot.get()));
            return;
        };
        if !(0..=255).contains(&raw) {
            self.console
                .log_error("net", "Value must be between 0 and 255");
            return;
        }
        let qos = raw as u32;
        slot.set(qos);
        for sock in self.net_sockets.iter().flatten() {
            if is_tclass {
                sock.set_tclass(qos);
            } else {
                sock.set_iptos(qos);
            }
        }
    }

    /// `BenchmarkQuit(Seconds, pFilename)`.
    pub(crate) fn benchmark_quit(&mut self, seconds: i32, filename: &str) {
        self.benchmark_file = self
            .storage
            .open_file(
                filename,
                renet_engine::storage::IOFLAG_WRITE,
                renet_engine::storage::TYPE_ABSOLUTE,
            )
            .map(|(f, _)| f);
        self.benchmark_stop_time =
            renet_net::time::time_get() + renet_net::time::time_freq() * seconds as i64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn net_qos_commands_parse_decimal_and_optional() {
        let mut c = Console::new(CFGFLAG_CLIENT);
        c.store_commands(false);
        let q = PendingQueue::default();
        let st = CFGFLAG_CLIENT | CFGFLAG_STORE;
        {
            let q1 = q.clone();
            c.register(
                "net_iptos",
                "?i[value]",
                st,
                Rc::new(move |_c, r| {
                    q1.push(Cmd::NetIpTos((r.num_arguments() > 0).then(|| r.get_integer(0))));
                }),
                "Get or set IPv4 IP_TOS",
            );
        }
        {
            let q2 = q.clone();
            c.register(
                "net_tclass",
                "?i[value]",
                st,
                Rc::new(move |_c, r| {
                    q2.push(Cmd::NetTclass((r.num_arguments() > 0).then(|| r.get_integer(0))));
                }),
                "Get or set IPv6 IPV6_TCLASS",
            );
        }
        c.execute_line("net_iptos", CLIENT_ID_UNSPECIFIED, false);
        c.execute_line("net_iptos 184", CLIENT_ID_UNSPECIFIED, false);
        c.execute_line("net_tclass", CLIENT_ID_UNSPECIFIED, false);
        c.execute_line("net_tclass 40", CLIENT_ID_UNSPECIFIED, false);
        assert_eq!(q.pop(), Some(Cmd::NetIpTos(None)));
        assert_eq!(q.pop(), Some(Cmd::NetIpTos(Some(184))));
        assert_eq!(q.pop(), Some(Cmd::NetTclass(None)));
        assert_eq!(q.pop(), Some(Cmd::NetTclass(Some(40))));
    }

    #[test]
    fn net_qos_save_callback_writes_nonzero_and_reloads() {
        let mut console = Console::new(CFGFLAG_CLIENT);
        console.store_commands(false);
        let cfg_mgr = renet_console::config::ConfigManager::init(&mut console);
        let qos = Rc::new(NetQosState::default());
        register_net_qos_save_callback(&cfg_mgr, &qos);

        assert!(
            !cfg_mgr
                .borrow()
                .save_lines(&console)
                .iter()
                .any(|l| l.starts_with("net_iptos") || l.starts_with("net_tclass"))
        );

        qos.iptos.set(128);
        qos.tclass.set(136);
        let saved = cfg_mgr.borrow().save_lines(&console);
        assert!(saved.iter().any(|l| l == "net_iptos 128"));
        assert!(saved.iter().any(|l| l == "net_tclass 136"));

        let q = PendingQueue::default();
        let st = CFGFLAG_CLIENT | CFGFLAG_STORE;
        {
            let q1 = q.clone();
            console.register(
                "net_iptos",
                "?i[value]",
                st,
                Rc::new(move |_c, r| {
                    q1.push(Cmd::NetIpTos((r.num_arguments() > 0).then(|| r.get_integer(0))));
                }),
                "Get or set IPv4 IP_TOS",
            );
        }
        {
            let q2 = q.clone();
            console.register(
                "net_tclass",
                "?i[value]",
                st,
                Rc::new(move |_c, r| {
                    q2.push(Cmd::NetTclass((r.num_arguments() > 0).then(|| r.get_integer(0))));
                }),
                "Get or set IPv6 IPV6_TCLASS",
            );
        }
        for line in &saved {
            console.execute_line(line, CLIENT_ID_UNSPECIFIED, false);
        }
        assert_eq!(q.pop(), Some(Cmd::NetIpTos(Some(128))));
        assert_eq!(q.pop(), Some(Cmd::NetTclass(Some(136))));

        qos.iptos.set(0);
        assert!(
            !cfg_mgr
                .borrow()
                .save_lines(&console)
                .iter()
                .any(|l| l.starts_with("net_iptos"))
        );
    }
}

fn register_net_qos_save_callback(config_manager: &SharedConfigManager, net_qos: &Rc<NetQosState>) {
    let qos = net_qos.clone();
    config_manager
        .borrow_mut()
        .register_callback(Rc::new(move |_c, w| {
            let iptos = qos.iptos.get();
            let tclass = qos.tclass.get();
            if iptos != 0 {
                w.write_line(&format!("net_iptos {iptos}"));
            }
            if tclass != 0 {
                w.write_line(&format!("net_tclass {tclass}"));
            }
        }));
}
