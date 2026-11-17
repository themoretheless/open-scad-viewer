use brep_core::minkowski3d::curved::{self, NurbsGraphLimits};
#[path = "support/independent_graph_solids.rs"]
mod fixture;

#[test]
fn independent_curved_carriers_partition_material_and_author_an_ordinary_model() {
    let (a, b) = fixture::layered_solids();
    let r =
        curved::author_retained_nurbs_boolean(&a, &b, "intersection", NurbsGraphLimits::default())
            .unwrap();
    r.model().validate().unwrap();
    assert!(!r.model().is_empty());
    assert_eq!(r.model().bodies.len(), 1);
    assert_eq!(r.certificate().graph.cycles.len(), 2);
    assert!(
        r.certificate()
            .partitions
            .iter()
            .any(|p| p.model.faces.len() > a.faces.len())
    );
    assert!(r.certificate().regions.iter().any(|r| r.keep));
    assert!(r.certificate().regions.iter().any(|r| !r.keep));
    assert!(r.model().faces.iter().any(|f| f.surface.degree_u > 1));
    assert_eq!(r.model().vertices.len(), 8);
    for v in &r.model().vertices {
        let [x, y, z] = v.point;
        assert!(x == 0. || x == 1.);
        assert!(y == x * x / 16. || y == 1. + x * x / 16.);
        assert!(z == 0.25 + x * x / 16. || z == 0.75 + x * x / 16.);
    }
    eprintln!(
        "faces={} edges={} regions={}",
        r.model().faces.len(),
        r.model().edges.len(),
        r.certificate().regions.len()
    );
    curved::verify_retained_nurbs_boolean(&a, &b, r.model(), r.certificate()).unwrap();

    // A middle-pole edit stays far below Model's tolerance and keeps endpoints
    // unchanged. Exact source lift, not those tolerance checks, must reject it.
    let mut forged = r.certificate().partitions.clone();
    let pc = forged[0]
        .model
        .loops
        .iter_mut()
        .flat_map(|l| &mut l.coedges)
        .find(|c| c.pcurve.degree == 2)
        .unwrap();
    pc.pcurve.control_points[1][1] += 1e-12;
    assert!(
        curved::certify_retained_nurbs_boolean(
            &a,
            &b,
            "intersection",
            &forged,
            NurbsGraphLimits::default()
        )
        .is_err()
    );
}

#[test]
fn independently_warped_union_and_differences_survive_original_seams() {
    let (a, b) = fixture::layered_solids();
    for (left, right, op, bodies) in [
        (&a, &b, "difference", 2),
        (&a, &b, "union", 1),
        (&b, &a, "difference", 1),
    ] {
        let r = curved::author_retained_nurbs_boolean(left, right, op, NurbsGraphLimits::default())
            .unwrap();
        r.model().validate().unwrap();
        assert_eq!(r.model().bodies.len(), bodies, "{op}");
        assert!(r.model().persistent_naming_complete());
        assert_eq!(
            r.certificate().regions.iter().filter(|r| r.keep).count(),
            r.model().faces.len()
        );
        if op == "difference" {
            assert!(r.certificate().regions.iter().any(|r| r.keep && r.reverse));
        }
        eprintln!(
            "{op}: bodies={} faces={}",
            r.model().bodies.len(),
            r.model().faces.len()
        );
    }
}

#[test]
fn standard_boolean_uses_the_checked_retained_region_author() {
    let (a, b) = fixture::layered_solids();
    let r = brep_core::operations::boolean(&a, &b, "intersection").unwrap();
    r.validate().unwrap();
    assert_eq!(r.bodies.len(), 1);
    assert_eq!(r.faces.len(), 6);
    // The carrier is copied, not tessellated or fitted into a planar result.
    assert!(r.faces.iter().all(|f| {
        a.faces
            .iter()
            .chain(&b.faces)
            .any(|s| s.surface == f.surface)
    }));
}

#[path = "support/mixed_boolean.rs"]
mod mixed_fixture;
use mixed_fixture::bent_degree_one_box;

#[test]
fn source_atlas_certifies_a_box_with_a_nonredundant_knot() {
    let model = bent_degree_one_box();
    assert!(model.faces.iter().any(|face| {
        let (_, removed, _) = nurbs_core::editing::exact_surface_knot_removal::simplify_clamped_axes(
            &face.surface, cad_predicates::MAX_WORK,
        ).unwrap();
        face.surface.control_points.len() > 2 && removed == 0
    }));
    let atlas = curved::certify_source_atlas(&model, 0).unwrap();
    curved::verify_source_atlas(&model, &atlas).unwrap();
    let mass = brep_core::analysis::mass_properties(&model, 1e-6, 100_000).unwrap();
    assert!((mass.signed_volume_mm3 - 1.).abs() < 1e-6);
}

