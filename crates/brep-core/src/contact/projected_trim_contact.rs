//! Exact affine chart projections separate trims even on different carriers.
use super::same_support_contact::{self as common, Contact, Polygon, Work};
use crate::Model;
use num_rational::BigRational as Q;
use num_traits::{Signed, ToPrimitive, Zero};
use nurbs_core::surface::Surface;
#[derive(Clone, Debug)]
pub struct Certificate {
    pub faces: [usize; 2],
    pub axes: [usize; 2],
    pub determinant_signs: [i8; 2],
    pub contact: Contact,
    pub cells: usize,
}
impl Certificate {
    pub fn edge(&self) -> Option<usize> {
        if let Contact::Edge(e) = self.contact {
            Some(e)
        } else {
            None
        }
    }
    pub fn vertex(&self) -> Option<usize> {
        if let Contact::Vertex(v) = self.contact {
            Some(v)
        } else {
            None
        }
    }
}
pub struct Attempt {
    pub certificate: Option<Certificate>,
    pub cells: usize,
}
fn q(x: f64) -> Option<Q> {
    Q::from_float(x)
}
fn charge(w: &mut Work, v: &Q) -> Option<()> {
    if w.used == w.limit {
        return None;
    }
    w.used += 1;
    (v.numer().bits() <= 8192 && v.denom().bits() <= 8192).then_some(())
}
pub(super) fn project(s: &Surface, p: &Polygon, axes: [usize; 2], w: &mut Work) -> Option<(Polygon, i8)> {
    let (points, sign) = project_points(s, &p.points, axes, w)?;
    Some((Polygon { points, vertices: p.vertices.clone(), edges: p.edges.clone() }, sign))
}

fn project_points(s: &Surface, input: &[[f64; 2]], axes: [usize; 2], w: &mut Work)
    -> Option<(Vec<[f64; 2]>, i8)> {
    let (du, dv) = (s.degree_u, s.degree_v);
    if s.periodic_u
        || s.periodic_v
        || !(1..=8).contains(&du)
        || !(1..=8).contains(&dv)
        || s.control_points.len() != du + 1
        || s.control_points[0].len() != dv + 1
        || s.weights.iter().flatten().any(|v| *v != s.weights[0][0])
    {
        return None;
    }
    let domains = [
        [s.knots_u[du], s.knots_u[du + 1]],
        [s.knots_v[dv], s.knots_v[dv + 1]],
    ];
    for (knots, d, n) in [(&s.knots_u, domains[0], du), (&s.knots_v, domains[1], dv)] {
        if knots[..=n].iter().any(|v| *v != d[0]) || knots[n + 1..].iter().any(|v| *v != d[1]) {
            return None;
        }
    }
    let origin = [
        q(s.control_points[0][0][axes[0]])?,
        q(s.control_points[0][0][axes[1]])?,
    ];
    let u = [
        q(s.control_points[du][0][axes[0]])? - &origin[0],
        q(s.control_points[du][0][axes[1]])? - &origin[1],
    ];
    let v = [
        q(s.control_points[0][dv][axes[0]])? - &origin[0],
        q(s.control_points[0][dv][axes[1]])? - &origin[1],
    ];
    let det = &u[0] * &v[1] - &u[1] * &v[0];
    charge(w, &det)?;
    if det.is_zero() {
        return None;
    }
    // A constant rational weight cancels exactly. Bernstein linear reproduction
    // proves this affine projection on the ENTIRE original parameter rectangle.
    for i in 0..=du {
        for j in 0..=dv {
            for k in 0..2 {
                let expected = &origin[k]
                    + &u[k] * Q::from_integer(i.into()) / Q::from_integer(du.into())
                    + &v[k] * Q::from_integer(j.into()) / Q::from_integer(dv.into());
                charge(w, &expected)?;
                if expected != q(s.control_points[i][j][axes[k]])? {
                    return None;
                }
            }
        }
    }
    let mut points = Vec::new();
    for point in input {
        let t = [
            (q(point[0])? - q(domains[0][0])?) / (q(domains[0][1])? - q(domains[0][0])?),
            (q(point[1])? - q(domains[1][0])?) / (q(domains[1][1])? - q(domains[1][0])?),
        ];
        let mut output = [0.; 2];
        for k in 0..2 {
            let value = &origin[k] + &u[k] * &t[0] + &v[k] * &t[1];
            charge(w, &value)?;
            let f = value.to_f64().filter(|v| v.is_finite())?;
            if q(f)? != value {
                return None;
            }
            output[k] = f;
        }
        points.push(output);
    }
    Some((points, if det.is_positive() { 1 } else { -1 }))
}

