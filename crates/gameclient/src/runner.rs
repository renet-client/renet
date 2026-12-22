//! Client entry point shared between the desktop binary and Android `SDL_main`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use renet_client::{Client, ClientState, GameClient as _, HeadlessInput, logger as log};
use renet_console::config::{AUTOEXEC_CLIENT_FILE, AUTOEXEC_FILE, CONFIG_FILE, ConfigManager};
use renet_console::{CFGFLAG_CLIENT, CLIENT_ID_UNSPECIFIED, Console, ConsoleStorage};
use renet_engine::storage::{
    IOFLAG_APPEND, IOFLAG_WRITE, InitializationType, Storage, TYPE_ALL, TYPE_SAVE_OR_ABSOLUTE,
};

use crate::GameClient;
use crate::headless::{NullBackend, SharedGraphics, SharedSound};
use crate::text_storage::TextStorage;

struct ConsoleStorageAdapter(Arc<Storage>);

impl ConsoleStorage for ConsoleStorageAdapter {
    fn read_file(&self, filename: &str, storage_type: i32) -> Option<Vec<u8>> {
        ConsoleStorage::read_file(&*self.0, filename, storage_type)
    }
}

pub fn run_client(raw_args: &[String]) -> std::process::ExitCode {
    log::expect_hook();
    let main_start = renet_net::time::time_get();
    let mut args: Vec<String> = raw_args.to_vec();
    let headless_flag = args.iter().any(|a| a == "--headless");
    args.retain(|a| a != "--headless");

    let silent = args.iter().skip(1).any(|a| a == "-s" || a == "--silent");
    log::set_stdout_enabled(!silent);
    log::install_log_bridge();

    #[cfg(target_os = "android")]
    if let Err(err) = renet_sdl::android::init_android() {
        log::error("android", &err);
        renet_sdl::show_error_message_box("Android Error", &err);
        return std::process::ExitCode::from(255);
    }

    let argv: Vec<&str> = args.iter().map(String::as_str).collect();
    let storage_argv: [&str; 1] = [argv.first().copied().unwrap_or("renet")];
    let Some(storage) = Storage::create(InitializationType::Client, &storage_argv) else {
        let msg = "Failed to initialize the storage location (see details above)";
        log::error("client", msg);
        #[cfg(target_os = "android")]
        renet_sdl::show_error_message_box("Storage Error", msg);
        return std::process::ExitCode::from(255);
    };
    let storage = Arc::new(storage);

    let mut console = Console::new(CFGFLAG_CLIENT);
    console.set_log_sink(Rc::new(log::log_message));
    console.set_storage(Rc::new(ConsoleStorageAdapter(storage.clone())));
    let config_manager = ConfigManager::init(&mut console);

    let backend: Box<dyn renet_graphics::Backend> = if headless_flag {
        Box::new(NullBackend)
    } else {
        Box::new(renet_sdl::SdlBackend::new(
            renet_sdl::SdlConfig::default(),
            Box::new(TextStorage(storage.clone())),
        ))
    };
    let graphics = Rc::new(RefCell::new(renet_graphics::Graphics::new(
        renet_graphics::GfxConfig::default(),
        backend,
        Some(Box::new(TextStorage(storage.clone()))),
    )));
    let input_config = Rc::new(std::cell::Cell::new(
        renet_sdl::input::InputConfig::default(),
    ));
    let input: Box<dyn renet_client::EngineInput> = if headless_flag {
        Box::new(HeadlessInput::default())
    } else {
        let cfg = input_config.clone();
        Box::new(renet_sdl::SdlInput::new(
            graphics.clone(),
            Box::new(move || cfg.get()),
        ))
    };
    let sound = Rc::new(RefCell::new(if headless_flag {
        renet_sound::Sound::new(Box::new(renet_sound::device::NullBackend), None)
    } else {
        renet_sound::Sound::new(
            renet_sound::device::default_backend(),
            Some(storage.clone() as Arc<dyn renet_sound::SoundStorage>),
        )
    }));

    let engine_text = Rc::new(RefCell::new(None));
    let mut client = Client::new(
        console,
        config_manager,
        storage.clone(),
        Box::new(SharedGraphics::new(graphics.clone(), engine_text.clone())),
        Box::new(SharedSound {
            sound: sound.clone(),
            device: !headless_flag,
        }),
        input,
    );
    let media = crate::Media {
        graphics: graphics.clone(),
        text: None,
        create_text: true,
        sound,
        render_tools: RefCell::new(None),
        ui: RefCell::new(renet_ui::Ui::new()),
        engine_text,
    };
    let mut game = GameClient::new(media);

    client.register_commands();
    GameClient::on_console_init(&mut game, &mut client);
    client.init_interfaces(&game);

    if storage.file_exists(CONFIG_FILE, TYPE_ALL) {
        client.set_save_unknown_command_callback(true);
        let ok = client
            .console
            .execute_file(CONFIG_FILE, CLIENT_ID_UNSPECIFIED, false, TYPE_ALL);
        client.process_pending(&mut game);
        game.process_pending(&mut client);
        if !ok {
            log::error(
                "client",
                &format!("Failed to load config from '{CONFIG_FILE}'."),
            );
            return std::process::ExitCode::from(255);
        }
        client.set_save_unknown_command_callback(false);
    }

    if storage.file_exists(AUTOEXEC_CLIENT_FILE, TYPE_ALL) {
        client
            .console
            .execute_file(AUTOEXEC_CLIENT_FILE, CLIENT_ID_UNSPECIFIED, false, TYPE_ALL);
    } else {
        client
            .console
            .execute_file(AUTOEXEC_FILE, CLIENT_ID_UNSPECIFIED, false, TYPE_ALL);
    }
    client.process_pending(&mut game);
    game.process_pending(&mut client);

    {
        let cfg = client.config_mut();
        if cfg.cl_config_version < 1 && cfg.cl_antiping == 0 {
            cfg.cl_antiping_players = 1;
            cfg.cl_antiping_grenade = 1;
            cfg.cl_antiping_weapons = 1;
        }
        cfg.cl_config_version = 1;
    }

    client.set_unknown_argument_callback(true);
    if argv.len() > 1 {
        client.console.parse_arguments(&argv[1..]);
    }
    client.process_pending(&mut game);
    game.process_pending(&mut client);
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
    if !headless_flag {
        renet_sdl::set_hint("SDL_TOUCH_MOUSE_EVENTS", "0");
        renet_sdl::set_hint("SDL_MOUSE_TOUCH_EVENTS", "0");
        renet_sdl::set_hint("SDL_IME_SUPPORT_EXTENDED_TEXT", "1");
        #[cfg(windows)]
        renet_sdl::set_hint(
            "SDL_IME_SHOW_UI",
            if client.config().inp_ime_native_ui != 0 {
                "1"
            } else {
                "0"
            },
        );
        #[cfg(not(windows))]
        renet_sdl::set_hint("SDL_IME_SHOW_UI", "1");
        #[cfg(target_os = "android")]
        renet_sdl::set_hint("SDL_ANDROID_TRAP_BACK_BUTTON", "1");
        #[cfg(any(target_os = "android", target_os = "ios"))]
        renet_sdl::set_hint("SDL_IOS_ORIENTATIONS", "LandscapeLeft LandscapeRight");

        let c = client.config();
        let g = &mut graphics.borrow_mut().config;
        g.gfx_screen = c.gfx_screen;
        g.gfx_screen_width = c.gfx_screen_width;
        g.gfx_screen_height = c.gfx_screen_height;
        g.gfx_screen_refresh_rate = c.gfx_screen_refresh_rate;
        g.gfx_borderless = c.gfx_borderless;
        g.gfx_fullscreen = c.gfx_fullscreen;
        g.gfx_vsync = c.gfx_vsync;
        g.gfx_display_all_video_modes = c.gfx_display_all_video_modes;
        g.gfx_fsaa_samples = c.gfx_fsaa_samples;
        g.gfx_quad_as_triangle = c.gfx_quad_as_triangle;
        g.gfx_gl_major = c.gfx_gl_major;
        g.gfx_gl_minor = c.gfx_gl_minor;
        g.gfx_gl_patch = c.gfx_gl_patch;
        g.gfx_backend = c.gfx_backend.clone();
        g.gfx_gpu_name = c.gfx_gpu_name.clone();
        g.gfx_render_thread_count = c.gfx_render_thread_count;
        g.gfx_gl_texture_lod_bias = c.gfx_gl_texture_lod_bias;
        g.dbg_gfx = c.dbg_gfx;
        g.debug = c.debug;
        input_config.set(renet_sdl::input::InputConfig {
            inp_ignored_modifiers: c.inp_ignored_modifiers,
            inp_translated_keys: c.inp_translated_keys != 0,
        });
    }
    client.run(&mut game);

    let restarting = client.state() == ClientState::Restarting;
    for w in client.take_quitting_warnings() {
        log::error("client", &format!("{}: {}", w.title, w.message));
    }
    if restarting {
        #[cfg(target_os = "android")]
        renet_sdl::android::restart_android_app();
        #[cfg(not(target_os = "android"))]
        if let Ok(exe) = std::env::current_exe() {
            let spawn_args = if args.len() > 1 { &args[1..] } else { &[] };
            let _ = std::process::Command::new(exe).args(spawn_args).spawn();
        }
    }
    std::process::ExitCode::SUCCESS
}
