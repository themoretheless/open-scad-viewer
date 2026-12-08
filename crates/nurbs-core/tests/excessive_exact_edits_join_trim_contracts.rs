//! Excessively redundant contracts for the exact editing lane, the join
//! continuity classifier and the planar-area Green integrator.
//!
//! Exact edits are checked for geometric invariance against the unchanged
//! source (a second formulation: dense evaluation comparisons), for honest
//! refusal reporting on non-representable requests, and for storage laws
//! (degree change, multiplicity, domain preservation). Joins are checked for
//! the documented decision matrix on smooth, kinked and mismatched inputs.
//! The planar area of a unit square is checked against the analytic value with
//! both orientations and malformed boundaries.

use nurbs_core::core::curve::Curve;
use nurbs_core::editing::exact_degree_reduction;
use nurbs_core::editing::exact_knot_insertion::{elevate_exact, insert, split};
use nurbs_core::editing::exact_knot_removal;
use nurbs_core::editing::rational_gauge;
use nurbs_core::editing::surface_edit;
use nurbs_core::join::curve_join::{self, Decision, Endpoint, Tolerances};
use nurbs_core::surface::{Axis, Surface};
use nurbs_core::trim::planar_area;

const WORK: u64 = 1_000_000;

fn p(v: f64) -> Vec<f64> {
    vec![v]
}