// A positive-weight Bezier arc reaches its supporting line in its
// interior only when every pole lies on that line. Projected face interiors
// lie strictly inside their supporting half-planes (the charts are injective).
fn separated_endpoint_traces(
    loops: &[Vec<nurbs_core::curve::Curve>], split: usize, budget: usize,
) -> Option<Vec<[f64; 2]>> {
    if loops.iter().flatten().any(|c| c.weights.iter().any(|w| !(*w > 0.0))) {
        return None;
    }
    let sides = [&loops[..split], &loops[split..]];
    for axis in 0..2 {
        let other = 1 - axis;
        for sign in [1.0, -1.0] {
            let bound = |side: usize, dir: f64| sides[side].iter().flatten()
                .flat_map(|c| &c.control_points).map(|p| dir * p[axis])
                .reduce(f64::max);
            let high = bound(0, sign)?;
            let low = -bound(1, -sign)?;
            if high < low { return Some(Vec::new()); }
            if high != low { continue; }
            let trace = |side: usize| {
                let mut intervals = Vec::new();
                for c in sides[side].iter().flatten() {
                    if c.control_points.len() != c.degree + 1 { return None; }
                    let first = c.control_points.first()?;
                    let last = c.control_points.last()?;
                    if c.control_points.iter().all(|p| sign * p[axis] == high) {
                        let lo = first[other].min(last[other]);
                        let hi = first[other].max(last[other]);
                        if c.control_points.iter().any(|p| p[other] < lo || p[other] > hi) {
                            return None;
                        }
                        intervals.push((lo, hi));
                    } else {
                        for p in [first, last] {
                            if sign * p[axis] == high { intervals.push((p[other], p[other])); }
                        }
                    }
                }
                Some(intervals)
            };
            let a = trace(0)?;
            let b = trace(1)?;
            if a.len().checked_mul(b.len())? > budget { return None; }
            let mut points = Vec::new();
            for &(x, y) in &a {
                for &(u, v) in &b {
                    let lo = x.max(u);
                    let hi = y.min(v);
                    if lo < hi { return None; }
                    if lo == hi {
                        // Both curves must reach the contact at an endpoint.
                        if (lo != x && lo != y) || (lo != u && lo != v) { return None; }
                        let mut point = [0.0; 2];
                        point[axis] = sign * high;
                        point[other] = lo;
                        if !points.contains(&point) { points.push(point); }
                    }
                }
            }
            return Some(points);
        }
    }
    None
}

