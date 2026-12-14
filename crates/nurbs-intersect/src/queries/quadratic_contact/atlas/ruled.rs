//! Nested sections of a single ruled chart. A section lying on a different
//! ruling at even one parameter must not be used to cut the other solids.
//! Prove coefficient identities, not just agreement at corresponding poles.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuledStack {
    /// Strict section order. Identical sections share a level. Indices refer
    /// to input positions. The chosen sign is canonical at the first corner.
    pub levels: Vec<Vec<usize>>,
    /// Jacobian sign from the first level to the last one in (u,v,t).
    pub orientation: i8,
    pub volume_cells: usize,
    /// Additional UV rectangles used when the control hull was inconclusive.
    pub order_cells: usize,
}

fn unresolved() -> Error {
    Error::new(
        "NURBS_RULED_ORDER_UNRESOLVED",
        "Could not prove section order, exact common rulings and global volume embedding",
    )
}

/// Prove that the sections are ordered graphs t_i(u,v) inside one globally
/// embedded ruled volume. They may have nonconstant t_i. Each consecutive
/// gap is greater than clearance_mm on each ruling. This is not a nearest
/// distance between two independent points. The shared budget includes
/// outer-volume inspection and interval subdivision for section ordering.
pub fn inspect_ruled_stack(
    surfaces: &[&Surface],
    clearance_mm: f64,
    max_cells: usize,
) -> Result<RuledStack> {
    if !(2..=32).contains(&surfaces.len())
        || !clearance_mm.is_finite()
        || clearance_mm < 0.
        || !(1..=100_000).contains(&max_cells)
    {
        return Err(Error::new(
            "NURBS_RULED_INPUT",
            "Expected 2..32 sections, nonnegative clearance and 1..100000 cells",
        ));
    }
    let first = surfaces[0];
    for &s in surfaces {
        s.validate()?;
        if s.periodic_u
            || s.periodic_v
            || s.degree_u != first.degree_u
            || s.degree_v != first.degree_v
            || s.knots_u != first.knots_u
            || s.knots_v != first.knots_v
            || s.weights != first.weights
            || s.weights.iter().flatten().any(|w| *w <= 0.)
            || s.control_points
                .iter()
                .flatten()
                .any(|p| p.len() != 3 || p.iter().any(|x| x.abs() > 1e6))
        {
            return Err(Error::new(
                "NURBS_RULED_INPUT",
                "Expected the same positive rational 3D basis for every section",
            ));
        }
    }
    let corner = |i: usize, k: usize| surfaces[i].control_points[0][0][k];
    let range = |k: usize| {
        let mut bounds = [corner(0, k); 2];
        for i in 1..surfaces.len() {
            bounds = [bounds[0].min(corner(i, k)), bounds[1].max(corner(i, k))];
        }
        bounds[1] - bounds[0]
    };
    let axis = (0..3)
        .max_by(|&a, &b| range(a).total_cmp(&range(b)))
        .ok_or_else(unresolved)?;
    let mut order = (0..surfaces.len()).collect::<Vec<_>>();
    order.sort_by(|&a, &b| {
        let (x, y) = (corner(a, axis), corner(b, axis));
        if x == y {
            std::cmp::Ordering::Equal
        } else {
            x.total_cmp(&y)
        }
    });
    let mut levels: Vec<Vec<usize>> = vec![];
    for i in order {
        if let Some(prev) = levels.last_mut()
            && corner(prev[0], axis) == corner(i, axis)
        {
            if surfaces[prev[0]] != surfaces[i] {
                return Err(unresolved());
            }
            prev.push(i);
        } else {
            levels.push(vec![i]);
        }
    }
    if levels.len() < 2 {
        return Err(unresolved());
    }
    let sheets = levels
        .iter()
        .map(|ids| surfaces[ids[0]])
        .collect::<Vec<_>>();
    let (lo, hi) = (sheets[0], sheets[sheets.len() - 1]);
    let volume = nurbs_core::surface_offset::inspect_ruled_volume(lo, hi, max_cells)?;
    let orientation = volume.orientation.ok_or_else(unresolved)?;
    let mut used = volume.cells;
    verify(&sheets, clearance_mm, &mut used, max_cells).ok_or_else(unresolved)?;
    Ok(RuledStack {
        levels,
        orientation,
        volume_cells: volume.cells,
        order_cells: used - volume.cells,
    })
}

