//! Excessively redundant contracts for the public numerics layer that supports
//! the NURBS kernel: outward-rounded interval arithmetic, interval 3-vectors,
//! exact tensor-geometric Bernstein weights and the distance stop-reason codec.
//!
//! The interval operations are verified against the plain real-number formulas
//! at exact binary64 points: every enclosure must contain the true value and
//! must widen it outwards, never inwards. The exact-weight predicate is
//! verified against explicitly constructed product and geometric families,
//! including the resource-budget and malformed-input refusals.

use nurbs_numerics::distance_bounds::{Interval, box_distance, midpoint};
use nurbs_numerics::geometric_weights;
use nurbs_numerics::interval_vec3;

fn point(x: f64) -> Interval {
    Interval::point(x)
}

/// The enclosure must contain the exact value and round outwards on both ends.
fn assert_contains(interval: Interval, exact: f64, what: &str) {
    assert!(
        interval.lo <= exact && exact <= interval.hi,
        "{what}: {exact} outside [{}, {}]",
        interval.lo,
        interval.hi
    );
    assert!(interval.lo.is_finite() && interval.hi.is_finite());
}

#[test]
fn interval_constructor_accepts_ordered_finite_bounds_and_refuses_the_rest() {
    let interval = Interval::new(-2., 3.).unwrap();
    assert_eq!(interval.lo, -2.);
    assert_eq!(interval.hi, 3.);
    assert_eq!(interval.width(), 5.);
    assert!(interval.contains(-2.) && interval.contains(0.) && interval.contains(3.));
    assert!(!interval.contains(-2.000001) && !interval.contains(3.000001));
    for (lo, hi) in [
        (1., 0.),
        (f64::NAN, 1.),
        (0., f64::NAN),
        (f64::INFINITY, f64::INFINITY),
        (0., f64::NEG_INFINITY),
    ] {
        assert!(Interval::new(lo, hi).is_err(), "accepted [{lo}, {hi}]");
    }
    assert_eq!(Interval::new(2., 2.).unwrap().width(), 0.);
}

#[test]
fn interval_midpoint_is_overflow_safe() {
    assert_eq!(midpoint(0., 2.), 1.);
    assert_eq!(midpoint(-2., 2.), 0.);
    assert_eq!(midpoint(f64::MAX, f64::MAX), f64::MAX);
    assert_eq!(midpoint(-f64::MAX, -f64::MAX), -f64::MAX);
    assert!(midpoint(-f64::MAX, f64::MAX).abs() <= f64::MAX);
    // Unlike `(a + b) / 2`, the midpoint never overflows in the sum.
    assert!(midpoint(f64::MAX, f64::MAX * 0.5).is_finite());
}

#[test]
fn interval_add_and_sub_round_outwards() {
    let a = Interval::new(1., 2.).unwrap();
    let b = Interval::new(4., 8.).unwrap();
    let sum = a.add(b).unwrap();
    assert!(sum.lo <= 5. && sum.hi >= 10.);
    assert_contains(sum, 5., "sum low");
    assert_contains(sum, 10., "sum high");
    let difference = b.sub(a).unwrap();
    assert!(difference.lo <= 2. && difference.hi >= 7.);
    assert_contains(difference, 2., "difference low");
    assert_contains(difference, 7., "difference high");
    // Degenerate intervals add exactly up to one outward step.
    let sum = point(0.5).add(point(0.25)).unwrap();
    assert!(sum.lo <= 0.75 && sum.hi >= 0.75);
    assert!(sum.width() <= 2. * f64::EPSILON);
    // Overflowing sums fail instead of returning infinity.
    assert!(point(f64::MAX).add(point(f64::MAX)).is_err());
    assert!(point(-f64::MAX).sub(point(f64::MAX)).is_err());
}

#[test]
fn interval_mul_encloses_every_corner_product() {
    let a = Interval::new(-2., 3.).unwrap();
    let b = Interval::new(4., 5.).unwrap();
    let product = a.mul(b).unwrap();
    for x in [-2., 3.] {
        for y in [4., 5.] {
            assert_contains(product, x * y, "corner product");
        }
    }
    // The exact corner extremes are -10 and 15; outward rounding keeps them
    // inside a close enclosure.
    assert!(product.lo <= -10. && product.hi >= 15.);
    assert!(product.lo > -10.000001 && product.hi < 15.000001);
    // Mixed-sign degenerate products are exact up to outward rounding.
    let square = point(-3.).mul(point(3.)).unwrap();
    assert_contains(square, -9., "signed product");
    // Overflowing products fail instead of widening to infinity.
    let huge = Interval::new(1e308, 1e308).unwrap();
    assert!(huge.mul(huge).is_err());
    assert!(point(0.).mul(huge).is_ok());
}

