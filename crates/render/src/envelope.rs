//! Envelope point access and evaluation (`game/map/render_map.{h,cpp}`:
//! `IEnvelopePointAccess`, `CMapBasedEnvelopePointAccess`, `SolveBezier`,
//! `CRenderMap::RenderEvalEnvelope`) and the client's envelope evaluator
//! (`game/client/components/envelope_state.cpp`, `CEnvelopeState::EnvelopeEval`).

use std::cell::RefCell;

use renet_graphics::ColorRgba;
use renet_map::map::Map;
use renet_map::mapitems::*;
use renet_map::mapitems_ex::MAPITEMTYPE_ENVPOINTS_BEZIER;
use renet_map::math::{clamp_f32, fx2f};

use crate::interfaces::EnvelopeEval;

/// `pi` (a `float`).
const PI: f32 = std::f32::consts::PI;

/// `IEnvelopePointAccess`.
pub trait EnvelopePointAccess {
    /// `NumPoints`.
    fn num_points(&self) -> i32;
    /// `GetPoint`: `None` outside `0..num_points()` (a null pointer).
    fn point(&self, index: i32) -> Option<&EnvPoint>;
    /// `GetBezier`.
    fn bezier(&self, index: i32) -> Option<&EnvPointBezier>;

    /// `FindPointIndex`: binary search for the interval around `time`, -1 if none.
    fn find_point_index(&self, time: FixedTime) -> i32 {
        let mut low = 0;
        let mut high = self.num_points() - 2;
        while low <= high {
            let mid = low + (high - low) / 2;
            let (Some(p_mid), Some(p_next)) = (self.point(mid), self.point(mid + 1)) else {
                // null dereference in the original
                return -1;
            };
            if time >= p_mid.time && time < p_next.time {
                return mid;
            } else if time < p_mid.time {
                high = mid - 1;
            } else {
                low = mid + 1;
            }
        }
        -1
    }
}

/// Where the points of a map come from (the original's three pointers).
#[derive(Clone, Debug)]
enum Points {
    /// No `ENVPOINTS` item: every `GetPoint` is null.
    None,
    /// DDNet layout: plain points, optionally the bezier item of the same length.
    Plain {
        points: Vec<EnvPoint>,
        bezier: Option<Vec<EnvPointBezier>>,
    },
    /// Upstream Teeworlds layout (any envelope of version >= 3).
    Upstream(Vec<EnvPointBezierUpstream>),
}

/// `CMapBasedEnvelopePointAccess`: the envelopes and points of a map (copied
/// from the map items).
#[derive(Clone, Debug)]
pub struct MapEnvelopePointAccess {
    envelopes: Vec<MapItemEnvelope>,
    start_point: i32,
    num_points: i32,
    num_points_max: i32,
    points: Points,
}

fn item_pods<T: bytemuck::Pod>(map: &Map, index: i32, count: usize) -> Vec<T> {
    let bytes: &[u8] = bytemuck::cast_slice(map.item(index).data);
    let n = (bytes.len() / size_of::<T>()).min(count);
    bytemuck::pod_collect_to_vec(&bytes[..n * size_of::<T>()])
}