fn delta(a: &[f64], b: &[f64]) -> Option<Vector> {
    Some([
        q(b[0])? - q(a[0])?,
        q(b[1])? - q(a[1])?,
        q(b[2])? - q(a[2])?,
    ])
}
fn dot(a: &Vector, b: &Vector) -> Q {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}
fn parallel(v: &Vector, w: &Vector) -> bool {
    (0..3).all(|k| {
        let j = (k + 1) % 3;
        &v[k] * &w[j] == &v[j] * &w[k]
    })
}

fn verify(s: &[&Surface], clearance: f64, used: &mut usize, max_cells: usize) -> Option<()> {
    let (a, b) = (s[0], s[s.len() - 1]);
    let axis = delta(&a.control_points[0][0], &b.control_points[0][0])?;
    let axis_norm2 = dot(&axis, &axis);
    // The order is proved by projection onto one fixed direction. Using an
    // exact upper bound on its length avoids an irrational square root.
    let threshold = q(clearance)? * axis.iter().map(Signed::abs).sum::<Q>();
    let mut aligned = true;
    let mut separated = true;
    for pair in s.windows(2) {
        let [x, y] = [pair[0], pair[1]];
        let dir = delta(&x.control_points[0][0], &y.control_points[0][0])?;
        let scale = dot(&dir, &axis) / &axis_norm2;
        let mut constant = true;
        let mut uniform = true;
        for i in 0..a.control_points.len() {
            for j in 0..a.control_points[i].len() {
                let d = delta(&x.control_points[i][j], &y.control_points[i][j])?;
                let span = delta(&a.control_points[i][j], &b.control_points[i][j])?;
                separated &= dot(&axis, &d) > threshold;
                constant &= parallel(&d, &axis) && parallel(&span, &axis);
                uniform &= (0..3).all(|k| &span[k] * &scale == d[k]);
            }
        }
        aligned &= constant || uniform;
    }
    if aligned && separated {
        return Some(());
    }
    // General case: a nonconstant fraction of a nonconstant vector field.
    // With equal positive weights, the three 2x2 minors of both homogeneous
    // differences vanish identically iff they are parallel on a whole span.
    let mut work = Work {
        used: 0,
        limit: 65536,
    };
    let pieces = s
        .iter()
        .map(|sheet| atlas(sheet, &mut work))
        .collect::<Option<Vec<_>>>()?;
    for k in 0..pieces[0].len() {
        let diff = |i: usize, j: usize| -> [Grid; 3] {
            std::array::from_fn(|l| pieces[j][k].h[l].clone().minus(&pieces[i][k].h[l]))
        };
        let d = diff(0, s.len() - 1);
        let span = &pieces[0][k];
        for j in 1..s.len() {
            let h = diff(j - 1, j);
            if !aligned
                && (0..3).any(|l| {
                    let m = (l + 1) % 3;
                    d[l].mul(&h[m]) != d[m].mul(&h[l])
                })
            {
                return None;
            }
            if !separated {
                let mut gap = span.h[3].scaled(&(-&threshold));
                for l in 0..3 {
                    gap.add_scaled(&h[l], &axis[l]);
                }
                let gap = gap.compact();
                let degree = gap.size().map(|n| n - 1);
                let mut pending = vec![(span.rect.clone(), 0)];
                while let Some((rect, depth)) = pending.pop() {
                    if *used >= max_cells {
                        return None;
                    }
                    *used += 1;
                    let net = gap.controls(&rect, degree);
                    if net.iter().flatten().all(Signed::is_positive) {
                        continue;
                    }
                    if !net[0][0].is_positive() || depth >= 32 {
                        return None;
                    }
                    let axis = match degree {
                        [0, _] => 1,
                        [_, 0] => 0,
                        _ => depth % 2,
                    };
                    let mid = (&rect[axis][0] + &rect[axis][1]) / int(2);
                    let mut left = rect.clone();
                    let mut right = rect;
                    left[axis][1] = mid.clone();
                    right[axis][0] = mid;
                    pending.push((right, depth + 1));
                    pending.push((left, depth + 1));
                }
            }
        }
    }
    Some(())
}
