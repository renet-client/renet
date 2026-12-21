//! `CVoting` (`components/voting.cpp`).

use renet_client::ClientState;
use renet_console::CFGFLAG_CLIENT;
use renet_net::time::{time_freq, time_get};
use renet_protocol::game::*;
use renet_protocol::system::MSGFLAG_VITAL;

use crate::component::{Component, Ctx};
use crate::util::str_copy;

/// `VOTE_DESC_LENGTH`.
pub const VOTE_DESC_LENGTH: usize = 64;
/// `VOTE_REASON_LENGTH`.
pub const VOTE_REASON_LENGTH: usize = 16;
/// `MAX_VOTE_OPTIONS`.
pub const MAX_VOTE_OPTIONS: usize = 8192;

/// `CVoting`.
#[derive(Default)]
pub struct Voting {
    pub opentime: i64,
    pub closetime: i64,
    pub description: String,
    pub reason: String,
    pub voted: i32,
    pub yes: i32,
    pub no: i32,
    pub pass: i32,
    pub total: i32,
    pub receiving_options: bool,
    /// The option list in order (`m_pFirst`..`m_pLast`).
    pub options: Vec<String>,
}

/// `str_escape(&pDst, pSrc, pEnd)` appending to `buf` (a C buffer of
/// `size` bytes).
fn escape_into(buf: &mut Vec<u8>, src: &[u8], size: usize) {
    for &c in src {
        if buf.len() + 1 >= size {
            break;
        }
        if c == b'"' || c == b'\\' {
            if buf.len() + 2 < size {
                buf.push(b'\\');
            } else {
                break;
            }
        }
        buf.push(c);
    }
}

/// `str_append(aBuf, s)` on a buffer of `size` bytes.
fn append(buf: &mut Vec<u8>, s: &[u8], size: usize) {
    for &c in s {
        if buf.len() + 1 >= size {
            break;
        }
        buf.push(c);
    }
}

fn buf_string(buf: Vec<u8>) -> String {
    crate::util::str_copy(&String::from_utf8_lossy(&buf), usize::MAX)
}

impl Voting {
    /// `Callvote(pType, pValue, pReason)`.
    pub fn callvote(ctx: &mut Ctx<'_>, ty: &str, value: &str, reason: &str) {
        if ctx.client.is_sixup() {
            let msg = renet_protocol::game7::NetMsgClCallVote {
                type_: ty.to_owned(),
                value: value.to_owned(),
                reason: reason.to_owned(),
                force: 0,
            };
            ctx.client.send_pack_msg_active(&msg, MSGFLAG_VITAL, true);
            return;
        }
        let msg = NetMsgClCallVote {
            type_: ty.to_owned(),
            value: value.to_owned(),
            reason: reason.to_owned(),
        };
        ctx.client.send_pack_msg_active(&msg, MSGFLAG_VITAL, false);
    }

    /// `CallvoteSpectate(ClientId, pReason, ForceVote)`.
    pub fn callvote_spectate(ctx: &mut Ctx<'_>, client_id: i32, reason: &str, force_vote: bool) {
        if force_vote {
            ctx.client.rcon(&format!("set_team {client_id} -1"));
        } else {
            Self::callvote(ctx, "spectate", &client_id.to_string(), reason);
        }
    }

    /// `CallvoteKick(ClientId, pReason, ForceVote)`.
    pub fn callvote_kick(ctx: &mut Ctx<'_>, client_id: i32, reason: &str, force_vote: bool) {
        if force_vote {
            ctx.client.rcon(&str_copy(
                &format!("force_vote kick {client_id} {reason}"),
                128,
            ));
        } else {
            Self::callvote(ctx, "kick", &client_id.to_string(), reason);
        }
    }

