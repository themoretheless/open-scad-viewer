use brep_core::region_replacement as r;
fn network() -> r::CornerPatchNetwork {
    r::propose_corner_patch_network(0.75, [0.13, 0.2, 0.35], 5., 0.214).unwrap()
}
#[test]
fn positive_control_hulls_and_flat_radius_endpoint_jets() {
    let n = network();
    assert_eq!(n.caps.len(), 3);
    assert_eq!(n.strips.len(), 3);
    for s in &n.caps {
        assert_eq!((s.degree_u, s.degree_v), (7, 7));
        assert!(
            s.control_points
                .iter()
                .flatten()
                .flatten()
                .all(|&v| v >= -1e-12 && v <= 0.75 + 1e-12)
        );
    }
    for (axis, s) in n.strips.iter().enumerate() {
        assert!(s.weights.iter().flatten().all(|&w| w == 1.));
        for row in &s.control_points {
            for k in 0..3 {
                if k != axis {
                    assert_eq!(row[0][k], row[1][k]);
                    assert_eq!(row[1][k], row[2][k]);
                    assert_eq!(row[3][k], row[4][k]);
                    assert_eq!(row[4][k], row[5][k]);
                }
            }
        }
    }
}
#[test]
fn closed_body_has_explicit_shared_roles_and_retains_original_vertices() {
    let source = brep_core::cuboid([0.; 3], [10.; 3]).unwrap();
    let before = source.clone();
    let out = r::propose_corner_patch_body(&source, &network()).unwrap();
    assert_eq!(source, before);
    assert_eq!(
        (
            out.model.faces.len(),
            out.model.edges.len(),
            out.model.vertices.len()
        ),
        (15, 36, 23)
    );
    assert_eq!(
        brep_topology::explorer::euler_characteristic(&out.model.0),
        2
    );
    assert_eq!(out.smooth_edges.len(), 15);
    assert_eq!(out.model.shells.len(), 1);
    assert!(out.model.shells[0].closed);
    for i in 1..8 {
        let j = out
            .model
            .vertices
            .iter()
            .position(|v| v.point == source.vertices[i].point)
            .unwrap();
        assert_eq!(out.model.1.vertices[j], source.1.vertices[i]);
    }
}
#[test]
fn inconsistent_owned_surface_and_unsupported_cube_are_atomic_refusals() {
    let source = brep_core::cuboid([0.; 3], [10.; 3]).unwrap();
    let before = source.clone();
    let mut n = network();
    n.caps[0].control_points[0][0][0] += 0.01;
    assert!(r::propose_corner_patch_body(&source, &n).is_err());
    assert_eq!(source, before);
    let other = brep_core::cuboid([1.; 3], [11.; 3]).unwrap();
    assert!(r::propose_corner_patch_body(&other, &network()).is_err());
    let long = r::propose_corner_patch_network(0.75, [0.13, 0.2, 0.35], 10., 0.214).unwrap();
    assert!(r::propose_corner_patch_body(&source, &long).is_err());
    for (r, far, stop, h) in [
        (0., [0.13, 0.2, 0.35], 5., 0.214),
        (0.75, [0., 0.2, 0.35], 5., 0.214),
        (0.75, [0.13, 0.2, 0.35], 0.5, 0.214),
        (0.75, [0.13, 0.2, 0.35], 5., f64::NAN),
    ] {
        assert!(r::propose_corner_patch_network(r, far, stop, h).is_err());
    }
}

