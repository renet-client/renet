//! The 0.7 translation of the game client: `sixup_translate_game.cpp`
//! (`TranslateGameMsg`, `DoTeamChangeMessage7`, `ApplySkin7InfoFromGameMsg`)
//! and the entry point of `sixup_translate_snapshot.cpp`.

use renet_client::ClientState;
use renet_protocol::game::*;
use renet_protocol::game7 as p7;
use renet_protocol::system::{MAX_CLIENTS, country_code};
use renet_protocol::system7::MAX_SKIN_LENGTH as MAX_SKIN_LENGTH7;
use renet_shared::packer::{SANITIZE_CC, Unpacker};
use renet_snapshot::Snapshot;

use crate::component::Ctx;
use crate::snapshot::{MAX_CLAN_LENGTH, MAX_NAME_LENGTH};
use crate::state::*;
use crate::util::{str_copy, str_utf8_copy_num};

const STR_TEAM_GAME: i32 = 0;
const STR_TEAM_RED: i32 = 1;
const STR_TEAM_BLUE: i32 = 2;
const STR_TEAM_SPECTATORS: i32 = 3;

const TEAM_RED: i32 = 0;
const TEAM_BLUE: i32 = 1;

fn get_str_team7(team: i32, teamplay: bool) -> i32 {
    if teamplay {
        if team == TEAM_RED {
            return STR_TEAM_RED;
        } else if team == TEAM_BLUE {
            return STR_TEAM_BLUE;
        }
    } else if team == 0 {
        return STR_TEAM_GAME;
    }
    STR_TEAM_SPECTATORS
}

const DO_CHAT: i32 = 0;
const DO_BROADCAST: i32 = 1;
const DO_SPECIAL: i32 = 2;

const PARA_NONE: i32 = 0;
const PARA_I: i32 = 1;
const PARA_II: i32 = 2;
const PARA_III: i32 = 3;

/// `gs_GameMsgList7`: (action, parameter type, text).
const GAME_MSG_LIST7: [(i32, i32, &str); p7::NUM_GAMEMSGS as usize] = [
    (DO_CHAT, PARA_NONE, "Teams were swapped"), // GAMEMSG_TEAM_SWAP
    (DO_CHAT, PARA_NONE, "Invalid spectator id used"), // GAMEMSG_SPEC_INVALIDID
    (DO_CHAT, PARA_NONE, "Teams were shuffled"), // GAMEMSG_TEAM_SHUFFLE
    (DO_CHAT, PARA_NONE, "Teams have been balanced"), // GAMEMSG_TEAM_BALANCE
    (DO_SPECIAL, PARA_NONE, ""),                // GAMEMSG_CTF_DROP
    (DO_SPECIAL, PARA_NONE, ""),                // GAMEMSG_CTF_RETURN
    (DO_SPECIAL, PARA_I, ""),                   // GAMEMSG_TEAM_ALL
    (DO_SPECIAL, PARA_I, ""),                   // GAMEMSG_TEAM_BALANCE_VICTIM
    (DO_SPECIAL, PARA_I, ""),                   // GAMEMSG_CTF_GRAB
    (DO_SPECIAL, PARA_III, ""),                 // GAMEMSG_CTF_CAPTURE
    (DO_SPECIAL, PARA_I, ""),                   // GAMEMSG_GAME_PAUSED
];

fn add_chat_line(ctx: &mut Ctx<'_>, line: &str) {
    crate::with_slot!(ctx, chat, |c, cx| c.add_line(cx, -1, 0, line));
}

fn do_broadcast(ctx: &mut Ctx<'_>, text: &str) {
    crate::with_slot!(ctx, broadcast, |b, cx| b.do_broadcast(cx, text));
}

fn enqueue_sound(ctx: &mut Ctx<'_>, sound: i32) {
    let mut s = ctx.comps.sounds.take().expect("sounds busy");
    s.enqueue(ctx, renet_sound::components::CHN_GLOBAL, sound);
    ctx.comps.sounds = Some(s);
}

