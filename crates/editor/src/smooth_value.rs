//! Port of `smooth_value.{h,cpp}` and `base/bezier.{h,cpp}`.

/// `CCubicBezier`.
#[derive(Clone, Copy, Debug, Default)]
pub struct CubicBezier {
    a: f32,
    b: f32,
    c: f32,
    d: f32,
}

impl CubicBezier {
    /// `With`.
    pub fn with(start: f32, start_derivative: f32, end_derivative: f32, end: f32) -> Self {
        CubicBezier {
            a: start,
            b: start + start_derivative / 3.0,
            c: end - end_derivative / 3.0,
            d: end,
        }
    }

    /// `Evaluate`.
    pub fn evaluate(&self, t: f32) -> f32 {
        (1.0 - t) * (1.0 - t) * (1.0 - t) * self.a
            + 3.0 * (1.0 - t) * (1.0 - t) * t * self.b
            + 3.0 * (1.0 - t) * t * t * self.c
            + t * t * t * self.d
    }

    /// `Derivative`.
    pub fn derivative(&self, t: f32) -> f32 {
        3.0 * (1.0 - t) * (1.0 - t) * (self.b - self.a)
            + 6.0 * (1.0 - t) * t * (self.c - self.b)
            + 3.0 * t * t * (self.d - self.c)
    }
}

/// `CSmoothValue`: a value that is changed smoothly over time. The global
/// time and `ed_smooth_zoom_time` are passed in.
#[derive(Clone, Copy, Debug, Default)]
pub struct SmoothValue {
    smoothing: bool,
    value: f32,
    value_smoothing: CubicBezier,
    value_smoothing_target: f32,
    value_smoothing_start: f32,
    value_smoothing_end: f32,
    min_value: f32,
    max_value: f32,
}

impl SmoothValue {
    pub fn new(initial: f32, min: f32, max: f32) -> Self {
        SmoothValue {
            smoothing: false,
            value: initial,
            min_value: min,
            max_value: max,
            ..Default::default()
        }
    }

    fn progress(&self, current_time: f32) -> f32 {
        (current_time - self.value_smoothing_start)
            / (self.value_smoothing_end - self.value_smoothing_start)
    }

    /// `SetValue`.
    pub fn set_value(&mut self, target: f32, now: f32, smooth_zoom_time_ms: i32) {
        let target = std_clamp(target, self.min_value, self.max_value);
        if self.value == target {
            return;
        }

        let mut current = self.value;
        let mut derivative = 0.0;
        if self.smoothing {
            current = self.value_smoothing.evaluate(self.progress(now));
            derivative = self.value_smoothing.derivative(self.progress(now));
        }

        self.value_smoothing_target = target;
        self.value_smoothing =
            CubicBezier::with(current, derivative, 0.0, self.value_smoothing_target);
        self.value_smoothing_start = now;
        self.value_smoothing_end = now + smooth_zoom_time_ms as f32 / 1000.0;

        self.smoothing = true;
    }

    /// `ScaleValue`.
    pub fn scale_value(&mut self, factor: f32, now: f32, smooth_zoom_time_ms: i32) {
        let current_target = if self.smoothing {
            self.value_smoothing_target
        } else {
            self.value
        };
        self.set_value(current_target * factor, now, smooth_zoom_time_ms);
    }

    /// `UpdateValue`.
    pub fn update_value(&mut self, time: f32) -> bool {
        if self.smoothing {
            let old_level = self.value;
            if time >= self.value_smoothing_end {
                self.value = self.value_smoothing_target;
                self.smoothing = false;
            } else {
                self.value = self.value_smoothing.evaluate(self.progress(time));
                if (old_level < self.value_smoothing_target
                    && self.value > self.value_smoothing_target)
                    || (old_level > self.value_smoothing_target
                        && self.value < self.value_smoothing_target)
                {
                    self.value = self.value_smoothing_target;
                    self.smoothing = false;
                }
            }
            // `std::clamp`
            self.value = std_clamp(self.value, self.min_value, self.max_value);
            return true;
        }
        false
    }

    /// `GetValue`.
    pub fn value(&self) -> f32 {
        self.value
    }

    /// `SetValueInstant`.
    pub fn set_value_instant(&mut self, target: f32) {
        self.smoothing = false;
        self.value = std_clamp(target, self.min_value, self.max_value);
    }

    /// `SetValueRange`.
    pub fn set_value_range(&mut self, min: f32, max: f32) {
        self.min_value = min;
        self.max_value = max;
    }

    pub fn min_value(&self) -> f32 {
        self.min_value
    }

    pub fn max_value(&self) -> f32 {
        self.max_value
    }
}

/// `std::clamp` (no `lo <= hi` check, like libstdc++).
pub fn std_clamp(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if hi < v {
        hi
    } else {
        v
    }
}
