//! Projected separation for a rectangular support trimmed by an x-monotone chain.
//! This report concerns open interiors. Endpoint slices are separate obligations.
use brep_core::Model;
use num_rational::BigRational as Q;
use num_traits::{Signed, Zero};
use nurbs_core::curve::Curve;

fn clamped(k: &[f64], d: usize) -> bool {
    k[..=d].iter().all(|x| *x == k[0]) && k[k.len() - d - 1..].iter().all(|x| *x == k[k.len() - 1])
}
fn clock(k: &[f64], reversed: bool) -> Option<Vec<Q>> {
    let lo = Q::from_float(k[0])?;
    let hi = Q::from_float(*k.last()?)?;
    let width = &hi - &lo;
    if width <= Q::zero() {
        return None;
    }
    if reversed {
        k.iter()
            .rev()
            .map(|v| Some((&hi - Q::from_float(*v)?) / &width))
            .collect()
    } else {
        k.iter()
            .map(|v| Some((Q::from_float(*v)? - &lo) / &width))
            .collect()
    }
}
fn line(c: &Curve, a: &[f64], b: &[f64]) -> bool {
    !c.periodic
        && c.degree == 1
        && c.control_points.len() == 2
        && c.control_points[0] == a
        && c.control_points[1] == b
}

pub fn separated(model: &Model, support: usize, panel: usize) -> Option<usize> {
    let face = model.faces.get(support)?;
    let s = &face.surface;
    let d = s.degree_u;
    if !face.holes.is_empty()
        || s.periodic_u
        || s.periodic_v
        || d == 0
        || s.degree_v != 1
        || s.control_points.len() != d + 1
        || !clamped(&s.knots_u, d)
        || s.knots_v != [0., 0., 1., 1.]
    {
        return None;
    }
    let sign = s.control_points[0][1][1];
    if sign.abs() != 1. {
        return None;
    }
    let x_min = s.knots_u[0];
    let x_max = *s.knots_u.last()?;
    for (i, row) in s.control_points.iter().enumerate() {
        let x = (Q::from_float(x_min)? * num_bigint::BigInt::from(d - i)
            + Q::from_float(x_max)? * num_bigint::BigInt::from(i))
            / num_bigint::BigInt::from(d);
        for (j, p) in row.iter().enumerate() {
            if row.len() != 2
                || Q::from_float(p[0])? != x
                || p[1] != sign * j as f64
                || s.weights[i][j] != 1.
            {
                return None;
            }
        }
    }
    let uses = &model.loops[face.outer].coedges;
    if uses.len() < 8
        || uses.iter().any(|c| {
            c.trim().is_some()
                || c.pcurve.periodic
                || !clamped(&c.pcurve.knots, c.pcurve.degree)
                || c.pcurve.weights.iter().any(|w| *w <= 0.)
        })
    {
        return None;
    }
    let split = uses.len() - 6;
    let chain = &uses[1..split];
    let first = chain.first()?.pcurve.control_points.first()?;
    let last = chain.last()?.pcurve.control_points.last()?;
    let (lo, hi) = (first[0], last[0]);
    if !(x_min < lo && lo < hi && hi < x_max) || !line(&uses[0].pcurve, &[lo, 0.], first) {
        return None;
    }
    let corners = [
        last.as_slice(),
        &[hi, 0.],
        &[x_max, 0.],
        &[x_max, 1.],
        &[x_min, 1.],
        &[x_min, 0.],
        &[lo, 0.],
    ];
    if !uses[split..]
        .iter()
        .zip(corners.windows(2))
        .all(|(c, p)| line(&c.pcurve, p[0], p[1]))
    {
        return None;
    }
    let mut lip = Q::zero();
    let mut previous = first;
    for c in chain {
        if c.pcurve.knots[1..c.pcurve.knots.len() - 1]
            .windows(c.pcurve.degree + 1)
            .any(|w| w.first() == w.last())
        {
            return None; // A discontinuous internal knot can leave a gap in the trim graph.
        }
        let pts = &c.pcurve.control_points;
        if pts.first()? != previous || pts.iter().any(|p| !(0.0..1.0).contains(&p[1])) {
            return None;
        }
        previous = pts.last()?;
        // Knot insertion forms positive-weight convex combinations of consecutive
        // poles, preserving their order in the cone |dy| <= L dx. On each
        // Bezier span the tangent is a positive sum of ordered pole differences.
        for pair in pts.windows(2) {
            let dx = Q::from_float(pair[1][0])? - Q::from_float(pair[0][0])?;
            if dx <= Q::zero() {
                return None;
            }
            lip = lip.max((Q::from_float(pair[1][1])? - Q::from_float(pair[0][1])?).abs() / dx);
        }
    }
    let f = model.faces.get(panel)?;
    let t = &f.surface;
    if t.periodic_u || t.periodic_v || !f.holes.is_empty() {
        return None;
    }
    let (co, rail) = model.loops[f.outer]
        .coedges
        .iter()
        .find_map(|c| chain.iter().find(|r| r.edge == c.edge).map(|r| (c, r)))?;
    let pc = &co.pcurve;
    if co.trim().is_some()
        || pc.periodic
        || pc.degree != 1
        || pc.weights[0] != pc.weights[1]
        || pc.control_points.len() != 2
    {
        return None;
    }
    let a = &pc.control_points[0];
    let b = &pc.control_points[1];
    let fixed = if a[0] == b[0] {
        0
    } else if a[1] == b[1] {
        1
    } else {
        return None;
    };
    let moving = 1 - fixed;
    let knots = [&t.knots_u, &t.knots_v];
    let degrees = [t.degree_u, t.degree_v];
    let sizes = [t.control_points.len(), t.control_points[0].len()];
    let k = knots[fixed];
    let n = sizes[fixed];
    if n != degrees[fixed] + 1 || !clamped(k, degrees[fixed]) {
        return None;
    }
    let front = if a[fixed] == k[0] {
        0
    } else if a[fixed] == *k.last()? {
        n - 1
    } else {
        return None;
    };
    let k = knots[moving];
    let reverse = (a[moving] > b[moving]) ^ (co.reversed != rail.reversed);
    let trim = &rail.pcurve;
    if a[moving].min(b[moving]) != k[0]
        || a[moving].max(b[moving]) != *k.last()?
        || degrees[moving] != trim.degree
        || clock(k, reverse)? != clock(&trim.knots, false)?
    {
        return None;
    }
    for j in 0..sizes[moving] {
        let at = |i| if fixed == 0 { (i, j) } else { (j, i) };
        let (u, v) = at(front);
        let base = &t.control_points[u][v];
        let w = t.weights[u][v];
        let h = if reverse { sizes[moving] - 1 - j } else { j };
        if w <= 0. || trim.weights[h] != w || trim.control_points[h] != [base[0], sign * base[1]] {
            return None;
        }
        for i in 0..n {
            let (u, v) = at(i);
            let p = &t.control_points[u][v];
            if t.weights[u][v] != w || p[0] < lo || p[0] > hi {
                return None;
            }
            if i != front {
                let dy = Q::from_float(sign * base[1])? - Q::from_float(sign * p[1])?;
                let dx = (Q::from_float(base[0])? - Q::from_float(p[0])?).abs();
                if dy <= &lip * dx {
                    return None;
                }
            }
        }
    }
    // A strictly interior x station is required for the open-slab claim.
    // Interior v values of a single Bezier span see every longitudinal pole.
    let interior_x = |p: &Vec<f64>| p[0] > lo && p[0] < hi;
    if !t.control_points.iter().flatten().all(interior_x)
        && !(sizes[moving] == degrees[moving] + 1
            && (0..n).all(|i| {
                (0..sizes[moving]).any(|j| {
                    let (u, v) = if fixed == 0 { (i, j) } else { (j, i) };
                    interior_x(&t.control_points[u][v])
                })
            }))
    {
        return None;
    }
    Some(co.edge)
}

