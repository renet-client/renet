//! A minimal game client for running the engine client headless: it does
//! what `CGameClient` must do for a connection to work (snapshot item
//! sizes, start info, entering the game on `Sv_ReadyToEnter`, sending
//! inputs) and logs chat, broadcasts and the MOTD like `CChat` does
//! (`chat/all: name: text`, `chat/server: *** text`). It registers `say`
//! and `say_team`. It is a stand-in until the game client crate exists.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use renet_console::CFGFLAG_CLIENT;
use renet_net::time::{time_freq, time_get};
use renet_protocol::game::{self, NetMsg, NetObjHandler};
use renet_protocol::system::{MSGFLAG_FLUSH, MSGFLAG_VITAL};
use renet_shared::packer::Unpacker;

use crate::client::{CONN_MAIN, Client, SNAP_CURRENT};
use crate::interfaces::GameClient;
use crate::logger as log;

/// `SERVER_MSG` client id of chat lines.
const SERVER_MSG: i32 = -1;

/// The headless stand-in for `CGameClient`.
pub struct HeadlessGameClient {
    handler: NetObjHandler,
    say_queue: Rc<RefCell<VecDeque<(i32, String)>>>,
    names: Vec<String>,
    last_send_time: i64,
    last_flags: i32,
    ddnet_version_str: String,
    /// Counts for tests and the log: snapshots seen, chat lines.
    pub snapshots_seen: u64,
    pub chat_lines: Vec<String>,
}

impl Default for HeadlessGameClient {
    fn default() -> Self {
        let ddnet_version_str = match renet_protocol::version::GIT_SHORTREV_HASH {
            Some(h) => format!(
                "{} {} ({h})",
                renet_protocol::version::GAME_NAME,
                renet_protocol::version::GAME_RELEASE_VERSION
            ),
            None => format!(
                "{} {}",
                renet_protocol::version::GAME_NAME,
                renet_protocol::version::GAME_RELEASE_VERSION
            ),
        };
        HeadlessGameClient {
            handler: NetObjHandler::new(),
            say_queue: Rc::default(),
            names: vec![String::new(); renet_protocol::system::MAX_CLIENTS as usize],
            last_send_time: 0,
            last_flags: -1,
            ddnet_version_str,
            snapshots_seen: 0,
            chat_lines: Vec::new(),
        }
    }
}

impl HeadlessGameClient {
    fn chat_line(&mut self, team: i32, client_id: i32, text: &str) {
        let (from, line) = if client_id == -2 {
            ("chat/client", text.to_owned())
        } else if client_id == SERVER_MSG {
            ("chat/server", format!("*** {text}"))
        } else {
            let name = usize::try_from(client_id)
                .ok()
                .and_then(|i| self.names.get(i))
                .cloned()
                .unwrap_or_default();
            (
                if team != 0 { "chat/team" } else { "chat/all" },
                format!("{name}: {text}"),
            )
        };
        log::info(from, &line);
        self.chat_lines.push(line);
    }
}

impl GameClient for HeadlessGameClient {
    fn on_console_init(&mut self, client: &mut Client) {
        for (name, team) in [("say", 0), ("say_team", 1)] {
            let q = self.say_queue.clone();
            client.console.register(
                name,
                "r[message]",
                CFGFLAG_CLIENT,
                Rc::new(move |_c, r| q.borrow_mut().push_back((team, r.get_string(0).to_owned()))),
                "Say in chat",
            );
        }
    }

    fn on_init(&mut self, client: &mut Client) {
        // setup item sizes
        for i in 0..game::NUM_NETOBJTYPES {
            client.snap_set_staticsize(i, NetObjHandler::get_obj_size(i) as usize);
        }
        // HACK: only set static size for items, which were available in the
        // first 0.7 release so new items don't break the snapshot delta
        for i in 0..23 {
            client.snap_set_staticsize7(
                i,
                renet_protocol::game7::NetObjHandler::get_obj_size(i) as usize,
            );
        }
    }

