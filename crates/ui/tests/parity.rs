//! Differential test of the UI: the original `CUi` (with `CLineInput`,
//! `CScrollRegion`, `CListBox`, the popups and `CTooltips`) over the original
//! `CTextRender` and `CGraphics_Threaded` with a recording backend
//! (`parity/shim.cpp`), against `renet_ui` over `renet_text` and
//! `renet_graphics` with the same recording backend in Rust.
//!
//! Both sides run the same mini-layout (every widget) for scripted and
//! random frames of input (mouse moves, clicks and drags with three buttons,
//! key presses with modifiers, text typing with multibyte characters, IME
//! composition, wheel, touch, clipboard, clock steps). Per frame the logs
//! hold every `Do*` return value, the layout rects, the line inputs'
//! contents, cursors and selections, the hot/active items, the popup
//! results, the fake input's side effects (text input start/stop,
//! clipboard writes, IME window position) and every serialized command
//! buffer (quads, colors, clip state, text). The logs must be
//! byte-identical.
//!
//! Run with `cargo test -p renet-ui --features parity`.
#![cfg(feature = "parity")]

#[path = "support/recorder.rs"]
mod recorder;

use std::cell::{Cell, RefCell};
use std::ffi::{CString, c_char};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use recorder::*;
use renet_graphics::backend::BackendCaps;
use renet_graphics::{ColorRgba, Corners, GfxConfig, Graphics, Storage, Vec2};
use renet_text::{
    TEXTALIGN_BL, TEXTALIGN_MC, TEXTALIGN_ML, TEXTALIGN_MR, TEXTALIGN_TL, TEXTALIGN_TR,
    TextColorSplit, TextRender,
};
use renet_ui::input::keys::*;
use renet_ui::input::{FLAG_PRESS, FLAG_RELEASE, FLAG_REPEAT, FLAG_TEXT};
use renet_ui::*;

unsafe extern "C" {
    fn cpp_ui_run(
        caps: *const i32,
        cfg: *const i32,
        font_dir: *const c_char,
        program: *const u8,
        size: usize,
        out: *mut *mut u8,
        out_size: *mut usize,
    );
    fn cpp_ui_free(p: *mut u8);
}

fn run_cpp(caps: &[i32; 9], cfg: &[i32; 2], program: &[u8]) -> Vec<u8> {
    // the shim keeps its log, clocks and backend knobs in globals
    static LOCK: Mutex<()> = Mutex::new(());
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let font_dir = CString::new(FONT_DIR).unwrap();
    let mut out = std::ptr::null_mut();
    let mut size = 0;
    // SAFETY: the shim reads the documented array lengths, the NUL
    // terminated font directory and the program bytes, and returns a
    // malloc'd buffer of `size` bytes that is copied before it is freed with
    // the shim's own free.
    unsafe {
        cpp_ui_run(
            caps.as_ptr(),
            cfg.as_ptr(),
            font_dir.as_ptr(),
            program.as_ptr(),
            program.len(),
            &mut out,
            &mut size,
        );
        let v = std::slice::from_raw_parts(out, size).to_vec();
        cpp_ui_free(out);
        v
    }
}

// ---------------------------------------------------------------------------
// op programs (see parity/tail.cpp.in)

#[derive(Clone, Debug)]
struct Op {
    op: u32,
    i: Vec<i32>,
    f: Vec<f32>,
    b: Vec<u8>,
}

fn op(op: u32, i: Vec<i32>, f: Vec<f32>) -> Op {
    Op {
        op,
        i,
        f,
        b: Vec::new(),
    }
}
fn op_b(op: u32, i: Vec<i32>, f: Vec<f32>, b: &str) -> Op {
    Op {
        op,
        i,
        f,
        b: b.as_bytes().to_vec(),
    }
}

fn encode(ops: &[Op]) -> Vec<u8> {
    let mut v = Vec::new();
    for o in ops {
        v.extend_from_slice(&o.op.to_le_bytes());
        v.extend_from_slice(&(o.i.len() as u32).to_le_bytes());
        v.extend_from_slice(&(o.f.len() as u32).to_le_bytes());
        v.extend_from_slice(&(o.b.len() as u32).to_le_bytes());
        for x in &o.i {
            v.extend_from_slice(&x.to_le_bytes());
        }
        for x in &o.f {
            v.extend_from_slice(&x.to_le_bytes());
        }
        v.extend_from_slice(&o.b);
    }
    v
}

fn split64(v: i64) -> [i32; 2] {
    [v as u64 as u32 as i32, ((v as u64) >> 32) as u32 as i32]
}

fn join64(i: &[i32]) -> i64 {
    (((i[1] as u32 as u64) << 32) | i[0] as u32 as u64) as i64
}

// ---------------------------------------------------------------------------
// logging

#[derive(Clone)]
struct Rec(Arc<Mutex<Log>>);

impl Rec {
    fn u32(&self, v: u32) {
        self.0.lock().unwrap().u32(v);
    }
    fn i32(&self, v: i32) {
        self.0.lock().unwrap().i32(v);
    }
    fn u64(&self, v: u64) {
        self.0.lock().unwrap().u64(v);
    }
    fn f32(&self, v: f32) {
        self.0.lock().unwrap().f32(v);
    }
    fn u8(&self, v: u8) {
        self.0.lock().unwrap().u8(v);
    }
    fn b(&self, v: bool) {
        self.u8(v as u8);
    }
    fn str(&self, s: &str) {
        self.0.lock().unwrap().str(s);
    }
    fn rect(&self, r: &UiRect) {
        self.f32(r.x);
        self.f32(r.y);
        self.f32(r.w);
        self.f32(r.h);
    }
    fn line_input(&self, i: &LineInput) {
        self.0.lock().unwrap().blob(&i.as_bytes());
        self.u64(i.len() as u64);
        self.u64(i.num_chars() as u64);
        self.u64(i.cursor_offset() as u64);
        self.u64(i.selection_start() as u64);
        self.u64(i.selection_end() as u64);
        self.f32(i.scroll_offset());
        self.f32(i.scroll_offset_change());
        self.f32(i.caret_position().x);
        self.f32(i.caret_position().y);
        self.b(i.is_active());
        let s = i.mouse_selection();
        self.b(s.selecting);
        self.f32(s.press_mouse.x);
        self.f32(s.release_mouse.x);
    }
}

// ---------------------------------------------------------------------------
// the fake input (as CFakeInput)

struct FakeInput {
    rec: Rec,
    keys: Vec<bool>,
    press: Vec<bool>,
    touch: Vec<TouchFingerState>,
    clipboard: String,
    composition: String,
    composition_cursor: i32,
    candidates: Vec<String>,
    candidate_selected: i32,
}

impl UiInput for FakeInput {
    fn key_is_pressed(&self, key: i32) -> bool {
        self.keys[key as usize]
    }
    fn key_press(&self, key: i32) -> bool {
        self.press[key as usize]
    }
    fn modifier_is_pressed(&self) -> bool {
        self.keys[KEY_LCTRL as usize]
            || self.keys[KEY_RCTRL as usize]
            || self.keys[KEY_LGUI as usize]
            || self.keys[KEY_RGUI as usize]
    }
    fn shift_is_pressed(&self) -> bool {
        self.keys[KEY_LSHIFT as usize] || self.keys[KEY_RSHIFT as usize]
    }
    fn alt_is_pressed(&self) -> bool {
        self.keys[KEY_LALT as usize] || self.keys[KEY_RALT as usize]
    }
    fn touch_finger_states(&self) -> Vec<TouchFingerState> {
        self.touch.clone()
    }
    fn clipboard_text(&mut self) -> String {
        self.rec.u32(0x5600_0000);
        self.clipboard.clone()
    }
    fn set_clipboard_text(&mut self, text: &str) {
        self.rec.u32(0x5300_0000);
        self.rec.str(text);
        self.clipboard = text.to_owned();
    }
    fn start_text_input(&mut self) {
        self.rec.u32(0x5100_0000);
    }
    fn stop_text_input(&mut self) {
        self.rec.u32(0x5200_0000);
    }
    fn ensure_screen_keyboard_shown(&mut self) {
        self.rec.u32(0x5400_0000);
    }
    fn composition(&self) -> &str {
        &self.composition
    }
    fn has_composition(&self) -> bool {
        !self.composition.is_empty()
    }
    fn composition_cursor(&self) -> i32 {
        self.composition_cursor
    }
    fn composition_length(&self) -> i32 {
        self.composition.len() as i32
    }
    fn candidate(&self, index: i32) -> &str {
        &self.candidates[index as usize]
    }
    fn candidate_count(&self) -> i32 {
        self.candidates.len() as i32
    }
    fn candidate_selected_index(&self) -> i32 {
        self.candidate_selected
    }
    fn set_composition_window_position(&mut self, x: f32, y: f32, h: f32) {
        self.rec.u32(0x5500_0000);
        self.rec.f32(x);
        self.rec.f32(y);
        self.rec.f32(h);
    }
}

// ---------------------------------------------------------------------------
// the mini-layout (as SLayout / RunFrame in the shim)

const NUM_BTN: usize = 12;
const NUM_LIST: usize = 30;
const NUM_REGION: usize = 20;
const NUM_HREGION: usize = 10;
const DROP_STRS: [&str; 5] = ["First", "Second", "Third ä", "Fourth", "Fifth"];

struct Layout {
    btn: Rc<Vec<ButtonContainer>>,
    el: [UiElement; 4],
    input1: LineInput,
    input2: LineInput,
    input3: LineInput,
    ids: [UiId; 16],
    list_ids: [UiId; NUM_LIST],
    region_btns: Vec<ButtonContainer>,
    custom_id: UiId,
    custom_popup: Rc<RefCell<dyn PopupMenu>>,
    toggle: i32,
    confirm_count: i32,
    opt1: i32,
    opt2: i32,
    opt3: i32,
    sv: f32,
    sh: f32,
    sc: f32,
    val1: i64,
    val2: i64,
    drop_sel: i32,
    drop_down: DropDownState,
    list_box: ListBox,
    list_sel: i32,
    region: ScrollRegion,
    hregion: ScrollRegion,
    scroll_here: bool,
    msg: Rc<RefCell<MessagePopupContext>>,
    msg2: Rc<RefCell<MessagePopupContext>>,
    confirm: Rc<RefCell<ConfirmPopupContext>>,
    picker: Rc<RefCell<ColorPickerPopupContext>>,
    sel: Rc<RefCell<SelectionPopupContext>>,
    seconds_text: CachedText,
    millis_text: CachedText,
    frame: i32,
    reg: Vec<UiId>,
}