// A straight rail may have a different parameter speed on the panel.
// Opposite Bernstein ordinates with equal weights put its midpoint at y=0.
fn symmetric_half_rail(
    surface: &nurbs_core::surface::Surface,
    end: usize,
    pc: &Curve,
    reversed: bool,
    world: &Curve,
) -> bool {
    let row = &surface.control_points[end];
    let weights = &surface.weights[end];
    let degree = surface.degree_v;
    if row.len() != degree + 1 || surface.periodic_v
        || surface.knots_v != [[0.].repeat(degree + 1), [1.].repeat(degree + 1)].concat()
        || weights.iter().any(|w| *w != weights[0] || *w <= 0.)
        || !row.windows(2).all(|p| p[0][1] < p[1][1])
        || !row.iter().zip(row.iter().rev()).all(|(p,q)| p[1] == -q[1])
    {
        return false;
    }
    let u = if end == 0 { surface.knots_u[0] } else { *surface.knots_u.last().unwrap() };
    let mut endpoints = Vec::new();
    for uv in &pc.control_points {
        if uv[0] != u { return false; }
        let y = match uv[1] {
            0. => row[0][1], 0.5 => 0., 1. => row[degree][1], _ => return false,
        };
        endpoints.push(vec![row[0][0], y, row[0][2]]);
    }
    if pc.degree != 1 || pc.periodic || pc.knots != [0.,0.,1.,1.] || pc.weights.iter().any(|w| *w <= 0.) {
        return false;
    }
    if reversed { endpoints.reverse(); }
    endpoints == world.control_points
}

