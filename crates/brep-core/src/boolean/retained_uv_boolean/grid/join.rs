//! Exact knot insertion on each transverse basis. At every join
//! H is the common homogeneous boundary row. A and B are the two
//! adjoining rows. A + lambda B = mu H with constant lambda > 0
//! proves positively proportional transverse derivatives wherever
//! the seam is regular, even with unequal parameter speeds. A rounding-
//! scale change in mu is admitted only with a reported interval bound.
use super::*;
use nurbs_core::editing::{exact_surface_knot_insertion, exact_surface_merge};
use nurbs_core::surface::Axis;
use placement::{Patch, exact, rational as q};

fn spec(s: &Surface, axis: Axis) -> (usize, &[f64]) {
    match axis {
        Axis::U => (s.degree_u, &s.knots_u),
        Axis::V => (s.degree_v, &s.knots_v),
    }
}
fn refine(patches: &mut [Patch], indices: &[usize], axis: Axis, budget: &mut Budget) -> Result<()> {
    let degree = spec(&patches[indices[0]].surface, axis).0;
    let mut mult = BTreeMap::<u64, (f64, usize)>::new();
    for &i in indices {
        let (d, ks) = spec(&patches[i].surface, axis);
        if d != degree {
            return Err(refused("Tensor faces need compatible polynomial degrees"));
        }
        for run in ks.chunk_by(|a, b| a == b) {
            let entry = mult.entry(run[0].to_bits()).or_insert((run[0], 0));
            entry.1 = entry.1.max(run.len());
        }
    }
    if mult.values().map(|(_, m)| m).sum::<usize>() > 256 + degree + 1 {
        return Err(refused("Aligned grid exceeds the 256-pole axis limit"));
    }
    for &i in indices {
        let s = &mut patches[i].surface;
        for &(k, n) in mult.values() {
            let need = n - spec(s, axis).1.iter().filter(|&&t| t == k).count();
            if need == 0 {
                continue;
            }
            budget.charge(1)?;
            let edit = exact_surface_knot_insertion::insert(s, axis, k, need, budget.left)?;
            budget.charge(edit.work_used)?;
            if edit.refusal.is_some() || edit.inserted != need {
                return Err(refused(
                    "The union of the knot grids has no proven exact representation",
                ));
            }
            *s = edit.surface;
            budget.insertions += edit.inserted;
        }
    }
    Ok(())
}

fn seam_row(s: &Surface, axis: Axis, right: bool, i: usize, depth: usize) -> (&[f64], f64) {
    let n = spec(s, axis).1.len() - spec(s, axis).0 - 1;
    let pos = if right { n - 1 - depth } else { depth };
    let (u, v) = match axis {
        Axis::U => (pos, i),
        Axis::V => (i, pos),
    };
    (&s.control_points[u][v], s.weights[u][v])
}
fn ratio(a: &Surface, b: &Surface, axis: Axis) -> Result<Q> {
    let wa = seam_row(a, axis, true, 0, 0).1;
    let wb = seam_row(b, axis, false, 0, 0).1;
    if wa <= 0. || wb <= 0. {
        return Err(refused("Grid weights must be positive"));
    }
    Ok(q(wa)? / q(wb)?)
}

