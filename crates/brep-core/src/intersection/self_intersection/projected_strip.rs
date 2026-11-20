//! Open-slab XY separation for a monotone polynomial strip on a trimmed graph.
//! End slices and spatial coincidence of the shared rail are separate obligations.
use crate::Model;
use num_rational::BigRational as Q;
use nurbs_core::surface::Surface;

fn bezier(s: &Surface) -> bool {
    !s.periodic_u
        && !s.periodic_v
        && s.weights.iter().flatten().all(|w| *w == 1.)
        && [(&s.knots_u, s.degree_u), (&s.knots_v, s.degree_v)]
            .iter()
            .all(|(k, d)| {
                let n = d + 1;
                k.len() == 2 * n
                    && k[0] < k[n]
                    && k[..n].iter().all(|x| *x == k[0])
                    && k[n..].iter().all(|x| *x == k[n])
            })
}

fn graph_xy(s: &Surface, sign: f64) -> Option<()> {
    if !bezier(s) || s.degree_v != 1 {
        return None;
    }
    let a = Q::from_float(s.knots_u[0])?;
    let width = Q::from_float(*s.knots_u.last()?)? - &a;
    for (i, row) in s.control_points.iter().enumerate() {
        let x = &a + &width * Q::new(i.into(), s.degree_u.into());
        for (j, p) in row.iter().enumerate() {
            if Q::from_float(p[0])? != x || sign * p[1] != s.knots_v[j * 2] {
                return None;
            }
        }
    }
    Some(())
}

/// On a validated model, certify disjoint open face interiors in the strip's
/// open x range. Returns the persistent topology's rail index on success.
pub fn open_slab(model: &Model, support: usize, strip: usize) -> Option<usize> {
    model.validate().ok()?;
    if support == strip {
        return None;
    }
    let a = model.faces.get(support)?;
    let b = model.faces.get(strip)?;
    if !a.holes.is_empty() || !b.holes.is_empty() || !bezier(&b.surface) {
        return None;
    }
    let pts = &b.surface.control_points;
    if !pts.windows(2).all(|r| r[0][0][0] < r[1][0][0])
        || !pts
            .iter()
            .all(|r| r.iter().all(|p| p[0] == r[0][0]) && r.windows(2).all(|p| p[0][1] < p[1][1]))
    {
        return None;
    }
    let lo = pts.first()?[0][0];
    let hi = pts.last()?[0][0];
    let uses = &model.loops[a.outer].coedges;
    let panel = &model.loops[b.outer].coedges;
    if uses.iter().chain(panel).any(|c| {
        c.trim().is_some() || c.pcurve.periodic || c.pcurve.weights.iter().any(|w| *w <= 0.)
    }) {
        return None;
    }
    for co in panel {
        let pc = &co.pcurve;
        if pc.degree != 1 || pc.control_points.len() != 2 || pc.weights != [1., 1.] {
            continue;
        }
        let p = &pc.control_points[0];
        let q = &pc.control_points[1];
        if p[1] != q[1]
            || p[0].min(q[0]) != b.surface.knots_u[0]
            || p[0].max(q[0]) != *b.surface.knots_u.last()?
        {
            continue;
        }
        let (j, sign) = if p[1] == b.surface.knots_v[0] {
            (0, -1.)
        } else if p[1] == *b.surface.knots_v.last()? {
            (b.surface.degree_v, 1.)
        } else {
            continue;
        };
        if graph_xy(&a.surface, sign).is_none() {
            continue;
        }
        let rail = uses.iter().find(|c| c.edge == co.edge)?;
        let uv = &rail.pcurve;
        if uv.degree != b.surface.degree_u
            || uv.control_points.len() != pts.len()
            || uv.weights.iter().any(|w| *w != 1.)
            || uv.knots.len() != 2 * pts.len()
            || !uv.knots[..pts.len()].iter().all(|x| *x == uv.knots[0])
            || !uv.knots[pts.len()..]
                .iter()
                .all(|x| *x == uv.knots[pts.len()])
        {
            continue;
        }
        let reversed = (q[0] < p[0]) ^ (rail.reversed != co.reversed);
        if !uv.control_points.iter().enumerate().all(|(i, p)| {
            let xyz = &pts[if reversed { pts.len() - 1 - i } else { i }][j];
            p[0] == xyz[0] && p[1] == sign * xyz[1]
        }) {
            continue;
        }
        let vmax = uv
            .control_points
            .iter()
            .map(|p| p[1])
            .fold(f64::NEG_INFINITY, f64::max);
        let mut far = 0;
        for other in uses {
            if std::ptr::eq(other, rail) {
                continue;
            }
            let curve = &other.pcurve;
            let row = &curve.control_points;
            if row.iter().all(|p| p[0] <= lo) || row.iter().all(|p| p[0] >= hi) {
                continue;
            }
            if curve.degree != 1
                || row.len() != 2
                || row[0][1] != row[1][1]
                || row[0][1] <= vmax
                || row[0][0].min(row[1][0]) > lo
                || row[0][0].max(row[1][0]) < hi
            {
                return None;
            }
            far += 1;
        }
        if far == 1 {
            return Some(co.edge);
        }
    }
    None
}

