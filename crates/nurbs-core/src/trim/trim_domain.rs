//! Nonzero winding of general rational UV loops, with conservative rectangle
//! classification. A curve piece may be replaced by its endpoint chord only
//! when an outward convex enclosure excludes the query rectangle. This is a
//! homotopy proof of winding, not a tessellation tolerance test.
use crate::{
    Result, check,
    curve::Curve,
    curve_distance::{enclosure, restricted_controls},
    distance_bounds::{Interval, box_distance, midpoint as mid},
    numerics::progress::poll,
    resource,
};
use std::borrow::Cow;
mod trimmed_joins;
pub use trimmed_joins::{exact_trimmed_loop_joins,TrimmedLoopJoins};
pub mod curve_cover;
#[cfg(feature = "codec")]
mod serialization;

/// Exact endpoint closure of an authored UV loop. This does not prove that
/// the loop is simple, oriented correctly, or disjoint from other loops.
/// Clamped endpoints equal their authored controls even with rational weights.
/// None means an endpoint has no exact proof here. A periodic singleton
/// can close through the exact cyclic source identity.
pub fn exact_loop_joins(curves: &[Curve]) -> Result<Option<bool>> {
    check((1..=256).contains(&curves.len()), "Exact UV closure needs 1..256 curves")?;
    for c in curves {
        c.validate()?;
        check(
            c.control_points[0].len() == 2,
            "Exact UV closure needs 2D curves",
        )?;
    }
    if let [curve] = curves {
        if curve.periodic && crate::curve_partition_agreement::verify_periodic_source_closure(curve)? {
            return Ok(Some(true));
        }
    }
    let endpoint = |c: &Curve, end: bool| -> Option<[f64; 2]> {
        if c.periodic {
            return None;
        }
        let n = c.control_points.len();
        if end {
            c.knots[n..]
                .iter()
                .all(|k| *k == c.knots[n])
                .then(|| [c.control_points[n - 1][0], c.control_points[n - 1][1]])
        } else {
            c.knots[..=c.degree]
                .iter()
                .all(|k| *k == c.knots[c.degree])
                .then(|| [c.control_points[0][0], c.control_points[0][1]])
        }
    };
    let mut complete = true;
    for i in 0..curves.len() {
        match (
            endpoint(&curves[i], true),
            endpoint(&curves[(i + 1) % curves.len()], false),
        ) {
            (Some(a), Some(b)) if a != b => return Ok(Some(false)),
            (Some(_), Some(_)) => {}
            _ => complete = false,
        }
    }
    Ok(complete.then_some(true))
}

