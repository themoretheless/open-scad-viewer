//! A flat drawing wrapped on a cylinder without stretching and thickened along the radius.
//! The angle runs evenly along the quintic arcs below, so every curve of the drawing has a Bezier image and the faces
//! of the relief meet in the same edges.
use crate::*;
use std::f64::consts::{PI, TAU};

/// Arcs in half a turn. Hermite's remainder of an arc is `ARC^6 / 46080` of the radius.
const ARCS: f64 = 16.;
const ARC: f64 = PI / ARCS;
/// The narrowest gap between the two ends of a relief that goes almost all the way around.
const GAP: f64 = 1e-3;

pub struct WrappedProfile {
    pub model: Model,
    /// Upper bound of the distance between the relief and the ideal wrapped drawing.
    pub error: f64,
}

fn invalid(message: impl Into<String>) -> Error {
    Error::new("BREP_INVALID_SIZE", message)
}

/// The arc number `i` of the unit circle.
fn arc(i: f64) -> [[f64; 2]; 6] {
    let end = |k: f64| (k * ARC).sin_cos();
    let ((s0, c0), (s1, c1)) = (end(i), end(i + 1.));
    let (a, b) = (ARC / 5., ARC * ARC / 20.);
    [
        [c0, s0],
        [c0 - a * s0, s0 + a * c0],
        [c0 - 2. * a * s0 - b * c0, s0 + 2. * a * c0 - b * s0],
        [c1 + 2. * a * s1 - b * c1, s1 - 2. * a * c1 - b * s1],
        [c1 + a * s1, s1 - a * c1],
        [c1, s1],
    ]
}

fn choose(n: usize, k: usize) -> f64 {
    (0..k).fold(1., |v, i| v * (n - i) as f64 / (i + 1) as f64)
}

fn product(a: &[f64], b: &[f64]) -> Vec<f64> {
    let (m, n) = (a.len() - 1, b.len() - 1);
    let mut out = vec![0.; m + n + 1];
    for (i, x) in a.iter().enumerate() {
        for (j, y) in b.iter().enumerate() {
            out[i + j] += x * y * choose(m, i) * choose(n, j) / choose(m + n, i + j);
        }
    }
    out
}

/// The image of a flat Bezier curve that stays within one arc, at the given distance from the axis.
fn image(flat: &Curve, radius: f64, at: f64) -> Curve {
    let w = &flat.weights;
    let of = |k: usize| flat.control_points.iter().zip(w).map(move |(p, w)| p[k] * w);
    let middle = flat.evaluate(0.5 * (flat.domain()[0] + flat.domain()[1])).map_or(0., |p| p.point[0]);
    let i = (middle / (radius * ARC)).floor();
    let u: Vec<f64> = of(0).zip(w).map(|(x, w)| x / (radius * ARC) - i * w).collect();
    let v: Vec<f64> = u.iter().zip(w).map(|(u, w)| w - u).collect();
    let powers = |a: &[f64]| {
        let mut out = vec![vec![1.]];
        for k in 0..5 {
            out.push(product(&out[k], a));
        }
        out
    };
    let (us, vs, ws) = (powers(&u), powers(&v), powers(w));
    let height = product(&of(1).collect::<Vec<_>>(), &ws[4]);
    let mut points = vec![[0.; 2]; height.len()];
    for (j, p) in arc(i).iter().enumerate() {
        for (out, b) in points.iter_mut().zip(product(&us[j], &vs[5 - j])) {
            let b = b * choose(5, j) * at;
            *out = [out[0] + b * p[0], out[1] + b * p[1]];
        }
    }
    let degree = height.len() - 1;
    Curve {
        degree,
        knots: [vec![0.; degree + 1], vec![1.; degree + 1]].concat(),
        control_points: points.iter().zip(&height).zip(&ws[5]).map(|((p, z), w)| vec![p[0] / w, p[1] / w, z / w]).collect(),
        weights: ws[5].clone(),
        periodic: false,
    }
}