impl MapEnvelopePointAccess {
    /// `CMapBasedEnvelopePointAccess(IMap *)`.
    pub fn new(map: &Map) -> Self {
        let mut found_bezier_envelope = false;
        let (envelope_start, envelope_num) = map.get_type(MAPITEMTYPE_ENVELOPE);
        let mut envelopes = Vec::with_capacity(envelope_num.max(0) as usize);
        for envelope_index in 0..envelope_num {
            let envelope: MapItemEnvelope = map.item_as(envelope_start + envelope_index);
            if envelope.version >= ENVELOPE_VERSION_TEEWORLDS_BEZIER {
                found_bezier_envelope = true;
            }
            envelopes.push(envelope);
        }

        let (env_point_start, fake_env_point_num) = map.get_type(MAPITEMTYPE_ENVPOINTS);
        let (num_points_max, points) = if found_bezier_envelope {
            let max = map.item_size(env_point_start) / size_of::<EnvPointBezierUpstream>() as i32;
            let points = if fake_env_point_num > 0 {
                Points::Upstream(item_pods(map, env_point_start, max.max(0) as usize))
            } else {
                Points::None
            };
            (max, points)
        } else {
            let max = map.item_size(env_point_start) / size_of::<EnvPoint>() as i32;
            let (bezier_start, fake_bezier_num) = map.get_type(MAPITEMTYPE_ENVPOINTS_BEZIER);
            let num_bezier = map.item_size(bezier_start) / size_of::<EnvPointBezier>() as i32;
            let bezier = (fake_bezier_num > 0 && max == num_bezier)
                .then(|| item_pods(map, bezier_start, max.max(0) as usize));
            let points = if fake_env_point_num > 0 {
                Points::Plain {
                    points: item_pods(map, env_point_start, max.max(0) as usize),
                    bezier,
                }
            } else if bezier.is_some() {
                Points::Plain {
                    points: Vec::new(),
                    bezier,
                }
            } else {
                Points::None
            };
            (max, points)
        };

        let mut access = MapEnvelopePointAccess {
            envelopes,
            start_point: 0,
            num_points: 0,
            num_points_max,
            points,
        };
        access.set_points_range(0, num_points_max);
        access
    }

    /// `Envelopes`.
    pub fn envelopes(&self) -> &[MapItemEnvelope] {
        &self.envelopes
    }

    /// `SetPointsRange`.
    pub fn set_points_range(&mut self, start_point: i32, num_points: i32) {
        self.start_point = std_clamp(start_point, 0, self.num_points_max);
        self.num_points = std_clamp(num_points, 0, self.num_points_max - self.start_point);
    }

    /// `StartPoint`.
    pub fn start_point(&self) -> i32 {
        self.start_point
    }

    /// `NumPointsMax`.
    pub fn num_points_max(&self) -> i32 {
        self.num_points_max
    }
}

/// `std::clamp` for ints as libstdc++ evaluates it (no `lo <= hi` check).
fn std_clamp(v: i32, lo: i32, hi: i32) -> i32 {
    if v < lo {
        lo
    } else if hi < v {
        hi
    } else {
        v
    }
}

impl EnvelopePointAccess for MapEnvelopePointAccess {
    fn num_points(&self) -> i32 {
        self.num_points
    }

    fn point(&self, index: i32) -> Option<&EnvPoint> {
        if index < 0 || index >= self.num_points {
            return None;
        }
        let at = (index + self.start_point) as usize;
        match &self.points {
            Points::Plain { points, .. } if !points.is_empty() => points.get(at),
            Points::Upstream(points) => points.get(at).map(|p| &p.point),
            _ => None,
        }
    }

    fn bezier(&self, index: i32) -> Option<&EnvPointBezier> {
        if index < 0 || index >= self.num_points {
            return None;
        }
        let at = (index + self.start_point) as usize;
        match &self.points {
            Points::Plain {
                bezier: Some(bezier),
                ..
            } => bezier.get(at),
            Points::Upstream(points) => points.get(at).map(|p| &p.bezier),
            _ => None,
        }
    }
}

