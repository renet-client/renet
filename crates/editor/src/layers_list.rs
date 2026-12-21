//! Port of `CEditor::RenderLayers` (the group and layer list of the layers
//! mode) and its `CRenderLayersState`.

use std::rc::Rc;

use crate::mapitems::layer::LayerRef;

use renet_console::keys::*;
use renet_graphics::Corners;
use renet_map::mapitems::{LAYERTYPE_QUADS, LAYERTYPE_SOUNDS, LAYERTYPE_TILES};
use renet_ui::font_icon;
use renet_ui::{BUTTONFLAG_LEFT, BUTTONFLAG_RIGHT, ScrollRegionParams, UiCtx, UiId, UiRect};

use crate::editor::Editor;
use crate::quick_actions::QuickAction;

/// `ELayerOperation`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LayerOperation {
    #[default]
    None,
    Click,
    GroupDrag,
    LayerDrag,
}

/// `CRenderLayersState`.
pub struct RenderLayersState {
    pub operation: LayerOperation,
    pub previous_operation: LayerOperation,
    pub dragged_button: Option<UiId>,
    pub initial_mouse_y: f32,
    pub initial_cut_height: f32,
    pub scroll_to_selection_next: bool,
    pub initial_group_index: i32,
    pub initial_layer_indices: Vec<i32>,
    pub add_group_button_id: UiId,
    pub collapse_all_button_id: UiId,
    pub popup_group_id: UiId,
    pub layer_popup_id: UiId,
    /// `m_LayerPopupContext.m_vpLayers`, `m_vLayerIndices`, `m_CommonPropState`.
    pub layer_popup_layers: Vec<LayerRef>,
    pub layer_popup_layer_indices: Vec<i32>,
    pub layer_popup_common_prop_state: crate::layer_props::CommonPropState,
}

impl Default for RenderLayersState {
    fn default() -> Self {
        RenderLayersState {
            operation: LayerOperation::None,
            previous_operation: LayerOperation::None,
            dragged_button: None,
            initial_mouse_y: 0.0,
            initial_cut_height: 0.0,
            scroll_to_selection_next: false,
            initial_group_index: 0,
            initial_layer_indices: Vec::new(),
            add_group_button_id: UiId::new_unique(),
            collapse_all_button_id: UiId::new_unique(),
            popup_group_id: UiId::new_unique(),
            layer_popup_id: UiId::new_unique(),
            layer_popup_layers: Vec::new(),
            layer_popup_layer_indices: Vec::new(),
            layer_popup_common_prop_state: Default::default(),
        }
    }
}

impl RenderLayersState {
    /// `Reset`.
    pub fn reset(&mut self) {
        self.operation = LayerOperation::None;
        self.previous_operation = LayerOperation::None;
        self.dragged_button = None;
        self.initial_mouse_y = 0.0;
        self.initial_cut_height = 0.0;
        self.scroll_to_selection_next = false;
        self.initial_group_index = 0;
        self.initial_layer_indices.clear();
    }

    fn set_operation(&mut self, operation: LayerOperation) {
        if operation != self.operation {
            self.previous_operation = self.operation;
            self.operation = operation;
            if operation == LayerOperation::None {
                self.dragged_button = None;
            }
        }
    }
}

/// The button id of a group (`m_vpGroups[g].get()`).
fn group_id(g: &crate::mapitems::layer_group::GroupRef) -> UiId {
    UiId::of(&**g)
}

/// The visibility toggle id of a group (`&m_vpGroups[g]->m_Visible`).
fn group_visible_id(g: &crate::mapitems::layer_group::GroupRef) -> UiId {
    UiId::of(&g.borrow().visible)
}

fn layer_id(l: &crate::mapitems::layer::LayerRef) -> UiId {
    UiId::of(&**l)
}

fn layer_visible_id(l: &crate::mapitems::layer::LayerRef) -> UiId {
    UiId::of(&l.borrow().visible)
}