#[test]
fn binary_network_has_exact_original_edge_lifts() {
    let source = brep_core::cuboid([0.; 3], [10.; 3]).unwrap();
    let net = r::propose_binary_corner_patch_network(0.75, [0.13, 0.2, 0.35], 5., 0.214).unwrap();
    let body = r::propose_corner_patch_body(&source, &net).unwrap();
    let proof = brep_core::boundary_agreement::verify_exact(&body.model, 1_000_000).unwrap();
    assert!(
        proof.all_equal,
        "{:?}",
        proof
            .uses
            .iter()
            .filter(|u| u
                .decision
                .as_ref()
                .is_none_or(|d| format!("{:?}", d.outcome) != "Equal"))
            .collect::<Vec<_>>()
    );
    assert!(proof.all_joins_exact);
    let limits = brep_core::boundary_embedding::Limits {
        exact_work: 1_000_000,
        trim_pairs: 10_000,
        trim_cells: 100_000,
        trim_domain_cells: 1_000_000,
        spans: 1024,
        contacts: brep_core::face_contacts::Limits {
            pairs: 10_000,
            cells: 100_000,
            domain_cells: 1_000_000,
            cells_per_pair: 1000,
            domain_cells_per_pair: 10_000,
        },
    };
    let global =
        brep_core::boundary_embedding::inspect_with_linear(&body.model, 1e-8, limits, 100_000)
            .unwrap();
    assert!(global.proven);
    assert_eq!(global.intersections.pairs.total_pairs, 105);
    assert_eq!(global.intersections.pairs.next_pair, None);
    let limited = brep_core::boundary_embedding::inspect_with_linear(
        &body.model,
        1e-8,
        brep_core::boundary_embedding::Limits {
            contacts: brep_core::face_contacts::Limits {
                pairs: 1,
                ..limits.contacts
            },
            ..limits
        },
        100_000,
    )
    .unwrap();
    assert!(!limited.proven);
    assert!(limited.intersections.pairs.next_pair.is_some());
}

#[test]
fn unequal_cuboid_sides_keep_exact_lifts_and_original_far_geometry() {
    let extent = [8., 16., 32.];
    let source = brep_core::cuboid([0.; 3], extent).unwrap();
    let net = r::propose_binary_corner_patch_network(0.75, [0.13, 0.2, 0.35], 5., 0.214).unwrap();
    let body = r::propose_corner_patch_body(&source, &net).unwrap();
    let proof = brep_core::boundary_agreement::verify_exact(&body.model, 1_000_000).unwrap();
    assert!(proof.all_equal && proof.all_joins_exact);
    assert_eq!(body.smooth_edges.len(), 15);
    for axis in 0..3 {
        let mut stop = [0.; 3];
        stop[axis] = 5.;
        assert!(body.model.vertices.iter().any(|v| v.point == stop));
    }
    for (vertex, id) in source.vertices.iter().zip(&source.1.vertices).skip(1) {
        assert!(body.model.vertices.iter().zip(&body.model.1.vertices)
            .any(|(saved, saved_id)| saved.point == vertex.point && saved_id == id));
    }
}

#[test]
fn unequal_cuboid_strip_supports_pass_g2_and_planar_stops_fail() {
    use brep_core::sweep_smoothness::geometric::{Tolerances, inspect_edges, inspect_edges_with_graph_work};
    use nurbs_core::surface_join::Decision;

    let source = brep_core::cuboid([0.; 3], [8., 16., 32.]).unwrap();
    let net = r::propose_binary_corner_patch_network(0.75, [0.13, 0.2, 0.35], 5., 0.214).unwrap();
    let body = r::propose_corner_patch_body(&source, &net).unwrap();
    let model = &body.model;
    let edges_on = |face: usize| model.loops[model.faces[face].outer].coedges.iter().map(|c| c.edge);
    let stop_edges: Vec<_> = body.stop_faces.into_iter().flat_map(edges_on).collect();
    let strip_edges: Vec<_> = body.strip_faces.into_iter().flat_map(edges_on).collect();
    let support_edges: Vec<_> = (0..source.faces.len()).flat_map(edges_on)
        .filter(|edge| strip_edges.contains(edge)).collect();
    assert_eq!(support_edges.len(), 6);
    assert_eq!(stop_edges.len(), 9);
    let tolerance = Tolerances { position: model.tolerance_mm, normal: 1e-5, curvature: 1e-4 };
    let supports = inspect_edges(model, &support_edges, tolerance, 2048).unwrap();
    assert!(supports.complete && supports.within_tolerance);
    let smooth = inspect_edges_with_graph_work(
        model, &body.smooth_edges, tolerance, 4096, 1_000_000, 100_000_000,
    ).unwrap();
    assert_eq!(smooth.report.seams.len(), 15);
    assert!(smooth.report.complete && smooth.report.within_tolerance);
    assert!(smooth.report.cells <= 4096 && smooth.report.exact_work <= 1_000_000);
    assert!(smooth.coefficient_work <= 100_000_000);
    let stops = inspect_edges(model, &stop_edges, tolerance, 2048).unwrap();
    assert_eq!(stops.seams.len(), 9);
    assert!(stops.complete && !stops.within_tolerance);
    assert!(stops.seams.iter().all(|seam| seam.inspection.as_ref().is_some_and(|report|
        report.decision == Decision::CorrespondenceExceedsTolerance)));
}