/// `SolveBezier`: the parameter `t` of the cubic bezier with control x
/// coordinates `p0..p3` at which it reaches `x`.
fn solve_bezier(x: f32, p0: f32, p1: f32, p2: f32, p3: f32) -> f32 {
    let (d0, d1, d2, d3) = (f64::from(p0), f64::from(p1), f64::from(p2), f64::from(p3));
    let x3 = f64::from(-p0) + 3.0 * d1 - 3.0 * d2 + d3;
    let x2 = 3.0 * d0 - 6.0 * d1 + 3.0 * d2;
    let x1 = -3.0 * d0 + 3.0 * d1;
    // `p0 - x` is a float subtraction
    let x0 = f64::from(p0 - x);

    if x3 == 0.0 && x2 == 0.0 {
        // linear: a * t + b = 0
        let a = x1;
        let b = x0;
        if a == 0.0 {
            return 0.0;
        }
        (-b / a) as f32
    } else if x3 == 0.0 {
        // quadratic: t * t + b * t + c = 0
        let b = x1 / x2;
        let c = x0 / x2;
        if c == 0.0 {
            return 0.0;
        }
        let d = b * b - 4.0 * c;
        let sqrt_d = d.sqrt();
        let t = (-b + sqrt_d) / 2.0;
        if (0.0..=1.0001).contains(&t) {
            return t as f32;
        }
        ((-b - sqrt_d) / 2.0) as f32
    } else {
        // cubic, Cardano's method on the depressed form
        let a = x2 / x3;
        let b = x1 / x3;
        let c = x0 / x3;
        let substitute = a / 3.0;
        let p = b / 3.0 - a * a / 9.0;
        let q = (2.0 * a * a * a / 27.0 - a * b / 3.0 + c) / 2.0;
        let d = q * q + p * p * p;

        if d > 0.0 {
            // only one real solution
            let s = d.sqrt();
            ((s - q).cbrt() - (s + q).cbrt() - substitute) as f32
        } else if d == 0.0 {
            // one single and one double solution, or a triple solution
            let s = (-q).cbrt();
            let t = 2.0 * s - substitute;
            if (0.0..=1.0001).contains(&t) {
                return t as f32;
            }
            (-s - substitute) as f32
        } else {
            // casus irreducibilis
            let pi = f64::from(PI);
            let phi = (-q / (-(p * p * p)).sqrt()).acos() / 3.0;
            let s = 2.0 * (-p).sqrt();
            let t1 = s * phi.cos() - substitute;
            if (0.0..=1.0001).contains(&t1) {
                return t1 as f32;
            }
            let t2 = -s * (phi + pi / 3.0).cos() - substitute;
            if (0.0..=1.0001).contains(&t2) {
                return t2 as f32;
            }
            (-s * (phi - pi / 3.0).cos() - substitute) as f32
        }
    }
}

/// `ColorRGBA::operator[]`.
pub(crate) fn channel_mut(c: &mut ColorRgba, index: usize) -> &mut f32 {
    match index {
        0 => &mut c.r,
        1 => &mut c.g,
        2 => &mut c.b,
        _ => &mut c.a,
    }
}

/// `mix` for floats.
fn mix(a: f32, b: f32, amount: f32) -> f32 {
    a + (b - a) * amount
}

/// `bezier` for floats (De Casteljau).
fn bezier(p0: f32, p1: f32, p2: f32, p3: f32, amount: f32) -> f32 {
    let c10 = mix(p0, p1, amount);
    let c11 = mix(p1, p2, amount);
    let c12 = mix(p2, p3, amount);
    let c20 = mix(c10, c11, amount);
    let c21 = mix(c11, c12, amount);
    mix(c20, c21, amount)
}

