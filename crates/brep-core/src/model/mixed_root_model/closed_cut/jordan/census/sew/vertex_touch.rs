//! Embedded closed shells can bound nested or separate material components while
//! touching at isolated vertices. A strict positive shell distance cannot
//! certify that configuration.
use super::*;

pub(super) fn admit(
    section_edges: &std::collections::BTreeMap<[usize; 2], Vec<usize>>,
    model: &crate::Model,
    sources: [&crate::closed_solid::QualifiedClosedSolid; 2],
    boundary: &crate::boundary_embedding::Report,
    policy: crate::closed_solid::AdmissionPolicy,
    directions: &[[f64; 3]],
    volume: RootBoundaryVolumeLimits,
    pair_budget: usize,
) -> Result<(MixedBrep, [f64; 2])> {
    let with_context = |error: crate::Error, stage: &str, faces: [usize; 2]| {
        crate::Error::new(error.code, format!("{stage} {faces:?}: {}", error.message))
    };
    let census = &boundary.intersections.pairs;
    let shell_count = model.shells.len();
    if !(1..=64).contains(&shell_count)
        || !model.shells.iter().all(|s| s.closed)
        || !model.boundary_edges().is_empty()
    { return Err(unproved("Sewn shell has an open boundary")); }
    if !boundary.agreement.all_joins_exact
    { return Err(unproved("Sewn shell has unresolved edge joins")); }
    if !boundary.trim.faces.iter().all(|r| r.as_ref().is_some_and(|r| r.winding.first() == Some(&Some(1))))
    { return Err(unproved("Sewn face outer loop lacks positive UV winding")); }
    if !boundary.agreement.all_equal
        || !boundary.trim.all_valid
    { return Err(unproved("Sewn trim or world-curve agreement remains unresolved")); }
    if !boundary.intersections.faces.faces.iter().all(|face| face.absence_proven()
            || sources.iter().any(|s| s.proves_carrier_injective(&model.faces[face.face].surface)))
    { return Err(unproved("Sewn face lacks an injective carrier proof")); }
    if census.next_pair.is_some()
        || census.pairs.len() + census.grouped_pairs != census.total_pairs
        || census.total_pairs > pair_budget
    {
        let limits = policy.geometry.boundary.contacts;
        return Err(unproved(&format!(
            "Incomplete sewn boundary census: covered {} of {} pairs, next {:?}, pair budget {}, cells {}/{}, domain cells {}/{}",
            census.pairs.len() + census.grouped_pairs, census.total_pairs, census.next_pair,
            pair_budget, census.cells, limits.cells, census.domain_cells, limits.domain_cells,
        )));
    }
    let mut owner = vec![None; model.faces.len()];
    for (index, shell) in model.shells.iter().enumerate() {
        for face in &shell.faces {
            if owner[face.face].replace(index).is_some() {
                return Err(unproved("Touching shells require exclusive face ownership"));
            }
        }
    }
    if owner.contains(&None) {
        return Err(unproved("Unowned face in touching shells"));
    }
    let mut contact_points = Vec::new();
    let mut inherited_sections = std::collections::BTreeMap::new();
    let limits = policy.geometry.boundary.contacts;
    let mut section_budget = limits.domain_cells.saturating_sub(census.domain_cells);
    for pair in &census.pairs {
        let [a, b] = pair.faces;
        if pair.hull_disjoint || pair.volume_separation.is_some()
            || pair.result.as_ref().is_some_and(|r| r.absence_proven) {
            continue;
        }
        if owner[a] == owner[b] {
            if pair.boundary.is_none() && !section_edges.contains_key(&pair.faces)
                && !inherited_sections.contains_key(&pair.faces)
                && !planar_support_contact(model, pair.faces)
                && !crate::face_domain::wall_graph_boundary_contact(model, pair.faces) {
                // Earlier cuts can share the same surviving cap. Recover the full
                // section from its present carriers and bind every arc to a sewn edge.
                let allowance = section_budget.min(limits.domain_cells_per_pair);
                if allowance > 0 && model.faces[a].surface != model.faces[b].surface {
                    section_budget -= allowance;
                    if let Ok(Some(bindings)) = crate::face_contacts::sewn_plane_section(
                        model, pair.faces, allowance,
                    ) {
                        inherited_sections.extend(bindings);
                        if inherited_sections.contains_key(&pair.faces) { continue; }
                    }
                }
                let contacts = crate::face_contacts::endpoint_contact_vertices(
                    model, pair.faces, [0, 1], policy.geometry.boundary.contacts.domain_cells_per_pair,
                ).map_err(|e| with_context(e, "Within-shell endpoint test on faces", pair.faces))?;
                if !contacts.as_ref().is_some_and(|vertices| vertices.iter().all(|[a, b]| a == b)) {
                    let provenance = pair.faces.map(|id| {
                        let face = &model.faces[id];
                        let source = sources.iter().enumerate().find_map(|(side, solid)|
                            solid.model().faces.iter().position(|f| f.surface == face.surface)
                                .map(|index| (side, index)));
                        let edges: Vec<_> = std::iter::once(face.outer).chain(face.holes.iter().copied())
                            .flat_map(|wire| model.loops[wire].coedges.iter().map(|c| c.edge)).collect();
                        (source, edges)
                    });
                    return Err(unproved(&format!(
                        "Unresolved within-shell contact on faces {:?}: endpoint vertex pairs {:?}, source faces and edges {:?}",
                        pair.faces, contacts, provenance,
                    )));
                }
            }
            continue;
        }
        if let Some(point) = common_hull_vertex(model, pair.faces) {
            contact_points.push(point);
            continue;
        }
        let vertices = crate::face_contacts::endpoint_contact_vertices(
            model,
            pair.faces,
            [0, 1],
            policy.geometry.boundary.contacts.domain_cells_per_pair,
        ).map_err(|e| with_context(e, "Cross-shell endpoint test on faces", pair.faces))?
        .ok_or_else(|| unproved(&format!("Faces {:?} on opposite shells lack an endpoint-only contact proof", pair.faces)))?;
        contact_points.extend(vertices.into_iter().map(|v| model.vertices[v[0]].point));
    }
    // A complete census can also prove that all shells are strictly disjoint.
    // In that case every shell vertex is eligible for the nesting test.

    let mut parts = Vec::new();
    for shell in &model.shells {
        let selection = shell.faces.iter().map(|usage| usage.face).collect();
        let (mut part, _) = crate::direct_edit::extract_patch(model, &selection)?;
        part.shells[0].closed = true;
        part.bodies.push(crate::Body {
            outer_shell: 0,
            inner_shells: Vec::new(),
        });
        part.rebuild_topology_ids();
        // The complete pair census above already established embeddedness on
        // these original faces. Extraction preserves their loops and incidences.
        crate::solid_audit::audit_solid(&part)?;
        parts.push(part);
    }
    let (parents, depths) = shell_nesting(&parts, &contact_points, directions, policy)?;
    let mut result = model.clone();
    result.bodies = depths.iter().enumerate()
        .filter(|(_, depth)| *depth % 2 == 0)
        .map(|(outer_shell, _)| crate::Body {
            outer_shell,
            inner_shells: parents.iter().enumerate()
                .filter_map(|(i, parent)| (*parent == Some(outer_shell)).then_some(i))
                .collect(),
        })
        .collect();
    result.rebuild_topology_ids();
    let mixed = MixedBrep::from_active_edge_model(&result)?;
    let (bounds, reverse) = super::volume::nested_material_flux(&mixed, &depths, policy.tolerance_uv, volume)?;
    for (shell, flip) in result.shells.iter_mut().zip(reverse) {
        if flip {
            for face in &mut shell.faces { face.reversed = !face.reversed; }
        }
    }
    result.rebuild_topology_ids();
    Ok((MixedBrep::from_active_edge_model(&result)?, bounds))
}

