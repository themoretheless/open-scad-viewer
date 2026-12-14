use brep_core::{closed_solid as solid, mixed_root_model as mixed};
use nurbs_core::{ss_intersection as ss, trim_domain::Location};
#[allow(dead_code)]
#[path = "../../nurbs-core/tests/support/ss_closed_fiber.rs"]
mod atlas_fixture;
#[path = "../../nurbs-core/tests/support/ss_root_circle.rs"]
mod fixture;
#[path = "support/closed_solid_policy.rs"]
mod policy;
fn source() -> solid::QualifiedClosedSolid {
    solid::qualify(
        brep_core::cuboid([0., 0., -1.], [1., 1., 0.]).unwrap(),
        policy::policy(),
    )
    .unwrap()
    .into_solid()
    .unwrap()
}
#[test]
fn whole_original_boxes_belong_to_exactly_the_proved_finite_piece() {
    let source = source();
    let wire = fixture::wire();
    let cut =
        mixed::split_closed_contour_candidate(&source, 1, &wire, 0, [0.5; 2], Default::default())
            .unwrap();
    let inner = cut
        .classify_rectangle([[0.45, 0.55]; 2], Default::default())
        .unwrap();
    assert_eq!(inner.source_location(), Location::Inside);
    assert_eq!(inner.inside_piece(), Location::Inside);
    assert_eq!(inner.outside_piece(), Location::Outside);
    assert_eq!(inner.winding(), Some(1));
    inner.reverify().unwrap();
    let outer = cut
        .classify_rectangle([[0.025, 0.10]; 2], Default::default())
        .unwrap();
    assert_eq!(outer.inside_piece(), Location::Outside);
    assert_eq!(outer.outside_piece(), Location::Inside);
    outer.reverify().unwrap();
    let boundary = cut
        .classify_rectangle(
            [[0.49, 0.51], [0.80, 0.83]],
            mixed::CutRectangleLimits {
                winding: ss::OriginalSsWindingLimits {
                    max_segments: 8,
                    ..Default::default()
                },
                ..Default::default()
            },
        )
        .unwrap();
    assert_eq!(boundary.inside_piece(), Location::Unresolved);
    assert_eq!(boundary.outside_piece(), Location::Unresolved);
    assert!(boundary.root_refusal().is_some());
    assert_eq!(boundary.root_segments(), None);
    boundary.reverify().unwrap();
    assert!(
        cut.classify_rectangle([[-0.1, 0.1], [0.4, 0.5]], Default::default())
            .is_err()
    );
    assert!(
        cut.classify_rectangle(
            [[0.4, 0.5]; 2],
            mixed::CutRectangleLimits {
                domain_cells: 0,
                ..Default::default()
            }
        )
        .is_err()
    );
}
#[test]
fn inherited_hole_is_outside_both_pieces_and_winding_reversal_preserves_membership() {
    let outer = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
    let hole = vec![
        [0.4375, 0.4375],
        [0.4375, 0.5625],
        [0.5625, 0.5625],
        [0.5625, 0.4375],
    ];
    let model = brep_core::extrude_polygon_with_holes(&outer, &[hole], -1., 0.).unwrap();
    let face = model
        .faces
        .iter()
        .position(|f| {
            !f.holes.is_empty()
                && f.surface
                    .control_points
                    .iter()
                    .flatten()
                    .all(|p| p[2] == 0.)
        })
        .unwrap();
    let wire = fixture::wire_on(model.faces[face].surface.clone());
    let body = solid::qualify(model, policy::policy())
        .unwrap()
        .into_solid()
        .unwrap();
    let reversed = ss::OriginalSsRootWire::new(
        wire.edges()
            .iter()
            .rev()
            .map(|e| ss::OriginalSsRootEdge::new(e.end().clone(), e.start().clone()).unwrap())
            .collect(),
    )
    .unwrap();
    for contour in [&wire, &reversed] {
        let cut = mixed::split_closed_contour_candidate(
            &body,
            face,
            contour,
            0,
            [0.5, 0.6875],
            Default::default(),
        )
        .unwrap();
        let hole = cut
            .classify_rectangle([[0.49, 0.51]; 2], Default::default())
            .unwrap();
        assert_eq!(hole.source_location(), Location::Outside);
        assert_eq!(hole.inside_piece(), Location::Outside);
        assert_eq!(hole.outside_piece(), Location::Outside);
        assert_eq!(hole.root_segments(), Some(0));
        hole.reverify().unwrap();
        let material = cut
            .classify_rectangle([[0.48, 0.52], [0.66, 0.70]], Default::default())
            .unwrap();
        assert_eq!(material.inside_piece(), Location::Inside);
        assert_eq!(material.outside_piece(), Location::Outside);
    }
}
#[path = "support/quadratic_graph_body.rs"]
mod graph;

