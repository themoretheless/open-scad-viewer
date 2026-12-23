//! Clipping of a traced plane/torus loop by the edges of the finite plane.
//!
//! A traced curve is within `TRACE_TOLERANCE` of both surfaces, so it is
//! within `2 TRACE_TOLERANCE / sin` of the true section, where `sin` is the
//! sine of the angle between the surfaces. Outside a band of that width
//! (`margin`) around the rectangle's border, the side of the true curve is
//! known from the convex hulls of the spans.
//!
//! Inside the band a cut is accepted only at one edge, between a part that is
//! inside and a part that is outside, and only when the slope of the section
//! against that edge cannot vanish along the band: its curvature is at most
//! the largest normal curvature of the torus over `sin`. The true curve then
//! crosses the edge exactly once there. A touch, a pass through a corner and
//! a grazing cut are refused, never guessed.
use super::oblique::Section;
use super::*;
use crate::intersection::pairs::TRACE_TOLERANCE;
use nurbs_core::practical_operations::split_curve_at_many;

/// The part of one loop inside the rectangle.
pub(super) enum Clipped {
    Whole,
    Outside,
    /// Open arcs as consecutive world pieces with their plane pcurves. Every
    /// arc starts and ends on the rectangle's border.
    Arcs(Vec<(Vec<Curve>, Vec<Curve>)>),
    Unresolved,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    Inside,
    Outside,
    /// Within the band of the edges in the bit mask.
    Near(u8),
}

/// A stretch of the loop: `piece`, its parameter range and an upper bound of
/// its length.
struct Cell {
    side: Side,
    piece: usize,
    range: [f64; 2],
    length: f64,
}

const CELL_LIMIT: usize = 200_000;
/// Smallest retained remainder of a piece, relative to its parameter range.
const REMAINDER: f64 = 1e-10;

/// Signed distances into the rectangle from its four edges.
fn depths(plane: &CanonicalPlane, uv: &[f64]) -> [f64; 4] {
    [
        uv[0] * plane.u_len,
        (1. - uv[0]) * plane.u_len,
        uv[1] * plane.v_len,
        (1. - uv[1]) * plane.v_len,
    ]
}

/// Unit normal of the torus at a point near it.
fn torus_normal(torus: &CanonicalTorus, p: [f64; 3]) -> [f64; 3] {
    let d = sub(p, torus.center);
    let z = dot(d, torus.axis);
    let radial: [f64; 3] = std::array::from_fn(|k| d[k] - z * torus.axis[k]);
    let rho = norm(radial);
    let n: [f64; 3] = std::array::from_fn(|k| d[k] - torus.major * radial[k] / rho);
    let length = norm(n);
    n.map(|x| x / length)
}

fn halves(hull: &[[f64; 4]; 4]) -> [[[f64; 4]; 4]; 2] {
    let mid = |a: [f64; 4], b: [f64; 4]| std::array::from_fn(|k| 0.5 * (a[k] + b[k]));
    let [a, b, c, d] = *hull;
    let (ab, bc, cd) = (mid(a, b), mid(b, c), mid(c, d));
    let (abc, bcd) = (mid(ab, bc), mid(bc, cd));
    let m = mid(abc, bcd);
    [[a, ab, abc, m], [m, bcd, cd, d]]
}

