use brep_core::{boundary_agreement, circular_blend};

#[test]
fn complete_boundary_agreement_and_sub_tolerance_perturbation() {
    let mut model = circular_blend::partial_annular_variable_arc(
        20.,
        5.,
        6.,
        [0.5, 1.25],
        [0.3, 0.7, 0.4],
        1e-7,
    )
    .unwrap();
    let original = boundary_agreement::verify_exact(&model, 1_000_000).unwrap();
    assert_eq!(original.uses.len(), 124);
    assert!(original.all_equal && original.all_joins_exact);

    // Keep the planar XY controls identical to the trim while changing Z.
    model.edges[5].curve.control_points[1][2] += 1e-9;
    let changed = boundary_agreement::verify_exact(&model, 1_000_000).unwrap();
    assert!(!changed.all_equal);
    assert!(changed.uses.iter().any(|u| {
        u.edge == 5
            && u.decision
                .as_ref()
                .is_some_and(|d| d.outcome == cad_predicates::BezierIdentity::Different)
    }));
}

#[test]
fn quintic_internal_seams_pass_on_the_sewn_body() {
    use brep_core::sweep_smoothness::geometric::{Tolerances, inspect_edges_with_exact};

    for sign in [-1., 1.] {
        for radii in [[0.5, 1.25], [1.25, 0.5]] {
            let body = circular_blend::partial_annular_quintic_arc(
                20., 5., 6., radii, [0.3 * sign, 0.7 * sign, 0.4 * sign], 1e-7,
            ).unwrap();
            assert_eq!(body.validate().unwrap().boundary_edge_count, 0);
            for (first, second) in [(0, 5), (5, 10)] {
                let left = &body.loops[body.faces[first].outer].coedges;
                let right = &body.loops[body.faces[second].outer].coedges;
                let shared: Vec<_> = left.iter().filter(|a| right.iter().any(|b| a.edge == b.edge))
                    .map(|a| a.edge).collect();
                assert_eq!(shared.len(), 1);
                let report = inspect_edges_with_exact(&body, &shared, Tolerances {
                    position: 1e-7, normal: 1e-7, curvature: 1e-6,
                }, 50_000, 500_000).unwrap();
                assert!(report.complete && report.within_tolerance, "{:?}", report.seams[0].inspection);
            }
        }
    }
}

#[test]
fn common_section_and_tangent_do_not_hide_a_curvature_break() {
    use brep_core::sweep_smoothness::geometric::{Tolerances, inspect_edges_with_exact};
    let limits = Tolerances { position: 1e-7, normal: 1e-7, curvature: 1e-6 };
    let sweeps = [0.3, 0.7, 0.4];
    let old = circular_blend::partial_annular_variable_arc(20., 5., 6., [0.5, 1.25], sweeps, 1e-7).unwrap();
    let mut edited = circular_blend::partial_annular_quintic_arc(20., 5., 6., [0.5, 1.25], sweeps, 1e-7).unwrap();
    // Changing only an interior pole in row two preserves the common section,
    // both boundary rails, and the transverse first derivative at u=0.
    edited.0.faces[5].surface.control_points[2][1][2] += 0.01;
    for model in [&old, &edited] {
        let r = inspect_edges_with_exact(model, &[1], limits, 50_000, 500_000).unwrap();
        assert_eq!(r.seams[0].inspection.as_ref().unwrap().decision,
                   nurbs_core::surface_join::Decision::CorrespondenceExceedsTolerance);
    }
}
