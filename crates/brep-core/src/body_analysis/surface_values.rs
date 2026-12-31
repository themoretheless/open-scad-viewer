//! Curvature and slope of the faces of a body at given points. Every number is
//! taken from the surface itself at the foot of the point, so a coarse display
//! mesh changes where the numbers are shown and never what they are.
use crate::direct_edit::{dot, norm, sub};
use crate::{Error, Model, Result};
use nurbs_core::surface::{Evaluation, Surface};

type V3 = [f64; 3];

/// Places looked at in a knot span before the nearest one is followed.
const LOOKS: usize = 6;
const MOST_LOOKS: usize = 4096;
const STEPS: usize = 24;
/// Share of a range by which a place is moved off the end of an arc.
const BESIDE: f64 = 1e-9;
/// The most by which the normals on both sides of such an end differ in a smooth face.
const SMOOTH: f64 = 1e-4;
const MAX_POINTS: usize = 400_000;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SurfaceValue {
    /// Foot of the point on the face and its distance.
    pub point: V3,
    pub off: f64,
    /// Out of the material; nothing where the surface has no tangent plane.
    pub normal: Option<V3>,
    /// Smallest and largest curvature in 1/mm: positive where the material
    /// bulges, negative where it is hollow.
    pub curvatures: Option<[f64; 2]>,
    /// Angle in radians between the face and the direction: zero along it,
    /// a right angle where the face looks along it, negative where it looks back.
    pub slope: Option<f64>,
}

/// Even places of a surface, the start of every search on it.
struct Net {
    range: [[f64; 2]; 2],
    places: Vec<([f64; 2], V3)>,
}

fn even(knots: &[f64], degree: usize, count: usize, looks: usize) -> Vec<f64> {
    let mut found = vec![];
    for pair in knots[degree..=count].windows(2).filter(|k| k[0] < k[1]) {
        found.extend((0..looks).map(|i| pair[0] + (pair[1] - pair[0]) * i as f64 / looks as f64));
    }
    found.push(knots[count]);
    found
}

fn net(s: &Surface) -> Result<Net> {
    let count = [s.control_points.len(), s.control_points[0].len()];
    let spans = (count[0] - s.degree_u) * (count[1] - s.degree_v);
    let looks = (2..=LOOKS).rev().find(|n| n * n * spans <= MOST_LOOKS);
    let looks = looks.unwrap_or(1);
    let across = [
        even(&s.knots_u, s.degree_u, count[0], looks),
        even(&s.knots_v, s.degree_v, count[1], looks),
    ];
    let mut places = Vec::with_capacity(across[0].len() * across[1].len());
    for u in &across[0] {
        for v in &across[1] {
            places.push(([*u, *v], s.evaluate(*u, *v)?.point));
        }
    }
    let range = across.map(|a| [a[0], a[a.len() - 1]]);
    Ok(Net { range, places })
}

/// The surface at a place and, where an arc of it ends there, on every side of the place:
/// it has derivatives of its own on each side.
fn sides(s: &Surface, net: &Net, uv: [f64; 2]) -> Result<Vec<([f64; 2], Evaluation)>> {
    let here = s.evaluate(uv[0], uv[1])?;
    if here.first_derivatives().is_some() && here.second_derivatives().is_some() {
        return Ok(vec![(uv, here)]);
    }
    let beside = |k: usize, knots: &[f64]| {
        let [low, high] = net.range[k];
        let step = BESIDE * (high - low);
        let joint = (knots.iter()).any(|t| *t > low && *t < high && (t - uv[k]).abs() < step);
        if joint {
            vec![uv[k] - step, uv[k] + step]
        } else {
            vec![uv[k]]
        }
    };
    let (us, vs) = (beside(0, &s.knots_u), beside(1, &s.knots_v));
    let mut found = Vec::with_capacity(4);
    for u in us {
        for v in &vs {
            found.push(([u, *v], s.evaluate(u, *v)?));
        }
    }
    Ok(found)
}

/// The side of a place that looks the most along a way from it.
fn towards(sides: Vec<([f64; 2], Evaluation)>, p: V3) -> Option<([f64; 2], Evaluation)> {
    sides.into_iter().min_by(|a, b| {
        let far = |e: &Evaluation| norm(sub(p, e.point));
        far(&a.1).total_cmp(&far(&b.1))
    })
}

/// The foot of a point. Both ends of a closed surface have the same places, and the way
/// down starts from each of them.
fn foot(s: &Surface, net: &Net, p: V3) -> Result<([f64; 2], V3)> {
    const STARTS: usize = 4;
    let far = |q: &V3| norm(sub(p, *q));
    let least = (net.places.iter()).fold(f64::INFINITY, |m, q| m.min(far(&q.1)));
    let first = (net.places.iter()).find(|q| far(&q.1) <= least);
    let Some((start, place)) = first else {
        return Err(Error::new("BREP_INVALID_INPUT", "The face has no points"));
    };
    let mut best = followed(s, net, p, *start)?;
    let same = |q: &V3| norm(sub(*place, *q)) <= 1e-9 * (1. + norm(*place));
    let others = (net.places.iter()).filter(|q| q.0 != *start && same(&q.1));
    for (other, _) in others.take(STARTS - 1) {
        let next = followed(s, net, p, *other)?;
        if far(&next.1) < far(&best.1) {
            best = next;
        }
    }
    Ok(best)
}