/// `CRenderMap::RenderEvalEnvelope`: evaluates the first `channels` channels
/// of the points at `time_nanos` (looping over the envelope's duration).
///
/// Where the original dereferences a null point (a map with envelope points
/// but no `ENVPOINTS` item) this returns leaving `result` as it is.
pub fn render_eval_envelope(
    points: &dyn EnvelopePointAccess,
    time_nanos: i64,
    result: &mut ColorRgba,
    channels: usize,
) {
    let num_points = points.num_points();
    if num_points == 0 {
        return;
    }

    if num_points == 1 {
        let Some(first) = points.point(0) else { return };
        for c in 0..channels {
            *channel_mut(result, c) = fx2f(first.values[c]);
        }
        return;
    }

    let Some(last) = points.point(num_points - 1) else {
        return;
    };
    let max_point_time = i64::from(last.time.get_internal()).wrapping_mul(1_000_000);
    let time_nanos = if max_point_time > 0 {
        time_nanos % max_point_time
    } else {
        0
    };

    let time_millis = time_nanos as f64 / 1_000_000.0;

    let found = points.find_point_index(FixedTime(time_millis as i32));
    if found == -1 {
        for c in 0..channels {
            *channel_mut(result, c) = fx2f(last.values[c]);
        }
        return;
    }

    let (Some(current), Some(next)) = (points.point(found), points.point(found + 1)) else {
        return;
    };

    let delta = next.time - current.time;
    if delta <= FixedTime(0) {
        for c in 0..channels {
            *channel_mut(result, c) = fx2f(current.values[c]);
        }
        return;
    }

    let mut a =
        (time_millis - f64::from(current.time.get_internal())) as f32 / delta.get_internal() as f32;

    match current.curvetype {
        CURVETYPE_STEP => a = 0.0,
        CURVETYPE_SLOW => a = a * a * a,
        CURVETYPE_FAST => {
            a = 1.0 - a;
            a = 1.0 - a * a * a;
        }
        CURVETYPE_SMOOTH => a = -2.0 * a * a * a + 3.0 * a * a,
        CURVETYPE_BEZIER => {
            if let (Some(current_bezier), Some(next_bezier)) =
                (points.bezier(found), points.bezier(found + 1))
            {
                for c in 0..channels {
                    // monotonic 2d cubic bezier curve
                    let p0 = (current.time.get_internal() as f32, fx2f(current.values[c]));
                    let p3 = (next.time.get_internal() as f32, fx2f(next.values[c]));
                    let out_tang = (
                        current_bezier.out_tangent_delta_x[c].get_internal() as f32,
                        fx2f(current_bezier.out_tangent_delta_y[c]),
                    );
                    let in_tang = (
                        next_bezier.in_tangent_delta_x[c].get_internal() as f32,
                        fx2f(next_bezier.in_tangent_delta_y[c]),
                    );
                    let mut p1 = (p0.0 + out_tang.0, p0.1 + out_tang.1);
                    let mut p2 = (p3.0 + in_tang.0, p3.1 + in_tang.1);

                    // validate the curve
                    p1.0 = clamp_f32(p1.0, p0.0, p3.0);
                    p2.0 = clamp_f32(p2.0, p0.0, p3.0);

                    // solve x(a) = time for a
                    a = clamp_f32(
                        solve_bezier(time_millis as f32, p0.0, p1.0, p2.0, p3.0),
                        0.0,
                        1.0,
                    );

                    // value = y(t)
                    *channel_mut(result, c) = bezier(p0.1, p1.1, p2.1, p3.1, a);
                }
                return;
            }
            // fall back to linear
        }
        _ => {}
    }

    for c in 0..channels {
        let v0 = fx2f(current.values[c]);
        let v1 = fx2f(next.values[c]);
        *channel_mut(result, c) = v0 + (v1 - v0) * a;
    }
}

/// `CEnvelopeState`: the client's envelope evaluator over the map's
/// envelopes at a cached time.
///
/// `CEnvelopeState::Update` derives the time from the game client's ticks or
/// the local clock; the caller does that and sets [`EnvelopeState::cached_time`].
#[derive(Debug)]
pub struct EnvelopeState {
    points: RefCell<MapEnvelopePointAccess>,
    /// `m_CachedTime` in nanoseconds.
    pub cached_time: i64,
}

impl EnvelopeState {
    /// `CEnvelopeState(IMap *, bool)`.
    pub fn new(map: &Map) -> Self {
        EnvelopeState {
            points: RefCell::new(MapEnvelopePointAccess::new(map)),
            cached_time: 0,
        }
    }
}

impl EnvelopeEval for EnvelopeState {
    fn envelope_eval(
        &self,
        time_offset_millis: i32,
        envelope_index: i32,
        result: &mut ColorRgba,
        channels: usize,
    ) {
        if envelope_index < 0 {
            return;
        }
        let mut points = self.points.borrow_mut();
        let Some(&envelope) = points.envelopes().get(envelope_index as usize) else {
            return;
        };
        if envelope.channels <= 0 {
            return;
        }
        let channels = channels
            .min(envelope.channels as usize)
            .min(ENVPOINT_MAX_CHANNELS);

        points.set_points_range(envelope.start_point, envelope.num_points);
        if points.num_points() == 0 {
            return;
        }

        let time = self
            .cached_time
            .wrapping_add(i64::from(time_offset_millis) * 1_000_000);
        render_eval_envelope(&*points, time, result, channels);
    }
}