#[test]
fn interval_division_requires_a_positive_separated_denominator() {
    let a = interval_vec3::add(
        [point(1.), point(2.), point(3.)],
        [point(0.), point(0.), point(0.)],
    )
    .unwrap();
    let two = point(2.);
    let quotient = interval_vec3::div(a, two).unwrap();
    for (value, expected) in quotient.iter().zip([0.5, 1., 1.5]) {
        assert_contains(*value, expected, "quotient");
    }
    for denominator in [
        Interval::new(-1., 1.).unwrap(),
        Interval::new(0., 2.).unwrap(),
        point(0.),
    ] {
        assert!(
            interval_vec3::div(a, denominator).is_err(),
            "accepted denominator [{}, {}]",
            denominator.lo,
            denominator.hi
        );
    }
    // The signed scalar variant flips a negative denominator into a positive
    // one; positive denominators behave like `div`.
    let negative = Interval::new(-4., -2.).unwrap();
    let signed = point(2.)
        .div_signed(negative)
        .expect("negative denominators are handled by div_signed");
    assert_contains(signed, -1., "signed scalar quotient");
    assert_contains(signed, -0.5, "signed scalar quotient low");
    let quotient = Interval::new(4., 8.)
        .unwrap()
        .div(Interval::new(2., 4.).unwrap())
        .unwrap();
    assert!(quotient.lo <= 1. && quotient.hi >= 4.);
    let signed = Interval::new(4., 8.).unwrap().div_signed(negative).unwrap();
    assert!(signed.lo <= -4. && signed.hi >= -2.);
}

#[test]
fn interval_intersection_and_tightening_keep_the_overlap() {
    let interval = Interval::new(1., 5.).unwrap();
    let tightened = interval.intersect(2., 4.).unwrap();
    assert_eq!(tightened.lo, 2.);
    assert_eq!(tightened.hi, 4.);
    assert_eq!(interval.try_intersect(2., 4.).unwrap(), Some(tightened));
    assert_eq!(interval.try_intersect(6., 8.).unwrap(), None);
    assert!(interval.try_intersect(1., f64::NAN).is_err());
    // Intersecting with a disjoint scalar range is refused, not silently
    // inverted into an empty interval.
    assert!(interval.intersect(6., 8.).is_err());
    // Unbounded scalars still tighten to the finite overlap.
    assert_eq!(
        interval.intersect(0., f64::INFINITY).unwrap(),
        Interval::new(1., 5.).unwrap()
    );
}

#[test]
fn interval_vec3_add_sub_scale_match_the_component_oracle() {
    let a = [point(1.), point(-2.), Interval::new(0.5, 1.5).unwrap()];
    let b = [point(4.), point(5.), point(0.25)];
    let sum = interval_vec3::add(a, b).unwrap();
    assert_contains(sum[0], 5., "add x");
    assert_contains(sum[1], 3., "add y");
    assert_contains(sum[2], 0.75, "add z");
    let difference = interval_vec3::sub(b, a).unwrap();
    assert_contains(difference[0], 3., "sub x");
    assert_contains(difference[1], 7., "sub y");
    assert_contains(difference[2], -0.25, "sub z");
    let scaled = interval_vec3::scale(a, point(2.)).unwrap();
    assert_contains(scaled[0], 2., "scale x");
    assert_contains(scaled[1], -4., "scale y");
    assert!(scaled[2].lo <= 1. && scaled[2].hi >= 3.);
    // Errors propagate unchanged: an overflowing component fails the vector.
    let huge = [point(1e308), point(0.), point(0.)];
    assert!(interval_vec3::scale(huge, point(10.)).is_err());
}

#[test]
fn interval_vec3_dot_cross_and_norm_enclosures_hold() {
    let a = [point(1.), point(2.), point(3.)];
    let b = [point(4.), point(5.), point(6.)];
    let dot = interval_vec3::dot(a, b).unwrap();
    assert_contains(dot, 32., "dot");
    let tight = interval_vec3::dot_tight(a, b).unwrap();
    assert_contains(tight, 32., "dot_tight");
    assert!(
        tight.width() <= dot.width(),
        "tight dot must not be wider: {} vs {}",
        tight.width(),
        dot.width()
    );
    let cross = interval_vec3::cross(a, b).unwrap();
    for (interval, expected) in cross.iter().zip([-3., 6., -3.]) {
        assert_contains(*interval, expected, "cross");
    }
    // Norm is the box distance to the origin.
    let diagonal = [point(3.), point(4.), point(0.)];
    let norm = interval_vec3::norm(diagonal).unwrap();
    assert_contains(norm, 5., "norm");
    assert!(norm.width() < 1e-12);
    let (lo, hi) = box_distance(&diagonal, &[point(0.), point(0.), point(0.)]).unwrap();
    assert_eq!(norm.lo, lo);
    assert_eq!(norm.hi, hi);
    // The norm enclosure covers every corner distance of a box.
    let boxed = [
        Interval::new(1., 2.).unwrap(),
        Interval::new(2., 4.).unwrap(),
        point(0.),
    ];
    let norm = interval_vec3::norm(boxed).unwrap();
    assert!(norm.lo <= 5f64.sqrt() + 1e-15, "lo={} ", norm.lo);
    assert!(norm.hi >= 20f64.sqrt() - 1e-15, "hi={}", norm.hi);
    assert!(norm.width() > 1., "wide box must produce a wide norm");
    let zero = [point(0.), point(0.), point(0.)];
    let norm = interval_vec3::norm(zero).unwrap();
    assert_eq!(norm.lo, 0.);
    assert!(norm.hi <= f64::EPSILON);
    // The norm of a point vector is exactly enclosed.
    let unit = interval_vec3::norm([point(1.), point(0.), point(0.)]).unwrap();
    assert_contains(unit, 1., "unit norm");
}