/// Identify the rail vertex on the high-x slice and measure the exact height
/// discrepancy from the support graph. A nonzero gap is retained verbatim.
pub fn right_endpoint_gap(model: &Model, support: usize, strip: usize) -> Option<(usize, Q)> {
    let rail = open_slab(model, support, strip)?;
    let face = &model.faces[support];
    let surface = &face.surface;
    if surface.knots_v != [0., 0., 1., 1.] {
        return None;
    }
    let positive = graph_xy(surface, 1.).is_some();
    let row = model.faces[strip].surface.control_points.last()?;
    let end = if positive { row.last()? } else { row.first()? };
    let v = if positive { end[1] } else { -end[1] };
    if !(0.0..1.0).contains(&v) {
        return None;
    }
    for co in &model.loops[face.outer].coedges {
        let points = &co.pcurve.control_points;
        if points.iter().all(|p| p[1] == 1.)
            || points.iter().all(|p| p[0] < end[0])
            || points.iter().all(|p| p[0] > end[0])
        {
            continue;
        }
        if points.iter().any(|p| p[0] < end[0]) && points.iter().any(|p| p[0] > end[0]) {
            return None;
        }
        let mut hits = points.iter().enumerate().filter(|(_, p)| p[0] == end[0]);
        let (i, p) = hits.next()?;
        if hits.next().is_some() || (i != 0 && i + 1 != points.len()) || p[1] != v {
            return None;
        }
    }
    let vertex = model.edges[rail]
        .vertices
        .iter()
        .copied()
        .find(|i| end.as_slice() == model.vertices[*i].point)?;
    let a = Q::from_float(surface.knots_u[0])?;
    let t = (Q::from_float(end[0])? - &a) / (Q::from_float(*surface.knots_u.last()?)? - a);
    let one = Q::from_integer(1.into());
    if t < Q::from_integer(0.into()) || t > one {
        return None;
    }
    let v = Q::from_float(v)?;
    let mut z: Vec<Q> = surface
        .control_points
        .iter()
        .map(|r| Some((&one - &v) * Q::from_float(r[0][2])? + &v * Q::from_float(r[1][2])?))
        .collect::<Option<_>>()?;
    for n in (1..z.len()).rev() {
        for i in 0..n {
            z[i] = (&one - &t) * &z[i] + &t * &z[i + 1];
        }
    }
    Some((vertex, &z[0] - Q::from_float(end[2])?))
}

