//! `CKeyBinder` (`components/key_binder.cpp`): takes the next key release
//! for the key reader buttons of the controls settings.

use renet_client::input::{FLAG_RELEASE, InputEvent};
use renet_console::binds::{
    BindSlot, key_bind_name, key_modifier as km, modifier_mask, modifier_mask_of_key,
};
use renet_console::keys::{KEY_ESCAPE, KEY_UNKNOWN};
use renet_graphics::{ColorRgba, Corners};
use renet_text::TEXTALIGN_MC;
use renet_ui::{
    BUTTONFLAG_LEFT, BUTTONFLAG_RIGHT, ButtonContainer, FONTMOD_HEIGHT, LabelProperties, UiCtx,
    UiId, UiRect, font_icon,
};

use crate::component::{Component, Ctx, KeyBinderApi};
use crate::localization::localize;

/// `CKeyBinder::CKeyReaderResult`.
#[derive(Clone, Copy, Debug)]
pub struct KeyReaderResult {
    pub bind: BindSlot,
    pub aborted: bool,
}

/// `CKeyBinder`.
#[derive(Default)]
pub struct KeyBinder {
    /// `m_pKeyReaderId`.
    key_reader_id: Option<UiId>,
    take_key: bool,
    key: Option<BindSlot>,
}

impl Component for KeyBinder {
    crate::component_any!();

    fn on_input(&mut self, ctx: &mut Ctx<'_>, event: &InputEvent) -> bool {
        if !self.take_key {
            return false;
        }

        if event.flags & FLAG_RELEASE != 0 {
            let mut modifier_combination = modifier_mask(|k| ctx.client.input.key_is_pressed(k));
            if modifier_combination == modifier_mask_of_key(event.key) {
                modifier_combination = km::NONE;
            }
            self.key = Some(BindSlot {
                key: event.key,
                modifier_mask: modifier_combination,
            });
            self.take_key = false;
        }
        true
    }
}

impl KeyBinderApi for KeyBinder {
    fn has_pending_key_reader(&self) -> bool {
        self.key_reader_id.is_some()
    }

    fn is_active(&self) -> bool {
        self.take_key
    }

    fn abort_pending_key(&mut self) -> bool {
        if self.key_reader_id.is_none() {
            return false;
        }
        self.key = Some(BindSlot {
            key: KEY_ESCAPE,
            modifier_mask: km::NONE,
        });
        self.take_key = false;
        true
    }

    fn do_key_reader(
        &mut self,
        ui: &mut UiCtx<'_>,
        reader_button: &ButtonContainer,
        clear_button: &ButtonContainer,
        rect: &UiRect,
        current_bind: BindSlot,
        activate: bool,
    ) -> KeyReaderResult {
        let mut result = KeyReaderResult {
            bind: current_bind,
            aborted: false,
        };

        let (key_reader_button, clear) = rect.v_split_right(rect.h);

        let empty = BindSlot {
            key: KEY_UNKNOWN,
            modifier_mask: km::NONE,
        };
        let clear_button_result = ui.do_button_font_icon(
            clear_button,
            font_icon::TRASH,
            if result.bind == empty { 1 } else { 0 },
            &clear,
            BUTTONFLAG_LEFT,
            Corners::R,
            true,
            None,
        );

        let reader_id = reader_button.id();
        let button_result = ui.do_button_logic(
            reader_id,
            0,
            &key_reader_button,
            BUTTONFLAG_LEFT | BUTTONFLAG_RIGHT,
        );
        if button_result == 1 || activate {
            self.key_reader_id = Some(reader_id);
            self.take_key = true;
            self.key = None;
        } else if button_result == 2 || clear_button_result != 0 {
            result.bind = empty;
        }

        if self.key_reader_id == Some(reader_id)
            && let Some(key) = self.key
        {
            if key.key == KEY_ESCAPE {
                result.aborted = true;
            } else {
                result.bind = key;
            }
            self.key_reader_id = None;
            self.key = None;
            ui.ui.set_active_item(None);
        }

        let reading = self.key_reader_id == Some(reader_id) && self.take_key;
        let buf = if reading {
            localize("Press a key…")
        } else if result.bind.key == KEY_UNKNOWN {
            String::new()
        } else {
            key_bind_name(result.bind.key, result.bind.modifier_mask, 64)
        };

        let color = if reading {
            ColorRgba::new(0.0, 1.0, 0.0, 0.4)
        } else {
            ColorRgba::new(1.0, 1.0, 1.0, 0.5 * ui.ui.button_color_mul(reader_id))
        };
        key_reader_button.draw(ui.gfx, color, Corners::L, 5.0);
        let label = key_reader_button.h_margin(1.0);
        ui.do_label(
            &label,
            &buf,
            label.h * FONTMOD_HEIGHT,
            TEXTALIGN_MC,
            &LabelProperties::default(),
        );

        result
    }
}
