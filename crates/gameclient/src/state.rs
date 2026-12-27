//! The data members of `CGameClient` (`gameclient.h`): the snapshot state
//! (`CSnapState`), the per-client data (`CClientData`, `CClientStats`), the
//! game info flags (`CGameInfo`), the spectator cursor (`CCursorInfo`) and
//! the rest of the game client's state that components read.
//!
//! The original keeps pointers into the current and previous snapshot
//! (`m_pLocalInfo`, `m_apPlayerInfos`, ...). The snapshots live in the
//! engine, so here the objects are copied when a snapshot is processed;
//! they stay valid until the next `InvalidateSnapshot`, exactly as long as
//! the pointers did.

use std::cell::RefCell;
use std::rc::Rc;

use renet_game::gamecore::{CharacterCore, SHOW_OTHERS_NOT_SET};
use renet_game::prediction::GameWorld;
use renet_game::{TeamsCore, TuningParams};
use renet_map::collision::Collision;
use renet_map::layers::Layers;
use renet_map::mapbugs::MapBugs;
use renet_protocol::game::*;
use renet_protocol::system::{MAX_CLIENTS, country_code, finish_time};
use renet_render::render_tools::{SkinDescriptor, TeeRenderInfo};

use crate::race::RaceHelper;

pub const MAX: usize = MAX_CLIENTS as usize;
pub const NUM_DUMMIES: usize = 2;
/// `protocol7::NUM_SKINPARTS`.
pub const NUM_SKINPARTS: usize = 6;
/// `TuneZone::NUM`.
pub const NUM_TUNEZONES: usize = 256;
/// `RECORDER_MAX`.
pub const RECORDER_MAX: usize = 4;

/// `CGameInfo`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GameInfo {
    pub flag_starts_race: bool,
    pub time_score: bool,
    pub unlimited_ammo: bool,
    pub ddrace_record_message: bool,
    pub race_record_message: bool,
    pub race_sounds: bool,

    pub allow_eye_wheel: bool,
    pub allow_hook_coll: bool,
    pub allow_zoom: bool,

    pub bug_ddrace_ghost: bool,
    pub bug_ddrace_input: bool,
    pub bug_fng_laser_range: bool,
    pub bug_vanilla_bounce: bool,

    pub predict_fng: bool,
    pub predict_ddrace: bool,
    pub predict_ddrace_tiles: bool,
    pub predict_vanilla: bool,

    pub entities_ddnet: bool,
    pub entities_ddrace: bool,
    pub entities_race: bool,
    pub entities_fng: bool,
    pub entities_vanilla: bool,
    pub entities_bw: bool,
    pub entities_fddrace: bool,

    pub race: bool,
    pub pvp: bool,

    pub dont_mask_entities: bool,
    pub allow_x_skins: bool,

    pub hud_health_armor: bool,
    pub hud_ammo: bool,
    pub hud_ddrace: bool,

    pub no_weak_hook_and_bounce: bool,
    pub no_skin_change_for_frozen: bool,

    pub ddrace_team: bool,

    pub predict_events: bool,

    pub old_laser: bool,

    /// Zero if the server does not send them.
    pub min_team_size: i32,
    pub max_team_size: i32,

    pub num_ddrace_teams: i32,
}

/// `CSnapEntities`: an entity snapshot item and its `CNetObj_EntityEx`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SnapEntity {
    pub type_: i32,
    pub id: i32,
    pub data: Vec<i32>,
    pub data_ex: Option<NetObjEntityEx>,
}

/// `CSnapState::CSpectateInfo`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SpectateInfo {
    pub active: bool,
    pub spectator_id: i32,
    pub use_position: bool,
    pub position: renet_game::vmath::Vec2,

    pub has_camera_info: bool,
    pub zoom: f32,
    pub deadzone: i32,
    pub follow_factor: i32,
}

/// `CSnapState::CCharacterInfo`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CharacterInfo {
    pub active: bool,

    // snapshots
    pub prev: NetObjCharacter,
    pub cur: NetObjCharacter,

    pub extended_data: NetObjDDNetCharacter,
    /// `m_pPrevExtendedData`.
    pub prev_extended_data: Option<NetObjDDNetCharacter>,
    pub has_extended_data: bool,
    pub has_extended_display_info: bool,
}

/// `CGameClient::CSnapState` (`m_Snap`).
#[derive(Clone, Debug, PartialEq)]
pub struct SnapState {
    /// `m_pLocalCharacter` / `m_pLocalPrevCharacter`: they pointed at
    /// `m_aCharacters[m_LocalClientId].m_Cur`/`m_Prev`; this is that id.
    pub local_character_id: Option<usize>,
    pub local_info: Option<NetObjPlayerInfo>,
    pub spectator_info: Option<NetObjSpectatorInfo>,
    pub prev_spectator_info: Option<NetObjSpectatorInfo>,
    pub spectator_count: Option<NetObjSpectatorCount>,
    /// `m_apFlags`/`m_apPrevFlags` (`m_NumFlags` is the length).
    pub flags: Vec<NetObjFlag>,
    pub prev_flags: Vec<NetObjFlag>,
    pub game_info_obj: Option<NetObjGameInfo>,
    pub game_data_obj: Option<NetObjGameData>,
    pub prev_game_data_obj: Option<NetObjGameData>,

