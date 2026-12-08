//! Excessively redundant contracts for bounded curve fitting, simplification,
//! degree reduction and knot-spacing repair in practical operations.
//!
//! A parabola is exactly representable by degree-2 B-splines with three
//! controls, so constrained fits must reproduce the samples; simplification of
//! a straight line removes interior knots within zero tolerance; degree
//! reduction of the parabola is accepted for the exact chord error 0.25.

use nurbs_core::core::curve::Curve;
use nurbs_core::practical_operations::{
    FitPoint, fit_curve_least_squares_constrained, fit_rational_curve_fixed_weights,
    reduce_curve_degree_bounded, repair_curve_knot_spacing_bounded, simplify_curve_bounded,
};

fn quadratic_parabola() -> Curve {
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![0., 0.], vec![0.5, 0.], vec![1., 1.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn parabola_samples(count: usize) -> Vec<FitPoint> {
    (0..count)
        .map(|i| {
            let t = i as f64 / (count - 1) as f64;
            FitPoint {
                parameter: t,
                point: vec![t, t * t],
            }
        })
        .collect()
}

#[test]
fn constrained_fits_reproduce_a_quadratic_parabola() {
    let samples = parabola_samples(20);
    let report = fit_curve_least_squares_constrained(&samples, 2, 3).unwrap();
    report.curve.validate().unwrap();
    assert!(
        report.max_residual <= 1e-9,
        "residual {}",
        report.max_residual
    );
    assert!(report.rms_residual <= 1e-9);
    // Endpoint samples are exactly interpolated.
    for sample in [&samples[0], &samples[samples.len() - 1]] {
        let point = report.curve.evaluate(sample.parameter).unwrap().point;
        assert!((point[0] - sample.point[0]).abs() <= 1e-12);
        assert!((point[1] - sample.point[1]).abs() <= 1e-12);
    }
    // Fixed unit weights give the same polynomial fit.
    let rational = fit_rational_curve_fixed_weights(&samples, 2, 3, &[1., 1., 1.]).unwrap();
    rational.curve.validate().unwrap();
    assert!(rational.max_residual <= 1e-9);
    // A quadratic fit with only one span cannot represent a parabola on two
    // controls; invalid bounds are typed errors.
    assert!(fit_curve_least_squares_constrained(&samples, 2, 2).is_err());
    assert!(fit_curve_least_squares_constrained(&samples, 0, 3).is_err());
    assert!(fit_rational_curve_fixed_weights(&samples, 2, 3, &[1., 1.]).is_err());
    assert!(fit_rational_curve_fixed_weights(&samples, 2, 3, &[1., 0., 1.]).is_err());
}

#[test]
fn bounded_simplification_and_degree_reduction_respect_tolerance() {
    // A straight three-span polyline simplifies within zero tolerance.
    let polyline = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2., 3., 3.],
        control_points: vec![vec![0., 0.], vec![1., 0.], vec![2., 0.], vec![3., 0.]],
        weights: vec![1.; 4],
        periodic: false,
    };
    polyline.validate().unwrap();
    let simplified = simplify_curve_bounded(&polyline, 1e-9, 3, 32).unwrap();
    simplified.curve.validate().unwrap();
    assert!(simplified.max_residual <= 1e-9);
    assert!(simplified.curve.control_points.len() <= polyline.control_points.len());
    // The quadratic parabola reduces to the chord within 0.3 but not 0.05.
    let parabola = quadratic_parabola();
    let reduced = reduce_curve_degree_bounded(&parabola, 0.3, 64).unwrap();
    reduced.curve.validate().unwrap();
    assert_eq!(reduced.curve.degree, 1);
    assert!(reduced.max_residual <= 0.3);
    assert!(
        reduced.max_residual > 0.2,
        "chord error {}",
        reduced.max_residual
    );
    assert!(reduce_curve_degree_bounded(&parabola, 0.05, 64).is_err());
    // Refusals: degree-one source, negative tolerance and tiny sample counts.
    assert!(reduce_curve_degree_bounded(&polyline, 0.1, 64).is_err());
    assert!(simplify_curve_bounded(&polyline, -1., 1, 32).is_err());
    assert!(simplify_curve_bounded(&polyline, 1e-9, 1, 4).is_err());
}

#[test]
fn bounded_knot_repair_merges_near_coincident_knots() {
    // Straight line (degree two) with two almost coincident interior knots.
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 0.5, 0.5 + 1e-9, 1., 1., 1.],
        control_points: vec![
            vec![0., 0.],
            vec![0.25, 0.],
            vec![0.5, 0.],
            vec![0.75, 0.],
            vec![1., 0.],
        ],
        weights: vec![1.; 5],
        periodic: false,
    };
    curve.validate().unwrap();
    let repaired = repair_curve_knot_spacing_bounded(&curve, 1e-6, 1e-6, 64).unwrap();
    repaired.curve.validate().unwrap();
    assert!(repaired.changed_knots >= 1);
    assert!(repaired.max_sample_deviation <= 1e-6);
    assert_ne!(repaired.curve.knots, curve.knots);
    // Refusals: non-positive epsilon and negative tolerance.
    assert!(repair_curve_knot_spacing_bounded(&curve, 0., 1e-6, 64).is_err());
    assert!(repair_curve_knot_spacing_bounded(&curve, 1e-6, -1., 64).is_err());
}