/// Split the loop into stretches of a known side and short stretches near the
/// border. `None` when a piece is not a polynomial cubic or the work runs out.
fn cells(plane: &CanonicalPlane, arcs: &[Curve], margin: f64) -> Result<Option<Vec<Cell>>> {
    let mut out: Vec<Cell> = Vec::new();
    for (piece, arc) in arcs.iter().enumerate() {
        if arc.degree != 3 || arc.weights.iter().any(|w| *w != 1.) {
            return Ok(None);
        }
        let mut knots = arc.knots[arc.degree..arc.knots.len() - arc.degree].to_vec();
        knots.dedup();
        let spans = arc.decompose()?;
        if spans.len() + 1 != knots.len() {
            return Ok(None);
        }
        for (span, range) in spans.iter().zip(knots.windows(2)) {
            let points = &span.definition().control_points;
            if points.len() != 4 {
                return Ok(None);
            }
            let hull: [[f64; 4]; 4] = std::array::from_fn(|i| depths(plane, &points[i]));
            let mut stack = vec![(hull, [range[0], range[1]])];
            while let Some((hull, range)) = stack.pop() {
                let length: f64 = hull
                    .windows(2)
                    .map(|w| (w[1][0] - w[0][0]).hypot(w[1][2] - w[0][2]))
                    .sum();
                let every = |k: usize, f: &dyn Fn(f64) -> bool| hull.iter().all(|p| f(p[k]));
                let side = if (0..4).any(|k| every(k, &|x| x < -margin)) {
                    Side::Outside
                } else {
                    let near = (0..4)
                        .filter(|&k| !every(k, &|x| x > margin))
                        .fold(0, |mask, k| mask | 1 << k);
                    if near == 0 {
                        Side::Inside
                    } else if length > 0.25 * margin {
                        let middle = 0.5 * (range[0] + range[1]);
                        let [first, second] = halves(&hull);
                        stack.push((second, [middle, range[1]]));
                        stack.push((first, [range[0], middle]));
                        if stack.len() + out.len() > CELL_LIMIT {
                            return Ok(None);
                        }
                        continue;
                    } else {
                        Side::Near(near)
                    }
                };
                out.push(Cell {
                    side,
                    piece,
                    range,
                    length,
                });
            }
        }
    }
    Ok(Some(out))
}

/// Where the traced pcurve meets edge `edge` within the near cells `run`,
/// when the true section provably crosses the edge once there.
fn cut(
    s: &Section<'_>,
    arcs: &[Curve],
    pieces: &[Curve],
    run: &[&Cell],
    edge: usize,
    margin: f64,
) -> Result<Option<(usize, f64)>> {
    let depth = |piece: usize, t: f64| -> Result<f64> {
        Ok(depths(s.plane, &arcs[piece].evaluate(t)?.point)[edge])
    };
    let (Some(first), Some(last)) = (run.first(), run.last()) else {
        return Ok(None);
    };
    let entering = depth(first.piece, first.range[0])? < 0.;
    if entering == (depth(last.piece, last.range[1])? < 0.) {
        return Ok(None);
    }
    // First cell at whose end the sign has changed, then bisection.
    let mut found = None;
    for cell in run {
        if (depth(cell.piece, cell.range[1])? < 0.) != entering {
            found = Some(cell);
            break;
        }
    }
    let Some(cell) = found else {
        return Ok(None);
    };
    let [mut a, mut b] = cell.range;
    for _ in 0..60 {
        let m = 0.5 * (a + b);
        if (depth(cell.piece, m)? < 0.) == entering {
            a = m;
        } else {
            b = m;
        }
    }
    let t = 0.5 * (a + b);
    let p = pieces[cell.piece].evaluate(t)?.point;
    let normal = torus_normal(s.torus, [p[0], p[1], p[2]]);
    let tangent = cross(s.plane.normal, normal);
    let sine = norm(tangent);
    let inward = if edge < 2 { s.plane.u } else { s.plane.v };
    let slope = dot(tangent, inward).abs() / (sine * norm(inward));
    // Half of the sine leaves room for its change along the band.
    let (r, hole) = (s.torus.minor, s.torus.major - s.torus.minor);
    let curvature = 2. / (r.min(hole) * sine);
    let length = run.iter().map(|c| c.length).sum::<f64>() + 4. * margin;
    if !slope.is_finite() || length * curvature > 0.5 * slope || length > 0.1 * r.min(hole) * sine {
        return Ok(None);
    }
    Ok(Some((cell.piece, t)))
}