fn prove(a: &Surface, b: &Surface, axis: Axis, budget: &mut Budget) -> Result<()> {
    let other = match axis {
        Axis::U => Axis::V,
        Axis::V => Axis::U,
    };
    if spec(a, other) != spec(b, other) {
        return Err(refused("Transverse grid basis mismatch"));
    }
    let (degree, knots) = spec(a, other);
    let count = knots.len() - degree - 1;
    budget.charge(count as u64 * 64)?;
    let gauge = ratio(a, b, axis)?;
    let mut lambda = None;
    let mut weights = Vec::with_capacity(count);
    for i in 0..count {
        let (h, w) = seam_row(a, axis, true, i, 0);
        let (p, v) = seam_row(b, axis, false, i, 0);
        if h != p || q(w)? != q(v)? * &gauge {
            return Err(refused("Grid supports disagree on the shared edge"));
        }
        let (left, lw) = seam_row(a, axis, true, i, 1);
        let (right, rw) = seam_row(b, axis, false, i, 1);
        let (l, r) = (q(lw)?, q(rw)? * &gauge);
        for k in 0..3 {
            let x = (q(h[k])? - q(left[k])?) * &l;
            let y = (q(right[k])? - q(h[k])?) * &r;
            if x.is_zero() && y.is_zero() {
                continue;
            }
            if y.is_zero() {
                return Err(refused("A transverse grid derivative vanishes on one side"));
            }
            let value = x / y;
            if !value.is_positive() || lambda.as_ref().is_some_and(|v| v != &value) {
                return Err(refused(
                    "Grid join would remove a crease or an unproved tangent seam",
                ));
            }
            lambda = Some(value);
        }
        weights.push((l, r, q(w)?));
    }
    let lambda = lambda.ok_or_else(|| refused("Grid seam has no transverse derivative witness"))?;
    let values = weights
        .into_iter()
        .map(|(l, r, h)| (l + &lambda * r) / h)
        .collect::<Vec<_>>();
    let lo = values
        .iter()
        .min()
        .ok_or_else(|| refused("No boundary weights"))?;
    let hi = values
        .iter()
        .max()
        .ok_or_else(|| refused("No boundary weights"))?;
    if hi != lo {
        // Rounded tensor products (e.g. the two circular directions
        // of a torus) may vary by one ulp. Projecting away H gives
        // sum_i N_i w_i (mu_i-min mu)(P_i-S)/W. Positive weights
        // bound this by the range of mu times the control diameter.
        let range = hi - lo;
        if range > hi * q(16. * f64::EPSILON)? {
            return Err(refused("Grid seam has incompatible transverse weights"));
        }
        let mut diameter = Q::zero();
        for k in 0..3 {
            let mut bounds = [f64::INFINITY, f64::NEG_INFINITY];
            for i in 0..count {
                let value = seam_row(a, axis, true, i, 0).0[k];
                bounds = [bounds[0].min(value), bounds[1].max(value)];
            }
            diameter += q(bounds[1])? - q(bounds[0])?;
        }
        let (d, t) = spec(a, axis);
        let end = t.len() - d - 1;
        let bound = range * diameter * Q::from_integer(d.into()) / (q(t[end])? - q(t[end - 1])?);
        let upper = bound
            .to_f64()
            .ok_or_else(|| refused("Grid derivative bound overflow"))?
            .next_up();
        if !upper.is_finite() || q(upper)? < bound || upper > budget.tolerance / 100. {
            return Err(refused(
                "Transverse jet gap exceeds the grid roundoff allowance",
            ));
        }
        budget.gap = budget.gap.max(upper);
    }
    budget.joins += 1;
    Ok(())
}

fn merge(a: &Surface, b: &Surface, axis: Axis, budget: &mut Budget) -> Result<Surface> {
    budget.charge(
        [a, b]
            .iter()
            .map(|s| (s.control_points.len() * s.control_points[0].len()) as u64)
            .sum(),
    )?;
    let result = exact_surface_merge::merge(a, b, axis)?;
    result.surface.ok_or_else(|| {
        refused(format!(
            "NURBS grid concatenation refused: {:?}",
            result.refusal
        ))
    })
}
pub(super) fn join(
    patches: &mut [Patch],
    layout: &layout::Layout,
    budget: &mut Budget,
) -> Result<Surface> {
    let (cols, rows) = (layout.cols, layout.rows);
    for x in 0..cols {
        let col = (0..rows).map(|y| y * cols + x).collect::<Vec<_>>();
        refine(patches, &col, Axis::U, budget)?;
    }
    for y in 0..rows {
        let row = (y * cols..(y + 1) * cols).collect::<Vec<_>>();
        refine(patches, &row, Axis::V, budget)?;
    }
    let degree = |s: &Surface| (s.degree_u, s.degree_v);
    if patches
        .iter()
        .any(|p| degree(&p.surface) != degree(&patches[0].surface))
    {
        return Err(refused("Grid tiles need equal degrees after orientation"));
    }
    for i in 1..patches.len() {
        let (from, axis) = if i % cols == 0 {
            (i - cols, Axis::V)
        } else {
            (i - 1, Axis::U)
        };
        let gauge = ratio(&patches[from].surface, &patches[i].surface, axis)?;
        if !gauge.is_one() {
            for w in patches[i].surface.weights.iter_mut().flatten() {
                *w = exact(&(q(*w)? * &gauge))?;
            }
            patches[i].surface.validate()?;
        }
    }
    let at = |x: usize, y: usize| &patches[y * cols + x].surface;
    for x in 0..cols {
        for y in 0..rows {
            if x + 1 < cols || layout.closed[0] {
                prove(at(x, y), at((x + 1) % cols, y), Axis::U, budget)?
            }
            if y + 1 < rows || layout.closed[1] {
                prove(at(x, y), at(x, (y + 1) % rows), Axis::V, budget)?
            }
        }
    }
    let row = |y, b: &mut Budget| -> Result<Surface> {
        let mut s = at(0, y).clone();
        for x in 1..cols {
            s = merge(&s, at(x, y), Axis::U, b)?;
        }
        Ok(s)
    };
    let mut surface = row(0, budget)?;
    for y in 1..rows {
        surface = merge(&surface, &row(y, budget)?, Axis::V, budget)?;
    }
    // JavaScript JSON turns -0 into 0. The legacy rational signature
    // deliberately distinguishes them, so normalize only the newly
    // authored grid before deriving its identity on either ABI.
    for coordinate in surface.control_points.iter_mut().flatten().flatten() {
        if *coordinate == 0. {
            *coordinate = 0.;
        }
    }
    Ok(surface)
}