/// All exact contacts project to the shared longitudinal rail or to one of
/// the listed transverse edges. The rail's spatial lift still needs a bound.
pub fn contact_carriers(model: &Model, support: usize, panel: usize) -> Option<Vec<usize>> {
    let rail = separated(model, support, panel)?;
    let a = &model.faces[support];
    let b = &model.faces[panel];
    let uses = &model.loops[a.outer].coedges;
    let panel_uses = &model.loops[b.outer].coedges;
    let sign = a.surface.control_points[0][1][1];
    let lo = uses[1].pcurve.control_points.first()?[0];
    let hi = uses[uses.len() - 7].pcurve.control_points.last()?[0];
    let mut carriers = vec![rail];
    for x in [lo, hi] {
        let poles = &b.surface.control_points;
        if !poles.iter().flatten().any(|p| p[0] == x) {
            continue;
        }
        // With positive weights, an endpoint x can only be reached in the
        // end row when every other row is strictly on the interior side.
        let end = if poles[0].iter().all(|p| p[0] == x) {
            0
        } else {
            poles.len() - 1
        };
        if !clamped(&b.surface.knots_u, b.surface.degree_u)
            || !poles[end].iter().all(|p| p[0] == x)
            || poles
                .iter()
                .enumerate()
                .any(|(i, r)| i != end && r.iter().any(|p| p[0] == x))
        {
            return None;
        }
        let z = poles[end][0][2];
        if !poles[end].iter().all(|p| p[2] == z) {
            return None;
        }
        let ymax = poles[end].iter().map(|p| sign * p[1]).fold(0., f64::max);
        // At x the support chart only contains signed y>=0. The full
        // remaining straight segment must be an owned edge on both uses.
        let shared = panel_uses.iter().find_map(|pc| {
            if pc.trim().is_some() || pc.edge == rail {
                return None;
            }
            let sc = uses.iter().find(|c| c.edge == pc.edge)?;
            let world = &model.edges[pc.edge].curve;
            let p = [x, 0., z];
            let q = [x, sign * ymax, z];
            if !(line(world, &p, &q) || line(world, &q, &p)) {
                return None;
            }
            let lift = super::graph_rail_bound::boundary_upper(
                world,
                &pc.pcurve,
                &b.surface,
                pc.reversed,
            );
            let graph = super::graph_rail_bound::upper(world, &sc.pcurve, &a.surface, sc.reversed)?;
            (graph == 0. && (lift == Some(0.) || symmetric_half_rail(&b.surface, end, &pc.pcurve, pc.reversed, world))).then_some(pc.edge)
        })?;
        carriers.push(shared);
    }
    Some(carriers)
}

/// If y has opposite strict signs inside two support charts, their common
/// points must lie on v=0. Identify every retained part of that boundary.
pub fn opposed_support_edges(model: &Model, a: usize, b: usize) -> Option<Vec<usize>> {
    fn boundary(model: &Model, face: usize, sign: f64) -> Option<Vec<usize>> {
        let f = model.faces.get(face)?;
        let s = &f.surface;
        if s.periodic_v
            || s.degree_v != 1
            || s.knots_v != [0., 0., 1., 1.]
            || s.control_points
                .iter()
                .any(|row| row.len() != 2 || row[0][1] != 0. || sign * row[1][1] <= 0.)
            || s.weights.iter().flatten().any(|w| *w <= 0.)
        {
            return None;
        }
        let mut base = Vec::new();
        let mut intervals = Vec::new();
        let mut ends = Vec::new();
        for wire in std::iter::once(&f.outer).chain(&f.holes) {
            let uses = &model.loops[*wire].coedges;
            for (i, c) in uses.iter().enumerate() {
                let pc = &c.pcurve;
                let pts = &pc.control_points;
                let last = pts.len() - 1;
                if c.trim().is_some()
                    || pc.periodic
                    || !clamped(&pc.knots, pc.degree)
                    || pc.weights.iter().any(|w| *w <= 0.)
                    || pts.iter().any(|p| p[1] < 0.)
                    || pts[last] != uses[(i + 1) % uses.len()].pcurve.control_points[0]
                {
                    return None;
                }
                if pts.iter().all(|p| p[1] > 0.) {
                    continue;
                }
                if pts.iter().all(|p| p[1] == 0.) {
                    if pc.degree != 1 || pts.len() != 2 {
                        return None;
                    }
                    let edge = &model.edges[c.edge].curve;
                    if super::graph_rail_bound::boundary_upper(edge, pc, s, c.reversed)? != 0. {
                        return None;
                    }
                    base.push(c.edge);
                    intervals.push((pts[0][0].min(pts[last][0]), pts[0][0].max(pts[last][0])));
                } else {
                    // On an open single Bezier span all basis functions
                    // are positive, so only endpoint zeros can survive.
                    if pts.len() != pc.degree + 1 {
                        return None;
                    }
                    for j in [0, last] {
                        if pts[j][1] == 0. {
                            ends.push(pts[j][0]);
                        }
                    }
                }
            }
        }
        if base.is_empty()
            || !ends
                .iter()
                .all(|x| intervals.iter().any(|(l, h)| l <= x && x <= h))
        {
            return None;
        }
        base.sort_unstable();
        base.dedup();
        Some(base)
    }
    let sign = model.faces.get(a)?.surface.control_points.first()?.get(1)?[1].signum();
    if sign == 0. {
        return None;
    }
    let left = boundary(model, a, sign)?;
    (left == boundary(model, b, -sign)?).then_some(left)
}
