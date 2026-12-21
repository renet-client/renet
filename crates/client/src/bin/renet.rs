//! `renet`: the ReNet client binary (`main` of `engine/client/client.cpp`).
//!
//! No graphics backend exists yet, so the client always runs headless (like
//! DDNet's `HEADLESS_CLIENT` build) with the minimal
//! [`renet_client::headless::HeadlessGameClient`]; `--headless` is accepted
//! and removed from the arguments. Everything else is parsed like the
//! original: `renet --headless "connect 127.0.0.1:8303"`.

use std::rc::Rc;
use std::sync::Arc;

use renet_client::headless::HeadlessGameClient;
use renet_client::{
    Client, ClientState, GameClient, HeadlessGraphics, HeadlessInput, NullSound, logger as log,
};
use renet_console::config::{AUTOEXEC_CLIENT_FILE, AUTOEXEC_FILE, CONFIG_FILE, ConfigManager};
use renet_console::{CFGFLAG_CLIENT, CLIENT_ID_UNSPECIFIED, Console, ConsoleStorage};
use renet_engine::storage::{
    IOFLAG_APPEND, IOFLAG_WRITE, InitializationType, Storage, TYPE_ALL, TYPE_SAVE_OR_ABSOLUTE,
};

/// The engine storage for the console's `exec`.
struct ConsoleStorageAdapter(Arc<Storage>);

impl ConsoleStorage for ConsoleStorageAdapter {
    fn read_file(&self, filename: &str, storage_type: i32) -> Option<Vec<u8>> {
        ConsoleStorage::read_file(&*self.0, filename, storage_type)
    }
}

fn main() -> std::process::ExitCode {
    let main_start = renet_net::time::time_get();
    let mut args: Vec<String> = std::env::args().collect();
    let headless_flag = args.iter().any(|a| a == "--headless");
    args.retain(|a| a != "--headless");

    let silent = args.iter().skip(1).any(|a| a == "-s" || a == "--silent");
    log::set_stdout_enabled(!silent);
    log::install_log_bridge();
    if !headless_flag {
        log::info(
            "client",
            "no graphics backend is available yet, running headless (pass --headless to silence this)",
        );
    }

    let argv: Vec<&str> = args.iter().map(String::as_str).collect();
    let Some(storage) = Storage::create(InitializationType::Client, &argv[..1]) else {
        log::error(
            "client",
            "Failed to initialize the storage location (see details above)",
        );
        return std::process::ExitCode::from(255);
    };
    let storage = Arc::new(storage);

    let mut console = Console::new(CFGFLAG_CLIENT);
    console.set_log_sink(Rc::new(log::log_message));
    console.set_storage(Rc::new(ConsoleStorageAdapter(storage.clone())));
    let config_manager = ConfigManager::init(&mut console);

    let mut client = Client::new(
        console,
        config_manager,
        storage.clone(),
        Box::new(HeadlessGraphics),
        Box::new(NullSound),
        Box::new(HeadlessInput::default()),
    );
    let mut game = HeadlessGameClient::default();
    let gc: &mut dyn GameClient = &mut game;

    // register all console commands
    client.register_commands();
    gc.on_console_init(&mut client);

    // init client's interfaces
    client.init_interfaces(gc);

    // execute config file
    if storage.file_exists(CONFIG_FILE, TYPE_ALL) {
        client.set_save_unknown_command_callback(true);
        let ok = client
            .console
            .execute_file(CONFIG_FILE, CLIENT_ID_UNSPECIFIED, false, TYPE_ALL);
        client.process_pending(gc);
        if !ok {
            log::error(
                "client",
                &format!("Failed to load config from '{CONFIG_FILE}'."),
            );
            return std::process::ExitCode::from(255);
        }
        client.set_save_unknown_command_callback(false);
    }

    // execute autoexec file
    if storage.file_exists(AUTOEXEC_CLIENT_FILE, TYPE_ALL) {
        client
            .console
            .execute_file(AUTOEXEC_CLIENT_FILE, CLIENT_ID_UNSPECIFIED, false, TYPE_ALL);
    } else {
        // fallback
        client
            .console
            .execute_file(AUTOEXEC_FILE, CLIENT_ID_UNSPECIFIED, false, TYPE_ALL);
    }
    client.process_pending(gc);

    {
        let cfg = client.config_mut();
        if cfg.cl_config_version < 1 && cfg.cl_antiping == 0 {
            cfg.cl_antiping_players = 1;
            cfg.cl_antiping_grenade = 1;
            cfg.cl_antiping_weapons = 1;
        }
        cfg.cl_config_version = 1;
    }

    // parse the command line arguments
    client.set_unknown_argument_callback(true);
    client.console.parse_arguments(&argv[1..]);
    client.process_pending(gc);
    client.set_unknown_argument_callback(false);

    let logfile = client.config().logfile.clone();
    if !logfile.is_empty() {
        let mode = if client.config().logappend != 0 {
            IOFLAG_APPEND
        } else {
            IOFLAG_WRITE
        };
        let filter = renet_console::to_log_level_filter(client.config().loglevel);
        match storage.open_file(&logfile, mode, TYPE_SAVE_OR_ABSOLUTE) {
            Some((f, _)) => log::set_file(Some(f), filter),
            None => log::error("client", &format!("failed to open '{logfile}' for logging")),
        }
    }
    log::set_stdout_filter(renet_console::to_log_level_filter(
        client.config().stdout_output_level,
    ));

    log::trace(
        "client",
        &format!(
            "initialization finished after {:.2}ms, starting...",
            (renet_net::time::time_get() - main_start) as f32 * 1000.0
                / renet_net::time::time_freq() as f32
        ),
    );
    client.run(gc);

    let restarting = client.state() == ClientState::Restarting;
    for w in client.take_quitting_warnings() {
        log::error("client", &format!("{}: {}", w.title, w.message));
    }
    if restarting && let Ok(exe) = std::env::current_exe() {
        let _ = std::process::Command::new(exe).args(&args[1..]).spawn();
    }
    std::process::ExitCode::SUCCESS
}
