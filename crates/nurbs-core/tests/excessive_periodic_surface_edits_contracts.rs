//! Excessively redundant contracts for exact edits of periodic surface axes:
//! wrapped point evaluation, opening the seam into a clamped axis and
//! restricting to a strip in absolute parameter units.
//!
//! The fixture is a valid periodic_u surface with active domain [0,3]; wrapped
//! parameters must reproduce the reduced point, and the opened/restricted
//! surfaces keep the same geometry in absolute parameters.

use nurbs_core::editing::exact_periodic_surface::{
    evaluate_exact_wrapped_surface_point, open_exact_periodic_surface_axis,
    restrict_exact_periodic_surface_axis,
};
use nurbs_core::surface::{Axis, Surface};

const WORK: u64 = 1_000_000;

fn periodic_sheet() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-1., 0., 1., 2., 3., 4.],
        knots_v: vec![0., 0., 1., 1.],
        weights: vec![vec![1.; 2]; 4],
        control_points: [[0., 0.], [1., 0.], [0., 1.], [0., 0.]]
            .into_iter()
            .map(|xy| vec![vec![xy[0], xy[1], 0.], vec![xy[0], xy[1], 1.]])
            .collect(),
        periodic_u: true,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn u_domain(surface: &Surface) -> [f64; 2] {
    [
        surface.knots_u[surface.degree_u],
        surface.knots_u[surface.control_points.len()],
    ]
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

#[test]
fn wrapped_evaluation_matches_the_in_domain_point() {
    let surface = periodic_sheet();
    let [lo, hi] = u_domain(&surface);
    assert_eq!([lo, hi], [0., 3.]);
    let base = evaluate_exact_wrapped_surface_point(&surface, [0.5, 0.5], WORK).unwrap();
    assert!(base.refusal.is_none());
    let wrapped = evaluate_exact_wrapped_surface_point(&surface, [3.5, 0.5], WORK).unwrap();
    assert!(wrapped.refusal.is_none());
    let base_point = base.point.expect("base point");
    let wrapped_point = wrapped.point.expect("wrapped point");
    assert!(distance(&base_point, &wrapped_point) <= 1e-12);
    assert!(wrapped.native_uv.expect("native uv")[0] <= hi);
    // Negative shifts wrap too.
    let negative = evaluate_exact_wrapped_surface_point(&surface, [-2.5, 0.5], WORK).unwrap();
    assert!(
        distance(
            negative.point.expect("negative point").as_slice(),
            base_point.as_slice()
        ) <= 1e-12
    );
    // The V axis is not periodic: outside points are refused.
    assert!(evaluate_exact_wrapped_surface_point(&surface, [0.5, 1.5], WORK).is_err());
    // Non-finite parameters and zero budgets are refused.
    assert!(evaluate_exact_wrapped_surface_point(&surface, [f64::NAN, 0.5], WORK).is_err());
    assert!(evaluate_exact_wrapped_surface_point(&surface, [0.5, 0.5], 0).is_err());
}

#[test]
fn opening_and_restricting_keep_the_sheet_geometry() {
    let surface = periodic_sheet();
    let [lo, hi] = u_domain(&surface);
    let opened = open_exact_periodic_surface_axis(&surface, Axis::U, WORK).unwrap();
    let opened_surface = opened.surface.expect("opened surface").clone();
    opened_surface.validate().unwrap();
    assert!(!opened_surface.periodic_u);
    assert!(opened.work_used > 0);
    assert_eq!(opened_surface.knots_u[opened_surface.degree_u], lo);
    assert_eq!(
        opened_surface.knots_u[opened_surface.control_points.len()],
        hi
    );
    let start = opened_surface.evaluate(lo, 0.5).unwrap().point;
    let end = opened_surface.evaluate(hi, 0.5).unwrap().point;
    assert!(distance(&start, &end) <= 1e-12);
    // A strip in absolute units keeps the authored parameter window.
    let restricted =
        restrict_exact_periodic_surface_axis(&surface, Axis::U, [0.5, 1.5], WORK).unwrap();
    let strip = restricted.surface.expect("restricted surface").clone();
    strip.validate().unwrap();
    assert!(!strip.periodic_u);
    assert_eq!(strip.knots_u[strip.degree_u], 0.5);
    assert_eq!(strip.knots_u[strip.control_points.len()], 1.5);
    for step in 0..=4 {
        let t = 0.5 + step as f64 * 0.25;
        let point = strip.evaluate(t, 0.5).unwrap().point;
        let reference = evaluate_exact_wrapped_surface_point(&surface, [t, 0.5], WORK)
            .unwrap()
            .point
            .expect("reference point");
        assert!(distance(&point, &reference) <= 1e-12, "t {t}");
    }
    // Refusals: invalid interval, budgets.
    assert!(restrict_exact_periodic_surface_axis(&surface, Axis::U, [1.5, 0.5], WORK).is_err());
    assert!(restrict_exact_periodic_surface_axis(&surface, Axis::U, [0.5, 1.5], 0).is_err());
    assert!(open_exact_periodic_surface_axis(&surface, Axis::U, 0).is_err());
}
