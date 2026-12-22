use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use renet_client::input::{FLAG_PRESS, FLAG_RELEASE};
use renet_client::{Client, GameClient as _, HeadlessInput};
use renet_console::config::ConfigManager;
use renet_console::keys::{KEY_DOWN, KEY_RETURN, KEY_UP};
use renet_console::{CFGFLAG_CLIENT, CLIENT_ID_UNSPECIFIED, Console};
use renet_engine::friends::Friends;
use renet_engine::serverbrowser::ServerBrowser;
use renet_engine::storage::Storage;
use renet_gameclient::components::menus::{
    Menus, PAGE_SETTINGS, POPUP_FIRST_LAUNCH, POPUP_LANGUAGE, POPUP_NONE, SETTINGS_LANGUAGE,
};
use renet_gameclient::components::sounds::sounds_config;
use renet_gameclient::headless::{NullBackend, SharedGraphics, SharedSound};
use renet_gameclient::localization::{
    LocalizationDatabase, localize, normalize_language_filename, with_localization,
};
use renet_gameclient::text_storage::TextStorage;
use renet_gameclient::{Component, ComponentId, Ctx, GameClient, Media};

const RUSSIAN: &str = "languages/russian.yaml";
const GERMAN: &str = "languages/german.yaml";
const RUSSIAN_ABORT: &str = "\u{41e}\u{442}\u{43c}\u{435}\u{43d}\u{430}";

struct ResizeRecorder(Rc<Cell<usize>>);

impl Component for ResizeRecorder {
    renet_gameclient::component_any!();

    fn on_window_resize(&mut self, _ctx: &mut Ctx<'_>) {
        self.0.set(self.0.get() + 1);
    }
}

struct TestClient {
    client: Client,
    game: GameClient,
    resizes: Rc<Cell<usize>>,
}

impl TestClient {
    fn new(language: &str) -> Self {
        let storage = Arc::new(Storage::create_local().expect("local storage"));
        with_localization(|db| {
            *db = LocalizationDatabase::default();
            db.load_index_file(&storage);
            assert!(db.load(language, &storage));
        });
        let mut console = Console::new(CFGFLAG_CLIENT);
        let config_manager = ConfigManager::init(&mut console);
        let media = make_media(storage.clone());
        let mut client = Client::new(
            console,
            config_manager,
            storage,
            Box::new(SharedGraphics::new(
                media.graphics.clone(),
                media.engine_text.clone(),
            )),
            Box::new(SharedSound {
                sound: media.sound.clone(),
                device: false,
            }),
            Box::new(HeadlessInput::default()),
        );
        client.config_mut().cl_languagefile = language.to_owned();
        client.config_mut().ui_page = PAGE_SETTINGS;
        client.config_mut().snd_enable = 0;
        let mut game = GameClient::new(media);
        let resizes = Rc::new(Cell::new(0));
        game.comps.hud = Some(Box::new(ResizeRecorder(resizes.clone())));
        client.register_commands();
        game.on_console_init(&mut client);
        Self {
            client,
            game,
            resizes,
        }
    }

    fn enable_ui(&mut self, show_welcome: bool) {
        let data = Path::new(env!("CARGO_BIN_EXE_renet"))
            .parent()
            .expect("binary directory")
            .join("data");
        let mut font_storage = Storage::default();
        assert!(font_storage.add_path(data.to_str().expect("data path")));
        let mut graphics = self.game.media.graphics.borrow_mut();
        assert_eq!(graphics.init(), 0);
        let mut text = renet_text::TextRender::new(&mut graphics).expect("text renderer");
        assert!(text.load_fonts(&TextStorage(Arc::new(font_storage))));
        text.set_font_language_variant(&mut graphics, &self.client.config().cl_languagefile);
        drop(graphics);
        let text = Rc::new(RefCell::new(text));
        self.game.media.text = Some(text.clone());
        *self.game.media.engine_text.borrow_mut() = Some(text);
        self.game.gs.image_textures = vec![
            renet_graphics::TextureHandle::default();
            renet_protocol::data::NUM_IMAGES as usize
        ];
        self.init_menu_components(show_welcome);
        self.render_menu();
    }