#[test]
fn folded_solid_face_pair_has_an_embedded_mixed_coordinate_arc() {
    use nurbs_core::ss_intersection as ss;
    use std::sync::Arc;
    let first = bent_degree_one_box();
    let second = brep_core::cuboid([0.25, -0.25, 0.5], [0.75, 1.25, 1.5]).unwrap();
    let source = ss::FiberSources::new(&first.faces[2].surface, &second.faces[3].surface).unwrap();
    let atlas = ss::discover_fiber_surfaces(&source, Default::default()).unwrap()
        .into_atlas().expect("complete original atlas");
    let owner = ss::connect_discovered_fiber_atlas(Arc::new(atlas), Default::default()).unwrap()
        .into_components().expect("complete component census");
    assert_eq!(owner.components().len(), 1);
    let arc = ss::QualifiedEmbeddedOpenFiberArc::qualify(
        Arc::new(owner), 0, 10_000, Default::default(),
    ).unwrap();
    assert!(arc.edges().windows(2).any(|pair| pair[0].curve().free_axis() != pair[1].curve().free_axis()));
    arc.reverify().unwrap();
    let events = curved::certify_mixed_face_pair_events([&first, &second], [2, 3], Default::default()).unwrap();
    assert!(!events.is_empty());
    assert!(events.iter().all(|event| event.component == 0 && event.segment < arc.edges().len()));
    let pieces = curved::certify_mixed_face_pair_pieces([&first, &second], [2, 3], Default::default()).unwrap();
    assert!(pieces.iter().any(|piece| piece.inside == [true, true]));
    assert!(pieces.windows(2).all(|pair| pair[0].endpoints[1] == pair[1].endpoints[0]));

}

#[test]
fn folded_solid_mixed_arcs_form_a_closed_network() {
    let first = bent_degree_one_box();
    let second = brep_core::cuboid([0.25, -0.25, 0.5], [0.75, 1.25, 1.5]).unwrap();
    let network = curved::certify_mixed_intersection_network([&first, &second], Default::default()).unwrap();
    let mut world_by_vertex = std::collections::BTreeMap::new();
    let mut nonbinary = false;
    for arc in &network.arcs {
        for (id, endpoint) in arc.vertices.into_iter().zip(&arc.piece.exact_endpoints) {
            let endpoint = endpoint.as_ref().expect("exact mixed arc endpoint");
            nonbinary |= endpoint.parameters.iter().any(|uv| uv.denom() == &6.into());
            if let Some(previous) = world_by_vertex.insert(id, &endpoint.world) {
                assert_eq!(previous, &endpoint.world);
            }
        }
    }
    assert_eq!(world_by_vertex.len(), network.vertices.len());
    assert!(nonbinary);
    for arc in &network.arcs {
        let trace = arc.piece.exact_trace.as_ref().expect("exact affine trace");
        assert_eq!(Some(&trace[0]), arc.piece.exact_endpoints[0].as_ref());
        assert_eq!(trace.last(), arc.piece.exact_endpoints[1].as_ref());
    }
    let cuts = curved::certify_mixed_face_cut_paths([&first, &second], Default::default()).unwrap();
    assert!(cuts.iter().any(|cut| cut.boundary.is_some()));
    assert!(cuts.iter().flat_map(|cut| &cut.uv).flatten().any(|uv| uv.denom() == &6.into()));
    let contours = curved::certify_mixed_face_contours([&first, &second], Default::default()).unwrap();
    assert!(contours.iter().all(|face| face.contours.len() >= 2));
    for face in &contours {
        let edges = face.contours.iter().flat_map(|ring| &ring.edges);
        let mut uses = std::collections::BTreeMap::new();
        for edge in edges {
            if let curved::ExactMixedCoedgeOrigin::Cut { cut, segment, forward } = edge.origin {
                *uses.entry((cut, segment)).or_insert(0_i32) += if forward { 1 } else { -1 };
            }
        }
        assert!(!uses.is_empty() && uses.values().all(|&count| count == 0));
    }
    let regions = curved::certify_mixed_face_regions([&first, &second], Default::default()).unwrap();
    assert!(regions.len() > first.faces.len() + second.faces.len());
    assert!(regions.iter().all(|region| region.outer.twice_area > num_rational::BigRational::from_integer(0.into())));
    assert_eq!(network.cycles.len(), 1);
    assert!(network.arcs.len() >= 6);
    assert!(network.vertices.iter().any(|vertex| matches!(vertex, curved::OriginalMixedNetworkVertex::ArcJoint { .. })));
}