impl Layout {
    fn new(ui: &mut Ui, rec: &Rec) -> Layout {
        let btn: Rc<Vec<ButtonContainer>> =
            Rc::new((0..NUM_BTN).map(|_| ButtonContainer::new()).collect());
        let msg2 = Rc::new(RefCell::new(MessagePopupContext::new()));
        let custom_popup: Rc<RefCell<dyn PopupMenu>> = {
            let btn = btn.clone();
            let msg2 = msg2.clone();
            let rec = rec.clone();
            Rc::new(RefCell::new(
                move |ui: &mut UiCtx<'_>, mut view: UiRect, active: bool| -> PopupResult {
                    rec.u32(0x7000_0000);
                    rec.rect(&view);
                    rec.b(active);
                    let (label, rest) = view.h_split_top(16.0);
                    view = rest;
                    ui.label(&label, "Custom popup", 10.0, TEXTALIGN_ML);
                    let (close, rest) = view.h_split_top(16.0);
                    view = rest.h_split_top(4.0).1;
                    let (nested, _) = view.h_split_top(16.0);
                    let close_res = ui.do_button_popup_menu(
                        &btn[10],
                        "Close all",
                        &close,
                        10.0,
                        TEXTALIGN_MC,
                        0.0,
                        false,
                        true,
                        None,
                    );
                    let nested_res = ui.do_button_popup_menu(
                        &btn[11],
                        "Nested",
                        &nested,
                        10.0,
                        TEXTALIGN_MC,
                        0.0,
                        false,
                        true,
                        None,
                    );
                    rec.i32(close_res);
                    rec.i32(nested_res);
                    if nested_res != 0 {
                        ui.show_popup_message(nested.x + nested.w, nested.y, &msg2);
                    }
                    if close_res != 0 {
                        return PopupResult::CloseCurrentAndDescendants;
                    }
                    PopupResult::KeepOpen
                },
            ))
        };
        let el = [
            ui.new_ui_element(0),
            ui.new_ui_element(0),
            ui.new_ui_element(0),
            ui.new_ui_element(2),
        ];
        let mut l = Layout {
            btn,
            el,
            input1: LineInput::with_size(64),
            input2: LineInput::new(32, 8),
            input3: LineInput::with_size(48),
            ids: std::array::from_fn(|_| UiId::new_unique()),
            list_ids: std::array::from_fn(|_| UiId::new_unique()),
            region_btns: (0..NUM_REGION).map(|_| ButtonContainer::new()).collect(),
            custom_id: UiId::new_unique(),
            custom_popup,
            toggle: 0,
            confirm_count: 0,
            opt1: 30,
            opt2: 0,
            opt3: 70,
            sv: 0.0,
            sh: 0.25,
            sc: 0.5,
            val1: 12,
            val2: 0x123456,
            drop_sel: 1,
            drop_down: DropDownState::new(),
            list_box: ListBox::new(),
            list_sel: 3,
            region: ScrollRegion::new(),
            hregion: ScrollRegion::new(),
            scroll_here: false,
            msg: Rc::new(RefCell::new(MessagePopupContext::new())),
            msg2,
            confirm: Rc::new(RefCell::new(ConfirmPopupContext::new())),
            picker: Rc::new(RefCell::new(ColorPickerPopupContext::new())),
            sel: Rc::new(RefCell::new(SelectionPopupContext::new())),
            seconds_text: CachedText::new(),
            millis_text: CachedText::new(),
            frame: 0,
            reg: Vec::new(),
        };
        l.input2.set_hidden(true);
        l.input1.set("Hello wörld");
        l.input3.set_empty_text(Some("type here"));
        {
            let rec = rec.clone();
            l.input3
                .set_clipboard_line_callback(Some(Box::new(move |line: &str| {
                    rec.u32(0x5B00_0000);
                    rec.str(line);
                })));
        }
        {
            let mut m = l.msg.borrow_mut();
            m.message = "Hello, this is a popup message that is long enough to wrap.".into();
            m.default_color();
        }
        {
            let mut m = l.msg2.borrow_mut();
            m.message = "Nested error".into();
            m.error_color();
        }
        {
            let mut p = l.picker.borrow_mut();
            p.hsva_color = color::ColorHsva::new(0.3, 0.6, 0.8, 1.0);
            p.rgba_color = color::hsv_to_rgb(p.hsva_color);
            p.hsla_color_value = color::hsv_to_hsl(p.hsva_color);
        }
        l.register_ids(ui);
        l
    }

    fn register_ids(&mut self, ui: &Ui) {
        let mut v = Vec::new();
        v.extend(self.btn.iter().map(|b| b.id()));
        for i in [&self.input1, &self.input2, &self.input3] {
            v.push(i.id());
            v.push(i.clear_button_id());
        }
        v.extend(self.ids);
        v.extend(self.list_ids);
        v.extend(self.region_btns.iter().map(|b| b.id()));
        v.push(self.custom_id);
        v.push(self.drop_down.selection_popup_context.borrow().id());
        v.push(self.drop_down.button_container.id());
        v.push(
            self.drop_down
                .selection_popup_context
                .borrow()
                .scroll_region
                .id(),
        );
        v.push(self.list_box.scroll_region().id());
        v.push(self.region.id());
        v.push(self.hregion.id());
        v.push(self.msg.borrow().id());
        v.push(self.msg2.borrow().id());
        {
            let c = self.confirm.borrow();
            v.push(c.id());
            v.push(c.cancel_button.id());
            v.push(c.confirm_button.id());
        }
        {
            let p = self.picker.borrow();
            v.push(p.id());
            let (hue, color, selectors) = p.item_ids();
            v.push(hue);
            v.push(color);
            v.extend(selectors);
            v.extend(p.mode_buttons.iter().map(|b| b.id()));
        }
        v.push(self.sel.borrow().id());
        v.push(self.sel.borrow().scroll_region.id());
        v.push(ui.value_selector_input().id());
        v.push(ui.value_selector_input().clear_button_id());
        v.push(ui.back_button_id());
        self.reg = v;
    }

    fn id_index(&self, id: Option<UiId>) -> i32 {
        match id {
            None => -2,
            Some(id) => self
                .reg
                .iter()
                .position(|x| *x == id)
                .map_or(-1, |p| p as i32),
        }
    }
}

fn next(row: &mut UiRect, w: f32, rec: &Rec) -> UiRect {
    let (b, rest) = row.v_split_left(w);
    *row = rest.v_split_left(5.0).1;
    rec.rect(&b);
    b
}