/// `DoTeamChangeMessage7(pName, ClientId, Team, pPrefix)`.
pub fn do_team_change_message7(
    ctx: &mut Ctx<'_>,
    name: &str,
    _client_id: i32,
    team: i32,
    prefix: &str,
) {
    let teams = ctx.gs.translation_context.game_flags & p7::GAMEFLAG_TEAMS != 0;
    let buf = match get_str_team7(team, teams) {
        STR_TEAM_GAME => format!("'{name}' {prefix}joined the game"),
        STR_TEAM_RED => format!("'{name}' {prefix}joined the red team"),
        STR_TEAM_BLUE => format!("'{name}' {prefix}joined the blue team"),
        _ => format!("'{name}' {prefix}joined the spectators"),
    };
    add_chat_line(ctx, &str_copy(&buf, 128));
}

/// `ApplySkin7InfoFromGameMsg(pMsg, ClientId, Conn)`.
pub fn apply_skin7_info(
    ctx: &mut Ctx<'_>,
    skin_part_names: &[String; NUM_SKINPARTS],
    use_custom_colors: &[i32; NUM_SKINPARTS],
    skin_part_colors: &[i32; NUM_SKINPARTS],
    client_id: usize,
    conn: usize,
) {
    let game_flags = ctx.gs.translation_context.game_flags;
    let mut names: [String; NUM_SKINPARTS] = Default::default();
    let mut uccs = [0; NUM_SKINPARTS];
    let mut colors = [0; NUM_SKINPARTS];
    for part in 0..NUM_SKINPARTS {
        names[part] = str_utf8_copy_num(
            &skin_part_names[part],
            renet_protocol::system7::MAX_SKIN_ARRAY_SIZE as usize,
            MAX_SKIN_LENGTH7 as usize,
        );
        uccs[part] = use_custom_colors[part];
        colors[part] = skin_part_colors[part];
    }
    ctx.comps
        .skins7()
        .validate_skin_parts(&mut names, &mut uccs, &mut colors, game_flags);
    let sixup = &mut ctx.gs.clients[client_id].sixup[conn];
    sixup.skin_part_names = names;
    sixup.use_custom_colors = uccs;
    sixup.skin_part_colors = colors;
}