/// The place that is reached downhill from another.
fn followed(s: &Surface, net: &Net, p: V3, mut uv: [f64; 2]) -> Result<([f64; 2], V3)> {
    let mut here = s.evaluate(uv[0], uv[1])?;
    for _ in 0..STEPS {
        if here.first_derivatives().is_none()
            && let Some(side) = towards(sides(s, net, uv)?, p)
        {
            (uv, here) = side;
        }
        let Some((u, v)) = here.first_derivatives() else {
            break;
        };
        let off = sub(p, here.point);
        let (e, f, g) = (dot(u, u), dot(u, v), dot(v, v));
        let way = [dot(off, u), dot(off, v)];
        // Beside the slopes the bend of the surface counts for points off it.
        let bend = here
            .second_derivatives()
            .map_or([0.; 3], |(a, b, c)| [dot(off, a), dot(off, b), dot(off, c)]);
        let solve = |[e, f, g]: [f64; 3]| {
            let det = e * g - f * f;
            (e > 0. && det > 1e-14 * e * g).then(|| {
                [
                    (g * way[0] - f * way[1]) / det,
                    (e * way[1] - f * way[0]) / det,
                ]
            })
        };
        let step = solve([e - bend[0], f - bend[1], g - bend[2]]).or_else(|| solve([e, f, g]));
        // At a pole one direction stands still and the other one goes on.
        let step = step.unwrap_or([
            if e > 0. { way[0] / e } else { 0. },
            if g > 0. { way[1] / g } else { 0. },
        ]);
        let mut part = 1.;
        let mut better = None;
        while part > 1e-3 {
            let next: [f64; 2] = std::array::from_fn(|k| {
                (uv[k] + part * step[k]).clamp(net.range[k][0], net.range[k][1])
            });
            let there = s.evaluate(next[0], next[1])?;
            if norm(sub(p, there.point)) < norm(off) {
                better = Some((next, there));
                break;
            }
            part /= 4.;
        }
        let Some(better) = better else { break };
        (uv, here) = better;
    }
    Ok((uv, here.point))
}

/// Normal and curvatures at a place; no normal at a tip or on a fold.
fn shape(
    s: &Surface,
    net: &Net,
    uv: [f64; 2],
    side: f64,
) -> Result<(Option<V3>, Option<[f64; 2]>)> {
    let all = sides(s, net, uv)?;
    let normals: Option<Vec<V3>> = (all.iter())
        .map(|(_, e)| e.unit_normal().map(|n| n.map(|x| side * x)))
        .collect();
    let Some(normals) = normals else {
        return Ok((None, None));
    };
    let first = normals[0];
    if normals.iter().any(|n| norm(sub(*n, first)) > SMOOTH) {
        return Ok((None, None));
    }
    // Where the curvature jumps, the stronger one is shown.
    let strongest = |c: &[f64; 2]| c[0].abs().max(c[1].abs());
    let bent = (all.iter().zip(&normals))
        .filter_map(|((_, e), n)| curvatures(e, *n))
        .max_by(|a, b| strongest(a).total_cmp(&strongest(b)));
    Ok((Some(first), bent))
}

/// Principal curvatures against the normal: a ball has positive ones.
fn curvatures(at: &Evaluation, normal: V3) -> Option<[f64; 2]> {
    let (u, v) = at.first_derivatives()?;
    let (uu, uv, vv) = at.second_derivatives()?;
    let (e, f, g) = (dot(u, u), dot(u, v), dot(v, v));
    let [l, m, n] = [uu, uv, vv].map(|d| -dot(d, normal));
    let det = e * g - f * f;
    if det <= 1e-14 * e * g {
        return None;
    }
    let mean = (e * n - 2. * f * m + g * l) / (2. * det);
    let gauss = (l * n - m * m) / det;
    let apart = (mean * mean - gauss).max(0.).sqrt();
    Some([mean - apart, mean + apart])
}

/// Values at points of faces, in the order given. `direction` need not be a unit.
pub fn surface_values(
    model: &Model,
    points: &[(usize, V3)],
    direction: V3,
) -> Result<Vec<SurfaceValue>> {
    let refused = |message: &str| Error::new("BREP_INVALID_INPUT", message);
    let size = norm(direction);
    if !(size > 1e-12 && size.is_finite()) {
        return Err(refused("The direction must not be zero"));
    }
    if points.len() > MAX_POINTS {
        return Err(refused("Values are given at 400000 points at most"));
    }
    let direction = direction.map(|x| x / size);
    let mut back = vec![false; model.faces.len()];
    for used in model.shells.iter().flat_map(|shell| &shell.faces) {
        back[used.face] = used.reversed;
    }
    let mut nets: Vec<Option<Net>> = (0..model.faces.len()).map(|_| None).collect();
    let mut found = Vec::with_capacity(points.len());
    for (index, point) in points {
        let face = (model.faces.get(*index)).ok_or_else(|| refused("There is no such face"))?;
        if point.iter().any(|x| !x.is_finite()) {
            return Err(refused("The points must be finite"));
        }
        if nets[*index].is_none() {
            nets[*index] = Some(net(&face.surface)?);
        }
        let Some(net) = &nets[*index] else { continue };
        let (uv, foot) = foot(&face.surface, net, *point)?;
        let side = if back[*index] { -1. } else { 1. };
        let (normal, curvatures) = shape(&face.surface, net, uv, side)?;
        found.push(SurfaceValue {
            point: foot,
            off: norm(sub(*point, foot)),
            normal,
            curvatures,
            slope: normal.map(|n| dot(n, direction).clamp(-1., 1.).asin()),
        });
    }
    Ok(found)
}