#[test]
fn folded_solid_regions_select_boolean_material() {
    use brep_core::closed_solid::{BooleanFaceDisposition as D, BooleanMaterialOp as Op};
    let first = bent_degree_one_box();
    let second = brep_core::cuboid([0.25, -0.25, 0.5], [0.75, 1.25, 1.5]).unwrap();
    let intersection = curved::certify_mixed_region_material([&first, &second], Default::default(), Op::Intersection).unwrap();
    let retained = intersection.iter().filter(|r| r.disposition == D::Keep).collect::<Vec<_>>();
    assert_eq!(retained.len(), 6);
    assert_eq!(retained.iter().filter(|r| r.region.operand == 0).count(), 3);
    assert!(retained.iter().all(|r| r.other_inside));
    let difference = curved::certify_mixed_region_material([&first, &second], Default::default(), Op::Difference).unwrap();
    assert_eq!(difference.iter().filter(|r| r.disposition == D::Reverse && r.region.operand == 1).count(), 3);
}

#[test]
fn folded_solid_intersection_sews_exact_rational_shell_and_volume() {
    use brep_core::closed_solid::BooleanMaterialOp;
    let first = bent_degree_one_box();
    let second = brep_core::cuboid([0.25, -0.25, 0.5], [0.75, 1.25, 1.5]).unwrap();
    let shell = curved::certify_mixed_boolean_shell([&first, &second], Default::default(),
        BooleanMaterialOp::Intersection).unwrap();
    assert_eq!(shell.faces.len(), 6);
    let model = curved::author_mixed_boolean_model(
        [&first, &second], Default::default(), BooleanMaterialOp::Intersection,
    ).unwrap();
    assert_eq!(model.bodies.len(), 1);
    assert_eq!(model.faces.len(), 6);
    assert!(brep_topology::explorer::boundary_edges(&model.0).is_empty());
    assert_eq!(shell.signed_volume_mm3, num_rational::BigRational::new(11.into(), 32.into()));
}
#[test]
fn folded_degree_one_surface_intersects_a_box() {
    let model = bent_degree_one_box();
    let cutter = brep_core::cuboid([0.25, -0.25, 0.5], [0.75, 1.25, 1.5]).unwrap();
    for (operation, expected, bodies) in [
        ("intersection", 11. / 32., 1),
        ("union", 45. / 32., 1),
        ("difference", 21. / 32., 1),
        ("xor", 34. / 32., 2),
    ] {
        let out = brep_core::operations::boolean(&model, &cutter, operation)
            .unwrap_or_else(|error| panic!("{operation}: {}: {error}", error.code));
        assert_eq!(out.bodies.len(), bodies, "{operation}");
        assert!(brep_topology::explorer::boundary_edges(&out.0).is_empty(), "{operation}");
        if operation == "xor" {
            let shell_edges = |body: usize| {
                out.shells[out.bodies[body].outer_shell].faces.iter()
                    .flat_map(|use_| &out.loops[out.faces[use_.face].outer].coedges)
                    .map(|use_| use_.edge)
                    .collect::<std::collections::BTreeSet<_>>()
            };
            let first = shell_edges(0);
            let second = shell_edges(1);
            assert!(first.is_disjoint(&second));
            assert!(first.iter().any(|&a| second.iter().any(|&b| out.edges[a].curve == out.edges[b].curve)));
        }
        let mass = brep_core::analysis::mass_properties(&out, 1e-6, 100_000).unwrap();
        assert!((mass.signed_volume_mm3 - expected).abs() < 1e-6, "{operation}");
    }
}

fn multispan_layered_solids() -> (brep_core::Model, brep_core::Model) {
    use nurbs_core::{surface::Axis, surface_edit::insert};
    let (mut a, mut b) = fixture::layered_solids();
    for model in [&mut a, &mut b] {
        for face in &mut model.faces {
            face.surface = insert(&face.surface, Axis::U, 0.25, 1).unwrap();
            face.surface = insert(&face.surface, Axis::V, 0.375, 1).unwrap();
        }
        model.rebuild_topology_ids();
        model.validate().unwrap();
    }
    (a, b)
}