/// World-space slope bound for a single increasing trim graph. The caller
/// must separately establish which side of the graph contains material.
pub fn trim_graph_slope(s: &Surface, curves: &[&nurbs_core::curve::Curve]) -> Option<Q> {
    use num_traits::{Signed, Zero};
    s.validate().ok()?;
    let degree = s.degree_u;
    let n = degree + 1;
    if curves.is_empty()
        || degree == 0
        || s.periodic_u
        || s.periodic_v
        || s.control_points.len() != n
        || s.degree_v != 1
        || s.knots_v != [0., 0., 1., 1.]
        || !s.knots_u[..n].iter().all(|u| *u == s.knots_u[0])
        || !s.knots_u[n..].iter().all(|u| *u == s.knots_u[n])
    {
        return None;
    }
    let lo = Q::from_float(s.knots_u[0])?;
    let width = Q::from_float(s.knots_u[n])? - &lo;
    let weights = &s.weights[0];
    if weights.len() != 2 || weights.iter().any(|&w| w <= 0.) {
        return None;
    }
    let sign = *s.control_points[0][1].get(1)?;
    if sign.abs() != 1. {
        return None;
    }
    for (i, row) in s.control_points.iter().enumerate() {
        let x = &lo + &width * Q::new(i.into(), degree.into());
        if &s.weights[i] != weights
            || row.iter().enumerate().any(|(j, p)| {
                Q::from_float(p[0]).as_ref() != Some(&x) || p.get(1) != Some(&(sign * j as f64))
            })
        {
            return None;
        }
    }
    let mut slope = Q::zero();
    let mut previous = None;
    for &curve in curves {
        curve.validate().ok()?;
        let d = curve.degree;
        let p = &curve.control_points;
        let knots = &curve.knots;
        if curve.periodic
            || d == 0
            || p[0].len() != 2
            || curve.weights.iter().any(|&w| w <= 0.)
            || !knots[..=d].iter().all(|t| *t == knots[0])
            || !knots[p.len()..].iter().all(|t| *t == knots[p.len()])
            || knots[1..knots.len() - 1]
                .windows(d + 1)
                .any(|w| w[0] == w[d])
            || previous.is_some_and(|last| last != &p[0])
            || p.iter().any(|v| v[1] <= 0. || v[1] >= 1.)
        {
            return None;
        }
        for pair in p.windows(2) {
            let dx = Q::from_float(pair[1][0])? - Q::from_float(pair[0][0])?;
            if dx <= Q::zero() {
                return None;
            }
            slope = slope.max((Q::from_float(pair[1][1])? - Q::from_float(pair[0][1])?).abs() / dx);
        }
        previous = p.last();
    }
    // d(w1*v / (w0*(1-v)+w1*v))/dv is bounded by the larger weight ratio.
    Some(
        slope * Q::from_float(weights[0].max(weights[1]))?
            / Q::from_float(weights[0].min(weights[1]))?,
    )
}

/// Upper bound on world displacement per unit of signed inward separation
/// from a Lipschitz graph. Equal transverse weight profiles preserve the
/// running rail parameter throughout the tensor-product blend.
pub fn rail_excursion_ratio(
    panel: &Surface,
    fixed: usize,
    high: bool,
    sign: i8,
    slope: &Q,
) -> Option<Q> {
    use num_traits::{Signed, Zero};
    panel.validate().ok()?;
    if fixed > 1
        || ![-1, 1].contains(&sign)
        || slope.is_negative()
        || panel.periodic_u
        || panel.periodic_v
        || panel.control_points[0][0].len() != 3
    {
        return None;
    }
    let sizes = [panel.control_points.len(), panel.control_points[0].len()];
    let (knots, degree) = if fixed == 0 {
        (&panel.knots_u, panel.degree_u)
    } else {
        (&panel.knots_v, panel.degree_v)
    };
    if degree == 0
        || !knots[..=degree].iter().all(|t| *t == knots[0])
        || !knots[sizes[fixed]..]
            .iter()
            .all(|t| *t == knots[sizes[fixed]])
    {
        return None;
    }
    let front = if high { sizes[fixed] - 1 } else { 0 };
    let at = |i, j| if fixed == 0 { (i, j) } else { (j, i) };
    let mut margin: Option<Q> = None;
    let mut excursion = Q::zero();
    for i in (0..sizes[fixed]).filter(|&i| i != front) {
        for j in 0..sizes[1 - fixed] {
            let (a, b) = at(front, j);
            let (u, v) = at(i, j);
            if panel.weights[u][v] <= 0. || panel.weights[u][v] != panel.weights[a][b] {
                return None;
            }
            let difference = |k: usize| {
                Some(
                    Q::from_float(panel.control_points[a][b][k])?
                        - Q::from_float(panel.control_points[u][v][k])?,
                )
            };
            let dx = difference(0)?.abs();
            let dy = difference(1)?;
            let inward = if sign > 0 { dy.clone() } else { -&dy };
            let lower = inward - slope * &dx;
            if lower <= Q::zero() {
                return None;
            }
            margin = Some(margin.map_or_else(|| lower.clone(), |m| m.min(lower.clone())));
            excursion = excursion.max(dx + dy.abs() + difference(2)?.abs());
        }
    }
    Some(excursion / margin?)
}