    pub player_infos: [Option<NetObjPlayerInfo>; MAX],
    pub prev_player_infos: [Option<NetObjPlayerInfo>; MAX],

    pub info_by_score: [Option<NetObjPlayerInfo>; MAX],
    pub info_by_name: [Option<NetObjPlayerInfo>; MAX],
    pub info_by_dd_team_score: [Option<NetObjPlayerInfo>; MAX],
    pub info_by_dd_team_name: [Option<NetObjPlayerInfo>; MAX],

    pub local_client_id: i32,
    pub num_players: i32,
    pub team_size: [i32; 2],
    pub highest_client_id: i32,

    pub spec_info: SpectateInfo,

    pub characters: Box<[CharacterInfo; MAX]>,
}

impl Default for SnapState {
    /// `mem_zero(&m_Snap)` + the two fields `InvalidateSnapshot` sets.
    fn default() -> Self {
        let mut s = SnapState {
            local_character_id: None,
            local_info: None,
            spectator_info: None,
            prev_spectator_info: None,
            spectator_count: None,
            flags: Vec::new(),
            prev_flags: Vec::new(),
            game_info_obj: None,
            game_data_obj: None,
            prev_game_data_obj: None,
            player_infos: [None; MAX],
            prev_player_infos: [None; MAX],
            info_by_score: [None; MAX],
            info_by_name: [None; MAX],
            info_by_dd_team_score: [None; MAX],
            info_by_dd_team_name: [None; MAX],
            local_client_id: 0,
            num_players: 0,
            team_size: [0; 2],
            highest_client_id: 0,
            spec_info: SpectateInfo::default(),
            characters: Box::new([CharacterInfo::default(); MAX]),
        };
        s.spec_info.zoom = 1.0;
        s.local_client_id = -1;
        s
    }
}

impl SnapState {
    /// `m_pLocalCharacter`.
    pub fn local_character(&self) -> Option<&NetObjCharacter> {
        self.local_character_id.map(|i| &self.characters[i].cur)
    }
    /// `m_pLocalPrevCharacter`.
    pub fn local_prev_character(&self) -> Option<&NetObjCharacter> {
        self.local_character_id.map(|i| &self.characters[i].prev)
    }
    /// `m_NumFlags`.
    pub fn num_flags(&self) -> usize {
        self.flags.len()
    }
}

/// The spectate cursor (`CGameClient::CCursorInfo`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CursorInfo {
    pub(crate) cursor_owner_id: i32,
    pub(crate) target_samples_time: [f64; CursorInfo::CURSOR_SAMPLES],
    pub(crate) target_samples_data: [renet_game::vmath::Vec2; CursorInfo::CURSOR_SAMPLES],
    pub(crate) num_samples: i32,

    pub(crate) available: bool,
    pub(crate) weapon: i32,
    pub(crate) target: renet_game::vmath::Vec2,
    pub(crate) world_target: renet_game::vmath::Vec2,
    pub(crate) position: renet_game::vmath::Vec2,
}

impl CursorInfo {
    pub const CURSOR_SAMPLES: usize = 8;
    pub const SAMPLE_FRAME_WINDOW: usize = 3;
    pub const SAMPLE_FRAME_OFFSET: i32 = 2;
    pub const INTERP_DELAY: f64 = 4.25;
    pub const REST_THRESHOLD: f64 = 3.0;

    pub fn is_available(&self) -> bool {
        self.available
    }
    pub fn weapon(&self) -> i32 {
        self.weapon
    }
    pub fn target(&self) -> renet_game::vmath::Vec2 {
        self.target
    }
    pub fn world_target(&self) -> renet_game::vmath::Vec2 {
        self.world_target
    }
    pub fn position(&self) -> renet_game::vmath::Vec2 {
        self.position
    }
}

/// `CClientData::CSixup`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientSixup {
    pub skin_part_names: [String; NUM_SKINPARTS],
    pub use_custom_colors: [i32; NUM_SKINPARTS],
    pub skin_part_colors: [i32; NUM_SKINPARTS],
}

impl ClientSixup {
    /// `Reset`.
    pub fn reset(&mut self) {
        *self = ClientSixup::default();
    }
}

/// What a `CManagedTeeRenderInfo` refresh updates (its refresh callback).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RefreshTarget {
    /// `CClientData::UpdateRenderInfo` of this client.
    Client(usize),
}

/// `CManagedTeeRenderInfo` (`render.h`): a tee render info whose skin
/// textures are refreshed when skins are (re)loaded.
#[derive(Clone, Debug, Default)]
pub struct ManagedTeeRenderInfo {
    pub tee_render_info: TeeRenderInfo,
    pub skin_descriptor: SkinDescriptor,
    /// `m_RefreshCallback`.
    pub refresh: Option<RefreshTarget>,
}

pub type SharedTeeRenderInfo = Rc<RefCell<ManagedTeeRenderInfo>>;

/// `CGameClient::CClientData`.
#[derive(Clone, Debug)]
pub struct ClientData {
    pub client_id: i32,