impl Editor {
    /// `RenderLayers`.
    pub(crate) fn render_layers(&mut self, ui: &mut UiCtx<'_>, mut layers_box: UiRect) {
        let row_height = 12.0f32;

        let mut unscrolled_layers_box = layers_box;

        let params = ScrollRegionParams {
            scrollbar_thickness: 10.0,
            scrollbar_margin: 3.0,
            scroll_unit: row_height * 5.0,
            ..Default::default()
        };
        let mut scroll = std::mem::take(&mut self.map_mut().ed.ui_elements.layers_scroll_region);
        scroll.begin(ui, &mut layers_box, Some(&params));

        const MIN_DRAG_DISTANCE: f32 = 5.0;
        let mut group_after_dragged_layer: i32 = -1;
        let mut layer_after_dragged_layer: i32 = -1;
        let mut dragged_position_found = false;
        let mut move_layers = false;
        let mut move_group = false;
        let mut start_drag_layer = false;
        let mut start_drag_group = false;

        let buttons_per_group: Vec<i32> = self
            .map()
            .groups
            .iter()
            .map(|g| g.borrow().layers.len() as i32 + 1)
            .collect();

        if self.render_layers_state.dragged_button.is_some()
            && ui.active_item() != self.render_layers_state.dragged_button
        {
            self.render_layers_state.set_operation(LayerOperation::None);
        }

        let op = self.render_layers_state.operation;
        if op == LayerOperation::LayerDrag || op == LayerOperation::GroupDrag {
            let mut min_draggable = unscrolled_layers_box.y;
            let mut max_draggable = min_draggable;
            for &n in &buttons_per_group {
                max_draggable += n as f32 * (row_height + 2.0) + 5.0;
            }
            max_draggable += layers_box.y - unscrolled_layers_box.y;

            if op == LayerOperation::GroupDrag {
                max_draggable -= buttons_per_group[self.map().selected_group as usize] as f32
                    * (row_height + 2.0)
                    + 5.0;
            } else {
                min_draggable += row_height + 2.0;
                max_draggable -= self.map().selected_layers.len() as f32 * (row_height + 2.0) + 5.0;
            }

            (_, unscrolled_layers_box) =
                unscrolled_layers_box.h_split_top(self.render_layers_state.initial_cut_height);
            unscrolled_layers_box.y -= self.render_layers_state.initial_mouse_y - ui.mouse_y();
            unscrolled_layers_box.y = unscrolled_layers_box.y.clamp(min_draggable, max_draggable);
            unscrolled_layers_box.w = layers_box.w;
        }

        let scroll_to_selection = self.layer_selector_select_by_tile(ui)
            || self.render_layers_state.scroll_to_selection_next;
        self.render_layers_state.scroll_to_selection_next = false;

        // render layers
        let num_groups = self.map().groups.len();
        for g in 0..num_groups {
            let group = self.map().groups[g].clone();
            let selected_group = self.map().selected_group as usize;
            let op = self.render_layers_state.operation;

            if op == LayerOperation::LayerDrag
                && g > 0
                && !dragged_position_found
                && ui.mouse_y() < layers_box.y + row_height / 2.0
            {
                dragged_position_found = true;
                group_after_dragged_layer = g as i32;
                layer_after_dragged_layer = self.map().groups[g - 1].borrow().layers.len() as i32;

                let slot;
                (slot, layers_box) = layers_box
                    .h_split_top(self.map().selected_layers.len() as f32 * (row_height + 2.0));
                scroll.add_rect(&slot, false);
            }

            let mut slot = UiRect::default();
            if op == LayerOperation::GroupDrag {
                if g == selected_group {
                    (slot, unscrolled_layers_box) = unscrolled_layers_box.h_split_top(row_height);
                    (_, unscrolled_layers_box) = unscrolled_layers_box.h_split_top(2.0);
                } else if !dragged_position_found
                    && ui.mouse_y()
                        < layers_box.y + row_height * buttons_per_group[g] as f32 / 2.0 + 3.0
                {
                    dragged_position_found = true;
                    group_after_dragged_layer = g as i32;

                    let tmp;
                    if self.map().groups[selected_group].borrow().collapse {
                        (tmp, layers_box) = layers_box.h_split_top(row_height + 7.0);
                    } else {
                        (tmp, layers_box) = layers_box.h_split_top(
                            buttons_per_group[selected_group] as f32 * (row_height + 2.0) + 5.0,
                        );
                    }
                    scroll.add_rect(&tmp, false);
                }
            }
            if op != LayerOperation::GroupDrag || g != selected_group {
                (slot, layers_box) = layers_box.h_split_top(row_height);
                let tmp;
                (tmp, layers_box) = layers_box.h_split_top(2.0);
                scroll.add_rect(&tmp, false);
            }

            if scroll.add_rect(&slot, false) {
                let visible_toggle;
                (visible_toggle, slot) = slot.v_split_left(15.0);

                let (visible, collapse) = {
                    let gb = group.borrow();
                    (gb.visible, gb.collapse)
                };
                let mouse_click = self.do_button_font_icon(
                    ui,
                    group_visible_id(&group),
                    if visible {
                        font_icon::EYE
                    } else {
                        font_icon::EYE_SLASH
                    },
                    collapse as i32,
                    &visible_toggle,
                    BUTTONFLAG_LEFT | BUTTONFLAG_RIGHT,
                    Some("Left click to toggle visibility. Right click to show this group only."),
                    Corners::L,
                    8.0,
                );
                if mouse_click == 1 {
                    let mut gb = group.borrow_mut();
                    gb.visible = !gb.visible;
                } else if mouse_click == 2 {
                    if ui.input.shift_is_pressed() && g as i32 != self.map().selected_group {
                        self.map_mut().select_layer(0, g as i32);
                    }

                    let mut num_active = 0;
                    for other in &self.map().groups {
                        if Rc::ptr_eq(other, &group) {
                            other.borrow_mut().visible = true;
                            continue;
                        }
                        let mut ob = other.borrow_mut();
                        if ob.visible {
                            ob.visible = false;
                            num_active += 1;
                        }
                    }
                    if num_active == 0 {
                        for other in &self.map().groups {
                            other.borrow_mut().visible = true;
                        }
                    }
                }

                let text = renet_console::cstr::copy_trunc_str(
                    &format!("#{} {}", g, group.borrow().name),
                    64,
                );

                let collapse = group.borrow().collapse;
                let (result, clicked, abrupted) = self.do_button_draggable_ex(
                    ui,
                    group_id(&group),
                    &text,
                    (g as i32 == self.map().selected_group) as i32,
                    &slot,
                    BUTTONFLAG_LEFT | BUTTONFLAG_RIGHT,
                    Some(if collapse {
                        "Select group. Shift+left click to select all layers. Double click to expand."
                    } else {
                        "Select group. Shift+left click to select all layers. Double click to collapse."
                    }),
                    Corners::R,
                    10.0,
                );
                if result != 0 {
                    let st = &mut self.render_layers_state;
                    if st.operation == LayerOperation::None {
                        st.initial_mouse_y = ui.mouse_y();
                        st.initial_cut_height = st.initial_mouse_y - unscrolled_layers_box.y;
                        st.set_operation(LayerOperation::Click);

                        if g as i32 != self.map().selected_group {
                            self.map_mut().select_layer(0, g as i32);
                        }
                    }

                    let st = &mut self.render_layers_state;
                    if abrupted {
                        st.set_operation(LayerOperation::None);
                    }

                    if st.operation == LayerOperation::Click
                        && (ui.mouse_y() - st.initial_mouse_y).abs() > MIN_DRAG_DISTANCE
                    {
                        start_drag_group = true;
                        st.dragged_button = Some(group_id(&group));
                    }

                    if st.operation == LayerOperation::Click && clicked {
                        if g as i32 != self.map().selected_group {
                            self.map_mut().select_layer(0, g as i32);
                        }

                        if ui.input.shift_is_pressed() && self.map().selected_group == g as i32 {
                            self.map_mut().selected_layers.clear();
                            let n = group.borrow().layers.len();
                            for i in 0..n {
                                self.map_mut().add_selected_layer(i as i32);
                            }
                        }

                        if result == 2 {
                            crate::popups::open_popup_group(self, ui);
                        }

                        if !group.borrow().layers.is_empty()
                            && ui.do_double_click_logic(group_id(&group))
                        {
                            let mut gb = group.borrow_mut();
                            gb.collapse = !gb.collapse;
                        }

                        self.render_layers_state.set_operation(LayerOperation::None);
                    }

                    if self.render_layers_state.operation == LayerOperation::GroupDrag && clicked {
                        move_group = true;
                    }
                } else if self.render_layers_state.dragged_button == Some(group_id(&group)) {
                    self.render_layers_state.set_operation(LayerOperation::None);
                }
            }

            let num_layers = group.borrow().layers.len();
            for i in 0..num_layers {
                if group.borrow().collapse {
                    continue;
                }
                let layer = group.borrow().layers[i].clone();

                let is_layer_selected = self.map().selected_group == g as i32
                    && self.map().selected_layers.contains(&(i as i32));

                let op = self.render_layers_state.operation;
                if op == LayerOperation::GroupDrag && g == self.map().selected_group as usize {
                    (slot, unscrolled_layers_box) =
                        unscrolled_layers_box.h_split_top(row_height + 2.0);
                } else if op == LayerOperation::LayerDrag {
                    if is_layer_selected {
                        (slot, unscrolled_layers_box) =
                            unscrolled_layers_box.h_split_top(row_height + 2.0);
                    } else {
                        if !dragged_position_found && ui.mouse_y() < layers_box.y + row_height / 2.0
                        {
                            dragged_position_found = true;
                            group_after_dragged_layer = g as i32 + 1;
                            layer_after_dragged_layer = i as i32;
                            for _ in 0..self.map().selected_layers.len() {
                                (_, layers_box) = layers_box.h_split_top(row_height + 2.0);
                                scroll.add_rect(&slot, false);
                            }
                        }
                        (slot, layers_box) = layers_box.h_split_top(row_height + 2.0);
                        if !scroll.add_rect(&slot, scroll_to_selection && is_layer_selected) {
                            continue;
                        }
                    }
                } else {
                    (slot, layers_box) = layers_box.h_split_top(row_height + 2.0);
                    if !scroll.add_rect(&slot, scroll_to_selection && is_layer_selected) {
                        continue;
                    }
                }

                (slot, _) = slot.h_split_top(row_height);

                (_, slot) = slot.v_split_left(12.0);
                let (visible_toggle, button) = slot.v_split_left(15.0);

                let visible = layer.borrow().visible;
                let mouse_click = self.do_button_font_icon(
                    ui,
                    layer_visible_id(&layer),
                    if visible {
                        font_icon::EYE
                    } else {
                        font_icon::EYE_SLASH
                    },
                    0,
                    &visible_toggle,
                    BUTTONFLAG_LEFT | BUTTONFLAG_RIGHT,
                    Some("Left click to toggle visibility. Right click to show only this layer within its group."),
                    Corners::L,
                    8.0,
                );
                if mouse_click == 1 {
                    let mut lb = layer.borrow_mut();
                    lb.visible = !lb.visible;
                } else if mouse_click == 2 {
                    if ui.input.shift_is_pressed() && !is_layer_selected {
                        self.map_mut().select_layer(i as i32, g as i32);
                    }

                    let mut num_active = 0;
                    for other in &group.borrow().layers {
                        if Rc::ptr_eq(other, &layer) {
                            other.borrow_mut().visible = true;
                            continue;
                        }
                        let mut ob = other.borrow_mut();
                        if ob.visible {
                            ob.visible = false;
                            num_active += 1;
                        }
                    }
                    if num_active == 0 {
                        for other in &group.borrow().layers {
                            other.borrow_mut().visible = true;
                        }
                    }
                }

                let text = {
                    let lb = layer.borrow();
                    if !lb.name.is_empty() {
                        lb.name.clone()
                    } else {
                        let map = self.map();
                        let image_name = |image: i32, default: &str| {
                            if image >= 0 {
                                map.images[image as usize].borrow().name.clone()
                            } else {
                                default.to_string()
                            }
                        };
                        match lb.type_ {
                            LAYERTYPE_TILES => image_name(lb.tiles().unwrap().image, "Tiles"),
                            LAYERTYPE_QUADS => image_name(lb.quads().unwrap().image, "Quads"),
                            LAYERTYPE_SOUNDS => {
                                let sound = lb.sounds().unwrap().sound;
                                if sound >= 0 {
                                    map.sounds[sound as usize].borrow().name.clone()
                                } else {
                                    "Sounds".to_string()
                                }
                            }
                            _ => String::new(),
                        }
                    }
                };
                let text = renet_console::cstr::copy_trunc_str(&text, 64);

                let mut checked = is_layer_selected as i32;
                if layer.borrow().is_entities_layer() {
                    checked += 6;
                }

                let (result, clicked, abrupted) = self.do_button_draggable_ex(
                    ui,
                    layer_id(&layer),
                    &text,
                    checked,
                    &button,
                    BUTTONFLAG_LEFT | BUTTONFLAG_RIGHT,
                    Some("Select layer. Hold shift to select multiple."),
                    Corners::R,
                    10.0,
                );
                if result != 0 {
                    if self.render_layers_state.operation == LayerOperation::None {
                        let st = &mut self.render_layers_state;
                        st.initial_mouse_y = ui.mouse_y();
                        st.initial_cut_height = st.initial_mouse_y - unscrolled_layers_box.y;
                        st.set_operation(LayerOperation::Click);

                        if !ui.input.shift_is_pressed() && !is_layer_selected {
                            self.map_mut().select_layer(i as i32, g as i32);
                        }
                    }

                    if abrupted {
                        self.render_layers_state.set_operation(LayerOperation::None);
                    }

                    if self.render_layers_state.operation == LayerOperation::Click
                        && (ui.mouse_y() - self.render_layers_state.initial_mouse_y).abs()
                            > MIN_DRAG_DISTANCE
                    {
                        let map = self.map();
                        let sel_group = map.groups[map.selected_group as usize].borrow();
                        let entities_layer_selected = map
                            .selected_layers
                            .iter()
                            .any(|&k| sel_group.layers[k as usize].borrow().is_entities_layer());
                        drop(sel_group);
                        if !entities_layer_selected {
                            start_drag_layer = true;
                        }
                        self.render_layers_state.dragged_button = Some(layer_id(&layer));
                    }

                    if self.render_layers_state.operation == LayerOperation::Click && clicked {
                        if result == 1 {
                            if ui.input.shift_is_pressed() && self.map().selected_group == g as i32
                            {
                                let m = self.map_mut();
                                if let Some(pos) =
                                    m.selected_layers.iter().position(|&k| k == i as i32)
                                {
                                    m.selected_layers.remove(pos);
                                } else {
                                    m.add_selected_layer(i as i32);
                                }
                            } else if !ui.input.shift_is_pressed() {
                                self.map_mut().select_layer(i as i32, g as i32);
                            }
                        } else if result == 2 {
                            self.render_layers_state.layer_popup_layers.clear();
                            self.render_layers_state.layer_popup_layer_indices.clear();

                            if !is_layer_selected {
                                self.map_mut().select_layer(i as i32, g as i32);
                            }

                            if self.map().selected_layers.len() > 1 {
                                let m = self.map_mut();
                                // move right clicked layer to first index to render correct popup
                                if m.selected_layers[0] != i as i32 {
                                    let pos = m
                                        .selected_layers
                                        .iter()
                                        .position(|&k| k == i as i32)
                                        .unwrap();
                                    m.selected_layers.swap(0, pos);
                                }

                                let m = self.map();
                                let group = m.groups[m.selected_group as usize].clone();
                                let mut all_tile = true;
                                let mut layers = Vec::new();
                                let mut indices = Vec::new();
                                for &layer_index in &m.selected_layers {
                                    let l = group.borrow().layers[layer_index as usize].clone();
                                    if l.borrow().type_ == LAYERTYPE_TILES {
                                        layers.push(l);
                                        indices.push(layer_index);
                                    } else {
                                        all_tile = false;
                                        break;
                                    }
                                }

                                // Don't allow editing if all selected layers are not tile layers
                                if all_tile {
                                    self.render_layers_state.layer_popup_layers = layers;
                                    self.render_layers_state.layer_popup_layer_indices = indices;
                                }
                            }

                            crate::popups::open_popup_layer(self, ui);
                        }

                        self.render_layers_state.set_operation(LayerOperation::None);
                    }

                    if self.render_layers_state.operation == LayerOperation::LayerDrag && clicked {
                        move_layers = true;
                    }
                } else if self.render_layers_state.dragged_button == Some(layer_id(&layer)) {
                    self.render_layers_state.set_operation(LayerOperation::None);
                }
            }

            if self.render_layers_state.operation != LayerOperation::GroupDrag
                || g != self.map().selected_group as usize
            {
                (slot, layers_box) = layers_box.h_split_top(5.0);
                scroll.add_rect(&slot, false);
            }
        }

        let op = self.render_layers_state.operation;
        if !dragged_position_found && op == LayerOperation::LayerDrag {
            group_after_dragged_layer = self.map().groups.len() as i32;
            layer_after_dragged_layer = self.map().groups[group_after_dragged_layer as usize - 1]
                .borrow()
                .layers
                .len() as i32;

            let tmp;
            (tmp, layers_box) = layers_box
                .h_split_top(self.map().selected_layers.len() as f32 * (row_height + 2.0));
            scroll.add_rect(&tmp, false);
        }

        if !dragged_position_found && op == LayerOperation::GroupDrag {
            group_after_dragged_layer = self.map().groups.len() as i32;

            let selected_group = self.map().selected_group as usize;
            let tmp;
            if self.map().groups[selected_group].borrow().collapse {
                (tmp, layers_box) = layers_box.h_split_top(row_height + 7.0);
            } else {
                (tmp, layers_box) = layers_box.h_split_top(
                    buttons_per_group[selected_group] as f32 * (row_height + 2.0) + 5.0,
                );
            }
            scroll.add_rect(&tmp, false);
        }

        if move_layers
            && 1 <= group_after_dragged_layer
            && group_after_dragged_layer as usize <= self.map().groups.len()
        {
            self.move_selected_layers(group_after_dragged_layer, layer_after_dragged_layer);
        }

        if move_group
            && 0 <= group_after_dragged_layer
            && group_after_dragged_layer as usize <= self.map().groups.len()
        {
            let m = self.map_mut();
            let selected = m.groups[m.selected_group as usize].clone();
            let next = m.groups.get(group_after_dragged_layer as usize).cloned();

            m.groups.remove(m.selected_group as usize);
            let insert_pos = match &next {
                Some(n) => m
                    .groups
                    .iter()
                    .position(|g| Rc::ptr_eq(g, n))
                    .unwrap_or(m.groups.len()),
                None => m.groups.len(),
            };
            m.groups.insert(insert_pos, selected.clone());
            m.selected_group = m
                .groups
                .iter()
                .position(|g| Rc::ptr_eq(g, &selected))
                .unwrap() as i32;
            m.on_modify();
        }

        if move_layers || move_group {
            self.render_layers_state.set_operation(LayerOperation::None);
        }
        if start_drag_layer {
            self.render_layers_state
                .set_operation(LayerOperation::LayerDrag);
            self.render_layers_state.initial_group_index = self.map().selected_group;
            self.render_layers_state.initial_layer_indices = self.map().selected_layers.clone();
        }
        if start_drag_group {
            self.render_layers_state.initial_group_index = self.map().selected_group;
            self.render_layers_state
                .set_operation(LayerOperation::GroupDrag);
        }

        let op = self.render_layers_state.operation;
        if op == LayerOperation::LayerDrag || op == LayerOperation::GroupDrag {
            match self.render_layers_state.dragged_button {
                None => self.render_layers_state.set_operation(LayerOperation::None),
                Some(id) => {
                    scroll.do_edge_scrolling(ui);
                    ui.set_active_item(Some(id));
                }
            }
        }

        let allowed = self.shortcuts_allowed()
            && !ui.is_popup_open()
            && self.render_layers_state.operation == LayerOperation::None;
        if ui.input.key_press(KEY_DOWN) && allowed {
            if ui.input.shift_is_pressed() {
                let m = self.map_mut();
                let last = *m.selected_layers.last().unwrap();
                if last < m.groups[m.selected_group as usize].borrow().layers.len() as i32 - 1 {
                    m.add_selected_layer(last + 1);
                }
            } else {
                self.map_mut().select_next_layer();
            }
            self.render_layers_state.scroll_to_selection_next = true;
        }
        let allowed = self.shortcuts_allowed()
            && !ui.is_popup_open()
            && self.render_layers_state.operation == LayerOperation::None;
        if ui.input.key_press(KEY_UP) && allowed {
            if ui.input.shift_is_pressed() {
                let m = self.map_mut();
                let last = *m.selected_layers.last().unwrap();
                if last > 0 {
                    m.add_selected_layer(last - 1);
                }
            } else {
                self.map_mut().select_previous_layer();
            }
            self.render_layers_state.scroll_to_selection_next = true;
        }

        let mut add_group_button;
        (add_group_button, layers_box) = layers_box.h_split_top(row_height + 1.0);
        if scroll.add_rect(&add_group_button, false) {
            (add_group_button, _) = add_group_button.h_split_top(row_height);
            let qa = QuickAction::AddGroup;
            let id = self.render_layers_state.add_group_button_id;
            if self.do_button_editor(
                ui,
                id,
                qa.label(),
                0,
                &add_group_button,
                BUTTONFLAG_LEFT,
                Some(qa.description()),
            ) != 0
            {
                self.qa_call(ui, qa);
            }
        }

        (_, layers_box) = layers_box.h_split_top(5.0);
        let mut collapse_all_button;
        (collapse_all_button, _) = layers_box.h_split_top(row_height + 1.0);
        if scroll.add_rect(&collapse_all_button, false) {
            let total_collapsed = self
                .map()
                .groups
                .iter()
                .filter(|g| {
                    let g = g.borrow();
                    g.layers.is_empty() || g.collapse
                })
                .count();
            let all = total_collapsed == self.map().groups.len();
            let text = if all { "Expand all" } else { "Collapse all" };

            (collapse_all_button, _) = collapse_all_button.h_split_top(row_height);
            let id = self.render_layers_state.collapse_all_button_id;
            if self.do_button_editor(
                ui,
                id,
                text,
                0,
                &collapse_all_button,
                BUTTONFLAG_LEFT,
                Some("Expand or collapse all groups."),
            ) != 0
            {
                for g in &self.map().groups {
                    let mut g = g.borrow_mut();
                    if all {
                        g.collapse = false;
                    } else if !g.layers.is_empty() {
                        g.collapse = true;
                    }
                }
            }
        }

        scroll.end(ui);
        self.map_mut().ed.ui_elements.layers_scroll_region = scroll;

        if self.render_layers_state.operation == LayerOperation::None {
            use crate::history::*;
            let prev = self.render_layers_state.previous_operation;
            if prev == LayerOperation::GroupDrag {
                self.render_layers_state.previous_operation = LayerOperation::None;
                let action = ActionEditGroupProp::new(
                    self.map().selected_group,
                    GroupProp::Order,
                    self.render_layers_state.initial_group_index,
                    self.map().selected_group,
                );
                self.record_action(HistoryType::Editor, Box::new(action));
            } else if prev == LayerOperation::LayerDrag {
                let initial_group = self.render_layers_state.initial_group_index;
                if initial_group != self.map().selected_group {
                    let action = ActionEditLayersGroupAndOrder::new(
                        initial_group,
                        &self.render_layers_state.initial_layer_indices,
                        self.map().selected_group,
                        &self.map().selected_layers,
                    );
                    self.record_action(HistoryType::Editor, Box::new(action));
                } else {
                    let mut actions: Vec<ActionBox> = Vec::new();
                    let mut layer_indices = self.map().selected_layers.clone();
                    layer_indices.sort();
                    self.render_layers_state.initial_layer_indices.sort();
                    for (k, &layer_index) in layer_indices.iter().enumerate() {
                        actions.push(Box::new(ActionEditLayerProp::new(
                            self.map(),
                            self.map().selected_group,
                            layer_index,
                            LayerProp::Order,
                            self.render_layers_state.initial_layer_indices[k],
                            layer_index,
                        )));
                    }
                    self.record_action(
                        HistoryType::Editor,
                        Box::new(ActionBulk::new(actions, None, true)),
                    );
                }
                self.render_layers_state.previous_operation = LayerOperation::None;
            }
        }
    }

