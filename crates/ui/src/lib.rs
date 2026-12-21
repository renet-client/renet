//! Port of DDNet's immediate-mode client UI: `game/client/ui.{h,cpp}`
//! (`CUi`), `ui_rect` (`CUIRect`), `ui_scrollregion` (`CScrollRegion`),
//! `ui_listbox` (`CListBox`), `ui_popups.cpp` (popup menus and the built-in
//! popups), `lineinput` (`CLineInput`) and `tooltips` (`CTooltips`).
//!
//! A component keeps a [`Ui`] (state across frames) and, every frame,
//! borrows it with the engine pieces as a [`UiCtx`]:
//!
//! ```ignore
//! let mut ctx = ui.ctx(&mut gfx, &mut text, &mut input, &client_times);
//! ctx.update();                 // CUi::Update: mouse, hot item
//! ctx.map_screen();
//! let screen = ctx.screen();
//! let (button, _) = screen.h_split_top(20.0);
//! if ctx.do_button_menu(&element, button_id, &mut || "Play".into(), &button, &Default::default()) != 0 { .. }
//! ctx.render_popup_menus();
//! ctx.on_render_tooltip();
//! ```
//!
//! Item identities (the original's `const void *`) are [`UiId`]s. Input
//! reaches the UI through [`UiInput`] (key state, touch, clipboard, IME)
//! and [`UiCtx::on_input`] events; the client clock through [`UiClient`].
//!
//! See `docs/porting/ui.md`.

pub mod color;
mod elements;
mod id;
pub mod input;
mod line_input;
mod list_box;
mod popups;
mod rect;
mod scroll_region;
mod tooltips;
mod ui;
pub mod util;

pub use elements::{CachedText, UiElement, UiElementRect};
pub use id::{ButtonContainer, UiId};
pub use input::{ClientTimes, CursorType, InputEvent, TouchFingerState, UiClient, UiInput};
pub use line_input::{
    CalculateOffsetCallback, ClipboardLineCallback, DisplayTextCallback, InputPriority, LineInput,
    LineInputNumber, MouseSelection,
};
pub use list_box::{ListBox, ListboxItem};
pub use popups::{
    ColorPickerMode, ColorPickerPopupContext, ConfirmPopupContext, ConfirmationResult,
    DropDownState, MessagePopupContext, POPUP_BORDER, POPUP_MARGIN, PopupMenu, PopupMenuProperties,
    PopupResult, SelectionPopupContext,
};
pub use rect::UiRect;
pub use scroll_region::{ScrollHere, ScrollRegion, ScrollRegionParams, ScrollRelative};
pub use tooltips::Tooltip;
pub use ui::*;