#[test]
fn automatic_census_anchors_search_past_retained_wire_vertices() {
    use std::sync::Arc;

    let a = source();
    let mut curved_policy = policy::policy();
    curved_policy.geometry.boundary.contacts.cells_per_pair = 256;
    curved_policy.geometry.boundary.contacts.domain_cells_per_pair = 10000;
    let b = solid::qualify(graph::bowl(), curved_policy)
        .unwrap()
        .into_solid()
        .unwrap();
    let wire = fixture::wire();
    let charts: Vec<_> =
        atlas_fixture::family(wire.edges()[0].curve().source(), &[([0.5; 2], [0.3125; 2])])
            .into_iter()
            .map(|c| {
                c.source()
                    .certify_quotient(c.domain(), c.free_axis(), Default::default())
                    .unwrap()
                    .into_fiber()
                    .unwrap()
            })
            .collect();
    let coverage = ss::cover_quotient_fiber_surfaces(&charts, Default::default())
        .unwrap()
        .into_coverage()
        .unwrap();
    let curves: Vec<_> = coverage.fibers().iter()
        .map(|c| Arc::new(ss::OriginalSsRootCurve::from_quotient(c.clone())))
        .collect();
    let interior_port = |wire: &ss::OriginalSsRootWire, point: Arc<ss::OriginalSsRootPoint>| {
        wire.edges().iter().enumerate().find_map(|(index, edge)| {
            let port = ss::bind_original_ss_port(
                point.clone(), edge.curve().clone(), [0; 4], Default::default(),
            ).ok()?;
            let p = port.parameter_bounds();
            let (lo, hi) = if edge.forward() {
                (edge.start().parameter_bounds(), edge.end().parameter_bounds())
            } else {
                (edge.end().parameter_bounds(), edge.start().parameter_bounds())
            };
            (lo[1] < p[0] && p[1] < hi[0]).then_some((index, port))
        })
    };
    let mut wire = wire;
    let [lo, hi] = curves[0].parameter_domain();
    // Retained vertices cannot serve as strict interior anchors.
    for fraction in [0.5, 0.25, 0.75] {
        let point = Arc::new(ss::OriginalSsRootPoint::new(
            curves[0].clone(), lo * (1. - fraction) + hi * fraction,
        ).unwrap());
        let (index, port) = interior_port(&wire, point).unwrap();
        let mut edges = wire.edges().to_vec();
        let edge = &edges[index];
        let pieces = [
            ss::OriginalSsRootEdge::new(edge.start().clone(), port.clone()).unwrap(),
            ss::OriginalSsRootEdge::new(port, edge.end().clone()).unwrap(),
        ];
        edges.splice(index..=index, pieces);
        wire = ss::OriginalSsRootWire::new(edges).unwrap();
    }
    let jordan = Arc::new(mixed::qualify_paired_interior_loop(
        &a, 1, &b, 1, &wire, [[0.5; 2]; 2], Default::default(),
    ).unwrap());
    jordan.reverify().unwrap();
    let anchors: Vec<_> = curves.iter().map(|curve| {
        let [lo, hi] = curve.parameter_domain();
        let parameter = lo * 0.875 + hi * 0.125;
        let point = Arc::new(ss::OriginalSsRootPoint::new(curve.clone(), parameter).unwrap());
        let (edge, _) = interior_port(&wire, point).unwrap();
        mixed::InteriorCensusAnchor { component: 0, edge, parameter, phase: [0; 4] }
    }).collect();
    mixed::qualify_interior_ss_census(
        vec![jordan.clone()], coverage.clone(), &anchors, Default::default(),
    ).expect("manual interior anchors must qualify").reverify().unwrap();
    assert!(mixed::QualifiedInteriorSsCensus::qualify_with_automatic_anchors(
        vec![jordan.clone()], coverage.clone(), Default::default(), wire.edges().len(),
    ).is_err(), "anchor search must enforce its allowance after collecting candidate edges");
    mixed::QualifiedInteriorSsCensus::qualify_with_automatic_anchors(
        vec![jordan], coverage, Default::default(), 4096,
    ).expect("automatic anchors must search beyond retained wire vertices")
        .reverify().unwrap();
}