    pub use_custom_color: i32,
    pub color_body: i32,
    pub color_feet: i32,

    pub name: String,
    pub clan: String,
    /// Country code in ISO 3166-1 numeric.
    pub country: i32,
    pub skin_name: String,
    pub team: i32,
    pub emoticon: i32,
    pub emoticon_start_fraction: f32,
    pub emoticon_start_tick: i32,

    pub solo: bool,
    pub jetpack: bool,
    pub collision_disabled: bool,
    pub endless_hook: bool,
    pub endless_jump: bool,
    pub hammer_hit_disabled: bool,
    pub grenade_hit_disabled: bool,
    pub laser_hit_disabled: bool,
    pub shotgun_hit_disabled: bool,
    pub hook_hit_disabled: bool,
    pub super_: bool,
    pub invincible: bool,
    pub has_telegun_gun: bool,
    pub has_telegun_grenade: bool,
    pub has_telegun_laser: bool,
    pub freeze_end: i32,
    pub deep_frozen: bool,
    pub live_frozen: bool,

    pub predicted: CharacterCore,
    pub prev_predicted: CharacterCore,

    /// `m_pSkinInfo`: what the server reports.
    pub skin_info: Option<SharedTeeRenderInfo>,
    /// `m_RenderInfo`: what is rendered.
    pub render_info: TeeRenderInfo,

    pub angle: f32,
    pub active: bool,
    pub chat_ignore: bool,
    pub emoticon_ignore: bool,
    pub friend: bool,
    pub foe: bool,

    pub auth_level: i32,
    pub afk: bool,
    pub paused: bool,
    pub spec: bool,

    pub finish_time_seconds: i32,
    pub finish_time_millis: i32,

    /// Editor allows 256 switches for now.
    pub switch_states: [bool; 256],

    pub snapped: NetObjCharacter,
    pub evolved: NetObjCharacter,

    pub pre_inputs: Box<[NetMsgSvPreInput; 200]>,
    pub latest_pre_input: Option<NetMsgSvPreInput>,
    pub last_unfrozen_weapon: i32,

    // rendered characters
    pub render_cur: NetObjCharacter,
    pub render_prev: NetObjCharacter,
    pub render_pos: renet_game::vmath::Vec2,
    pub is_predicted: bool,
    pub is_predicted_local: bool,
    pub smooth_start: [i64; 2],
    pub smooth_len: [i64; 2],
    pub pred_pos: Box<[renet_game::vmath::Vec2; 200]>,
    pub pred_tick: Box<[i32; 200]>,
    pub spec_char_present: bool,
    pub spec_char: renet_game::vmath::Vec2,

    /// Extended improved antiping state (`m_TcAntiPingImproved`).
    pub improved_antiping: renet_extented::ImprovedAntiPingClientState,
    /// Extended multi-mode ring buffer (`vel`, `hook_pos`, `hook_state`, `hooked_player`, `frozen`).
    pub pred_ring: renet_extented::ClientPredRing,
    /// `F` mode smoothed extrapolation state.
    pub f_mode_smoother: renet_extented::FModeSmoother,
    /// 0.7 skin (`m_aSixup`).
    pub sixup: [ClientSixup; NUM_DUMMIES],
}

impl ClientData {
    /// The zero-initialized member of `m_aClients` (`m_ClientId` set by
    /// `OnConsoleInit`). `OnReset` resets it before use.
    pub fn new(client_id: i32) -> Self {
        ClientData {
            client_id,
            use_custom_color: 0,
            color_body: 0,
            color_feet: 0,
            name: String::new(),
            clan: String::new(),
            country: 0,
            skin_name: String::new(),
            team: 0,
            emoticon: 0,
            emoticon_start_fraction: 0.0,
            emoticon_start_tick: 0,
            solo: false,
            jetpack: false,
            collision_disabled: false,
            endless_hook: false,
            endless_jump: false,
            hammer_hit_disabled: false,
            grenade_hit_disabled: false,
            laser_hit_disabled: false,
            shotgun_hit_disabled: false,
            hook_hit_disabled: false,
            super_: false,
            invincible: false,
            has_telegun_gun: false,
            has_telegun_grenade: false,
            has_telegun_laser: false,
            freeze_end: 0,
            deep_frozen: false,
            live_frozen: false,
            predicted: CharacterCore::default(),
            prev_predicted: CharacterCore::default(),
            skin_info: None,
            render_info: TeeRenderInfo::default(),
            angle: 0.0,
            active: false,
            chat_ignore: false,
            emoticon_ignore: false,
            friend: false,
            foe: false,
            auth_level: 0,
            afk: false,
            paused: false,
            spec: false,
            finish_time_seconds: 0,
            finish_time_millis: 0,
            switch_states: [false; 256],
            snapped: NetObjCharacter::default(),
            evolved: NetObjCharacter::default(),
            pre_inputs: Box::new(std::array::from_fn(|_| NetMsgSvPreInput::default())),
            latest_pre_input: None,
            last_unfrozen_weapon: -1,
            render_cur: NetObjCharacter::default(),
            render_prev: NetObjCharacter::default(),
            render_pos: Default::default(),
            is_predicted: false,
            is_predicted_local: false,
            smooth_start: [0; 2],
            smooth_len: [0; 2],
            pred_pos: Box::new([Default::default(); 200]),
            pred_tick: Box::new([0; 200]),
            spec_char_present: false,
            spec_char: Default::default(),
            improved_antiping: renet_extented::ImprovedAntiPingClientState::default(),
            pred_ring: renet_extented::ClientPredRing::default(),
            f_mode_smoother: renet_extented::FModeSmoother::default(),
            sixup: Default::default(),
        }
    }