/// Return an upper bound on physical contact: if the two projected filled
/// domains have disjoint interiors and meet only at endpoints, every actual
/// contact must project to one of the returned points.
pub fn endpoint_contact_projection(
    model: &Model, faces: [usize; 2], axes: [usize; 2], max_cells: usize,
) -> nurbs_core::Result<Option<Vec<[f64; 2]>>> {
    use crate::profile_certificate as profile;
    model.validate()?;
    if axes[0] >= 3 || axes[1] >= 3 || axes[0] == axes[1] || faces[0] == faces[1]
        || faces.iter().any(|&i| i >= model.faces.len()) {
        return Err(crate::Error::new("BREP_INVALID_INPUT", "Invalid projected face pair"));
    }
    let mut work = Work { used: 0, limit: max_cells };
    let mut loops = Vec::new();
    let mut ends = Vec::new();
    for id in faces {
        let face = &model.faces[id];
        let mut vertices = Vec::new();
        for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
            let mut curves = Vec::new();
            for c in &model.loops[wire].coedges {
                for mut curve in crate::profile::pcurve_trim::active_pcurves(c)? {
                    let poles = curve.control_points.iter().map(|p| [p[0],p[1]]).collect::<Vec<_>>();
                    let Some((points, _)) = project_points(&face.surface, &poles, axes, &mut work)
                        else { return Ok(None); };
                    let n = points.len();
                    if curve.periodic || !curve.knots[..=curve.degree].iter().all(|k| *k == curve.knots[0])
                        || !curve.knots[n..].iter().all(|k| *k == curve.knots[n]) { return Ok(None); }
                    vertices.extend([points[0], points[n-1]]);
                    curve.control_points = points.into_iter().map(|p| p.to_vec()).collect();
                    curves.push(curve);
                }
            }
            loops.push(curves);
        }
        ends.push(vertices);
    }
    let split = model.faces[faces[0]].holes.len() + 1;
    if let Some(points) = separated_endpoint_traces(&loops, split, max_cells.saturating_sub(work.used)) {
        return Ok(Some(points));
    }
    let sources = loops.iter().flatten().cloned().collect::<Vec<_>>();
    let cycles = crate::face_domain::arrangement_cycles(&sources, 1e-12)?;
    if cycles.graph().owner().carriers().len() != sources.len() { return Ok(None); }
    for point in cycles.left_sector_points(Default::default())? {
        let query = point.map(|q| [q.numer().to_string(), q.denom().to_string()]);
        let w = profile::certify_rational_point_winding(&loops, query)?.windings;
        if w[..split].iter().sum::<i64>() != 0 && w[split..].iter().sum::<i64>() != 0 {
            return Ok(None);
        }
    }
    let mut common = Vec::new();
    for p in &ends[0] {
        if ends[1].contains(p) && !common.contains(p) { common.push(*p); }
    }
    Ok(Some(common))
}
/// Intersect the actual carriers above the endpoint-only projected contact.
/// Both projections were proved affine and injective on their full spans.
pub fn endpoint_contacts_world(
    model: &Model, faces: [usize; 2], axes: [usize; 2], max_cells: usize,
) -> nurbs_core::Result<Option<Vec<[Q; 3]>>> {
    let Some(projected) = endpoint_contact_projection(model, faces, axes, max_cells)? else {
        return Ok(None);
    };
    let normal = 3 - axes[0] - axes[1];
    let mut work = Work { used: 0, limit: max_cells };
    let mut contacts = Vec::new();
    for point in projected {
        let mut heights = Vec::new();
        for face in faces.map(|id| &model.faces[id]) {
            let s = &face.surface;
            let mut height = None;
            'wires: for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
                for coedge in &model.loops[wire].coedges {
                    for curve in crate::profile::pcurve_trim::active_pcurves(coedge)? {
                        for p in [&curve.control_points[0], curve.control_points.last().unwrap()] {
                            let Some((xy, _)) = project_points(s, &[[p[0],p[1]]], axes, &mut work)
                                else { return Ok(None); };
                            if xy[0] != point { continue; }
                            // project_points established a clamped Bezier surface of constant weight.
                            let mut values = Vec::new();
                            for (knots, degree, uv) in [(&s.knots_u,s.degree_u,p[0]), (&s.knots_v,s.degree_v,p[1])] {
                                let a = q(knots[degree]).unwrap();
                                values.push((q(uv).unwrap() - &a) / (q(knots[degree+1]).unwrap() - a));
                            }
                            let mut eval = |mut row: Vec<Q>, t: &Q| -> Option<Q> {
                                while row.len() > 1 {
                                    row = row.windows(2).map(|w| {
                                        let value = &w[0] + t * (&w[1] - &w[0]);
                                        charge(&mut work, &value)?;
                                        Some(value)
                                    }).collect::<Option<_>>()?;
                                }
                                row.pop()
                            };
                            let rows = s.control_points.iter().map(|row| eval(
                                row.iter().map(|pole| q(pole[normal]).unwrap()).collect(), &values[1]
                            )).collect::<Option<Vec<_>>>();
                            height = rows.and_then(|row| eval(row, &values[0]));
                            break 'wires;
                        }
                    }
                }
            }
            let Some(height) = height else { return Ok(None); };
            heights.push(height);
        }
        if heights[0] == heights[1] {
            let mut xyz = std::array::from_fn(|_| Q::zero());
            xyz[axes[0]] = q(point[0]).unwrap();
            xyz[axes[1]] = q(point[1]).unwrap();
            xyz[normal] = heights.remove(0);
            contacts.push(xyz);
        }
    }
    Ok(Some(contacts))
}