/// `TranslateGameMsg(pMsgId, pUnpacker, Conn)`: the 0.6 message to handle,
/// if any (`msg.msg_id()` is the translated id).
pub fn translate_game_msg(
    ctx: &mut Ctx<'_>,
    msg_id: i32,
    unpacker: &mut Unpacker<'_>,
    conn: usize,
) -> Option<NetMsg> {
    if !ctx.client.is_sixup() {
        return ctx.gs.net_obj_handler.secure_unpack_msg(msg_id, unpacker);
    }

    let Some(raw) = ctx.gs.net_obj_handler7.secure_unpack_msg(msg_id, unpacker) else {
        if msg_id > __NETMSGTYPE_UUID_HELPER && msg_id < OFFSET_MAPITEMTYPE_UUID {
            if let Some(m) = ctx.gs.net_obj_handler.secure_unpack_msg(msg_id, unpacker) {
                return Some(m);
            }
        }
        renet_client::logger::debug_msg(
            "sixup",
            &format!(
                "dropped weird message '{}' ({}), failed on '{}'",
                p7::NetObjHandler::get_msg_name(msg_id),
                msg_id,
                ctx.gs.net_obj_handler7.failed_msg_on()
            ),
        );
        return None;
    };

    let cl_dummy = ctx.dummy();
    match raw {
        p7::NetMsg::SvMotd(m) => Some(NetMsg::SvMotd(NetMsgSvMotd { message: m.message })),
        p7::NetMsg::SvBroadcast(m) => Some(NetMsg::SvBroadcast(NetMsgSvBroadcast {
            message: m.message,
        })),
        p7::NetMsg::ClSetTeam(m) => Some(NetMsg::ClSetTeam(NetMsgClSetTeam { team: m.team })),
        p7::NetMsg::SvTeam(m) => {
            if m.client_id < 0 || m.client_id >= MAX_CLIENTS {
                renet_client::logger::debug_msg(
                    "sixup",
                    &format!("Sv_Team got invalid ClientId: {}", m.client_id),
                );
                return None;
            }
            let id = m.client_id as usize;
            if ctx.client.state() != ClientState::DemoPlayback {
                ctx.gs.clients[id].team = m.team;
                ctx.gs.translation_context.clients[id].team = m.team;
                if ctx.gs.clients[id].active {
                    crate::skins_glue::update_render_info(ctx.gs, id);
                }
            }
            if conn != cl_dummy {
                return None;
            }
            if m.silent == 0 {
                let name = ctx.gs.clients[id].name.clone();
                do_team_change_message7(ctx, &name, m.client_id, m.team, "");
            }
            None
        }
        p7::NetMsg::SvWeaponPickup(m) => Some(NetMsg::SvWeaponPickup(NetMsgSvWeaponPickup {
            weapon: m.weapon,
        })),
        p7::NetMsg::SvServerSettings(m) => {
            // 0.7 only message for ui enrichment like locked teams
            let ss = ctx.gs.translation_context.server_settings;
            if !ss.team_lock && m.team_lock != 0 {
                add_chat_line(ctx, "Teams were locked");
            } else if ss.team_lock && m.team_lock == 0 {
                add_chat_line(ctx, "Teams were unlocked");
            }
            let ss = &mut ctx.gs.translation_context.server_settings;
            ss.kick_vote = m.kick_vote != 0;
            ss.kick_min = m.kick_min;
            ss.spec_vote = m.spec_vote != 0;
            ss.team_lock = m.team_lock != 0;
            ss.team_balance = m.team_balance != 0;
            ss.player_slots = m.player_slots;
            None
        }
        p7::NetMsg::SvRaceFinish(m) => Some(NetMsg::SvRaceFinish(NetMsgSvRaceFinish {
            client_id: m.client_id,
            time: m.time,
            diff: m.diff,
            record_personal: m.record_personal,
            record_server: m.record_server,
        })),
        p7::NetMsg::SvCheckpoint(m) => Some(NetMsg::SvDDRaceTime(NetMsgSvDDRaceTime {
            time: 1,
            finish: 0,
            check: m.diff / 10,
        })),
        p7::NetMsg::SvCommandInfoRemove(m) => {
            Some(NetMsg::SvCommandInfoRemove(NetMsgSvCommandInfoRemove {
                name: m.name,
            }))
        }
        p7::NetMsg::SvCommandInfo(m) => Some(NetMsg::SvCommandInfo(NetMsgSvCommandInfo {
            name: m.name,
            args_format: m.args_format,
            help_text: m.help_text,
        })),
        p7::NetMsg::SvSkinChange(m) => {
            if m.client_id < 0 || m.client_id >= MAX_CLIENTS {
                renet_client::logger::debug_msg(
                    "sixup",
                    &format!("Sv_SkinChange got invalid ClientId: {}", m.client_id),
                );
                return None;
            }
            ctx.gs.translation_context.clients[m.client_id as usize].active = true;
            apply_skin7_info(
                ctx,
                &m.skin_part_names,
                &m.use_custom_colors,
                &m.skin_part_colors,
                m.client_id as usize,
                conn,
            );
            None
        }
        p7::NetMsg::SvVoteClearOptions(_) => {
            Some(NetMsg::SvVoteClearOptions(NetMsgSvVoteClearOptions))
        }
        p7::NetMsg::SvVoteOptionAdd(m) => Some(NetMsg::SvVoteOptionAdd(NetMsgSvVoteOptionAdd {
            description: m.description,
        })),
        p7::NetMsg::SvVoteOptionRemove(m) => {
            Some(NetMsg::SvVoteOptionRemove(NetMsgSvVoteOptionRemove {
                description: m.description,
            }))
        }
        p7::NetMsg::SvVoteOptionListAdd(_) => {
            let num_options = unpacker.get_int();
            if num_options > 14 {
                for _ in 0..num_options {
                    let description = unpacker.get_string_ex(SANITIZE_CC);
                    if unpacker.error() {
                        continue;
                    }
                    ctx.comps.voting().add_option(&description);
                }
                // 0.7 can send more vote options than the 0.6 protocol fit
                // in that case we do not translate it but just reimplement
                // what 0.6 would do
                return None;
            }
            let mut msg = NetMsgSvVoteOptionListAdd::default();
            for i in 0..num_options {
                let description = unpacker.get_string_ex(SANITIZE_CC);
                if unpacker.error() {
                    continue;
                }
                msg.num_options += 1;
                let slot = match i {
                    0 => &mut msg.description0,
                    1 => &mut msg.description1,
                    2 => &mut msg.description2,
                    3 => &mut msg.description3,
                    4 => &mut msg.description4,
                    5 => &mut msg.description5,
                    6 => &mut msg.description6,
                    7 => &mut msg.description7,
                    8 => &mut msg.description8,
                    9 => &mut msg.description9,
                    10 => &mut msg.description10,
                    11 => &mut msg.description11,
                    12 => &mut msg.description12,
                    13 => &mut msg.description13,
                    _ => &mut msg.description14,
                };
                *slot = description;
            }
            Some(NetMsg::SvVoteOptionListAdd(msg))
        }
        p7::NetMsg::SvVoteSet(m) => {
            let msg = NetMsgSvVoteSet {
                timeout: m.timeout,
                description: m.description.clone(),
                reason: m.reason.clone(),
            };
            let d = &m.description;
            let r = &m.reason;
            if m.timeout != 0 {
                if m.client_id != -1 {
                    let name = ctx.gs.clients[(m.client_id as usize).min(MAX - 1)]
                        .name
                        .clone();
                    let line = match m.type_ {
                        p7::VOTE_START_OP => Some(format!(
                            "'{name}' called vote to change server option '{d}' ({r})"
                        )),
                        p7::VOTE_START_KICK => {
                            Some(format!("'{name}' called for vote to kick '{d}' ({r})"))
                        }
                        p7::VOTE_START_SPEC => Some(format!(
                            "'{name}' called for vote to move '{d}' to spectators ({r})"
                        )),
                        _ => None,
                    };
                    if let Some(line) = line {
                        add_chat_line(ctx, &str_copy(&line, 128));
                    }
                }
            } else {
                match m.type_ {
                    p7::VOTE_START_OP => {
                        add_chat_line(
                            ctx,
                            &str_copy(&format!("Admin forced server option '{d}' ({r})"), 128),
                        );
                    }
                    p7::VOTE_START_SPEC => {
                        add_chat_line(
                            ctx,
                            &str_copy(&format!("Admin moved '{d}' to spectator ({r})"), 128),
                        );
                    }
                    p7::VOTE_END_ABORT => {
                        reset_voting(ctx);
                        add_chat_line(ctx, "Vote aborted");
                    }
                    p7::VOTE_END_PASS => {
                        reset_voting(ctx);
                        add_chat_line(
                            ctx,
                            if m.client_id == -1 {
                                "Admin forced vote yes"
                            } else {
                                "Vote passed"
                            },
                        );
                    }
                    p7::VOTE_END_FAIL => {
                        reset_voting(ctx);
                        add_chat_line(
                            ctx,
                            if m.client_id == -1 {
                                "Admin forced vote no"
                            } else {
                                "Vote failed"
                            },
                        );
                    }
                    _ => {}
                }
            }
            Some(NetMsg::SvVoteSet(msg))
        }
        p7::NetMsg::SvVoteStatus(m) => Some(NetMsg::SvVoteStatus(NetMsgSvVoteStatus {
            yes: m.yes,
            no: m.no,
            pass: m.pass,
            total: m.total,
        })),
        p7::NetMsg::SvReadyToEnter(_) => Some(NetMsg::SvReadyToEnter(NetMsgSvReadyToEnter)),
        p7::NetMsg::SvClientDrop(m) => {
            if m.client_id < 0 || m.client_id >= MAX_CLIENTS {
                renet_client::logger::debug_msg(
                    "sixup",
                    &format!("Sv_ClientDrop got invalid ClientId: {}", m.client_id),
                );
                return None;
            }
            ctx.gs.translation_context.clients[m.client_id as usize].reset();
            if m.silent != 0 {
                return None;
            }
            if conn != cl_dummy {
                return None;
            }
            let name = &ctx.gs.clients[m.client_id as usize].name;
            let line = if !m.reason.is_empty() {
                format!("'{}' has left the game ({})", name, m.reason)
            } else {
                format!("'{}' has left the game", name)
            };
            add_chat_line(ctx, &str_copy(&line, 128));
            None
        }
        p7::NetMsg::SvClientInfo(m) => {
            if m.client_id < 0 || m.client_id >= MAX_CLIENTS {
                renet_client::logger::debug_msg(
                    "sixup",
                    &format!("Sv_ClientInfo got invalid ClientId: {}", m.client_id),
                );
                return None;
            }
            let tc = &mut ctx.gs.translation_context;
            if m.local != 0 {
                tc.local_client_id[conn] = m.client_id;
            }
            let c = &mut tc.clients[m.client_id as usize];
            c.active = true;
            c.team = m.team;
            c.name = str_copy(&m.name, MAX_NAME_LENGTH as usize);
            c.clan = str_copy(&m.clan, MAX_CLAN_LENGTH as usize);
            c.country = m.country;
            if !(country_code::MINIMUM..=country_code::MAXIMUM).contains(&c.country) {
                c.country = country_code::DEFAULT;
            }
            apply_skin7_info(
                ctx,
                &m.skin_part_names,
                &m.use_custom_colors,
                &m.skin_part_colors,
                m.client_id as usize,
                conn,
            );
            if ctx.gs.translation_context.local_client_id[conn] == -1 {
                return None;
            }
            if m.silent != 0 || m.local != 0 {
                return None;
            }
            if conn != cl_dummy {
                return None;
            }
            do_team_change_message7(ctx, &m.name, m.client_id, m.team, "entered and ");
            None
        }
        p7::NetMsg::SvGameInfo(m) => {
            let tc = &mut ctx.gs.translation_context;
            tc.game_flags = m.game_flags;
            tc.score_limit = m.score_limit;
            tc.time_limit = m.time_limit;
            tc.match_num = m.match_num;
            tc.match_current = m.match_current;
            tc.should_send_game_info = true;
            None
        }
        p7::NetMsg::SvEmoticon(m) => Some(NetMsg::SvEmoticon(NetMsgSvEmoticon {
            client_id: m.client_id,
            emoticon: m.emoticon,
        })),
        p7::NetMsg::SvKillMsg(m) => Some(NetMsg::SvKillMsg(NetMsgSvKillMsg {
            // 0.7 uses -1 and -2 for deaths without a killer, 0.6 uses the
            // victim itself
            killer: if m.killer < 0 { m.victim } else { m.killer },
            victim: m.victim,
            weapon: m.weapon,
            mode_special: m.mode_special,
        })),
        p7::NetMsg::SvChat(m) => {
            let (team, client_id) = if m.mode == p7::CHAT_WHISPER {
                let receive = m.target_id == ctx.gs.translation_context.local_client_id[conn];
                (
                    if receive { 3 } else { 2 },
                    if receive { m.client_id } else { m.target_id },
                )
            } else {
                (if m.mode == p7::CHAT_TEAM { 1 } else { 0 }, m.client_id)
            };
            Some(NetMsg::SvChat(NetMsgSvChat {
                team,
                client_id,
                message: m.message,
            }))
        }
        p7::NetMsg::SvGameMsg(_) => {
            translate_game_msg7(ctx, unpacker, conn);
            None
        }
        _ => {
            let line = format!(
                "dropped weird message '{}' ({}), failed on '{}'",
                p7::NetObjHandler::get_msg_name(msg_id),
                msg_id,
                ctx.gs.net_obj_handler7.failed_msg_on()
            );
            ctx.client.console.print(
                renet_console::OUTPUT_LEVEL_ADDINFO,
                "client",
                &str_copy(&line, 256),
                renet_console::CONSOLE_DEFAULT_COLOR,
            );
            None
        }
    }
}