    /// `ClientId()`.
    pub fn client_id(&self) -> i32 {
        self.client_id
    }

    /// `Reset` (the skin info's refresh callback is cleared by the caller,
    /// see [`crate::skins_glue::reset_client`]).
    pub(crate) fn reset_fields(&mut self) {
        self.use_custom_color = 0;
        self.color_body = 0;
        self.color_feet = 0;

        self.name.clear();
        self.clan.clear();
        self.country = country_code::DEFAULT;
        self.skin_name = "default".to_owned();

        self.team = 0;
        self.emoticon = 0;
        self.emoticon_start_fraction = 0.0;
        self.emoticon_start_tick = -1;

        self.solo = false;
        self.jetpack = false;
        self.collision_disabled = false;
        self.endless_hook = false;
        self.endless_jump = false;
        self.hammer_hit_disabled = false;
        self.grenade_hit_disabled = false;
        self.laser_hit_disabled = false;
        self.shotgun_hit_disabled = false;
        self.hook_hit_disabled = false;
        self.super_ = false;
        self.invincible = false;
        self.has_telegun_gun = false;
        self.has_telegun_grenade = false;
        self.has_telegun_laser = false;
        self.freeze_end = 0;
        self.deep_frozen = false;
        self.live_frozen = false;

        self.predicted.reset(None);
        self.prev_predicted.reset(None);

        if let Some(info) = self.skin_info.take() {
            // Make sure other holders of this skin info will not use the
            // refresh callback that refers to this reset client data.
            info.borrow_mut().refresh = None;
        }
        self.render_info.reset();

        self.angle = 0.0;
        self.active = false;
        self.chat_ignore = false;
        self.emoticon_ignore = false;
        self.friend = false;
        self.foe = false;

        self.auth_level = AUTHED_NO;
        self.afk = false;
        self.paused = false;
        self.spec = false;

        self.switch_states = [false; 256];

        self.snapped.character_core.tick = -1;
        self.evolved.character_core.tick = -1;

        for pre_input in self.pre_inputs.iter_mut() {
            pre_input.intended_tick = -1;
        }
        self.latest_pre_input = None;
        self.last_unfrozen_weapon = -1;

        self.render_cur.character_core.tick = -1;
        self.render_prev.character_core.tick = -1;
        self.render_pos = Default::default();
        self.is_predicted = false;
        self.is_predicted_local = false;
        self.smooth_start = [0; 2];
        self.smooth_len = [0; 2];
        self.pred_pos.fill(Default::default());
        self.pred_tick.fill(0);
        self.spec_char_present = false;
        self.spec_char = Default::default();
        self.improved_antiping = renet_extented::ImprovedAntiPingClientState::default();
        self.pred_ring.reset();
        self.f_mode_smoother = renet_extented::FModeSmoother::default();

        for info in &mut self.sixup {
            info.reset();
        }
    }
}

/// `CGameClient::CClientStats`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ClientStats {
    ingame_ticks: i32,
    join_tick: i32,
    active: bool,

    pub frags_with: [i32; NUM_WEAPONS as usize],
    pub deaths_from: [i32; NUM_WEAPONS as usize],
    pub frags: i32,
    pub deaths: i32,
    pub suicides: i32,
    pub best_spree: i32,
    pub current_spree: i32,

    pub flag_grabs: i32,
    pub flag_captures: i32,
}

impl ClientStats {
    /// `Reset`.
    pub fn reset(&mut self) {
        *self = ClientStats::default();
    }
    pub fn is_active(&self) -> bool {
        self.active
    }
    pub fn join_game(&mut self, tick: i32) {
        self.active = true;
        self.join_tick = tick;
    }
    pub fn join_spec(&mut self, tick: i32) {
        self.active = false;
        self.ingame_ticks = self
            .ingame_ticks
            .wrapping_add(tick.wrapping_sub(self.join_tick));
    }
    pub fn get_ingame_ticks(&self, tick: i32) -> i32 {
        self.ingame_ticks
            .wrapping_add(tick)
            .wrapping_sub(self.join_tick)
    }
    pub fn get_fpm(&self, tick: i32, tick_speed: i32) -> f32 {
        (self.frags.wrapping_mul(tick_speed).wrapping_mul(60)) as f32
            / self.get_ingame_ticks(tick) as f32
    }
}

/// `CCharOrder` (`prediction/gameworld.h`): the order in which characters
/// are inserted into the prediction world (strong before weak hook).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CharOrder {
    /// Reverse of the order in the game world, since entities are inserted
    /// in reverse.
    pub ids: std::collections::VecDeque<i32>,
}

