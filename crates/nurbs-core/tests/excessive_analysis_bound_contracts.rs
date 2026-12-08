//! Excessively redundant contracts for the cheap public analysis bounds:
//! surface parameter Lipschitz bounds, strict coordinate flow, curve coordinate
//! clocks, planar face perimeter and fixed linear-projection injectivity.
//!
//! Each bound is checked against its closed-form affine value (unit derivative
//! norms, unit square perimeter, identity projection), and every refusal is
//! checked to be a typed error or an explicit unresolved report — never a
//! silent claim.

use nurbs_core::analysis::curve_coordinate_clock;
use nurbs_core::analysis::planar_face_perimeter::bound_projected_face_perimeter;
use nurbs_core::analysis::planar_trim_projection::{
    PlanarTrimOutcome, project_coplanar_trim_loops,
};
use nurbs_core::analysis::surface_coordinate_flow;
use nurbs_core::analysis::surface_linear_monotonicity;
use nurbs_core::analysis::surface_parameter_bounds;
use nurbs_core::core::curve::Curve;
use nurbs_core::surface::{Axis, Surface};

const WORK: u64 = 1_000_000;

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn line2(a: [f64; 2], b: [f64; 2]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![a.to_vec(), b.to_vec()],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn square_loop() -> Vec<Curve> {
    vec![
        line2([0., 0.], [1., 0.]),
        line2([1., 0.], [1., 1.]),
        line2([1., 1.], [0., 1.]),
        line2([0., 1.], [0., 0.]),
    ]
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

fn slope() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 1., 0.])],
            vec![p([1., 0., 1.]), p([1., 1., 1.])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn surface_parameter_bounds_cover_affine_charts() {
    // Closed-form coordinatewise derivative norms: plate (1,1); slope patch
    // has |S_u| = sqrt(2) and |S_v| = 1.
    for (surface, expected) in [(plate(), [1., 1.]), (slope(), [2_f64.sqrt(), 1.])] {
        let report = surface_parameter_bounds::inspect(&surface, 10).unwrap();
        assert_eq!(report.rectangles, 1);
        for (bound, expected) in report.derivative_norm_upper_bounds.iter().zip(expected) {
            assert!(
                bound.is_finite() && *bound >= expected - 1e-9,
                "bound {bound}"
            );
            assert!(*bound <= expected + 1e-9, "affine chart bound {bound}");
        }
    }
    // A multi-span surface needs more than one rectangle.
    let multi = plate()
        .edit_axis(Axis::U, |curve| curve.insert(0.5, 1))
        .unwrap();
    multi.validate().unwrap();
    assert!(surface_parameter_bounds::inspect(&multi, 1).is_err());
    assert!(surface_parameter_bounds::inspect(&multi, 10).is_ok());
    // Invalid budgets and surfaces are refused.
    assert!(surface_parameter_bounds::inspect(&plate(), 0).is_err());
    let mut invalid = plate();
    invalid.weights[0][0] = -1.;
    assert!(surface_parameter_bounds::inspect(&invalid, 10).is_err());
}

#[test]
fn coordinate_flow_detects_strict_monotone_coordinates() {
    let slope = slope();
    let along_u = surface_coordinate_flow::inspect(&slope, 0, 2, 10_000).unwrap();
    assert!(along_u.complete);
    assert_eq!(along_u.direction, Some(1));
    let derivative = along_u
        .derivative_interval
        .expect("signed derivative interval");
    assert!(derivative[0] > 0., "derivative {derivative:?}");
    assert!(along_u.speed_upper.unwrap() >= 1.);
    assert!(along_u.inverse_distance_factor.unwrap() >= 1.);
    let along_v = surface_coordinate_flow::inspect(&slope, 0, 0, 10_000).unwrap();
    assert_eq!(along_v.direction, Some(1));
    // The Z coordinate does not move with V: no strict flow claim.
    let flat = surface_coordinate_flow::inspect(&slope, 1, 2, 10_000).unwrap();
    assert_eq!(flat.direction, None);
    assert!(flat.derivative_interval.is_none() || flat.direction.is_none());
    // A periodic chart has no global coordinate clock.
    let periodic = Surface {
        degree_u: 2,
        degree_v: 1,
        knots_u: (0..9).map(|i| i as f64).collect(),
        knots_v: vec![0., 0., 1., 1.],
        control_points: (0..6)
            .map(|i| {
                let angle = (i % 4) as f64 * std::f64::consts::FRAC_PI_2;
                vec![
                    vec![angle.cos(), angle.sin(), 0.],
                    vec![angle.cos(), angle.sin(), 3.],
                ]
            })
            .collect(),
        weights: vec![1., 0.8, 1.2, 1., 1., 0.8]
            .into_iter()
            .map(|w| vec![w, w])
            .collect(),
        periodic_u: true,
        periodic_v: false,
    };
    let report = surface_coordinate_flow::inspect(&periodic, 0, 2, 10_000).unwrap();
    assert!(!report.complete && report.direction.is_none());
    // Bad axes and oversized budgets are refused.
    assert!(surface_coordinate_flow::inspect(&slope, 2, 0, 10).is_err());
    assert!(surface_coordinate_flow::inspect(&slope, 0, 3, 10).is_err());
    assert!(surface_coordinate_flow::inspect(&slope, 0, 0, 100_001).is_err());
}

#[test]
fn coordinate_clocks_prove_monotone_axes_and_stationary_ones_stay_unproven() {
    // A cubic whose X coordinate is strictly increasing.
    let cubic = Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        control_points: vec![
            p([0., 0., 0.]),
            p([1., 2., 0.5]),
            p([2., -1., 1.]),
            p([3., 0., -0.5]),
        ],
        weights: vec![1., 1., 1., 1.],
        periodic: false,
    };
    cubic.validate().unwrap();
    let report = curve_coordinate_clock::inspect(&cubic, 0, 10_000).unwrap();
    assert!(report.proven && report.increasing);
    assert_eq!(report.spans, 1);
    assert!(report.covered_cells > 0);
    assert!(report.unresolved.is_none());
    // A stationary coordinate (constant start/end) is explicitly unproven.
    let flat = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![p([0., 0., 0.]), p([0., 1., 0.])],
        weights: vec![1., 1.],
        periodic: false,
    };
    flat.validate().unwrap();
    let report = curve_coordinate_clock::inspect(&flat, 0, 10_000).unwrap();
    assert!(!report.proven);
    assert!(!report.increasing);
    // Decreasing coordinate is proven with the opposite sign.
    let reversed = curve_coordinate_clock::inspect(&flat, 1, 10_000).unwrap();
    assert!(reversed.proven && reversed.increasing);
    let decreasing = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![p([1., 0., 0.]), p([0., 1., 0.])],
        weights: vec![1., 1.],
        periodic: false,
    };
    decreasing.validate().unwrap();
    let report = curve_coordinate_clock::inspect(&decreasing, 0, 10_000).unwrap();
    assert!(report.proven && !report.increasing);
    // Refusals: periodic storage, bad axis, oversized budget and unclamped ends.
    let periodic = Curve {
        degree: 2,
        knots: (0..9).map(|i| i as f64).collect(),
        control_points: vec![
            vec![1., 0., 0.],
            vec![0., 1., 0.],
            vec![-1., 0., 0.],
            vec![0., -1., 0.],
            vec![1., 0., 0.],
            vec![0., 1., 0.],
        ],
        weights: vec![1., 0.8, 1.2, 1., 1., 0.8],
        periodic: true,
    };
    assert!(curve_coordinate_clock::inspect(&periodic, 0, 10).is_err());
    assert!(curve_coordinate_clock::inspect(&cubic, 3, 10).is_err());
    assert!(curve_coordinate_clock::inspect(&cubic, 0, 100_001).is_err());
    let unclamped = Curve {
        degree: 1,
        knots: vec![0., 1., 2., 3.],
        control_points: vec![p([0., 0., 0.]), p([1., 0., 0.])],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(curve_coordinate_clock::inspect(&unclamped, 0, 10).is_err());
}

