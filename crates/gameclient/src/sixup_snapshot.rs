//! `sixup_translate_snapshot.cpp`: `TranslateSnap` (the 0.6 snapshot of a
//! 0.7 snapshot) and `OnDemoRecSnap7` (the 0.7 snapshot a demo records).

use renet_client::demo_glue::GlobalUuids;
use renet_protocol::game::*;
use renet_protocol::game7 as p7;
use renet_protocol::system::{MAX_CLIENTS, country_code};
use renet_shared::packer::Unpacker;
use renet_snapshot::{OFFSET_UUID, Snapshot, SnapshotBuilder, UUID_UNKNOWN};

use crate::component::Ctx;
use crate::state::{NUM_SKINPARTS, obj_ints, read_obj};

/// `PlayerFlags_SevenToSix(Flags)`.
pub fn player_flags_seven_to_six(flags: i32) -> i32 {
    let mut six = 0;
    if flags & p7::PLAYERFLAG_CHATTING != 0 {
        six |= PLAYERFLAG_CHATTING;
    }
    if flags & p7::PLAYERFLAG_SCOREBOARD != 0 {
        six |= PLAYERFLAG_SCOREBOARD;
    }
    if flags & p7::PLAYERFLAG_AIM != 0 {
        six |= PLAYERFLAG_AIM;
    }
    six
}

/// `PickupType_SevenToSix(Type7, Type6, SubType6)`: `(type, subtype)`.
pub fn pickup_type_seven_to_six(type7: i32) -> (i32, i32) {
    let mut sub_type6 = 0;
    let mut type6 = POWERUP_WEAPON;
    match type7 {
        p7::PICKUP_HEALTH | p7::PICKUP_ARMOR => type6 = type7,
        p7::PICKUP_GRENADE => sub_type6 = WEAPON_GRENADE,
        p7::PICKUP_SHOTGUN => sub_type6 = WEAPON_SHOTGUN,
        p7::PICKUP_LASER => sub_type6 = WEAPON_LASER,
        p7::PICKUP_GUN => sub_type6 = WEAPON_GUN,
        p7::PICKUP_HAMMER => sub_type6 = WEAPON_HAMMER,
        p7::PICKUP_NINJA => {
            sub_type6 = WEAPON_NINJA;
            type6 = POWERUP_NINJA;
        }
        _ => {
            // dbg_msg("sixup", "ERROR: failed to translate weapon=%d to 0.6", Type7);
        }
    }
    (type6, sub_type6)
}

/// `IntsToStr` into a buffer of `size` bytes (empty when not valid UTF-8).
fn ints_to_string(ints: &[i32], size: usize) -> String {
    match renet_map::mapitems::ints_to_str(ints) {
        Some(b) => crate::util::str_copy(&String::from_utf8_lossy(&b), size),
        None => String::new(),
    }
}

/// `StrToInts` into `N` ints.
fn str_to_ints<const N: usize>(s: &str) -> [i32; N] {
    let mut ints = [0; N];
    renet_map::mapitems::str_to_ints(&mut ints, s.as_bytes());
    ints
}