/// For a monotone trim chain returning along the far rectangle boundary,
/// certify which side survives and locate contacts on the two terminal planes.
/// The open-slab distance to the longitudinal rail is a separate obligation.
pub fn retained_graph_ends(
    model: &Model,
    support: usize,
    panel: usize,
    rail: usize,
) -> Option<Vec<usize>> {
    let face = model.faces.get(support)?;
    let strip = model.faces.get(panel)?;
    if !face.holes.is_empty() || !strip.holes.is_empty() || support == panel {
        return None;
    }
    let uses = &model.loops.get(face.outer)?.coedges;
    let other = &model.loops.get(strip.outer)?.coedges;
    if uses.len() < 8 || uses.iter().chain(other).any(|c| c.trim().is_some()) {
        return None;
    }
    let tail = uses.len() - 6;
    let chain = &uses[1..tail];
    if !chain.iter().any(|c| c.edge == rail) || !other.iter().any(|c| c.edge == rail) {
        return None;
    }
    let curves = chain.iter().map(|c| &c.pcurve).collect::<Vec<_>>();
    trim_graph_slope(&face.surface, &curves)?;
    let first = curves.first()?.control_points.first()?;
    let last = curves.last()?.control_points.last()?;
    let (lo, hi) = (first[0], last[0]);
    let knots = &face.surface.knots_u;
    let (xmin, xmax) = (knots[0], *knots.last()?);
    if !(xmin < lo && lo < hi && hi < xmax) {
        return None;
    }
    let corners = [
        [lo, first[1]],
        [lo, 0.],
        [xmin, 0.],
        [xmin, 1.],
        [xmax, 1.],
        [xmax, 0.],
        [hi, 0.],
        [hi, last[1]],
    ];
    for (co, ends) in std::iter::once(&uses[0])
        .chain(uses[tail..].iter().rev())
        .zip(corners.windows(2))
    {
        let c = &co.pcurve;
        if c.periodic
            || c.weights.iter().any(|w| *w <= 0.)
            || c.control_points.first()?.as_slice() != ends[1]
            || c.control_points.last()?.as_slice() != ends[0]
            || c.knots[..=c.degree].iter().any(|k| *k != c.knots[0])
            || c.knots[c.control_points.len()..]
                .iter()
                .any(|k| *k != *c.knots.last().unwrap())
            || c.control_points.iter().any(|p| {
                (0..2)
                    .any(|i| p[i] < ends[0][i].min(ends[1][i]) || p[i] > ends[0][i].max(ends[1][i]))
            })
        {
            return None;
        }
    }
    let s = &strip.surface;
    if s.weights.iter().flatten().any(|w| *w <= 0.)
        || s.control_points
            .iter()
            .flatten()
            .any(|p| p.len() != 3 || p[0] < lo || p[0] > hi)
    {
        return None;
    }
    let sign = face.surface.control_points[0][1][1];
    let mut carriers = Vec::new();
    for x in [lo, hi] {
        let mut poles = s.control_points.iter().flatten().filter(|p| p[0] == x);
        let Some(first) = poles.next() else { continue };
        let z = first[2];
        let mut ymax = sign * first[1];
        for p in poles {
            if p[2] != z {
                return None;
            }
            ymax = ymax.max(sign * p[1]);
        }
        if ymax <= 0. {
            return None;
        }
        let endpoints = [[x, 0., z], [x, sign * ymax, z]];
        let mut candidates = other
            .iter()
            .filter(|co| co.edge != rail && uses.iter().any(|c| c.edge == co.edge))
            .filter_map(|co| {
                let c = &model.edges.get(co.edge)?.curve;
                let p = &c.control_points;
                (c.degree == 1
                    && !c.periodic
                    && p.len() == 2
                    && c.weights.iter().all(|w| *w > 0.)
                    && c.knots == [c.knots[0], c.knots[0], c.knots[3], c.knots[3]]
                    && ((p[0] == endpoints[0] && p[1] == endpoints[1])
                        || (p[1] == endpoints[0] && p[0] == endpoints[1])))
                    .then_some(co.edge)
            });
        carriers.push(candidates.next()?);
        if candidates.next().is_some() {
            return None;
        }
    }
    Some(carriers)
}