    /// `CallvoteOption(OptionId, pReason, ForceVote)`.
    pub fn callvote_option(
        &self,
        ctx: &mut Ctx<'_>,
        option_id: i32,
        reason: &str,
        force_vote: bool,
    ) {
        let Some(desc) = usize::try_from(option_id)
            .ok()
            .and_then(|i| self.options.get(i))
        else {
            return;
        };
        if force_vote {
            let mut buf = b"force_vote option \"".to_vec();
            escape_into(&mut buf, desc.as_bytes(), 128);
            append(&mut buf, b"\" \"", 128);
            escape_into(&mut buf, reason.as_bytes(), 128);
            append(&mut buf, b"\"", 128);
            ctx.client.rcon(&buf_string(buf));
        } else {
            let desc = desc.clone();
            Self::callvote(ctx, "option", &desc, reason);
        }
    }

    /// `RemovevoteOption(OptionId)`.
    pub fn removevote_option(&self, ctx: &mut Ctx<'_>, option_id: i32) {
        let Some(desc) = usize::try_from(option_id)
            .ok()
            .and_then(|i| self.options.get(i))
        else {
            return;
        };
        let mut buf = b"remove_vote \"".to_vec();
        escape_into(&mut buf, desc.as_bytes(), 128);
        append(&mut buf, b"\"", 128);
        ctx.client.rcon(&buf_string(buf));
    }

    /// `AddvoteOption(pDescription, pCommand)`.
    pub fn addvote_option(ctx: &mut Ctx<'_>, description: &str, command: &str) {
        let mut buf = b"add_vote \"".to_vec();
        escape_into(&mut buf, description.as_bytes(), 128);
        append(&mut buf, b"\" \"", 128);
        escape_into(&mut buf, command.as_bytes(), 128);
        append(&mut buf, b"\"", 128);
        ctx.client.rcon(&buf_string(buf));
    }

    /// `Vote(v)`.
    pub fn vote(ctx: &mut Ctx<'_>, v: i32) {
        let msg = NetMsgClVote { vote: v };
        ctx.client.send_pack_msg_active(&msg, MSGFLAG_VITAL, false);
    }

    /// `SecondsLeft()`.
    pub fn seconds_left(&self) -> i32 {
        ((self.closetime - time_get()) / time_freq()) as i32
    }

    /// `IsVoting()`.
    pub fn is_voting(&self) -> bool {
        self.closetime != 0
    }

    /// `AddOption(pDescription)`.
    pub fn add_option(&mut self, description: &str) {
        if self.options.len() == MAX_VOTE_OPTIONS {
            return;
        }
        self.options.push(str_copy(description, VOTE_DESC_LENGTH));
    }

    /// `RemoveOption(pDescription)`.
    pub fn remove_option(&mut self, description: &str) {
        if let Some(i) = self.options.iter().position(|o| o == description) {
            self.options.remove(i);
        }
    }

    /// `ClearOptions()`.
    pub fn clear_options(&mut self) {
        self.options.clear();
    }

    /// `NumOptions()`.
    pub fn num_options(&self) -> usize {
        self.options.len()
    }

    /// `TakenChoice()`.
    pub fn taken_choice(&self) -> i32 {
        self.voted
    }

