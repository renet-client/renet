//! `CLocalServer` (`components/local_server.cpp`): starting, watching and
//! stopping the local server process, and logging into it.

use std::process::Child;
#[cfg(not(target_os = "android"))]
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use renet_client::{Client, ClientState, Warning};
use renet_engine::storage::TYPE_SAVE;

use crate::component::Ctx;
use crate::localization::localize;

/// `DEFAULT_SAVED_RCON_USER`.
pub const DEFAULT_SAVED_RCON_USER: &str = "local-server";
/// `PLAT_SERVER_EXEC`.
pub const PLAT_SERVER_EXEC: &str = if cfg!(windows) {
    "DDNet-Server.exe"
} else {
    "DDNet-Server"
};

/// `PortFile()`.
fn port_file() -> String {
    format!("local_server_port.{}.txt", std::process::id())
}

/// `CLocalServer`.
#[derive(Default)]
pub struct LocalServer {
    process: Option<Child>,
    rcon_password: String,
    port: u16,
    waiting_for_port: bool,
    connect_requested: bool,
    start_time: Option<Instant>,
    next_port_check: Option<Instant>,
}

impl LocalServer {
    /// `Reset()`.
    pub fn reset(&mut self, client: &mut Client) {
        self.rcon_password.clear();
        self.port = 0;
        self.waiting_for_port = false;
        self.connect_requested = false;
        client.storage.remove_file(&port_file(), TYPE_SAVE);
    }

    fn wait_for_port(&mut self) {
        self.waiting_for_port = true;
        let now = Instant::now();
        self.start_time = Some(now);
        self.next_port_check = Some(now);
    }

    /// `RunServer(vpArguments)`.
    pub fn run_server(&mut self, client: &mut Client, arguments: &[&str]) -> bool {
        self.reset(client);
        let port_file_command = format!("sv_port_file {}", port_file());
        self.rcon_password = renet_client::util::secure_random_password(16);
        let auth_command = format!(
            "auth_add {DEFAULT_SAVED_RCON_USER} admin {}",
            self.rcon_password
        );
        let mut args: Vec<String> = arguments.iter().map(|s| (*s).to_owned()).collect();
        args.push(port_file_command);
        args.push(auth_command);

        let arg_refs: Vec<&str> = args.iter().map(String::as_str).collect();
        let started = start_local_process(client, &arg_refs, &mut self.process);
        if started {
            self.wait_for_port();
            true
        } else {
            self.reset(client);
            false
        }
    }

    /// `KillServer()`.
    pub fn kill_server(&mut self, client: &mut Client) {
        #[cfg(target_os = "android")]
        renet_sdl::android::execute_android_server_command("shutdown");
        #[cfg(not(target_os = "android"))]
        if let Some(mut p) = self.process.take()
            && p.kill().is_err()
        {
            self.process = Some(p);
        }
        self.reset(client);
    }

    /// `IsServerRunning()`.
    pub fn is_server_running(&mut self, client: &mut Client) -> bool {
        #[cfg(target_os = "android")]
        {
            let _ = client;
            renet_sdl::android::is_android_server_running()
        }
        #[cfg(not(target_os = "android"))]
        {
            let dead = self
                .process
                .as_mut()
                .is_some_and(|p| !matches!(p.try_wait(), Ok(None)));
            if dead {
                if self.connect_requested {
                    client.add_warning(Warning::new("", &localize("Server could not be started")));
                }
                self.kill_server(client);
            }
            self.process.is_some()
        }
    }

    /// `Connect()`.
    pub fn connect(&mut self) {
        self.connect_requested = true;
        if self.port == 0 && !self.waiting_for_port {
            self.wait_for_port();
        }
    }

    /// `IsStarting()`.
    pub fn is_starting(&self) -> bool {
        self.waiting_for_port
    }

    /// `CancelConnect()`.
    pub fn cancel_connect(&mut self) {
        self.connect_requested = false;
    }

    /// `RconAuthIfPossible()`.
    pub fn rcon_auth_if_possible(&mut self, ctx: &mut Ctx<'_>) {
        if !self.is_server_running(ctx.client)
            || self.rcon_password.is_empty()
            || !renet_net::addr::net_addr_is_local(&ctx.client.server_address())
        {
            return;
        }
        let d = ctx.dummy();
        let pw = self.rcon_password.clone();
        ctx.client.rcon_auth(DEFAULT_SAVED_RCON_USER, &pw, d);
    }