#[test]
fn unequal_cuboid_corner_has_complete_curvature_cover() {
    use brep_core::face_curvature::{Decision, Limits, inspect};

    let source = brep_core::cuboid([0.; 3], [8., 16., 32.]).unwrap();
    let net = r::propose_binary_corner_patch_network(0.75, [0.13, 0.2, 0.35], 5., 0.214).unwrap();
    let body = r::propose_corner_patch_body(&source, &net).unwrap();
    for face in 0..body.model.faces.len() {
        let report = inspect(
            &body.model,
            face,
            10.,
            1e-8,
            Limits { cells: 4000, domain_cells: 60_000, shape_cells: 6000 },
            &[],
        ).unwrap();
        assert_eq!(report.decision, Decision::Within, "face {face}: {}", report.reason);
        assert!(report.absolute_curvature_upper.is_some_and(|upper| upper <= 10.));
    }
}

#[test]
fn closed_cuboid_blend_connects_strips_to_both_corners() {
    let source = brep_core::cuboid([0.; 3], [8., 16., 32.]).unwrap();
    let model = r::propose_closed_cuboid_blend(&source, 0.75, 0.214).unwrap();
    check_closed_cuboid_embedding(&model);
    assert_eq!(model.faces.len(), 42);
    assert_eq!(model.vertices.len(), 56);
    assert_eq!(brep_topology::explorer::euler_characteristic(&model.0), 2);
    use brep_core::sweep_smoothness::geometric::{Tolerances, inspect_edges_with_graph_work};
    let mut pending = Vec::new();
    for edge in 0..model.edges.len() {
        let smooth = inspect_edges_with_graph_work(
            &model,
            &[edge],
            Tolerances {
                position: model.tolerance_mm,
                normal: 1e-5,
                curvature: 1e-4,
            },
            256,
            1_000_000,
            10_000_000,
        )
        .unwrap();
        if !smooth.report.within_tolerance {
            pending.push((edge, smooth.report.seams[0].faces.clone()));
        }
    }
    assert_eq!(model.edges.len(), 96);
    assert!(pending.is_empty(), "Unresolved G2 seams: {pending:?}");
}

fn check_closed_cuboid_embedding(model: &brep_core::Model) {
    let embedding = brep_core::boundary_embedding::inspect_with_linear(
        model,
        1e-8,
        brep_core::boundary_embedding::Limits {
            exact_work: 1_000_000,
            trim_pairs: 10_000,
            trim_cells: 100_000,
            trim_domain_cells: 1_000_000,
            spans: 1024,
            contacts: brep_core::face_contacts::Limits {
                pairs: 1000,
                cells: 1_000_000,
                domain_cells: 1_000_000,
                cells_per_pair: 1000,
                domain_cells_per_pair: 10_000,
            },
        },
        100_000,
    ).unwrap();
    assert!(embedding.proven);
    assert_eq!(embedding.intersections.pairs.total_pairs, 861);
}

#[test]
fn closed_cuboid_blend_respects_curvature_limit_on_every_trimmed_face() {
    let source = brep_core::cuboid([0.; 3], [8., 16., 32.]).unwrap();
    let model = r::propose_closed_cuboid_blend(&source, 0.75, 0.214).unwrap();
    check_curvature_limit(&model);
}

