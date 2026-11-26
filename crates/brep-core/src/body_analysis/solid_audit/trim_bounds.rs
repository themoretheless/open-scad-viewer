//! Separation of material interiors by a Cartesian support plane.
use crate::Model;
use num_rational::BigRational as Q;

fn face_bounds(model: &Model, id: usize, axis: usize) -> Option<[Q; 2]> {
    let f = &model.faces[id];
    let s = &f.surface;
    let q = Q::from_float;
    let poles = &s.control_points;
    if !s.weights.iter().flatten().all(|w| *w > 0.) {
        return None;
    }
    let all = || poles.iter().flatten().map(|p| p[axis]);
    let hull = [q(all().reduce(f64::min)?)?, q(all().reduce(f64::max)?)?];
    if hull[0] == hull[1]
        || s.periodic_u
        || s.periodic_v
        || !s.weights.iter().flatten().all(|w| *w == s.weights[0][0])
    {
        return Some(hull);
    }
    // Bernstein reproduction: the chosen world coordinate must be exactly
    // affine in one chart parameter on the entire original Bezier patch.
    for (uv, degree, knots) in [(0, s.degree_u, &s.knots_u), (1, s.degree_v, &s.knots_v)] {
        if degree == 0
            || degree > 32
            || knots.len() != 2 * (degree + 1)
            || !knots[..=degree].iter().all(|v| *v == knots[0])
            || !knots[degree + 1..].iter().all(|v| *v == knots[degree + 1])
        {
            continue;
        }
        let a = q(poles[0][0][axis])?;
        let end = if uv == 0 {
            &poles[degree][0]
        } else {
            &poles[0][degree]
        };
        let delta = q(end[axis])? - &a;
        if !poles.iter().enumerate().all(|(i, row)| {
            row.iter().enumerate().all(|(j, p)| {
                let index = if uv == 0 { i } else { j };
                q(p[axis]) == Some(&a + &delta * Q::new(index.into(), degree.into()))
            })
        }) {
            continue;
        }
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for co in &model.loops[f.outer].coedges {
            for c in crate::profile::pcurve_trim::active_pcurves(co).ok()? {
                if c.periodic || !c.weights.iter().all(|w| *w > 0.) {
                    return Some(hull);
                }
                for p in c.control_points {
                    lo = lo.min(p[uv]);
                    hi = hi.max(p[uv]);
                }
            }
        }
        let start = q(knots[0])?;
        let span = q(knots[degree + 1])? - &start;
        if span <= Q::from_integer(0.into()) {
            return None;
        }
        let world = |t| Some(&a + &delta * (q(t)? - &start) / &span);
        let mut range = [world(lo)?, world(hi)?];
        range.sort();
        return Some(range);
    }
    Some(hull)
}

pub(super) fn interiors_disjoint(model: &Model, shells: [usize; 2]) -> bool {
    (0..3).any(|axis| {
        let bounds = shells.map(|shell| {
            let mut range: Option<[Q; 2]> = None;
            for face in &model.shells[shell].faces {
                let [lo, hi] = face_bounds(model, face.face, axis)?;
                range = Some(match range {
                    Some([a, b]) => [a.min(lo), b.max(hi)],
                    None => [lo, hi],
                });
            }
            range
        });
        matches!(bounds,[Some(a),Some(b)] if a[1] <= b[0] || b[1] <= a[0])
    })
}

// Identical positive rational bases reproduce the signed height difference
// as a convex combination of coefficient gaps. XY injectivity makes equal
// chart coordinates necessary at any common world point.
fn separated_height_graphs(a: &crate::Surface, b: &crate::Surface) -> bool {
    let ordered = |b: &crate::Surface| {
        if a.degree_u != b.degree_u
            || a.degree_v != b.degree_v
            || a.knots_u != b.knots_u
            || a.knots_v != b.knots_v
            || a.weights != b.weights
            || a.periodic_u
            || a.periodic_v
            || b.periodic_u
            || b.periodic_v
        {
            return false;
        }
        [true, false].into_iter().any(|above| {
            a.control_points
                .iter()
                .flatten()
                .zip(b.control_points.iter().flatten())
                .all(|(p, q)| p[..2] == q[..2] && if above { p[2] > q[2] } else { p[2] < q[2] })
        })
    };
    nurbs_core::surface_injectivity::affine_graph_frame(a, [0, 1]).is_ok()
        && (ordered(b) || nurbs_core::surface_edit::transpose(b).is_ok_and(|bt| ordered(&bt)))
}