    /// `Render()`: the vote box of the HUD.
    pub fn render(&mut self, ui: &mut renet_ui::UiCtx<'_>, ctx: &mut Ctx<'_>) {
        use renet_graphics::{ColorRgba, Corners};
        use renet_text::{DEFAULT_TEXT_COLOR, TEXTALIGN_ML, TEXTALIGN_MR};
        use renet_ui::{LabelProperties, ProgressSpinnerProperties, UiRect};

        if (ctx.config().cl_show_votes_after_voting == 0
            && !crate::components::scoreboard::is_active(ctx)
            && self.taken_choice() != 0)
            || !self.is_voting()
        {
            return;
        }
        let seconds = self.seconds_left();
        if seconds < 0 {
            Component::on_reset(self, ctx);
            return;
        }

        let view = UiRect::new(0.0, 60.0, 120.0, 38.0);
        view.draw(ui.gfx, ColorRgba::new(0.0, 0.0, 0.0, 0.4), Corners::R, 3.0);
        let view = view.margin(3.0);

        let mut props = LabelProperties {
            ellipsis_at_end: true,
            ..Default::default()
        };

        let buf = crate::localization::localize("%ds left").replacen("%d", &seconds.to_string(), 1);

        let (row, view) = view.h_split_top(6.0);
        let w = ui.text.text_width(ui.gfx, 6.0, &buf, None, -1.0, 0);
        let (left_column, right_column) = row.v_split_right(w);
        let (left_column, _) = left_column.v_split_right(2.0);
        let (left_column, progress_spinner) = left_column.v_split_right(6.0);
        let (left_column, _) = left_column.v_split_right(2.0);

        let progress_props = ProgressSpinnerProperties {
            progress: ((time_get() - self.opentime) as f32
                / (self.closetime - self.opentime) as f32)
                .clamp(0.0, 1.0),
            ..Default::default()
        };
        ui.render_progress_spinner(
            progress_spinner.center(),
            progress_spinner.h / 2.0,
            &progress_props,
        );

        ui.label(&right_column, &buf, 6.0, TEXTALIGN_MR);

        props.max_width = left_column.w;
        ui.do_label(&left_column, &self.description, 6.0, TEXTALIGN_ML, &props);

        let (_, view) = view.h_split_top(3.0);
        let (row, view) = view.h_split_top(6.0);
        let buf = format!(
            "{} {}",
            crate::localization::localize("Reason:"),
            self.reason
        );
        props.max_width = row.w;
        ui.do_label(&row, &buf, 6.0, TEXTALIGN_ML, &props);

        let (_, view) = view.h_split_top(3.0);
        let (row, view) = view.h_split_top(4.0);
        self.render_bars(ui, row);

        let (_, view) = view.h_split_top(3.0);
        let (row, _) = view.h_split_top(6.0);
        let (left_column, right_column) = row.v_split_mid(4.0);

        let key = ctx.comps.binds().shared.borrow().get_key("vote yes", 64);
        let buf = format!("{} - {}", key, crate::localization::localize("Vote yes"));
        ui.text.set_text_color(if self.taken_choice() == 1 {
            ColorRgba::new(0.2, 0.9, 0.2, 0.85)
        } else {
            DEFAULT_TEXT_COLOR
        });
        ui.label(&left_column, &buf, 6.0, TEXTALIGN_ML);

        let key = ctx.comps.binds().shared.borrow().get_key("vote no", 64);
        let buf = format!("{} - {}", crate::localization::localize("Vote no"), key);
        ui.text.set_text_color(if self.taken_choice() == -1 {
            ColorRgba::new(0.95, 0.25, 0.25, 0.85)
        } else {
            DEFAULT_TEXT_COLOR
        });
        ui.label(&right_column, &buf, 6.0, TEXTALIGN_MR);

        ui.text.set_text_color(DEFAULT_TEXT_COLOR);
    }

    /// `RenderBars(Bars)`.
    fn render_bars(&self, ui: &mut renet_ui::UiCtx<'_>, bars: renet_ui::UiRect) {
        use renet_graphics::{ColorRgba, Corners};

        bars.draw(
            ui.gfx,
            ColorRgba::new(0.8, 0.8, 0.8, 0.5),
            Corners::ALL,
            bars.h / 2.0,
        );

        let splitter = bars.v_margin((bars.w - 2.0) / 2.0);
        splitter.draw(
            ui.gfx,
            ColorRgba::new(0.4, 0.4, 0.4, 0.5),
            Corners::NONE,
            0.0,
        );

        if self.total != 0 {
            if self.yes != 0 {
                let (yes_area, _) = bars.v_split_left(bars.w * self.yes as f32 / self.total as f32);
                yes_area.draw(
                    ui.gfx,
                    ColorRgba::new(0.2, 0.9, 0.2, 0.85),
                    Corners::ALL,
                    yes_area.h / 2.0,
                );
            }

            if self.no != 0 {
                let (_, no_area) = bars.v_split_right(bars.w * self.no as f32 / self.total as f32);
                no_area.draw(
                    ui.gfx,
                    ColorRgba::new(0.9, 0.2, 0.2, 0.85),
                    Corners::ALL,
                    no_area.h / 2.0,
                );
            }
        }
    }
}