/// Positive-weight carriers lie in their control hulls. When the two
/// enclosing boxes meet only at an authored vertex on both faces, no
/// other physical contact is possible, including for edge-on projections.
fn common_hull_vertex(model: &crate::Model, faces: [usize; 2]) -> Option<[f64; 3]> {
    let mut overlap = [[f64::NEG_INFINITY, f64::INFINITY]; 3];
    for id in faces {
        let s = &model.faces[id].surface;
        if !s.weights.iter().flatten().all(|w| *w > 0.) { return None; }
        for (axis, interval) in overlap.iter_mut().enumerate() {
            let poles = || s.control_points.iter().flatten().map(|p| p[axis]);
            interval[0] = interval[0].max(poles().fold(f64::INFINITY, f64::min));
            interval[1] = interval[1].min(poles().fold(f64::NEG_INFINITY, f64::max));
        }
    }
    if !overlap.iter().all(|b| b[0] == b[1]) { return None; }
    let point = overlap.map(|b| b[0]);
    faces.iter().all(|&id| {
        let f = &model.faces[id];
        std::iter::once(f.outer).chain(f.holes.iter().copied())
            .flat_map(|wire| &model.loops[wire].coedges)
            .any(|c| c.trim().is_none() && c.edge_interval().is_none()
                && model.edges[c.edge].vertices.iter().any(|&v| model.vertices[v].point == point))
    }).then_some(point)
}

