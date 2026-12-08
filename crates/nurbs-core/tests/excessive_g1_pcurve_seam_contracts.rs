//! Excessively redundant contracts for G1 whole-pcurve tangent-plane agreement
//! between adjacent surface patches and first-jet rectangle normal bounds.
//!
//! Coplanar neighbours sharing an exact boundary must be tangent within the
//! requested tolerance; an inclined neighbour must exceed the normal chord
//! tolerance while positions still agree.

use nurbs_core::core::curve::Curve;
use nurbs_core::surface::Surface;
use nurbs_core::surface_g1_pcurves::{inspect, rectangle_normal_bounds};
use nurbs_core::surface_g2_pcurves::PcurveSeam;
use nurbs_core::surface_join::Decision;

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn plate(x0: f64, x1: f64, z0: f64, z1: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([x0, 0., z0]), p([x0, 1., z0])],
            vec![p([x1, 0., z1]), p([x1, 1., z1])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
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

fn line3(a: [f64; 3], b: [f64; 3]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![p(a), p(b)],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn seam<'a>(
    shared: &'a Curve,
    left: (&'a Curve, &'a Surface),
    right: (&'a Curve, &'a Surface),
) -> PcurveSeam<'a> {
    PcurveSeam {
        curve: shared,
        pcurves: [left.0, right.0],
        surfaces: [left.1, right.1],
        reversed: [false, false],
    }
}

#[test]
fn coplanar_neighbours_are_tangent_within_tolerance() {
    let left = plate(0., 1., 0., 0.);
    let right = plate(1., 2., 0., 0.);
    let left_pcurve = line2([1., 0.], [1., 1.]);
    let right_pcurve = line2([0., 0.], [0., 1.]);
    let shared = line3([1., 0., 0.], [1., 1., 0.]);
    let report = inspect(
        seam(&shared, (&left_pcurve, &left), (&right_pcurve, &right)),
        1e-9,
        1e-9,
        10_000,
        10_000,
    )
    .unwrap();
    assert_eq!(report.decision, Decision::WithinTolerance);
    assert!(report.regularity_proven);
    let chord = report.normal_chord_upper.expect("normal chord bound");
    assert!(chord <= 1e-9, "chord {chord}");
    assert!(report.work() > 0);
    assert!(report.violation_parameter.is_none());
    // First-jet normals over a rectangle stay unit and +Z.
    let normals = rectangle_normal_bounds(&left, [[0.9, 1.], [0., 1.]], 100).unwrap();
    let normal = normals.normal.expect("normal range");
    assert!(normal[2][0] <= 1. && 1. <= normal[2][1] + 1e-12);
    assert!(normals.cells > 0);
}

#[test]
fn inclined_neighbour_exceeds_and_requests_are_validated() {
    // The right patch rises along X, so its unit normal is tilted.
    let left = plate(0., 1., 0., 0.);
    let right = plate(1., 2., 0., 1.);
    let left_pcurve = line2([1., 0.], [1., 1.]);
    let right_pcurve = line2([0., 0.], [0., 1.]);
    let shared = line3([1., 0., 0.], [1., 1., 0.]);
    // With a generous tolerance the seam is classified but its normal chord
    // bound stays far above zero (the inclined neighbour is not tangent).
    let report = inspect(
        seam(&shared, (&left_pcurve, &left), (&right_pcurve, &right)),
        1e-6,
        0.1,
        10_000,
        10_000,
    )
    .unwrap();
    assert_ne!(report.decision, Decision::WithinTolerance);
    assert!(report.normal_chord_upper.is_none() || report.normal_chord_upper.unwrap() > 1e-3);
    // Validation refusals: out-of-chart pcurve, oversized limits.
    let outside = line2([5., 0.], [5., 1.]);
    assert!(
        inspect(
            seam(&shared, (&outside, &left), (&right_pcurve, &right)),
            1e-9,
            1e-9,
            10_000,
            10_000,
        )
        .is_err()
    );
    assert!(
        inspect(
            seam(&shared, (&left_pcurve, &left), (&right_pcurve, &right)),
            1e-9,
            3.0,
            10_000,
            10_000,
        )
        .is_err()
    );
    assert!(
        inspect(
            seam(&shared, (&left_pcurve, &left), (&right_pcurve, &right)),
            1e-9,
            1e-9,
            100_001,
            10_000,
        )
        .is_err()
    );
}
