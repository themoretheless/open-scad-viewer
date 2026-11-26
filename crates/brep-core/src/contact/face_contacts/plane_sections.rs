//! Reconstruct the complete plane/graph section from the current carriers.
//! Every spatial arc must coincide with an edge of the sewn model.
use super::*;

fn horizontal(s: &crate::Surface) -> Option<f64> {
    let z = s.control_points[0][0][2];
    s.control_points
        .iter()
        .flatten()
        .all(|p| p[2] == z)
        .then_some(z)
}

fn owners(
    model: &Model,
    graph: usize,
    height: f64,
    allowance: usize,
) -> Result<Option<Vec<([usize; 2], Vec<usize>)>>> {
    use nurbs_core::ss_intersection as ss;
    let s = &model.faces[graph].surface;
    let net = &s.control_points;
    if net.len() != s.degree_u + 1
        || net[0].len() != s.degree_v + 1
        || s.degree_u.max(s.degree_v) > 8
        || s.periodic_u
        || s.periodic_v
    {
        return Ok(None);
    }
    let corners =
        [0, s.degree_u].map(|i| [0, s.degree_v].map(|j| [net[i][j][0], net[i][j][1], height]));
    let plane = nurbs_core::patches::bilinear(corners)?;
    let source = ss::FiberSources::new(&plane, s)?;
    let ideal =
        ss::qualify_original_ss_ideal(&source, [1, 1, s.degree_u, s.degree_v], Default::default())?;
    let basis = ss::qualify_ss_groebner_basis(&ideal, Default::default())?;
    let system = ss::qualify_ss_deflated_system(&basis, Default::default())?;
    let strata = ss::qualify_ss_rank_strata(&system, Default::default())?;
    let Some(points) = strata.rational_singular_points(Default::default())? else {
        return Ok(None);
    };
    let [a, b] = points.as_slice() else {
        return Ok(None);
    };
    let z = num_rational::BigRational::from_float(height).unwrap();
    if !ideal.height_is_diameter_line_times_circle(1, [0, 1], &z, [a, b], Default::default())?
        || ideal
            .projected_circle_quarters([a, b], Default::default())?
            .is_none()
    {
        return Ok(None);
    }
    let Some(network) = strata.rational_arc_graph(Default::default())? else {
        return Ok(None);
    };
    let arcs = network.planar_world_curves(&ideal, 0, [0, 1], Default::default())?;
    let mut pairs = Vec::new();
    for (i, cap) in model.faces.iter().enumerate() {
        if horizontal(&cap.surface) != Some(height) {
            continue;
        }
        let cap_edges: std::collections::BTreeSet<_> = std::iter::once(cap.outer)
            .chain(cap.holes.iter().copied())
            .flat_map(|w| model.loops[w].coedges.iter().map(|c| c.edge)).collect();
        for (j, face) in model.faces.iter().enumerate() {
            if face.surface == *s && !crate::boundary_hull_contact::trimmed_axis_separated(model, [i,j]) {
                // Separate shells may meet at section endpoints with distinct
                // vertex IDs. Such a pair owns no open arc. Exclude it from the
                // arc assignment only after proving its projected trim contact.
                let shares_edge = std::iter::once(face.outer).chain(face.holes.iter().copied())
                    .any(|w| model.loops[w].coedges
                    .iter().any(|c| cap_edges.contains(&c.edge)));
                if !shares_edge && crate::face_contacts::endpoint_contact_vertices(
                    model, [i,j], [0,1], allowance,
                )?.is_some() {
                    continue;
                }
                pairs.push([i, j]);
            }
        }
    }
    let Some(edges) = crate::shared_boundary::section_edges_by_face_pair(
        model,
        &pairs,
        &arcs,
        [0, 1],
        allowance,
    )?
    else {
        return Ok(None);
    };
    Ok(Some(
        pairs
            .into_iter()
            .zip(edges)
            .map(|(mut pair, e)| {
                pair.sort();
                (pair, e)
            })
            .collect(),
    ))
}

pub(crate) fn sewn_plane_section(model: &Model, faces: [usize; 2], allowance: usize)
    -> Result<Option<Vec<([usize; 2], Vec<usize>)>>> {
    match faces.map(|i| horizontal(&model.faces[i].surface)) {
        [Some(z), None] => owners(model, faces[1], z, allowance),
        [None, Some(z)] => owners(model, faces[0], z, allowance),
        _ => Ok(None),
    }
}

pub(super) fn complete(model: &Model, report: &mut Report, limits: Limits) {
    let mut attempted = Vec::new();
    for i in 0..report.pairs.len() {
        let pair = &report.pairs[i];
        if pair.reason != "pair-unresolved" {
            continue;
        }
        let [a, b] = pair.faces;
        let (graph, z) = match [a, b].map(|f| horizontal(&model.faces[f].surface)) {
            [Some(z), None] => (b, z),
            [None, Some(z)] => (a, z),
            _ => continue,
        };
        if attempted.iter().any(|&(g, h): &(usize, f64)| {
            h == z && model.faces[g].surface == model.faces[graph].surface
        }) {
            continue;
        }
        attempted.push((graph, z));
        let allowance = limits
            .domain_cells_per_pair
            .min(limits.domain_cells - report.domain_cells);
        if allowance == 0 {
            break;
        }
        report.domain_cells += allowance;
        if let Ok(Some(bindings)) = owners(model, graph, z, allowance) {
            for (faces, edges) in bindings {
                if let Some(p) = report
                    .pairs
                    .iter_mut()
                    .find(|p| p.faces == faces && p.reason == "pair-unresolved")
                {
                    p.boundary = Some(SharedBoundary::CompletePlaneSection(edges));
                    p.reason = "shared-boundary";
                }
            }
        }
    }
    report.all_pairs_classified = report.next_pair.is_none()
        && report.pairs.iter().all(|p| {
            p.boundary.is_some()
                || p.hull_disjoint
                || p.volume_separation.is_some()
                || p.result.as_ref().is_some_and(|r| r.absence_proven)
        });
}
