//! `game/map/envelope_extrema.{h,cpp}`: per position envelope, the range of
//! its x/y offsets and whether it rotates (used to clip quad layers).

use renet_map::map::Map;
use renet_map::mapitems::{CURVETYPE_BEZIER, MapItemEnvelope};

use crate::envelope::{EnvelopePointAccess, MapEnvelopePointAccess};

/// `CEnvelopeExtrema::CEnvelopeExtremaItem`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EnvelopeExtremaItem {
    pub available: bool,
    pub rotating: bool,
    /// Minimum x/y offset (22.10 fixed point).
    pub minima: [i32; 2],
    /// Maximum x/y offset (22.10 fixed point).
    pub maxima: [i32; 2],
}

/// `CEnvelopeExtrema`.
#[derive(Clone, Debug)]
pub struct EnvelopeExtrema {
    none: EnvelopeExtremaItem,
    invalid: EnvelopeExtremaItem,
    extrema: Vec<EnvelopeExtremaItem>,
}

impl EnvelopeExtrema {
    /// `CEnvelopeExtrema(IMap *)`: computes the extrema of every envelope.
    pub fn new(map: &Map) -> Self {
        let points = MapEnvelopePointAccess::new(map);
        let extrema = points
            .envelopes()
            .iter()
            .map(|envelope| calculate_envelope(&points, envelope))
            .collect();
        EnvelopeExtrema {
            none: EnvelopeExtremaItem {
                available: true,
                ..Default::default()
            },
            invalid: EnvelopeExtremaItem::default(),
            extrema,
        }
    }

    /// `GetExtrema`: index -1 (no envelope) has no movement, other invalid
    /// indices are not available.
    pub fn get(&self, envelope_index: i32) -> &EnvelopeExtremaItem {
        if envelope_index == -1 {
            &self.none
        } else if envelope_index < -1 || envelope_index >= self.extrema.len() as i32 {
            &self.invalid
        } else {
            &self.extrema[envelope_index as usize]
        }
    }
}

/// `CalculateEnvelope`.
fn calculate_envelope(
    points: &MapEnvelopePointAccess,
    envelope: &MapItemEnvelope,
) -> EnvelopeExtremaItem {
    let mut ext = EnvelopeExtremaItem {
        available: false,
        rotating: false,
        minima: [i32::MAX; 2],
        maxima: [i32::MIN; 2],
    };

    // only position envelopes
    if envelope.channels != 3 {
        return ext;
    }

    let end = envelope.start_point.wrapping_add(envelope.num_points);
    for point_id in envelope.start_point..end {
        let Some(point) = points.point(point_id) else {
            return ext;
        };

        if point.values[2] != 0 {
            ext.rotating = true;
        }

        for channel in 0..2 {
            let v = point.values[channel];
            ext.minima[channel] = v.min(ext.minima[channel]);
            ext.maxima[channel] = v.max(ext.maxima[channel]);

            // bezier curves can have offsets beyond the fixed points; the
            // tangent end points are a good enough estimate
            if point_id < end - 1 && point.curvetype == CURVETYPE_BEZIER {
                let Some(b) = points.bezier(point_id) else {
                    return ext;
                };
                let t = v.wrapping_add(b.out_tangent_delta_y[channel]);
                ext.minima[channel] = t.min(ext.minima[channel]);
                ext.maxima[channel] = t.max(ext.maxima[channel]);
            }

            if point_id > 0
                && points
                    .point(point_id - 1)
                    .is_some_and(|p| p.curvetype == CURVETYPE_BEZIER)
            {
                let Some(b) = points.bezier(point_id) else {
                    return ext;
                };
                let t = v.wrapping_add(b.in_tangent_delta_y[channel]);
                ext.minima[channel] = t.min(ext.minima[channel]);
                ext.maxima[channel] = t.max(ext.maxima[channel]);
            }
        }
    }

    ext.available = true;
    ext
}