fn run_frame(l: &mut Layout, ctx: &mut UiCtx<'_>, rec: &Rec) {
    rec.u32(0xF000_0000);
    rec.i32(l.frame);

    ctx.update();
    rec.f32(ctx.mouse_pos().x);
    rec.f32(ctx.mouse_pos().y);
    rec.f32(ctx.mouse_delta().x);
    rec.f32(ctx.mouse_delta().y);
    for i in 0..3 {
        rec.i32(ctx.mouse_button(i) as i32);
        rec.i32(ctx.mouse_button_clicked(i) as i32);
    }
    rec.i32(l.id_index(ctx.hot_item()));
    rec.i32(l.id_index(ctx.active_item()));
    rec.i32(l.id_index(ctx.hot_scroll_region()));
    rec.b(ctx.touch_state().any_pressed);
    rec.b(ctx.touch_state().primary_pressed);
    rec.b(ctx.touch_state().secondary_pressed);

    ctx.start_check();
    ctx.map_screen();
    let screen = ctx.screen();
    rec.rect(&screen);
    let px = ctx.pixel_size();
    rec.f32(px);
    ctx.do_back_button();

    let mut view = screen.margin(10.0);

    // ---- row A: buttons ----
    let (mut row, rest) = view.h_split_top(20.0);
    view = rest.h_split_top(5.0).1;

    let b = next(&mut row, 100.0, rec);
    {
        let res = ctx.do_button_menu(
            &l.el[0],
            l.btn[0].id(),
            &mut || "Message".into(),
            &b,
            &MenuButtonProperties::default(),
        );
        rec.i32(res);
        if res != 0 {
            ctx.show_popup_message(b.x, b.y + b.h, &l.msg);
        }
    }
    let b = next(&mut row, 100.0, rec);
    {
        let text = format!("Confirm {}", l.confirm_count);
        let props = MenuButtonProperties {
            hint_requires_string_check: true,
            hint_can_change_position_or_size: true,
            flags: BUTTONFLAG_ALL,
            corners: Corners::T,
            font_factor: 0.2,
            color: ColorRgba::new(0.2, 0.6, 1.0, 0.5),
            ..MenuButtonProperties::default()
        };
        let res = ctx.do_button_menu(&l.el[1], l.btn[1].id(), &mut || text.clone(), &b, &props);
        rec.i32(res);
        if res != 0 {
            l.confirm_count += 1;
            {
                let mut c = l.confirm.borrow_mut();
                c.message = "Do you really want to confirm this rather long question?".into();
                c.yes_no_buttons(|s| s.to_owned());
            }
            ctx.show_popup_confirm(b.x, b.y + b.h, &l.confirm);
        }
    }
    let b = next(&mut row, 20.0, rec);
    {
        let res = ctx.do_button_font_icon(
            &l.btn[2],
            font_icon::CIRCLE_CHEVRON_DOWN,
            l.toggle,
            &b,
            BUTTONFLAG_ALL,
            Corners::ALL,
            true,
            None,
        );
        rec.i32(res);
        if res != 0 {
            l.toggle ^= 1;
        }
    }
    let b = next(&mut row, 80.0, rec);
    {
        let res = ctx.do_button_popup_menu(
            &l.btn[3],
            "Colors",
            &b,
            10.0,
            TEXTALIGN_ML,
            2.0,
            false,
            true,
            None,
        );
        rec.i32(res);
        if res != 0 {
            {
                let mut p = l.picker.borrow_mut();
                p.alpha = l.toggle != 0;
                if p.hsla_color.is_none() {
                    p.hsla_color = Some(0);
                }
            }
            ctx.show_popup_color_picker(b.x, b.y + b.h, &l.picker);
        }
    }
    let b = next(&mut row, 80.0, rec);
    {
        let res = ctx.do_button_popup_menu(
            &l.btn[4],
            "Select",
            &b,
            10.0,
            TEXTALIGN_MC,
            0.0,
            true,
            true,
            None,
        );
        rec.i32(res);
        if res != 0 {
            {
                let mut s = l.sel.borrow_mut();
                s.reset();
                s.message = "Pick one of the entries below".into();
                for i in 0..12 {
                    s.entries.push(format!("Entry {i}"));
                }
                s.width = 160.0;
            }
            ctx.show_popup_selection(b.x, b.y + b.h, &l.sel);
        }
    }
    let b = next(&mut row, 20.0, rec);
    let res = ctx.do_button_font_icon(
        &l.btn[5],
        font_icon::MAGNIFYING_GLASS,
        0,
        &b,
        BUTTONFLAG_LEFT,
        Corners::L,
        false,
        Some(ColorRgba::new(0.2, 0.4, 0.6, 0.8)),
    );
    rec.i32(res);
    let b = next(&mut row, 80.0, rec);
    {
        let res = ctx.do_button_popup_menu(
            &l.btn[6],
            "Custom",
            &b,
            10.0,
            TEXTALIGN_MC,
            0.0,
            false,
            true,
            None,
        );
        rec.i32(res);
        if res != 0 {
            ctx.do_popup_menu(
                l.custom_id,
                b.x,
                b.y + b.h,
                120.0,
                80.0,
                l.custom_popup.clone(),
                PopupMenuProperties::default(),
            );
        }
    }
    let b = next(&mut row, 80.0, rec);
    {
        let props = MenuButtonProperties {
            show_drop_down_icon: true,
            ..MenuButtonProperties::default()
        };
        let res = ctx.do_button_menu(&l.el[2], l.btn[7].id(), &mut || "Drop".into(), &b, &props);
        rec.i32(res);
    }
    let b = next(&mut row, 60.0, rec);
    {
        let res = ctx.do_button_logic(l.ids[0], 0, &b, BUTTONFLAG_LEFT);
        rec.i32(res);
        let mul = ctx.button_color_mul(l.ids[0]);
        b.draw(
            ctx.gfx,
            ColorRgba::new(1.0, 1.0, 1.0, 0.25 * mul),
            Corners::ALL,
            4.0,
        );
        ctx.label(&b, "Tip", 10.0, TEXTALIGN_MC);
        ctx.do_tooltip(
            l.ids[0],
            &b,
            "A tooltip that explains what this button does",
            150.0,
        );
    }
    let b = next(&mut row, 60.0, rec);
    {
        let res = ctx.do_button_logic(l.ids[1], 0, &b, BUTTONFLAG_LEFT);
        rec.i32(res);
        if res != 0 {
            let d = ctx.do_double_click_logic(l.ids[1]);
            rec.b(d);
        }
        b.draw(
            ctx.gfx,
            ColorRgba::new(0.0, 0.0, 0.0, 0.3),
            Corners::ALL,
            2.0,
        );
    }

    // ---- row B: edit boxes and drop down ----
    let (mut row, rest) = view.h_split_top(20.0);
    view = rest.h_split_top(5.0).1;
    let b = next(&mut row, 200.0, rec);
    {
        let splits = [TextColorSplit::new(
            1,
            3,
            ColorRgba::new(1.0, 0.3, 0.3, 1.0),
        )];
        let res = ctx.do_edit_box(&l.input1, &b, 12.0, Corners::ALL, &splits);
        rec.b(res);
        rec.line_input(&l.input1);
    }
    let b = next(&mut row, 150.0, rec);
    let res = ctx.do_clearable_edit_box(&l.input2, &b, 12.0, Corners::ALL, &[]);
    rec.b(res);
    rec.line_input(&l.input2);
    let b = next(&mut row, 200.0, rec);
    let res = ctx.do_edit_box_search(&l.input3, &b, 12.0, true);
    rec.b(res);
    rec.line_input(&l.input3);
    let b = next(&mut row, 150.0, rec);
    l.drop_sel = ctx.do_drop_down(&b, l.drop_sel, &DROP_STRS, &mut l.drop_down);
    rec.i32(l.drop_sel);

    // ---- row C: labels ----
    let (mut row, rest) = view.h_split_top(20.0);
    view = rest.h_split_top(5.0).1;
    let b = next(&mut row, 150.0, rec);
    {
        let props = LabelProperties {
            ellipsis_at_end: true,
            tooltip_id: Some(l.ids[2]),
            ..LabelProperties::default()
        };
        let r = ctx.do_label(
            &b,
            "Ellipsis label that is far too long to fit",
            12.0,
            TEXTALIGN_MC,
            &props,
        );
        rec.b(r.truncated);
        ctx.do_button_logic(l.ids[2], 0, &b, BUTTONFLAG_LEFT);
    }
    let b = next(&mut row, 150.0, rec);
    {
        let props = LabelProperties {
            stop_at_end: true,
            minimum_font_size: 8.0,
            ..LabelProperties::default()
        };
        let r = ctx.do_label(
            &b,
            "Stop at end label that is also too long",
            14.0,
            TEXTALIGN_MR,
            &props,
        );
        rec.b(r.truncated);
    }
    let b = next(&mut row, 150.0, rec);
    let r = ctx.label(&b, "Shrinking label text", 20.0, TEXTALIGN_BL);
    rec.b(r.truncated);
    let b = next(&mut row, 150.0, rec);
    {
        let text = format!("Streamed text number {}", l.frame / 7);
        let props = LabelProperties {
            max_width: 60.0,
            ellipsis_at_end: true,
            tooltip_id: Some(l.ids[3]),
            ..LabelProperties::default()
        };
        l.el[3].with_rect(0, |r| {
            ctx.do_label_streamed(r, &b, &text, 10.0, TEXTALIGN_MC, &props, None, None)
        });
        let t = l.el[3].with_rect(0, |r| r.cursor.truncated);
        rec.b(t);
        ctx.do_button_logic(l.ids[3], 0, &b, BUTTONFLAG_LEFT);
    }
    let b = next(&mut row, 150.0, rec);
    l.el[3].with_rect(1, |r| {
        ctx.do_label_streamed(
            r,
            &b,
            "Partial streamed text",
            10.0,
            TEXTALIGN_TR,
            &LabelProperties::default(),
            Some(7),
            None,
        )
    });

    // ---- row D ----
    let (mut row, rest) = view.h_split_top(100.0);
    view = rest.h_split_top(5.0).1;
    let b = next(&mut row, 120.0, rec);
    {
        let props = LabelProperties {
            max_width: 120.0,
            ..LabelProperties::default()
        };
        let r = ctx.do_label(
            &b,
            "Multi line text that is wrapped across several lines in the box",
            10.0,
            TEXTALIGN_TL,
            &props,
        );
        rec.b(r.truncated);
        let mut auto = b.h_split_top(50.0).1;
        let r = ctx.do_label_auto_line_size(
            "Auto line",
            10.0,
            TEXTALIGN_ML,
            &mut auto,
            20.0,
            &LabelProperties::default(),
        );
        rec.b(r.truncated);
        rec.rect(&auto);
    }
    let b = next(&mut row, 20.0, rec);
    l.sv = ctx.do_scrollbar_v(l.ids[4], &b, l.sv);
    rec.f32(l.sv);
    let b = next(&mut row, 300.0, rec);
    {
        let (r, col) = b.h_split_top(20.0);
        l.sh = ctx.do_scrollbar_h(l.ids[5], &r, l.sh, None);
        rec.f32(l.sh);
        let (r, col) = col.h_split_top(20.0);
        let inner = ColorRgba::new(0.2, 0.8, 0.3, 1.0);
        let r = r.v_margin(10.0).h_margin(5.0);
        l.sc = ctx.do_scrollbar_h(l.ids[6], &r, l.sc, Some(inner));
        rec.f32(l.sc);
        let (r, col) = col.h_split_top(20.0);
        let c = ctx.do_scrollbar_option(
            l.ids[7],
            &mut l.opt1,
            &r,
            "Linear",
            0,
            100,
            &LINEAR_SCROLLBAR_SCALE,
            0,
            "",
        );
        rec.b(c);
        rec.i32(l.opt1);
        let (r, col) = col.h_split_top(20.0);
        let c = ctx.do_scrollbar_option(
            l.ids[8],
            &mut l.opt2,
            &r,
            "Log",
            0,
            1000,
            &LOGARITHMIC_SCROLLBAR_SCALE,
            SCROLLBAR_OPTION_INFINITE,
            "ms",
        );
        rec.b(c);
        rec.i32(l.opt2);
        let c = ctx.do_scrollbar_option(
            l.ids[9],
            &mut l.opt3,
            &col,
            "Delayed",
            5,
            50,
            &LINEAR_SCROLLBAR_SCALE,
            SCROLLBAR_OPTION_MULTILINE
                | SCROLLBAR_OPTION_DELAYUPDATE
                | SCROLLBAR_OPTION_NOCLAMPVALUE,
            "",
        );
        rec.b(c);
        rec.i32(l.opt3);
    }
    let b = next(&mut row, 150.0, rec);
    {
        let (r, col) = b.h_split_top(20.0);
        let props = ValueSelectorProperties {
            step: 5,
            scale: 2.0,
            ..ValueSelectorProperties::default()
        };
        let res = ctx.do_value_selector_with_state(l.ids[10], &r, "Val", l.val1, -10, 1000, &props);
        l.val1 = res.value;
        rec.i32(res.state as i32);
        rec.u64(l.val1 as u64);
        let (r, col) = col.h_split_top(20.0);
        let hex = ValueSelectorProperties {
            is_hex: true,
            ..ValueSelectorProperties::default()
        };
        l.val2 = ctx.do_value_selector(l.ids[11], &r, "", l.val2, 0, 0xFF_FFFF, &hex);
        rec.u64(l.val2 as u64);
        let (r, col) = col.h_split_top(40.0);
        let (picked, p) = ctx.do_picker_logic(l.ids[12], &r);
        rec.i32(picked as i32);
        if picked != EditState::None {
            rec.f32(p.x);
            rec.f32(p.y);
        }
        r.draw4(
            ctx.gfx,
            ColorRgba::new(1.0, 0.0, 0.0, 1.0),
            ColorRgba::new(0.0, 1.0, 0.0, 1.0),
            ColorRgba::new(0.0, 0.0, 1.0, 1.0),
            ColorRgba::new(1.0, 1.0, 1.0, 1.0),
            Corners::ALL,
            4.0,
        );
        let (res, clicked, abrupted) = ctx.do_draggable_button_logic(l.ids[13], 0, &col);
        rec.i32(res);
        rec.b(clicked);
        rec.b(abrupted);
        col.draw_outline(ctx.gfx, ColorRgba::new(1.0, 1.0, 0.0, 1.0));
    }

    // ---- row E ----
    let (mut row, _rest) = view.h_split_top(210.0);
    let b = next(&mut row, 250.0, rec);
    {
        l.list_box.do_header(ctx, &b, "Items", 20.0, 2.0);
        l.list_box.do_start(
            ctx,
            15.0,
            NUM_LIST as i32,
            2,
            3,
            l.list_sel,
            None,
            true,
            Corners::ALL,
            false,
        );
        for i in 0..NUM_LIST {
            if i == 9 {
                let sub = l.list_box.do_subheader(ctx);
                rec.b(sub.visible);
                rec.rect(&sub.rect);
            }
            let item = l
                .list_box
                .do_next_item(ctx, l.list_ids[i], i as i32 == l.list_sel, 3.0);
            rec.b(item.visible);
            rec.b(item.selected);
            rec.rect(&item.rect);
            if item.visible {
                ctx.label(&item.rect, &format!("Item {i}"), 10.0, TEXTALIGN_ML);
            }
        }
        l.list_sel = l.list_box.do_end(ctx);
        rec.i32(l.list_sel);
        rec.b(l.list_box.was_item_selected());
        rec.b(l.list_box.was_item_activated());
        rec.b(l.list_box.scrollbar_shown());
    }
    let b = next(&mut row, 200.0, rec);
    {
        let mut content = b;
        let params = ScrollRegionParams {
            scroll_unit: 15.0,
            clip_bg_color: ColorRgba::new(0.0, 0.0, 0.0, 0.2),
            scrollbar_bg_color: ColorRgba::new(1.0, 1.0, 1.0, 0.1),
            ..ScrollRegionParams::default()
        };
        l.region.begin(ctx, &mut content, Some(&params));
        rec.rect(&content);
        for i in 0..NUM_REGION {
            let (slot, rest) = content.h_split_top(15.0);
            content = rest.h_split_top(2.0).1;
            let visible = l.region.add_rect(&slot, i == 12 && l.scroll_here);
            rec.b(visible);
            if visible {
                let res = ctx.do_button_popup_menu(
                    &l.region_btns[i],
                    &format!("Row {i}"),
                    &slot,
                    10.0,
                    TEXTALIGN_ML,
                    2.0,
                    false,
                    true,
                    None,
                );
                rec.i32(res);
                if res != 0 {
                    l.scroll_here = !l.scroll_here;
                }
            }
        }
        if l.frame % 11 == 5 {
            l.region.do_edge_scrolling(ctx);
        }
        l.region.end(ctx);
        rec.b(l.region.scrollbar_shown());
        rec.b(l.region.animating());
        rec.f32(l.region.scroll_pos());
    }
    let b = next(&mut row, 300.0, rec);
    {
        let (r, col) = b.h_split_top(40.0);
        let mut content = r;
        let params = ScrollRegionParams {
            scroll_horizontal: true,
            scrollbar_thickness: 10.0,
            scrollbar_no_outer_margin: true,
            scrollbar_margin: 2.0,
            force_show_scrollbar: true,
            ..ScrollRegionParams::default()
        };
        l.hregion.begin(ctx, &mut content, Some(&params));
        for i in 0..NUM_HREGION {
            let (cell, rest) = content.v_split_left(40.0);
            content = rest;
            let v = l.hregion.add_rect(&cell, false);
            rec.b(v);
            let cell = cell.margin(2.0);
            cell.draw(
                ctx.gfx,
                ColorRgba::new(0.5, 0.5, i as f32 / 10.0, 0.5),
                Corners::ALL,
                3.0,
            );
        }
        l.hregion.end(ctx);
        rec.f32(l.hregion.scroll_pos());
        let col = col.h_split_top(5.0).1;
        let (r, col) = col.h_split_top(12.0);
        ctx.render_progress_bar(r, (l.frame % 20) as f32 / 20.0);
        let col = col.h_split_top(5.0).1;
        let (r, col) = col.h_split_top(40.0);
        let mut spinner = ProgressSpinnerProperties::default();
        ctx.render_progress_spinner(Vec2::new(r.x + 20.0, r.y + 20.0), 15.0, &spinner);
        spinner.progress = (l.frame % 9) as f32 / 8.0;
        spinner.color = ColorRgba::new(0.2, 1.0, 0.2, 1.0);
        spinner.segments = 24;
        ctx.render_progress_spinner(Vec2::new(r.x + 70.0, r.y + 20.0), 15.0, &spinner);
        let col = col.h_split_top(5.0).1;
        let (r, col) = col.h_split_top(20.0);
        ctx.render_time(
            r,
            12.0,
            125 + l.frame,
            false,
            340 + l.frame * 7,
            l.frame % 2 != 0,
            &mut l.seconds_text,
            &mut l.millis_text,
            ColorRgba::new(1.0, 1.0, 0.5, 1.0),
        );
        let (r, col) = col.h_split_top(20.0);
        let white = ColorRgba::new(1.0, 1.0, 1.0, 1.0);
        ctx.render_time(
            r,
            12.0,
            3700,
            false,
            5,
            false,
            &mut l.seconds_text,
            &mut l.millis_text,
            white,
        );
        ctx.render_time(
            r,
            12.0,
            1,
            true,
            5,
            false,
            &mut l.seconds_text,
            &mut l.millis_text,
            white,
        );
        let (r, _col) = col.h_split_top(20.0);
        let (m1, m2) = r.v_split_mid(4.0);
        rec.rect(&m1);
        rec.rect(&m2);
        let (m1, m2) = r.h_split_mid(2.0);
        rec.rect(&m1);
        rec.rect(&m2);
        let (m1, m2) = r.h_split_bottom(5.0);
        rec.rect(&m1);
        rec.rect(&m2);
        rec.b(r.inside(ctx.mouse_pos()));
        rec.f32(r.center().x);
        rec.f32(r.center().y);
        rec.b(ctx.mouse_hovered(&r));
        rec.b(ctx.mouse_inside_clip());
    }

    ctx.render_popup_menus();
    rec.b(ctx.is_popup_open());
    rec.b(ctx.is_popup_hovered());
    let confirm_id = l.confirm.borrow().id();
    rec.b(ctx.is_popup_open_id(confirm_id));
    rec.i32(l.confirm.borrow().result as i32);
    rec.i32(l.sel.borrow().selection_index);
    rec.b(l.sel.borrow().selection.is_some());
    {
        let p = l.picker.borrow();
        rec.i32(p.state as i32);
        rec.i32(p.color_mode as i32);
        rec.f32(p.hsva_color.h);
        rec.f32(p.hsva_color.s);
        rec.f32(p.hsva_color.v);
        rec.f32(p.hsva_color.a);
        rec.f32(p.rgba_color.r);
        rec.f32(p.rgba_color.g);
        rec.f32(p.rgba_color.b);
        rec.f32(p.rgba_color.a);
        rec.u32(p.hsla_color.unwrap_or(0));
    }
    rec.line_input(ctx.value_selector_input());

    ctx.render_back_button();
    ctx.on_render_tooltip();
    LineInput::render_candidates(ctx.gfx, ctx.text, ctx.input);
    ctx.finish_check();
    ctx.clear_hotkeys();
    rec.i32(l.id_index(ctx.hot_item()));
    rec.i32(l.id_index(ctx.next_hot_item()));
    rec.i32(l.id_index(ctx.active_item()));
    rec.i32(l.id_index(ctx.last_active_item()));
    rec.i32(l.id_index(LineInput::active_input().map(|i| i.id())));
    let lock = ctx.check_mouse_lock();
    rec.b(lock);
    rec.b(ctx.mouse_slow());
    rec.i32(ctx.config.cl_back_button_x);
    rec.i32(ctx.config.cl_back_button_y);
    ctx.gfx.swap();
    l.frame += 1;
    ctx.set_mouse_slow(false);
}

