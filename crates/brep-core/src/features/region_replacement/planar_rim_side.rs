//! Confine a possible inter-face contact to an entire owned parameter side.
//! The caller separately verifies the spatial trace of both edge uses.
use crate::Model;

pub(super) fn owned_side(
    model: &Model,
    face: usize,
    other: usize,
    axis: usize,
    level: f64,
    above: bool,
) -> Option<usize> {
    let f = &model.faces[face];
    let s = &f.surface;
    let far = |x: f64| if above { x > level } else { x < level };
    let near = |x: f64| x == level || far(x);
    let u = [s.knots_u[s.degree_u], s.knots_u[s.control_points.len()]];
    let v = [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]];
    let knots = [&s.knots_u, &s.knots_v];
    let degrees = [s.degree_u, s.degree_v];
    let domains = [u, v];
    for co in &model.loops[f.outer].coedges {
        let pc = &co.pcurve;
        if co.trim().is_some()
            || pc.periodic
            || pc.degree != 1
            || pc.control_points.len() != 2
            || !matches!(pc.knots.as_slice(), [a,b,c,d] if a == b && c == d && b < c)
        {
            continue;
        }
        let [a, b] = pc.control_points.as_slice() else {
            continue;
        };
        for t in 0..2 {
            let along = 1 - t;
            let d = degrees[t];
            let k = knots[t];
            let dom = domains[t];
            if [s.periodic_u, s.periodic_v][t]
                || k.len() != 2 * (d + 1)
                || !k[..=d].iter().all(|&x| x == dom[0])
                || !k[d + 1..].iter().all(|&x| x == dom[1])
                || a[t] != b[t]
                || !dom.contains(&a[t])
                || [a[along].min(b[along]), a[along].max(b[along])] != domains[along]
            {
                continue;
            }
            let at = if a[t] == dom[0] { 0 } else { d };
            // At the opposite end the last Bernstein basis function is positive;
            // it stays positive everywhere in the open interval.
            let confined = s.control_points.iter().enumerate().all(|(i, row)| {
                row.iter().enumerate().all(|(j, p)| {
                    let index = [i, j][t];
                    if index == at {
                        p[axis] == level
                    } else if index == d - at {
                        far(p[axis])
                    } else {
                        near(p[axis])
                    }
                })
            });
            if confined {
                let g = &model.faces[other];
                if std::iter::once(g.outer)
                    .chain(g.holes.iter().copied())
                    .any(|w| {
                        model.loops[w]
                            .coedges
                            .iter()
                            .any(|c| c.edge == co.edge && c.trim().is_none())
                    })
                {
                    return Some(co.edge);
                }
            }
        }
    }
    None
}

/// Return the control row of a whole U-end side owned by this edge.
/// Clamped ends and nonzero first/last spans ensure the endpoint basis
/// cannot carry all the weight anywhere in the open parameter interval.
fn end_row(s: &crate::Surface, co: &crate::Coedge) -> Option<usize> {
    let pc = &co.pcurve;
    let [a, b] = pc.control_points.as_slice() else {
        return None;
    };
    let n = s.control_points.len();
    let k = &s.knots_u;
    let d = s.degree_u;
    if s.periodic_u
        || d == 0
        || co.trim().is_some()
        || pc.periodic
        || pc.degree != 1
        || !matches!(pc.knots.as_slice(), [x,y,z,w] if x==y && z==w && y<z)
        || !k[..=d].iter().all(|&x| x == k[d])
        || !k[n..].iter().all(|&x| x == k[n])
        || k[d + 1] <= k[d]
        || k[n - 1] >= k[n]
        || a[0] != b[0]
        || [a[1].min(b[1]), a[1].max(b[1])]
            != [s.knots_v[s.degree_v], s.knots_v[s.control_points[0].len()]]
    {
        return None;
    }
    if a[0] == k[d] {
        Some(0)
    } else if a[0] == k[n] {
        Some(n - 1)
    } else {
        None
    }
}

pub(super) fn radial_edge(model: &Model, i: usize, j: usize) -> Option<usize> {
    use cad_predicates::Sign;
    let [a, b] = [i, j].map(|f| &model.faces[f]);
    for ca in &model.loops[a.outer].coedges {
        let Some(ia) = end_row(&a.surface, ca) else {
            continue;
        };
        for cb in model.loops[b.outer]
            .coedges
            .iter()
            .filter(|c| c.edge == ca.edge)
        {
            let Some(ib) = end_row(&b.surface, cb) else {
                continue;
            };
            let row = &a.surface.control_points[ia];
            let p = &row[0];
            let Some(q) = row.iter().find(|q| q[..2] != p[..2]) else {
                continue;
            };
            let side = |s: &crate::Surface, end: usize| {
                let mut interior = None;
                for (k, r) in s.control_points.iter().enumerate() {
                    for point in r {
                        let sign = crate::shared_boundary::orient(&[p, q, point], Some([0, 1]))?;
                        if k == end {
                            if sign != Sign::Zero {
                                return None;
                            }
                        } else {
                            if sign == Sign::Zero || interior.is_some_and(|v| v != sign) {
                                return None;
                            }
                            interior = Some(sign);
                        }
                    }
                }
                interior
            };
            if matches!(
                (side(&a.surface, ia), side(&b.surface, ib)),
                (Some(Sign::Positive), Some(Sign::Negative))
                    | (Some(Sign::Negative), Some(Sign::Positive))
            ) {
                return Some(ca.edge);
            }
        }
    }
    None
}
