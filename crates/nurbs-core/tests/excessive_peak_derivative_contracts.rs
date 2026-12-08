//! Excessively redundant contracts for peak axial speed/acceleration/jerk
//! enclosures and their maximizer locations.
//!
//! A unit-speed line has peak speed one and zero higher derivatives; the
//! quadratic y=t^2 has peak axial speed two and constant acceleration two.

use nurbs_core::core::curve::Curve;
use nurbs_core::curve_measure::{
    directional_peak_acceleration, directional_peak_jerk, directional_peak_speed,
    locate_directional_peak_acceleration, locate_directional_peak_jerk,
    locate_directional_peak_speed,
};

const WORK: usize = 10_000;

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

fn parabola() -> Curve {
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

fn assert_contains(bounds: [f64; 2], expected: f64, tolerance: f64, what: &str) {
    assert!(
        bounds[0] <= expected + tolerance && expected - tolerance <= bounds[1],
        "{what}: {expected} not in {bounds:?}"
    );
}

#[test]
fn peak_derivatives_match_the_closed_forms() {
    let line = line2([0., 0.], [1., 0.]);
    let speed = directional_peak_speed(&line, [0., 1.], &[1., 0.], 1e-6, WORK).unwrap();
    assert_contains(speed.bounds, 1., 1e-6, "line peak speed");
    assert!(speed.cells > 0);
    let acceleration =
        directional_peak_acceleration(&line, [0., 1.], &[1., 0.], 1e-6, WORK).unwrap();
    assert_contains(acceleration.bounds, 0., 1e-6, "line acceleration");
    let jerk = directional_peak_jerk(&line, [0., 1.], &[1., 0.], 1e-6, WORK).unwrap();
    assert_contains(jerk.bounds, 0., 1e-6, "line jerk");
    // Quadratic y = t^2: dy/dt peaks at 2, d2y/dt2 is constant 2, jerk 0.
    let parabola = parabola();
    let speed = directional_peak_speed(&parabola, [0., 1.], &[0., 1.], 1e-6, WORK).unwrap();
    assert_contains(speed.bounds, 2., 1e-6, "parabola peak speed");
    let acceleration =
        directional_peak_acceleration(&parabola, [0., 1.], &[0., 1.], 1e-6, WORK).unwrap();
    assert_contains(acceleration.bounds, 2., 1e-6, "parabola acceleration");
    let jerk = directional_peak_jerk(&parabola, [0., 1.], &[0., 1.], 1e-6, WORK).unwrap();
    assert_contains(jerk.bounds, 0., 1e-6, "parabola jerk");
    // Refusals: invalid tolerances, budgets and zero direction.
    assert!(directional_peak_speed(&line, [0., 1.], &[1., 0.], 0., WORK).is_err());
    assert!(directional_peak_speed(&line, [0., 1.], &[1., 0.], 1e-6, 0).is_err());
    assert!(directional_peak_speed(&line, [0., 1.], &[0., 0.], 1e-6, WORK).is_err());
}

#[test]
fn peak_locations_cover_the_maximizers() {
    let line = line2([0., 0.], [1., 0.]);
    // Every parameter of the line attains peak speed one.
    let located =
        locate_directional_peak_speed(&line, [0., 1.], &[1., 0.], 1e-6, 1e-6, WORK).unwrap();
    assert_contains(located.peak.bounds, 1., 1e-6, "located line speed");
    assert!(!located.parameter_intervals.is_empty());
    let covered = located
        .parameter_intervals
        .iter()
        .any(|interval| interval[0] <= 1e-9 && 1. - 1e-9 <= interval[1]);
    assert!(covered, "constant-speed line must cover the whole window");
    // The parabola's constant acceleration two is attained everywhere.
    let parabola = parabola();
    let located =
        locate_directional_peak_acceleration(&parabola, [0., 1.], &[0., 1.], 1e-6, 1e-6, WORK)
            .unwrap();
    assert_contains(located.peak.bounds, 2., 1e-6, "located acceleration");
    assert!(!located.parameter_intervals.is_empty());
    // Jerk locations are explicit (possibly empty for exact zero jerk).
    let located =
        locate_directional_peak_jerk(&parabola, [0., 1.], &[0., 1.], 1e-6, 1e-6, WORK).unwrap();
    assert_contains(located.peak.bounds, 0., 1e-6, "located jerk");
    // Refusals: invalid parameter tolerance and zero budget.
    assert!(locate_directional_peak_speed(&line, [0., 1.], &[1., 0.], 1e-6, 0., WORK).is_err());
    assert!(locate_directional_peak_speed(&line, [0., 1.], &[1., 0.], 1e-6, 1e-6, 0).is_err());
}