#[derive(Clone, Copy)]
struct Config {
    caps: BackendCaps,
    canvas: (i32, i32),
    screen: (i32, i32),
}

const REAL_INDEX: &str = include_str!("../../../build/ddnet-resources/data/fonts/index.json");

fn run_rust(cfg: Config, ops: &[Op]) -> Vec<u8> {
    let log = Arc::new(Mutex::new(Log::default()));
    let rec = Rec(log.clone());
    let viewport = Arc::new(Mutex::new((0, 0)));
    let config = GfxConfig {
        gfx_quad_as_triangle: 0,
        gfx_screen_width: cfg.screen.0,
        gfx_screen_height: cfg.screen.1,
        gfx_fullscreen: 0,
        gfx_borderless: 0,
        gfx_vsync: 0,
        gfx_fsaa_samples: 0,
        gfx_gl_major: 3,
        gfx_gl_minor: 3,
        gfx_gl_patch: 0,
        gfx_screen: 0,
        gfx_screen_refresh_rate: 0,
        gfx_display_all_video_modes: 0,
        debug: 0,
    };
    let backend = Recorder {
        log: log.clone(),
        fake: Fake {
            caps: cfg.caps,
            canvas: cfg.canvas,
            cutout: (0, 0),
        },
        viewport,
    };
    let mut g = Graphics::new(config, Box::new(backend), None::<Box<dyn Storage>>);
    rec.u32(0xC000_0000);
    let r = g.init();
    rec.i32(r);
    rec.i32(g.screen_width());
    rec.i32(g.screen_height());

    let clock_ns = Rc::new(Cell::new(0i64));
    let time_get = Rc::new(Cell::new(0i64));
    let mut t = {
        let c = clock_ns.clone();
        TextRender::with_clock(&mut g, Box::new(move || c.get())).expect("FreeType")
    };
    {
        let storage = FontStorage {
            log: log.clone(),
            index: REAL_INDEX.as_bytes().to_vec(),
        };
        let ok = t.load_fonts(&storage);
        rec.u8(ok as u8);
    }

    let mut client = ClientTimes {
        global_time: 0.0,
        render_frame_time: 0.0001,
    };
    let mut input = FakeInput {
        rec: rec.clone(),
        keys: vec![false; KEY_LAST as usize],
        press: vec![false; KEY_LAST as usize],
        touch: Vec::new(),
        clipboard: String::new(),
        composition: String::new(),
        composition_cursor: 0,
        candidates: Vec::new(),
        candidate_selected: -1,
    };
    {
        let tg = time_get.clone();
        let mut ui = Ui::with_clock(Box::new(move || tg.get()), 1_000_000_000);
        ui.config = UiConfig {
            ui_mousesens: 200,
            ui_controller_sens: 100,
            ui_smooth_scroll_time: 500,
            cl_back_button: 0,
            cl_back_button_x: 5000,
            cl_back_button_y: 5000,
        };
        let mut l = Layout::new(&mut ui, &rec);
        let inputs = [l.input1.clone(), l.input2.clone(), l.input3.clone()];

        for o in ops {
            let (i, f) = (&o.i[..], &o.f[..]);
            let text = String::from_utf8(o.b.clone()).unwrap();
            rec.u32(0xE000_0000 | o.op);
            match o.op {
                1 => {
                    input.keys[i[0] as usize] = i[1] != 0;
                    if i[1] != 0 {
                        input.press[i[0] as usize] = true;
                    }
                }
                2 => ui
                    .ctx(&mut g, &mut t, &mut input, &client)
                    .on_cursor_move(f[0], f[1]),
                3 => {
                    let event = InputEvent {
                        flags: i[0],
                        key: i[1],
                        input_count: 0,
                        text: renet_ui::util::truncate_c(&text, 32).to_owned(),
                    };
                    let r = ui.ctx(&mut g, &mut t, &mut input, &client).on_input(&event);
                    rec.b(r);
                }
                4 => {
                    input.touch = f
                        .chunks_exact(4)
                        .map(|c| TouchFingerState {
                            position: Vec2::new(c[0], c[1]),
                            delta: Vec2::new(c[2], c[3]),
                        })
                        .collect();
                }
                5 => input.clipboard = text,
                6 => {
                    let mut parts = text.split('\n');
                    input.composition = parts.next().unwrap_or_default().to_owned();
                    input.candidates = parts.map(str::to_owned).collect();
                    input.composition_cursor = i[0];
                    input.candidate_selected = i[1];
                }
                7 => {
                    client.global_time = f[0];
                    client.render_frame_time = f[1];
                    time_get.set(join64(&i[0..2]));
                    clock_ns.set(join64(&i[2..4]));
                }
                8 => {
                    let mut ctx = ui.ctx(&mut g, &mut t, &mut input, &client);
                    run_frame(&mut l, &mut ctx, &rec);
                    input.press.fill(false);
                }
                9 => {
                    ui.config.cl_back_button = i[0];
                    ui.config.cl_back_button_x = i[1];
                    ui.config.cl_back_button_y = i[2];
                    ui.config.ui_mousesens = i[3];
                    ui.config.ui_smooth_scroll_time = i[4];
                }
                10 => ui.set_enabled(i[0] != 0),
                11 => ui
                    .ctx(&mut g, &mut t, &mut input, &client)
                    .on_window_resize(),
                12 => {
                    let (mut x, mut y) = (f[0], f[1]);
                    let ty = if i[0] == 1 {
                        CursorType::Mouse
                    } else {
                        CursorType::Joystick
                    };
                    ui.convert_mouse_move(&mut x, &mut y, ty);
                    rec.f32(x);
                    rec.f32(y);
                }
                13 => ui.set_mouse_slow(i[0] != 0),
                14 => {
                    let inp = &inputs[i[0] as usize];
                    match i[1] {
                        0 => inp.set(&text),
                        1 => inp.insert(&text, i[2] as usize),
                        2 => inp.append(&text),
                        3 => inp.set_range(&text, i[2] as usize, i[3] as usize),
                        4 => inp.clear(),
                        5 => inp.select_all(),
                        6 => inp.set_cursor_offset(i[2] as usize),
                        7 => {
                            rec.u64(inp.offset_from_actual_to_display(i[2] as usize) as u64);
                            rec.u64(inp.offset_from_display_to_actual(i[2] as usize) as u64);
                        }
                        8 if std::str::from_utf8(&inp.as_bytes()).is_ok() => {
                            rec.str(&inp.displayed_string())
                        }
                        _ => {}
                    }
                    rec.line_input(inp);
                }
                15 => {
                    let num = LineInputNumber::new();
                    match i[0] {
                        0 => num.set_integer(i[1], i[2], i[3]),
                        1 => num.set_integer64(join64(&i[1..3]), i[3], i[4]),
                        2 => num.set_float(f[0]),
                        3 => num.set(&text),
                        _ => {}
                    }
                    rec.str(&num.string());
                    rec.i32(num.integer(10));
                    rec.i32(num.integer(16));
                    rec.u64(num.integer64(10) as u64);
                    rec.u64(num.integer64(16) as u64);
                    rec.f32(num.float());
                }
                16 => {
                    let scale: &dyn ScrollbarScale = if i[0] != 0 {
                        &LOGARITHMIC_SCROLLBAR_SCALE
                    } else {
                        &LINEAR_SCROLLBAR_SCALE
                    };
                    rec.f32(scale.to_relative(i[1], i[2], i[3]));
                    rec.i32(scale.to_absolute(f[0], i[2], i[3]));
                }
                other => panic!("unknown op {other}"),
            }
        }
        if let Some(active) = LineInput::active_input() {
            active.deactivate(&mut input);
        }
        let mut ctx = ui.ctx(&mut g, &mut t, &mut input, &client);
        ctx.on_elements_reset();
        l.seconds_text.reset(ctx.gfx, ctx.text);
        l.millis_text.reset(ctx.gfx, ctx.text);
        drop(l);
    }
    t.shutdown(&mut g);
    drop(t);
    g.swap();
    rec.u32(0xD000_0000);
    g.shutdown();
    drop(g);
    drop(rec);
    drop(input);
    Arc::try_unwrap(log).ok().unwrap().into_inner().unwrap().0
}

