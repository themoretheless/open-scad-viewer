//! Curves on a carrier, and two arcs of one circle that become one.
use super::*;
use crate::Edge;
use crate::features::direct_edit::dist;
use crate::features::direct_edit::replace::project_parameter;
use nurbs_core::curve_pullback::{Limits, project};
use nurbs_core::curve_surface_agreement::{Status, verify};
use nurbs_core::surface::Surface;

pub(super) fn passes(curve: &Curve, at: V3, near: f64) -> Result<bool> {
    let t = project_parameter(curve, at)?;
    Ok(dist(xyz(&curve.evaluate(t)?.point), at) <= near)
}

/// The trim curve of an edge between two known places, proven on the whole edge.
pub(super) fn written(
    curve: &Curve,
    surface: &Surface,
    ends: [[f64; 2]; 2],
    tolerance: f64,
) -> Result<Option<Curve>> {
    let good = |p: &Curve| -> Result<bool> {
        let proof = verify(curve, p, surface, false, 0.5 * tolerance, 4096)?;
        Ok(proof.status == Status::WithinTolerance)
    };
    let mut line = ends;
    let small = |k: usize| (ends[0][k] - ends[1][k]).abs() <= 1e-12;
    for k in 0..2 {
        if small(k) {
            line[1][k] = line[0][k];
        }
    }
    if let Some(plain) = plain(curve, surface, line)?
        && good(&plain)?
    {
        return Ok(Some(plain));
    }
    let limits = Limits {
        tolerance: 0.5 * tolerance,
        max_segments: 256,
        max_iterations: 32,
        agreement_cells: 100_000,
    };
    let Some(mut found) = project(curve, surface, limits)?.pcurve else {
        return Ok(None);
    };
    let last = found.control_points.len() - 1;
    found.control_points[0] = ends[0].to_vec();
    found.control_points[last] = ends[1].to_vec();
    Ok(good(&found)?.then_some(found))
}

/// The trim curve that an edge had on a face, moved and stretched to its places on a larger
/// one. This is right where both faces run alike around the carrier.
pub(super) fn moved(
    curve: &Curve,
    old: &Curve,
    surface: &Surface,
    ends: [[f64; 2]; 2],
    tolerance: f64,
) -> Result<Option<Curve>> {
    let last = old.control_points.len() - 1;
    for swap in [false, true] {
        let from = |k: usize, i: usize| old.control_points[i][if swap { 1 - k } else { k }];
        let span = [0, 1].map(|k| from(k, last) - from(k, 0));
        if span.iter().any(|d| d.abs() <= 1e-9) {
            return Ok(None);
        }
        let mut found = old.clone();
        for (i, p) in found.control_points.iter_mut().enumerate() {
            *p = (0..2)
                .map(|k| {
                    let share = (from(k, i) - from(k, 0)) / span[k];
                    ends[0][k] + share * (ends[1][k] - ends[0][k])
                })
                .collect();
        }
        found.control_points[last] = ends[1].to_vec();
        let proof = verify(curve, &found, surface, false, 0.5 * tolerance, 100_000)?;
        if proof.status == Status::WithinTolerance {
            return Ok(Some(found));
        }
    }
    Ok(None)
}

/// The straight trim curve on the clock of an edge. Its weights let it run at another
/// pace, as an arc does along a wider one; along a row it changes pace at every knot.
fn plain(curve: &Curve, surface: &Surface, [a, b]: [[f64; 2]; 2]) -> Result<Option<Curve>> {
    let point = |t: f64| -> Result<V3> { Ok(xyz(&curve.evaluate(t)?.point)) };
    let lift = |q: [f64; 2]| -> Result<V3> { Ok(xyz(&surface.evaluate(q[0], q[1])?.point)) };
    let clock = curve.domain();
    let mut stops = vec![(clock[0], a)];
    if let Some(k) = (0..2).find(|&k| a[1 - k] == b[1 - k]) {
        let mut inner = [&surface.knots_u, &surface.knots_v][k].clone();
        inner.dedup();
        inner.retain(|&u| u > a[k].min(b[k]) + 1e-9 && u < a[k].max(b[k]) - 1e-9);
        if a[k] > b[k] {
            inner.reverse();
        }
        let along = sub(lift(b)?, lift(a)?);
        for u in inner {
            let mut on = a;
            on[k] = u;
            let goal = dot(along, lift(on)?);
            let t = crossing(clock, |t| Ok(dot(along, point(t)?) < goal))?;
            stops.push((t, on));
        }
    }
    stops.push((clock[1], b));
    let mut weights = vec![1.];
    for pair in stops.windows(2) {
        let [(t0, p), (t1, q)] = [pair[0], pair[1]];
        let along = sub(lift(q)?, lift(p)?);
        let goal = dot(along, point(0.5 * (t0 + t1))?);
        let at = |s: f64| [0, 1].map(|k| p[k] + s * (q[k] - p[k]));
        let s = crossing([0., 1.], |s| Ok(dot(along, lift(at(s))?) < goal))?;
        if t1 <= t0 || !(1e-6..=1. - 1e-6).contains(&s) {
            return Ok(None);
        }
        let ratio = s / (1. - s);
        let ratio = if (ratio - 1.).abs() <= 1e-9 {
            1.
        } else {
            ratio
        };
        weights.push(weights[weights.len() - 1] * ratio);
    }
    let times = stops.iter().map(|s| s.0);
    Ok(Some(Curve {
        degree: 1,
        knots: [clock[0]]
            .into_iter()
            .chain(times)
            .chain([clock[1]])
            .collect(),
        control_points: stops.iter().map(|s| s.1.to_vec()).collect(),
        weights,
        periodic: false,
    }))
}