impl Default for CharOrder {
    fn default() -> Self {
        let mut o = CharOrder {
            ids: Default::default(),
        };
        o.reset();
        o
    }
}

impl CharOrder {
    pub fn reset(&mut self) {
        self.ids.clear();
        for i in 0..MAX_CLIENTS {
            self.ids.push_back(i);
        }
    }
    pub fn give_strong(&mut self, c: i32) {
        if (0..MAX_CLIENTS).contains(&c) {
            self.ids.retain(|&i| i != c);
            self.ids.push_front(c);
        }
    }
    pub fn give_weak(&mut self, c: i32) {
        if (0..MAX_CLIENTS).contains(&c) {
            self.ids.retain(|&i| i != c);
            self.ids.push_back(c);
        }
    }
    pub fn has_strong_against(&self, from: i32, to: i32) -> bool {
        for &i in &self.ids {
            if i == to {
                return false;
            } else if i == from {
                return true;
            }
        }
        false
    }
}

/// The game client half of `CTranslationContext` (0.7 translation state;
/// the map download fields live in the engine).
#[derive(Clone, Debug, PartialEq)]
pub struct TranslationContext {
    pub local_client_id: [i32; NUM_DUMMIES],
    pub should_send_game_info: bool,
    pub game_state_flags7: i32,
    pub game_flags: i32,
    pub score_limit: i32,
    pub time_limit: i32,
    pub match_num: i32,
    pub match_current: i32,
    pub game_start_tick7: i32,
    pub game_state_end_tick7: i32,
    pub flag_carrier_blue: i32,
    pub flag_carrier_red: i32,
    pub team_score_blue: i32,
    pub team_score_red: i32,
    pub server_settings: ServerSettings7,
    pub clients: Box<[TranslatedClient; MAX]>,
    /// `m_aDamageTaken`, `m_aDamageTakenTick`.
    pub damage_taken: [i32; MAX],
    pub damage_taken_tick: [f32; MAX],
}

/// `CTranslationContext::m_ServerSettings`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ServerSettings7 {
    pub kick_vote: bool,
    pub kick_min: i32,
    pub spec_vote: bool,
    pub team_lock: bool,
    pub team_balance: bool,
    pub player_slots: i32,
}

/// `CTranslationContext::CClientData`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TranslatedClient {
    pub active: bool,
    pub player_flags7: i32,
    pub team: i32,
    pub name: String,
    pub clan: String,
    pub country: i32,
}

impl TranslatedClient {
    /// `Reset`.
    pub fn reset(&mut self) {
        self.active = false;
        self.player_flags7 = 0;
        self.team = 0;
        self.name.clear();
        self.clan.clear();
        self.country = renet_protocol::system::country_code::DEFAULT;
    }
}

impl Default for TranslationContext {
    fn default() -> Self {
        let mut t = TranslationContext {
            local_client_id: [-1; NUM_DUMMIES],
            should_send_game_info: false,
            game_state_flags7: 0,
            game_flags: 0,
            score_limit: 0,
            time_limit: 0,
            match_num: 0,
            match_current: 0,
            game_start_tick7: 0,
            game_state_end_tick7: 0,
            flag_carrier_blue: 0,
            flag_carrier_red: 0,
            team_score_blue: 0,
            team_score_red: 0,
            server_settings: ServerSettings7::default(),
            clients: Box::new(std::array::from_fn(|_| TranslatedClient::default())),
            damage_taken: [0; MAX],
            damage_taken_tick: [0.0; MAX],
        };
        t.reset();
        t
    }
}

impl TranslationContext {
    /// `CTranslationContext::Reset`.
    pub fn reset(&mut self) {
        self.local_client_id = [-1; NUM_DUMMIES];
        self.should_send_game_info = false;
        self.game_state_flags7 = 0;
        self.game_flags = 0;
        self.score_limit = 0;
        self.time_limit = 0;
        self.match_num = 0;
        self.match_current = 0;
        self.game_start_tick7 = 0;
        self.game_state_end_tick7 = 0;
        self.flag_carrier_blue = 0;
        self.flag_carrier_red = 0;
        self.team_score_blue = 0;
        self.team_score_red = 0;
        self.server_settings = ServerSettings7::default();
        for c in self.clients.iter_mut() {
            c.reset();
        }
        self.damage_taken = [0; MAX];
        self.damage_taken_tick = [0.0; MAX];
    }
}

/// `SERVERMODE_*`.
pub const SERVERMODE_PURE: i32 = 0;
pub const SERVERMODE_MOD: i32 = 1;
pub const SERVERMODE_PUREMOD: i32 = 2;

/// The state of `CGameClient` that is not a component.
pub struct GameState {
    // --- public CGameClient members -----------------------------------
    pub suppress_events: bool,
    pub new_tick: bool,
    pub new_predicted_tick: bool,
    pub flag_drop_tick: [i32; 2],

    pub server_mode: i32,
    pub game_info: GameInfo,

    pub demo_spec_id: i32,

    pub local_character_pos: renet_game::vmath::Vec2,