fn run_both(cfg: Config, ops: &[Op]) -> (Vec<u8>, Vec<u8>) {
    let c = cfg.caps;
    let caps = [
        c.use_triangles_as_quad as i32,
        c.tile_buffering as i32,
        c.quad_buffering as i32,
        c.text_buffering as i32,
        c.quad_container_buffering as i32,
        c.uses_2d_texture_arrays as i32,
        c.texture_arrays_support as i32,
        cfg.canvas.0,
        cfg.canvas.1,
    ];
    // a fresh thread: the active line input and the IME window position are
    // thread-locals, like the original's statics in a fresh process
    let owned = ops.to_vec();
    let rust = std::thread::spawn(move || run_rust(cfg, &owned))
        .join()
        .expect("rust side panicked");
    let cpp = run_cpp(&caps, &[cfg.screen.0, cfg.screen.1], &encode(ops));
    (rust, cpp)
}

fn first_diff(a: &[u8], b: &[u8]) -> usize {
    a.iter()
        .zip(b)
        .position(|(x, y)| x != y)
        .unwrap_or(a.len().min(b.len()))
}

/// The frame that a log position falls into (the last `0xF0000000` marker
/// before it, followed by the frame number), for failure messages.
fn locate(log: &[u8], at: usize) -> i64 {
    let mut i = at.min(log.len().saturating_sub(8));
    loop {
        if u32::from_le_bytes(log[i..i + 4].try_into().unwrap()) == 0xF000_0000 {
            return i32::from_le_bytes(log[i + 4..i + 8].try_into().unwrap()) as i64;
        }
        if i == 0 {
            return -1;
        }
        i -= 1;
    }
}

/// Runs `ops` on both sides; returns the number of differing logs (0/1),
/// the number of frames and the log size.
fn compare(name: &str, cfg: Config, ops: &[Op]) -> (usize, usize, usize) {
    // UI_PARITY_FRAMES=n: only the ops up to the n-th frame (for bisecting)
    let limit = std::env::var("UI_PARITY_FRAMES")
        .ok()
        .and_then(|v| v.parse::<usize>().ok());
    let ops = match limit {
        Some(n) => {
            let mut seen = 0;
            let end = ops.iter().position(|o| {
                if o.op == 8 {
                    seen += 1;
                }
                seen > n
            });
            &ops[..end.unwrap_or(ops.len())]
        }
        None => ops,
    };
    let frames = ops.iter().filter(|o| o.op == 8).count();
    // UI_PARITY_TRACE=name:from:to prints the ops of those frames
    let trace = std::env::var("UI_PARITY_TRACE").ok();
    if let Some((_, range)) = trace
        .as_deref()
        .and_then(|v| v.split_once(':'))
        .filter(|(n, _)| *n == name)
    {
        let (from, to) = range.split_once(':').unwrap();
        let (from, to): (usize, usize) = (from.parse().unwrap(), to.parse().unwrap());
        let mut frame = 0;
        for o in ops {
            if (from..=to).contains(&frame) {
                eprintln!(
                    "frame {frame}: {} {:?} {:?} {:?}",
                    o.op,
                    o.i,
                    o.f,
                    String::from_utf8_lossy(&o.b)
                );
            }
            if o.op == 8 {
                frame += 1;
            }
        }
    }
    let (rust, cpp) = run_both(cfg, ops);
    if let Ok(dir) = std::env::var("UI_PARITY_DUMP") {
        std::fs::write(format!("{dir}/{}.rust", name.replace('/', "_")), &rust).unwrap();
        std::fs::write(format!("{dir}/{}.cpp", name.replace('/', "_")), &cpp).unwrap();
    }
    if rust != cpp {
        let at = first_diff(&rust, &cpp);
        let frame = locate(&cpp, at);
        eprintln!(
            "{name}: logs differ at byte {at} (in frame {frame}; rust {} bytes, cpp {} bytes)\n  rust: {:02x?}\n  cpp:  {:02x?}",
            rust.len(),
            cpp.len(),
            &rust[at.saturating_sub(24)..(at + 40).min(rust.len())],
            &cpp[at.saturating_sub(24)..(at + 40).min(cpp.len())]
        );
        return (1, frames, rust.len());
    }
    (0, frames, rust.len())
}