/// Where a condition that holds at the start ends.
fn crossing([mut low, mut high]: [f64; 2], holds: impl Fn(f64) -> Result<bool>) -> Result<f64> {
    for _ in 0..60 {
        let t = 0.5 * (low + high);
        if holds(t)? {
            low = t;
        } else {
            high = t;
        }
    }
    Ok(0.5 * (low + high))
}

/// Middle and radius of the circle of an arc.
fn circle(curve: &Curve, near: f64) -> Result<Option<(V3, f64)>> {
    if curve.degree != 2 || curve.periodic {
        return Ok(None);
    }
    let [a, b, c] = places(curve)?;
    let (ab, ac) = (sub(b, a), sub(c, a));
    let n = cross(ab, ac);
    let nn = dot(n, n);
    if nn <= 0. || dot(ac, ac) <= 0. {
        return Ok(None);
    }
    let to = add(
        scale(cross(n, ab), dot(ac, ac)),
        scale(cross(ac, n), dot(ab, ab)),
    );
    let middle = add(a, scale(to, 0.5 / nn));
    let radius = norm(sub(a, middle));
    let [t0, t1] = curve.domain();
    let steps = 8 * curve.control_points.len();
    for k in 0..=steps {
        let t = t0 + (t1 - t0) * k as f64 / steps as f64;
        let d = sub(xyz(&curve.evaluate(t.min(t1))?.point), middle);
        let off = dot(d, n) / nn.sqrt();
        if (norm(d) - radius).abs() > near || off.abs() > near {
            return Ok(None);
        }
    }
    Ok(Some((middle, radius)))
}

/// Join the two arcs of one circle that go on through a corner of no other edge.
/// The second one keeps no use. The new arc has the `widest` angle at most.
pub(super) fn bend(model: &mut Model, corner: usize, widest: f64) -> Result<()> {
    let near = 0.1 * model.tolerance_mm;
    let Some(pair) = corners(model, corner) else {
        return Ok(());
    };
    let [one, two] = pair;
    let far = pair.map(|e| {
        let [a, b] = model.edges[e].vertices;
        if a == corner { b } else { a }
    });
    let sound = pair.iter().all(|&e| {
        let edge = &model.edges[e];
        !edge.degenerate && edge.vertices[0] != edge.vertices[1]
    });
    if !sound || far[0] == far[1] {
        return Ok(());
    }
    let [Some((middle, radius)), Some((other, _))] = [
        circle(&model.edges[one].curve, near)?,
        circle(&model.edges[two].curve, near)?,
    ] else {
        return Ok(());
    };
    let [pa, pb, p] = [far[0], far[1], corner].map(|v| model.vertices[v].point);
    let rays = [pa, p, pb].map(|q| sub(q, middle));
    let turn = |a: V3, b: V3| norm(cross(a, b)).atan2(dot(a, b));
    let angle = turn(rays[0], rays[1]) + turn(rays[1], rays[2]);
    // The second arc goes on where the first one ends.
    let whole = turn(rays[0], rays[2]);
    if dist(middle, other) > near || angle > widest + 1e-6 || (whole - angle).abs() * radius > near
    {
        return Ok(());
    }
    let w = (0.5 * whole).cos();
    let top = scale(add(rays[0], rays[2]), 0.5 / (w * w));
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![pa.to_vec(), add(middle, top).to_vec(), pb.to_vec()],
        weights: vec![1., w, 1.],
        periodic: false,
    };
    let mut written_loops = Vec::new();
    let mut wide = Vec::new();
    for (l, wire) in model.loops.iter().enumerate() {
        let n = wire.coedges.len();
        let own = |i: &usize| pair.contains(&wire.coedges[*i].edge);
        let uses: Vec<usize> = (0..n).filter(own).collect();
        if uses.is_empty() {
            continue;
        }
        let comes = |i: &&usize| {
            let c = &wire.coedges[**i];
            model.edges[c.edge].vertices[usize::from(!c.reversed)] == corner
        };
        let Some(&i) = uses.iter().find(comes) else {
            return Ok(());
        };
        let j = (i + 1) % n;
        let (come, go) = (&wire.coedges[i], &wire.coedges[j]);
        if uses.len() != 2 || !uses.contains(&j) || come.trim().is_some() || go.trim().is_some() {
            return Ok(());
        }
        let Some(f) = (model.faces.iter()).position(|f| wires(f).any(|w| w == l)) else {
            return Ok(());
        };
        let face = &model.faces[f];
        let back = come.edge != one;
        let ends = [
            come.pcurve.evaluate(come.pcurve.domain()[0])?.point,
            go.pcurve.evaluate(go.pcurve.domain()[1])?.point,
        ];
        let [first, last] = ends.map(|p| [p[0], p[1]]);
        let ends = if back { [last, first] } else { [first, last] };
        let pcurve = match on_plane(&curve, &face.surface) {
            Some(p) => {
                // The top of an arc may lie beyond the patch between its old ends.
                let surface = widened(&face.surface, &p);
                let proof = verify(&curve, &p, &surface, false, 0.5 * model.tolerance_mm, 4096)?;
                if proof.status != Status::WithinTolerance {
                    return Ok(());
                }
                wide.push((f, surface));
                p
            }
            None => match written(&curve, &face.surface, ends, model.tolerance_mm)? {
                Some(p) => p,
                None => return Ok(()),
            },
        };
        let pcurve = if back { pcurve.reverse()? } else { pcurve };
        let mut coedges = wire.coedges.clone();
        coedges[i] = Coedge::new(one, back, pcurve);
        coedges.remove(j);
        written_loops.push((l, Loop { coedges }));
    }
    for (f, surface) in wide {
        model.faces[f].surface = surface;
    }
    for (l, wire) in written_loops {
        model.loops[l] = wire;
    }
    model.edges[one] = Edge {
        vertices: far,
        curve,
        ..model.edges[one].clone()
    };
    Ok(())
}