// Removing finitely many contact points leaves each connected manifold
// boundary connected. Its off-contact witness has constant parity relative
// to each other shell whose boundary passed the complete contact census.
fn shell_nesting(
    parts: &[crate::Model], contact_points: &[[f64; 3]], directions: &[[f64; 3]],
    policy: crate::closed_solid::AdmissionPolicy,
) -> Result<(Vec<Option<usize>>, Vec<usize>)> {
    // On a graph over XY each footprint coordinate attains its extrema
    // on the retained rim. Joins, lifts and winding were checked above.
    let footprints = parts.iter().map(|part| {
        let mut bounds = [[f64::INFINITY, f64::NEG_INFINITY]; 2];
        for (id, face) in part.faces.iter().enumerate() {
            let mut include = |p: &[f64]| {
                for k in 0..2 {
                    bounds[k][0] = bounds[k][0].min(p[k]);
                    bounds[k][1] = bounds[k][1].max(p[k]);
                }
            };
            if nurbs_core::surface_injectivity::affine_graph_frame(&face.surface, [0,1]).is_ok() {
                for co in &part.loops[face.outer].coedges {
                    for pole in &part.edges[co.edge].curve.control_points { include(pole); }
                }
            } else {
                let hull = crate::boundary_hull_contact::retained_control_bounds(part,id);
                include(&[hull[0][0], hull[1][0]]);
                include(&[hull[0][1], hull[1][1]]);
            }
        }
        bounds
    }).collect::<Vec<_>>();
    let mut inside = vec![vec![false; parts.len()]; parts.len()];
    for (i, row) in inside.iter_mut().enumerate() {
        if parts.len() == 1 { break; }
        let witness = parts[i].vertices.iter().map(|v| v.point)
            .find(|p| !contact_points.contains(p))
            .ok_or_else(|| unproved("Missing off-contact shell vertex"))?;
        for (j, target) in parts.iter().enumerate() {
            if i == j { continue; }
            if parts[i].vertices.iter().any(|v| !contact_points.contains(&v.point)
                && footprints[j].iter().enumerate().any(|(k, r)| v.point[k] < r[0] || v.point[k] > r[1])) {
                continue;
            }
            let limits = policy.geometry.boundary.contacts;
            row[j] = crate::ray_parity::classify_point(target, witness, directions,
                policy.tolerance_uv, limits.cells, limits.domain_cells).map_err(|e| crate::Error::new(e.code,
                    format!("Containment of shell {i} in shell {j}: {}", e.message)))?.parity
                .ok_or_else(|| unproved("Off-contact shell containment remains unresolved"))?;
        }
    }
    super::volume::analyze_shell_nesting(&inside)
}

/// On a planar trimmed face, a nonconstant linear coordinate takes its
/// extrema on the boundary. Positive spline weights make a strict interior
/// Bezier pole sufficient to exclude contact on the open edge.
/// A single exact midpoint split tightens the half-space bound. A strict
/// midpoint ensures both open halves and their common endpoint avoid the plane.
fn split_curve_on_side(c: &crate::Curve, axis: usize, level: f64, positive: bool) -> bool {
    use num_rational::BigRational;
    use num_traits::{Signed, Zero};
    if c.degree > 32 { return false; }
    let Some(level) = BigRational::from_float(level) else { return false; };
    let row: Option<Vec<_>> = c.control_points.iter().zip(&c.weights).map(|(p, w)| {
        let delta = BigRational::from_float(p[axis])? - &level;
        Some((if positive { delta } else { -delta }) * BigRational::from_float(*w)?)
    }).collect();
    let Some(mut row) = row else { return false; };
    while row.len() > 1 {
        if row[0].is_negative() || row.last().unwrap().is_negative() { return false; }
        // Each level has the same positive factor 2^depth, irrelevant to sign.
        row = row.windows(2).map(|p| &p[0] + &p[1]).collect();
    }
    row.first().is_some_and(|x| x > &BigRational::zero())
}