// ---------------------------------------------------------------------------
// program builder: tracks the mouse position like CUi::OnCursorMove

const W: f32 = 800.0;
const H: f32 = 600.0;

struct Script {
    ops: Vec<Op>,
    mouse: Vec2,
    keys: Vec<bool>,
    frame: i64,
    time_ns: i64,
    dt: f32,
}

impl Script {
    fn new() -> Self {
        let mut s = Script {
            ops: Vec::new(),
            mouse: Vec2::new(0.0, 0.0),
            keys: vec![false; KEY_LAST as usize],
            frame: 0,
            time_ns: 0,
            dt: 1.0 / 60.0,
        };
        s.ops.push(op(9, vec![0, 5000, 5000, 200, 500], vec![]));
        s
    }
    fn move_to(&mut self, x: f32, y: f32) {
        let dx = x - self.mouse.x;
        let dy = y - self.mouse.y;
        self.ops.push(op(2, vec![], vec![dx, dy]));
        self.mouse.x = (self.mouse.x + dx).clamp(0.0, W - 1.0);
        self.mouse.y = (self.mouse.y + dy).clamp(0.0, H - 1.0);
    }
    fn rel(&mut self, dx: f32, dy: f32) {
        self.move_to(self.mouse.x + dx, self.mouse.y + dy);
    }
    fn key(&mut self, key: i32, down: bool) {
        self.keys[key as usize] = down;
        self.ops.push(op(1, vec![key, down as i32], vec![]));
    }
    fn event(&mut self, flags: i32, key: i32, text: &str) {
        self.ops.push(op_b(3, vec![flags, key], vec![], text));
    }
    /// A key press with its state change and press/release events.
    fn tap(&mut self, key: i32) {
        self.key(key, true);
        self.event(FLAG_PRESS, key, "");
        self.key(key, false);
        self.event(FLAG_RELEASE, key, "");
    }
    fn text(&mut self, s: &str) {
        self.event(FLAG_TEXT, KEY_UNKNOWN, s);
    }
    fn frame(&mut self) {
        self.time_ns += (self.dt as f64 * 1e9) as i64;
        let t = split64(self.time_ns);
        let c = split64(self.time_ns + 7);
        self.ops.push(op(
            7,
            vec![t[0], t[1], c[0], c[1]],
            vec![self.time_ns as f32 / 1e9, self.dt],
        ));
        self.ops.push(op(8, vec![], vec![]));
        self.frame += 1;
    }
    fn frames(&mut self, n: usize) {
        for _ in 0..n {
            self.frame();
        }
    }
    fn mouse(&mut self, button: i32, down: bool) {
        self.key(KEY_MOUSE_1 + button, down);
        self.event(
            if down { FLAG_PRESS } else { FLAG_RELEASE },
            KEY_MOUSE_1 + button,
            "",
        );
    }
    /// Moves to (x, y), presses and releases a button over three frames.
    fn click(&mut self, x: f32, y: f32, button: i32) {
        self.move_to(x, y);
        self.frame();
        self.mouse(button, true);
        self.frame();
        self.mouse(button, false);
        self.frame();
    }
    fn drag(&mut self, from: (f32, f32), to: (f32, f32), steps: usize) {
        self.move_to(from.0, from.1);
        self.frame();
        self.mouse(0, true);
        self.frame();
        for s in 1..=steps {
            let k = s as f32 / steps as f32;
            self.move_to(from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k);
            self.frame();
        }
        self.mouse(0, false);
        self.frame();
    }
    fn wheel(&mut self, up: bool) {
        let k = if up {
            KEY_MOUSE_WHEEL_UP
        } else {
            KEY_MOUSE_WHEEL_DOWN
        };
        self.event(FLAG_PRESS, k, "");
        self.event(FLAG_RELEASE, k, "");
    }
    fn chord(&mut self, modifier: i32, key: i32) {
        self.key(modifier, true);
        self.tap(key);
        self.key(modifier, false);
    }
}

// widget positions of the layout (screen 800x600, margin 10)
const MSG_BTN: (f32, f32) = (60.0, 20.0);
const CONFIRM_BTN: (f32, f32) = (165.0, 20.0);
const TOGGLE_BTN: (f32, f32) = (230.0, 20.0);
const COLORS_BTN: (f32, f32) = (285.0, 20.0);
const SELECT_BTN: (f32, f32) = (370.0, 20.0);
const DISABLED_BTN: (f32, f32) = (425.0, 20.0);
const CUSTOM_BTN: (f32, f32) = (480.0, 20.0);
const DROP_BTN: (f32, f32) = (565.0, 20.0);
const TIP_BTN: (f32, f32) = (640.0, 20.0);
const DBL_BTN: (f32, f32) = (705.0, 20.0);
const EDIT1: (f32, f32) = (110.0, 45.0);
const EDIT2: (f32, f32) = (280.0, 45.0);
const EDIT2_CLEAR: (f32, f32) = (355.0, 45.0);
const EDIT3: (f32, f32) = (480.0, 45.0);
const DROPDOWN: (f32, f32) = (650.0, 45.0);
const LABEL1: (f32, f32) = (85.0, 70.0);
const LABEL4: (f32, f32) = (550.0, 70.0);
const SCROLL_V: (f32, f32) = (145.0, 100.0);
const SCROLL_H: (f32, f32) = (200.0, 95.0);
const SCROLL_C: (f32, f32) = (300.0, 115.0);
const OPT1: (f32, f32) = (400.0, 135.0);
const OPT2: (f32, f32) = (400.0, 155.0);
const OPT3: (f32, f32) = (380.0, 180.0);
const VAL1: (f32, f32) = (540.0, 95.0);
const VAL2: (f32, f32) = (540.0, 115.0);
const PICKER: (f32, f32) = (540.0, 145.0);
const DRAG: (f32, f32) = (540.0, 175.0);
const LIST: (f32, f32) = (130.0, 300.0);
const REGION: (f32, f32) = (360.0, 300.0);
const HREGION: (f32, f32) = (600.0, 210.0);

fn hotspots() -> Vec<(f32, f32)> {
    vec![
        MSG_BTN,
        CONFIRM_BTN,
        TOGGLE_BTN,
        COLORS_BTN,
        SELECT_BTN,
        DISABLED_BTN,
        CUSTOM_BTN,
        DROP_BTN,
        TIP_BTN,
        DBL_BTN,
        EDIT1,
        EDIT2,
        EDIT2_CLEAR,
        EDIT3,
        DROPDOWN,
        LABEL1,
        LABEL4,
        SCROLL_V,
        SCROLL_H,
        SCROLL_C,
        OPT1,
        OPT2,
        OPT3,
        VAL1,
        VAL2,
        PICKER,
        DRAG,
        LIST,
        REGION,
        HREGION,
        // popup areas (message, confirm buttons, color picker, selection, custom, drop-down)
        (60.0, 45.0),
        (140.0, 70.0),
        (200.0, 70.0),
        (300.0, 90.0),
        (400.0, 100.0),
        (300.0, 190.0),
        (360.0, 190.0),
        (300.0, 214.0),
        (330.0, 235.0),
        (400.0, 60.0),
        (400.0, 120.0),
        (480.0, 45.0),
        (480.0, 70.0),
        (650.0, 70.0),
        (650.0, 110.0),
        (780.0, 30.0),
        (40.0, 580.0),
    ]
}

