#[path = "../examples/support/compatible_contact_fixture.rs"]
mod fixture;
use brep_core::{face_cut, region_replacement as r};
#[test]
fn curved_nurbs_contact_body_is_g2_curvature_bounded_and_globally_embedded() {
    qualify_contact_body(false);
}

#[test]
fn curved_active_contact_body_keeps_original_root_intervals_after_sewing() {
    qualify_contact_body(true);
}

fn qualify_contact_body(active: bool) {
    let (mut source, request, skin, contacts) = fixture::fixture();
    if active {
        let old = &source.edges[request.edge].curve;
        assert_eq!(old.domain(), [-1., 3.]);
        let q = |t: f64| 7. / 64. - 0.875 * t + 1.75 * t * t;
        let [a, b] = [-0.5, 1.5];
        let curve = nurbs_core::curve::Curve {
            degree: 2,
            knots: vec![-3., -3., -3., 5., 5., 5.],
            control_points: vec![
                vec![-3., 0., q(a)],
                vec![1., 0., q(a) + (b - a) * (-0.875 + 3.5 * a) * 0.5],
                vec![5., 0., q(b)],
            ],
            weights: vec![1.; 3],
            periodic: false,
        };
        for t in [-1., 0., 1., 2., 3.] {
            let actual = curve.evaluate(t).unwrap().point;
            let expected = old.evaluate(t).unwrap().point;
            assert!(actual.iter().zip(expected).all(|(a,b)| (a-b).abs() < 1e-12));
        }
        source.edges[request.edge].curve = curve;
        for use_ in source.loops.iter_mut().flat_map(|wire| &mut wire.coedges)
            .filter(|c| c.edge == request.edge)
        {
            let end = |t: f64| use_.pcurve.control_points[0].iter().zip(&use_.pcurve.control_points[1])
                .map(|(a, b)| a + t * (b - a)).collect();
            let pc = nurbs_core::curve::Curve::from_polyline(vec![end(1.5), end(-0.5)]).unwrap();
            *use_ = brep_core::Coedge::new(use_.edge, use_.reversed, pc)
                .with_edge_interval(brep_topology::CoedgeTrim {
                    curve_parameter: [-1., 3.],
                    pcurve_parameter: [0.75, 0.25],
                    periodic_lift: [[0; 2]; 2],
                }).unwrap();
        }
        source.rebuild_topology_ids();
    }
    let before = source.clone();
    let ridge = &source.edges[request.edge].curve;
    let mid = ridge.evaluate(1.).unwrap().point;
    let chord = (ridge.control_points[0][2] + ridge.control_points.last().unwrap()[2]) * 0.5;
    assert!(
        (mid[2] - chord).abs() > 0.1,
        "Selected source edge must really be curved"
    );
    let plan_retention = || face_cut::plan_straight_contact_retention(
        brep_core::edge_partition::contact_interval::EdgeContacts {
            source: &source,
            shell: 0,
            request,
            skin: &skin,
            contacts: [&contacts[0], &contacts[1]],
        },
        "qualified-compatible-nurbs-contact",
        1e-8,
        Default::default(),
        [&[[1.,0.75]], &[[1.,0.75]]],
    )
    .unwrap();
    let limits = r::EmbeddedPatchLimits {
        construction: Default::default(),
        linear_cells: 100000,
        global: brep_core::boundary_embedding::Limits {
            exact_work: 1000000,
            trim_pairs: 10000,
            trim_cells: 100000,
            trim_domain_cells: 1000000,
            spans: 10000,
            contacts: brep_core::face_contacts::Limits {
                pairs: 10000,
                cells: 1000000,
                domain_cells: 1000000,
                cells_per_pair: 1000,
                domain_cells_per_pair: 10000,
            },
        },
    };
    if active {
        let rejected = r::sew_radius_qualified_contact_g2_patch_set(
            plan_retention(),
            "compatible-nurbs-global-body",
            1e-8,
            limits,
            r::ContactRadiusLimits {
                sides: [1., -1.],
                tolerance_mm: 1e-7,
                max_cells: 100_000,
                max_exact: 1_000_000,
            },
            |p| Ok(fixture::patch(p, &skin)),
        );
        match rejected {
            Err(r::ContactPatchFailure::RadiusUnproven(report)) => {
                assert_eq!(report.decision, brep_core::fillet_radius::Decision::ExceedsTolerance);
                assert!(report.violation_witness.is_some_and(|w| w[1] > 1e-7));
            }
            Err(other) => panic!("Expected radius rejection, got {other:?}"),
            Ok(_) => panic!("An incompatible requested radius admitted a solid"),
        }
    }
    let body = r::sew_contact_g2_patch_set(
        plan_retention(),
        "compatible-nurbs-global-body",
        1e-8,
        limits,
        |p| Ok(fixture::patch(p, &skin)),
    )
    .unwrap();
    assert!(body.qualified_contact_radius().is_none());
    let saved_contacts = body.contact_edges();
    assert_ne!(saved_contacts[0], saved_contacts[1]);
    let plan = body.retention();
    let source_fragments = plan.roots().partition().edges();
    let saved_roots = body.root_vertices();
    assert_eq!(
        saved_roots.map(|vertex| body.model().1.vertices[vertex]),
        plan.roots().endpoint_identities()
    );
    for (side, saved) in body.retained_root_edges().into_iter().enumerate() {
        let original = source_fragments[2 * side];
        assert_eq!(body.model().edges[saved].vertices[1 - side], saved_roots[side]);
        assert_eq!(body.model().edges[saved].curve, plan.plan().model.edges[original].curve);
        assert_eq!(body.model().1.edges[saved], plan.plan().model.1.edges[original]);
    }
    if active {
        let windows = body.model().0.edge_intervals().unwrap();
        let [a, b] = body.retained_root_edges();
        assert_eq!([windows[a], windows[b]], [Some([-1., 0.]), Some([2., 3.])]);
    }
    for side in 0..2 {
        assert_eq!(body.model().edges[saved_contacts[side]].curve, contacts[side].curve);
    }
    // A valid closed G2 smoothing is not automatically a prescribed R1 fillet.
    let radius = body.inspect_requested_radius([1., -1.], 1e-7, 100_000, 1_000_000).unwrap();
    assert_eq!(radius.prescribed_radius_range_mm, Some([request.radius_mm; 2]));
    eprintln!("saved_contact_radius decision={:?} reason={} witness={:?}",
        radius.decision, radius.reason, radius.violation_witness);
    assert_eq!(radius.decision, brep_core::fillet_radius::Decision::ExceedsTolerance);
    assert!(radius.violation_witness.is_some_and(|w| w[1] > 1e-7));
    assert_eq!(source, before);
    assert_eq!(body.model().faces.len(), 8);
    assert_eq!(body.patch_faces().len(), 1);
    if active {
        let centers = [r::ContactSkinCenter {
            face: body.patch_faces()[0],
            center: [[0.; 4]; 3],
        }];
        let tolerance = body.model().tolerance_mm;
        let skin = body.inspect_requested_skin_radius(&centers, tolerance, 2_000_000).unwrap();
        assert!(!skin.within_tolerance);
        assert!(skin.radial_error_upper_mm.is_some_and(|bound| bound > tolerance));
        let exhausted = body.inspect_requested_skin_radius(&centers, tolerance, 1).unwrap();
        assert!(!exhausted.within_tolerance);
        assert_eq!(exhausted.radial_error_upper_mm, None);
        assert!(body.inspect_requested_skin_radius(&[], tolerance, 2_000_000).is_err());
    }
    assert!(body.seams().complete && body.seams().within_tolerance);
    assert_eq!(body.seams().seams.len(), 6);
    assert!(body.fields().iter().all(|f| {
        f.absolute_curvature_upper
            .is_some_and(|k| k.is_finite() && k <= 10.)
    }));
    assert!(body.global().proven && body.global().intersections.absence_proven);
    assert!(body.global().agreement.all_equal && body.global().trim.all_valid);
    assert!(body.global().intersections.pairs.all_pairs_classified);
    assert_eq!(body.global().intersections.pairs.total_pairs, 28);
    let networks = body
        .global()
        .intersections
        .pairs
        .pairs
        .iter()
        .filter_map(|p| match &p.boundary {
            Some(brep_core::face_contacts::SharedBoundary::ProjectedTrimNetwork(c)) => {
                assert!(c.edges.len() >= 2);
                assert!(c.cells > 0 && c.cells <= p.source_chart_cells);
                assert!(p.source_chart_cells + p.boundary_cells + p.hull_cells <= 1000);
                Some(c)
            }
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(!networks.is_empty());
    let new = body.model().faces[body.patch_faces()[0]]
        .surface
        .evaluate(1., 0.5)
        .unwrap()
        .point;
    assert!((mid[2] - new[2] - 0.00010013580322265625).abs() < 1e-12);
    eprintln!(
        "qualified_nurbs_contact faces={} pairs={} networks={} max_curvature={:?}",
        body.model().faces.len(),
        body.global().intersections.pairs.total_pairs,
        networks.len(),
        body.fields()
            .iter()
            .filter_map(|f| f.absolute_curvature_upper)
            .reduce(f64::max)
    );
}