/// Parameters in (0, 1) where a Bernstein polynomial changes its sign.
fn crossings(values: Vec<f64>) -> Vec<f64> {
    let mut found = Vec::new();
    let mut stack = vec![(values, 0., 1.)];
    while let Some((values, a, b)) = stack.pop() {
        if values.iter().all(|v| *v >= 0.) || values.iter().all(|v| *v <= 0.) {
            // A root on the border of two halves belongs to the right one.
            continue;
        }
        let middle: f64 = 0.5 * (a + b);
        if b - a < 1e-13 {
            found.push(middle);
            continue;
        }
        let (mut left, mut right, mut row) = (Vec::new(), Vec::new(), values);
        while let (Some(first), Some(last)) = (row.first(), row.last()) {
            left.push(*first);
            right.push(*last);
            row = row.windows(2).map(|p| 0.5 * (p[0] + p[1])).collect();
        }
        right.reverse();
        if right[0] == 0. && values_differ(&left, &right) {
            found.push(middle);
        }
        stack.extend([(left, a, middle), (right, middle, b)]);
    }
    found.sort_by(f64::total_cmp);
    found.dedup_by(|a, b| *a - *b < 1e-9);
    found.retain(|t| (1e-9..=1. - 1e-9).contains(t));
    found
}

fn values_differ(left: &[f64], right: &[f64]) -> bool {
    let before = left.iter().rev().find(|v| **v != 0.);
    let after = right.iter().find(|v| **v != 0.);
    before.zip(after).is_some_and(|(a, b)| (*a > 0.) != (*b > 0.))
}

/// Parameters in (0, 1) where X of a flat Bezier curve turns back.
fn turning_points(curve: &Curve) -> Vec<f64> {
    let w = &curve.weights;
    let x: Vec<f64> = curve.control_points.iter().zip(w).map(|(p, w)| p[0] * w).collect();
    let slope = |v: &[f64]| v.windows(2).map(|p| p[1] - p[0]).collect::<Vec<_>>();
    let [a, b] = [product(&slope(&x), w), product(&x, &slope(w))];
    crossings(a.iter().zip(&b).map(|(a, b)| a - b).collect())
}

/// Bezier pieces of the drawing, each within one arc.
fn pieces(wire: &[Curve], step: f64) -> Result<Vec<Curve>> {
    let mut out = Vec::new();
    for curve in wire {
        curve.validate()?;
        if curve.control_points.iter().any(|p| p.len() != 2) {
            return Err(invalid("A wrapped drawing needs a flat outline"));
        }
        let [start, end] = curve.domain();
        let mut spans: Vec<f64> = curve.knots.iter().copied().filter(|t| (start..=end).contains(t)).collect();
        spans.dedup();
        for span in spans.windows(2) {
            let piece = curve.trim(span[0], span[1])?;
            let xs = || piece.control_points.iter().map(|p| p[0] / step);
            let (low, high) = xs().fold((f64::INFINITY, f64::NEG_INFINITY), |b, x| (b.0.min(x), b.1.max(x)));
            let mut cuts = vec![0., 1.];
            let mut line = low.floor() + 1.;
            while line < high {
                cuts.extend(crossings(xs().zip(&piece.weights).map(|(x, w)| (x - line) * w).collect()));
                line += 1.;
            }
            cuts.sort_by(f64::total_cmp);
            cuts.dedup_by(|a, b| *a - *b < 1e-9);
            let [a, b] = piece.domain();
            let at = |t: f64| if t == 1. { b } else { a + (b - a) * t };
            for cut in cuts.windows(2) {
                out.push(piece.trim(at(cut[0]), at(cut[1]))?);
            }
        }
    }
    Ok(out)
}

/// The part of the cylinder over a cap of the flat body, with the chart of that cap.
fn shell(cap: &Surface, radius: f64) -> Surface {
    let [low, high] = [&cap.control_points[0][0], &cap.control_points[1][1]];
    let step = radius * ARC;
    let (x0, x1) = (low[0] / step, high[0] / step);
    let (mut knots, mut control_points) = (vec![0.; 6], Vec::new());
    let mut i = x0.floor();
    while i < x1 {
        let (a, b) = ((x0 - i).max(0.), (x1 - i).min(1.));
        // Blossom of the arc over the part [a, b].
        let part = |j: usize| {
            let mut row = arc(i).to_vec();
            for k in 0..5 {
                let t = if k < 5 - j { a } else { b };
                row = row.windows(2).map(|p| std::array::from_fn(|c| p[0][c] * (1. - t) + p[1][c] * t)).collect();
            }
            row[0]
        };
        for j in usize::from(!control_points.is_empty())..6 {
            let p = part(j);
            let r = low[2];
            control_points.push([low[1], high[1]].map(|z| vec![r * p[0], r * p[1], z]).to_vec());
        }
        let end = (i + b - x0) / (x1 - x0);
        i += 1.;
        knots.extend(if i < x1 { vec![end; 5] } else { vec![1.; 6] });
    }
    Surface {
        degree_u: 5,
        degree_v: 1,
        knots_u: knots,
        knots_v: vec![0., 0., 1., 1.],
        weights: vec![vec![1.; 2]; control_points.len()],
        control_points,
        periodic_u: false,
        periodic_v: false,
    }
}