/// A scripted pass over every widget.
fn scripted() -> Vec<Op> {
    let mut s = Script::new();
    s.frames(2);
    // message popup: open, enter closes it
    s.click(MSG_BTN.0, MSG_BTN.1, 0);
    s.frames(2);
    s.tap(KEY_RETURN);
    s.frames(2);
    // confirm popup: open and press its confirm button, then cancel another
    s.click(CONFIRM_BTN.0, CONFIRM_BTN.1, 0);
    s.frames(1);
    s.click(200.0, 72.0, 0);
    s.click(CONFIRM_BTN.0, CONFIRM_BTN.1, 2);
    s.click(140.0, 72.0, 0);
    s.click(CONFIRM_BTN.0, CONFIRM_BTN.1, 1);
    s.tap(KEY_ESCAPE);
    s.frames(2);
    // toggle button with all three buttons
    for b in 0..3 {
        s.click(TOGGLE_BTN.0, TOGGLE_BTN.1, b);
    }
    s.click(DISABLED_BTN.0, DISABLED_BTN.1, 0);
    // color picker: open, drag in the color area and the hue bar, modes,
    // value selectors (drag, double click and type, right click, escape)
    s.click(COLORS_BTN.0, COLORS_BTN.1, 0);
    s.drag((280.0, 80.0), (350.0, 150.0), 4);
    s.drag((400.0, 60.0), (400.0, 150.0), 3);
    s.drag((400.0, 36.0), (400.0, 176.0), 28);
    s.click(300.0, 236.0, 0);
    s.click(355.0, 236.0, 0);
    s.click(400.0, 236.0, 0);
    s.click(270.0, 190.0, 0);
    s.drag((270.0, 190.0), (300.0, 190.0), 3);
    s.key(KEY_LSHIFT, true);
    s.drag((320.0, 190.0), (360.0, 190.0), 3);
    s.key(KEY_LSHIFT, false);
    s.click(270.0, 190.0, 0);
    s.click(270.0, 190.0, 0);
    s.frames(1);
    s.text("1");
    s.text("2");
    s.tap(KEY_BACKSPACE);
    s.text("7");
    s.frame();
    s.tap(KEY_RETURN);
    s.frames(2);
    s.click(370.0, 190.0, 1);
    s.text("9");
    s.frame();
    s.tap(KEY_ESCAPE);
    s.frames(1);
    s.click(300.0, 213.0, 1);
    s.text("ff00ff");
    s.frame();
    s.click(700.0, 500.0, 0);
    s.frames(2);
    s.tap(KEY_ESCAPE);
    s.frames(2);
    // selection popup: open, scroll it, choose an entry
    s.click(SELECT_BTN.0, SELECT_BTN.1, 0);
    s.move_to(400.0, 100.0);
    s.frame();
    s.wheel(false);
    s.frames(10);
    s.click(400.0, 110.0, 0);
    s.frames(2);
    // custom popup with a nested message popup, then close all
    s.click(CUSTOM_BTN.0, CUSTOM_BTN.1, 0);
    s.click(480.0, 90.0, 0);
    s.frames(2);
    s.click(480.0, 70.0, 0);
    s.frames(1);
    // clicking outside a popup closes it
    s.click(CUSTOM_BTN.0, CUSTOM_BTN.1, 0);
    s.click(700.0, 500.0, 0);
    s.frames(1);
    // edit box 1: focus, type, move, select, clipboard, delete
    s.click(EDIT1.0, EDIT1.1, 0);
    s.frames(1);
    s.tap(KEY_END);
    for t in ["a", "b", "ä", "€", "😀", " ", "w", "o"] {
        s.text(t);
        s.frame();
    }
    s.tap(KEY_LEFT);
    s.tap(KEY_LEFT);
    s.key(KEY_LSHIFT, true);
    s.tap(KEY_LEFT);
    s.tap(KEY_LEFT);
    s.tap(KEY_RIGHT);
    s.key(KEY_LSHIFT, false);
    s.frame();
    s.chord(KEY_LCTRL, KEY_C);
    s.frame();
    s.chord(KEY_LCTRL, KEY_V);
    s.frame();
    s.key(KEY_LCTRL, true);
    s.tap(KEY_LEFT);
    s.tap(KEY_BACKSPACE);
    s.tap(KEY_RIGHT);
    s.tap(KEY_DELETE);
    s.key(KEY_LCTRL, false);
    s.frame();
    s.tap(KEY_HOME);
    s.key(KEY_LSHIFT, true);
    s.tap(KEY_END);
    s.key(KEY_LSHIFT, false);
    s.chord(KEY_LCTRL, KEY_X);
    s.frame();
    s.ops
        .push(op_b(5, vec![], vec![], "line one\r\nline two\nthird\ttab"));
    s.chord(KEY_LCTRL, KEY_V);
    s.frame();
    s.chord(KEY_LCTRL, KEY_A);
    s.tap(KEY_DELETE);
    s.text("a long text that will scroll the edit box to the right side");
    s.frames(3);
    s.tap(KEY_HOME);
    s.frames(3);
    s.tap(KEY_END);
    s.frames(3);
    // mouse selection inside the edit box
    s.drag((60.0, 45.0), (150.0, 45.0), 4);
    s.drag((150.0, 45.0), (20.0, 45.0), 3);
    // IME composition with candidates
    s.ops.push(op_b(
        6,
        vec![3, 1],
        vec![],
        "にほんご\n日本語\n二本語\n2本後",
    ));
    s.frames(2);
    s.ops.push(op_b(
        6,
        vec![6, 2],
        vec![],
        "にほんご\n日本語\n二本語\n2本後",
    ));
    s.frames(1);
    s.click(EDIT1.0 + 20.0, EDIT1.1, 0);
    s.ops.push(op_b(6, vec![0, -1], vec![], ""));
    s.text("日本語");
    s.frames(2);
    // edit box 2 (hidden, 8 characters): type, overflow, clear button
    s.click(EDIT2.0, EDIT2.1, 0);
    s.text("secret");
    s.frame();
    s.text("passwörd");
    s.frame();
    s.tap(KEY_LEFT);
    s.tap(KEY_BACKSPACE);
    s.frame();
    s.click(EDIT2_CLEAR.0, EDIT2_CLEAR.1, 0);
    s.frames(2);
    // search box: Ctrl+F, type, then click elsewhere
    s.move_to(700.0, 560.0);
    s.key(KEY_LCTRL, true);
    s.key(KEY_F, true);
    s.frame();
    s.key(KEY_F, false);
    s.key(KEY_LCTRL, false);
    s.frame();
    s.text("query");
    s.frames(2);
    s.ops.push(op_b(
        5,
        vec![],
        vec![],
        "first line\r\nsecond\tline\n\nlast",
    ));
    s.chord(KEY_LCTRL, KEY_V);
    s.frames(2);
    s.click(700.0, 560.0, 0);
    // drop down: open, pick the fourth entry
    s.click(DROPDOWN.0, DROPDOWN.1, 0);
    s.frames(1);
    s.click(650.0, 115.0, 0);
    s.click(DROPDOWN.0, DROPDOWN.1, 0);
    s.tap(KEY_ESCAPE);
    s.frames(1);
    // tooltips: hover the tip button and the truncated label for seconds
    s.move_to(TIP_BTN.0, TIP_BTN.1);
    s.dt = 0.1;
    s.frames(14);
    s.move_to(LABEL1.0, LABEL1.1);
    s.frames(14);
    s.move_to(LABEL4.0, LABEL4.1);
    s.frames(14);
    s.dt = 1.0 / 60.0;
    // scrollbars
    s.drag((SCROLL_V.0, 95.0), (SCROLL_V.0, 160.0), 4);
    s.click(SCROLL_V.0, 170.0, 0);
    s.drag((165.0, SCROLL_H.1), (400.0, SCROLL_H.1), 5);
    // the handle's hit area is wider than the handle (hovering it grows the handle)
    for x in 0..300 {
        s.move_to(160.0 + x as f32, SCROLL_H.1);
        s.frame();
    }
    for x in [360.0, 366.0, 380.0, 400.0, 418.0, 425.0] {
        s.click(x, SCROLL_H.1, 0);
    }
    s.click(440.0, SCROLL_H.1, 0);
    s.key(KEY_LSHIFT, true);
    s.drag((SCROLL_C.0, SCROLL_C.1), (380.0, SCROLL_C.1), 3);
    s.key(KEY_LSHIFT, false);
    s.drag((320.0, OPT1.1), (440.0, OPT1.1), 4);
    s.drag((320.0, OPT2.1), (459.0, OPT2.1), 4);
    s.drag((400.0, OPT2.1), (300.0, OPT2.1), 2);
    s.drag((320.0, 182.0), (459.0, 182.0), 4);
    s.drag((459.0, 182.0), (100.0, 182.0), 4);
    // value selectors: drag (mouse lock), double click to type, right click
    s.drag((VAL1.0, VAL1.1), (VAL1.0 + 40.0, VAL1.1), 5);
    s.key(KEY_LSHIFT, true);
    s.drag((VAL1.0, VAL1.1), (VAL1.0 - 40.0, VAL1.1), 5);
    s.key(KEY_LSHIFT, false);
    s.click(VAL1.0, VAL1.1, 0);
    s.click(VAL1.0, VAL1.1, 0);
    s.chord(KEY_LCTRL, KEY_A);
    s.text("-55");
    s.frame();
    s.tap(KEY_RETURN);
    s.frames(2);
    s.click(VAL2.0, VAL2.1, 1);
    s.text("abc");
    s.frame();
    s.click(700.0, 560.0, 1);
    s.frames(2);
    // picker logic and the draggable button (right click aborts)
    s.drag(
        (PICKER.0 - 50.0, PICKER.1 - 10.0),
        (PICKER.0 + 90.0, PICKER.1 + 30.0),
        4,
    );
    s.drag((DRAG.0, DRAG.1), (DRAG.0 + 30.0, DRAG.1 + 20.0), 2);
    s.move_to(DRAG.0, DRAG.1);
    s.frame();
    s.mouse(0, true);
    s.frame();
    s.mouse(1, true);
    s.frame();
    s.mouse(1, false);
    s.mouse(0, false);
    s.frame();
    s.click(DRAG.0, DRAG.1, 1);
    // double click
    s.click(DBL_BTN.0, DBL_BTN.1, 0);
    s.click(DBL_BTN.0, DBL_BTN.1, 0);
    // list box: click, double click, keys, wheel
    s.click(LIST.0 - 60.0, 260.0, 0);
    s.click(LIST.0 + 60.0, 275.0, 0);
    s.click(LIST.0 + 60.0, 275.0, 0);
    for k in [
        KEY_DOWN,
        KEY_DOWN,
        KEY_RIGHT,
        KEY_PAGEDOWN,
        KEY_UP,
        KEY_LEFT,
        KEY_PAGEUP,
        KEY_END,
        KEY_HOME,
        KEY_RETURN,
    ] {
        s.tap(k);
        s.frames(2);
    }
    s.move_to(LIST.0, LIST.1);
    s.frame();
    for _ in 0..4 {
        s.wheel(false);
        s.frames(5);
    }
    s.key(KEY_LALT, true);
    s.wheel(false);
    s.frames(8);
    s.key(KEY_LALT, false);
    s.drag((255.0, 250.0), (255.0, 380.0), 5);
    // scroll region: wheel, slider, scroll-here toggle rows
    s.move_to(REGION.0, REGION.1);
    s.frame();
    s.wheel(false);
    s.frames(6);
    s.wheel(false);
    s.wheel(false);
    s.frames(40);
    s.wheel(true);
    s.frames(4);
    s.drag((455.0, 230.0), (455.0, 390.0), 4);
    s.click(REGION.0, 210.0, 0);
    s.frames(30);
    s.click(REGION.0, 300.0, 0);
    s.frames(10);
    s.move_to(REGION.0, 198.0);
    s.frames(12);
    // horizontal region
    s.move_to(HREGION.0, HREGION.1);
    s.frame();
    s.wheel(false);
    s.frames(20);
    s.drag((480.0, 226.0), (700.0, 226.0), 3);
    // touch: one finger tap, hold for the secondary action, two-finger scroll
    s.ops.push(op(4, vec![], vec![0.1375, 0.0333, 0.0, 0.0]));
    s.frames(2);
    s.ops.push(op(4, vec![], vec![]));
    s.frames(2);
    s.ops.push(op(4, vec![], vec![0.45, 0.5, 0.0, 0.0]));
    s.dt = 0.2;
    s.frames(5);
    s.ops.push(op(4, vec![], vec![]));
    s.frames(3);
    s.dt = 1.0 / 60.0;
    for k in 0..6 {
        let y = 0.5 - k as f32 * 0.02;
        s.ops.push(op(
            4,
            vec![],
            vec![0.44, y, 0.0, -0.02, 0.47, y, 0.0, -0.02],
        ));
        s.frame();
    }
    s.ops.push(op(4, vec![], vec![]));
    s.frames(10);
    // back button: enable, click (dispatches nothing), drag it
    s.ops.push(op(9, vec![1, 5000, 5000, 200, 500], vec![]));
    s.frames(1);
    s.click(30.0, 30.0, 0);
    s.drag((30.0, 30.0), (300.0, 400.0), 4);
    s.click(DRAG.0, DRAG.1, 2);
    s.ops.push(op(9, vec![0, 5000, 5000, 150, 0], vec![]));
    s.frames(1);
    // mouse slow, convert mouse move, disable, window resize
    s.ops.push(op(12, vec![1], vec![10.0, -4.0]));
    s.ops.push(op(13, vec![1], vec![]));
    s.ops.push(op(12, vec![2], vec![10.0, -4.0]));
    s.ops.push(op(13, vec![0], vec![]));
    s.ops.push(op(10, vec![0], vec![]));
    s.click(MSG_BTN.0, MSG_BTN.1, 0);
    s.ops.push(op(10, vec![1], vec![]));
    s.frames(1);
    s.ops.push(op(11, vec![], vec![]));
    s.frames(2);
    s.ops
}