    /// `Update()`.
    pub fn update(&mut self, ctx: &mut Ctx<'_>) {
        if self.waiting_for_port && self.next_port_check.is_none_or(|t| Instant::now() >= t) {
            self.next_port_check = Some(Instant::now() + Duration::from_millis(100));
            let storage = ctx.client.storage.clone();
            if let Some(content) = storage.read_file_str(&port_file(), TYPE_SAVE) {
                let port = crate::util::str_toint(&content);
                storage.remove_file(&port_file(), TYPE_SAVE);
                if port > 0 && port <= 65535 {
                    self.port = port as u16;
                    self.waiting_for_port = false;
                }
            }
            if self.waiting_for_port {
                let waiting = self.start_time.map_or(Duration::ZERO, |s| s.elapsed());
                if waiting > Duration::from_secs(5) && !self.is_server_running(ctx.client) {
                    self.waiting_for_port = false;
                    if self.connect_requested {
                        self.connect_requested = false;
                        ctx.client.add_warning(Warning::new(
                            "",
                            &localize("Server could not be started"),
                        ));
                    }
                } else if waiting > Duration::from_secs(5) {
                    // The server is running but never reported its port
                    self.port = renet_engine::serverbrowser::LAN_PORT_BEGIN;
                    self.waiting_for_port = false;
                    self.rcon_password.clear();
                }
            }
        }

        if self.connect_requested {
            let state = ctx.client.state();
            if state != ClientState::Offline && state != ClientState::Online {
                // A connection that the user started in the meantime
                // supersedes the request
                self.connect_requested = false;
            } else if self.port != 0 {
                self.connect_requested = false;
                let address = format!("localhost:{}", self.port);
                ctx.cmds
                    .push_top(move |gc, client| client.connect(gc, &address, None));
            }
        }
    }
}

fn start_local_process(
    client: &mut Client,
    args: &[&str],
    process: &mut Option<Child>,
) -> bool {
    #[cfg(target_os = "android")]
    {
        let _ = process;
        if renet_sdl::android::start_android_server(args) {
            return true;
        }
        client.add_warning(Warning::new(
            "",
            &localize("Server could not be started. Make sure to grant the notification permission in the app settings so the server can run in the background."),
        ));
        false
    }
    #[cfg(not(target_os = "android"))]
    {
        let path = client.storage.get_binary_path(PLAT_SERVER_EXEC);
        // No / in binary path means to search in $PATH
        if !path.contains('/') || std::path::Path::new(&path).is_file() {
            match Command::new(&path)
                .args(args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                Ok(child) => {
                    *process = Some(child);
                    true
                }
                Err(_) => {
                    client.add_warning(Warning::new("", &localize("Server could not be started")));
                    false
                }
            }
        } else {
            client.add_warning(Warning::new(
                "",
                &localize("Server executable not found, can't run server"),
            ));
            false
        }
    }
}

/// `m_LocalServer.RconAuthIfPossible()` from a context without the local
/// server: queued for the game client, which owns it.
pub fn rcon_auth_if_possible(ctx: &mut Ctx<'_>) {
    ctx.cmds.push_top(|gc, client| {
        let mut ls = std::mem::take(&mut gc.gs.local_server);
        {
            let mut ctx = gc.ctx(client);
            ls.rcon_auth_if_possible(&mut ctx);
        }
        gc.gs.local_server = ls;
    });
}

/// What `CEditor` reaches of `CGameClient::m_LocalServer`.
impl renet_editor::local_server::EditorLocalServer for LocalServer {
    fn is_server_running(&mut self, client: &mut Client) -> bool {
        LocalServer::is_server_running(self, client)
    }
    fn run_server(&mut self, client: &mut Client, arguments: &[&str]) -> bool {
        LocalServer::run_server(self, client, arguments)
    }
    fn kill_server(&mut self, client: &mut Client) {
        LocalServer::kill_server(self, client);
    }
    fn connect(&mut self) {
        LocalServer::connect(self);
    }
}