fn cubic_curve() -> Curve {
    let curve = Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        control_points: vec![
            vec![0., 0., 0.],
            vec![1., 2., 0.5],
            vec![2., -1., 1.],
            vec![3., 0., -0.5],
        ],
        weights: vec![1., 1., 1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

/// Same control polygon with non-unit rational weights: exact binary64
/// refinement is not representable for this definition.
fn rational_curve() -> Curve {
    let mut curve = cubic_curve();
    curve.weights = vec![1., 0.5, 2., 1.];
    curve.validate().unwrap();
    curve
}

fn line(a: [f64; 3], b: [f64; 3]) -> Curve {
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

fn bilinear_patch() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 1.], vec![0., 1., 1.]],
            vec![vec![1., 0., 1.], vec![1., 1., 1.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

fn domains(curve: &Curve) -> [f64; 2] {
    curve.domain()
}

fn tolerances() -> Tolerances {
    Tolerances {
        position: 1e-9,
        tangent: 1e-6,
        curvature: 1e-3,
    }
}

#[test]
fn exact_knot_insertion_preserves_the_curve_law() {
    let source = cubic_curve();
    let report = insert(&source, 0.5, 1, WORK).unwrap();
    assert!(report.refusal.is_none());
    assert_eq!(report.inserted, 1);
    assert!(report.work_used > 0);
    let edited = &report.curve;
    edited.validate().unwrap();
    assert_eq!(edited.degree, source.degree);
    assert_eq!(domains(edited), domains(&source));
    assert!(edited.control_points.len() > source.control_points.len());
    for step in 0..=32 {
        let u = step as f64 / 32.;
        assert!(
            distance(
                &source.evaluate(u).unwrap().point,
                &edited.evaluate(u).unwrap().point
            ) <= 1e-12
        );
    }
    // Inserting a second copy at the same parameter stays within multiplicity.
    let twice = insert(&edited, 0.5, 1, WORK).unwrap();
    assert!(twice.refusal.is_none());
    assert_eq!(twice.inserted, 1);
    assert!(twice.curve.validate().is_ok());
    // A non-representable request is an honest refusal, not an approximation.
    let refused = insert(&source, 0.3, 1, WORK).unwrap();
    assert!(refused.refusal.is_some());
    assert_eq!(refused.inserted, 0);
    assert_eq!(refused.curve.control_points, source.control_points);
    assert_eq!(refused.curve.weights, source.weights);
    // Rational non-unit weights make the exact homogeneous refinement
    // unrepresentable in binary64: the source is returned unchanged.
    let rational = rational_curve();
    let refused = insert(&rational, 0.5, 1, WORK).unwrap();
    assert!(refused.refusal.is_some());
    assert_eq!(refused.inserted, 0);
    assert_eq!(refused.curve.weights, rational.weights);
    // Validation refusals are typed errors.
    assert!(insert(&source, 0., 1, WORK).is_err());
    assert!(insert(&source, 1., 1, WORK).is_err());
    assert!(insert(&source, 0.5, 0, WORK).is_err());
    assert!(insert(&source, 0.5, 1, 0).is_err());
    // A periodic source is outside the clamped exact lane.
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
    periodic.validate().unwrap();
    assert!(insert(&periodic, 3., 1, WORK).is_err());
}

#[test]
fn exact_split_elevation_and_reduction_keep_the_law() {
    let source = cubic_curve();
    let report = split(&source, 0.5, WORK).unwrap();
    assert!(report.refusal.is_none());
    let [left, right] = report.pieces.unwrap();
    left.validate().unwrap();
    right.validate().unwrap();
    assert_eq!(left.domain(), [0., 0.5]);
    assert_eq!(right.domain(), [0.5, 1.]);
    let seam_left = left.evaluate(0.5).unwrap().point;
    let seam_right = right.evaluate(0.5).unwrap().point;
    assert!(distance(&seam_left, &seam_right) <= 1e-12);
    for step in 0..=16 {
        let u = 0.5 * step as f64 / 16.;
        assert!(
            distance(
                &source.evaluate(u).unwrap().point,
                &left.evaluate(u).unwrap().point
            ) <= 1e-12
        );
        let u = 0.5 + 0.5 * step as f64 / 16.;
        assert!(
            distance(
                &source.evaluate(u).unwrap().point,
                &right.evaluate(u).unwrap().point
            ) <= 1e-12
        );
    }
    // Split validation.
    assert!(split(&source, 0., WORK).is_err());
    assert!(split(&source, 1., WORK).is_err());
    assert!(split(&source, 0.5, 0).is_err());
    // Exact elevation by one degree preserves the curve and raises the degree.
    let elevated = elevate_exact(&source, 4, WORK).unwrap();
    assert!(elevated.refusal.is_none());
    let elevated_curve = elevated.curve.unwrap();
    elevated_curve.validate().unwrap();
    assert_eq!(elevated_curve.degree, 4);
    for step in 0..=32 {
        let u = step as f64 / 32.;
        assert!(
            distance(
                &source.evaluate(u).unwrap().point,
                &elevated_curve.evaluate(u).unwrap().point
            ) <= 1e-10
        );
    }
    assert!(elevate_exact(&source, 3, WORK).unwrap().refusal.is_none());
    assert!(elevate_exact(&source, 2, WORK).is_err());
    assert!(elevate_exact(&source, 26, WORK).is_err());
    // Rational weights make exact split/elevation unrepresentable: report a
    // refusal instead of an approximate edit.
    let rational = rational_curve();
    assert!(split(&rational, 0.5, WORK).unwrap().refusal.is_some());
    assert!(elevate_exact(&rational, 4, WORK).unwrap().refusal.is_some());
    // A genuinely cubic curve cannot be reduced; an elevated line can.
    let reduce_cubic = exact_degree_reduction::reduce(&source, WORK).unwrap();
    assert!(reduce_cubic.refusal.is_some());
    assert!(!reduce_cubic.reduced);
    let elevated_line = elevate_exact(&line([0., 0., 0.], [1., 1., 1.]), 2, WORK)
        .unwrap()
        .curve
        .unwrap();
    let restored = exact_degree_reduction::reduce(&elevated_line, WORK).unwrap();
    assert!(restored.refusal.is_none());
    assert!(restored.reduced);
    for step in 0..=16 {
        let u = step as f64 / 16.;
        assert!(
            distance(
                &elevated_line.evaluate(u).unwrap().point,
                &restored.curve.evaluate(u).unwrap().point
            ) <= 1e-12
        );
    }
}

#[test]
fn exact_knot_removal_round_trips_an_inserted_knot() {
    let source = cubic_curve();
    let inserted = insert(&source, 0.5, 1, WORK).unwrap().curve;
    let report = exact_knot_removal::remove(&inserted, 0.5, WORK).unwrap();
    assert!(report.refusal.is_none());
    assert!(report.removed);
    report.curve.validate().unwrap();
    for step in 0..=32 {
        let u = step as f64 / 32.;
        assert!(
            distance(
                &source.evaluate(u).unwrap().point,
                &report.curve.evaluate(u).unwrap().point
            ) <= 1e-12
        );
    }
    // Removing a knot that is not present is a typed input refusal.
    assert!(exact_knot_removal::remove(&source, 0.25, WORK).is_err());
    // Validation refusals.
    assert!(exact_knot_removal::remove(&source, 0., WORK).is_err());
    assert!(exact_knot_removal::remove(&source, 0.5, 0).is_err());
}

#[test]
fn surface_edits_preserve_points_and_split_coverage() {
    let source = bilinear_patch();
    let inserted = surface_edit::insert(&source, Axis::U, 0.5, 1).unwrap();
    inserted.validate().unwrap();
    assert_eq!(inserted.degree_u, source.degree_u);
    assert!(inserted.control_points.len() > source.control_points.len());
    for i in 0..=8 {
        for j in 0..=8 {
            let u = i as f64 / 8.;
            let v = j as f64 / 8.;
            assert!(
                distance(
                    &source.evaluate(u, v).unwrap().point,
                    &inserted.evaluate(u, v).unwrap().point
                ) <= 1e-12
            );
        }
    }
    let elevated = surface_edit::elevate(&source, Axis::V, 2).unwrap();
    elevated.validate().unwrap();
    assert_eq!(elevated.degree_v, 2);
    for i in 0..=4 {
        for j in 0..=4 {
            let u = i as f64 / 4.;
            let v = j as f64 / 4.;
            assert!(
                distance(
                    &source.evaluate(u, v).unwrap().point,
                    &elevated.evaluate(u, v).unwrap().point
                ) <= 1e-12
            );
        }
    }
    let [left, right] = surface_edit::split(&source, Axis::U, 0.5).unwrap();
    left.validate().unwrap();
    right.validate().unwrap();
    for i in 0..=4 {
        for j in 0..=4 {
            let v = j as f64 / 4.;
            let u = 0.5 * i as f64 / 4.;
            assert!(
                distance(
                    &source.evaluate(u, v).unwrap().point,
                    &left.evaluate(u, v).unwrap().point
                ) <= 1e-12
            );
            let u = 0.5 + 0.5 * i as f64 / 4.;
            assert!(
                distance(
                    &source.evaluate(u, v).unwrap().point,
                    &right.evaluate(u, v).unwrap().point
                ) <= 1e-12
            );
        }
    }
    assert!(surface_edit::split(&source, Axis::U, 0.).is_err());
    assert!(surface_edit::split(&source, Axis::V, 1.).is_err());
    assert!(surface_edit::split(&source, Axis::U, f64::NAN).is_err());
}

#[test]
fn rational_gauge_scales_weights_by_an_exact_power_of_two() {
    let source = cubic_curve();
    let report = rational_gauge::normalize_curve(&source).unwrap();
    assert!(report.refusal.is_none());
    let normalized = report.geometry.unwrap();
    normalized.validate().unwrap();
    assert_eq!(normalized.control_points, source.control_points);
    assert_eq!(normalized.knots, source.knots);
    let max = normalized.weights.iter().copied().fold(0., f64::max);
    assert!((1. ..2.).contains(&max), "max weight {max}");
    for step in 0..=16 {
        let u = step as f64 / 16.;
        assert!(
            distance(
                &source.evaluate(u).unwrap().point,
                &normalized.evaluate(u).unwrap().point
            ) <= 1e-12
        );
    }
    // Each accepted gauge keeps the evaluated rational law.
    let scaled = rational_gauge::curve(&source, -3).unwrap();
    assert!(scaled.refusal.is_none());
    let scaled = scaled.geometry.unwrap();
    for step in 0..=16 {
        let u = step as f64 / 16.;
        assert!(
            distance(
                &source.evaluate(u).unwrap().point,
                &scaled.evaluate(u).unwrap().point
            ) <= 1e-12
        );
    }
    // Exponents outside [-79, 79] are refused by validation.
    assert!(rational_gauge::curve(&source, 80).is_err());
    assert!(rational_gauge::curve(&source, -80).is_err());
    // A gauge that would push a weight out of the positive range refuses
    // without emitting a partial geometry.
    let heavy = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 1.]],
        weights: vec![1e12, 1e12],
        periodic: false,
    };
    heavy.validate().unwrap();
    let overflow = rational_gauge::curve(&heavy, 79).unwrap();
    assert!(overflow.refusal.is_some());
    assert!(overflow.geometry.is_none());
    // Surface gauge validation and law preservation.
    let surface = bilinear_patch();
    let surface_report = rational_gauge::normalize_surface(&surface).unwrap();
    assert!(surface_report.refusal.is_none());
    let normalized_surface = surface_report.geometry.unwrap();
    normalized_surface.validate().unwrap();
    for i in 0..=4 {
        for j in 0..=4 {
            let u = i as f64 / 4.;
            let v = j as f64 / 4.;
            assert!(
                distance(
                    &surface.evaluate(u, v).unwrap().point,
                    &normalized_surface.evaluate(u, v).unwrap().point
                ) <= 1e-12
            );
        }
    }
}

