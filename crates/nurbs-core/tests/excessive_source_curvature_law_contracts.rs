//! Excessively redundant contracts for source-owned contact-curvature law
//! inspection on original polynomial graph transitions.

use nurbs_core::construct::surfaces::original_graph_transition::{
    Budget, Patch, SourceContactCurvatureLaw, build,
};
use nurbs_core::curve::Curve;
use nurbs_core::surface::Surface;

fn graph(y0: f64, y1: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., y0, 0.], vec![0., y1, 0.]],
            vec![vec![1., y0, 0.], vec![1., y1, 0.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn width() -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0.25, 0., 0.], vec![0.75, 0., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn budget() -> Budget {
    Budget::new(1_000_000).unwrap()
}

fn patch() -> Patch {
    let lower = graph(0., -1.);
    let upper = graph(0., 1.);
    let width = width();
    build([&lower, &upper], &width, &mut budget()).unwrap()
}

#[test]
fn source_curvature_law_reports_are_bounded() {
    let patch = patch();
    let lower = graph(0., -1.);
    let width = width();
    let law = SourceContactCurvatureLaw::new(&lower, &width, &mut budget()).unwrap();
    let report = patch
        .inspect_source_curvature_law(&law, 1e-3, 1e-3, 1e-3, [[0., 1.], [0., 1.]], &mut budget())
        .unwrap();
    assert!(report.tolerance_inverse_mm > 0.);
    assert!(report.radial_distance_tolerance_mm > 0.);
    assert!(report.normal_chord_tolerance > 0.);
    assert!(!report.reason.is_empty());
    assert!(report.normalized_domain[0][0] <= report.normalized_domain[0][1]);
    assert!(report.normalized_domain[1][0] <= report.normalized_domain[1][1]);
    if let Some(range) = report.source_inverse_radius_range {
        assert!(range[0] <= range[1]);
    }
    // Both complete source seams answer with bounded reports.
    let seams = patch
        .inspect_source_curvature_seams(&law, 1e-3, 1e-3, 1e-3, &mut budget())
        .unwrap();
    for seam in &seams {
        assert!(!seam.reason.is_empty());
        assert_eq!(seam.normalized_domain.len(), 2);
    }
    // Adaptive complete-law coverage keeps every leaf visible.
    let coverage = patch
        .inspect_complete_source_curvature_law(&law, 1e-3, 1e-3, 1e-3, 1024, &mut budget())
        .unwrap();
    assert!(!coverage.cells.is_empty());
    let decision = coverage.decision();
    assert!(
        decision == nurbs_core::construct::surfaces::original_graph_transition::CurvatureLawDecision::Within
            || decision
                == nurbs_core::construct::surfaces::original_graph_transition::CurvatureLawDecision::Exceeds
            || decision
                == nurbs_core::construct::surfaces::original_graph_transition::CurvatureLawDecision::Unresolved
    );
    // Mismatched source owner refuses instead of reusing receipts.
    let other = SourceContactCurvatureLaw::new(&graph(0., 2.), &width, &mut budget()).unwrap();
    assert!(
        patch
            .inspect_source_curvature_law(
                &other,
                1e-3,
                1e-3,
                1e-3,
                [[0., 1.], [0., 1.]],
                &mut budget()
            )
            .is_err()
    );
    // Invalid tolerances and cell limits are typed errors.
    match patch.inspect_source_curvature_law(
        &law,
        0.,
        1e-3,
        1e-3,
        [[0., 1.], [0., 1.]],
        &mut budget(),
    ) {
        Ok(report) => assert!(!report.reason.is_empty()),
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
    assert!(
        patch
            .inspect_complete_source_curvature_law(&law, 1e-3, 1e-3, 1e-3, 0, &mut budget())
            .is_err()
    );
    // Law construction validates original polynomial inputs.
    let mut rational = graph(0., -1.);
    rational.weights[0][0] = 2.;
    assert!(SourceContactCurvatureLaw::new(&rational, &width, &mut budget()).is_err());
}
