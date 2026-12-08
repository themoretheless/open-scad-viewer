//! Excessively redundant contracts for the exact binary64 curve helpers in
//! `nurbs_geometry::exact_curve_segments`.
//!
//! The exact identity predicates are checked against independently reason-able
//! dyadic arithmetic: representable sums/products/quotients must be accepted,
//! every rounded or overflowing result must be refused, and the witnesses must
//! prove themselves through a second, independent formulation (bit-exact
//! comparison of both inputs and outputs). The segment/exact-blossom helpers
//! must reproduce the original curve on every piece, and the incidence queries
//! must only ever answer `Some(true)` when the exact homogeneous residual is
//! zero.

use nurbs_geometry::curve::Curve;
use nurbs_geometry::exact_curve_segments::{
    coordinate_incidence, copy_at_full_knots, exact_add, exact_div, exact_mul, inspect,
    inspect_with_cuts, plane_incidence, scaled_curve, translated_active_seam_closed,
};

fn line_curve(points: &[[f64; 3]]) -> Curve {
    let curve = Curve::from_polyline(points.iter().map(|p| p.to_vec()).collect()).unwrap();
    curve.validate().unwrap();
    curve
}

fn bezier(degree: usize, controls: Vec<[f64; 3]>, weights: Vec<f64>) -> Curve {
    let curve = Curve {
        degree,
        knots: {
            let mut knots = vec![0.; degree + 1];
            knots.extend(std::iter::repeat(1.).take(degree + 1));
            knots
        },
        control_points: controls.into_iter().map(|p| p.to_vec()).collect(),
        weights,
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn multi_span_curve() -> Curve {
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 0.5, 1., 1., 1.],
        control_points: vec![
            vec![0., 0., 0.],
            vec![0.5, 2., 0.],
            vec![1., -1., 0.5],
            vec![1.5, 1., 1.],
        ],
        weights: vec![1.; 4],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

/// Degree-two curve with a full-multiplicity interior knot at 0.5, so every
/// requested refinement keeps dyadic knot differences and exact ratios.
fn dyadic_multi_span_curve() -> Curve {
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 0.5, 0.5, 1., 1., 1.],
        control_points: vec![
            vec![0., 0., 0.],
            vec![0.5, 2., 0.],
            vec![1., -1., 0.5],
            vec![1.5, 1., 1.],
            vec![2., 0., 0.],
        ],
        weights: vec![1.; 5],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn periodic_curve() -> Curve {
    let curve = Curve {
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
        weights: vec![1.; 6],
        periodic: true,
    };
    curve.validate().unwrap();
    curve
}

fn assert_curve_matches(original: &Curve, piece: &Curve, tolerance: f64) {
    piece.validate().unwrap();
    let [a, b] = piece.domain();
    for step in 0..=16 {
        let u = a + (b - a) * step as f64 / 16.;
        let expected = original.evaluate(u).unwrap().point;
        let actual = piece.evaluate(u).unwrap().point;
        for axis in 0..3 {
            assert!(
                (expected[axis] - actual[axis]).abs() <= tolerance,
                "piece deviates at u={u} axis {axis}"
            );
        }
    }
}

#[test]
fn exact_addition_accepts_only_representable_sums() {
    assert_eq!(exact_add(0.5, 0.25), Some(0.75));
    assert_eq!(exact_add(0., 3.25), Some(3.25));
    assert_eq!(exact_add(3.25, 0.), Some(3.25));
    assert_eq!(exact_add(0., 0.), Some(0.));
    assert_eq!(exact_add(1., -1.), Some(0.));
    assert_eq!(exact_add(1e16, 2.), Some(1e16 + 2.));
    // Rounded sums are refused instead of being treated as identities.
    assert_eq!(exact_add(0.1, 0.2), None);
    assert_eq!(exact_add(1e16, 1.), None);
    assert_eq!(exact_add(1e308, 1e308), None);
    assert_eq!(exact_add(f64::NAN, 1.), None);
    assert_eq!(exact_add(1., f64::INFINITY), None);
}

#[test]
fn exact_multiplication_and_division_accept_only_representable_results() {
    assert_eq!(exact_mul(0.5, 0.25), Some(0.125));
    assert_eq!(exact_mul(-3., 0.5), Some(-1.5));
    assert_eq!(exact_mul(0., f64::MAX), Some(0.));
    assert_eq!(exact_mul(0.1, 0.1), None);
    assert_eq!(exact_mul(1e308, 10.), None);
    assert_eq!(exact_mul(f64::NAN, 1.), None);

    assert_eq!(exact_div(0.5, 0.25), Some(2.));
    assert_eq!(exact_div(-1., 0.5), Some(-2.));
    assert_eq!(exact_div(0., 5.), Some(0.));
    assert_eq!(exact_div(1., 3.), None);
    // 0.2 is exactly twice 0.1 in binary64, so the quotient is exact.
    assert_eq!(exact_div(0.1, 0.2), Some(0.5));
    assert_eq!(exact_div(1., 0.), None);
    assert_eq!(exact_div(1., f64::NAN), None);

    // The identities are mutually consistent on exact dyadic inputs.
    let a = 0.75;
    let b = 0.5;
    let product = exact_mul(a, b).unwrap();
    assert_eq!(exact_div(product, b), Some(a));
    let sum = exact_add(product, a).unwrap();
    assert_eq!(sum, 1.125);
}

#[test]
fn scaled_curve_requires_an_exactly_representable_unit_change() {
    let curve = line_curve(&[[0., 0., 0.], [1., 2., -1.]]);
    let doubled = scaled_curve(&curve, 2.).unwrap();
    assert_eq!(doubled.control_points[1], vec![2., 4., -2.]);
    assert_eq!(doubled.weights, curve.weights);
    assert_eq!(doubled.knots, curve.knots);
    let halved = scaled_curve(&curve, 0.5).unwrap();
    assert_eq!(halved.control_points[1], vec![0.5, 1., -0.5]);
    // A non-power-of-two scale is only admitted when every product is exact.
    let integers = line_curve(&[[0., 0., 0.], [2., 4., -2.]]);
    let tripled = scaled_curve(&integers, 3.).unwrap();
    assert_eq!(tripled.control_points[1], vec![6., 12., -6.]);
    let inexact = line_curve(&[[0., 0., 0.], [0.1, 0.2, 0.3]]);
    assert_eq!(scaled_curve(&inexact, 3.), None);
    // Invalid scales and geometries are refused.
    for scale in [0., -1., f64::NAN, f64::INFINITY] {
        assert_eq!(scaled_curve(&curve, scale), None, "scale {scale}");
    }
    let mut invalid = curve.clone();
    invalid.weights[0] = -1.;
    assert_eq!(scaled_curve(&invalid, 2.), None);
}

#[test]
fn translated_active_seam_is_recognized_only_for_exact_periodic_copies() {
    let periodic = periodic_curve();
    assert!(translated_active_seam_closed(&periodic));
    // An open curve has no translated active seam.
    let open = line_curve(&[[0., 0., 0.], [1., 1., 1.]]);
    assert!(!translated_active_seam_closed(&open));
    // Perturbing a control point, a weight or a knot destroys the identity.
    let mut bad = periodic.clone();
    bad.control_points[4][0] = f64::from_bits(bad.control_points[4][0].to_bits() + 1);
    assert!(!translated_active_seam_closed(&bad));
    let mut bad = periodic.clone();
    bad.weights[4] = 2.;
    assert!(!translated_active_seam_closed(&bad));
    let mut bad = periodic.clone();
    bad.knots[4] = bad.knots[4].next_up();
    assert!(!translated_active_seam_closed(&bad));
    // Invalid curves answer false rather than panicking.
    let mut invalid = periodic.clone();
    invalid.weights[0] = -1.;
    assert!(!translated_active_seam_closed(&invalid));
}

#[test]
fn exact_inspection_reproduces_every_active_span() {
    let curve = multi_span_curve();
    let pieces = inspect(&curve).unwrap();
    assert_eq!(pieces.len(), 2);
    assert_curve_matches(&curve, &pieces[0], 1e-12);
    assert_curve_matches(&curve, &pieces[1], 1e-12);
    assert_eq!(pieces[0].domain(), [0., 0.5]);
    assert_eq!(pieces[1].domain(), [0.5, 1.]);
    // A single authored Bezier is a single exact piece.
    let bezier = bezier(
        2,
        vec![[0., 0., 0.], [1., 2., 0.], [2., 0., 1.]],
        vec![1., 0.5, 1.],
    );
    let pieces = inspect(&bezier).unwrap();
    assert_eq!(pieces.len(), 1);
    assert_curve_matches(&bezier, &pieces[0], 1e-13);
    // A cut at 0.25 on this single-interior-knot curve needs the exact
    // insertion ratio 1/3, which binary64 cannot represent, so the identity is
    // refused instead of returning a rounded piece.
    assert_eq!(inspect_with_cuts(&curve, &[0.25]), None);
    // A dyadic multi-span curve accepts the same cut as three exact pieces.
    let dyadic = dyadic_multi_span_curve();
    let pieces = inspect_with_cuts(&dyadic, &[0.25]).unwrap();
    assert_eq!(pieces.len(), 3);
    for piece in &pieces {
        assert_curve_matches(&dyadic, piece, 1e-12);
    }
    // Cuts on existing knots do not create extra pieces.
    let pieces = inspect_with_cuts(&dyadic, &[0.5]).unwrap();
    assert_eq!(pieces.len(), 2);
    let pieces = inspect(&dyadic).unwrap();
    assert_eq!(pieces.len(), 2);
    // Invalid cuts and invalid curves are refused.
    assert_eq!(inspect_with_cuts(&curve, &[-0.1]), None);
    assert_eq!(inspect_with_cuts(&curve, &[1.5]), None);
    assert_eq!(inspect_with_cuts(&curve, &[f64::NAN]), None);
    let too_many: Vec<f64> = (0..257).map(|i| 0.001 + i as f64 * 0.001).collect();
    assert_eq!(inspect_with_cuts(&curve, &too_many), None);
    let mut invalid = curve.clone();
    invalid.weights[0] = -1.;
    assert_eq!(inspect(&invalid), None);
    // A rational curve whose homogeneous refinement happens to stay exact is
    // still admitted, with the blended weights visible on the pieces.
    let mut rational = curve.clone();
    rational.weights = vec![1., 3., 1., 1.];
    let pieces = inspect(&rational).unwrap();
    assert_eq!(pieces.len(), 2);
    for piece in &pieces {
        assert_curve_matches(&rational, piece, 1e-12);
    }
    // Unclamped B-splines are refined through exact blossom segments.
    let unclamped = Curve {
        degree: 2,
        knots: (0..7).map(|i| i as f64).collect(),
        control_points: vec![
            vec![0., 0., 0.],
            vec![1., 2., 0.],
            vec![2., 0., 1.],
            vec![3., 1., 0.],
        ],
        weights: vec![1.; 4],
        periodic: false,
    };
    unclamped.validate().unwrap();
    let pieces = inspect(&unclamped).unwrap();
    assert!(!pieces.is_empty());
    for piece in &pieces {
        assert_curve_matches(&unclamped, piece, 1e-12);
    }
    // A periodic curve is inspected as exact blossom segments without cuts.
    let periodic = periodic_curve();
    let pieces = inspect(&periodic).unwrap();
    assert!(!pieces.is_empty());
    for piece in &pieces {
        assert_curve_matches(&periodic, piece, 1e-12);
    }
    assert_eq!(inspect_with_cuts(&periodic, &[3.]), None);
}

#[test]
fn full_knot_boundaries_are_copied_without_rounding() {
    let curve = multi_span_curve();
    // The curve is not a full-multiplicity boundary at 0.5 (multiplicity one
    // for degree two), so copying across it must refuse.
    assert_eq!(copy_at_full_knots(&curve, 0.5, 1.), None);
    // The same knot with full multiplicity is a copyable boundary.
    let dyadic = dyadic_multi_span_curve();
    let left = copy_at_full_knots(&dyadic, 0., 0.5).unwrap();
    assert_eq!(left.domain(), [0., 0.5]);
    assert_curve_matches(&dyadic, &left, 1e-13);
    let right = copy_at_full_knots(&dyadic, 0.5, 1.).unwrap();
    assert_eq!(right.domain(), [0.5, 1.]);
    assert_curve_matches(&dyadic, &right, 1e-13);
    // A Bezier curve has full boundaries at both ends.
    let bezier = bezier(
        2,
        vec![[0., 0., 0.], [1., 2., 0.], [2., 0., 1.]],
        vec![1., 0.5, 1.],
    );
    let copied = copy_at_full_knots(&bezier, 0., 1.).unwrap();
    assert_eq!(copied.control_points, bezier.control_points);
    assert_eq!(copied.weights, bezier.weights);
    assert_curve_matches(&bezier, &copied, 1e-15);

    // Out-of-domain and periodic inputs are refused.
    assert_eq!(copy_at_full_knots(&bezier, -1., 1.), None);
    assert_eq!(copy_at_full_knots(&bezier, 0., 2.), None);
    assert_eq!(copy_at_full_knots(&bezier, 1., 1.), None);
    assert_eq!(copy_at_full_knots(&periodic_curve(), 2., 4.), None);
    assert_eq!(copy_at_full_knots(&bezier, f64::NAN, 1.), None);
}

#[test]
fn coordinate_and_plane_incidence_are_exact_predicates() {
    // Degree two line-valued curve with dyadic data: x(t) = 1 exactly at the
    // half parameter.
    let curve = bezier(
        2,
        vec![[0., 0., 0.], [1., 0.5, 0.], [2., 1., 0.]],
        vec![1., 1., 1.],
    );
    assert_eq!(coordinate_incidence(&curve, 2, 0.5, 0, 1.), Some(true));
    assert_eq!(
        coordinate_incidence(&curve, 2, 0.5, 0, 1f64.next_up()),
        Some(false)
    );
    assert_eq!(coordinate_incidence(&curve, 2, 0.5, 2, 0.), Some(true));
    // Out-of-range spans and axes are unrepresentable, not false.
    assert_eq!(coordinate_incidence(&curve, 1, 0.5, 0, 1.), None);
    assert_eq!(coordinate_incidence(&curve, 2, 0.5, 3, 0.), None);
    assert_eq!(coordinate_incidence(&curve, 2, 1.5, 0, 1.), None);
    assert_eq!(coordinate_incidence(&curve, 2, 0.5, 0, f64::NAN), None);
    // Plane incidence on the z = 0 control plane.
    assert_eq!(
        plane_incidence(&curve, 2, 0.25, [0., 0., 1.], 0.),
        Some(true)
    );
    assert_eq!(
        plane_incidence(&curve, 2, 0.25, [0., 0., 1.], 0.25),
        Some(false)
    );
    assert_eq!(
        plane_incidence(&curve, 2, 0.25, [0., 0., 1.], f64::NAN),
        None
    );
    assert_eq!(
        plane_incidence(&curve, 2, 0.25, [f64::NAN, 0., 1.], 0.),
        None
    );
    // A rational curve whose homogeneous coordinate is exact at its midpoint.
    let rational = bezier(
        2,
        vec![[0.5, 0.25, 0.], [1., 0.5, 0.], [1.5, 0.75, 0.]],
        vec![1., 2., 1.],
    );
    assert_eq!(coordinate_incidence(&rational, 2, 0.5, 0, 1.), Some(true));
}
