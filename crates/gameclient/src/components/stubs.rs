//! Stand-ins for the visual components (ported separately): they keep the
//! slot in the component list, and the ones with logic that the headless
//! client needs (`CBroadcast`/`CMotd` console printing) implement that
//! logic.

use renet_client::ClientState;
use renet_protocol::game::NetMsg;

use crate::component::*;

/// A visual component that is not installed yet (draws nothing).
pub struct Visual(pub &'static str);

impl Component for Visual {
    crate::component_any!();
}

/// A visual component with `IsActive()` that is not installed yet.
pub struct Inactive(pub &'static str);

impl Component for Inactive {
    crate::component_any!();
}

impl ActiveApi for Inactive {}

/// `CEffects` without particles.
pub struct NullEffects;

impl Component for NullEffects {
    crate::component_any!();
}

impl EffectsApi for NullEffects {}

/// `CKeyBinder` without the key reader UI.
pub struct NullKeyBinder;

impl Component for NullKeyBinder {
    crate::component_any!();
}

impl KeyBinderApi for NullKeyBinder {}

/// `CMenuBackground` without rendering.
/// `CGameConsole` without the console UI.
pub struct HeadlessGameConsole;

impl Component for HeadlessGameConsole {
    crate::component_any!();
}

impl GameConsoleApi for HeadlessGameConsole {}

/// The printing of `CBroadcast::DoBroadcast` (`cl_print_broadcasts`).
pub struct HeadlessBroadcast;

impl Component for HeadlessBroadcast {
    crate::component_any!();

    fn on_message(&mut self, ctx: &mut Ctx<'_>, msg: &NetMsg) {
        if let NetMsg::SvBroadcast(m) = msg {
            self.do_broadcast(ctx, &m.message);
        }
    }
}

impl BroadcastApi for HeadlessBroadcast {
    fn do_broadcast(&mut self, ctx: &mut Ctx<'_>, text: &str) {
        let text = crate::util::str_copy(text, 1024);
        if ctx.config().cl_print_broadcasts != 0 {
            for line in text.split('\n').filter(|l| !l.is_empty()) {
                renet_client::logger::info("broadcast", line);
            }
        }
    }
}

/// The printing of `CMotd::OnMessage` (`cl_print_motd`).
pub struct HeadlessMotd;

/// `sizeof(m_aServerMotd)` (`sv_motd` is 900 bytes).
const MOTD_SIZE: usize = 900;

/// The `\\n` handling of `CMotd::OnMessage`: the MOTD and the lines it
/// prints.
pub fn process_motd(msg: &[u8]) -> (Vec<u8>, Vec<Vec<u8>>) {
    let mut motd = vec![0u8; MOTD_SIZE];
    let mut lines = Vec::new();
    let len = msg.len() + 1;
    let at = |i: usize| msg.get(i).copied().unwrap_or(0);
    let mut last = 0usize;
    let (mut i, mut k) = (0usize, 0usize);
    while i < len && k < MOTD_SIZE {
        if at(i) == b'\\' && at(i + 1) == b'n' {
            motd[k] = b'\n';
            i += 1; // skip the 'n'
        } else {
            motd[k] = at(i);
        }
        if motd[k] == b'\n' {
            lines.push(motd[last..k].to_vec());
            last = k + 1;
        }
        i += 1;
        k += 1;
    }
    motd[MOTD_SIZE - 1] = 0;
    let rest = &motd[last.min(MOTD_SIZE)..];
    let rest = &rest[..renet_shared::str::c_len(rest)];
    if !rest.is_empty() {
        lines.push(rest.to_vec());
    }
    let n = renet_shared::str::c_len(&motd);
    motd.truncate(n);
    (motd, lines)
}

impl Component for HeadlessMotd {
    crate::component_any!();

    fn on_message(&mut self, ctx: &mut Ctx<'_>, msg: &NetMsg) {
        if ctx.client.state() == ClientState::DemoPlayback {
            return;
        }
        if let NetMsg::SvMotd(m) = msg {
            let (_, lines) = process_motd(m.message.as_bytes());
            if ctx.config().cl_print_motd != 0 {
                for l in lines {
                    renet_client::logger::info("motd", &String::from_utf8_lossy(&l));
                }
            }
        }
    }
}