impl Component for Voting {
    crate::component_any!();

    fn on_reset(&mut self, _ctx: &mut Ctx<'_>) {
        self.opentime = 0;
        self.closetime = 0;
        self.description.clear();
        self.reason.clear();
        self.yes = 0;
        self.no = 0;
        self.pass = 0;
        self.total = 0;
        self.voted = 0;
        self.receiving_options = false;
    }

    fn on_console_init(&mut self, ctx: &mut Ctx<'_>) {
        ctx.register(
            "callvote",
            "s['kick'|'spectate'|'option'] s[id|option text] ?r[reason]",
            CFGFLAG_CLIENT,
            "Call vote",
            |_c, r| {
                let ty = r.get_string(0).to_owned();
                let value = r.get_string(1).to_owned();
                let reason = if r.num_arguments() > 2 {
                    r.get_string(2).to_owned()
                } else {
                    String::new()
                };
                Some(Box::new(move |ctx: &mut Ctx<'_>| {
                    Voting::callvote(ctx, &ty, &value, &reason)
                }))
            },
        );
        ctx.register(
            "vote",
            "r['yes'|'no']",
            CFGFLAG_CLIENT,
            "Vote yes/no",
            |_c, r| {
                let s = r.get_string(0);
                let v = if s.eq_ignore_ascii_case("yes") {
                    1
                } else if s.eq_ignore_ascii_case("no") {
                    -1
                } else {
                    return None;
                };
                Some(Box::new(move |ctx: &mut Ctx<'_>| Voting::vote(ctx, v)))
            },
        );
    }

    fn on_message(&mut self, ctx: &mut Ctx<'_>, msg: &NetMsg) {
        if ctx.client.state() == ClientState::DemoPlayback {
            return;
        }
        match msg {
            NetMsg::SvVoteSet(m) => {
                self.on_reset(ctx);
                if m.timeout != 0 {
                    self.description = str_copy(&m.description, VOTE_DESC_LENGTH);
                    self.reason = str_copy(&m.reason, VOTE_REASON_LENGTH);
                    self.opentime = time_get();
                    self.closetime = time_get() + time_freq() * m.timeout as i64;
                    if ctx.client.rcon_authed() {
                        let mut s = ctx.comps.sounds.take().expect("sounds busy");
                        s.play(
                            ctx,
                            renet_sound::components::CHN_GUI,
                            SOUND_CHAT_HIGHLIGHT,
                            1.0,
                        );
                        ctx.comps.sounds = Some(s);
                    }
                }
            }
            NetMsg::SvVoteStatus(m) => {
                self.yes = m.yes;
                self.no = m.no;
                self.pass = m.pass;
                self.total = m.total;
            }
            NetMsg::SvVoteClearOptions(_) => self.clear_options(),
            NetMsg::SvVoteOptionListAdd(m) => {
                let d = [
                    &m.description0,
                    &m.description1,
                    &m.description2,
                    &m.description3,
                    &m.description4,
                    &m.description5,
                    &m.description6,
                    &m.description7,
                    &m.description8,
                    &m.description9,
                    &m.description10,
                    &m.description11,
                    &m.description12,
                    &m.description13,
                    &m.description14,
                ];
                for desc in d.iter().take(m.num_options.max(0) as usize) {
                    self.add_option(desc);
                }
            }
            NetMsg::SvVoteOptionAdd(m) => self.add_option(&m.description),
            NetMsg::SvVoteOptionRemove(m) => self.remove_option(&m.description),
            NetMsg::SvYourVote(m) => self.voted = m.voted,
            NetMsg::SvVoteOptionGroupStart(_) => self.receiving_options = true,
            NetMsg::SvVoteOptionGroupEnd(_) => self.receiving_options = false,
            _ => {}
        }
    }
}