/// Bind every exact point contact to one local vertex on each participating
/// face. Distinct shells can have distinct vertex IDs at the same position.
pub fn endpoint_contact_vertices(
    model: &Model, faces: [usize; 2], axes: [usize; 2], max_cells: usize,
) -> nurbs_core::Result<Option<Vec<[usize; 2]>>> {
    let Some(points) = endpoint_contacts_world(model, faces, axes, max_cells)? else {
        return Ok(None);
    };
    let mut contacts = Vec::with_capacity(points.len());
    for point in points {
        let mut vertices = [0; 2];
        for (id, vertex) in faces.into_iter().zip(&mut vertices) {
            let face = &model.faces[id];
            let mut matched = None;
            for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
                for usage in &model.loops[wire].coedges {
                    let edge = &model.edges[usage.edge];
                    let curve = &edge.curve;
                    if usage.trim().is_some() || usage.edge_interval().is_some() || curve.periodic {
                        continue;
                    }
                    let n = curve.control_points.len();
                    for (end, pole, knots) in [(0, 0, &curve.knots[..=curve.degree]),
                        (1, n-1, &curve.knots[n..])] {
                        let v = edge.vertices[end];
                        let xyz = model.vertices[v].point;
                        if knots.iter().all(|x| *x == knots[0])
                            && curve.control_points[pole].as_slice() == xyz
                            && (0..3).all(|k| q(xyz[k]).as_ref() == Some(&point[k])) {
                            if matched.is_some_and(|previous| previous != v) { return Ok(None); }
                            matched = Some(v);
                        }
                    }
                }
            }
            let Some(id) = matched else { return Ok(None); };
            *vertex = id;
        }
        contacts.push(vertices);
    }
    Ok(Some(contacts))
}

pub fn certify(m: &Model, faces: [usize; 2], max_cells: usize) -> nurbs_core::Result<Attempt> {
    let mut out = Attempt {
        certificate: None,
        cells: 0,
    };
    if max_cells == 0 || max_cells > 100_000 {
        return Ok(out);
    }
    let (Some(a), Some(b)) = (common::polygon(m, faces[0]), common::polygon(m, faces[1])) else {
        return Ok(out);
    };
    let mut work = Work {
        used: 0,
        limit: max_cells,
    };
    for axes in [[0, 1], [0, 2], [1, 2]] {
        let Some((pa, sa)) = project(&m.faces[faces[0]].surface, &a, axes, &mut work) else {
            continue;
        };
        let Some((pb, sb)) = project(&m.faces[faces[1]].surface, &b, axes, &mut work) else {
            continue;
        };
        if let Some(contact) = common::contact(&pa, &pb, &mut work) {
            out.certificate = Some(Certificate {
                faces,
                axes,
                determinant_signs: [sa, sb],
                contact,
                cells: work.used,
            });
            break;
        }
    }
    out.cells = work.used;
    Ok(out)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn support_trace_requires_isolated_endpoints() {
        let triangle = |p: [[f64; 2]; 3]| (0..3).map(|i| nurbs_core::curve::Curve {
            degree: 1, knots: vec![0., 0., 1., 1.],
            control_points: vec![p[i].to_vec(), p[(i+1)%3].to_vec()],
            weights: vec![1.,1.], periodic: false,
        }).collect::<Vec<_>>();
        let a = triangle([[0.,0.],[0.,1.],[-1.,0.]]);
        for (offset, expected) in [(1., Some(vec![[0.,1.]])), (0.5, None)] {
            let b = triangle([[0.,offset],[1.,0.],[0.,offset+1.]]);
            assert_eq!(separated_endpoint_traces(&[a.clone(),b], 1, 100), expected);
        }
        assert_eq!(separated_endpoint_traces(&[a.clone(),a], 1, 100), None);
    }

    #[test]
    fn exact_affine_projection_refuses_a_small_nonlinear_term_and_exhaustion() {
        let mut s = Surface {
            degree_u: 2,
            degree_v: 1,
            knots_u: vec![0., 0., 0., 1., 1., 1.],
            knots_v: vec![0., 0., 1., 1.],
            control_points: (0..3)
                .map(|i| (0..2).map(|j| vec![i as f64 / 2., j as f64, 0.]).collect())
                .collect(),
            weights: vec![vec![1.; 2]; 3],
            periodic_u: false,
            periodic_v: false,
        };
        let p = Polygon {
            points: vec![[0., 0.], [1., 0.], [0., 1.]],
            vertices: vec![0, 1, 2],
            edges: vec![0, 1, 2],
        };
        assert!(
            project(
                &s,
                &p,
                [0, 1],
                &mut Work {
                    used: 0,
                    limit: 100
                }
            )
            .is_some()
        );
        s.control_points[1][1][0] += 2f64.powi(-40);
        assert!(
            project(
                &s,
                &p,
                [0, 1],
                &mut Work {
                    used: 0,
                    limit: 100
                }
            )
            .is_none()
        );
        assert!(project(&s, &p, [0, 1], &mut Work { used: 0, limit: 1 }).is_none());
    }
}
