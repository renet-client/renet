//! Port of `mapitems/envelope.{h,cpp}`: `CEnvelope`.

use std::cell::RefCell;
use std::rc::Rc;

use renet_graphics::ColorRgba;
use renet_map::mapitems::{
    CURVETYPE_BEZIER, CURVETYPE_LINEAR, ENVPOINT_MAX_CHANNELS, EnvPoint, EnvPointBezier,
    EnvPointRuntime, FixedTime,
};
use renet_map::math::fx2f;
use renet_render::envelope::{EnvelopePointAccess, render_eval_envelope};

pub type EnvelopeRef = Rc<RefCell<Envelope>>;

/// `CEnvelope::EType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnvelopeType {
    Position,
    Color,
    Sound,
}

/// `CEnvelope`.
#[derive(Clone, Debug)]
pub struct Envelope {
    pub points: Vec<EnvPointRuntime>,
    /// `char m_aName[32]`.
    pub name: String,
    pub synchronized: bool,
    type_: EnvelopeType,
}

/// `CEnvelopePointAccess` over the points of an envelope.
pub struct EnvelopePoints<'a>(pub &'a [EnvPointRuntime]);

impl EnvelopePointAccess for EnvelopePoints<'_> {
    fn num_points(&self) -> i32 {
        self.0.len() as i32
    }
    fn point(&self, index: i32) -> Option<&EnvPoint> {
        if index < 0 {
            return None;
        }
        self.0.get(index as usize).map(|p| &p.point)
    }
    fn bezier(&self, index: i32) -> Option<&EnvPointBezier> {
        if index < 0 {
            return None;
        }
        self.0.get(index as usize).map(|p| &p.bezier)
    }
}

impl Envelope {
    /// `CEnvelope(EType)`.
    pub fn new(type_: EnvelopeType) -> Self {
        Envelope {
            points: Vec::new(),
            name: String::new(),
            synchronized: true,
            type_,
        }
    }

    /// `CEnvelope(int NumChannels)`.
    pub fn with_channels(num_channels: i32) -> Self {
        let type_ = match num_channels {
            1 => EnvelopeType::Sound,
            3 => EnvelopeType::Position,
            4 => EnvelopeType::Color,
            _ => panic!("invalid number of channels for envelope"),
        };
        Self::new(type_)
    }

    pub fn into_ref(self) -> EnvelopeRef {
        Rc::new(RefCell::new(self))
    }

    /// `Type`.
    pub fn type_(&self) -> EnvelopeType {
        self.type_
    }

    /// `Resort`: `std::sort` by time (`CEnvPoint::operator<`). Points with
    /// equal times keep their order here; `std::sort` only guarantees that
    /// for fewer than 17 points.
    pub fn resort(&mut self) {
        self.points.sort_by(|a, b| a.point.time.cmp(&b.point.time));
    }

    /// `GetValueRange`.
    pub fn get_value_range(&self, channel_mask: i32) -> (f32, f32) {
        if self.points.is_empty() || (channel_mask & ((1 << self.get_channels()) - 1)) == 0 {
            return (0.0, 1.0);
        }
        let mut top = f32::NEG_INFINITY;
        let mut bottom = f32::INFINITY;
        for (point_index, point) in self.points.iter().enumerate() {
            for c in 0..self.get_channels() as usize {
                if channel_mask & (1 << c) != 0 {
                    // value handle
                    let v = fx2f(point.point.values[c]);
                    top = top.max(v);
                    bottom = bottom.min(v);

                    if point_index < self.points.len() - 1
                        && point.point.curvetype == CURVETYPE_BEZIER
                    {
                        // out-tangent handle
                        let v = fx2f(point.point.values[c] + point.bezier.out_tangent_delta_y[c]);
                        top = top.max(v);
                        bottom = bottom.min(v);
                    }

                    if point_index > 0
                        && self.points[point_index - 1].point.curvetype == CURVETYPE_BEZIER
                    {
                        // in-tangent handle
                        let v = fx2f(point.point.values[c] + point.bezier.in_tangent_delta_y[c]);
                        top = top.max(v);
                        bottom = bottom.min(v);
                    }
                }
            }
        }
        (bottom, top)
    }

    /// `Eval`.
    pub fn eval(&self, time: f32, result: &mut ColorRgba, channels: usize) {
        let channels = channels
            .min(self.get_channels() as usize)
            .min(ENVPOINT_MAX_CHANNELS);
        let nanos = (time as f64 * 1_000_000_000.0) as i64;
        render_eval_envelope(&EnvelopePoints(&self.points), nanos, result, channels);
    }

    /// `AddPoint`.
    pub fn add_point(&mut self, time: FixedTime, values: [i32; ENVPOINT_MAX_CHANNELS]) {
        let mut point = EnvPointRuntime::default();
        point.point.time = time;
        point.point.curvetype = CURVETYPE_LINEAR;
        point.point.values = values;
        self.points.push(point);
        self.resort();
    }

    /// `EndTime`.
    pub fn end_time(&self) -> f32 {
        self.points
            .last()
            .map_or(0.0, |p| p.point.time.as_seconds())
    }

    /// `FindPointIndex`.
    pub fn find_point_index(&self, time: FixedTime) -> i32 {
        EnvelopePoints(&self.points).find_point_index(time)
    }

    /// `GetChannels`.
    pub fn get_channels(&self) -> i32 {
        match self.type_ {
            EnvelopeType::Position => 3,
            EnvelopeType::Color => 4,
            EnvelopeType::Sound => 1,
        }
    }
}