type Point = [f64; 2];
type Rectangle = [[f64; 2]; 2];
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Location {
    Inside,
    Outside,
    Unresolved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClassificationReason {
    Separated,
    WorkLimit,
    JoinBand,
    BoundaryBand,
    PrecisionLimit,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Classification {
    pub location: Location,
    pub winding: Option<i32>,
    pub reason: ClassificationReason,
    pub cells: usize,
    pub max_cells: usize,
    pub uncertain: Option<(usize, usize, [f64; 2])>,
    pub tolerance_uv: f64,
}

#[derive(Clone)]
struct Endpoint {
    point: Point,
    bounds: [Interval; 2],
}
/// What all pieces of one knot span share.
#[derive(Clone, Copy)]
struct Frame {
    /// The first control of the span, from which its numbers are counted.
    origin: Point,
    /// The box of its authored controls.
    limits: [Interval; 2],
    least_weight: f64,
}
/// A stretch of a curve within one knot span, in plain numbers with a bound of their errors.
#[derive(Clone)]
struct Piece {
    domain: [f64; 2],
    bounds: [Interval; 2],
    ends: [Endpoint; 2],
    frame: Frame,
    /// Its Bernstein controls `[w (x - x0), w (y - y0), w]`, the largest weight of the span being one.
    controls: Vec<[f64; 3]>,
    /// Of the first two numbers, and of the weight.
    error: [f64; 2],
}
/// The rectangle asked for with the band around it.
struct Query {
    bounds: [Interval; 2],
    point: Point,
    /// How far the band goes from the point.
    reach: Point,
}
fn hull(a: [Interval; 2], b: [Interval; 2]) -> [Interval; 2] {
    std::array::from_fn(|k| Interval {
        lo: a[k].lo.min(b[k].lo),
        hi: a[k].hi.max(b[k].hi),
    })
}
fn endpoint(curve: &Curve, span: usize, t: f64) -> Result<Endpoint> {
    let domain = curve.domain();
    // A clamped endpoint is exactly its authored Cartesian control, regardless
    // of weight. This avoids unnecessary interval width at large UV offsets.
    let exact = if t == domain[0] && curve.knots[..=curve.degree].iter().all(|&k| k == t) {
        Some(&curve.control_points[0])
    } else if t == domain[1]
        && curve.knots[curve.control_points.len()..]
            .iter()
            .all(|&k| k == t)
    {
        curve.control_points.last()
    } else {
        None
    };
    let point = if let Some(p) = exact {
        [p[0], p[1]]
    } else {
        let p = curve.evaluate(t)?.point;
        [p[0], p[1]]
    };
    let mut bounds = if exact.is_some() {
        point.map(Interval::point)
    } else {
        let p = enclosure(curve, span, Interval::point(t))?;
        [p[0], p[1]]
    };
    // The homotopy uses these reproducible binary64 endpoints. Include their
    // evaluator rounding in addition to the enclosure of the original curve.
    for k in 0..2 {
        bounds[k].lo = bounds[k].lo.min(point[k]);
        bounds[k].hi = bounds[k].hi.max(point[k]);
    }
    Ok(Endpoint { point, bounds })
}
impl Frame {
    /// The box of a control, whose numbers have such errors.
    fn place(&self, control: [f64; 3], error: [f64; 2]) -> Result<[Interval; 2]> {
        let around = |x: f64, error: f64| [(x - error).next_down(), (x + error).next_up()];
        let [low, high] = around(control[2], error[1]);
        let weight = Interval::new(low.max(self.least_weight), high.max(self.least_weight))?;
        let mut place = self.limits;
        for k in 0..2 {
            let [low, high] = around(control[k], error[0]);
            place[k] = Interval::new(low, high)?
                .div(weight)?
                .add(Interval::point(self.origin[k]))?
                .intersect(self.limits[k].lo, self.limits[k].hi)?;
        }
        Ok(place)
    }
}
impl Piece {
    /// The whole of a knot span.
    fn new(curve: &Curve, span: usize) -> Result<Self> {
        let domain = [curve.knots[span], curve.knots[span + 1]];
        let own = span - curve.degree..=span;
        let points = || curve.control_points[own.clone()].iter();
        let limits = [0, 1].map(|k| {
            Interval {
                lo: points().map(|p| p[k]).fold(f64::INFINITY, f64::min),
                hi: points().map(|p| p[k]).fold(f64::NEG_INFINITY, f64::max),
            }
        });
        let mut error = [0f64; 2];
        let mut controls = Vec::with_capacity(curve.degree + 1);
        for control in restricted_controls(curve, span, Interval::new(domain[0], domain[1])?)? {
            controls.push([0, 1, 2].map(|k| mid(control[k].lo, control[k].hi)));
            for k in 0..3 {
                error[k / 2] = error[k / 2].max((control[k].width() * 0.51).next_up());
            }
        }
        let weights = curve.weights[own.clone()].iter().copied();
        let least_weight = (weights.clone().fold(f64::INFINITY, f64::min) / weights.fold(0., f64::max)).next_down();
        let first = &curve.control_points[*own.start()];
        Self {
            domain,
            bounds: limits,
            ends: [endpoint(curve, span, domain[0])?, endpoint(curve, span, domain[1])?],
            frame: Frame { origin: [first[0], first[1]], limits, least_weight },
            controls,
            error,
        }
        .bounded()
    }
    fn bounded(mut self) -> Result<Self> {
        let mut bounds = hull(self.ends[0].bounds, self.ends[1].bounds);
        for control in &self.controls {
            bounds = hull(bounds, self.frame.place(*control, self.error)?);
        }
        self.bounds = bounds;
        Ok(self)
    }
    /// Both halves of a piece, or why halving it cannot tell it from the query.
    fn halves(&self, query: [Interval; 2], tolerance_uv: f64) -> Result<std::result::Result<[Self; 2], ClassificationReason>> {
        // If a known endpoint enclosure lies entirely in the query band,
        // subdivision cannot establish separation for this rectangle.
        let in_band = self.ends.iter().any(|end| {
            (0..2).all(|k| end.bounds[k].lo >= query[k].lo && end.bounds[k].hi <= query[k].hi)
        });
        if in_band || self.bounds.iter().all(|i| i.hi - i.lo <= tolerance_uv) {
            return Ok(Err(ClassificationReason::BoundaryBand));
        }
        let [start, end] = self.domain;
        let middle = mid(start, end);
        if middle <= start || middle >= end {
            return Ok(Err(ClassificationReason::PrecisionLimit));
        }
        let (mut first, mut second) = (self.controls.clone(), self.controls.clone());
        let degree = first.len() - 1;
        for k in 1..=degree {
            for i in 0..=degree - k {
                for c in 0..3 {
                    second[i][c] = 0.5 * (second[i][c] + second[i + 1][c]);
                }
            }
            first[k] = second[0];
        }
        // Each of those means rounds once.
        let rounding = degree as f64 * f64::EPSILON;
        let most = self.controls.iter().map(|p| p[0].abs().max(p[1].abs())).fold(0., f64::max);
        let error = [(self.error[0] + rounding * most).next_up(), (self.error[1] + rounding).next_up()];
        let bounds = self.frame.place(second[0], error)?;
        let point = [0, 1].map(|k| {
            let place = self.frame.origin[k] + second[0][k] / second[0][2];
            place.clamp(bounds[k].lo, bounds[k].hi)
        });
        let half = |domain, ends, controls| Self { domain, bounds, ends, frame: self.frame, controls, error }.bounded();
        let [low, high] = self.ends.clone();
        let center = Endpoint { point, bounds };
        Ok(Ok([
            half([start, middle], [low, center.clone()], first)?,
            half([middle, end], [center, high], second)?,
        ]))
    }
    /// How the chord turns around the point of the query if all of the piece passes beside its band: on one side of a
    /// line along an axis, or along the chord, which tells a slanted piece from a query within its box.
    fn passes(&self, query: &Query) -> Option<i32> {
        let [a, b] = [self.ends[0].point, self.ends[1].point];
        if separated(self.bounds, query.bounds) {
            return Some(chord_winding(a, b, self.bounds, query.point));
        }
        let origin = self.frame.origin;
        let from = [query.point[0] - origin[0], query.point[1] - origin[1]];
        let across = [a[1] - b[1], b[0] - a[0]];
        // On which side of the line through the query a place of these numbers lies, if beyond the band.
        let side = |p: [f64; 3], error: [f64; 2]| -> Option<bool> {
            let (mut offset, mut margin) = (0., 0.);
            for k in 0..2 {
                let shift = from[k] * p[2];
                offset += across[k] * (p[k] - shift);
                margin += across[k].abs()
                    * (error[0]
                        + from[k].abs() * error[1]
                        + (p[2] + error[1]) * query.reach[k]
                        + 4. * f64::EPSILON * (p[k].abs() + shift.abs()));
            }
            (offset.abs() > 1.001 * margin).then_some(offset > 0.)
        };
        let left = side([a[0] - origin[0], a[1] - origin[1], 1.], [0.; 2])?;
        let same = |found: Option<bool>| found == Some(left);
        if !same(side([b[0] - origin[0], b[1] - origin[1], 1.], [0.; 2])) || !self.controls.iter().all(|p| same(side(*p, self.error))) {
            return None;
        }
        // The chord meets the level of the point on the side where the piece lies.
        let beyond = left == (across[0] > 0.);
        Some(match (a[1] <= query.point[1], b[1] <= query.point[1]) {
            (true, false) if beyond => 1,
            (false, true) if beyond => -1,
            _ => 0,
        })
    }
}
/// A plate with twenty holes of twenty-four straight sides still fits.
const MAX_CURVES: usize = 1024;

struct PreparedCurve {
    pieces: Vec<Piece>,
    loop_index: usize,
    curve_index: usize,
}
struct Join {
    ends: [Endpoint; 2],
    parameter: f64,
    loop_index: usize,
    curve_index: usize,
}
/// Loops may have either orientation. Holes use winding opposite to the outer
/// boundary. This classifies a supplied path; it does not certify a simple or
/// manifold B-rep face. Small endpoint gaps have explicit bounded join regions.
pub struct TrimDomain {
    curves: Vec<PreparedCurve>,
    joins: Vec<Join>,
    tolerance_uv: f64,
}
impl TrimDomain {
    pub fn new(loops: &[Vec<Curve>], tolerance_uv: f64) -> Result<Self> {
        check(
            tolerance_uv.is_finite() && tolerance_uv > 0.,
            "Trim-domain UV tolerance must be positive and finite",
        )?;
        check(
            !loops.is_empty() && loops.iter().all(|l| !l.is_empty()),
            "Trim-domain loops must be nonempty",
        )?;
        let total_curves = loops.iter().map(Vec::len).sum::<usize>();
        if total_curves > MAX_CURVES {
            return Err(resource("Trim domain exceeds 1024 curves"));
        }
        let mut curves = Vec::with_capacity(total_curves);
        let mut joins = Vec::with_capacity(total_curves);
        let mut count = 0;
        for (li, contour) in loops.iter().enumerate() {
            let start = curves.len();
            for (ci, curve) in contour.iter().enumerate() {
                curve.validate()?;
                check(
                    curve.control_points[0].len() == 2,
                    "Trim-domain curves must have two coordinates",
                )?;
                let mut pieces =
                    Vec::with_capacity(curve.control_points.len().saturating_sub(curve.degree));
                for span in curve.degree..curve.control_points.len() {
                    if curve.knots[span] < curve.knots[span + 1] {
                        count += 1;
                        if count > 4096 {
                            return Err(resource("Trim domain exceeds 4096 knot spans"));
                        }
                        pieces.push(Piece::new(curve, span)?);
                    }
                }
                curves.push(PreparedCurve {
                    pieces,
                    loop_index: li,
                    curve_index: ci,
                });
            }
            let end = curves.len();
            for i in start..end {
                let next = if i + 1 == end { start } else { i + 1 };
                let last = &curves[i].pieces[curves[i].pieces.len() - 1];
                let a = last.ends[1].clone();
                let b = curves[next].pieces[0].ends[0].clone();
                let upper = box_distance(&a.bounds, &b.bounds)?.1;
                check(
                    upper <= tolerance_uv,
                    &format!(
                        "Trim-domain loop {} curve {} endpoint gap upper bound {upper} exceeds UV tolerance {tolerance_uv}",
                        li + 1,
                        i - start + 1
                    ),
                )?;
                joins.push(Join {
                    ends: [a, b],
                    parameter: last.domain[1],
                    loop_index: li,
                    curve_index: i - start,
                });
            }
        }
        Ok(Self {
            curves,
            joins,
            tolerance_uv,
        })
    }
    /// Axis-aligned authored trim spans suggest cuts on both sides of their
    /// tolerance band. These are search hints only; classification still proves
    /// admission or exclusion. General rational spans use normal subdivision.
    pub(crate) fn split_hint(&self, rectangle: Rectangle, axis: usize) -> Option<f64> {
        let [lo, hi] = rectangle[axis];
        let middle = mid(lo, hi);
        let mut best: Option<f64> = None;
        for source in &self.curves {
            for piece in &source.pieces {
                let Interval { lo: coordinate, hi: other } = piece.frame.limits[axis];
                if coordinate != other {
                    continue;
                }
                for t in [
                    (coordinate - 2. * self.tolerance_uv).next_down(),
                    (coordinate + 2. * self.tolerance_uv).next_up(),
                ] {
                    if t.is_finite()
                        && t > lo
                        && t < hi
                        && best.is_none_or(|b| (t - middle).abs() < (b - middle).abs())
                    {
                        best = Some(t);
                    }
                }
            }
        }
        best
    }
    /// Rectangle around every curve with the band beside it: beyond it the
    /// winding is zero, so all points there are outside.
    pub(crate) fn extent(&self) -> Rectangle {
        let ends = self.joins.iter().flat_map(|join| &join.ends).map(|end| end.bounds);
        let pieces = self.curves.iter().flat_map(|curve| &curve.pieces).map(|piece| piece.bounds);
        let around = pieces.chain(ends).reduce(hull);
        around.map_or([[f64::NEG_INFINITY, f64::INFINITY]; 2], |b| {
            b.map(|x| [(x.lo - 2. * self.tolerance_uv).next_down(), (x.hi + 2. * self.tolerance_uv).next_up()])
        })
    }
    /// Enclosure of the first actual boundary point of a prepared single loop.
    pub(crate) fn first_endpoint_box(&self) -> Rectangle {
        self.curves[0].pieces[0].ends[0].bounds.map(|p| [p.lo, p.hi])
    }

    /// A determinate result applies to every point of the rectangle. A band,
    /// precision or work stop never admits the rectangle as inside or outside.
    /// Classify a UV point using the same conservative tolerance band and
    /// winding proof as rectangle classification. Boundary bands are unresolved.
    pub fn classify_point(&self, point: [f64; 2], max_cells: usize) -> Result<Classification> {
        self.classify(point.map(|x| [x, x]), max_cells)
    }

    pub fn classify(&self, rectangle: Rectangle, max_cells: usize) -> Result<Classification> {
        check(
            rectangle
                .iter()
                .all(|d| d.iter().all(|x| x.is_finite()) && d[0] <= d[1]),
            "Trim-domain rectangle must be finite and ordered",
        )?;
        check(
            (1..=100_000).contains(&max_cells),
            "Trim-domain classification needs 1..100000 cells",
        )?;
        let point = rectangle.map(|[lo, hi]| mid(lo, hi));
        let mut band = [Interval::point(0.); 2];
        for k in 0..2 {
            band[k] = Interval::new(
                (rectangle[k][0] - self.tolerance_uv).next_down(),
                (rectangle[k][1] + self.tolerance_uv).next_up(),
            )?;
        }
        let reach = [0, 1].map(|k| (band[k].hi - point[k]).max(point[k] - band[k].lo).next_up());
        let query = Query { bounds: band, point, reach };
        let mut cells = 0;
        let mut winding = 0;
        let unresolved = |reason, cells, where_at| Classification {
            location: Location::Unresolved,
            winding: None,
            reason,
            cells,
            max_cells,
            uncertain: Some(where_at),
            tolerance_uv: self.tolerance_uv,
        };
        for join in &self.joins {
            let where_at = (join.loop_index, join.curve_index, [join.parameter; 2]);
            if cells == max_cells {
                return Ok(unresolved(ClassificationReason::WorkLimit, cells, where_at));
            }
            cells += 1;
            let bounds = hull(join.ends[0].bounds, join.ends[1].bounds);
            if !separated(bounds, query.bounds) {
                return Ok(unresolved(ClassificationReason::JoinBand, cells, where_at));
            }
            winding += chord_winding(join.ends[0].point, join.ends[1].point, bounds, point);
        }
        let mut stack = Vec::new();
        for source in &self.curves {
            for whole in &source.pieces {
                // Most pieces pass as a whole and are not copied.
                let mut piece = Cow::Borrowed(whole);
                loop {
                    poll("trim regions")?;
                    let where_at = (source.loop_index, source.curve_index, piece.domain);
                    if cells == max_cells {
                        return Ok(unresolved(ClassificationReason::WorkLimit, cells, where_at));
                    }
                    cells += 1;
                    if let Some(turns) = piece.passes(&query) {
                        winding += turns;
                    } else {
                        match piece.halves(query.bounds, self.tolerance_uv)? {
                            Ok([left, right]) => stack.extend([right, left]),
                            Err(reason) => return Ok(unresolved(reason, cells, where_at)),
                        }
                    }
                    let Some(next) = stack.pop() else { break };
                    piece = Cow::Owned(next);
                }
            }
        }
        Ok(Classification {
            location: if winding == 0 {
                Location::Outside
            } else {
                Location::Inside
            },
            winding: Some(winding),
            reason: ClassificationReason::Separated,
            cells,
            max_cells,
            uncertain: None,
            tolerance_uv: self.tolerance_uv,
        })
    }
}
fn separated(a: [Interval; 2], b: [Interval; 2]) -> bool {
    (0..2).any(|k| a[k].hi < b[k].lo || a[k].lo > b[k].hi)
}
/// A separated convex box that straddles the horizontal ray must lie wholly
/// left or right of it. No approximate root/intersection calculation is needed.
fn chord_winding(a: Point, b: Point, bounds: [Interval; 2], q: Point) -> i32 {
    if bounds[0].lo <= q[0] {
        return 0;
    }
    if a[1] <= q[1] && b[1] > q[1] {
        1
    } else if b[1] <= q[1] && a[1] > q[1] {
        -1
    } else {
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn polygon(points: &[[f64; 2]]) -> Curve {
        Curve::from_polyline(points.iter().map(|p| p.to_vec()).collect()).unwrap()
    }
    fn square(lo: f64, hi: f64) -> Curve {
        polygon(&[[lo, lo], [hi, lo], [hi, hi], [lo, hi], [lo, lo]])
    }
    fn at(domain: &TrimDomain, p: Point) -> Classification {
        domain.classify([[p[0]; 2], [p[1]; 2]], 10000).unwrap()
    }
    fn circle(r: f64) -> Curve {
        Curve {
            degree: 2,
            knots: vec![0., 0., 0., 0.25, 0.25, 0.5, 0.5, 0.75, 0.75, 1., 1., 1.],
            control_points: vec![
                [r, 0.],
                [r, r],
                [0., r],
                [-r, r],
                [-r, 0.],
                [-r, -r],
                [0., -r],
                [r, -r],
                [r, 0.],
            ]
            .into_iter()
            .map(|p| p.to_vec())
            .collect(),
            weights: vec![
                1.,
                std::f64::consts::FRAC_1_SQRT_2,
                1.,
                std::f64::consts::FRAC_1_SQRT_2,
                1.,
                std::f64::consts::FRAC_1_SQRT_2,
                1.,
                std::f64::consts::FRAC_1_SQRT_2,
                1.,
            ],
            periodic: false,
        }
    }
    #[test]
    fn exact_joins_distinguish_tiny_gaps_and_unclamped_endpoints() {
        let mut curves = vec![
            Curve::from_polyline(vec![vec![0., 0.], vec![1., 0.]]).unwrap(),
            Curve::from_polyline(vec![vec![1., 0.], vec![0., 1.]]).unwrap(),
            Curve::from_polyline(vec![vec![0., 1.], vec![0., 0.]]).unwrap(),
        ];
        curves[0].weights = vec![2., 3.];
        assert_eq!(exact_loop_joins(&curves).unwrap(), Some(true));
        curves[1].control_points[0][1] = 1e-12;
        assert!(TrimDomain::new(&[curves.clone()], 1e-6).is_ok());
        assert_eq!(exact_loop_joins(&curves).unwrap(), Some(false));
        curves[1].control_points[0][1] = 0.;
        curves[0].knots = vec![-1., 0., 1., 2.];
        assert_eq!(exact_loop_joins(&curves).unwrap(), None);
        assert!(exact_loop_joins(&[]).is_err());
    }
    #[test]
    fn square_regions_vertices_and_full_rectangles() {
        let d = TrimDomain::new(&[vec![square(0., 10.)]], 1e-7).unwrap();
        assert_eq!(at(&d, [5., 5.]).location, Location::Inside);
        assert_eq!(at(&d, [5., 5.]).winding, Some(1));
        assert_eq!(at(&d, [15., 5.]).location, Location::Outside);
        assert_eq!(at(&d, [-1., 0.]).location, Location::Outside);
        for p in [[0., 0.], [5., 0.], [10., 5.], [0., 5.]] {
            let r = at(&d, p);
            assert_eq!(r.location, Location::Unresolved, "{p:?}: {r:?}");
            assert!(r.winding.is_none());
            assert!(r.uncertain.is_some());
        }
        assert_eq!(
            d.classify([[1., 9.], [1., 9.]], 1000).unwrap().location,
            Location::Inside
        );
        assert_eq!(
            d.classify([[11., 12.], [1., 9.]], 1000).unwrap().location,
            Location::Outside
        );
        assert_eq!(
            d.classify([[9., 11.], [1., 9.]], 1000).unwrap().location,
            Location::Unresolved
        );
        assert_eq!(
            d.classify([[-1., 11.], [-1., 11.]], 1000).unwrap().location,
            Location::Unresolved
        );
    }
    #[test]
    fn rational_circle_hole_and_orientation() {
        let outer = circle(10.);
        let hole = circle(3.).reverse().unwrap();
        let d = TrimDomain::new(&[vec![outer.clone()], vec![hole]], 1e-6).unwrap();
        assert_eq!(at(&d, [0., 0.]).location, Location::Outside);
        assert_eq!(at(&d, [5., 0.]).location, Location::Inside);
        assert_eq!(at(&d, [11., 0.]).location, Location::Outside);
        assert_eq!(at(&d, [3., 0.]).location, Location::Unresolved);
        assert_eq!(
            d.classify([[2., 4.], [-0.1, 0.1]], 10000).unwrap().location,
            Location::Unresolved
        );
        let reversed = TrimDomain::new(&[vec![outer.reverse().unwrap()]], 1e-6).unwrap();
        assert_eq!(at(&reversed, [0., 0.]).winding, Some(-1));
    }
    #[test]
    fn general_weighted_cubic_loops_and_non_knot_boundary_point() {
        let lower = Curve {
            degree: 3,
            knots: vec![2., 2., 2., 2., 5., 5., 5., 5.],
            control_points: vec![vec![-2., 0.], vec![-1., -3.], vec![1., -1.], vec![2., 0.]],
            weights: vec![1., 0.6, 1.4, 1.],
            periodic: false,
        };
        let upper = Curve {
            control_points: vec![vec![2., 0.], vec![1., 3.], vec![-1., 2.], vec![-2., 0.]],
            weights: vec![1., 1.3, 0.7, 1.],
            ..lower.clone()
        };
        let d = TrimDomain::new(&[vec![lower.clone(), upper]], 1e-5).unwrap();
        assert_eq!(at(&d, [0., 0.]).location, Location::Inside);
        assert_eq!(at(&d, [0., 4.]).location, Location::Outside);
        assert_eq!(
            d.classify([[-0.1, 0.1], [-0.1, 0.1]], 10000)
                .unwrap()
                .location,
            Location::Inside
        );
        let p = lower.evaluate(3.137).unwrap().point;
        assert_eq!(at(&d, [p[0], p[1]]).location, Location::Unresolved);
    }
    #[test]
    fn periodic_curve_and_crossing_path_keep_winding_semantics() {
        let c = Curve {
            degree: 2,
            knots: vec![-2., -1., 0., 1., 2., 3., 4., 5., 6.],
            control_points: vec![
                vec![0., 0.],
                vec![1., 0.],
                vec![1., 1.],
                vec![0., 1.],
                vec![0., 0.],
                vec![1., 0.],
            ],
            weights: vec![1.; 6],
            periodic: true,
        };
        let d = TrimDomain::new(&[vec![c]], 1e-6).unwrap();
        assert_eq!(at(&d, [0.5, 0.5]).location, Location::Inside);
        assert_eq!(at(&d, [2., 2.]).location, Location::Outside);
        let d = TrimDomain::new(
            &[vec![polygon(&[
                [0., 0.],
                [2., 2.],
                [0., 2.],
                [2., 0.],
                [0., 0.],
            ])]],
            1e-6,
        )
        .unwrap();
        assert_eq!(at(&d, [1., 1.]).location, Location::Unresolved);
        assert_eq!(at(&d, [1., 0.2]).location, Location::Inside);
        assert_eq!(at(&d, [1., 1.8]).location, Location::Inside);
    }
    #[test]
    fn bounded_joins_are_explicit_and_large_gaps_are_rejected() {
        let mut c = square(0., 10.);
        c.control_points.last_mut().unwrap()[0] = 5e-7;
        let d = TrimDomain::new(&[vec![c.clone()]], 1e-6).unwrap();
        assert_eq!(at(&d, [5., 5.]).location, Location::Inside);
        let near = at(&d, [2e-7, 0.]);
        assert_eq!(near.location, Location::Unresolved);
        assert_eq!(near.reason, ClassificationReason::JoinBand);
        assert_eq!(near.uncertain.unwrap().2, [4., 4.]);
        c.control_points.last_mut().unwrap()[0] = 1e-3;
        assert!(TrimDomain::new(&[vec![c]], 1e-6).is_err());
    }
    #[test]
    fn translation_scaling_and_resource_stops() {
        for scale in [1e-6, 1., 1e6] {
            let mut c = square(0., 10.);
            for p in &mut c.control_points {
                for x in p {
                    *x = *x * scale + 1e6;
                }
            }
            let d = TrimDomain::new(&[vec![c]], scale * 1e-4).unwrap();
            assert_eq!(at(&d, [1e6 + 5. * scale; 2]).location, Location::Inside);
            let r = d.classify([[1e6 + 5. * scale; 2]; 2], 1).unwrap();
            assert_eq!(r.location, Location::Unresolved);
            assert_eq!(r.reason, ClassificationReason::WorkLimit);
            assert_eq!(r.cells, 1);
            assert_eq!(r.winding, None);
        }
        assert!(TrimDomain::new(&[], 1e-6).is_err());
        assert!(TrimDomain::new(&[vec![square(0., 1.)]], 0.).is_err());
        let d = TrimDomain::new(&[vec![square(0., 1.)]], 1e-6).unwrap();
        assert!(d.classify([[1., 0.], [0., 1.]], 100).is_err());
        assert!(d.classify([[0., 1.]; 2], 0).is_err());
    }
}
