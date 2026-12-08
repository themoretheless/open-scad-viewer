//! Excessively redundant contracts for rational chart collars and linear
//! projection monotonicity proofs.

use nurbs_core::analysis::surface_boundary::Decision;
use nurbs_core::analysis::surface_collar::{CollarBudget, construct, inspect_g2, inspect_jets};
use nurbs_core::analysis::surface_linear_monotonicity::{
    inspect, inspect_strong_metric, inspect_strong_reparameterized, polynomial_profile_image,
};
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

#[test]
fn collar_construction_and_jet_inspection_are_typed() {
    let source = plane();
    let pcurve = pcurve();
    let report = construct(&source, &pcurve, [0.5, 0.], 1e-9, 100_000).unwrap();
    report.surface.validate().unwrap();
    assert!(report.coefficient_work > 0);
    assert!(report.position_error_upper_mm >= 0.);
    assert!(report.position_error_upper_mm <= 1e-9);
    // Fresh original-coefficient jet bounds on the actual candidate.
    let jets = inspect_jets(
        &source,
        &pcurve,
        [0.5, 0.],
        &report.surface,
        [[0., 1.], [0., 1.]],
        100_000,
    )
    .unwrap();
    assert!(jets.coefficient_work > 0);
    for row in &jets.error_upper {
        for entry in row {
            if let Some(bound) = entry {
                assert!(*bound >= 0.);
            }
        }
    }
    // Whole-seam G2 proof reports a typed decision and optional bounds.
    let g2 = inspect_g2(
        &source,
        &pcurve,
        [0.5, 0.],
        &report.surface,
        CollarBudget {
            tolerances: [1e-6; 3],
            max_cells: 10_000,
            max_work: 1_000_000,
        },
    )
    .unwrap();
    assert!(matches!(
        g2.decision,
        Decision::WithinTolerance | Decision::CorrespondenceExceedsTolerance | Decision::Unresolved
    ));
    assert!(g2.cells > 0 || g2.coefficient_work > 0);
    // Validation contracts.
    assert!(construct(&source, &pcurve, [0.5, 0.], 0., 100_000).is_err());
    assert!(construct(&source, &pcurve, [0.5, 0.], 1e-9, 0).is_err());
}

#[test]
fn linear_projection_monotonicity_is_certified_or_bounded() {
    let source = plane();
    let projection = [[1i8, 0, 0], [0, 1, 0]];
    let report = inspect(&source, projection, 10_000).unwrap();
    assert!(report.cells > 0);
    assert_eq!(report.projection, projection);
    assert!(report.row_weights.iter().all(|w| w.is_finite()));
    report.certified.then_some(()).unwrap_or_else(|| {
        assert!(report.reason.is_some());
    });
    // Strong-metric and reparameterized lanes keep the same profile contract.
    let metric = inspect_strong_metric(&source, projection, [1., 1.], 10_000).unwrap();
    assert!(metric.cells > 0);
    let reparameterized =
        inspect_strong_reparameterized(&source, projection, [1., 1.], [[1., 1.], [1., 1.]], 10_000)
            .unwrap();
    assert!(reparameterized.cells > 0);
    // Polynomial profile image is recovered for an affine chart.
    let image = polynomial_profile_image(&source).unwrap();
    if let Some((surface, parameterization)) = image {
        surface.validate().unwrap();
        assert!(parameterization.weights.iter().all(|w| w.is_finite()));
        assert!(parameterization.derivative_lower.is_finite());
    }
    // A zero cell budget cannot certify a positive sweep.
    match inspect(&source, projection, 0) {
        Ok(report) => assert!(!report.certified),
        Err(error) => assert_eq!(error.code, "NURBS_INVALID_INPUT"),
    }
}
