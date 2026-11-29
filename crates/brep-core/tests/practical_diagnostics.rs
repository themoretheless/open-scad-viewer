use brep_core::practical_diagnostics::*;
use brep_core::{cuboid, Model};

fn cube() -> Model {
    cuboid([0.; 3], [1.; 3]).unwrap()
}
fn weld_limits(distance: f64) -> VertexWeldLimits {
    VertexWeldLimits {
        maximum_distance_mm: distance,
        maximum_cluster_size: 8,
        maximum_pairs: 256,
    }
}

#[test]
fn identity_chain_resolves_addresses_and_effective_orientation() {
    let model = cube();
    let face = model.shells[0].faces[0].clone();
    let loop_id = model.faces[face.face].outer;
    let chain = trace_identity_chain(
        &model,
        CoedgeAddress {
            shell: 0,
            face: face.face,
            loop_id,
            coedge: 0,
        },
    )
    .unwrap();
    assert_eq!(chain.edge, model.loops[loop_id].coedges[0].edge);
    assert_eq!(
        chain.effective_reversed,
        model.loops[loop_id].coedges[0].reversed ^ face.reversed
    );
    assert_eq!(chain.loop_role, LoopRole::Outer);
}

#[test]
fn vertex_link_preserves_coedge_provenance_and_direction() {
    let model = cube();
    let edge = model.loops[model.faces[0].outer].coedges[0].edge;
    let vertex = model.edges[edge].vertices[0];
    let report = vertex_link_report(&model, vertex).unwrap();
    assert!(!report.isolated);
    assert!(report.incident_edges.contains(&edge));
    assert!(report.uses.iter().any(|u| u.edge == edge && u.outgoing));
}

#[test]
fn face_edge_use_report_retains_every_loop_role() {
    let model = cube();
    let uses = face_edge_use_report(&model, 0).unwrap();
    assert_eq!(uses.len(), model.loops[model.faces[0].outer].coedges.len());
    assert!(uses.iter().all(|u| u.loop_role == LoopRole::Outer));
}

#[test]
fn loop_continuity_detects_oriented_topology_gap() {
    let mut model = cube();
    let loop_id = model.faces[0].outer;
    assert!(loop_continuity_audit(&model, loop_id)
        .unwrap()
        .topological_gaps
        .is_empty());
    model.loops[loop_id].coedges[0].reversed ^= true;
    let report = loop_continuity_audit(&model, loop_id).unwrap();
    assert!(!report.topological_gaps.is_empty());
    assert!(report
        .topological_gaps
        .iter()
        .any(|gap| gap.geometric_gap_mm > 0.));
}

#[test]
fn shell_orientation_audit_reports_conflict_and_free_incidence() {
    let mut model = cube();
    let clean = shell_orientation_audit(&model, 0).unwrap();
    assert!(clean.conflicts.is_empty() && clean.free_edges.is_empty());
    model.shells[0].faces[0].reversed ^= true;
    assert!(!shell_orientation_audit(&model, 0)
        .unwrap()
        .conflicts
        .is_empty());
    model.shells[0].faces.remove(0);
    assert!(!shell_orientation_audit(&model, 0)
        .unwrap()
        .free_edges
        .is_empty());
}

#[test]
fn edge_census_distinguishes_unused_and_manifold_edges() {
    let mut model = cube();
    let mut census = edge_manifold_census(&model).unwrap();
    assert!(census
        .iter()
        .all(|e| e.class == EdgeManifoldClass::Manifold && e.use_count == 2));
    let unused = model.edges.len();
    let cloned = model.edges[0].clone();
    model.edges.push(cloned);
    census = edge_manifold_census(&model).unwrap();
    assert_eq!(census[unused].class, EdgeManifoldClass::Unreferenced);
    assert_eq!(census[unused].distinct_faces, 0);
}

#[test]
fn shell_euler_report_certifies_only_qualified_genus() {
    let model = cube();
    let report = shell_euler_genus_report(&model, 0).unwrap();
    assert_eq!((report.vertices, report.edges, report.faces), (8, 12, 6));
    assert_eq!(report.euler_characteristic, 2);
    assert_eq!(report.connected_components, 1);
    assert_eq!(report.genus, Some(0));
}

#[test]
fn short_edge_detector_returns_sampled_measure_evidence() {
    let model = cube();
    let report = short_edge_diagnostics(&model, 1.01, 3).unwrap();
    assert_eq!(report.len(), 12);
    assert!(report
        .iter()
        .all(|edge| (edge.sampled_length_mm - 1.).abs() < 1e-10 && edge.chord_mm <= 1. + 1e-10));
    assert!(short_edge_diagnostics(&model, 0.5, 3).unwrap().is_empty());
}

