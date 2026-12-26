//! The conical ends of a modeled thread: a countersink of a hole, a chamfer of a boss and the run-out of both.
//!
//! The cone cuts every patch of the thread along a straight line of its parameters. Its own faces turn with
//! the same approximation of the circle as the patches, so this line is straight on them too.
use super::*;
use nurbs_core::thread::Cone;
use std::f64::consts::{FRAC_PI_2, TAU};

const PHASES: [f64; 5] = [0., 1. / 16., 3. / 8., 5. / 8., 15. / 16.];

/// A cone at an end of a thread, from `radius` at the very end to the far side of the profile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LeadIn {
    pub radius: f64,
    /// Change of the radius per unit of depth, without its sign.
    pub slope: f64,
}

/// Radii of the profile: the one the cone meets first and the one it meets last.
#[derive(Clone, Copy)]
pub(super) struct Reach {
    pub first: f64,
    pub last: f64,
}

fn invalid(message: &'static str) -> Error {
    Error::new("BREP_INVALID_SIZE", message)
}

impl LeadIn {
    /// Depths at which the cone starts to cut the profile and leaves it.
    pub(super) fn depths(&self, reach: Reach) -> Result<[f64; 2]> {
        let inward = reach.first > reach.last;
        let before = if inward { self.radius - reach.first } else { reach.first - self.radius };
        if !(before > 0. && self.slope.is_finite() && self.slope > 0.) {
            return Err(invalid("A lead-in cone starts wider than the thread of a hole and narrower than the core of a boss"));
        }
        let far = before + (reach.first - reach.last).abs();
        Ok([before / self.slope, far / self.slope])
    }

    /// Distance in pitches of the corners of the patches from the cone, for a thread whose section at the end
    /// of the cone has this phase.
    fn margin(&self, reach: Reach, pitch: f64, starts: usize, phase: f64) -> Result<f64> {
        let [first, last] = self.depths(reach)?.map(|x| x / pitch);
        let mut margin = f64::INFINITY;
        for quarter in 0..4 {
            let turn = (quarter * starts) as f64 / 4.;
            for (index, corner) in PHASES.iter().enumerate() {
                let outer = !(2..=3).contains(&index);
                let level = if outer == (reach.first > reach.last) { first } else { last };
                margin = margin.min(away(turn + corner - phase - level));
            }
        }
        Ok(margin)
    }

    /// The cone that ends at this level: the first bound of the thread, or the last one with `end`.
    pub(super) fn cone(&self, reach: Reach, level: f64, end: bool) -> Cone {
        let inward = reach.first > reach.last;
        Cone { level, radius: self.radius, slope: if inward == end { self.slope } else { -self.slope } }
    }
}

fn away(x: f64) -> f64 {
    (x - x.round()).abs()
}

/// Start of a thread above its first full coil, away from the corners of the patches. The profile is the same
/// in both directions, so a cone at the far end is one at the start of the reversed thread.
pub(super) fn phase(cones: [Option<(LeadIn, Reach)>; 2], pitch: f64, starts: usize, length: f64) -> Result<f64> {
    let length = length / pitch;
    let mut best = (0., 0.);
    for step in 1..400 {
        let start = f64::from(step) / 400.;
        let mut margin = f64::INFINITY;
        for (cone, phase) in cones.iter().zip([start, -(start + length)]) {
            margin = margin.min(match cone {
                Some((cone, reach)) => cone.margin(*reach, pitch, starts, phase)?,
                None => {
                    let corners = PHASES.iter().flat_map(|c| (0..4).map(move |q| c + (q * starts) as f64 / 4.));
                    corners.map(|c| away(c - phase)).fold(f64::INFINITY, f64::min)
                }
            });
        }
        if margin > best.0 {
            best = (margin, start);
        }
    }
    if best.0 > 2e-3 { Ok(best.1) } else { Err(invalid("The cones at the ends of the thread do not fit its pitch")) }
}

