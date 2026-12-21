//! `engine/client/graph.{h,cpp}`: `CGraph`, the debug graphs (FPS,
//! prediction margin, gametime margin).
//!
//! Entries live in the same recycling ring buffer as upstream
//! (`CDynamicRingBuffer` with `FLAG_RECYCLE`, one 32-byte `CEntry` per
//! item), so the number of entries kept before old ones are evicted is the
//! same. Drawing goes through [`GraphCanvas`].

use renet_console::ColorRGBA;
use renet_console::ringbuffer::{FLAG_RECYCLE, ITEM_SIZE, ItemId, RingBuffer};

/// `sizeof(CGraph::CEntry)` on LP64 (int64, float, ColorRGBA, bool, padding).
pub const ENTRY_SIZE: usize = 32;

/// `CGraph::CEntry`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GraphEntry {
    pub time: i64,
    pub value: f32,
    pub color: ColorRGBA,
    pub apply_color: bool,
}

/// The drawing calls `CGraph::Render` makes on `IGraphics`/`ITextRender`.
pub trait GraphCanvas {
    fn texture_clear(&mut self) {}
    fn quads_begin(&mut self) {}
    fn quads_end(&mut self) {}
    fn set_color(&mut self, _color: ColorRGBA) {}
    fn set_color2(&mut self, _top: ColorRGBA, _bottom: ColorRGBA) {}
    /// `QuadsDrawTL` with one `CQuadItem(x, y, w, h)`.
    fn quads_draw_tl(&mut self, _x: f32, _y: f32, _w: f32, _h: f32) {}
    fn lines_begin(&mut self) {}
    fn lines_end(&mut self) {}
    /// `LinesDraw` with `CLineItem(x0, y0, x1, y1)`s.
    fn lines_draw(&mut self, _lines: &[[f32; 4]]) {}
    fn lines_batch_begin(&mut self) {}
    fn lines_batch_end(&mut self) {}
    fn lines_batch_draw(&mut self, _line: [f32; 4]) {}
    /// `ITextRender::Text`.
    fn text(&mut self, _x: f32, _y: f32, _size: f32, _text: &str) {}
    /// `ITextRender::TextWidth`.
    fn text_width(&mut self, _size: f32, _text: &str) -> f32 {
        0.0
    }
}

/// `round_to_int` from `base/math.h`.
pub fn round_to_int(f: f32) -> i32 {
    fn round_truncate(f: f32) -> i32 {
        let imin = i32::MIN as f32;
        if f >= imin && f < -imin {
            f as i32
        } else {
            i32::MIN
        }
    }
    if f > 0.0 {
        round_truncate(f + 0.5)
    } else {
        round_truncate(f - 0.5)
    }
}

/// `CGraph`.
pub struct Graph {
    entries: RingBuffer<GraphEntry>,
    first_scaled: Option<ItemId>,
    rendered_total_time: i64,
    average: f32,
    min_axis: f32,
    max_axis: f32,
    min_value: f32,
    max_value: f32,
    min_range: f32,
    max_range: f32,
    precision: i32,
    summary_stats: bool,
}

impl std::fmt::Debug for Graph {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Graph")
            .field("average", &self.average)
            .field("min_axis", &self.min_axis)
            .field("max_axis", &self.max_axis)
            .finish_non_exhaustive()
    }
}

impl Graph {
    /// `CGraph(MaxEntries, Precision, SummaryStats)`. The C++ leaves the
    /// axis values uninitialised until `Init`; they start at 0 here.
    pub fn new(max_entries: usize, precision: i32, summary_stats: bool) -> Self {
        Graph {
            entries: RingBuffer::new(max_entries * (ENTRY_SIZE + 2 * ITEM_SIZE), FLAG_RECYCLE),
            first_scaled: None,
            rendered_total_time: 0,
            average: 0.0,
            min_axis: 0.0,
            max_axis: 0.0,
            min_value: 0.0,
            max_value: 0.0,
            min_range: 0.0,
            max_range: 0.0,
            precision,
            summary_stats,
        }
    }

    /// `Init(Min, Max)`.
    pub fn init(&mut self, min: f32, max: f32) {
        self.entries.clear();
        self.first_scaled = None;
        self.rendered_total_time = 0;
        self.average = 0.0;
        self.set_min(min);
        self.set_max(max);
    }