fn check_curvature_limit(model: &brep_core::Model) {
    use brep_core::face_curvature::{Decision, Limits, inspect};

    let mut maximum: f64 = 0.;
    for face in 0..model.faces.len() {
        let report = inspect(
            model, face, 10., 1e-8,
            Limits { cells: 8000, domain_cells: 100_000, shape_cells: 12_000 },
            &[],
        ).unwrap();
        assert_eq!(report.decision, Decision::Within, "face {face}: {}", report.reason);
        maximum = maximum.max(report.absolute_curvature_upper.unwrap());
    }
    assert!(maximum <= 10.);
    eprintln!("Whole-shell principal curvature upper bound: {maximum:.9} mm^-1");
}

#[test]
fn closed_cuboid_blend_retains_g2_with_three_different_edge_profiles() {
    use brep_core::sweep_smoothness::geometric::{Tolerances, inspect_edges_with_graph_work};
    let source = brep_core::cuboid([0.; 3], [8., 16., 32.]).unwrap();
    let model = r::propose_closed_cuboid_blend_with_midpoint_setbacks(
        &source, 0.75, [0.45, 0.55, 0.65], 0.214,
    ).unwrap();
    check_closed_cuboid_embedding(&model);
    assert_eq!(model.faces.len(), 42);
    let extent = [8., 16., 32.];
    for (axis, requested) in [0.45, 0.55, 0.65].into_iter().enumerate() {
        for face in &model.faces[24 + 4 * axis..28 + 4 * axis] {
            for (u, transverse_axis) in [(0., (axis + 1) % 3), (1., (axis + 2) % 3)] {
                let coordinate = face.surface.evaluate(u, 0.5).unwrap().point[transverse_axis];
                let actual = coordinate.min(extent[transverse_axis] - coordinate);
                assert!((actual - requested).abs() <= 2205. / 2f64.powi(25),
                    "Expected {requested} mm, measured {actual} mm");
            }
        }
    }
    let tolerance = Tolerances { position: model.tolerance_mm, normal: 1e-5, curvature: 1e-4 };
    let mut pending = Vec::new();
    for edge in 0..model.edges.len() {
        let report = inspect_edges_with_graph_work(
            &model, &[edge], tolerance, 1024, 1_000_000, 100_000_000,
        ).unwrap();
        if !report.report.within_tolerance { pending.push((edge, report.report.seams[0].faces.clone())); }
    }
    assert!(pending.is_empty(), "Unresolved G2 seams: {pending:?}");
}

#[test]
fn different_edge_profiles_stay_within_the_curvature_limit() {
    let source = brep_core::cuboid([0.; 3], [8., 16., 32.]).unwrap();
    let model = r::propose_closed_cuboid_blend_with_midpoint_setbacks(
        &source, 0.75, [0.45, 0.55, 0.65], 0.214,
    ).unwrap();
    check_curvature_limit(&model);
}

#[test]
fn closed_cuboid_blend_sews_eight_distinct_corner_setbacks() {
    use brep_core::sweep_smoothness::geometric::{Tolerances, inspect_edges_with_graph_work};
    let extent = [8., 16., 32.];
    let source = brep_core::cuboid([0.; 3], extent).unwrap();
    let setbacks = [0.55, 0.6, 0.65, 0.7, 0.75, 0.8, 0.85, 0.9];
    let model = r::propose_closed_cuboid_blend_with_corner_setbacks(
        &source, setbacks, 0.214,
    ).unwrap();
    check_closed_cuboid_embedding(&model);
    for axis in 0..3 {
        let transverse = (axis + 1) % 3;
        for (strip, corner) in (0..8).filter(|c| c & (1 << axis) == 0).enumerate() {
            let surface = &model.faces[24 + axis * 4 + strip].surface;
            for (v, vertex) in [(0., corner), (1., corner | (1 << axis))] {
                let end = surface.evaluate(0., v).unwrap().point;
                let setback = end[transverse].min(extent[transverse] - end[transverse]);
                assert!((setback - setbacks[vertex]).abs() <= 2205. / 2f64.powi(25));
            }
        }
    }
    let t = Tolerances { position: model.tolerance_mm, normal: 1e-5, curvature: 1e-4 };
    for edge in 0..model.edges.len() {
        let report = inspect_edges_with_graph_work(&model, &[edge], t, 1024, 1_000_000, 100_000_000).unwrap();
        assert!(report.report.within_tolerance, "G2 unresolved on edge {edge}");
    }
    check_curvature_limit(&model);
}

