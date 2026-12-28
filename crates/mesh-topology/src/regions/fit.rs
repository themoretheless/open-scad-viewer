//! The simple surface that the facets of a face were cut from.
//!
//! The flat facets of a round wall all touch one inner cylinder, cone or sphere, whatever
//! cuts their borders, so the surface is found from their planes. The corners then tell
//! the radius that was drawn.
use super::Body;
use math_core::{V3, add, cross, dot, eigen, norm, scale, solve, sub, unit};
use std::collections::HashMap;

/// How exactly corners must lie on the surface, relative to its radius.
const CLOSE: f64 = 2e-3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Shape {
    Plane {
        normal: V3,
    },
    /// `inner` is the wall of a hole: material lies outside of it.
    Cylinder {
        origin: V3,
        axis: V3,
        radius: f64,
        length: f64,
        sweep_degrees: f64,
        inner: bool,
    },
    Cone {
        apex: V3,
        axis: V3,
        half_angle_degrees: f64,
        radii: [f64; 2],
        sweep_degrees: f64,
        inner: bool,
    },
    Sphere {
        center: V3,
        radius: f64,
        inner: bool,
    },
    Curved,
}

/// A flat part of a face.
struct Facet {
    normal: V3,
    /// `normal · point` for its points.
    level: f64,
    area: f64,
}

pub(super) fn shape(body: &Body, facets: &[usize], row: &[usize]) -> Shape {
    let mut parts: HashMap<usize, (V3, f64, f64)> = HashMap::new();
    for &t in row.iter().filter(|&&t| !body.thin(t)) {
        let triangle = &body.triangles[t];
        let level = dot(triangle.normal, body.points[body.corners[t][0]]);
        let part = parts.entry(facets[t]).or_default();
        part.0 = add(part.0, scale(triangle.normal, triangle.area));
        part.1 += level * triangle.area;
        part.2 += triangle.area;
    }
    let mut parts: Vec<_> = parts.into_iter().collect();
    parts.sort_unstable_by_key(|part| part.0);
    let parts: Vec<Facet> = parts
        .into_iter()
        .map(|(_, (normal, level, area))| Facet {
            normal: unit(normal),
            level: level / area,
            area,
        })
        .collect();
    match parts.as_slice() {
        [] => Shape::Curved,
        [only] => Shape::Plane {
            normal: only.normal,
        },
        _ => {
            let mut corners: Vec<usize> = row.iter().flat_map(|&t| body.corners[t]).collect();
            corners.sort_unstable();
            corners.dedup();
            let points: Vec<V3> = corners.into_iter().map(|i| body.points[i]).collect();
            turned(&parts, &points)
                .or_else(|| sphere(&parts, &points))
                .unwrap_or(Shape::Curved)
        }
    }
}

/// The axis and height of the circle that unit normals lie on.
fn circle_of_normals(parts: &[Facet]) -> Option<(V3, f64)> {
    let total: f64 = parts.iter().map(|p| p.area).sum();
    let mean = parts
        .iter()
        .fold([0.; 3], |sum, p| add(sum, scale(p.normal, p.area / total)));
    let mut spread = [[0.; 3]; 3];
    for part in parts {
        let d = sub(part.normal, mean);
        for i in 0..3 {
            for j in 0..3 {
                spread[i][j] += d[i] * d[j] * part.area / total;
            }
        }
    }
    let (values, columns) = eigen(spread);
    let least = (0..3).min_by(|&a, &b| values[a].total_cmp(&values[b]))?;
    let mut axis = unit(std::array::from_fn(|i| columns[i][least]));
    let main = (0..3).max_by(|&a, &b| axis[a].abs().total_cmp(&axis[b].abs()))?;
    if axis[main] < 0. {
        axis = scale(axis, -1.);
    }
    let height = dot(mean, axis);
    let even = parts
        .iter()
        .all(|p| (dot(p.normal, axis) - height).abs() < 1e-3);
    even.then_some((axis, height))
}

/// Two directions across an axis.
pub(super) fn across(axis: V3) -> [V3; 2] {
    let least = (0..3).min_by(|&a, &b| axis[a].abs().total_cmp(&axis[b].abs()));
    let mut side = [0.; 3];
    side[least.unwrap_or(0)] = 1.;
    let u = unit(cross(axis, side));
    [u, cross(axis, u)]
}

/// Least squares for `row · x = value`, each with a weight.
fn fitted<const N: usize>(rows: impl Iterator<Item = ([f64; N], f64, f64)>) -> Option<[f64; N]> {
    let mut a = [[0.; N]; N];
    let mut b = [0.; N];
    for (row, value, weight) in rows {
        for i in 0..N {
            b[i] += row[i] * value * weight;
            for j in 0..N {
                a[i][j] += row[i] * row[j] * weight;
            }
        }
    }
    solve(a, b).filter(|x| x.iter().all(|v| v.is_finite()))
}

/// The angle covered around an axis by points at these angles.
pub(super) fn sweep(mut angles: Vec<f64>) -> f64 {
    let full = std::f64::consts::TAU;
    angles.sort_by(f64::total_cmp);
    angles.dedup_by(|a, b| *a - *b < 1e-6);
    let Some((&first, &last)) = angles.first().zip(angles.last()) else {
        return 0.;
    };
    let mut gaps: Vec<f64> = angles.windows(2).map(|pair| pair[1] - pair[0]).collect();
    gaps.push(first + full - last);
    gaps.sort_by(f64::total_cmp);
    let widest = gaps[gaps.len() - 1];
    let next = gaps.len().checked_sub(2).map_or(0., |i| gaps[i]);
    let covered = if widest <= 1.5 * next {
        full
    } else {
        full - widest
    };
    covered.to_degrees()
}