#[test]
fn uv_sliver_detector_finds_tiny_trim() {
    let mut model = cube();
    let loop_id = model.faces[0].outer;
    let origin = model.loops[loop_id].coedges[0].pcurve.control_points[0].clone();
    for coedge in &mut model.loops[loop_id].coedges {
        for point in &mut coedge.pcurve.control_points {
            point[0] = origin[0] + (point[0] - origin[0]) * 1e-5;
            point[1] = origin[1] + (point[1] - origin[1]) * 1e-5;
        }
    }
    let report = uv_sliver_face_diagnostics(&model, 1e-6, 0.01, 2).unwrap();
    assert!(report
        .iter()
        .any(|face| face.face == 0 && face.reason == "tiny_uv_area"));
}

#[test]
fn free_edge_gap_candidates_pair_only_nearby_distinct_endpoints() {
    let mut model = cube();
    model.shells[0].closed = false;
    let original_ends = model.edges[0].vertices;
    let duplicate_start = model.vertices.len();
    let start = model.vertices[original_ends[0]].clone();
    let end = model.vertices[original_ends[1]].clone();
    model.vertices.push(start);
    model.vertices.push(end);
    let duplicate_edge = model.edges.len();
    let mut cloned = model.edges[0].clone();
    cloned.vertices = [duplicate_start, duplicate_start + 1];
    model.edges.push(cloned);
    let remaining_use = model.shells[0]
        .faces
        .iter()
        .find(|face| {
            let face = &model.faces[face.face];
            model.loops[face.outer]
                .coedges
                .iter()
                .any(|coedge| coedge.edge == 0)
        })
        .unwrap()
        .face;
    let loop_id = model.faces[remaining_use].outer;
    model.loops[loop_id]
        .coedges
        .iter_mut()
        .find(|coedge| coedge.edge == 0)
        .unwrap()
        .edge = duplicate_edge;
    model.vertices[duplicate_start].point[0] += 1e-5;
    let report = free_edge_gap_candidates(&model, 1e-3, 128).unwrap();
    assert!(report
        .iter()
        .any(|gap| gap.maximum_gap_mm > 0. && gap.maximum_gap_mm <= 1e-3));
    assert!(free_edge_gap_candidates(&model, 1e-12, 128)
        .unwrap()
        .is_empty());
}

#[test]
fn coincident_edge_detector_checks_duplicate_curve_geometry() {
    let mut model = cube();
    let duplicate = model.edges.len();
    let cloned = model.edges[0].clone();
    model.edges.push(cloned);
    let report = coincident_edge_candidates(&model, 1e-12, 5).unwrap();
    assert!(report
        .iter()
        .any(|pair| pair.edges == [0, duplicate] && pair.maximum_sample_residual_mm == 0.));
}

#[test]
fn same_face_seam_audit_checks_orientation_and_lift_residuals() {
    let mut model = cube();
    let loop_id = model.faces[0].outer;
    let repeated = model.loops[loop_id].coedges[0].clone();
    model.loops[loop_id].coedges.push(repeated);
    let report = same_face_seam_diagnostics(&model, 1e-6, 17).unwrap();
    assert_eq!(report.len(), 1);
    assert_eq!(report[0].face, 0);
    assert!(!report[0].opposite_oriented);
    assert!(report[0].maximum_pcurve_residual_mm <= 1e-6);
}

#[test]
fn bounded_vertex_weld_plan_is_deterministic_and_nonmutating() {
    let mut model = cube();
    let duplicate = model.vertices.len();
    let cloned = model.vertices[0].clone();
    model.vertices.push(cloned);
    let before = model.clone();
    let plan = bounded_vertex_weld_plan(&model, weld_limits(0.)).unwrap();
    assert_eq!(plan.clusters.len(), 1);
    assert_eq!(plan.clusters[0].members, vec![0, duplicate]);
    assert_eq!(model, before);
}

#[test]
fn bounded_edge_merge_plan_accepts_only_identity_compatible_pair() {
    let mut model = cube();
    let duplicate = model.edges.len();
    let cloned = model.edges[0].clone();
    model.edges.push(cloned);
    let welds = bounded_vertex_weld_plan(&model, weld_limits(0.)).unwrap();
    let plan = bounded_edge_merge_plan(&model, &welds, 1e-12, 5, 16).unwrap();
    assert!(plan
        .proposals
        .iter()
        .any(|proposal| proposal.merged == duplicate && proposal.representative == 0));
    assert!(plan.execution.starts_with("plan_only"));
}

#[test]
fn face_adjacency_graph_retains_shared_edge_labels() {
    let model = cube();
    let graph = face_adjacency_graph(&model).unwrap();
    assert_eq!(graph.len(), 6);
    assert!(graph.iter().all(|neighbors| neighbors.len() == 4));
    assert!(graph
        .iter()
        .flatten()
        .all(|edge| edge.face != edge.neighbor && !edge.shared_edges.is_empty()));
}