fn reset_voting(ctx: &mut Ctx<'_>) {
    let mut v = ctx.comps.voting.take().expect("voting busy");
    crate::component::Component::on_reset(&mut *v, ctx);
    ctx.comps.voting = Some(v);
}

/// The `NETMSGTYPE_SV_GAMEMSG` branch of `TranslateGameMsg`.
fn translate_game_msg7(ctx: &mut Ctx<'_>, unpacker: &mut Unpacker<'_>, conn: usize) {
    let game_msg_id = unpacker.get_int();
    let cl_dummy = ctx.dummy();

    // Prints chat message only once even if it is being sent to main tee
    // and dummy
    let send_chat = |ctx: &mut Ctx<'_>, text: &str| {
        if game_msg_id != p7::GAMEMSG_TEAM_BALANCE_VICTIM
            && game_msg_id != p7::GAMEMSG_SPEC_INVALIDID
            && conn != cl_dummy
        {
            return;
        }
        add_chat_line(ctx, text);
    };

    // check for valid gamemsgid
    if game_msg_id < 0 || game_msg_id >= p7::NUM_GAMEMSGS {
        return;
    }
    let (action, para_type, text) = GAME_MSG_LIST7[game_msg_id as usize];

    let mut para_i = [0i32; 3];
    let num_para_i = match para_type {
        PARA_I => 1,
        PARA_II => 2,
        PARA_III => 3,
        _ => 0,
    };
    for p in para_i.iter_mut().take(num_para_i) {
        *p = unpacker.get_int();
    }

    // check for unpacking errors
    if unpacker.error() {
        return;
    }

    // handle special messages
    let team_play = ctx.gs.translation_context.game_flags & p7::GAMEFLAG_TEAMS != 0;
    if action == DO_SPECIAL {
        match game_msg_id {
            p7::GAMEMSG_CTF_DROP => {
                if conn == cl_dummy {
                    enqueue_sound(ctx, SOUND_CTF_DROP);
                }
            }
            p7::GAMEMSG_CTF_RETURN => {
                if conn == cl_dummy {
                    enqueue_sound(ctx, SOUND_CTF_RETURN);
                }
            }
            p7::GAMEMSG_TEAM_ALL => {
                let msg = match get_str_team7(para_i[0], team_play) {
                    STR_TEAM_GAME => "All players were moved to the game",
                    STR_TEAM_RED => "All players were moved to the red team",
                    STR_TEAM_BLUE => "All players were moved to the blue team",
                    _ => "All players were moved to the spectators",
                };
                do_broadcast(ctx, msg); // client side broadcast
            }
            p7::GAMEMSG_TEAM_BALANCE_VICTIM => {
                let msg = match get_str_team7(para_i[0], team_play) {
                    STR_TEAM_RED => "You were moved to the red team due to team balancing",
                    STR_TEAM_BLUE => "You were moved to the blue team due to team balancing",
                    _ => "",
                };
                do_broadcast(ctx, msg); // client side broadcast
            }
            p7::GAMEMSG_CTF_GRAB => {
                if conn == cl_dummy {
                    enqueue_sound(ctx, SOUND_CTF_GRAB_EN);
                }
            }
            p7::GAMEMSG_GAME_PAUSED => {
                let client_id = para_i[0].clamp(0, MAX_CLIENTS - 1) as usize;
                let buf = format!("'{}' initiated a pause", ctx.gs.clients[client_id].name);
                send_chat(ctx, &str_copy(&buf, 256));
            }
            p7::GAMEMSG_CTF_CAPTURE => {
                if conn == cl_dummy {
                    enqueue_sound(ctx, SOUND_CTF_CAPTURE);
                }
                let client_id = para_i[1].clamp(0, MAX_CLIENTS - 1) as usize;
                ctx.gs.stats[client_id].flag_captures += 1;

                let time = para_i[2] as f32 / ctx.client.game_tick_speed() as f32;
                let name = ctx.gs.clients[client_id].name.clone();
                let flag = if para_i[0] != 0 { "blue" } else { "red" };
                let buf = if time <= 60.0 {
                    format!("The {flag} flag was captured by '{name}' ({time:.2} seconds)")
                } else {
                    format!("The {flag} flag was captured by '{name}'")
                };
                send_chat(ctx, &str_copy(&buf, 256));
            }
            _ => {}
        }
        return;
    }

    // build message
    let text = if num_para_i == 0 { text } else { "" };

    // handle message
    match action {
        DO_CHAT => send_chat(ctx, text),
        DO_BROADCAST => do_broadcast(ctx, text), // client side broadcast
        _ => {}
    }
}

/// `TranslateSnap` (`sixup_translate_snapshot.cpp`): the 0.6 snapshot of
/// a 0.7 snapshot.
pub fn translate_snap(
    ctx: &mut Ctx<'_>,
    src7: &mut Snapshot,
    conn: usize,
    dummy: bool,
) -> Result<Snapshot, i32> {
    crate::sixup_snapshot::translate_snap(ctx, src7, conn, dummy)
}
