//! `CBinds` and `CBinds::CBindsSpecial` (`components/binds.cpp`): the
//! component glue around renet-console's [`Binds`].

use std::rc::Rc;

use renet_client::input::InputEvent;
use renet_console::binds::{Binds as ConsoleBinds, SharedBinds};

use crate::component::{Component, Ctx};

/// `CBinds`.
pub struct Binds {
    pub shared: SharedBinds,
}

impl Default for Binds {
    fn default() -> Self {
        Binds {
            shared: Rc::new(std::cell::RefCell::new(ConsoleBinds::new())),
        }
    }
}

/// `GetModifierMask(Input())`.
fn pressed_modifiers(ctx: &Ctx<'_>) -> i32 {
    renet_console::binds::modifier_mask(|k| ctx.client.input.key_is_pressed(k))
}

/// Chat, console or menus open: binds are not released then.
fn ui_active(ctx: &mut Ctx<'_>) -> bool {
    ctx.comps.chat().is_active()
        || ctx.comps.game_console().is_active()
        || ctx.comps.menus().is_active()
}

impl Binds {
    /// `SetDDRaceBinds(FreeOnly)`.
    pub fn set_ddrace_binds(&self, ctx: &mut Ctx<'_>, free_only: bool) {
        self.shared
            .borrow_mut()
            .set_ddrace_binds(&mut ctx.client.console, free_only);
    }
}

impl Component for Binds {
    crate::component_any!();

    fn on_console_init(&mut self, ctx: &mut Ctx<'_>) {
        let cm = ctx.client.config_manager.clone();
        ConsoleBinds::register(&self.shared, &mut ctx.client.console, &cm);
    }

    fn on_input(&mut self, ctx: &mut Ctx<'_>, event: &InputEvent) -> bool {
        let mods = pressed_modifiers(ctx);
        let ui = ui_active(ctx);
        let shared = self.shared.clone();
        let r = renet_console::binds::on_input(
            &shared,
            &mut ctx.client.console,
            event.key,
            event.flags,
            mods,
            ui,
        );
        ctx.run_pending();
        r
    }
}

/// `CBinds::CBindsSpecial`: the F-keys, handled before the console.
#[derive(Default)]
pub struct BindsSpecial;

impl Component for BindsSpecial {
    crate::component_any!();

    fn on_input(&mut self, ctx: &mut Ctx<'_>, event: &InputEvent) -> bool {
        let mods = pressed_modifiers(ctx);
        let ui = ui_active(ctx);
        let menus = ctx.comps.menus().is_active();
        let shared = ctx.comps.binds().shared.clone();
        let r = renet_console::binds::special_on_input(
            &shared,
            &mut ctx.client.console,
            event.key,
            event.flags,
            mods,
            ui,
            menus,
        );
        // the deferred effects of the bind (e.g. closing the console, which
        // releases every component, this one included) run once this
        // component is back in place: `on_input` runs them after each
        // component
        r
    }
}