/// Whether distances of corners from the middle are those of a round wall: half of them
/// at the radius, none closer than the middle of a facet.
fn round(distances: &[f64], inner: f64) -> Option<f64> {
    let radius = distances.iter().copied().fold(0., f64::max);
    let near = CLOSE * radius;
    let on = distances.iter().filter(|d| radius - **d <= near).count();
    let facet = radius - inner;
    let fits = 2 * on >= distances.len()
        && distances.iter().all(|&d| d >= inner - near)
        && facet >= -near
        && facet <= 0.15 * radius;
    fits.then_some(radius)
}

fn turned(parts: &[Facet], points: &[V3]) -> Option<Shape> {
    let (axis, height) = circle_of_normals(parts)?;
    if height.abs() < 1e-3 {
        cylinder(parts, points, axis)
    } else if parts.len() > 3 {
        cone(parts, points, axis)
    } else {
        None
    }
}

fn cylinder(parts: &[Facet], points: &[V3], axis: V3) -> Option<Shape> {
    let [u, v] = across(axis);
    let [x, y, inner] = fitted(
        parts
            .iter()
            .map(|p| ([dot(p.normal, u), dot(p.normal, v), 1.], p.level, p.area)),
    )?;
    let flat = |p: V3| [dot(p, u) - x, dot(p, v) - y];
    let distances: Vec<f64> = points
        .iter()
        .map(|&p| flat(p)[0].hypot(flat(p)[1]))
        .collect();
    let radius = round(&distances, inner.abs())?;
    let allowed = radius - inner.abs() + CLOSE * radius;
    let touching = |p: &Facet| {
        let level = dot(p.normal, u) * x + dot(p.normal, v) * y + inner;
        (level - p.level).abs() <= allowed
    };
    if !parts.iter().all(touching) {
        return None;
    }
    let along =
        |far: fn(f64, f64) -> f64, from: f64| points.iter().map(|&p| dot(p, axis)).fold(from, far);
    let (low, high) = (
        along(f64::min, f64::INFINITY),
        along(f64::max, f64::NEG_INFINITY),
    );
    Some(Shape::Cylinder {
        origin: add(scale(axis, low), add(scale(u, x), scale(v, y))),
        axis,
        radius,
        length: high - low,
        sweep_degrees: sweep(
            points
                .iter()
                .map(|&p| flat(p)[1].atan2(flat(p)[0]))
                .collect(),
        ),
        inner: inner < 0.,
    })
}

fn cone(parts: &[Facet], points: &[V3], axis: V3) -> Option<Shape> {
    let apex = fitted(parts.iter().map(|p| (p.normal, p.level, p.area)))?;
    let middle = points.iter().fold([0.; 3], |sum, &p| {
        add(sum, scale(p, 1. / points.len() as f64))
    });
    // From the apex into the body of the cone.
    let axis = if dot(sub(middle, apex), axis) < 0. {
        scale(axis, -1.)
    } else {
        axis
    };
    let [u, v] = across(axis);
    let place = |p: V3| {
        let d = sub(p, apex);
        (dot(d, axis), dot(d, u), dot(d, v))
    };
    let size = points
        .iter()
        .map(|&p| norm(sub(p, apex)))
        .fold(0., f64::max);
    let away = |p: &&V3| norm(sub(**p, apex)) > 1e-3 * size;
    let slope = |p: &V3| {
        let (z, x, y) = place(*p);
        x.hypot(y) / z
    };
    let slopes: Vec<f64> = points.iter().filter(away).map(slope).collect();
    if slopes.iter().any(|s| !s.is_finite() || *s <= 0.) {
        return None;
    }
    // Every facet leans by the same angle, its middle line lies inside of the cone.
    let lean = dot(parts[0].normal, axis);
    let inner = lean.abs() / (1. - lean * lean).sqrt();
    let steepest = round(&slopes, inner)?;
    let near = CLOSE * size;
    if !parts
        .iter()
        .all(|p| (dot(p.normal, apex) - p.level).abs() <= near)
    {
        return None;
    }
    let radii = points.iter().map(|&p| place(p)).map(|(_, x, y)| x.hypot(y));
    let (small, large) = radii.fold((f64::INFINITY, 0_f64), |(a, b), r| (a.min(r), b.max(r)));
    let angles = points
        .iter()
        .filter(away)
        .map(|&p| place(p))
        .map(|(_, x, y)| y.atan2(x));
    Some(Shape::Cone {
        apex,
        axis,
        half_angle_degrees: steepest.atan().to_degrees(),
        radii: [small, large],
        sweep_degrees: sweep(angles.collect()),
        // The outside of a cone looks back past the apex.
        inner: lean > 0.,
    })
}

fn sphere(parts: &[Facet], points: &[V3]) -> Option<Shape> {
    let [x, y, z, inner] = fitted(
        parts
            .iter()
            .map(|p| ([p.normal[0], p.normal[1], p.normal[2], 1.], p.level, p.area)),
    )?;
    let center = [x, y, z];
    let distances: Vec<f64> = points.iter().map(|&p| norm(sub(p, center))).collect();
    // Facets of a sphere touch no common inner sphere exactly, so their middle is not a bound.
    let radius = distances.iter().copied().fold(0., f64::max);
    let least = parts
        .iter()
        .map(|p| (p.level - dot(p.normal, center)).abs())
        .fold(f64::INFINITY, f64::min);
    let radius = round(&distances, least.min(radius))?;
    Some(Shape::Sphere {
        center,
        radius,
        inner: inner < 0.,
    })
}