fn planar_support_contact(model: &crate::Model, faces: [usize; 2]) -> bool {
    let constant = |face: usize, axis: usize| {
        let poles = &model.faces[face].surface.control_points;
        let value = poles[0][0][axis];
        poles.iter().flatten().all(|p| p[axis] == value).then_some(value)
    };
    let edges = |face: usize| {
        let f = &model.faces[face];
        std::iter::once(f.outer).chain(f.holes.iter().copied())
            .flat_map(|wire| model.loops[wire].coedges.iter()).collect::<Vec<_>>()
    };
    for [a, b] in [faces, [faces[1], faces[0]]] {
        let boundary = edges(a);
        let opposite = edges(b);
        for axis in 0..3 {
            let Some(level) = constant(b, axis) else { continue };
            let surface = &model.faces[a].surface;
            let planar = (0..3).any(|k| k != axis && constant(a, k).is_some());
            // Strictly increasing control rows or columns give a positive
            // partial derivative in every open span (and likewise for decreasing).
            let single_span = |knots: &[f64], degree: usize| {
                degree > 0 && knots.len() == 2 * (degree + 1)
                    && knots[..=degree].iter().all(|k| *k == knots[0])
                    && knots[degree + 1..].iter().all(|k| *k == knots[degree + 1])
            };
            let monotone = !surface.periodic_u && !surface.periodic_v
                && single_span(&surface.knots_u, surface.degree_u)
                && single_span(&surface.knots_v, surface.degree_v)
                && surface.weights.iter().flatten().all(|w| *w == surface.weights[0][0])
                && [false, true].into_iter().any(|increasing| {
                    let ordered = |x: f64, y: f64| if increasing { x < y } else { x > y };
                    let net = &surface.control_points;
                    net.windows(2).all(|rows| rows[0].iter().zip(&rows[1])
                        .all(|(p,q)| ordered(p[axis], q[axis])))
                        || net.iter().all(|row| row.windows(2)
                            .all(|pair| ordered(pair[0][axis], pair[1][axis])))
                });
            if constant(a, axis).is_some() || !(planar || monotone) { continue; }
            for positive in [false, true] {
                let covered = boundary.iter().all(|usage| {
                    if usage.trim().is_some() || usage.edge_interval().is_some() { return false; }
                    let edge = &model.edges[usage.edge];
                    let c = &edge.curve;
                    let poles = &c.control_points;
                    if poles.len() != c.degree + 1 || c.periodic
                        || !c.weights.iter().all(|w| *w > 0.)
                        || !c.knots[..=c.degree].iter().all(|k| *k == c.knots[0])
                        || !c.knots[c.degree+1..].iter().all(|k| *k == c.knots[c.degree+1])
                        || !(poles.iter().all(|p| if positive { p[axis] >= level } else { p[axis] <= level })
                            || split_curve_on_side(c, axis, level, positive)) {
                        return false;
                    }
                    if poles.iter().all(|p| p[axis] == level) {
                        return opposite.iter().any(|other| other.edge == usage.edge
                            && other.trim().is_none() && other.edge_interval().is_none());
                    }
                    [0, c.degree].into_iter().zip(edge.vertices).all(|(end, vertex)| {
                        poles[end][axis] != level || opposite.iter().any(|other|
                            other.trim().is_none() && other.edge_interval().is_none()
                                && model.edges[other.edge].vertices.contains(&vertex))
                    })
                });
                if covered { return true; }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rational_boundary_can_clear_or_touch_the_plane_between_its_poles() {
        for (height, clears) in [(0.25, true), (0.5, false), (0.75, false)] {
            let curve = nurbs_core::paths::bezier(
                vec![vec![0.,0.,-1.], vec![0.5,0.,height], vec![1.,0.,-1.]],
                Some(vec![1.,2.,1.]),
            ).unwrap();
            assert_eq!(split_curve_on_side(&curve, 2, 0., false), clears);
        }
    }

    #[test]
    fn classifies_an_island_in_a_cavity_with_an_external_vertex_contact() {
        let make_box = |a, b| crate::cuboid([a; 3], [b; 3]).unwrap();
        // Deliberately interleave the island, its outer container, a touching
        // exterior body, and the cavity so indexing cannot imply ancestry.
        let parts = [make_box(2., 3.), make_box(0., 5.), make_box(5., 6.), make_box(1., 4.)];
        let (parents, depths) = shell_nesting(&parts, &[[5.; 3]],
            &[[1., 0.317, 0.173]], crate::closed_solid::enclosed_boolean_policy()).unwrap();
        assert_eq!(parents, [Some(3), None, None, Some(1)]);
        assert_eq!(depths, [2, 0, 0, 1]);
        let policy = crate::closed_solid::enclosed_boolean_policy();
        let source = crate::closed_solid::qualify(parts[0].clone(), policy).unwrap().into_solid().unwrap();
        let model = parts.iter().skip(1).try_fold(parts[0].clone(), |m, part|
            crate::boolean_support::concatenate_bodies(&m, part)).unwrap();
        let boundary = crate::boundary_embedding::inspect(&model, policy.tolerance_uv, policy.geometry.boundary).unwrap();
        let (material, [lo, hi]) = admit(&Default::default(), &model, [&source, &source],
            &boundary, policy, &[[1., 0.317, 0.173]], Default::default(), 4096).unwrap();
        let topology = material.topology();
        assert_eq!(topology.bodies.len(), 3);
        assert!(topology.bodies.iter().any(|b| b.outer_shell == 1 && b.inner_shells == [3]));
        assert!((lo..=hi).contains(&100.)); // 125 - 27 + 1 + 1

    }
}