    fn init_menu_components(&mut self, show_welcome: bool) {
        Friends::init(&self.client.friends, &mut self.client.console, None, false);
        ServerBrowser::register_commands(
            &self.client.server_browser,
            &mut self.client.console,
            &self.client.config_manager,
        );
        self.game.comps.sounds().inner.on_init(
            &self.game.media.sound.borrow(),
            &sounds_config(self.client.config()),
            renet_net::time::time_get(),
            |_| true,
        );
        self.client.config_mut().cl_show_welcome = i32::from(show_welcome);
        self.client.config_mut().cl_skip_start_menu = 1;
        self.client.config_mut().ui_settings_page = SETTINGS_LANGUAGE as i32;
        for id in [ComponentId::CountryFlags, ComponentId::Menus] {
            self.game
                .ctx(&mut self.client)
                .with_component(id, |component, ctx| component.on_init(ctx));
        }
    }

    fn render_menu(&mut self) {
        self.game
            .ctx(&mut self.client)
            .with_component(ComponentId::Menus, |menus, ctx| menus.on_render(ctx));
        self.game.process_pending(&mut self.client);
        self.game.media.graphics.borrow_mut().swap();
    }

    fn select_language(&mut self, filename: &str) -> usize {
        let current = normalize_language_filename(&self.client.config().cl_languagefile);
        let (from, to) = with_localization(|db| {
            let find = |file: &str| {
                db.languages()
                    .iter()
                    .position(|language| language.filename == file)
                    .expect("indexed language")
            };
            (find(&current), find(filename))
        });
        let key = if to < from { KEY_UP } else { KEY_DOWN };
        let steps = from.abs_diff(to);
        let resizes = self.resizes.get();
        for i in 0..steps {
            self.press_key(key);
            assert_eq!(self.resizes.get(), resizes + i + 1);
            assert!(!self.game.gs.language_changed);
            assert!(self.game.cmds.is_empty());
        }
        assert_eq!(self.client.config().cl_languagefile, filename);
        steps
    }

    fn press_key(&mut self, key: i32) {
        let input = self.client.input.state_mut();
        input.add_key_event(key, FLAG_PRESS);
        input.add_key_event(key, FLAG_RELEASE);
        self.update();
        self.render_menu();
    }

    fn execute(&mut self, command: &str) {
        self.client
            .console
            .execute_line(command, CLIENT_ID_UNSPECIFIED, false);
    }

    fn update(&mut self) {
        self.game.on_update(&mut self.client);
        self.client.input.state_mut().clear();
    }
}

impl Drop for TestClient {
    fn drop(&mut self) {
        with_localization(|db| *db = LocalizationDatabase::default());
    }
}

fn make_media(storage: Arc<Storage>) -> Media {
    let graphics = Rc::new(RefCell::new(renet_graphics::Graphics::new(
        renet_graphics::GfxConfig::default(),
        Box::new(NullBackend),
        Some(Box::new(TextStorage(storage))),
    )));
    let sound = Rc::new(RefCell::new(renet_sound::Sound::new(
        Box::new(renet_sound::device::NullBackend),
        None,
    )));
    Media {
        graphics,
        text: None,
        create_text: false,
        sound,
        render_tools: RefCell::new(None),
        ui: RefCell::new(renet_ui::Ui::new()),
        engine_text: Rc::new(RefCell::new(None)),
    }
}

#[test]
fn settings_selection_changes_language_without_restart() {
    let mut session = TestClient::new("languages/russian.txt");
    assert_eq!(localize("Abort"), RUSSIAN_ABORT);
    session.enable_ui(false);
    let menus = session.game.comps.get::<Menus>(ComponentId::Menus).unwrap();
    assert_eq!(menus.popup, POPUP_NONE);
    assert_eq!(menus.menu_page, PAGE_SETTINGS);

    let mut changes = session.select_language("");
    assert_eq!(localize("Abort"), "Abort");
    changes += session.select_language(GERMAN);
    assert_eq!(localize("Abort"), "Abbrechen");
    changes += session.select_language("");
    assert_eq!(localize("Abort"), "Abort");
    assert_eq!(session.resizes.get(), changes);
    session.update();
    session.render_menu();
    assert_eq!(session.resizes.get(), changes);
    session.execute("cl_languagefile");
    session.update();
    session.render_menu();
    assert_eq!(session.resizes.get(), changes);
}