#[test]
fn join_inspect_classifies_smooth_and_kinked_endpoints() {
    let first = line([0., 0., 0.], [1., 0., 0.]);
    let second = line([1., 0., 0.], [2., 0., 0.]);
    let report = curve_join::inspect(
        &first,
        Endpoint::End,
        &second,
        Endpoint::Start,
        tolerances(),
    )
    .unwrap();
    assert_eq!(report.g0, Decision::WithinTolerance);
    assert_eq!(report.g1, Decision::WithinTolerance);
    assert!(matches!(
        report.g2,
        Decision::RegularityUnproven | Decision::WithinTolerance
    ));
    assert!(report.position_error[0] <= report.position_error[1]);
    // A right-angle kink keeps G0 but fails the tangent bound.
    let kinked = line([1., 0., 0.], [1., 1., 0.]);
    let report = curve_join::inspect(
        &first,
        Endpoint::End,
        &kinked,
        Endpoint::Start,
        tolerances(),
    )
    .unwrap();
    assert_eq!(report.g0, Decision::WithinTolerance);
    assert_eq!(report.g1, Decision::ExceedsTolerance);
    // A separated pair fails G0.
    let separated = line([3., 0., 0.], [4., 0., 0.]);
    let report = curve_join::inspect(
        &first,
        Endpoint::End,
        &separated,
        Endpoint::Start,
        tolerances(),
    )
    .unwrap();
    assert_eq!(report.g0, Decision::ExceedsTolerance);
    // A zero curvature tolerance is valid (nonnegative bounds are allowed).
    let zero_curvature = Tolerances {
        position: 1e-9,
        tangent: 1e-6,
        curvature: 0.,
    };
    assert!(
        curve_join::inspect(
            &first,
            Endpoint::End,
            &second,
            Endpoint::Start,
            zero_curvature
        )
        .is_ok()
    );
    // Dimension mismatches and invalid tolerances are typed refusals.
    let planar = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(
        curve_join::inspect(
            &first,
            Endpoint::End,
            &planar,
            Endpoint::Start,
            tolerances()
        )
        .is_err()
    );
    for bad in [
        Tolerances {
            position: -1.,
            tangent: 1e-6,
            curvature: 1e-3,
        },
        Tolerances {
            position: 1e-9,
            tangent: f64::NAN,
            curvature: 1e-3,
        },
    ] {
        assert!(curve_join::inspect(&first, Endpoint::End, &second, Endpoint::Start, bad).is_err());
    }
}