/// Consecutive pieces from cut `from` to cut `to`, around the loop's start
/// when needed. Used for the world curves and the pcurves alike.
fn stretch(pieces: &[Curve], from: (usize, f64), to: (usize, f64)) -> Result<Vec<Curve>> {
    let n = pieces.len();
    let wraps = to.0 < from.0 || (to.0 == from.0 && to.1 <= from.1);
    let steps = if wraps {
        to.0 + n - from.0
    } else {
        to.0 - from.0
    };
    let mut out = Vec::with_capacity(steps + 1);
    for step in 0..=steps {
        let piece = &pieces[(from.0 + step) % n];
        let [lo, hi] = piece.domain();
        let start = if step == 0 { from.1 } else { lo };
        let end = if step == steps { to.1 } else { hi };
        let least = REMAINDER * (hi - lo);
        if end - start <= least {
            continue;
        }
        let mut cuts = Vec::new();
        if start - lo > least {
            cuts.push(start);
        }
        if hi - end > least {
            cuts.push(end);
        }
        let mut parts = split_curve_at_many(piece, &cuts)?;
        out.push(parts.swap_remove(usize::from(start - lo > least)));
    }
    Ok(out)
}

pub(super) fn clip(s: &Section<'_>, pieces: &[Curve], arcs: &[Curve]) -> Result<Clipped> {
    let mut sine = f64::INFINITY;
    for piece in pieces {
        let mut knots = piece.knots.clone();
        knots.dedup();
        for w in knots.windows(2) {
            for t in [w[0], 0.5 * (w[0] + w[1])] {
                let p = piece.evaluate(t)?.point;
                let n = torus_normal(s.torus, [p[0], p[1], p[2]]);
                sine = sine.min(norm(cross(s.plane.normal, n)));
            }
        }
    }
    let margin = 2. * (2. * TRACE_TOLERANCE / sine) + s.band;
    if !margin.is_finite() {
        return Ok(Clipped::Unresolved);
    }
    let Some(mut cells) = cells(s.plane, arcs, margin)? else {
        return Ok(Clipped::Unresolved);
    };
    if cells.iter().all(|c| c.side == Side::Inside) {
        return Ok(Clipped::Whole);
    }
    if cells.iter().all(|c| c.side == Side::Outside) {
        return Ok(Clipped::Outside);
    }
    // Start at a cell of a known side, so that no near run wraps around.
    let Some(start) = cells.iter().position(|c| !matches!(c.side, Side::Near(_))) else {
        return Ok(Clipped::Unresolved);
    };
    cells.rotate_left(start);
    let first = cells[0].side;
    let mut previous = first;
    let mut run: Vec<&Cell> = Vec::new();
    // Cuts in order; `true` where the curve enters the rectangle.
    let mut cuts: Vec<(bool, (usize, f64))> = Vec::new();
    let sides = cells.iter().map(Some).chain([None]);
    for cell in sides {
        let side = cell.map_or(first, |c| c.side);
        if let (Side::Near(_), Some(cell)) = (side, cell) {
            run.push(cell);
            continue;
        }
        let mask = run.iter().fold(0_u8, |mask, c| match c.side {
            Side::Near(near) => mask | near,
            _ => mask,
        });
        if run.is_empty() && side == previous {
            continue;
        }
        // One edge, and a change of side: anything else is a touch or a
        // corner.
        if side == previous || mask.count_ones() != 1 {
            return Ok(Clipped::Unresolved);
        }
        let edge = mask.trailing_zeros() as usize;
        let Some(at) = cut(s, arcs, pieces, &run, edge, margin)? else {
            return Ok(Clipped::Unresolved);
        };
        cuts.push((side == Side::Inside, at));
        previous = side;
        run.clear();
    }
    let Some(entry) = cuts.iter().position(|c| c.0) else {
        return Ok(Clipped::Unresolved);
    };
    cuts.rotate_left(entry);
    let mut out = Vec::with_capacity(cuts.len() / 2);
    for pair in cuts.chunks(2) {
        let [(true, from), (false, to)] = *pair else {
            return Ok(Clipped::Unresolved);
        };
        out.push((stretch(pieces, from, to)?, stretch(arcs, from, to)?));
    }
    Ok(Clipped::Arcs(out))
}
