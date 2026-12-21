//! Port of `prompt.{h,cpp}`: `CPrompt`, the quick action prompt (ctrl+p).

use std::cell::RefCell;

use renet_console::keys::KEY_P;
use renet_graphics::{ColorRgba, Corners};
use renet_text::{TEXTALIGN_ML, TEXTALIGN_MR};
use renet_ui::{HOTKEY_ESCAPE, LabelProperties, LineInput, ListBox, UiCtx, UiId};

use crate::editor::{DIALOG_NONE, DIALOG_QUICK_PROMPT, Editor};
use crate::quick_actions::QuickAction;

/// `FuzzyMatch`: every character of the needle, in order, in the haystack
/// (ASCII case-insensitive).
fn fuzzy_match(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let hay = haystack.as_bytes();
    let mut hit = Some(0usize);
    for &c in needle.as_bytes() {
        let Some(from) = hit else {
            return false;
        };
        // `str_find_nocase(pHit, aBuf)`
        hit = hay[from.min(hay.len())..]
            .iter()
            .position(|&h| h.eq_ignore_ascii_case(&c))
            .map(|p| from + p + 1);
    }
    hit.is_some()
}

/// `CPrompt`.
pub struct Prompt {
    reset_filter_results: bool,
    last_action: Option<QuickAction>,
    prompt_selected_index: i32,
    filtered_prompt_list: Vec<QuickAction>,
    /// `CLineInputBuffered<512>`.
    prompt_input: LineInput,
    list_box: RefCell<ListBox>,
    /// `this`, the hot item that blocks the UI below the prompt.
    id: UiId,
}

impl Default for Prompt {
    fn default() -> Self {
        Prompt {
            reset_filter_results: true,
            last_action: None,
            prompt_selected_index: -1,
            filtered_prompt_list: Vec::new(),
            prompt_input: LineInput::with_size(512),
            list_box: RefCell::new(ListBox::new()),
            id: UiId::new_unique(),
        }
    }
}

impl Editor {
    /// `CPrompt::IsActive`.
    pub(crate) fn prompt_is_active(&self) -> bool {
        self.dialog == DIALOG_QUICK_PROMPT
    }

    /// `CPrompt::SetActive`.
    pub(crate) fn prompt_set_active(&mut self, ui: &mut UiCtx<'_>) {
        self.dialog = DIALOG_QUICK_PROMPT;
        ui.close_popup_menus();
        ui.set_active_item(Some(self.prompt.prompt_input.id()));
    }

    /// `CPrompt::SetInactive`.
    pub(crate) fn prompt_set_inactive(&mut self, ui: &mut UiCtx<'_>) {
        self.prompt.reset_filter_results = true;
        self.prompt.prompt_input.clear();

        if self.dialog == DIALOG_QUICK_PROMPT {
            self.on_dialog_close_ui(ui);
            self.prompt.prompt_input.deactivate(ui.input);
            ui.set_active_item(None);
        }
    }

    /// `CPrompt::OnInput`.
    pub(crate) fn prompt_on_input(&mut self, ui: &mut UiCtx<'_>) -> bool {
        if self.dialog == DIALOG_NONE && ui.input.modifier_is_pressed() && ui.input.key_press(KEY_P)
        {
            self.prompt_set_active(ui);
        }
        false
    }