/// `TranslateSnap(pSnapDstSix, pSnapSrcSeven, Conn, Dummy)`.
pub fn translate_snap(
    ctx: &mut Ctx<'_>,
    src7: &mut Snapshot,
    conn: usize,
    _dummy: bool,
) -> Result<Snapshot, i32> {
    let uuids = GlobalUuids;
    let mut builder = SnapshotBuilder::new();
    builder.init(false);

    let local_time = ctx.client.local_time();
    let game_tick = ctx.client.game_tick(ctx.dummy());

    let mut player_infos_race: [Option<p7::NetObjPlayerInfoRace>; crate::state::MAX] =
        [None; crate::state::MAX];

    let mut spectator_id = -3;

    for i in 0..src7.num_items() {
        let size = src7.get_item_size(i);
        let item_type = src7.get_item_type(i, &uuids);

        if item_type <= 0 {
            // Don't add extended item type descriptions, they get
            // added implicitly (== 0).
            //
            // Don't add items of unknown item types either (< 0).
            continue;
        }

        let item = src7.get_item(i);
        let id = item.id();
        let data = &item.data()[..(size / 4) as usize];

        // ddnet ex snap items
        if item_type >= OFFSET_UUID {
            let bytes: Vec<u8> = bytemuck::cast_slice(data).to_vec();
            let mut unpacker = Unpacker::new(&bytes);
            let handler = &mut ctx.gs.net_obj_handler;
            let Some(raw) = handler.secure_unpack_obj(item_type, &mut unpacker) else {
                if item_type != UUID_UNKNOWN {
                    renet_client::logger::debug_msg(
                        "sixup",
                        &format!(
                            "dropped weird ddnet ex object '{}' ({}), failed on '{}'",
                            NetObjHandler::get_obj_name(item_type),
                            item_type,
                            handler.failed_obj_on()
                        ),
                    );
                }
                continue;
            };
            let item_size = (NetObjHandler::get_unpacked_obj_size(item_type) / 4) as usize;
            let raw = raw[..item_size.min(raw.len())].to_vec();
            builder.new_item(item_type, id, &raw, &uuids);
            continue;
        }

        if ctx.gs.net_obj_handler7.validate_obj(item_type, data) != 0 {
            renet_client::logger::debug_msg(
                "sixup",
                &format!(
                    "invalidated index={} type={} ({}) size={} id={}",
                    i,
                    item_type,
                    p7::NetObjHandler::get_obj_name(item_type),
                    size,
                    id
                ),
            );
            src7.invalidate_item(i);
            continue;
        }

        if item_type == p7::NETOBJTYPE_PLAYERINFORACE {
            let info: p7::NetObjPlayerInfoRace = read_obj(data);
            if id < MAX_CLIENTS && ctx.gs.translation_context.clients[id as usize].active {
                player_infos_race[id as usize] = Some(info);
            }
        } else if item_type == p7::NETOBJTYPE_SPECTATORINFO {
            let spec7: p7::NetObjSpectatorInfo = read_obj(data);
            spectator_id = spec7.spectator_id;
            if spec7.spec_mode == p7::SPEC_FREEVIEW {
                spectator_id = SPEC_FREEVIEW;
            }
        }
    }

    let tc = &mut ctx.gs.translation_context;

    // hack to put game info in the snap
    // even though in 0.7 we get it as a game message
    // this message has to be on the top
    // the client looks at the items in order and needs the gameinfo at the top
    // otherwise it will not render skins with team colors
    if tc.should_send_game_info {
        let mut game_state_flags_six = 0;
        if tc.game_state_flags7 & p7::GAMESTATEFLAG_GAMEOVER != 0 {
            game_state_flags_six |= GAMESTATEFLAG_GAMEOVER;
        }
        if tc.game_state_flags7 & p7::GAMESTATEFLAG_SUDDENDEATH != 0 {
            game_state_flags_six |= GAMESTATEFLAG_SUDDENDEATH;
        }
        if tc.game_state_flags7 & p7::GAMESTATEFLAG_PAUSED != 0 {
            game_state_flags_six |= GAMESTATEFLAG_PAUSED;
        }

        // This is a 0.7 only flag that we just ignore for now:
        // GAMESTATEFLAG_ROUNDOVER

        let mut info6 = NetObjGameInfo {
            game_flags: tc.game_flags,
            game_state_flags: game_state_flags_six,
            round_start_tick: tc.game_start_tick7,
            warmup_timer: 0, // removed in 0.7
            ..Default::default()
        };
        if tc.game_state_flags7 & p7::GAMESTATEFLAG_WARMUP != 0 {
            info6.warmup_timer = tc.game_state_end_tick7 - game_tick;
        }
        if tc.game_state_flags7 & p7::GAMESTATEFLAG_STARTCOUNTDOWN != 0 {
            info6.warmup_timer = tc.game_state_end_tick7 - game_tick;
        }

        // hack to port 0.7 race timer to ddnet warmup gametimer hack
        let mut timer_client_id = tc.local_client_id[conn];
        if spectator_id >= 0 {
            timer_client_id = spectator_id;
        }
        let race_info = if timer_client_id == -1 {
            None
        } else {
            player_infos_race[timer_client_id as usize]
        };
        if let Some(race_info) = race_info {
            info6.warmup_timer = -race_info.race_start_tick;
            info6.game_state_flags |= GAMESTATEFLAG_RACETIME;
        }

        info6.score_limit = tc.score_limit;
        info6.time_limit = tc.time_limit;
        info6.round_num = tc.match_num;
        info6.round_current = tc.match_current;

        builder.new_item(NETOBJTYPE_GAMEINFO, 0, obj_ints(&info6), &uuids);
    }

    for i in 0..MAX_CLIENTS as usize {
        let client = &tc.clients[i];
        if !client.active {
            continue;
        }

        let info6 = NetObjClientInfo {
            name: str_to_ints(&client.name),
            clan: str_to_ints(&client.clan),
            country: client.country,
            skin: str_to_ints("default"),
            use_custom_color: 0,
            color_body: 0,
            color_feet: 0,
        };
        builder.new_item(NETOBJTYPE_CLIENTINFO, i as i32, obj_ints(&info6), &uuids);
    }

    let mut new_game_data = false;

    for i in 0..src7.num_items() {
        let item_type = src7.get_item_type(i, &uuids);
        let size = src7.get_item_size(i);
        let item = src7.get_item(i);
        let id = item.id();
        let data = &item.data()[..(size / 4).max(0) as usize];
        let tc = &mut ctx.gs.translation_context;
        // the first few items are a full match
        // no translation needed
        if item_type == p7::NETOBJTYPE_PROJECTILE
            || item_type == p7::NETOBJTYPE_LASER
            || item_type == p7::NETOBJTYPE_FLAG
        {
            builder.new_item(item_type, id, data, &uuids);
        } else if item_type == p7::NETOBJTYPE_PICKUP {
            let pickup7: p7::NetObjPickup = read_obj(data);
            let (type_, subtype) = pickup_type_seven_to_six(pickup7.type_);
            let pickup6 = NetObjPickup {
                x: pickup7.x,
                y: pickup7.y,
                type_,
                subtype,
            };
            builder.new_item(NETOBJTYPE_PICKUP, id, obj_ints(&pickup6), &uuids);
        } else if item_type == p7::NETOBJTYPE_GAMEDATA {
            let game_data: p7::NetObjGameData = read_obj(data);
            tc.game_state_flags7 = game_data.game_state_flags;
            tc.game_start_tick7 = game_data.game_start_tick;
            tc.game_state_end_tick7 = game_data.game_state_end_tick;
        } else if item_type == p7::NETOBJTYPE_GAMEDATATEAM {
            // 0.7 added GameDataTeam and GameDataFlag
            // both items merged together have all fields of the 0.6 GameData
            // so if we get either one of them we store the details in the translation context
            // and build one GameData snap item after this loop
            let team7: p7::NetObjGameDataTeam = read_obj(data);
            tc.team_score_red = team7.teamscore_red;
            tc.team_score_blue = team7.teamscore_blue;
            new_game_data = true;
        } else if item_type == p7::NETOBJTYPE_GAMEDATAFLAG {
            let flag7: p7::NetObjGameDataFlag = read_obj(data);
            tc.flag_carrier_red = flag7.flag_carrier_red;
            tc.flag_carrier_blue = flag7.flag_carrier_blue;
            new_game_data = true;

            // used for blinking the flags in the hud
            // but that already works the 0.6 way
            // and is covered by the NETOBJTYPE_GAMEDATA translation
        } else if item_type == p7::NETOBJTYPE_CHARACTER {
            let char7: p7::NetObjCharacter = read_obj(data);

            // character core is unchanged
            let mut char6 = NetObjCharacter {
                character_core: read_obj(data),
                ..Default::default()
            };

            char6.player_flags = 0;
            if (0..MAX_CLIENTS).contains(&id) {
                char6.player_flags =
                    player_flags_seven_to_six(tc.clients[id as usize].player_flags7);
            }
            char6.health = char7.health;
            char6.armor = char7.armor;
            char6.ammo_count = char7.ammo_count;
            char6.weapon = char7.weapon;
            char6.emote = char7.emote;
            char6.attack_tick = char7.attack_tick;
            builder.new_item(NETOBJTYPE_CHARACTER, id, obj_ints(&char6), &uuids);

            let core = &char7.character_core;
            let sound = |builder: &mut SnapshotBuilder, sound_id: i32| {
                let s = NetEventSoundWorld {
                    common: NetEventCommon {
                        x: core.x,
                        y: core.y,
                    },
                    sound_id,
                };
                builder.new_item(NETEVENTTYPE_SOUNDWORLD, id, obj_ints(&s), &uuids);
            };

            if char7.triggered_events & p7::COREEVENTFLAG_HOOK_ATTACH_PLAYER != 0 {
                sound(&mut builder, SOUND_HOOK_ATTACH_PLAYER);
            }

            if tc.local_client_id[conn] != id {
                if char7.triggered_events & p7::COREEVENTFLAG_GROUND_JUMP != 0 {
                    sound(&mut builder, SOUND_PLAYER_JUMP);
                }
                if char7.triggered_events & p7::COREEVENTFLAG_HOOK_ATTACH_GROUND != 0 {
                    sound(&mut builder, SOUND_HOOK_ATTACH_GROUND);
                }
                if char7.triggered_events & p7::COREEVENTFLAG_HOOK_HIT_NOHOOK != 0 {
                    sound(&mut builder, SOUND_HOOK_NOATTACH);
                }
            }
        } else if item_type == p7::NETOBJTYPE_PLAYERINFO {
            let info7: p7::NetObjPlayerInfo = read_obj(data);
            let mut info6 = NetObjPlayerInfo {
                local: (tc.local_client_id[conn] == id) as i32,
                client_id: id,
                team: 0,
                ..Default::default()
            };
            if (0..MAX_CLIENTS).contains(&id) {
                info6.team = tc.clients[id as usize].team;
                tc.clients[id as usize].player_flags7 = info7.player_flags;
            }
            info6.score = info7.score;
            info6.latency = info7.latency;
            builder.new_item(NETOBJTYPE_PLAYERINFO, id, obj_ints(&info6), &uuids);
        } else if item_type == p7::NETOBJTYPE_SPECTATORINFO {
            let spec7: p7::NetObjSpectatorInfo = read_obj(data);
            let mut spec6 = NetObjSpectatorInfo {
                spectator_id: spec7.spectator_id,
                x: spec7.x,
                y: spec7.y,
            };
            if spec7.spec_mode == p7::SPEC_FREEVIEW {
                spec6.spectator_id = SPEC_FREEVIEW;
            }
            builder.new_item(NETOBJTYPE_SPECTATORINFO, id, obj_ints(&spec6), &uuids);
        } else if item_type == p7::NETEVENTTYPE_EXPLOSION {
            let e7: p7::NetEventExplosion = read_obj(data);
            let e6 = NetEventExplosion {
                common: NetEventCommon {
                    x: e7.common.x,
                    y: e7.common.y,
                },
            };
            builder.new_item(NETEVENTTYPE_EXPLOSION, id, obj_ints(&e6), &uuids);
        } else if item_type == p7::NETEVENTTYPE_SPAWN {
            let e7: p7::NetEventSpawn = read_obj(data);
            let e6 = NetEventSpawn {
                common: NetEventCommon {
                    x: e7.common.x,
                    y: e7.common.y,
                },
            };
            builder.new_item(NETEVENTTYPE_SPAWN, id, obj_ints(&e6), &uuids);
        } else if item_type == p7::NETEVENTTYPE_HAMMERHIT {
            let e7: p7::NetEventHammerHit = read_obj(data);
            let e6 = NetEventHammerHit {
                common: NetEventCommon {
                    x: e7.common.x,
                    y: e7.common.y,
                },
            };
            builder.new_item(NETEVENTTYPE_HAMMERHIT, id, obj_ints(&e6), &uuids);
        } else if item_type == p7::NETEVENTTYPE_DEATH {
            let e7: p7::NetEventDeath = read_obj(data);
            let e6 = NetEventDeath {
                common: NetEventCommon {
                    x: e7.common.x,
                    y: e7.common.y,
                },
                client_id: e7.client_id,
            };
            builder.new_item(NETEVENTTYPE_DEATH, id, obj_ints(&e6), &uuids);
        } else if item_type == p7::NETEVENTTYPE_SOUNDWORLD {
            let e7: p7::NetEventSoundWorld = read_obj(data);
            let e6 = NetEventSoundWorld {
                common: NetEventCommon {
                    x: e7.common.x,
                    y: e7.common.y,
                },
                sound_id: e7.sound_id,
            };
            builder.new_item(NETEVENTTYPE_SOUNDWORLD, id, obj_ints(&e6), &uuids);
        } else if item_type == p7::NETEVENTTYPE_DAMAGE {
            // 0.7 introduced amount for damage indicators
            // so for one 0.7 item we might create multiple 0.6 ones
            let dmg7: p7::NetEventDamage = read_obj(data);

            let amount = dmg7.health_amount + dmg7.armor_amount;
            if amount < 1 {
                continue;
            }

            let client_id = dmg7.client_id as usize;
            tc.damage_taken[client_id] += 1;

            // create healthmod indicator
            let angle = if local_time < tc.damage_taken_tick[client_id] + 0.5 {
                // make sure that the damage indicators don't group together
                tc.damage_taken[client_id] as f32 * 0.25
            } else {
                tc.damage_taken[client_id] = 0;
                0.0
            };

            tc.damage_taken_tick[client_id] = local_time;

            let pi = std::f32::consts::PI;
            let a = 3.0 * pi / 2.0 + angle;
            let s = a - pi / 3.0;
            let e = a + pi / 3.0;
            for k in 0..amount {
                // `mix(s, e, t)`
                let t = (k + 1) as f32 / (amount + 2) as f32;
                let f = s + (e - s) * t;
                let dmg6 = NetEventDamageInd {
                    common: NetEventCommon {
                        x: dmg7.common.x,
                        y: dmg7.common.y,
                    },
                    angle: (f * 256.0) as i32,
                };
                // pItem7->Id() is reused that is technically wrong
                // but the client implementation does not look at the ids
                // and renders the damage indicators just fine
                builder.new_item(NETEVENTTYPE_DAMAGEIND, id, obj_ints(&dmg6), &uuids);
            }
        } else if item_type == p7::NETOBJTYPE_DE_CLIENTINFO {
            let info: p7::NetObjDeClientInfo = read_obj(data);

            let client_id = id;

            if !(0..MAX_CLIENTS).contains(&client_id) {
                renet_client::logger::debug_msg(
                    "sixup",
                    &format!("De_ClientInfo got invalid ClientId: {client_id}"),
                );
                return Err(-17);
            }

            if info.local != 0 {
                tc.local_client_id[conn] = client_id;
            }
            let client = &mut tc.clients[client_id as usize];
            client.active = true;
            client.team = info.team;
            client.name = ints_to_string(&info.name, crate::snapshot::MAX_NAME_LENGTH as usize);
            client.clan = ints_to_string(&info.clan, crate::snapshot::MAX_CLAN_LENGTH as usize);
            client.country = info.country;
            if !(country_code::MINIMUM..=country_code::MAXIMUM).contains(&client.country) {
                client.country = country_code::DEFAULT;
            }

            // `ApplySkin7InfoFromSnapObj` runs in item order, as here
            apply_skin7_info_from_snap_obj(ctx, &info, client_id as usize);
        } else if item_type == p7::NETOBJTYPE_DE_GAMEINFO {
            let info: p7::NetObjDeGameInfo = read_obj(data);
            tc.game_flags = info.game_flags;
            tc.score_limit = info.score_limit;
            tc.time_limit = info.time_limit;
            tc.match_num = info.match_num;
            tc.match_current = info.match_current;
            tc.should_send_game_info = true;
        }
    }

    if new_game_data {
        let tc = &ctx.gs.translation_context;
        let game_data = NetObjGameData {
            teamscore_red: tc.team_score_red,
            teamscore_blue: tc.team_score_blue,
            flag_carrier_red: tc.flag_carrier_red,
            flag_carrier_blue: tc.flag_carrier_blue,
        };
        builder.new_item(NETOBJTYPE_GAMEDATA, 0, obj_ints(&game_data), &uuids);
    }

    builder.finish_if_no_dropped_items().ok_or(-1)
}