    fn on_connected(&mut self, client: &mut Client) {
        if client.state() == crate::client::ClientState::DemoPlayback {
            return;
        }
        // send the initial info
        let cfg = client.config();
        let msg = game::NetMsgClStartInfo {
            name: client.player_name().to_owned(),
            clan: cfg.player_clan.clone(),
            country: cfg.player_country,
            skin: cfg.player_skin.clone(),
            use_custom_color: cfg.player_use_custom_color,
            color_body: cfg.player_color_body as i32,
            color_feet: cfg.player_color_feet as i32,
        };
        client.send_pack_msg(CONN_MAIN, &msg, MSGFLAG_VITAL | MSGFLAG_FLUSH, false);
        // we should keep this in for now, because otherwise you can't
        // spectate people at start
        client.rcon("crashmeplx");
    }

    fn on_update(&mut self, client: &mut Client) {
        loop {
            let Some((team, text)) = self.say_queue.borrow_mut().pop_front() else {
                break;
            };
            let msg = game::NetMsgClSay {
                team,
                message: text,
            };
            client.send_pack_msg_active(&msg, MSGFLAG_VITAL, false);
        }
    }

    fn on_shutdown(&mut self, _client: &mut Client) {
        log::info(
            "headless",
            &format!("received {} snapshots", self.snapshots_seen),
        );
    }

    fn on_new_snapshot(&mut self, client: &mut Client, _dummy_swapped: bool) {
        self.snapshots_seen += 1;
        if self.snapshots_seen.is_multiple_of(250) {
            log::info(
                "headless",
                &format!(
                    "{} snapshots, game tick {}",
                    self.snapshots_seen,
                    client.game_tick(CONN_MAIN)
                ),
            );
        }
        let num = client.snap_num_items(SNAP_CURRENT);
        for i in 0..num {
            let item = client.snap_get_item(SNAP_CURRENT, i);
            if item.type_ == game::NETOBJTYPE_CLIENTINFO
                && (0..self.names.len() as i32).contains(&item.id)
                && let Some(name) = item
                    .data
                    .get(..4)
                    .and_then(renet_map::mapitems::ints_to_str)
            {
                self.names[item.id as usize] = String::from_utf8_lossy(&name).into_owned();
            }
        }
    }

    fn on_message(
        &mut self,
        client: &mut Client,
        msg_id: i32,
        unpacker: &mut Unpacker<'_>,
        conn: usize,
        dummy: bool,
    ) {
        let Some(msg) = self.handler.secure_unpack_msg(msg_id, unpacker) else {
            return;
        };
        match msg {
            NetMsg::SvReadyToEnter(_) => client.enter_game(self, conn),
            NetMsg::SvChat(m) if !dummy => self.chat_line(m.team, m.client_id, &m.message),
            NetMsg::SvBroadcast(m) if !dummy => log::info("broadcast", &m.message),
            NetMsg::SvMotd(m) if !dummy && !m.message.is_empty() => log::info("motd", &m.message),
            _ => {}
        }
    }

    fn on_snap_input(
        &mut self,
        _client: &mut Client,
        data: &mut [i32],
        _dummy: bool,
        _force: bool,
    ) -> i32 {
        // CControls::SnapInput: an idle player, sent when the flags change
        // and at least at 25 Hz.
        // PLAYERFLAG_INPUT_ABSOLUTE: CControls::EMouseInputType::AUTOMATED (the initial value)
        let flags = game::PLAYERFLAG_PLAYING | game::PLAYERFLAG_INPUT_ABSOLUTE;
        let now = time_get();
        let send = flags != self.last_flags || now > self.last_send_time + time_freq() / 25;
        // m_Direction, m_TargetX, m_TargetY, m_Jump, m_Fire, m_Hook,
        // m_PlayerFlags, m_WantedWeapon, m_NextWeapon, m_PrevWeapon
        let input = [0, 1, 0, 0, 0, 0, flags, 0, 0, 0];
        data[..10].copy_from_slice(&input);
        self.last_flags = flags;
        if !send {
            return 0;
        }
        self.last_send_time = now;
        (std::mem::size_of::<game::NetObjPlayerInput>()) as i32
    }

    fn on_rcon_line(&mut self, _client: &mut Client, line: &str) {
        log::info("rcon", line);
    }

    fn echo(&mut self, _client: &mut Client, line: &str) {
        self.chat_line(0, -2, line);
    }

    fn ddnet_version_str(&self) -> String {
        self.ddnet_version_str.clone()
    }
}
