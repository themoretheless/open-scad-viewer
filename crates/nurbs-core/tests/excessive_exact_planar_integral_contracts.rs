//! Excessively redundant contracts for exact planar boundary integrals from
//! original span polynomials: Green area, first moments/centroid and second
//! area moments.
//!
//! All expectations are exact rational closed forms (unit square, translated
//! square, symmetric hole, scaled contour) and irrational rational-arc loops
//! must refuse rather than round.

use num_rational::BigRational as Q;
use nurbs_core::core::curve::Curve;
use nurbs_core::editing::exact_derivative::{
    ExactPlanarAreaOutcome, ExactPlanarMassOutcome, ExactPlanarSecondMoments,
    exact_planar_boundary_area, exact_planar_boundary_inertia, exact_planar_boundary_mass,
};

fn q(n: i64, d: i64) -> Q {
    Q::new(n.into(), d.into())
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

/// Counter-clockwise square loop with the given corner scale and offset.
fn square_loop(scale: f64, offset: f64) -> Vec<Curve> {
    let s = scale;
    let o = offset;
    vec![
        line2([o, o], [o + s, o]),
        line2([o + s, o], [o + s, o + s]),
        line2([o + s, o + s], [o, o + s]),
        line2([o, o + s], [o, o]),
    ]
}

fn reverse_curve(curve: &Curve) -> Curve {
    let [a, b] = curve.domain();
    let knots = curve.knots.iter().rev().map(|k| a + b - k).collect();
    let control_points = curve.control_points.iter().rev().cloned().collect();
    let weights = curve.weights.iter().rev().cloned().collect();
    let reversed = Curve {
        degree: curve.degree,
        knots,
        control_points,
        weights,
        periodic: false,
    };
    reversed.validate().unwrap();
    reversed
}

fn reversed(loop_: Vec<Curve>) -> Vec<Curve> {
    loop_.iter().rev().map(reverse_curve).collect()
}

fn quarter_circle(start: [f64; 2], end: [f64; 2], corner: [f64; 2]) -> Curve {
    // Rational quadratic quarter arc on the unit circle with exact poles.
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![start.to_vec(), corner.to_vec(), end.to_vec()],
        weights: vec![1., std::f64::consts::FRAC_1_SQRT_2, 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn circle_loop() -> Vec<Curve> {
    vec![
        quarter_circle([1., 0.], [0., 1.], [1., 1.]),
        quarter_circle([0., 1.], [-1., 0.], [-1., 1.]),
        quarter_circle([-1., 0.], [0., -1.], [-1., -1.]),
        quarter_circle([0., -1.], [1., 0.], [1., -1.]),
    ]
}

#[test]
fn exact_area_of_polynomial_loops_is_rational() {
    let report = exact_planar_boundary_area(&square_loop(1., 0.), 1_000_000).unwrap();
    assert_eq!(report.outcome, ExactPlanarAreaOutcome::Area(q(1, 1)));
    assert!(report.work_used > 0);
    let report = exact_planar_boundary_area(&reversed(square_loop(1., 0.)), 1_000_000).unwrap();
    assert_eq!(report.outcome, ExactPlanarAreaOutcome::Area(-q(1, 1)));
    let report = exact_planar_boundary_area(&square_loop(3., 0.), 1_000_000).unwrap();
    assert_eq!(report.outcome, ExactPlanarAreaOutcome::Area(q(9, 1)));
    let report = exact_planar_boundary_area(&square_loop(1., 2.), 1_000_000).unwrap();
    assert_eq!(report.outcome, ExactPlanarAreaOutcome::Area(q(1, 1)));
    // An open contour is unproved, not approximated.
    let open = vec![line2([0., 0.], [1., 0.]), line2([1., 0.], [1., 1.])];
    let report = exact_planar_boundary_area(&open, 1_000_000).unwrap();
    assert_eq!(report.outcome, ExactPlanarAreaOutcome::UnprovedClosure);
    // A rational arc loop has irrational area: refusal instead of rounding.
    let report = exact_planar_boundary_area(&circle_loop(), 1_000_000).unwrap();
    match report.outcome {
        ExactPlanarAreaOutcome::Area(_) => panic!("rational arcs cannot be exact rational area"),
        ExactPlanarAreaOutcome::UnprovedClosure => panic!("circle loop is closed"),
        ExactPlanarAreaOutcome::UnsupportedRationalSpan { .. }
        | ExactPlanarAreaOutcome::Refused(_) => {}
    }
    // Budget validation.
    assert!(exact_planar_boundary_area(&square_loop(1., 0.), 0).is_err());
}

#[test]
fn exact_mass_and_centroid_of_unit_and_holed_squares() {
    let report = exact_planar_boundary_mass(&[square_loop(1., 0.)], 1_000_000).unwrap();
    let ExactPlanarMassOutcome::Mass(mass) = report.outcome else {
        panic!("unit square must produce exact mass");
    };
    assert_eq!(mass.signed_area, q(1, 1));
    assert_eq!(mass.first_moments, [q(1, 2), q(1, 2)]);
    assert_eq!(mass.centroid, Some([q(1, 2), q(1, 2)]));
    // Reversed winding flips all signed integrals.
    let report = exact_planar_boundary_mass(&[reversed(square_loop(1., 0.))], 1_000_000).unwrap();
    let ExactPlanarMassOutcome::Mass(mass) = report.outcome else {
        panic!("reversed square must produce exact mass");
    };
    assert_eq!(mass.signed_area, -q(1, 1));
    assert_eq!(mass.centroid, Some([q(1, 2), q(1, 2)]));
    // Outer square with a reversed inner quarter-area hole.
    let report = exact_planar_boundary_mass(
        &[square_loop(1., 0.), reversed(square_loop(0.25, 0.375))],
        1_000_000,
    )
    .unwrap();
    let ExactPlanarMassOutcome::Mass(mass) = report.outcome else {
        panic!("holed square must produce exact mass");
    };
    assert_eq!(mass.signed_area, q(15, 16));
    assert_eq!(mass.centroid, Some([q(1, 2), q(1, 2)]));
    // Equal opposite windings cancel to zero area and no centroid.
    let report = exact_planar_boundary_mass(
        &[square_loop(1., 0.), reversed(square_loop(1., 0.))],
        1_000_000,
    )
    .unwrap();
    let ExactPlanarMassOutcome::Mass(mass) = report.outcome else {
        panic!("cancelling squares must produce exact mass");
    };
    assert_eq!(mass.signed_area, q(0, 1));
    assert!(mass.centroid.is_none());
    // Validation: no loops and zero budget.
    assert!(exact_planar_boundary_mass(&[], 1_000_000).is_err());
    assert!(exact_planar_boundary_mass(&[square_loop(1., 0.)], 0).is_err());
}

#[test]
fn exact_second_moments_about_origin_and_centroid() {
    let report = exact_planar_boundary_inertia(&[square_loop(1., 0.)], 1_000_000).unwrap();
    let moments: ExactPlanarSecondMoments = report.second_moments.expect("second moments");
    assert_eq!(moments.about_origin, [q(1, 3), q(1, 4), q(1, 3)]);
    let centroid = moments.about_centroid.expect("centroidal moments");
    assert_eq!(centroid, [q(1, 12), q(0, 1), q(1, 12)]);
    // Parallel-axis identity for a translated square: area * d^2 shifts x².
    let report = exact_planar_boundary_inertia(&[square_loop(1., 2.)], 1_000_000).unwrap();
    let moments = report.second_moments.expect("translated moments");
    // About origin: x² = ∫(u+2)² du dv = 1/3 + 4*1/2 + 4 = 6 1/3; y same.
    assert_eq!(moments.about_origin, [q(19, 3), q(25, 4), q(19, 3)]);
    let centroid_moments = moments.about_centroid.expect("centroidal moments");
    assert_eq!(centroid_moments, [q(1, 12), q(0, 1), q(1, 12)]);
    // Reversed winding flips the signs of all moments.
    let report =
        exact_planar_boundary_inertia(&[reversed(square_loop(1., 0.))], 1_000_000).unwrap();
    let moments = report.second_moments.expect("reversed moments");
    assert_eq!(moments.about_origin, [-q(1, 3), -q(1, 4), -q(1, 3)]);
    // Cancelling windings have no moments.
    let report = exact_planar_boundary_inertia(
        &[square_loop(1., 0.), reversed(square_loop(1., 0.))],
        1_000_000,
    )
    .unwrap();
    let moments = report.second_moments.expect("zero moments");
    assert_eq!(moments.about_origin, [q(0, 1), q(0, 1), q(0, 1)]);
    assert!(moments.about_centroid.is_none());
}