/// Line input and number operations outside the UI.
fn line_input_ops() -> Vec<Op> {
    let mut s = Script::new();
    let texts = [
        "",
        "abc",
        "äöü",
        "a b  c",
        "😀😀",
        "日本語テキスト",
        "x\u{7f}y",
        "spaces   here",
        "0123456789012345678901234567890123456789",
    ];
    for (n, t) in texts.iter().enumerate() {
        for inp in 0..3 {
            s.ops.push(op_b(14, vec![inp, 0], vec![], t));
            s.ops
                .push(op_b(14, vec![inp, 1, (n % 4) as i32], vec![], "ins"));
            s.ops.push(op_b(14, vec![inp, 2], vec![], "ä"));
            s.ops.push(op_b(14, vec![inp, 3, 1, 3], vec![], "R"));
            s.ops.push(op_b(14, vec![inp, 3, 5, 2], vec![], ""));
            s.ops.push(op_b(14, vec![inp, 6, 2], vec![], ""));
            s.ops.push(op_b(14, vec![inp, 7, 3], vec![], ""));
            s.ops.push(op_b(14, vec![inp, 8], vec![], ""));
            s.ops.push(op_b(14, vec![inp, 5], vec![], ""));
            s.ops.push(op_b(14, vec![inp, 6, 99], vec![], ""));
        }
        s.ops.push(op_b(14, vec![1, 4], vec![], ""));
    }
    for (a, b, c) in [
        (0, 10, 6),
        (-5, 16, 6),
        (255, 16, 2),
        (i32::MAX, 10, 0),
        (i32::MIN, 16, 8),
        (123, 16, 31),
    ] {
        s.ops.push(op(15, vec![0, a, b, c], vec![]));
    }
    for v in [0i64, -1, 1 << 40, i64::MIN, i64::MAX, 0xABCDEF] {
        let p = split64(v);
        s.ops.push(op(15, vec![1, p[0], p[1], 10, 6], vec![]));
        s.ops.push(op(15, vec![1, p[0], p[1], 16, 6], vec![]));
        s.ops.push(op(15, vec![1, p[0], p[1], 16, 40], vec![]));
    }
    for f in [0.0f32, 1.5, -2.25, 1e9, 1.0005, 123.4567] {
        s.ops.push(op(15, vec![2], vec![f]));
    }
    for t in [
        "42",
        " -17x",
        "0x1F",
        "ff",
        "zz",
        "1e3",
        "3.75",
        "-0.5e-1",
        "99999999999999999999",
        "",
        "  +8",
    ] {
        s.ops.push(op_b(15, vec![3], vec![], t));
    }
    for (log, v, min, max, rel) in [
        (0, 5, 0, 10, 0.5f32),
        (0, -3, -10, 10, 0.25),
        (0, 7, 7, 7, 0.0),
        (1, 0, 0, 1000, 0.5),
        (1, 500, 0, 1000, 0.9),
        (1, 100, 50, 5000, 0.1),
        (1, 1, 1, 100, 1.0),
        (0, 0, 0, 100, 1.3),
    ] {
        s.ops.push(op(16, vec![log, v, min, max], vec![rel]));
    }
    s.ops
}

/// Random frames: mouse moves biased to the widgets, clicks and drags with
/// three buttons, modifier keys, key presses and text, wheel, clock jumps.
fn random(seed: u64, frames: usize) -> Vec<Op> {
    let mut r = renet_rng(seed);
    let spots = hotspots();
    let mut s = Script::new();
    let texts = [
        "a", "Z", "ä", "€", "😀", " ", "7", "-", "日", "xyz", "0x", ".",
    ];
    let keys_pool = [
        KEY_BACKSPACE,
        KEY_DELETE,
        KEY_LEFT,
        KEY_RIGHT,
        KEY_HOME,
        KEY_END,
        KEY_RETURN,
        KEY_ESCAPE,
        KEY_TAB,
        KEY_UP,
        KEY_DOWN,
        KEY_PAGEUP,
        KEY_PAGEDOWN,
        KEY_A,
        KEY_C,
        KEY_V,
        KEY_X,
        KEY_F,
        KEY_KP_ENTER,
    ];
    let mods = [KEY_LSHIFT, KEY_LCTRL, KEY_LALT, KEY_RSHIFT];
    let clip = ["clip", "multi\nline\r\nclip", "ä😀", ""];
    for _ in 0..frames {
        match r.below(10) {
            0..=3 => {
                let (x, y) = spots[r.below(spots.len() as u64) as usize];
                let jx = r.below(21) as f32 - 10.0;
                let jy = r.below(9) as f32 - 4.0;
                s.move_to(x + jx, y + jy);
            }
            4 => {
                let dx = r.below(81) as f32 - 40.0;
                let dy = r.below(41) as f32 - 20.0;
                s.rel(dx, dy);
            }
            5 => s.move_to(r.below(800) as f32, r.below(600) as f32),
            _ => {}
        }
        if r.below(4) == 0 {
            let b = if r.below(6) == 0 {
                r.below(3) as i32
            } else {
                0
            };
            let down = !s.keys[(KEY_MOUSE_1 + b) as usize];
            s.mouse(b, down);
        }
        if r.below(12) == 0 {
            let m = mods[r.below(mods.len() as u64) as usize];
            let down = !s.keys[m as usize];
            s.key(m, down);
        }
        if r.below(6) == 0 {
            let k = keys_pool[r.below(keys_pool.len() as u64) as usize];
            s.key(k, true);
            s.event(FLAG_PRESS, k, "");
            if r.below(3) == 0 {
                s.event(FLAG_PRESS | FLAG_REPEAT, k, "");
            }
            s.key(k, false);
            s.event(FLAG_RELEASE, k, "");
        }
        if r.below(5) == 0 {
            let t = texts[r.below(texts.len() as u64) as usize];
            s.text(t);
        }
        if r.below(10) == 0 {
            s.wheel(r.below(2) == 0);
        }
        if r.below(40) == 0 {
            let c = clip[r.below(clip.len() as u64) as usize];
            s.ops.push(op_b(5, vec![], vec![], c));
        }
        if r.below(60) == 0 {
            if r.below(2) == 0 {
                s.ops.push(op_b(
                    6,
                    vec![r.below(4) as i32, r.below(3) as i32 - 1],
                    vec![],
                    "かな\n仮名\n可奈",
                ));
            } else {
                s.ops.push(op_b(6, vec![0, -1], vec![], ""));
            }
        }
        if r.below(80) == 0 {
            s.ops.push(op(11, vec![], vec![]));
        }
        s.dt = match r.below(20) {
            0 => 0.3,
            1 => 0.6,
            2 => 0.0001,
            _ => 1.0 / 60.0,
        };
        s.frame();
    }
    s.ops
}

struct Xorshift(u64);
impl Xorshift {
    fn below(&mut self, n: u64) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D) % n
    }
}
fn renet_rng(seed: u64) -> Xorshift {
    Xorshift(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
}

fn caps(quad_container: bool, text_buffering: bool, triangles: bool) -> BackendCaps {
    BackendCaps {
        use_triangles_as_quad: triangles,
        tile_buffering: true,
        quad_buffering: true,
        text_buffering,
        quad_container_buffering: quad_container,
        uses_2d_texture_arrays: false,
        texture_arrays_support: true,
    }
}

fn configs() -> Vec<Config> {
    vec![
        Config {
            caps: caps(true, true, false),
            canvas: (800, 600),
            screen: (800, 600),
        },
        Config {
            caps: caps(false, false, true),
            canvas: (800, 600),
            screen: (800, 600),
        },
    ]
}

#[test]
fn scripted_frames_match_cpp() {
    let ops = scripted();
    let mut diffs = 0;
    let mut frames = 0;
    for (n, cfg) in configs().into_iter().enumerate() {
        let (d, f, size) = compare(&format!("scripted/config{n}"), cfg, &ops);
        diffs += d;
        frames += f;
        eprintln!("scripted/config{n}: {f} frames, {size} log bytes, {d} differing");
    }
    eprintln!("scripted: {frames} frames compared, {diffs} differing runs");
    assert_eq!(diffs, 0);
}

#[test]
fn line_input_ops_match_cpp() {
    let ops = line_input_ops();
    let (d, _, size) = compare("line_input_ops", configs()[0], &ops);
    eprintln!(
        "line_input_ops: {} ops, {size} log bytes, {d} differing",
        ops.len()
    );
    assert_eq!(d, 0);
}

#[test]
fn random_frames_match_cpp() {
    let mut diffs = 0;
    let mut frames = 0;
    let mut runs = 0;
    for seed in 1..=16u64 {
        let ops = random(seed, 400);
        let cfg = configs()[(seed % 2) as usize];
        let (d, f, _) = compare(&format!("random/seed{seed}"), cfg, &ops);
        diffs += d;
        frames += f;
        runs += 1;
    }
    eprintln!("random: {runs} runs, {frames} frames compared, {diffs} differing runs");
    assert_eq!(diffs, 0);
}
