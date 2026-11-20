//! Exact separation of same-height slices of adjacent tensor Bézier charts.
use crate::{Model, Surface};
use num_rational::BigRational as Q;
use num_traits::Zero;
use std::cmp::Ordering;

pub(super) fn prove(model: &Model, faces: [usize; 2], edge: usize) -> bool {
    let charts = faces.map(|face| &model.faces[face].surface);
    let a = charts[0];
    let b = charts[1];
    if !charts.iter().all(|s| {
        (1..=8).contains(&s.degree_u)
            && (1..=8).contains(&s.degree_v)
            && !s.periodic_u
            && !s.periodic_v
            && clamped(&s.knots_u, s.degree_u)
            && clamped(&s.knots_v, s.degree_v)
            && s.weights.iter().all(|row| row.iter().all(|w| *w == row[0]))
    }) || a.knots_v != b.knots_v
    {
        return false;
    }
    let height: Vec<_> = a.control_points[0].iter().map(|p| p[2]).collect();
    if height[0] >= *height.last().unwrap()
        || !height.windows(2).all(|w| w[0] <= w[1])
        || !charts.iter().all(|s| {
            s.control_points
                .iter()
                .all(|row| row.iter().zip(&height).all(|(point, z)| point[2] == *z))
        })
    {
        return false;
    }
    let side = |face: usize, s: &Surface| {
        let face = &model.faces[face];
        let c = model.loops[face.outer]
            .coedges
            .iter()
            .find(|c| c.edge == edge)?;
        let [first, last] = c.pcurve.control_points.as_slice() else {
            return None;
        };
        let [lo, hi] = [s.knots_v[0], *s.knots_v.last().unwrap()];
        if c.trim().is_some()
            || c.pcurve.periodic
            || c.pcurve.degree != 1
            || first[0] != last[0]
            || ![[lo, hi], [hi, lo]].contains(&[first[1], last[1]])
        {
            return None;
        }
        if first[0] == s.knots_u[0] {
            Some(0)
        } else if first[0] == *s.knots_u.last().unwrap() {
            Some(s.degree_u)
        } else {
            None
        }
    };
    let (Some(ia), Some(ib)) = (side(faces[0], a), side(faces[1], b)) else {
        return false;
    };
    let seam = &a.control_points[ia];
    if *seam != b.control_points[ib] {
        return false;
    }

    let exact_xy = |row: &[Vec<f64>]| {
        row.iter()
            .map(|p| [Q::from_float(p[0]).unwrap(), Q::from_float(p[1]).unwrap()])
            .collect::<Vec<_>>()
    };
    let seam = exact_xy(seam);
    let side_sign = |s: &Surface, seam_row: usize| {
        let mut expected = None;
        for (i, row) in s.control_points.iter().enumerate() {
            if i == seam_row {
                continue;
            }
            let sign = determinant_sign(&seam, &exact_xy(row))?;
            if expected.is_some_and(|previous| previous != sign) {
                return None;
            }
            expected = Some(sign);
        }
        expected
    };
    side_sign(a, ia)
        .zip(side_sign(b, ib))
        .is_some_and(|(x, y)| x == y.reverse())
}

/// Opposite closed height ranges with exactly one natural edge at the
/// common level on each chart. The exact world-edge lifts are checked by
/// the caller.
pub(super) fn prove_abutting_heights(model: &Model, faces: [usize; 2], edge: usize) -> bool {
    let height_side = |face: usize| {
        let face = &model.faces[face];
        let patch = &face.surface;
        if patch.periodic_v || !clamped(&patch.knots_v, patch.degree_v) {
            return None;
        }
        let c = model.loops[face.outer]
            .coedges
            .iter()
            .find(|c| c.edge == edge)?;
        let [first, last] = c.pcurve.control_points.as_slice() else {
            return None;
        };
        let u = [
            patch.knots_u[patch.degree_u],
            patch.knots_u[patch.control_points.len()],
        ];
        if c.trim().is_some()
            || c.pcurve.periodic
            || c.pcurve.degree != 1
            || first[1] != last[1]
            || ![u, [u[1], u[0]]].contains(&[first[0], last[0]])
        {
            return None;
        }
        let side = if first[1] == patch.knots_v[0] {
            0
        } else if first[1] == *patch.knots_v.last().unwrap() {
            patch.degree_v
        } else {
            return None;
        };
        let level = patch.control_points[0][side][2];
        if !patch.control_points.iter().all(|row| row[side][2] == level) {
            return None;
        }
        let opposite = patch.degree_v - side;
        let all = || patch.control_points.iter().flatten().map(|p| p[2]);
        if all().all(|z| z >= level)
            && patch
                .control_points
                .iter()
                .all(|row| row[opposite][2] > level)
        {
            Some((level, Ordering::Greater))
        } else if all().all(|z| z <= level)
            && patch
                .control_points
                .iter()
                .all(|row| row[opposite][2] < level)
        {
            Some((level, Ordering::Less))
        } else {
            None
        }
    };
    height_side(faces[0])
        .zip(height_side(faces[1]))
        .is_some_and(|((za, a), (zb, b))| za == zb && a == b.reverse())
}

fn clamped(knots: &[f64], degree: usize) -> bool {
    let count = degree + 1;
    knots.len() == 2 * count
        && knots[0] < knots[count]
        && knots[..count].iter().all(|&k| k == knots[0])
        && knots[count..].iter().all(|&k| k == knots[count])
}

fn determinant_sign(a: &[[Q; 2]], b: &[[Q; 2]]) -> Option<Ordering> {
    let n = a.len() - 1;
    let mut coefficients = vec![Q::zero(); 2 * n + 1];
    let binomial = |k: usize| (0..k).fold(1_u64, |acc, i| acc * (n - i) as u64 / (i + 1) as u64);
    // Omit the positive common denominator binomial(2n,i+j) per coefficient.
    for (i, [x, y]) in a.iter().enumerate() {
        for (j, [u, v]) in b.iter().enumerate() {
            coefficients[i + j] +=
                (x * v - y * u) * Q::from_integer((binomial(i) * binomial(j)).into());
        }
    }
    let sign = coefficients[0].cmp(&Q::zero());
    (sign != Ordering::Equal && coefficients.iter().all(|x| x.cmp(&Q::zero()) == sign))
        .then_some(sign)
}