    /// `SetMin`.
    pub fn set_min(&mut self, min: f32) {
        self.min_range = min;
        self.min_value = min;
        self.min_axis = min;
    }

    /// `SetMax`.
    pub fn set_max(&mut self, max: f32) {
        self.max_range = max;
        self.max_value = max;
        self.max_axis = max;
    }

    fn entry(&self, id: ItemId) -> &GraphEntry {
        self.entries.get(id).expect("live graph entry")
    }

    /// `Scale(WantedTotalTime)`.
    pub fn scale(&mut self, wanted_total_time: i64) {
        // Scale X axis for wanted total time
        if let Some(first) = self.entries.first() {
            let last = self.entries.last().expect("non-empty");
            let end_time = self.entry(last).time;
            let mut scale_total_time = false;
            let mut first_scaled;

            if self.entry(first).time >= end_time.wrapping_sub(wanted_total_time) {
                first_scaled = first;
            } else {
                first_scaled = last;
                while let Some(prev) = self.entries.prev(first_scaled) {
                    if self.entry(prev).time < end_time.wrapping_sub(wanted_total_time) {
                        // Scale based on actual total time instead of based on
                        // wanted total time, to avoid flickering last segment
                        // due to rounding errors.
                        scale_total_time = true;
                        break;
                    }
                    first_scaled = prev;
                }
            }
            self.first_scaled = Some(first_scaled);

            self.rendered_total_time = if scale_total_time {
                end_time - self.entry(first_scaled).time
            } else {
                wanted_total_time
            };

            // Ensure that color is applied to first line segment
            self.entries
                .get_mut(first_scaled)
                .expect("live")
                .apply_color = true;
            if let Some(next) = self.entries.next(first_scaled) {
                self.entries.get_mut(next).expect("live").apply_color = true;
            }
        } else {
            self.first_scaled = None;
            self.rendered_total_time = 0;
        }

        // Scale Y axis
        self.average = 0.0;
        let mut num_values: usize = 0;
        self.min_axis = self.min_range;
        self.max_axis = self.max_range;
        self.min_value = f32::MAX;
        self.max_value = f32::MIN;
        let mut cur = self.first_scaled;
        while let Some(id) = cur {
            let value = self.entry(id).value;
            self.average += value;
            num_values += 1;

            if value > self.max_axis {
                self.max_axis = value;
            } else if value < self.min_axis {
                self.min_axis = value;
            }

            if value > self.max_value {
                self.max_value = value;
            }
            if value < self.min_value {
                self.min_value = value;
            }
            cur = self.entries.next(id);
        }
        if self.max_value < self.min_value {
            self.min_value = 0.0;
            self.max_value = 0.0;
        }
        if num_values != 0 {
            self.average /= num_values as f32;
        }
    }

    /// `InsertAt(Time, Value, Color)`; `Add` is this with `time_get()`.
    pub fn insert_at(&mut self, time: i64, value: f32, color: ColorRGBA) {
        let entry = GraphEntry {
            time,
            value,
            color,
            apply_color: false,
        };
        let Some(id) = self.entries.allocate(ENTRY_SIZE, entry) else {
            // Upstream dereferences the null pointer; an entry larger than the
            // whole buffer cannot happen with MaxEntries >= 1.
            panic!("graph entry does not fit into the ring buffer");
        };

        // Determine whether the line (pPrev, pEntry) has different
        // vertex colors than the line (pPrevPrev, pPrev).
        let apply = match self.entries.prev(id) {
            None => true,
            Some(prev) => match self.entries.prev(prev) {
                None => true,
                Some(prev_prev) => {
                    let p = self.entry(prev).color;
                    let pp = self.entry(prev_prev).color;
                    color != p || p != pp
                }
            },
        };
        self.entries
            .get_mut(id)
            .expect("just allocated")
            .apply_color = apply;
    }

    /// All live entries, oldest first (for inspection and tests).
    pub fn entries(&self) -> Vec<GraphEntry> {
        let mut out = Vec::new();
        let mut cur = self.entries.first();
        while let Some(id) = cur {
            out.push(*self.entry(id));
            cur = self.entries.next(id);
        }
        out
    }

    /// The entries from the first scaled one on (what `Render` draws).
    pub fn scaled_entries(&self) -> Vec<GraphEntry> {
        let mut out = Vec::new();
        let mut cur = self.first_scaled;
        while let Some(id) = cur {
            out.push(*self.entry(id));
            cur = self.entries.next(id);
        }
        out
    }