pub mod rail_bounds;

/// Recompute a contact tube from the saved topology and original spline poles.
pub(super) fn contact_tube(
    model: &Model,
    support: usize,
    panel: usize,
) -> Option<(Vec<usize>, f64)> {
    use num_traits::ToPrimitive;
    let face = &model.faces[support];
    let other = &model.faces[panel];
    let uses = &model.loops[face.outer].coedges;
    let panel_uses = &model.loops[other.outer].coedges;
    if !(8..=32).contains(&uses.len()) || panel_uses.len() > 16 {
        return None;
    }
    let bounded = |c: &nurbs_core::curve::Curve| c.degree <= 16 && c.control_points.len() <= 128;
    for f in [face, other] {
        let s = &f.surface;
        if s.degree_u > 16
            || s.degree_v > 16
            || s.control_points.len() > 128
            || s.control_points[0].len() > 128
        {
            return None;
        }
    }
    if uses
        .iter()
        .chain(panel_uses)
        .any(|c| !bounded(&c.pcurve) || c.trim().is_some())
    {
        return None;
    }
    let chain = &uses[1..uses.len() - 6];
    let curves = chain.iter().map(|c| &c.pcurve).collect::<Vec<_>>();
    let slope = trim_graph_slope(&face.surface, &curves)?;
    let mut shared = chain.iter().flat_map(|c| {
        panel_uses
            .iter()
            .filter(move |co| co.edge == c.edge)
            .map(move |co| (c, co))
    });
    let (c, co) = shared.next()?;
    if shared.next().is_some() || !bounded(&model.edges[c.edge].curve) {
        return None;
    }
    let pc = &co.pcurve;
    if pc.degree != 1 || pc.control_points.len() != 2 || pc.weights[0] != pc.weights[1] {
        return None;
    }
    let a = &pc.control_points[0];
    let b = &pc.control_points[1];
    let axis = if a[0] == b[0] {
        0
    } else if a[1] == b[1] {
        1
    } else {
        return None;
    };
    let moving = 1 - axis;
    let s = &other.surface;
    let knots = [&s.knots_u, &s.knots_v];
    let clock = knots[moving];
    if a[moving].min(b[moving]) != clock[0] || a[moving].max(b[moving]) != *clock.last()? {
        return None;
    }
    let far = a[axis] != knots[axis][0];
    if far && a[axis] != *knots[axis].last()? {
        return None;
    }
    let sign = face.surface.control_points[0][1][1];
    let ratio = rail_excursion_ratio(s, axis, far, sign as i8, &slope)?;
    let mut ends = retained_graph_ends(model, support, panel, c.edge)?;
    let sizes = [s.control_points.len(), s.control_points[0].len()];
    let idx = if far { sizes[axis] - 1 } else { 0 };
    let mut points = Vec::new();
    let mut weights = Vec::new();
    for i in 0..sizes[moving] {
        let (u, v) = if axis == 0 { (idx, i) } else { (i, idx) };
        points.push(s.control_points[u][v].clone());
        weights.push(s.weights[u][v]);
    }
    let rail = nurbs_core::curve::Curve {
        degree: [s.degree_u, s.degree_v][moving],
        knots: clock.clone(),
        control_points: points,
        weights,
        periodic: false,
    };
    let [dx, dy] = rail_bounds::projected_errors(
        &rail,
        (b[moving] < a[moving]) ^ (c.reversed != co.reversed),
        &c.pcurve,
        &face.surface.weights[0],
        sign,
    )?;
    let world = rail_bounds::boundary_upper(&model.edges[c.edge].curve, pc, s, co.reversed)?;
    let upper = Q::from_float(world)? + ratio * (dy + slope * dx);
    let mut reported = upper.to_f64()?;
    if Q::from_float(reported)? < upper {
        reported = reported.next_up();
    }
    if reported > model.tolerance_mm {
        return None;
    }
    ends.insert(0, c.edge);
    Some((ends, reported))
}
