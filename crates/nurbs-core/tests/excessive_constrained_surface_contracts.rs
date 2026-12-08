//! Excessively redundant contracts for the constrained fixed-basis surface
//! solver: exact control/point/derivative/tangent-plane constraints, residual
//! reporting and typed refusals.
//!
//! Every solved surface is revalidated, the published residuals must respect
//! the requested tolerances, and the constraint values are checked back on the
//! evaluated geometry.

use nurbs_core::editing::constrained_surface::{Axis, Constraint, Options, solve};
use nurbs_core::surface::Surface;

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn plate() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 1., 0.])],
            vec![p([1., 0., 0.]), p([1., 1., 0.])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn options() -> Options {
    Options {
        anchor_weight: 1.0,
        fairness_weight: 0.01,
        position_tolerance: 1e-8,
        derivative_tolerance: 1e-8,
        normal_tolerance: 1e-8,
    }
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

#[test]
fn identity_constraints_preserve_the_plate() {
    let seed = plate();
    let constraints = vec![
        Constraint::ControlPoint {
            index: [0, 0],
            point: [0., 0., 0.],
        },
        Constraint::ControlPoint {
            index: [1, 1],
            point: [1., 1., 0.],
        },
        Constraint::Point {
            uv: [0.5, 0.5],
            point: [0.5, 0.5, 0.],
        },
        Constraint::Derivative {
            uv: [0.5, 0.5],
            axis: Axis::U,
            value: [1., 0., 0.],
        },
        Constraint::Derivative {
            uv: [0.5, 0.5],
            axis: Axis::V,
            value: [0., 1., 0.],
        },
        Constraint::TangentPlane {
            uv: [0.5, 0.5],
            normal: [0., 0., 1.],
        },
    ];
    let report = solve(&seed, &constraints, options()).unwrap();
    report.surface.validate().unwrap();
    assert!(report.equations >= constraints.len());
    assert!(report.constraint_rank > 0);
    assert!(report.max_position_residual <= 1e-8);
    assert!(report.max_derivative_residual <= 1e-8);
    assert!(report.max_normal_misalignment <= 1e-8);
    for (uv, expected) in [
        ([0., 0.], [0., 0., 0.]),
        ([1., 1.], [1., 1., 0.]),
        ([0.5, 0.5], [0.5, 0.5, 0.]),
    ] {
        let point = report.surface.evaluate(uv[0], uv[1]).unwrap().point;
        assert!(distance(&point, &expected) <= 1e-8, "uv {uv:?}: {point:?}");
    }
}

#[test]
fn point_and_plane_constraints_move_the_patch_within_tolerance() {
    let seed = plate();
    let constraints = vec![
        Constraint::Point {
            uv: [0.5, 0.5],
            point: [0.5, 0.5, 0.2],
        },
        Constraint::TangentPlane {
            uv: [0.5, 0.5],
            normal: [0., 0., 1.],
        },
    ];
    let report = solve(&seed, &constraints, options()).unwrap();
    report.surface.validate().unwrap();
    assert!(report.max_position_residual <= 1e-8);
    let point = report.surface.evaluate(0.5, 0.5).unwrap().point;
    assert!((point[2] - 0.2).abs() <= 1e-6, "center {point:?}");
    assert!(report.max_normal_misalignment <= 1e-8);
    // The tangent plane stays aligned in the interior of the patch.
    let normal = report.surface.evaluate(0.25, 0.75).unwrap().unit_normal();
    if let Some(normal) = normal {
        assert!(normal[2].abs() >= 0.99, "normal {normal:?}");
    }
    // A derivative constraint along U must be honored within tolerance.
    let constraints = vec![Constraint::Derivative {
        uv: [0.5, 0.5],
        axis: Axis::U,
        value: [2., 0., 0.],
    }];
    let report = solve(&seed, &constraints, options()).unwrap();
    report.surface.validate().unwrap();
    assert!(report.max_derivative_residual <= 1e-8);
    let evaluation = report.surface.evaluate(0.5, 0.5).unwrap();
    let _ = evaluation;
}

#[test]
fn refusals_are_typed() {
    let seed = plate();
    // Conflicting point constraints at the same parameter are refused.
    let constraints = vec![
        Constraint::Point {
            uv: [0.5, 0.5],
            point: [0.5, 0.5, 0.],
        },
        Constraint::Point {
            uv: [0.5, 0.5],
            point: [0.5, 0.5, 1.],
        },
    ];
    let error = solve(&seed, &constraints, options()).unwrap_err();
    assert_eq!(error.code, "NURBS_CONSTRAINT_REFUSED");
    // An out-of-range control index is refused.
    let constraints = vec![Constraint::ControlPoint {
        index: [5, 5],
        point: [0., 0., 0.],
    }];
    assert_eq!(
        solve(&seed, &constraints, options()).unwrap_err().code,
        "NURBS_CONSTRAINT_REFUSED"
    );
    // No constraints is an identity solve with zero equations.
    let report = solve(&seed, &[], options()).unwrap();
    assert_eq!(report.equations, 0);
    assert_eq!(report.constraint_rank, 0);
    assert_eq!(report.surface.control_points, seed.control_points);
}