/// An edge of an open rim of the thread, in the walk of the faces that close it.
pub(super) struct Step {
    pub edge: usize,
    pub from: usize,
    pub to: usize,
    pub quarter: usize,
    /// Turn within the quarter at both ends.
    pub turn: [f64; 2],
}

pub(super) fn open() -> Error {
    refused("The lead-in of the thread is not closed")
}

/// The open edges that `belongs` takes, in one closed walk against that of the thread.
pub(super) fn rim(source: &Parts, belongs: impl Fn(&Parts, usize) -> bool, left: bool) -> Result<Vec<Step>> {
    let uses = edge_uses(source);
    let mut steps = vec![];
    for coedge in source.loops.iter().flat_map(|l| &l.coedges).filter(|c| uses[c.edge] == 1) {
        let edge = &source.edges[coedge.edge];
        if !belongs(source, coedge.edge) {
            continue;
        }
        let line = &coedge.pcurve.control_points;
        let (Some(a), Some(b), false) = (line.first(), line.last(), coedge.reversed) else { return Err(open()) };
        let [low, high] = edge.curve.domain();
        let p = edge.curve.evaluate(0.5 * (low + high))?.point;
        let angle = p[1].atan2(p[0]);
        // A left-hand thread turns against the angle.
        let turned = if left { -angle } else { angle }.rem_euclid(TAU);
        let quarter = (turned / FRAC_PI_2) as usize % 4;
        steps.push(Step { edge: coedge.edge, from: edge.vertices[1], to: edge.vertices[0], quarter, turn: [b[1], a[1]] });
    }
    let mut ordered: Vec<Step> = vec![];
    while !steps.is_empty() {
        let next = ordered.last().map(|s| s.to);
        let found = steps.iter().position(|s| next.is_none_or(|v| s.from == v)).ok_or_else(open)?;
        ordered.push(steps.swap_remove(found));
    }
    match (ordered.first(), ordered.last()) {
        (Some(first), Some(last)) if first.from == last.to => Ok(ordered),
        _ => Err(open()),
    }
}

pub(super) fn line(a: [f64; 2], b: [f64; 2]) -> Result<Curve> {
    Curve::from_polyline(vec![a.to_vec(), b.to_vec()])
}

/// The same curve on [0, 1], walked back.
fn back(curve: &Curve) -> Curve {
    let [a, b] = curve.domain();
    let mut curve = curve.clone();
    curve.control_points.reverse();
    curve.weights.reverse();
    curve.knots = curve.knots.iter().rev().map(|t| (b - t) / (b - a)).collect();
    curve
}

/// A piece of the boundary of a cone face, with the end that the next piece starts from.
struct Side {
    from: usize,
    to: usize,
    coedge: Coedge<Curve>,
}