#[test]
fn multispan_fixture_reduces_to_the_exact_original_basis() {
    let actual = multispan_layered_solids();
    let expected = fixture::layered_solids();
    let mut work = 0;
    for (actual, expected) in [(&actual.0, &expected.0), (&actual.1, &expected.1)] {
        for (face, (actual, expected)) in actual.faces.iter().zip(&expected.faces).enumerate() {
            let (reduced, removed, used) =
                nurbs_core::editing::exact_surface_knot_removal::simplify_clamped_axes(
                    &actual.surface, cad_predicates::MAX_WORK,
                ).unwrap();
            work += used;
            assert_eq!(removed, 2, "face {face}");
            assert_eq!(reduced, expected.surface, "face {face}");
        }
    }
    eprintln!("exact reduction work across 12 source faces: {work}");
}

#[test]
fn multispan_source_edges_keep_exact_identity_on_both_carriers() {
    let (a, b) = multispan_layered_solids();
    for model in [&a, &b] {
        for (face, f) in model.faces.iter().enumerate() {
            for use_ in &model.loops[f.outer].coedges {
                let curve = &model.edges[use_.edge].curve;
                let proof = nurbs_core::curve_surface_agreement::verify_exact(
                    curve, &use_.pcurve, &f.surface, use_.reversed, 100_000,
                ).unwrap();
                assert_eq!(proof.map(|proof| proof.outcome), Some(cad_predicates::BezierIdentity::Equal),
                    "exact source lift at face {face}, edge {}", use_.edge);
                let mut changed = curve.clone();
                changed.control_points[1][2] += 1e-10;
                let proof = nurbs_core::curve_surface_agreement::verify_exact(
                    &changed, &use_.pcurve, &f.surface, use_.reversed, 100_000,
                ).unwrap();
                assert_eq!(proof.map(|proof| proof.outcome), Some(cad_predicates::BezierIdentity::Different),
                    "damaged source lift at face {face}, edge {}", use_.edge);
            }
        }
    }
}

#[test]
#[ignore = "qualification probe: full multispan source-atlas replay is expensive in debug"]
fn multispan_carriers_preserve_material_and_volume_in_the_public_boolean() {
    let (a, b) = multispan_layered_solids();
    let proof = curved::author_retained_nurbs_boolean(&a, &b, "intersection", NurbsGraphLimits::default())
        .unwrap();
    assert_eq!(proof.certificate().graph.cycles.len(), 2);
    let result = brep_core::operations::boolean(&a, &b, "intersection").unwrap();
    result.validate().unwrap();
    assert_eq!(result.bodies.len(), 1);
    assert!(brep_topology::explorer::boundary_edges(&result.0).is_empty());
    assert!(result.faces.iter().all(|f| a.faces.iter().chain(&b.faces)
        .any(|original| original.surface == f.surface)));
    let mass = brep_core::analysis::mass_properties(&result, 1e-6, 200_000).unwrap();
    assert!((mass.signed_volume_mm3 - 0.5).abs() < 1e-6);
}

fn check_multispan_retained_operation(operation: &str, bodies: usize, volume: f64) {
    let (a, b) = multispan_layered_solids();
    let result =
        curved::author_retained_nurbs_boolean(&a, &b, operation, NurbsGraphLimits::default())
            .unwrap_or_else(|error| panic!("{operation}: {error}"));
    let model = result.model();
    model.validate().unwrap();
    assert_eq!(model.bodies.len(), bodies);
    assert!(model.shells.iter().all(|shell| shell.closed));
    assert!(brep_topology::explorer::boundary_edges(&model.0).is_empty());
    assert!(model.faces.iter().all(|face| a.faces.iter().chain(&b.faces)
        .any(|source| source.surface == face.surface)));
    assert_eq!(result.certificate().graph.cycles.len(), 2);
    let mass = brep_core::analysis::mass_properties(model, 1e-6, 500_000).unwrap();
    assert!((mass.signed_volume_mm3 - volume).abs() < 1e-6,
        "{operation}: expected {volume}, got {}", mass.signed_volume_mm3);
}

#[test]
#[ignore = "multispan retained Boolean qualification is expensive in debug"]
fn multispan_retained_union() {
    check_multispan_retained_operation("union", 1, 2.5);
}

#[test]
#[ignore = "multispan retained Boolean qualification is expensive in debug"]
fn multispan_retained_difference() {
    check_multispan_retained_operation("difference", 2, 0.5);
}