/// Wraps the drawing on the cylinder of the given radius around Z and thickens it between two distances from the axis.
/// X of the drawing runs around the cylinder from the direction of X, Y runs along the axis. Lengths on the cylinder
/// are those of the drawing, and there is no seam: the drawing may cross any angle.
pub fn wrap_profile(loops: &[Vec<Curve>], radius: f64, between: [f64; 2]) -> Result<WrappedProfile> {
    let [inner, outer] = between;
    if ![radius, inner, outer].iter().all(|v| v.is_finite() && *v > 0. && *v <= 1e6) || inner >= outer {
        return Err(invalid("A relief needs a positive radius and a depth smaller than the radius"));
    }
    if !(inner..=outer).contains(&radius) {
        return Err(invalid("A relief starts on its cylinder"));
    }
    let step = radius * ARC;
    let split = loops.iter().map(|wire| pieces(wire, step)).collect::<Result<Vec<_>>>()?;
    let mut range = [f64::INFINITY, f64::NEG_INFINITY];
    for curve in split.iter().flatten() {
        let [a, b] = curve.domain();
        for t in turning_points(curve).into_iter().chain([0., 1.]) {
            let x = curve.evaluate(if t == 1. { b } else { a + (b - a) * t })?.point[0];
            range = [range[0].min(x), range[1].max(x)];
        }
    }
    let turn = TAU * radius;
    if range[1] - range[0] > turn - GAP {
        return Err(Error::new("BREP_WRAP_OVERLAP", format!(
            "The drawing is {:.3} mm wide, one turn is {turn:.3} mm: it meets itself at x = {:.3} mm",
            range[1] - range[0],
            range[0] + turn
        )));
    }
    let mut model = crate::prism::extrude(&split, inner, outer)?;
    let place = |p: &[f64]| -> Result<[f64; 3]> {
        let point = image(&line(vec![p[0], p[1]], vec![p[0], p[1]]), radius, p[2]).control_points[0].clone();
        point.try_into().map_err(|_| invalid("A wrapped point needs three coordinates"))
    };
    let flat = |curve: &Curve| {
        let mut curve = curve.clone();
        curve.control_points.iter_mut().for_each(|p| p.truncate(2));
        curve
    };
    for vertex in &mut model.vertices {
        vertex.point = place(&vertex.point)?;
    }
    for edge in &mut model.edges {
        let points = &edge.curve.control_points;
        let level = points[0][2];
        edge.curve = if points.iter().all(|p| p[2] == level) {
            image(&flat(&edge.curve), radius, level)
        } else {
            line(place(&points[0])?.to_vec(), place(&points[points.len() - 1])?.to_vec())
        };
    }
    for face in &mut model.faces {
        let s = &face.surface;
        if s.control_points.iter().flatten().all(|p| p[2] == s.control_points[0][0][2]) {
            face.surface = shell(s, radius);
            continue;
        }
        let side = |k: usize| {
            let curve = Curve {
                degree: s.degree_u,
                knots: s.knots_u.clone(),
                control_points: s.control_points.iter().map(|row| row[k][..2].to_vec()).collect(),
                weights: s.weights.iter().map(|row| row[k]).collect(),
                periodic: false,
            };
            image(&curve, radius, [inner, outer][k])
        };
        let [low, high] = [side(0), side(1)];
        face.surface = Surface {
            degree_u: low.degree,
            degree_v: 1,
            knots_u: low.knots,
            knots_v: vec![0., 0., 1., 1.],
            control_points: low.control_points.into_iter().zip(high.control_points).map(|(a, b)| vec![a, b]).collect(),
            weights: low.weights.into_iter().zip(high.weights).map(|(a, b)| vec![a, b]).collect(),
            periodic_u: false,
            periodic_v: false,
        };
    }
    model.rebuild_topology_ids();
    model.validate()?;
    Ok(WrappedProfile { model, error: outer * (ARC.powi(6) / 46080. + 1e-14) })
}

#[cfg(test)]
#[path = "../tests/cylinder_wrap.rs"]
mod tests;
