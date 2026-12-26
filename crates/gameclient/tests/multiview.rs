use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use renet_client::{Client, GameClient as _, HeadlessInput};
use renet_console::config::ConfigManager;
use renet_console::{CFGFLAG_CLIENT, Console};
use renet_engine::storage::Storage;
use renet_gameclient::headless::{NullBackend, SharedGraphics, SharedSound};
use renet_gameclient::text_storage::TextStorage;
use renet_gameclient::{GameClient, Media};
use renet_protocol::game::NetObjPlayerInfo;

struct TestSession {
    client: Client,
    game: GameClient,
}

impl TestSession {
    fn new() -> Self {
        let storage = Arc::new(Storage::create_local().expect("local storage"));
        let mut console = Console::new(CFGFLAG_CLIENT);
        let config_manager = ConfigManager::init(&mut console);
        let graphics = Rc::new(RefCell::new(renet_graphics::Graphics::new(
            renet_graphics::GfxConfig::default(),
            Box::new(NullBackend),
            Some(Box::new(TextStorage(storage.clone()))),
        )));
        assert_eq!(graphics.borrow_mut().init(), 0);
        let sound = Rc::new(RefCell::new(renet_sound::Sound::new(
            Box::new(renet_sound::device::NullBackend),
            None,
        )));
        let media = Media {
            graphics,
            text: None,
            create_text: false,
            sound,
            render_tools: RefCell::new(None),
            ui: RefCell::new(renet_ui::Ui::new()),
            engine_text: Rc::new(RefCell::new(None)),
        };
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
        client.config_mut().snd_enable = 0;
        let mut game = GameClient::new(media);
        client.register_commands();
        game.on_console_init(&mut client);
        Self { client, game }
    }
}

#[test]
fn multiview_empty_activation_resets_without_panic() {
    let mut s = TestSession::new();
    let mut ctx = s.game.ctx(&mut s.client);
    ctx.comps.multi_view().set_activated(true);

    let mut mv = ctx.comps.multi_view.take().expect("multi_view present");
    mv.update_activation(&mut ctx);
    ctx.comps.multi_view = Some(mv);

    assert!(!ctx.comps.multi_view().is_activated());
}

#[test]
fn multiview_activation_update_and_reset_with_player_do_not_panic() {
    let mut s = TestSession::new();
    let mut ctx = s.game.ctx(&mut s.client);
    ctx.gs.snap.spec_info.active = true;
    ctx.gs.snap.spec_info.spectator_id = 0;
    ctx.gs.snap.characters[0].active = true;
    ctx.gs.snap.player_infos[0] = Some(NetObjPlayerInfo {
        local: 0,
        client_id: 0,
        team: 0,
        score: 0,
        latency: 0,
    });
    ctx.comps.camera().zoom = 1.0;
    ctx.comps.multi_view().set_activated(true);

    let mut mv = ctx.comps.multi_view.take().expect("multi_view present");
    mv.update_activation(&mut ctx);
    ctx.comps.multi_view = Some(mv);
    assert!(ctx.comps.multi_view().is_activated());

    let mut mv = ctx.comps.multi_view.take().expect("multi_view present");
    mv.update_view(&mut ctx);
    ctx.comps.multi_view = Some(mv);
    assert!(ctx.gs.snap.spec_info.use_position);

    ctx.comps.multi_view().set_activated(false);
    let mut mv = ctx.comps.multi_view.take().expect("multi_view present");
    mv.check_reset(&mut ctx);
    ctx.comps.multi_view = Some(mv);
    assert!(!ctx.comps.multi_view().is_activated());
}