#[test]
fn planar_perimeter_and_linear_projection_injectivity() {
    // Project the unit square trim loop and bound its physical perimeter.
    let plate = plate();
    let projection =
        project_coplanar_trim_loops(std::slice::from_ref(&plate), &[vec![square_loop()]], WORK)
            .unwrap();
    let PlanarTrimOutcome::Projected(faces) = projection.outcome else {
        panic!("plate trim must project: {:?}", projection.outcome);
    };
    let face = &faces[0];
    let report = bound_projected_face_perimeter(face, 1e-9, 100_000).unwrap();
    assert!(report.within_tolerance);
    assert_eq!(report.contours.len(), 1);
    assert!(report.perimeter[0] <= 4.);
    assert!(report.perimeter[1] >= 4.);
    assert!(report.cells > 0);
    // The fixed identity projection certifies the plate chart.
    let report = surface_linear_monotonicity::inspect(&plate, [[1, 0, 0], [0, 1, 0]], 100).unwrap();
    assert!(report.certified, "reason {:?}", report.reason);
    assert!(report.cells > 0);
    assert_eq!(report.projection, [[1, 0, 0], [0, 1, 0]]);
    assert_eq!(report.row_weights, [1., 1.]);
    assert!(report.profile_parameterization.is_none());
    // Dependent projection rows are a validation refusal.
    assert!(surface_linear_monotonicity::inspect(&plate, [[1, 0, 0], [1, 0, 0]], 100).is_err());
    // Refusals: zero budget, invalid tolerance for the perimeter.
    let zero_budget = surface_linear_monotonicity::inspect(&plate, [[1, 0, 0], [0, 1, 0]], 0);
    assert!(zero_budget.is_err() || zero_budget.unwrap().cells == 0);
    assert!(bound_projected_face_perimeter(face, 0., 100).is_err());
    assert!(bound_projected_face_perimeter(face, 1e-9, 0).is_err());
}