    /// `(m_RenderedTotalTime, m_Average, m_MinAxis, m_MaxAxis, m_MinValue, m_MaxValue)`.
    pub fn stats(&self) -> (i64, f32, f32, f32, f32, f32) {
        (
            self.rendered_total_time,
            self.average,
            self.min_axis,
            self.max_axis,
            self.min_value,
            self.max_value,
        )
    }

    fn render_data_lines(&self, canvas: &mut dyn GraphCanvas, x: f32, y: f32, w: f32, h: f32) {
        let Some(first) = self.first_scaled else {
            return;
        };
        canvas.lines_batch_begin();
        let start_time = self.entry(first).time;
        let pos = |e: &GraphEntry| {
            (
                round_to_int((e.time - start_time) as f32 * w / self.rendered_total_time as f32),
                round_to_int((e.value - self.min_axis) * h / (self.max_axis - self.min_axis)),
            )
        };
        let mut e0 = first;
        let (mut a0, mut v0) = pos(self.entry(first));
        while let Some(e1) = self.entries.next(e0) {
            let entry1 = self.entry(e1);
            let (a1, v1) = pos(entry1);
            if entry1.apply_color {
                canvas.lines_batch_end();
                canvas.lines_batch_begin();
                canvas.set_color2(self.entry(e0).color, entry1.color);
            }
            canvas.lines_batch_draw([
                x + a0 as f32,
                y + h - v0 as f32,
                x + a1 as f32,
                y + h - v1 as f32,
            ]);
            e0 = e1;
            a0 = a1;
            v0 = v1;
        }
        canvas.lines_batch_end();
    }

    /// `Render(pGraphics, pTextRender, x, y, w, h, pDescription)`.
    pub fn render(
        &self,
        canvas: &mut dyn GraphCanvas,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        description: &str,
    ) {
        const FONT_SIZE: f32 = 12.0;
        const SPACING: f32 = 2.0;
        let header_height = FONT_SIZE + 2.0 * SPACING;

        canvas.texture_clear();
        canvas.quads_begin();
        canvas.set_color(ColorRGBA::new(0.0, 0.0, 0.0, 0.7));
        canvas.quads_draw_tl(x, y, w, header_height);
        canvas.quads_draw_tl(x, y + h - header_height, w, header_height);
        canvas.set_color(ColorRGBA::new(0.0, 0.0, 0.0, 0.6));
        let (gx, gy, gw, gh) = (x, y + header_height, w, h - 2.0 * header_height);
        canvas.quads_draw_tl(gx, gy, gw, gh);
        canvas.quads_end();

        canvas.lines_begin();
        canvas.set_color(ColorRGBA::new(0.5, 0.5, 0.5, 0.75));
        canvas.lines_draw(&[
            [gx, gy + (gh * 3.0) / 4.0, gx + gw, gy + (gh * 3.0) / 4.0],
            [gx, gy + gh / 2.0, gx + gw, gy + gh / 2.0],
            [gx, gy + gh / 4.0, gx + gw, gy + gh / 4.0],
        ]);
        canvas.lines_end();

        self.render_data_lines(canvas, gx, gy + 1.0, gw, gh + 2.0);

        canvas.text(x + SPACING, y + SPACING, FONT_SIZE, description);
        let p = self.precision.max(0) as usize;
        let footer_y = y + h - header_height;
        if self.summary_stats {
            let text = format!(
                "Avg. {:.p$}   ↓ {:.p$}   ↑ {:.p$}",
                self.average, self.min_value, self.max_value
            );
            canvas.text(
                x + SPACING,
                footer_y + header_height - FONT_SIZE - SPACING,
                FONT_SIZE,
                &text,
            );
        }
        let text = format!("{:.p$}", self.max_axis);
        let tw = canvas.text_width(FONT_SIZE, &text);
        canvas.text(x + w - tw - SPACING, y + SPACING, FONT_SIZE, &text);
        let text = format!("{:.p$}", self.min_axis);
        let tw = canvas.text_width(FONT_SIZE, &text);
        canvas.text(
            x + w - tw - SPACING,
            footer_y + header_height - FONT_SIZE - SPACING,
            FONT_SIZE,
            &text,
        );
    }
}