    /// Our prediction for the local character at `PredGameTick() - 1`.
    pub predicted_prev_char: CharacterCore,
    /// Our prediction for the local character at `PredGameTick()`.
    pub predicted_char: CharacterCore,

    pub snap: SnapState,
    /// Current tune zone (0-255).
    pub local_tune_zone: [i32; NUM_DUMMIES],
    /// Was a tuning message received after the zone change.
    pub received_tuning: [bool; NUM_DUMMIES],
    /// Tune zone changed, waiting for tuning for that zone.
    pub expecting_tuning_for_zone: [i32; NUM_DUMMIES],
    /// How many snaps received since the tune zone changed.
    pub expecting_tuning_since: [i32; NUM_DUMMIES],
    /// Current local player tuning, only what the player/dummy has.
    pub tuning: [TuningParams; NUM_DUMMIES],

    /// `m_ActiveRecordings` (bit i = recorder i).
    pub active_recordings: u32,

    pub cursor_info: CursorInfo,

    pub clients: Vec<ClientData>,
    pub stats: [ClientStats; MAX],

    pub next_change_info: [i32; NUM_DUMMIES],

    pub local_ids: [i32; NUM_DUMMIES],
    pub dummy_input: NetObjPlayerInput,
    pub hammer_input: NetObjPlayerInput,
    pub dummy_fire: u32,
    pub received_ddnet_player: bool,
    pub received_ddnet_player_finish_times: bool,
    pub received_ddnet_player_finish_times_millis: bool,

    pub teams: TeamsCore,

    pub game_world: GameWorld,
    pub predicted_world: GameWorld,
    pub prev_predicted_world: GameWorld,
    pub regular_predicted_world: GameWorld,
    pub extra_predicted_world: GameWorld,
    pub pred_smoothing_world: GameWorld,
    pub is_local_frozen: bool,
    pub smooth_tick: i32,
    pub smooth_intra_tick: f32,
    pub antiping_prev_game_tick: i32,
    pub fast_inputs: [NetObjPlayerInput; NUM_DUMMIES],
    pub received_pre_input: bool,
    pub snow_render_hook_logic: bool,
    pub network_timing: renet_extented::NetworkTimingTracker,
    pub auto_margin: renet_extented::AutoMarginTracker,
    pub predicted_death: renet_extented::PredictedDeathTracker,

    pub map_best_time_seconds: i32,
    pub map_best_time_millis: i32,
    pub map_description: String,

    pub ddnet_version_str: String,
    pub language_changed: bool,
    pub back_button_handled_key_bind: bool,

    // --- private CGameClient members ----------------------------------
    pub layers: Option<Layers>,
    pub collision: Collision,
    pub race_helper: RaceHelper,

    pub(crate) editor_movement_delay: i32,
    pub(crate) predicted_tick: i32,
    pub(crate) last_new_predicted_tick: [i32; NUM_DUMMIES],
    pub(crate) last_round_start_tick: i32,
    pub(crate) last_race_tick: i32,
    pub(crate) last_flag_carrier_red: i32,
    pub(crate) last_flag_carrier_blue: i32,
    pub(crate) check_info: [i32; NUM_DUMMIES],

    // only used in OnPredict
    pub(crate) last_pos: [renet_game::vmath::Vec2; MAX],
    pub(crate) last_active: [bool; MAX],

    // only used in OnNewSnapshot
    pub(crate) game_over: bool,
    pub(crate) game_paused: bool,

    pub snap_entities: Vec<SnapEntity>,

    pub(crate) ddrace_msg_sent: [bool; NUM_DUMMIES],
    pub(crate) show_others: [i32; NUM_DUMMIES],
    /// Current setting as sent to the server, -1 if not yet sent.
    pub(crate) enable_spectator_count: [i32; NUM_DUMMIES],

    pub(crate) managed_tee_render_infos: Vec<SharedTeeRenderInfo>,
    pub(crate) default_tee_render_info: Option<SharedTeeRenderInfo>,

    pub(crate) last_update_tick: [i32; MAX],
    pub(crate) is_dummy_swapping: i32,
    pub(crate) char_order: CharOrder,
    pub(crate) switch_state_team: [i32; NUM_DUMMIES],

    pub map_bugs: MapBugs,
    /// Tunings for every zone on the map, 0 is the global tune.
    pub tuning_list: Box<[TuningParams; NUM_TUNEZONES]>,

    pub(crate) last_show_distance_zoom: f32,
    pub(crate) last_zoom: f32,
    pub(crate) last_screen_aspect: f32,
    pub(crate) last_deadzone: f32,
    pub(crate) last_follow_factor: f32,
    pub(crate) last_dummy_connected: bool,

    /// The 0.7 translation state (`CTranslationContext`, game client part).
    pub translation_context: TranslationContext,

    /// `CNetObjHandler` / `protocol7::CNetObjHandler`.
    pub net_obj_handler: NetObjHandler,
    pub net_obj_handler7: renet_protocol::game7::NetObjHandler,