#[test]
fn face_components_include_membership_and_isolates() {
    let model = cube();
    let report = face_component_report(&model).unwrap();
    assert_eq!(report.components, vec![(0..6).collect::<Vec<_>>()]);
    assert!(report.isolated_faces.is_empty());
}

#[test]
fn shell_connectivity_separates_topology_from_body_ownership() {
    let mut model = cube();
    let cloned = model.shells[0].clone();
    model.shells.push(cloned);
    let report = shell_connectivity_report(&model).unwrap();
    assert_eq!(report.components, vec![vec![0, 1]]);
    assert_eq!(report.shared_shell_pairs, vec![[0, 1]]);
    assert_eq!(report.body_shell_ownership, vec![vec![0]]);
}

#[test]
fn boundary_cycle_report_traces_open_shell_rim() {
    let mut model = cube();
    model.shells[0].closed = false;
    model.shells[0].faces.remove(0);
    let report = boundary_cycle_report(&model).unwrap();
    assert_eq!(report.chains.len(), 1);
    assert!(matches!(&report.chains[0], BoundaryChain::Cycle { edges, .. } if edges.len() == 4));
    assert!(report.branch_vertices.is_empty());
}

#[test]
fn coincident_face_support_detector_does_not_claim_trim_equality() {
    let mut model = cube();
    let duplicate = model.faces.len();
    let cloned = model.faces[0].clone();
    model.faces.push(cloned);
    let report = coincident_face_support_candidates(&model, 1e-12, 3).unwrap();
    assert!(report.iter().any(|pair| pair.faces == [0, duplicate]));
    assert!(report.iter().all(|pair| pair.same_parameter_domain));
}

#[test]
fn uv_trim_validity_reports_nonperiodic_excursions() {
    let mut model = cube();
    let loop_id = model.faces[0].outer;
    model.loops[loop_id].coedges[0].pcurve.control_points[0][0] += 10.;
    let report = uv_trim_validity_diagnostics(&model, 5).unwrap();
    assert!(report.iter().any(|v| v.face == 0 && v.excursion[0] > 0.));
}

#[test]
fn coedge_residuals_honor_orientation_and_are_finite() {
    let model = cube();
    let report = coedge_geometry_residuals(&model, 1e-7, 9).unwrap();
    assert_eq!(report.len(), 24);
    assert!(report
        .iter()
        .all(|r| r.within_tolerance && r.maximum_residual_mm.is_finite()));
}

#[test]
fn sliver_repair_is_an_explicit_review_only_plan() {
    let mut model = cube();
    let loop_id = model.faces[0].outer;
    let origin = model.loops[loop_id].coedges[0].pcurve.control_points[0].clone();
    for coedge in &mut model.loops[loop_id].coedges {
        for point in &mut coedge.pcurve.control_points {
            point[0] = origin[0] + (point[0] - origin[0]) * 1e-5;
            point[1] = origin[1] + (point[1] - origin[1]) * 1e-5;
        }
    }
    let plans = plan_uv_sliver_repairs(&model, 1e-6, 0.01, 2).unwrap();
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].incident_loops, vec![loop_id]);
    assert!(plans[0].unsafe_reason.contains("cannot authorize"));
}

#[test]
fn verified_vertex_weld_compacts_and_revalidates_model() {
    let mut model = cube();
    let cloned = model.vertices[0].clone();
    model.vertices.push(cloned);
    let plan = bounded_vertex_weld_plan(&model, weld_limits(0.)).unwrap();
    let healed = apply_verified_vertex_weld(&model, &plan).unwrap();
    assert_eq!(healed.removed_vertices, 1);
    assert_eq!(healed.maximum_vertex_motion_mm, 0.);
    assert_eq!(healed.model.vertices.len(), model.vertices.len() - 1);
    healed.model.validate().unwrap();
}

#[test]
fn adaptive_curve_measure_converges_for_exact_line() {
    let model = cube();
    let report = adaptive_curve_length(&model.edges[0].curve, 1e-12, 1, 4).unwrap();
    assert!(report.converged);
    assert_eq!(report.length_mm, 1.);
    assert_eq!(report.estimated_error_mm, 0.);
}

#[test]
fn point_membership_reports_boundary_before_ray_classification() {
    let model = cube();
    let point = model.vertices[0].point;
    let report = point_membership_diagnostics(
        &model,
        point,
        &[[1., 0.371, 0.113]],
        1e-9,
        1e-7,
        1000,
        10_000,
    )
    .unwrap();
    assert_eq!(report.minimum_vertex_distance_mm, 0.);
    assert_eq!(
        report.classification,
        PointMembershipDiagnostic::BoundaryVertex { vertex: 0 }
    );
}