#[test]
fn closed_cuboid_blend_sews_three_directional_setbacks_at_each_corner() {
    use brep_core::sweep_smoothness::geometric::{Tolerances, inspect_edges_with_graph_work};

    let source = brep_core::cuboid([0.; 3], [8., 20., 48.]).unwrap();
    let factors = [1., 1.25, 1.5];
    let model = r::propose_closed_cuboid_blend_with_axis_setbacks(
        &source, [0.75; 8], factors, 0.214,
    ).unwrap();
    check_closed_cuboid_embedding(&model);
    for (axis, factor) in factors.into_iter().enumerate() {
        let (strip_axis, u) = ((axis + 2) % 3, 0.);
        let strip = &model.faces[24 + 4 * strip_axis].surface;
        assert!((strip.evaluate(u, 0.).unwrap().point[axis] - 0.75 * factor).abs() <= 0.0001);
    }
    let tolerances = Tolerances { position: model.tolerance_mm, normal: 1e-5, curvature: 1e-4 };
    for edge in 0..model.edges.len() {
        let report = inspect_edges_with_graph_work(
            &model, &[edge], tolerances, 1024, 1_000_000, 100_000_000,
        ).unwrap();
        assert!(report.report.within_tolerance, "G2 unresolved on edge {edge}");
    }
    check_curvature_limit(&model);
}

#[test]
fn each_cuboid_vertex_has_its_own_three_directional_setbacks() {
    let extent = [8., 16., 32.];
    let source = brep_core::cuboid([0.; 3], extent).unwrap();
    let setbacks = std::array::from_fn(|corner| {
        [0.875, 1., 1.125].map(|base| base + corner as f64 / 32.)
    });
    let model = r::propose_closed_cuboid_blend_with_vertex_axis_setbacks(
        &source, setbacks, 0.214,
    ).unwrap();
    for axis in 0..3 {
        for (strip, corner) in (0..8).filter(|c| c & (1 << axis) == 0).enumerate() {
            let surface = &model.faces[24 + 4 * axis + strip].surface;
            for (v, vertex) in [(0., corner), (1., corner | (1 << axis))] {
                for (u, direction) in [(0., (axis + 1) % 3), (1., (axis + 2) % 3)] {
                    let p = surface.evaluate(u, v).unwrap().point;
                    let setback = p[direction].min(extent[direction] - p[direction]);
                    assert!((setback - setbacks[vertex][direction]).abs() <= 0.0001);
                }
            }
        }
    }
    let proof = r::qualify_closed_cuboid_blend(&model).unwrap();
    assert_eq!((proof.seams, proof.faces, proof.face_pairs), (96, 42, 861));
    assert!(proof.curvature_upper <= 10.);
}

#[test]
fn cuboid_blend_qualification_rejects_unrounded_stock() {
    let source = brep_core::cuboid([0.; 3], [8., 16., 32.]).unwrap();
    assert!(r::qualify_closed_cuboid_blend(&source).is_err());
}

#[test]
fn translated_cuboid_preserves_stock_planes_and_qualifies_in_world_coordinates() {
    let min = [-4., 4., -8.];
    let max = [4., 20., 24.];
    let source = brep_core::cuboid(min, max).unwrap();
    let setbacks = [[0.875, 1., 1.125]; 8];
    let model = r::propose_closed_cuboid_blend_with_vertex_axis_setbacks(
        &source, setbacks, 0.214,
    ).unwrap();
    for axis in 0..3 {
        let coordinates: Vec<_> = model.vertices.iter().map(|v| v.point[axis]).collect();
        assert!(coordinates.iter().all(|&v| min[axis] <= v && v <= max[axis]));
        assert!(coordinates.contains(&min[axis]) && coordinates.contains(&max[axis]));
    }
    let proof = r::qualify_closed_cuboid_blend(&model).unwrap();
    assert_eq!((proof.seams, proof.faces, proof.face_pairs), (96, 42, 861));
    assert!(proof.curvature_upper <= 10.);
}