#[test]
fn actual_intersecting_nurbs_bodies_select_material_on_both_finite_cut_pieces() {
    use solid::{BooleanMaterialOp as Op, BooleanSourceSide as Side};
    let a = source();
    let wire = fixture::wire();
    let b = graph::bowl();
    assert_eq!(
        &b.faces[1].surface,
        wire.edges()[0].curve().source().second()
    );
    let mut curved_policy = policy::policy();
    curved_policy.geometry.boundary.contacts.cells_per_pair = 256;
    curved_policy
        .geometry
        .boundary
        .contacts
        .domain_cells_per_pair = 10000;
    let admission = solid::qualify(b, curved_policy).unwrap();
    assert!(
        admission.solid().is_some(),
        "Original curved input lacks complete continuous material admission"
    );
    let b = admission.into_solid().unwrap();
    let owner = ss::construct_qualified_closed_ss_branches(
        wire.edges()[0].curve().source(),
        Default::default(),
    )
    .unwrap();
    let cycle = ss::order_closed_fiber_cycle(&owner, 0, Default::default()).unwrap();
    let automatic = mixed::QualifiedInteriorSsLoop::qualify_from_cycle(
        [(&a, 1), (&b, 1)],
        &cycle,
        Default::default(),
        64,
    )
    .unwrap();
    assert_eq!(automatic.joints().len(), cycle.arcs().len());
    automatic.reverify().unwrap();
    for cut in automatic.cuts() {
        assert_ne!(cut.source_face(), cut.inside_face());
        cut.model()
            .topology()
            .validate_topology_with_vertices(|_| Ok(()))
            .unwrap();
    }

    let jordan =
        mixed::qualify_paired_interior_loop(&a, 1, &b, 1, &wire, [[0.5; 2]; 2], Default::default())
            .unwrap();
    assert_eq!(jordan.joints().len(), wire.edges().len());
    assert!(!jordan.cuts()[0].geometry_admitted());
    jordan.reverify().unwrap();
    let jordan = std::sync::Arc::new(jordan);
    let charts: Vec<_> =
        atlas_fixture::family(wire.edges()[0].curve().source(), &[([0.5; 2], [0.3125; 2])])
            .into_iter()
            .map(|c| {
                let r = c
                    .source()
                    .certify_quotient(c.domain(), c.free_axis(), Default::default())
                    .unwrap();
                let report = r.report().clone();
                r.into_fiber()
                    .unwrap_or_else(|| panic!("census graph: {report:?}"))
            })
            .collect();
    let r = ss::cover_quotient_fiber_surfaces(&charts, Default::default()).unwrap();
    let report = r.report().clone();
    let coverage = r
        .into_coverage()
        .unwrap_or_else(|| panic!("census coverage: {report:?}"));
    let axis_index = |axis| match axis {
        ss::FiberAxis::FirstU => 0,
        ss::FiberAxis::FirstV => 1,
        ss::FiberAxis::SecondU => 2,
        ss::FiberAxis::SecondV => 3,
    };
    let anchors: Vec<_> = charts
        .iter()
        .map(|c| {
            let d = c.domain()[axis_index(c.free_axis())];
            let parameter = (d[0] + d[1]) * 0.5;
            let point = std::sync::Arc::new(
                ss::OriginalSsRootPoint::new(
                    std::sync::Arc::new(ss::OriginalSsRootCurve::from_quotient(c.clone())),
                    parameter,
                )
                .unwrap(),
            );
            let edge = wire
                .edges()
                .iter()
                .position(|edge| {
                    let Ok(port) = ss::bind_original_ss_port(
                        point.clone(),
                        edge.curve().clone(),
                        [0; 4],
                        Default::default(),
                    ) else {
                        return false;
                    };
                    let p = port.parameter_bounds();
                    let (a, b) = if edge.forward() {
                        (
                            edge.start().parameter_bounds(),
                            edge.end().parameter_bounds(),
                        )
                    } else {
                        (
                            edge.end().parameter_bounds(),
                            edge.start().parameter_bounds(),
                        )
                    };
                    a[1] < p[0] && p[1] < b[0]
                })
                .expect("No exact root anchor on the supplied wire");
            mixed::InteriorCensusAnchor {
                component: 0,
                edge,
                parameter,
                phase: [0; 4],
            }
        })
        .collect();
    let partial = ss::cover_quotient_fiber_box(&charts, [[0.45, 0.55]; 4], Default::default())
        .unwrap()
        .into_coverage()
        .unwrap();
    assert!(!partial.covers_entire_surfaces());
    assert!(
        mixed::qualify_interior_ss_census(
            vec![jordan.clone()],
            partial,
            &anchors,
            Default::default()
        )
        .is_err()
    );
    let mut wrong_edge = anchors.clone();
    wrong_edge[0].edge = (wrong_edge[0].edge + 4) % wire.edges().len();
    assert!(
        mixed::qualify_interior_ss_census(
            vec![jordan.clone()],
            coverage.clone(),
            &wrong_edge,
            Default::default()
        )
        .is_err()
    );
    let census = mixed::qualify_interior_ss_census(
        vec![jordan.clone()],
        coverage.clone(),
        &anchors,
        Default::default(),
    )
    .unwrap();
    assert_eq!(census.components().len(), 1);
    let census = std::sync::Arc::new(census);
    for support in 0..2 {
        let arrangement = census
            .build_face_arrangement(support, Default::default())
            .unwrap();
        assert_eq!(arrangement.parents(), &[None]);
        assert_eq!(arrangement.region_faces().len(), 2);
        assert!(!arrangement.geometry_admitted());
        assert_eq!(arrangement.face_for_signature(&[false]).unwrap(), 1);
        assert_eq!(
            arrangement.face_for_signature(&[true]).unwrap(),
            arrangement.region_faces()[1]
        );
        assert!(arrangement.face_for_signature(&[]).is_err());
        assert_eq!(
            arrangement.model().topology().faces.len(),
            a.model().faces.len() + 1
        );
        assert_eq!(
            arrangement.model().topology().edges.len(),
            a.model().edges.len() + wire.edges().len()
        );
    }

    for support in 0..2 {
        let inner = census
            .classify_rectangle(support, [[0.48, 0.52], [0.66, 0.70]], Default::default())
            .unwrap();
        assert_eq!(inner.location(), Location::Inside);
        assert_eq!(inner.signature(), Some(&[true][..]));
        let outer = census
            .classify_rectangle(support, [[0.035, 0.065]; 2], Default::default())
            .unwrap();
        assert_eq!(outer.signature(), Some(&[false][..]));
        let boundary = census
            .classify_rectangle(
                support,
                [[0.49, 0.51], [0.80, 0.83]],
                mixed::CutRectangleLimits {
                    winding: ss::OriginalSsWindingLimits {
                        max_segments: 8,
                        ..Default::default()
                    },
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(boundary.location(), Location::Unresolved);
        assert!(boundary.signature().is_none());
    }
    assert!(
        census
            .classify_rectangle(2, [[0.4, 0.6]; 2], Default::default())
            .is_err()
    );
    assert!(
        mixed::qualify_interior_ss_census(
            vec![jordan.clone()],
            coverage.clone(),
            &anchors[1..],
            Default::default()
        )
        .is_err()
    );
    let mut forged = anchors.clone();
    forged[0].parameter = -1.;
    assert!(
        mixed::qualify_interior_ss_census(
            vec![jordan.clone()],
            coverage.clone(),
            &forged,
            Default::default()
        )
        .is_err()
    );
    assert!(
        mixed::qualify_interior_ss_census(
            vec![jordan.clone(), jordan.clone()],
            coverage,
            &anchors,
            mixed::InteriorCensusLimits {
                separation_queries: 8,
                ..Default::default()
            }
        )
        .is_err()
    );

    let doubled =
        ss::OriginalSsRootWire::new(wire.edges().iter().chain(wire.edges()).cloned().collect())
            .unwrap();
    assert!(
        mixed::qualify_paired_interior_loop(
            &a,
            1,
            &b,
            1,
            &doubled,
            [[0.5; 2]; 2],
            Default::default()
        )
        .is_err()
    );

    assert!(
        mixed::qualify_paired_interior_loop(&a, 0, &b, 1, &wire, [[0.5; 2]; 2], Default::default())
            .is_err()
    );

    let cut = mixed::split_closed_contour_candidate(&a, 1, &wire, 0, [0.5; 2], Default::default())
        .unwrap();
    let directions = [[1., 0.317, 0.173], [0.239, 1., 0.419], [0.137, 0.283, 1.]];
    let rejected = census
        .sew_intersection_candidate(
            [[[0.48, 0.52], [0.66, 0.70]]; 2],
            &directions,
            1e-7,
            Default::default(),
            [Default::default(); 2],
            Default::default(),
        )
        .err()
        .expect("a discarded face cannot contribute to the intersection");
    assert!(
        rejected.to_string().contains("discarded face"),
        "{rejected}"
    );
    // The plane is above the bowl within the ring, so this lens is
    // the bounded first-minus-second component.
    let lens = census
        .sew_boolean_candidate(
            Op::Difference,
            [[[0.48, 0.52], [0.66, 0.70]]; 2],
            &directions,
            1e-7,
            Default::default(),
            [Default::default(); 2],
            mixed::RootBoundaryVolumeLimits {
                absolute_error: 5e-4,
                cells: 16384,
                ..Default::default()
            },
        )
        .unwrap();
    let [lo, hi] = lens.volume();
    let expected = std::f64::consts::PI * 0.3125_f64.powi(4) / 2.;
    assert!(lo <= expected && expected <= hi);
    assert!(lens.model().topology().boundary_edges().is_empty());
    // The two-face lens is only one part of this difference. The
    // completeness check must reject it as a result for the entire body pair.
    let exterior = [[[0.035, 0.065]; 2]];
    assert!(
        census
            .sew_complete_paired_boolean(
                Op::Difference,
                [[[0.48, 0.52], [0.66, 0.70]]; 2],
                [&exterior, &exterior],
                &directions,
                1e-7,
                Default::default(),
                [Default::default(); 2],
                Default::default(),
                64,
            )
            .is_err()
    );
    let above = graph::above_bowl();
    assert_eq!(
        &above.faces[1].surface,
        wire.edges()[0].curve().source().second()
    );
    let above = solid::qualify(above, curved_policy)
        .unwrap()
        .into_solid()
        .unwrap();
    let outside_hole = vec![
        [0.0625, 0.0625],
        [0.0625, 0.125],
        [0.125, 0.125],
        [0.125, 0.0625],
    ];
    let perforated = brep_core::extrude_polygon_with_holes(
        &[[0., 0.], [1., 0.], [1., 1.], [0., 1.]],
        &[outside_hole],
        -1.,
        0.,
    )
    .unwrap();
    let cut_face = perforated
        .faces
        .iter()
        .position(|face| face.surface == *wire.edges()[0].curve().source().first())
        .expect("perforated face must retain the planar SS support");
    assert_eq!(perforated.faces[cut_face].holes.len(), 1);
    let perforated = solid::qualify(perforated, policy::policy())
        .unwrap()
        .into_solid()
        .unwrap();
    let intersection_loop = mixed::qualify_paired_interior_loop(
        &perforated,
        cut_face,
        &above,
        1,
        &wire,
        [[0.5; 2]; 2],
        Default::default(),
    )
    .unwrap();
    let coverage = ss::cover_quotient_fiber_surfaces(&charts, Default::default())
        .unwrap()
        .into_coverage()
        .unwrap();
    let intersection_census = std::sync::Arc::new(
        mixed::qualify_interior_ss_census(
            vec![std::sync::Arc::new(intersection_loop)],
            coverage,
            &anchors,
            Default::default(),
        )
        .unwrap(),
    );
    let missing_region = intersection_census
        .sew_complete_paired_intersection(
            [[[0.48, 0.52], [0.66, 0.70]]; 2],
            [&[], &[]],
            &directions,
            1e-7,
            Default::default(),
            [Default::default(); 2],
            Default::default(),
            2048,
        )
        .err()
        .expect("complete intersection requires coverage of every region");
    assert!(
        missing_region
            .to_string()
            .contains("every arrangement region")
    );
    let exterior = [[[0.13, 0.15]; 2]];
    let (common, [lo, hi]) = intersection_census
        .assemble_complete_paired_boolean(
            Op::Intersection,
            &[[[[0.48, 0.52], [0.66, 0.70]]; 2]],
            [&exterior, &exterior],
            &directions,
            1e-7,
            Default::default(),
            [Default::default(); 2],
            mixed::RootBoundaryVolumeLimits {
                absolute_error: 5e-4,
                cells: 16384,
                ..Default::default()
            },
            2048,
        )
        .unwrap();
    assert!(lo <= expected && expected <= hi);
    assert_eq!(common.topology().bodies.len(), 1);
    assert!(common.topology().boundary_edges().is_empty());
    let automatic_census = std::sync::Arc::new(
        mixed::QualifiedInteriorSsCensus::qualify_from_closed_branches(
            [(&perforated, cut_face), (&above, 1)],
            &owner,
            Default::default(),
            Default::default(),
            Default::default(),
            Default::default(),
            64,
            4096,
        )
        .unwrap(),
    );
    let (automatic_common, [lo, hi]) = automatic_census
        .assemble_automatic_paired_boolean(
            Op::Intersection,
            &directions,
            1e-7,
            Default::default(),
            [Default::default(); 2],
            mixed::RootBoundaryVolumeLimits {
                absolute_error: 5e-4,
                cells: 16384,
                ..Default::default()
            },
            2048,
            64,
        )
        .unwrap();
    assert!(lo <= expected && expected <= hi);
    assert_eq!(automatic_common.topology().bodies.len(), 1);
    assert!(automatic_common.topology().boundary_edges().is_empty());
    let arrangement = std::sync::Arc::new(
        census
            .build_face_arrangement(0, Default::default())
            .unwrap(),
    );
    let bound = arrangement
        .qualify_boolean_rectangle(
            Op::Difference,
            [[0.48, 0.52], [0.66, 0.70]],
            &directions,
            Default::default(),
        )
        .unwrap();
    assert_eq!(bound.face(), arrangement.region_faces()[1]);
    assert!(std::sync::Arc::ptr_eq(bound.arrangement(), &arrangement));
    assert!(bound.material().boolean_material().retain());
    let proved = census
        .qualify_boolean_rectangle(
            Op::Difference,
            Side::First,
            [[0.48, 0.52], [0.66, 0.70]],
            &directions,
            Default::default(),
        )
        .unwrap();
    assert_eq!(proved.region().signature(), Some(&[true][..]));
    assert!(proved.boolean_material().retain());
    proved.reverify().unwrap();
    assert!(
        census
            .qualify_boolean_rectangle(
                Op::Union,
                Side::First,
                [[0.49, 0.51], [0.80, 0.83]],
                &directions,
                mixed::CutMaterialLimits {
                    region: mixed::CutRectangleLimits {
                        winding: ss::OriginalSsWindingLimits {
                            max_segments: 8,
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                    ..Default::default()
                }
            )
            .is_err()
    );

    for (operation, inside_keep, outside_keep, outside_reverse) in [
        (Op::Union, true, false, false),
        (Op::Intersection, false, true, false),
        (Op::Difference, true, false, false),
        (Op::Xor, true, true, true),
    ] {
        let complete = census
            .qualify_boolean_rectangle(
                operation,
                Side::First,
                [[0.48, 0.52], [0.66, 0.70]],
                &directions,
                Default::default(),
            )
            .unwrap();
        assert_eq!(complete.region().signature(), Some(&[true][..]));
        assert_eq!(complete.boolean_material().retain(), inside_keep);
        let inside = cut
            .qualify_boolean_rectangle(
                &b,
                operation,
                Side::First,
                [[0.48, 0.52], [0.66, 0.70]],
                &directions,
                Default::default(),
            )
            .unwrap();
        assert_eq!(inside.piece_face(), cut.inside_face());
        assert_eq!(inside.retain(), inside_keep);
        assert!(!inside.reverse_material_normal());
        let outside = cut
            .qualify_boolean_rectangle(
                &b,
                operation,
                Side::First,
                [[0.035, 0.065]; 2],
                &directions,
                Default::default(),
            )
            .unwrap();
        assert_eq!(outside.piece_face(), cut.source_face());
        assert_eq!(outside.retain(), outside_keep);
        assert_eq!(outside.reverse_material_normal(), outside_reverse);
    }
    let verified = cut
        .qualify_boolean_rectangle(
            &b,
            Op::Union,
            Side::First,
            [[0.48, 0.52], [0.66, 0.70]],
            &directions,
            Default::default(),
        )
        .unwrap();
    verified.reverify().unwrap();
    let boundary_limits = mixed::CutMaterialLimits {
        region: mixed::CutRectangleLimits {
            winding: ss::OriginalSsWindingLimits {
                max_segments: 8,
                ..Default::default()
            },
            ..Default::default()
        },
        ..Default::default()
    };
    assert!(
        cut.qualify_boolean_rectangle(
            &b,
            Op::Union,
            Side::First,
            [[0.49, 0.51], [0.80, 0.83]],
            &directions,
            boundary_limits
        )
        .is_err()
    );
    let second_cut =
        mixed::split_closed_contour_candidate(&b, 1, &wire, 1, [0.5; 2], Default::default())
            .unwrap();
    let subtraction = second_cut
        .qualify_boolean_rectangle(
            &a,
            Op::Difference,
            Side::Second,
            [[0.48, 0.52], [0.66, 0.70]],
            &directions,
            Default::default(),
        )
        .unwrap();
    assert_eq!(subtraction.piece_face(), second_cut.inside_face());
    assert!(subtraction.retain() && subtraction.reverse_material_normal());
    subtraction.reverify().unwrap();
    assert!(!cut.material_classified() && !cut.geometry_admitted());
}

/// A mixed-root loop crossing an interior knot line of the curved support.
/// The two crossing branches are split into one carrier per original span;
/// the Jordan neighbourhood half admits it only through certified
/// cross-carrier knot joints. Full paired admission with material still needs
/// the knotted curved body itself to be a qualified closed solid, which the
/// Bezier-only shared-boundary certificates refuse today (tripwire below).
#[test]
fn loop_crossing_an_interior_knot_has_certified_jordan_neighbourhoods() {
    let a = source();
    let wire = fixture::wire_knotted();
    let joints = mixed::qualify_loop_neighborhoods(&wire, 12, Default::default()).unwrap();
    assert_eq!(joints.len(), 10);
    assert_eq!(joints.iter().filter(|j| j.knot().is_some()).count(), 2);
    for j in &joints {
        j.reverify().unwrap();
    }
    // Uncertified cases still refuse: plain single-graph joints, a starved
    // enclosure budget, and an excessive joint budget.
    assert!(wire.qualify_joints(12, Default::default()).is_err());
    let starved = ss::OriginalSsCurveLimits {
        max_refinements: 0,
        native_rectangles: 1,
        interval_operations: 1,
        world_rectangles: 1,
        ..Default::default()
    };
    assert!(mixed::qualify_loop_neighborhoods(&wire, 12, starved).is_err());
    assert!(mixed::qualify_loop_neighborhoods(&wire, 25, Default::default()).is_err());
    // The unknotted loop is unchanged: every joint stays regular.
    let plain =
        mixed::qualify_loop_neighborhoods(&fixture::wire(), 12, Default::default()).unwrap();
    assert!(plain.iter().all(|j| j.knot().is_none()));
    // The planar side splits into a finite inside piece across the knot line.
    let cut = mixed::split_closed_contour_candidate(&a, 1, &wire, 0, [0.5; 2], Default::default())
        .unwrap();
    assert_ne!(cut.inside_face(), cut.source_face());
    // Tripwire: the knotted curved body is not yet an admitted closed solid,
    // so paired admission and material on the curved side stay unproved.
    let mut b = graph::bowl();
    b.faces[1].surface = fixture::insert_half_knot_u(&b.faces[1].surface);
    b.validate().unwrap();
    assert_eq!(
        &b.faces[1].surface,
        wire.edges()[0].curve().source().second()
    );
    let mut curved_policy = policy::policy();
    curved_policy.geometry.boundary.contacts.cells_per_pair = 256;
    curved_policy
        .geometry
        .boundary
        .contacts
        .domain_cells_per_pair = 10000;
    assert!(solid::qualify(b, curved_policy).unwrap().solid().is_none());
}

/// Two cutters whose loops cross on one stock face are subdivided together.
/// The face acquires one region per exhaustive inside/outside pair, and every
/// region boundary is a chain of literal root fragments of both contours.
#[test]
fn crossing_census_loops_share_arrangement_regions_of_one_face() {
    use std::sync::Arc;

    let a = source();
    let aface = 1;
    let mut curved_policy = policy::policy();
    curved_policy.geometry.boundary.contacts.cells_per_pair = 256;
    curved_policy
        .geometry
        .boundary
        .contacts
        .domain_cells_per_pair = 10000;
    let centers = [[0.4375, 0.5], [0.5625, 0.5]];
    let cutters: Vec<_> = centers
        .iter()
        .map(|&center| {
            solid::qualify(graph::bowl_at(center), curved_policy)
                .unwrap()
                .into_solid()
                .unwrap()
        })
        .collect();
    let censuses: Vec<_> = centers
        .iter()
        .zip(&cutters)
        .map(|(&center, b)| {
            let wire = fixture::wire_axis_shifted(a.model().faces[aface].surface.clone(), center, 1.);
            assert_eq!(
                &b.model().faces[1].surface,
                wire.edges()[0].curve().source().second(),
                "shifted contour must ride the shifted cutter face"
            );
            let charts: Vec<_> =
                atlas_fixture::family(wire.edges()[0].curve().source(), &[(center, [0.3125; 2])])
                    .into_iter()
                    .map(|c| {
                        c.source()
                            .certify_quotient(c.domain(), c.free_axis(), Default::default())
                            .unwrap()
                            .into_fiber()
                            .unwrap()
                    })
                    .collect();
            let coverage = ss::cover_quotient_fiber_surfaces(&charts, Default::default())
                .unwrap()
                .into_coverage()
                .unwrap();
            let jordan = Arc::new(
                mixed::qualify_paired_interior_loop(
                    &a,
                    aface,
                    b,
                    1,
                    &wire,
                    [center; 2],
                    Default::default(),
                )
                .unwrap(),
            );
            Arc::new(
                mixed::QualifiedInteriorSsCensus::qualify_with_automatic_anchors(
                    vec![jordan],
                    coverage,
                    Default::default(),
                    4096,
                )
                .unwrap(),
            )
        })
        .collect();
    let cuts = [
        (censuses[0].as_ref(), 0, Default::default()),
        (censuses[1].as_ref(), 0, Default::default()),
    ];
    let (model, groups) =
        mixed::QualifiedInteriorSsCensus::build_multi_face_arrangement(&a, &cuts).unwrap();
    assert_eq!(
        groups.len(),
        1,
        "both censuses subdivide the shared stock face"
    );
    assert_eq!(
        groups[0].len(),
        4,
        "two crossing contours carve four regions, not a nesting chain"
    );
    assert_eq!(groups[0][0], aface, "exterior region keeps the source face");
    let t = model.topology();
    assert_eq!(t.faces.len(), a.model().faces.len() + 3);
    assert_eq!(t.shells[0].faces.len(), a.model().shells[0].faces.len() + 3);
    assert!(
        groups[0]
            .iter()
            .all(|&f| t.faces[f].surface == t.faces[aface].surface)
    );
    assert_eq!(t.faces[aface].holes.len(), 1);
    assert!(t.boundary_edges().is_empty());
    let tops: Vec<_> = cutters
        .iter()
        .map(|b| b.model().faces[1].surface.clone())
        .collect();
    let contour_of = |edge: usize| -> Option<usize> {
        let mixed::MixedEdge::Root(fragment) = &t.edges[edge].curve else {
            return None;
        };
        tops.iter()
            .position(|surface| fragment.curve().source().second() == surface)
    };
    let mut uses: std::collections::BTreeMap<usize, usize> = Default::default();
    let mut owners: std::collections::BTreeMap<usize, std::collections::BTreeSet<usize>> =
        Default::default();
    for (region, &face) in groups[0].iter().enumerate() {
        let wire = if face == aface {
            t.faces[face].holes[0]
        } else {
            t.faces[face].outer
        };
        let coedges = &t.loops[wire].coedges;
        assert!(
            coedges.len() >= 4,
            "region {region} boundary is too short to hold both contours"
        );
        let mut seen = [false; 2];
        for coedge in coedges {
            let Some(contour) = contour_of(coedge.edge) else {
                panic!("region {region} boundary lost its literal root fragment");
            };
            seen[contour] = true;
            *uses.entry(coedge.edge).or_default() += 1;
            for &vertex in &t.edges[coedge.edge].vertices {
                assert!(
                    matches!(t.vertices[vertex].point, mixed::MixedVertex::Root(_)),
                    "region {region} corner is not a literal root vertex"
                );
                owners.entry(vertex).or_default().insert(region);
            }
        }
        assert!(
            seen.iter().all(|&hit| hit),
            "region {region} ignores one crossing contour"
        );
    }
    assert!(
        uses.values().all(|&count| count == 2),
        "a crossed fragment must bound exactly two regions"
    );
    assert_eq!(
        owners.values().filter(|region_ids| region_ids.len() == 4).count(),
        2,
        "only the two certified crossings touch all four regions"
    );
}

/// A repeat contour set laid over an arrangement that already exists. The retained cut keeps
/// every literal edge, loop and vertex it had, and the new contours only subdivide the one
/// region they provably land in. A repeat contour that meets a laid boundary stays a named
/// refusal, because re-emitting the retained contour would duplicate its topology edges.
#[test]
fn repeat_contours_subdivide_one_retained_arrangement_region() {
    use std::sync::Arc;

    let a = source();
    let aface = 1;
    let mut curved_policy = policy::policy();
    curved_policy.geometry.boundary.contacts.cells_per_pair = 256;
    curved_policy
        .geometry
        .boundary
        .contacts
        .domain_cells_per_pair = 10000;
    let census = |center: [f64; 2], scale: f64| -> Arc<mixed::QualifiedInteriorSsCensus> {
        let body = solid::qualify(graph::bowl_at_scale(center, scale), curved_policy)
            .unwrap()
            .into_solid()
            .unwrap();
        let wire =
            fixture::wire_axis_shifted(a.model().faces[aface].surface.clone(), center, scale);
        assert_eq!(
            &body.model().faces[1].surface,
            wire.edges()[0].curve().source().second(),
            "scaled contour must ride the scaled cutter face"
        );
        let charts: Vec<_> = atlas_fixture::family(
            wire.edges()[0].curve().source(),
            &[(center, [0.3125 * scale; 2])],
        )
        .into_iter()
        .map(|c| {
            c.source()
                .certify_quotient(c.domain(), c.free_axis(), Default::default())
                .unwrap()
                .into_fiber()
                .unwrap()
        })
        .collect();
        let cover = ss::cover_quotient_fiber_surfaces(
            &charts,
            ss::CoverageLimits {
                max_depth: 48,
                ..Default::default()
            },
        )
        .unwrap();
        let detail = cover.report().clone();
        let coverage = cover.into_coverage().unwrap_or_else(|| {
            panic!(
                "repeat overlay census at {center:?} scale {scale}: {detail:?}"
            )
        });
        let jordan = Arc::new(
            mixed::qualify_paired_interior_loop(
                &a,
                aface,
                &body,
                1,
                &wire,
                [center; 2],
                Default::default(),
            )
            .unwrap(),
        );
        Arc::new(
            mixed::QualifiedInteriorSsCensus::qualify_with_automatic_anchors(
                vec![jordan],
                coverage,
                Default::default(),
                4096,
            )
            .unwrap(),
        )
    };
    let held = census([0.5, 0.5], 1.);
    let previous = held.build_face_arrangement(0, Default::default()).unwrap();
    let overlay = |cuts: &[(
        &mixed::QualifiedInteriorSsCensus,
        usize,
        mixed::CensusArrangementLimits,
    )]| mixed::QualifiedInteriorSsCensus::overlay_face_arrangement(&previous, cuts);
    fn kept<T: std::fmt::Debug>(after: &[T], before: &[T]) -> bool {
        after.len() == before.len()
            && after
                .iter()
                .zip(before)
                .all(|(x, y)| format!("{x:?}") == format!("{y:?}"))
    }
    assert!(!previous.crossed_regions());
    assert_eq!(previous.parents(), &[None], "one contour owns one nesting slot");
    assert_eq!(previous.region_faces().len(), 2);
    let outer = previous.region_faces()[0];
    let inner_region = previous.region_faces()[1];
    assert_eq!(outer, aface);
    let before = previous.model().topology().clone();
    assert_eq!(previous.face_for_signature(&[true]).unwrap(), inner_region);
    // A repeat contour that meets the retained boundary cannot be laid jointly with it.
    let error = overlay(&[(&census([0.625, 0.5], 1.), 0, Default::default())])
        .expect_err("a repeat contour crossing a retained region boundary must stay refused");
    assert!(
        error
            .message
            .contains("Repeat contour crosses an existing region boundary"),
        "unexpected refusal: {error:?}"
    );
    let refused = previous.model().topology();
    assert!(
        kept(&refused.edges, &before.edges)
            && kept(&refused.loops, &before.loops)
            && kept(&refused.vertices, &before.vertices)
            && kept(&refused.faces, &before.faces)
            && kept(&refused.shells, &before.shells),
        "a refused repeat overlay touched the retained model"
    );
    // One contour nested wholly inside a region subdivides that region and nothing else.
    let nested = census([0.5, 0.5], 0.5);
    let (model, faces) = overlay(&[(&nested, 0, Default::default())]).unwrap();
    let t = model.topology();
    assert_eq!(faces, vec![inner_region, before.faces.len()]);
    assert_eq!(t.loops.len(), before.loops.len() + 2);
    assert!(
        kept(&t.edges[..before.edges.len()], &before.edges),
        "a repeat overlay rewrote a retained edge"
    );
    assert!(
        kept(&t.loops[..before.loops.len()], &before.loops),
        "a repeat overlay rewrote a retained loop"
    );
    assert!(
        kept(&t.vertices[..before.vertices.len()], &before.vertices),
        "a repeat overlay rewrote a retained vertex"
    );
    assert_eq!(t.faces[outer].holes, before.faces[outer].holes);
    assert_eq!(t.faces[inner_region].outer, before.faces[inner_region].outer);
    assert_eq!(t.faces[inner_region].holes.len(), 1);
    assert_eq!(
        t.shells[0].faces.len(),
        before.shells[0].faces.len() + 1,
        "the new region face joins the owner shell once"
    );
    assert!(t.boundary_edges().is_empty());
    // Two mutually crossing repeat contours carve arrangement cells inside the retained
    // region while the retained contour keeps its own literal loop.
    let first = census([0.468_75, 0.5], 0.5);
    let second = census([0.531_25, 0.5], 0.5);
    let (crossed, cells) = overlay(&[(&first, 0, Default::default()), (&second, 0, Default::default())])
        .unwrap();
    let u = crossed.topology();
    assert_eq!(cells.len(), 4, "a crossing repeat pair carves four cells");
    assert_eq!(cells[0], inner_region);
    assert_eq!(u.faces.len(), before.faces.len() + 3);
    assert!(
        kept(&u.edges[..before.edges.len()], &before.edges),
        "a crossed repeat overlay rewrote a retained edge"
    );
    assert!(
        kept(&u.vertices[..before.vertices.len()], &before.vertices),
        "a crossed repeat overlay rewrote a retained vertex"
    );
    assert_eq!(u.faces[outer].holes, before.faces[outer].holes);
    assert_eq!(u.faces[inner_region].outer, before.faces[inner_region].outer);
    assert!(u.boundary_edges().is_empty());
    let fresh: Vec<_> = [0.468_75, 0.531_25]
        .iter()
        .map(|&x| {
            fixture::paraboloid_at(&a.model().faces[aface].surface, [x, 0.5], 0.5)
        })
        .collect();
    let mut uses: std::collections::BTreeMap<usize, usize> = Default::default();
    for (cell, &face) in cells.iter().enumerate() {
        let wire = if face == inner_region {
            u.faces[face].holes[0]
        } else {
            u.faces[face].outer
        };
        let coedges = &u.loops[wire].coedges;
        let mut seen = [false; 2];
        for coedge in coedges {
            assert!(
                coedge.edge >= before.edges.len(),
                "a repeat cell boundary reused a retained topology edge"
            );
            let mixed::MixedEdge::Root(fragment) = &u.edges[coedge.edge].curve else {
                panic!("repeat cell boundary lost its literal root fragment");
            };
            let at = fresh
                .iter()
                .position(|surface| fragment.curve().source().second() == surface)
                .expect("a repeat cell boundary holds a foreign contour");
            seen[at] = true;
            *uses.entry(coedge.edge).or_default() += 1;
        }
        assert!(
            seen.iter().all(|&hit| hit),
            "repeat cell {cell} ignores one crossing contour"
        );
    }
    assert!(
        uses.values().all(|&count| count == 2),
        "a crossed repeat fragment must bound exactly two cells"
    );
    assert_eq!(
        u.edges.len(),
        before.edges.len() + uses.len(),
        "a repeat fragment edge is not carried by any cell boundary"
    );
}