/// Add the faces of the cone to an open thread network, in every quarter of the circle as many as the rim cuts
/// off. The edges at the level of the cone stay open. `end` for a cone at the far end of the thread, which is
/// built as one at the start: against the axis and the turn. Vertices nearer than `middle` belong to the start.
/// Returns an upper bound of the distance of the faces from the exact cone.
pub(super) fn add_cone(source: &mut Parts, cone: Cone, last: f64, middle: f64, end: bool, left: bool) -> Result<f64> {
    let near = |source: &Parts, edge: usize| {
        source.edges[edge].vertices.iter().all(|&v| (source.vertices[v].point[2] > middle) == end)
    };
    let mut steps = rim(source, near, left)?;
    if end {
        for step in &mut steps {
            step.quarter = 3 - step.quarter;
            step.turn = step.turn.map(|t| 1. - t);
        }
    }
    let depth = cone.height(last) - cone.level;
    let turn = if left == end { FRAC_PI_2 } else { -FRAC_PI_2 };
    let profile = Curve::from_polyline(vec![vec![cone.radius, 0., cone.level], vec![last, 0., cone.level + depth]])?;
    let budget = 5e-4 * cone.radius.max(last);
    let mut error: f64 = 0.;
    let mut surfaces = vec![];
    for quarter in 0..4 {
        // One span, like the patches of the thread.
        let swept = nurbs_core::helical_sweep::approximate(&profile, 0., f64::from(quarter) * turn, turn, budget)?;
        if swept.spans != 1 {
            return Err(open());
        }
        error = error.max(swept.real_arithmetic_error_estimate);
        surfaces.push(swept.surface);
    }
    let down = |v: usize, parts: &Parts| ((parts.vertices[v].point[2] - cone.level) / depth).clamp(0., 1.);
    // Along the line between two quarters the cone is free from its level to the first crossing of the rim, from
    // the second one to the third one and so on.
    let mut lines: Vec<Vec<(f64, usize)>> = vec![];
    for surface in &surfaces {
        let p = &surface.control_points[0][0];
        source.vertices.push(Vertex { point: [p[0], p[1], p[2]] });
        lines.push(vec![(0., source.vertices.len() - 1)]);
    }
    let corners: Vec<usize> = lines.iter().map(|l| l[0].1).collect();
    for step in &steps {
        if step.turn[0] == 0. || step.turn[0] == 1. {
            let line = (step.quarter + usize::from(step.turn[0] == 1.)) % 4;
            lines[line].push((down(step.from, source), step.from));
        }
    }
    let mut sides: [Vec<Side>; 4] = std::array::from_fn(|_| vec![]);
    for (index, crossings) in lines.iter_mut().enumerate() {
        crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
        for pair in crossings.chunks(2) {
            let &[(a, from), (b, to)] = pair else { return Err(open()) };
            let points = [from, to].map(|v| source.vertices[v].point.to_vec());
            source.edges.push(Edge { vertices: [from, to], curve: Curve::from_polyline(points.to_vec())?, degenerate: false });
            let edge = source.edges.len() - 1;
            sides[index].push(Side { from, to, coedge: Coedge::new(edge, false, line([a, 0.], [b, 0.])?) });
            sides[(index + 3) % 4].push(Side { from: to, to: from, coedge: Coedge::new(edge, true, line([b, 1.], [a, 1.])?) });
        }
    }
    for step in &steps {
        let (a, b) = (down(step.from, source), down(step.to, source));
        let coedge = Coedge::new(step.edge, true, line([a, step.turn[0]], [b, step.turn[1]])?);
        sides[step.quarter].push(Side { from: step.from, to: step.to, coedge });
    }
    for (quarter, (surface, mut sides)) in surfaces.into_iter().zip(sides).enumerate() {
        let (above, next) = (corners[quarter], corners[(quarter + 1) % 4]);
        let mut mouth = surface.iso(nurbs_core::surface::Axis::U, 0.)?;
        // Neighbouring faces share the corner exactly.
        if let Some(p) = mouth.control_points.last_mut() {
            *p = source.vertices[next].point.to_vec();
        }
        // The edges at both levels turn with the thread.
        source.edges.push(if end {
            Edge { vertices: [next, above], curve: back(&mouth), degenerate: false }
        } else {
            Edge { vertices: [above, next], curve: mouth, degenerate: false }
        });
        let coedge = Coedge::new(source.edges.len() - 1, !end, line([0., 1.], [0., 0.])?);
        sides.push(Side { from: next, to: above, coedge });
        while let Some(first) = sides.pop() {
            let (start, mut at) = (first.from, first.to);
            let mut coedges = vec![first.coedge];
            while at != start {
                let found = sides.iter().position(|s| s.from == at).ok_or_else(open)?;
                let side = sides.swap_remove(found);
                at = side.to;
                coedges.push(side.coedge);
            }
            source.loops.push(Loop { coedges });
            source.faces.push(Face { surface: surface.clone(), outer: source.loops.len() - 1, holes: vec![] });
            let face = source.faces.len() - 1;
            source.shells[0].faces.push(FaceUse { face, reversed: false });
        }
    }
    Ok(error)
}