/// `ApplySkin7InfoFromSnapObj(pObj, ClientId)`.
fn apply_skin7_info_from_snap_obj(
    ctx: &mut Ctx<'_>,
    obj: &p7::NetObjDeClientInfo,
    client_id: usize,
) {
    let names: [String; NUM_SKINPARTS] = std::array::from_fn(|part| {
        ints_to_string(
            &obj.skin_part_names[part],
            renet_protocol::system7::MAX_SKIN_ARRAY_SIZE as usize,
        )
    });
    crate::sixup::apply_skin7_info(
        ctx,
        &names,
        &obj.use_custom_colors,
        &obj.skin_part_colors,
        client_id,
        0,
    );
}

/// `OnDemoRecSnap7(pFrom, pTo, Conn)`.
pub fn on_demo_rec_snap7(ctx: &mut Ctx<'_>, from: &Snapshot, conn: usize) -> Result<Snapshot, i32> {
    let uuids = GlobalUuids;
    let mut builder = SnapshotBuilder::new();
    builder.init7(from);

    // add client info
    for i in 0..MAX_CLIENTS as usize {
        if !ctx.gs.clients[i].active {
            continue;
        }

        let client_data = &ctx.gs.translation_context.clients[i];
        let c = &ctx.gs.clients[i];

        let mut client_info = p7::NetObjDeClientInfo {
            local: (i as i32 == ctx.gs.translation_context.local_client_id[conn]) as i32,
            team: client_data.team,
            name: str_to_ints(&c.name),
            clan: str_to_ints(&c.clan),
            country: client_data.country,
            ..Default::default()
        };

        for part in 0..NUM_SKINPARTS {
            client_info.skin_part_names[part] = str_to_ints(&c.sixup[conn].skin_part_names[part]);
            client_info.use_custom_colors[part] = c.sixup[conn].use_custom_colors[part];
            client_info.skin_part_colors[part] = c.sixup[conn].skin_part_colors[part];
        }

        builder.new_item(
            p7::NETOBJTYPE_DE_CLIENTINFO,
            i as i32,
            obj_ints(&client_info),
            &uuids,
        );
    }

    // add tuning
    let default_tuning = renet_game::tuning::TuningParams::default();
    if ctx.gs.tuning[conn] != default_tuning {
        let mut tune_params = p7::NetObjDeTuneParams::default();
        let net = ctx.gs.tuning[conn].network_array();
        let n = tune_params.tune_params.len().min(net.len());
        tune_params.tune_params[..n].copy_from_slice(&net[..n]);
        builder.new_item(
            p7::NETOBJTYPE_DE_TUNEPARAMS,
            0,
            obj_ints(&tune_params),
            &uuids,
        );
    }

    // add game info
    let tc = &ctx.gs.translation_context;
    let game_info = p7::NetObjDeGameInfo {
        game_flags: tc.game_flags,
        score_limit: tc.score_limit,
        time_limit: tc.time_limit,
        match_num: tc.match_num,
        match_current: tc.match_current,
    };
    builder.new_item(p7::NETOBJTYPE_DE_GAMEINFO, 0, obj_ints(&game_info), &uuids);

    builder.finish_if_no_dropped_items().ok_or(-1)
}
