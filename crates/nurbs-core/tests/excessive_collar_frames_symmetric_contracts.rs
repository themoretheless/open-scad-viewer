//! Excessively redundant contracts for signed-frame collar G2 proofs and
//! strong-metric monotonicity on quadratic rational charts.

use nurbs_core::analysis::surface_boundary::Decision;
use nurbs_core::analysis::surface_collar::{
    CollarBudget, construct, inspect_g2_cross_frame, inspect_g2_opposite_cross,
};
use nurbs_core::analysis::surface_linear_monotonicity::inspect_strong_metric;
use nurbs_core::curve::Curve;
use nurbs_core::surface::Surface;

fn plane() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 1., 0.]],
            vec![vec![1., 0., 0.], vec![1., 1., 0.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn pcurve() -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0.3, 0.2], vec![0.3, 0.8]],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn paraboloid() -> Surface {
    let x = [0., 0.5, 1.];
    let z = [0., 0., 1.];
    let control_points = (0..3)
        .map(|i| {
            (0..3)
                .map(|j| vec![x[i], x[j], 0.25 * (z[i] + z[j])])
                .collect()
        })
        .collect();
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points,
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn signed_frame_collar_g2_proofs_are_typed() {
    let source = plane();
    let pcurve = pcurve();
    let report = construct(&source, &pcurve, [0.5, 0.], 1e-9, 100_000).unwrap();
    let budget = CollarBudget {
        tolerances: [1e-6; 3],
        max_cells: 10_000,
        max_work: 1_000_000,
    };
    // Cross-frame comparison at gain 2.
    let cross =
        inspect_g2_cross_frame(&source, &pcurve, [0.5, 0.], &report.surface, 2., budget).unwrap();
    assert!(matches!(
        cross.decision,
        Decision::WithinTolerance | Decision::CorrespondenceExceedsTolerance | Decision::Unresolved
    ));
    assert!(cross.cells > 0 || cross.coefficient_work > 0);
    // Opposite-frame comparison at gain -1.
    let opposite =
        inspect_g2_opposite_cross(&source, &pcurve, [0.5, 0.], &report.surface, budget).unwrap();
    assert!(matches!(
        opposite.decision,
        Decision::WithinTolerance | Decision::CorrespondenceExceedsTolerance | Decision::Unresolved
    ));
    // Invalid tolerances are typed errors.
    let invalid = CollarBudget {
        tolerances: [-1.; 3],
        max_cells: 10_000,
        max_work: 1_000_000,
    };
    assert!(
        inspect_g2_opposite_cross(&source, &pcurve, [0.5, 0.], &report.surface, invalid).is_err()
    );
}

#[test]
fn strong_metric_on_quadratic_charts_is_bounded() {
    let surface = paraboloid();
    let projection = [[1i8, 0, 0], [0, 1, 0]];
    let report = inspect_strong_metric(&surface, projection, [1., 1.], 10_000).unwrap();
    assert!(report.cells > 0);
    if !report.certified {
        assert!(report.reason.is_some());
    }
    if let Some(parameterization) = &report.profile_parameterization {
        assert!(parameterization.weights.iter().all(|w| w.is_finite()));
        assert!(parameterization.derivative_lower.is_finite());
    }
    // A rational variant keeps the same typed contract.
    let mut rational = paraboloid();
    rational.weights[1][1] = 2.;
    if rational.validate().is_ok() {
        let report = inspect_strong_metric(&rational, projection, [1., 2.], 10_000).unwrap();
        assert!(report.cells > 0);
    }
}
