//! Exchange clamped closed faces without changing their UV clocks.
//! Some STEP readers convert a closed B-spline to periodic storage,
//! dropping the final row. Equal Cartesian poles alone do not suffice.
use super::*;
use num_rational::BigRational as Q;
use num_traits::ToPrimitive;

fn q(w: f64) -> Result<Q> {
    Q::from_float(w).ok_or_else(|| refuse("Nonfinite closed surface weight"))
}
fn binomial(n: usize, k: usize) -> u64 {
    (1..=k).fold(1, |a, i| a * (n + 1 - i) as u64 / i as u64)
}
fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// For each degree-p Bezier span multiply *all four* homogeneous
/// coordinates by the same strictly positive polynomial
/// a(1-t)^(p+1) + b t^(p+1). Its Bernstein product has two disjoint
/// blocks of p+1 controls. No Cartesian pole needs to be rounded.
/// At shared knots both spans take the same scalar. Choosing endpoint
/// factors inversely proportional to a reference row equalizes the
/// first and last weight of every row with the same closure ratio.
fn balance_v(s: &mut Surface, allowance: &mut usize) -> Result<()> {
    let p = s.degree_v;
    let d = 2 * p + 1;
    let columns = s.weights[0].len();
    let knots = &s.knots_v;
    let groups: Vec<_> = knots.chunk_by(|a, b| a == b).collect();
    let spans = groups.len() - 1;
    if s.periodic_v
        || d > 25
        || d * spans + 1 > 256
        || groups
            .iter()
            .enumerate()
            .any(|(i, run)| run.len() != p + usize::from(i == 0 || i == spans))
    {
        return Err(refuse(
            "A closed rational seam with unequal weights needs a clamped Bezier chain within the degree and control limits",
        ));
    }
    *allowance = allowance
        .checked_sub(s.weights.len() * (d * spans + 1))
        .ok_or_else(|| refuse("Closed surface exchange work limit exceeded"))?;
    let last = columns - 1;
    let w0 = q(s.weights[0][0])?;
    let wn = q(s.weights[0][last])?;
    for row in &s.weights {
        if q(row[0])? * &wn != q(row[last])? * &w0 {
            return Err(refuse(
                "Closed Cartesian rows have non-proportional weights",
            ));
        }
    }
    // Clear all the binomial denominators with one common scale.
    let scale = (1..=d).fold(1, |a, k| {
        let v = binomial(d, k);
        a / gcd(a, v) * v
    });
    let scales = (0..=spans)
        .map(|i| Ok(&w0 / q(s.weights[0][i * p])?))
        .collect::<Result<Vec<_>>>()?;
    let mut recipe = Vec::with_capacity(d * spans + 1);
    for j in 0..spans {
        for i in usize::from(j != 0)..=d {
            let k = i % (p + 1);
            let factor = binomial(p, k) * (scale / binomial(d, i));
            recipe.push((
                j * p + k,
                &scales[j + i / (p + 1)] * Q::from_integer(factor.into()),
            ));
        }
    }
    for (points, weights) in s.control_points.iter_mut().zip(&mut s.weights) {
        let mut out = Vec::with_capacity(recipe.len());
        for (i, factor) in &recipe {
            let w = q(weights[*i])? * factor;
            out.push(
                w.to_f64()
                    .filter(|v| Q::from_float(*v).as_ref() == Some(&w))
                    .ok_or_else(|| {
                        refuse("Balancing a closed rational seam would round a weight")
                    })?,
            );
        }
        *points = recipe.iter().map(|(i, _)| points[*i].clone()).collect();
        *weights = out;
    }
    s.knots_v = groups
        .iter()
        .enumerate()
        .flat_map(|(i, g)| std::iter::repeat_n(g[0], d + usize::from(i == 0 || i == spans)))
        .collect();
    s.degree_v = d;
    s.validate()
}

pub(super) fn balance(s: &mut Surface, allowance: &mut usize) -> Result<()> {
    let n = s.control_points.len() - 1;
    if s.control_points[0] == s.control_points[n] && s.weights[0] != s.weights[n] {
        let mut t = nurbs_core::surface_edit::transpose(s)?;
        balance_v(&mut t, allowance)?;
        *s = nurbs_core::surface_edit::transpose(&t)?;
    }
    let n = s.control_points[0].len() - 1;
    if s.control_points.iter().all(|r| r[0] == r[n]) && s.weights.iter().any(|r| r[0] != r[n]) {
        balance_v(s, allowance)?;
    }
    Ok(())
}

/// A loop is cyclic. Start a one-pole wall just after the collapsed
/// side. With two poles start on the last ordinary segment before a
/// pole, so that a reader can resolve both branches of the cut using
/// a nondegenerate witness. Leave partially open patches untouched.
fn start(model: &Model, wire: &Loop) -> usize {
    let c = &wire.coedges;
    let n = c.len();
    let mut cuts = c.iter().enumerate().filter_map(|(i, item)| {
        if !model.edges[item.edge].degenerate || n < 3 {
            return None;
        }
        let before = c[(i + n - 1) % n].edge;
        let after = c[(i + 1) % n].edge;
        (before == after && !model.edges[before].degenerate).then_some(i)
    });
    match (cuts.next(), cuts.next(), cuts.next()) {
        (Some(i), None, _) => (i + 1) % n,
        (Some(i), Some(_), None) => (i + n - 1) % n,
        _ => 0,
    }
}

pub(super) fn canonicalize(model: &mut Model) -> Result<()> {
    let mut allowance = 1_000_000;
    for face in &mut model.0.faces {
        balance(&mut face.surface, &mut allowance)?;
    }
    for i in 0..model.loops.len() {
        let offset = start(model, &model.loops[i]);
        model.0.loops[i].coedges.rotate_left(offset);
    }
    Ok(())
}

pub(super) fn emit_loops(w: &mut Writer, model: &Model, edges: &[usize]) -> Vec<usize> {
    model
        .loops
        .iter()
        .map(|wire| {
            let oriented: Vec<_> = wire
                .coedges
                .iter()
                .map(|c| {
                    w.emit(format!(
                        "ORIENTED_EDGE('',*,*,#{},.{}.)",
                        edges[c.edge],
                        if c.reversed { "F" } else { "T" }
                    ))
                })
                .collect();
            w.emit(format!("EDGE_LOOP('',({}))", refs_text(&oriented)))
        })
        .collect()
}