    /// The `MoveLayers` part of `RenderLayers`.
    fn move_selected_layers(&mut self, group_after: i32, layer_after: i32) {
        let m = self.map_mut();
        let new_group = m.groups[group_after as usize - 1].clone();
        let len = new_group.borrow().layers.len() as i32;
        if !(0 <= layer_after && layer_after <= len) {
            return;
        }
        let selected_group = m.groups[m.selected_group as usize].clone();
        let next_layer = if layer_after < len {
            Some(new_group.borrow().layers[layer_after as usize].clone())
        } else {
            None
        };

        m.selected_layers.sort_by(|a, b| b.cmp(a));
        let mut selected_layers = Vec::new();
        for &k in &m.selected_layers {
            selected_layers.insert(0, selected_group.borrow().layers[k as usize].clone());
        }
        for &k in &m.selected_layers {
            selected_group.borrow_mut().layers.remove(k as usize);
        }

        let insert_position = {
            let ng = new_group.borrow();
            match &next_layer {
                Some(n) => ng
                    .layers
                    .iter()
                    .position(|l| Rc::ptr_eq(l, n))
                    .unwrap_or(ng.layers.len()),
                None => ng.layers.len(),
            }
        };
        {
            let mut ng = new_group.borrow_mut();
            for (o, l) in selected_layers.into_iter().enumerate() {
                ng.layers.insert(insert_position + o, l);
            }
        }

        let num = m.selected_layers.len();
        m.selected_layers.clear();
        for i in 0..num {
            m.selected_layers.push((insert_position + i) as i32);
        }
        m.selected_group = group_after - 1;
        m.on_modify();
    }
}