    /// The content textures (`g_pData->m_aImages[i].m_Id`).
    pub image_textures: Vec<renet_graphics::TextureHandle>,
    /// `CGameClient::m_LocalServer`.
    pub local_server: crate::components::local_server::LocalServer,
    /// `m_GameSkin`, `m_ParticlesSkin`, `m_EmoticonsSkin`, `m_HudSkin`,
    /// `m_ExtrasSkin` (`assets.cpp`).
    pub game_skin: crate::assets::GameSkin,
    pub particles_skin: crate::assets::ParticlesSkin,
    pub emoticons_skin: crate::assets::EmoticonsSkin,
    pub hud_skin: crate::assets::HudSkin,
    pub extras_skin: crate::assets::ExtrasSkin,
    pub asset_audio: String,
    pub asset_cursors: String,
    pub asset_arrows: String,
    pub assets_initialized: bool,
    /// The game type of the server info (`Client()->GetServerInfo().m_aGameType`)
    /// seen by `DetectServerMode`.
    pub server_game_type: String,
    pub extented: renet_extented::ExtentedConfig,
    pub jump_height_hold: bool,
    pub rgb_animator: renet_extented::RgbColorAnimator,
    pub outline_grid: renet_extented::OutlineMapGrid,
    pub tee_tail: renet_extented::TeeTailTracker,
    pub particles_3d: renet_extented::Particles3DTracker,
    pub cursor_draw: renet_extented::CursorDrawState,
    pub hammer_hit_fx: renet_extented::HammerHitFxTracker,
    pub color_lut_cache: renet_extented::ColorLutCache,
    pub pistol_fx: renet_extented::PistolFxTracker,
    pub tee_elastic: renet_extented::TeeElasticState,
    pub shockwaves: renet_extented::ShockwaveTracker,
    pub notifications: renet_extented::NotificationCenter<TeeRenderInfo>,
    pub notifications_last_friend_time: Option<f32>,
    pub floating_chat: renet_extented::FloatingChatTracker,
    pub vote_ext: renet_extented::VoteExtTracker,
    pub desktop_moved_tracker: renet_extented::PositionChangeTracker,
    pub unpause_move_tracker: renet_extented::PositionChangeTracker,
    pub close_chat_move_tracker: renet_extented::PositionChangeTracker,
    pub close_menu_move_tracker: renet_extented::PositionChangeTracker,
    pub hooked_tracker: renet_extented::HookedByPlayerTracker,
    pub freeze_alone_tracker: renet_extented::FreezeAloneTracker,
    pub auto_reply_tracker: renet_extented::AutoReplyTracker,
    pub mention_bubbles: renet_extented::MentionBubblesState,
    pub chat_filter: renet_extented::ChatFilterState,
    pub hook_wheel: renet_extented::HookWheelTracker,
    pub pet_state: renet_extented::PetState,
    pub freeze_kill_tracker: renet_extented::FreezeKillTracker,
    pub local_death_seq: [u64; NUM_DUMMIES],
    pub ui_sounds: crate::ui_sounds::UiSounds,
}