    /// `CPrompt::Render`.
    pub(crate) fn prompt_render(&mut self, ui: &mut UiCtx<'_>) {
        if !self.prompt_is_active() {
            return;
        }

        if ui.consume_hotkey(HOTKEY_ESCAPE) {
            self.prompt_set_inactive(ui);
            return;
        }

        // Prevent UI elements below the prompt dialog from being activated.
        ui.set_hot_item(Some(self.prompt.id));

        ui.map_screen();
        let overlay = ui.screen();

        overlay.draw(
            ui.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.33),
            Corners::NONE,
            0.0,
        );
        let background = overlay.v_margin(150.0).h_margin(50.0);
        background.draw(
            ui.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.80),
            Corners::ALL,
            5.0,
        );

        let prompt = background.margin(10.0);

        let (prompt_box, mut suggestions) = prompt.h_split_top(16.0);
        prompt_box.draw(
            ui.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.75),
            Corners::ALL,
            2.0,
        );
        suggestions.y += 6.0;

        let changed = ui.do_clearable_edit_box(
            &self.prompt.prompt_input,
            &prompt_box,
            10.0,
            Corners::ALL,
            &[],
        );
        if changed || self.prompt.reset_filter_results {
            self.prompt.prompt_selected_index = 0;
            self.prompt.filtered_prompt_list.clear();
            if self.prompt.reset_filter_results
                && let Some(last) = self.prompt.last_action
                && !self.qa_disabled(last)
            {
                self.prompt.filtered_prompt_list.push(last);
            }
            let input = self.prompt.prompt_input.string().to_string();
            for &qa in QuickAction::ALL {
                if self.qa_disabled(qa) {
                    continue;
                }

                if input.is_empty() || fuzzy_match(qa.label(), &input) {
                    if !self.prompt.reset_filter_results || Some(qa) != self.prompt.last_action {
                        self.prompt.filtered_prompt_list.push(qa);
                    }
                }
            }
            self.prompt.reset_filter_results = false;
        }

        let label_width = if overlay.w > 855.0 { 200.0 } else { 100.0 };
        let list = self.prompt.filtered_prompt_list.clone();
        let selected = self.prompt.prompt_selected_index;
        let button_ids: Vec<UiId> = list
            .iter()
            .map(|&qa| self.qa.action_button_id(qa))
            .collect();

        let (new_selected, activated) = {
            let mut lb = self.prompt.list_box.borrow_mut();
            lb.set_active(!ui.is_popup_open());
            lb.do_start(
                ui,
                15.0,
                list.len() as i32,
                1,
                5,
                selected,
                Some(&suggestions),
                false,
                Corners::ALL,
                false,
            );

            for (i, &qa) in list.iter().enumerate() {
                let item = lb.do_next_item(
                    ui,
                    button_ids[i],
                    selected >= 0 && selected as usize == i,
                    5.0,
                );
                if !item.visible {
                    continue;
                }

                let margin = 5.0;
                let label_column = item.rect.v_margin(margin);
                let (label_column, desc_column) = label_column.v_split_left(label_width);
                let (_, desc_column) = desc_column.v_split_left(margin);

                let mut props = LabelProperties {
                    max_width: label_column.w,
                    ellipsis_at_end: true,
                    ..Default::default()
                };
                ui.do_label(&label_column, qa.label(), 10.0, TEXTALIGN_ML, &props);

                props.max_width = desc_column.w;
                ui.text.set_text_color(ColorRgba::new(
                    1.0,
                    1.0,
                    1.0,
                    if item.selected { 1.0 } else { 0.8 },
                ));
                ui.do_label(&desc_column, qa.description(), 10.0, TEXTALIGN_MR, &props);
                ui.text.set_text_color(renet_text::DEFAULT_TEXT_COLOR);
            }

            let new_selected = lb.do_end(ui);
            (new_selected, lb.was_item_activated())
        };
        self.prompt.prompt_selected_index = new_selected;

        if activated && new_selected >= 0 {
            let qa = list[new_selected as usize];
            if self.qa_disabled(qa) {
                self.prompt.reset_filter_results = true;
            } else {
                self.prompt_set_inactive(ui);
                self.qa_call(ui, qa);
                self.prompt.last_action = Some(qa);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fuzzy_match;

    #[test]
    fn fuzzy() {
        assert!(fuzzy_match("Toggle grid", "tgg"));
        assert!(fuzzy_match("Toggle grid", "GRID"));
        assert!(!fuzzy_match("Toggle grid", "gt"));
        assert!(!fuzzy_match("Toggle grid", ""));
    }
}