#[test]
fn interval_vec3_box_distance_requires_matching_dimensions() {
    let three = [point(0.), point(0.), point(0.)];
    let two = [point(0.), point(0.)];
    assert!(box_distance(&three, &two).is_err());
    assert!(box_distance(&two, &three).is_err());
    assert!(box_distance(&[], &[]).is_ok());
}

#[test]
fn exact_tensor_weights_accept_product_families() {
    // w[i][j] = a[i] * b[j] is a product family by construction.
    let weights = vec![vec![3., 5.], vec![6., 10.]];
    let mut used = 0;
    assert!(geometric_weights::tensor(&weights, &mut used, 1024));
    assert!(used > 0);
    // A geometric sequence is a one-row product family.
    let mut used = 0;
    assert!(geometric_weights::sequence(
        &[1., 2., 4., 8.],
        &mut used,
        1024
    ));
    let mut used = 0;
    assert!(geometric_weights::sequence(
        &[0.5, 1.5, 4.5],
        &mut used,
        1024
    ));
    // A constant family is a product family with unit ratios.
    let mut used = 0;
    assert!(geometric_weights::sequence(
        &[1.25, 1.25, 1.25],
        &mut used,
        1024
    ));
    // The maximal supported 33x33 shape is accepted when the budget allows.
    let grid: Vec<Vec<f64>> = (0..33)
        .map(|i| (0..33).map(|j| 2f64.powi(i) * 3f64.powi(j)).collect())
        .collect();
    let mut used = 0;
    assert!(geometric_weights::tensor(&grid, &mut used, 100_000));
}

#[test]
fn exact_tensor_weights_refuse_non_product_malformed_and_budget_inputs() {
    let mut used = 0;
    assert!(!geometric_weights::tensor(&[], &mut used, 1024));
    let mut used = 0;
    assert!(!geometric_weights::tensor(&[vec![]], &mut used, 1024));
    let mut used = 0;
    assert!(!geometric_weights::tensor(
        &[vec![1.], vec![1., 2.]],
        &mut used,
        1024
    ));
    let mut used = 0;
    let tall: Vec<Vec<f64>> = vec![vec![1.]; 34];
    assert!(!geometric_weights::tensor(&tall, &mut used, 1024));
    let mut used = 0;
    let wide: Vec<Vec<f64>> = vec![vec![1.; 34]];
    assert!(!geometric_weights::tensor(&wide, &mut used, 1024));
    // Non-product 2x2 family.
    let mut used = 0;
    assert!(!geometric_weights::tensor(
        &[vec![1., 2.], vec![4., 9.]],
        &mut used,
        1024
    ));
    // Non-geometric sequence.
    let mut used = 0;
    assert!(!geometric_weights::sequence(&[1., 2., 3.], &mut used, 1024));
    // Nonpositive and non-finite weights.
    for bad in [0., -1., f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut used = 0;
        assert!(
            !geometric_weights::sequence(&[1., bad], &mut used, 1024),
            "accepted weight {bad}"
        );
    }
    // The budget is charged before each lift and comparison.
    let mut used = 0;
    assert!(!geometric_weights::sequence(&[1., 2.], &mut used, 0));
    assert_eq!(used, 0);
    let mut used = 0;
    assert!(!geometric_weights::sequence(&[1., 2.], &mut used, 2));
    assert!(used >= 2);
    let mut used = 0;
    assert!(geometric_weights::sequence(&[1., 2.], &mut used, 5));
    assert_eq!(used, 5);
    // Presaturated budgets fail without reading further weights.
    let mut used = 7;
    assert!(!geometric_weights::tensor(&[vec![1., 1.]], &mut used, 7));
    assert_eq!(used, 7);
}

#[cfg(feature = "codec")]
mod codec_contracts {
    use nurbs_numerics::distance_bounds::DistanceStopReason;
    use value_codec::Serialize;

    #[test]
    fn every_distance_stop_reason_has_a_stable_host_label() {
        for (reason, label) in [
            (DistanceStopReason::Tolerance, "tolerance"),
            (DistanceStopReason::Separated, "separated"),
            (DistanceStopReason::WorkLimit, "work-limit"),
            (DistanceStopReason::PrecisionLimit, "precision-limit"),
            (DistanceStopReason::EmptyDomain, "empty-domain"),
            (DistanceStopReason::DomainWorkLimit, "domain-work-limit"),
        ] {
            assert_eq!(
                reason.to_value(),
                value_codec::json!(label),
                "unexpected label for {reason:?}"
            );
        }
    }
}