/// A finite set of endpoint contacts cannot change the parity of an open,
/// connected trimmed face. Check one off-contact witness for each cavity face.
pub(super) fn contains_touching_cavity(model: &Model, outer: usize, inner: usize) -> bool {
    use nurbs_core::ss_intersection as ss;
    let cavity = &model.shells[inner].faces;
    let boundary = &model.shells[outer].faces;
    if cavity.len().saturating_mul(boundary.len()) > 256
        || cavity.iter().any(|u| {
            nurbs_core::surface_injectivity::affine_graph_frame(
                &model.faces[u.face].surface,
                [0, 1],
            )
            .is_err()
        })
    {
        return false;
    }
    let tol = 1e-9;
    if !crate::boundary_agreement::verify_exact_active_edges(model, 1_000_000)
        .is_ok_and(|a| a.all_equal && a.all_joins_exact)
        || !crate::face_domain::audit_active_trim_regions(model, tol, 1000, 10000, 100000)
            .is_ok_and(|r| r.all_valid)
    {
        return false;
    }
    let mut contacts = std::collections::BTreeSet::new();
    for a in cavity {
        for b in boundary {
            if (0..3).any(|k| {
                matches!((face_bounds(model,a.face,k),face_bounds(model,b.face,k)),
                (Some(x),Some(y)) if x[1]<y[0] || y[1]<x[0])
            }) {
                continue;
            }
            let [sa, sb] = [a.face, b.face].map(|i| &model.faces[i].surface);
            if separated_height_graphs(sa, sb) {
                continue;
            }
            let [da, db] = [sa, sb].map(crate::boolean_robustness::surface_uv_domains);
            if ss::FiberSources::new(sa, sb).is_ok_and(|pair| {
                ss::exclude_shared_frame_graph_contact(&pair, [da[0], da[1], db[0], db[1]])
                    .unwrap_or(false)
            }) {
                continue;
            }
            let Ok(Some(vertices)) = crate::face_contacts::endpoint_contact_vertices(
                model,
                [a.face, b.face],
                [0, 1],
                10000,
            ) else {
                return false;
            };
            contacts.extend(vertices.into_iter().map(|v| v[0]));
        }
    }
    if contacts.is_empty() {
        return false;
    }
    let Ok(target) = super::isolated_outward_shell(model, outer, false) else {
        return false;
    };
    let rays = [[0., 0., 1.], [1., 0.317, 0.173], [0.239, 1., 0.419]];
    let Ok(mixed) = crate::mixed_root_model::MixedBrep::from_active_edge_model(model) else {
        return false;
    };
    for (shell, outward) in [(outer, true), (inner, false)] {
        let limits = crate::mixed_root_model::RootBoundaryVolumeLimits {
            absolute_error: 0.01,
            cells: 131072,
            spans: 262144,
            ..Default::default()
        };
        if !mixed
            .signed_trim_shell_flux(shell, tol, limits)
            .is_ok_and(|r| {
                r.signed_bounds
                    .is_some_and(|[lo, hi]| if outward { lo > 0. } else { hi < 0. })
            })
        {
            return false;
        }
    }
    cavity.iter().all(|u| {
        model.loops[model.faces[u.face].outer]
            .coedges
            .iter()
            .flat_map(|co| model.edges[co.edge].vertices)
            .filter(|id| !contacts.contains(id))
            .any(|id| {
                crate::ray_parity::classify_point(
                    &target,
                    model.vertices[id].point,
                    &rays,
                    tol,
                    100000,
                    100000,
                )
                .is_ok_and(|r| r.parity == Some(true))
            })
    })
}