#[test]
fn planar_area_measures_a_unit_square_with_both_orientations() {
    let loop_curves = square_loop();
    let report = planar_area::measure(&loop_curves, 1e-9, 100_000).unwrap();
    assert!(report.converged);
    assert!(report.cells >= 1);
    assert!(report.area_interval_mm2[0] <= 1.);
    assert!(report.area_interval_mm2[1] >= 1.);
    assert!(!report.reason.is_empty());
    // Reversed orientation yields the negated signed area.
    let reversed: Vec<Curve> = square_loop()
        .into_iter()
        .rev()
        .map(|curve| {
            let mut curve = curve;
            curve.control_points.reverse();
            curve.weights.reverse();
            curve.validate().unwrap();
            curve
        })
        .collect();
    let report = planar_area::measure(&reversed, 1e-9, 100_000).unwrap();
    assert!(report.area_interval_mm2[0] <= -1.);
    assert!(report.area_interval_mm2[1] >= -1.);
    // An open chain has no proven exact loop joins.
    let open = vec![line2([0., 0.], [1., 0.]), line2([1., 0.], [1., 1.])];
    assert!(planar_area::measure(&open, 1e-9, 100_000).is_err());
    // Validation refusals.
    assert!(planar_area::measure(&loop_curves, 0., 100).is_err());
    assert!(planar_area::measure(&loop_curves, 1e-9, 0).is_err());
    assert!(planar_area::measure(&[], 1e-9, 100).is_err());
    // A scaled square has a squared area law.
    let scaled: Vec<Curve> = square_loop()
        .into_iter()
        .map(|mut curve| {
            for point in &mut curve.control_points {
                point[0] *= 3.;
                point[1] *= 3.;
            }
            curve.validate().unwrap();
            curve
        })
        .collect();
    let report = planar_area::measure(&scaled, 1e-6, 100_000).unwrap();
    assert!(report.area_interval_mm2[0] <= 9.);
    assert!(report.area_interval_mm2[1] >= 9.);
    // Unused helper keeps the crate's `p` test utility referenced.
    let _ = p(1.);
}