#[test]
fn initial_picker_applies_language_and_enter_opens_welcome() {
    let mut session = TestClient::new(RUSSIAN);
    session.enable_ui(true);
    let menus = session.game.comps.get::<Menus>(ComponentId::Menus).unwrap();
    assert_eq!(menus.popup, POPUP_LANGUAGE);

    let mut changes = session.select_language("");
    assert_eq!(localize("Abort"), "Abort");
    changes += session.select_language(GERMAN);
    assert_eq!(localize("Abort"), "Abbrechen");
    assert_eq!(session.resizes.get(), changes);
    session.press_key(KEY_RETURN);
    let menus = session.game.comps.get::<Menus>(ComponentId::Menus).unwrap();
    assert_eq!(menus.popup, POPUP_FIRST_LAUNCH);
    session.render_menu();
    assert_eq!(localize("Welcome to DDNet"), "Willkommen bei DDNet");
    assert_eq!(session.client.config().cl_languagefile, GERMAN);
    session.execute("cl_languagefile");
    session.update();
    session.render_menu();
    let menus = session.game.comps.get::<Menus>(ComponentId::Menus).unwrap();
    assert_eq!(menus.popup, POPUP_FIRST_LAUNCH);
    assert_eq!(session.resizes.get(), changes);
}

#[test]
fn console_language_argument_requests_reload() {
    let mut session = TestClient::new(RUSSIAN);
    session.execute("cl_languagefile languages/german.yaml");
    assert_eq!(session.client.config().cl_languagefile, GERMAN);
    session.game.process_pending(&mut session.client);

    assert!(session.game.gs.language_changed);
    assert_eq!(localize("Abort"), RUSSIAN_ABORT);
    session.update();
    assert!(!session.game.gs.language_changed);
    assert_eq!(localize("Abort"), "Abbrechen");
}

#[test]
fn console_language_change_applies_on_regular_update_and_returns_to_english() {
    let mut session = TestClient::new(RUSSIAN);
    session.execute("cl_languagefile languages/german.yaml");
    session.update();
    assert_eq!(localize("Abort"), "Abbrechen");

    session.execute("cl_languagefile \"\"");
    session.update();
    assert_eq!(session.client.config().cl_languagefile, "");
    assert_eq!(localize("Abort"), "Abort");
    assert!(!session.game.gs.language_changed);
}

#[test]
fn console_language_query_does_not_request_or_dispatch_reload() {
    let mut session = TestClient::new(RUSSIAN);
    assert!(session.game.cmds.is_empty());
    session.execute("cl_languagefile");

    assert!(session.game.cmds.is_empty());
    session.update();
    assert!(!session.game.gs.language_changed);
    assert_eq!(session.resizes.get(), 0);
    assert_eq!(session.client.config().cl_languagefile, RUSSIAN);
    assert_eq!(localize("Abort"), RUSSIAN_ABORT);
}

#[test]
fn console_legacy_language_filename_loads_yaml_on_update() {
    let mut session = TestClient::new("");
    session.execute("cl_languagefile languages/russian.txt");
    session.update();

    assert_eq!(
        normalize_language_filename(&session.client.config().cl_languagefile),
        RUSSIAN
    );
    assert_eq!(localize("Abort"), RUSSIAN_ABORT);
    assert_eq!(session.resizes.get(), 1);
}

#[test]
fn language_reload_dispatches_component_cache_invalidation_once() {
    let mut session = TestClient::new(RUSSIAN);
    session.execute("cl_languagefile languages/german.yaml");
    session.update();

    assert_eq!(session.resizes.get(), 1);
    assert_eq!(localize("Abort"), "Abbrechen");
    assert!(!session.game.gs.language_changed);
    assert!(session.game.cmds.is_empty());
    session.update();
    session.game.process_pending(&mut session.client);
    assert_eq!(session.resizes.get(), 1);
    session.execute("cl_languagefile");
    session.update();
    assert_eq!(session.resizes.get(), 1);
}