/// A plane continued to the poles of a trim curve, with the parameters it has.
fn widened(surface: &Surface, pcurve: &Curve) -> Surface {
    let mut out = surface.clone();
    let reach = |k: usize, [a, b]: [f64; 2]| {
        let all = || pcurve.control_points.iter().map(|p| p[k]);
        let more = 1e-3 * (b - a);
        let (low, high) = (all().fold(a, f64::min), all().fold(b, f64::max));
        [
            if low < a { low - more } else { a },
            if high > b { high + more } else { b },
        ]
    };
    let old = [
        [surface.knots_u[1], surface.knots_u[2]],
        [surface.knots_v[1], surface.knots_v[2]],
    ];
    let new = [reach(0, old[0]), reach(1, old[1])];
    if new == old {
        return out;
    }
    let net = &surface.control_points;
    let (o, u, v) = (xyz(&net[0][0]), xyz(&net[1][0]), xyz(&net[0][1]));
    for (i, row) in out.control_points.iter_mut().enumerate() {
        for (j, p) in row.iter_mut().enumerate() {
            let share = |k: usize, at: usize| (new[k][at] - old[k][0]) / (old[k][1] - old[k][0]);
            let along = add(scale(sub(u, o), share(0, i)), scale(sub(v, o), share(1, j)));
            *p = add(o, along).to_vec();
        }
    }
    out.knots_u = [new[0][0], new[0][0], new[0][1], new[0][1]].to_vec();
    out.knots_v = [new[1][0], new[1][0], new[1][1], new[1][1]].to_vec();
    out
}

/// The trim curve in a plane written as a parallelogram.
pub(super) fn on_plane(curve: &Curve, surface: &Surface) -> Option<Curve> {
    let net = &surface.control_points;
    if surface.degree_u != 1 || surface.degree_v != 1 || net.len() != 2 || net[0].len() != 2 {
        return None;
    }
    let w = &surface.weights;
    let p = |i: usize, j: usize| xyz(&net[i][j]);
    let (u, v) = (sub(p(1, 0), p(0, 0)), sub(p(0, 1), p(0, 0)));
    let skew = norm(sub(add(u, v), sub(p(1, 1), p(0, 0))));
    if skew > 1e-12 * (norm(u) + norm(v)) || w.iter().flatten().any(|x| *x != w[0][0]) {
        return None;
    }
    let (uu, uv, vv) = (dot(u, u), dot(u, v), dot(v, v));
    let det = uu * vv - uv * uv;
    if det <= 1e-12 * uu * vv {
        return None;
    }
    let ranges = [
        [surface.knots_u[1], surface.knots_u[2]],
        [surface.knots_v[1], surface.knots_v[2]],
    ];
    let mut out = curve.clone();
    for q in &mut out.control_points {
        let d = sub(xyz(q), p(0, 0));
        let (a, b) = (dot(d, u), dot(d, v));
        let at = [(vv * a - uv * b) / det, (uu * b - uv * a) / det];
        *q = [0, 1]
            .map(|k| ranges[k][0] + at[k] * (ranges[k][1] - ranges[k][0]))
            .to_vec();
    }
    Some(out)
}