#[test]
#[ignore = "multispan retained Boolean qualification is expensive in debug"]
fn multispan_retained_xor() {
    check_multispan_retained_operation("xor", 3, 2.);
}

fn check_public_multispan_operation(operation: &str, bodies: usize, volume: f64) {
    let (a, b) = multispan_layered_solids();
    let model = brep_core::operations::boolean(&a, &b, operation)
        .unwrap_or_else(|error| panic!("{operation}: {error}"));
    model.validate().unwrap();
    assert_eq!(model.bodies.len(), bodies);
    assert!(model.shells.iter().all(|shell| shell.closed));
    assert!(brep_topology::explorer::boundary_edges(&model.0).is_empty());
    assert!(model.faces.iter().all(|face| a.faces.iter().chain(&b.faces)
        .any(|source| source.surface == face.surface)));
    let mass = brep_core::analysis::mass_properties(&model, 1e-6, 500_000).unwrap();
    assert!((mass.signed_volume_mm3 - volume).abs() < 1e-6,
        "{operation}: expected {volume}, got {}", mass.signed_volume_mm3);
}

#[test]
#[ignore = "multispan public Boolean qualification is expensive in debug"]
fn multispan_public_union() {
    check_public_multispan_operation("union", 1, 2.5);
}

#[test]
#[ignore = "multispan public Boolean qualification is expensive in debug"]
fn multispan_public_difference() {
    check_public_multispan_operation("difference", 2, 0.5);
}

#[test]
#[ignore = "multispan public Boolean qualification is expensive in debug"]
fn multispan_public_xor() {
    check_public_multispan_operation("xor", 3, 2.);
}

#[test]
fn irrational_authored_endpoints_and_exhausted_graph_work_do_not_become_models() {
    let (a, b) = fixture::solids();
    assert!(
        curved::author_retained_nurbs_boolean(&a, &b, "intersection", NurbsGraphLimits::default())
            .is_err()
    );
    let (a, b) = fixture::layered_solids();
    let limits = NurbsGraphLimits {
        max_rectangles: 1,
        ..Default::default()
    };
    assert!(curved::author_retained_nurbs_boolean(&a, &b, "intersection", limits).is_err());
}

#[test]
fn whole_network_splits_paths_ending_on_original_hole_rims() {
    let (a, b) = fixture::hole_rim_solids();
    let r =
        curved::author_retained_nurbs_boolean(&a, &b, "intersection", NurbsGraphLimits::default())
            .unwrap();
    r.model().validate().unwrap();
    assert_eq!(r.model().bodies.len(), 1);
    let original_holes = a
        .faces
        .iter()
        .enumerate()
        .filter(|(_, f)| !f.holes.is_empty())
        .map(|(f, _)| f)
        .collect::<Vec<_>>();
    let p = &r.certificate().partitions[0];
    assert!(original_holes.iter().all(|f| {
        p.face_sources
            .iter()
            .filter(|&&source| source == *f)
            .count()
            > 1
    }));
    assert!(r.certificate().graph.vertices.iter().any(|k| {
        k.operand == 0
            && a.faces
                .iter()
                .flat_map(|f| &f.holes)
                .any(|&w| a.loops[w].coedges.iter().any(|c| c.edge == k.edge))
    }));
    curved::verify_retained_nurbs_boolean(&a, &b, r.model(), r.certificate()).unwrap();
}

#[test]
fn xor_decomposes_four_use_contact_edges_into_separately_checked_bodies() {
    let (a, b) = fixture::layered_solids();
    let r =
        curved::author_retained_nurbs_boolean(&a, &b, "xor", NurbsGraphLimits::default()).unwrap();
    r.model().validate().unwrap();
    assert_eq!(r.model().bodies.len(), 3);
    let d = r.certificate().xor_decomposition.as_ref().unwrap();
    assert_eq!(d.parts[0].bodies.len(), 2);
    assert_eq!(d.parts[1].bodies.len(), 1);
    assert!(r.certificate().result_atlas.is_none());
    assert!(d.atlases.iter().all(Option::is_some));
    let mut uses = vec![0; r.model().edges.len()];
    for l in &r.model().loops {
        for c in &l.coedges {
            uses[c.edge] += 1;
        }
    }
    assert!(uses.iter().all(|&n| n == 2));
    assert!(r.model().persistent_naming_complete());
    curved::verify_retained_nurbs_boolean(&a, &b, r.model(), r.certificate()).unwrap();
}