impl GameState {
    pub fn new() -> Self {
        GameState {
            suppress_events: false,
            new_tick: false,
            new_predicted_tick: false,
            flag_drop_tick: [0; 2],
            server_mode: SERVERMODE_PURE,
            game_info: GameInfo::default(),
            demo_spec_id: SPEC_FOLLOW,
            local_character_pos: Default::default(),
            predicted_prev_char: CharacterCore::default(),
            predicted_char: CharacterCore::default(),
            snap: SnapState::default(),
            local_tune_zone: [-1; NUM_DUMMIES],
            received_tuning: [false; NUM_DUMMIES],
            expecting_tuning_for_zone: [-1; NUM_DUMMIES],
            expecting_tuning_since: [0; NUM_DUMMIES],
            tuning: [TuningParams::default(); NUM_DUMMIES],
            active_recordings: 0,
            cursor_info: CursorInfo::default(),
            clients: (0..MAX_CLIENTS).map(ClientData::new).collect(),
            stats: [ClientStats::default(); MAX],
            next_change_info: [-1; NUM_DUMMIES],
            local_ids: [-1; NUM_DUMMIES],
            dummy_input: NetObjPlayerInput::default(),
            hammer_input: NetObjPlayerInput::default(),
            dummy_fire: 0,
            received_ddnet_player: false,
            received_ddnet_player_finish_times: false,
            received_ddnet_player_finish_times_millis: false,
            teams: TeamsCore::new(1),
            game_world: GameWorld::new(1),
            predicted_world: GameWorld::new(1),
            prev_predicted_world: GameWorld::new(1),
            regular_predicted_world: GameWorld::new(1),
            extra_predicted_world: GameWorld::new(1),
            pred_smoothing_world: GameWorld::new(1),
            is_local_frozen: false,
            smooth_tick: 0,
            smooth_intra_tick: 0.0,
            antiping_prev_game_tick: 0,
            fast_inputs: [NetObjPlayerInput::default(); NUM_DUMMIES],
            received_pre_input: false,
            snow_render_hook_logic: false,
            network_timing: renet_extented::NetworkTimingTracker::default(),
            auto_margin: renet_extented::AutoMarginTracker::default(),
            predicted_death: renet_extented::PredictedDeathTracker::default(),
            map_best_time_seconds: finish_time::UNSET,
            map_best_time_millis: 0,
            map_description: String::new(),
            ddnet_version_str: String::new(),
            language_changed: false,
            back_button_handled_key_bind: false,
            layers: None,
            collision: Collision::default(),
            race_helper: RaceHelper::default(),
            editor_movement_delay: 5,
            predicted_tick: -1,
            last_new_predicted_tick: [-1; NUM_DUMMIES],
            last_round_start_tick: -1,
            last_race_tick: -1,
            last_flag_carrier_red: -4,
            last_flag_carrier_blue: -4,
            check_info: [-1; NUM_DUMMIES],
            last_pos: [Default::default(); MAX],
            last_active: [false; MAX],
            game_over: false,
            game_paused: false,
            snap_entities: Vec::new(),
            ddrace_msg_sent: [false; NUM_DUMMIES],
            show_others: [SHOW_OTHERS_NOT_SET; NUM_DUMMIES],
            enable_spectator_count: [-1; NUM_DUMMIES],
            managed_tee_render_infos: Vec::new(),
            default_tee_render_info: None,
            last_update_tick: [0; MAX],
            is_dummy_swapping: 0,
            char_order: CharOrder::default(),
            switch_state_team: [-1; NUM_DUMMIES],
            map_bugs: MapBugs::default(),
            tuning_list: Box::new([TuningParams::default(); NUM_TUNEZONES]),
            last_show_distance_zoom: 0.0,
            last_zoom: 0.0,
            last_screen_aspect: 0.0,
            last_deadzone: 0.0,
            last_follow_factor: 0.0,
            last_dummy_connected: false,
            translation_context: TranslationContext::default(),
            net_obj_handler: NetObjHandler::new(),
            net_obj_handler7: renet_protocol::game7::NetObjHandler::new(),
            image_textures: Vec::new(),
            local_server: Default::default(),
            game_skin: Default::default(),
            particles_skin: Default::default(),
            emoticons_skin: Default::default(),
            hud_skin: Default::default(),
            extras_skin: Default::default(),
            asset_audio: String::from("default"),
            asset_cursors: String::from("default"),
            asset_arrows: String::from("default"),
            assets_initialized: false,
            server_game_type: String::new(),
            extented: renet_extented::ExtentedConfig::default(),
            jump_height_hold: false,
            rgb_animator: renet_extented::RgbColorAnimator::default(),
            outline_grid: renet_extented::OutlineMapGrid::default(),
            tee_tail: renet_extented::TeeTailTracker::default(),
            particles_3d: renet_extented::Particles3DTracker::default(),
            cursor_draw: renet_extented::CursorDrawState::default(),
            hammer_hit_fx: renet_extented::HammerHitFxTracker::default(),
            color_lut_cache: renet_extented::ColorLutCache::default(),
            pistol_fx: renet_extented::PistolFxTracker::default(),
            tee_elastic: renet_extented::TeeElasticState::default(),
            shockwaves: renet_extented::ShockwaveTracker::default(),
            notifications: renet_extented::NotificationCenter::new(),
            notifications_last_friend_time: None,
            floating_chat: renet_extented::FloatingChatTracker::new(),
            vote_ext: renet_extented::VoteExtTracker::default(),
            desktop_moved_tracker: renet_extented::PositionChangeTracker::with_cooldown(5.0),
            unpause_move_tracker: renet_extented::PositionChangeTracker::with_cooldown(1.5),
            close_chat_move_tracker: renet_extented::PositionChangeTracker::with_cooldown(0.3),
            close_menu_move_tracker: renet_extented::PositionChangeTracker::with_cooldown(0.3),
            hooked_tracker: renet_extented::HookedByPlayerTracker::default(),
            freeze_alone_tracker: renet_extented::FreezeAloneTracker::default(),
            auto_reply_tracker: renet_extented::AutoReplyTracker::default(),
            mention_bubbles: renet_extented::MentionBubblesState::default(),
            chat_filter: renet_extented::ChatFilterState::default(),
            hook_wheel: renet_extented::HookWheelTracker::default(),
            pet_state: renet_extented::PetState::default(),
            freeze_kill_tracker: renet_extented::FreezeKillTracker::default(),
            local_death_seq: [0; NUM_DUMMIES],
            ui_sounds: crate::ui_sounds::UiSounds::new(),
        }
    }
}

impl Default for GameState {
    fn default() -> Self {
        Self::new()
    }
}

/// Reads a snapshot item's data as a network object; a short item is
/// zero-extended (the engine stores validated items at their full size).
pub fn read_obj<T: bytemuck::Pod + bytemuck::Zeroable>(data: &[i32]) -> T {
    let mut obj = T::zeroed();
    let bytes = bytemuck::bytes_of_mut(&mut obj);
    let src: &[u8] = bytemuck::cast_slice(data);
    let n = bytes.len().min(src.len());
    bytes[..n].copy_from_slice(&src[..n]);
    obj
}

/// The ints of a network object.
pub fn obj_ints<T: bytemuck::Pod>(obj: &T) -> &[i32] {
    bytemuck::cast_slice(bytemuck::bytes_of(obj))
}
