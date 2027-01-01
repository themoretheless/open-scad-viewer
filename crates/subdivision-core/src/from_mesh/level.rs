//! Vertices of flat faces put exactly into the planes of those faces. Files round coordinates to
//! single precision or to a few decimals, and a plate turned in space is then not quite flat.
use super::facing;
use crate::Point;
use math_core::{dot, norm, sub};

/// Shares of the largest coordinate: flat enough as it is, and the longest move.
const FLAT: f64 = 1e-11;
const FURTHEST: f64 = 6e-5;
/// Planes that meet at a smaller sine do not fix a vertex well.
const LEAST_SINE: f64 = 0.02;

struct Plane {
    normal: Point,
    base: Point,
}

fn plane(points: &[Point], triangles: &[[usize; 3]], group: &[usize]) -> Plane {
    let mut up = [0.; 3];
    let mut base = [0.; 3];
    for &t in group {
        let area = facing(points, &triangles[t]);
        for k in 0..3 {
            up[k] += area[k];
            base[k] += triangles[t].iter().map(|&v| points[v][k]).sum::<f64>() / 3.;
        }
    }
    let length = norm(up);
    Plane {
        normal: up.map(|x| x / length),
        base: base.map(|x| x / group.len() as f64),
    }
}

/// The points with every vertex of a flat group in the plane of that group, if it is near.
pub(super) fn flattened(
    points: &[Point],
    triangles: &[[usize; 3]],
    groups: &[Vec<usize>],
) -> Vec<Point> {
    let used = triangles.iter().flatten().flat_map(|&v| points[v]);
    let scale = used.fold(0_f64, |most, x| most.max(x.abs()));
    let mut planes = Vec::new();
    let mut around: Vec<Vec<usize>> = vec![Vec::new(); points.len()];
    // The largest first: they fix a vertex best.
    let mut order: Vec<&Vec<usize>> = groups.iter().filter(|g| g.len() > 1).collect();
    order.sort_by_key(|g| std::cmp::Reverse(g.len()));
    for group in order {
        for v in group.iter().flat_map(|&t| triangles[t]) {
            if around[v].last() != Some(&planes.len()) {
                around[v].push(planes.len());
            }
        }
        planes.push(plane(points, triangles, group));
    }
    let off = |p: Point, plane: &Plane| dot(sub(plane.base, p), plane.normal);
    let bent = (0..points.len()).any(|v| {
        around[v]
            .iter()
            .any(|&f| off(points[v], &planes[f]).abs() > FLAT * scale)
    });
    let mut out = points.to_vec();
    if !bent {
        return out;
    }
    for (v, p) in out.iter_mut().enumerate() {
        // Each plane moves the vertex along what is free in the planes before it.
        let mut fixed: Vec<Point> = Vec::with_capacity(3);
        for &f in &around[v] {
            let mut free = planes[f].normal;
            for held in &fixed {
                let along = dot(free, *held);
                free = std::array::from_fn(|k| free[k] - along * held[k]);
            }
            let sine = norm(free);
            if fixed.len() == 3 || sine < LEAST_SINE {
                continue;
            }
            let free = free.map(|x| x / sine);
            let step = off(*p, &planes[f]) / sine;
            if step.abs() <= FURTHEST * scale {
                *p = std::array::from_fn(|k| p[k] + step * free[k]);
                fixed.push(free);
            }
        }
    }
    out
}
