//! One edge prepared for the search of shared stretches.
use super::ancestry::{Point, ROUNDING, bounds, distance, dot, size, sub};
use crate::Edge;
use nurbs_core::curve::CurveSampler;

/// Places along an edge where a shared stretch is looked for.
const PLACES: usize = 7;
/// Half the length of a compared stretch, as a part of the edge.
const STRETCH: f64 = 0.01;

pub(super) struct Strand<'m> {
    curve: CurveSampler<'m>,
    span: [f64; 2],
    size: f64,
    /// Points along the curve that start the search, with their parameters.
    starts: Vec<(f64, Point)>,
    /// Longest step between neighbouring starts.
    step: f64,
}

impl<'m> Strand<'m> {
    pub(super) fn new(edge: &'m Edge, span: Option<[f64; 2]>) -> Option<Self> {
        if edge.degenerate {
            return None;
        }
        let curve = CurveSampler::new(&edge.curve).ok()?;
        let domain = curve.domain();
        let span = span.unwrap_or(domain);
        if !(span[0] >= domain[0] && span[0] < span[1] && span[1] <= domain[1]) {
            return None;
        }
        let spans = edge.curve.knots.windows(2).filter(|k| k[0] < k[1]).count();
        let count = if edge.curve.degree == 1 && spans == 1 {
            2
        } else {
            (4 * spans).clamp(16, 256)
        };
        let starts: Vec<(f64, Point)> = (0..=count)
            .map(|i| {
                let t = span[0] + (span[1] - span[0]) * (i as f64 / count as f64).min(1.);
                Some((t, curve.point3(t).ok()?))
            })
            .collect::<Option<_>>()?;
        let step = starts
            .windows(2)
            .map(|pair| distance(pair[0].1, pair[1].1))
            .fold(0., f64::max);
        Some(Self {
            curve,
            span,
            size: size(&bounds(edge.curve.control_points.iter())),
            starts,
            step,
        })
    }

    /// Whether the two edges share a stretch of one curve.
    pub(super) fn overlaps(&self, other: &Self) -> bool {
        let rounding = ROUNDING * self.size.min(other.size);
        self.runs_along(other, rounding) || other.runs_along(self, rounding)
    }

    fn runs_along(&self, other: &Self, rounding: f64) -> bool {
        let length = self.span[1] - self.span[0];
        (1..=PLACES).any(|place| {
            let middle = place as f64 / (PLACES + 1) as f64;
            let [before, here, after] = [middle - STRETCH, middle, middle + STRETCH]
                .map(|part| self.curve.point3(self.span[0] + part * length).ok());
            let (Some(before), Some(here), Some(after)) = (before, here, after) else {
                return false;
            };
            // A stretch this short cannot tell a curve from its tangent.
            let arm = distance(before, here).min(distance(after, here));
            arm * arm > 8. * self.size * rounding
                && other.find(here, rounding).is_some_and(|t| {
                    let margin = 1e-6 * (other.span[1] - other.span[0]);
                    t > other.span[0] + margin
                        && t < other.span[1] - margin
                        && other.refine(before, t, rounding).is_some()
                        && other.refine(after, t, rounding).is_some()
                })
        })
    }

    /// Parameter of a point of this edge.
    fn find(&self, point: Point, rounding: f64) -> Option<f64> {
        let (nearest, away) = self
            .starts
            .iter()
            .map(|(t, start)| (*t, distance(*start, point)))
            .min_by(|a, b| a.1.total_cmp(&b.1))?;
        (away <= self.step + rounding)
            .then(|| self.refine(point, nearest, rounding))
            .flatten()
    }

    fn refine(&self, point: Point, mut t: f64, rounding: f64) -> Option<f64> {
        for _ in 0..24 {
            let here = self.curve.evaluate(t).ok()?;
            let position: Point = std::array::from_fn(|axis| here.point[axis]);
            let missing = sub(point, position);
            if dot(missing, missing).sqrt() <= rounding {
                return Some(t);
            }
            let along = here.d1?;
            let along: Point = std::array::from_fn(|axis| along[axis]);
            let next = (t + dot(missing, along) / dot(along, along))
                .clamp(self.curve.domain()[0], self.curve.domain()[1]);
            if !(next.is_finite() && next != t) {
                return None;
            }
            t = next;
        }
        None
    }
}
