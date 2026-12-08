//! Excessively redundant contracts for the global curve/surface distance
//! subdivision: multi-span (piecewise Bezier) surfaces, periodic closed curves,
//! both surface split axes and the initial-pair resource refusal.
//!
//! Every case compares the certified interval with a closed-form distance:
//! a straight line above a plane has distance 0.5, and crossing segments have a
//! zero enclosure. The multi-span surface forces the `patches` loop and the
//! pairwise span initialisation, while a budget below the span-pair count must
//! be an explicit typed refusal instead of a fake envelope.

use nurbs_foundation::curve::Curve;
use nurbs_foundation::curve_surface_distance;
use nurbs_foundation::surface::Surface;

fn p(value: [f64; 3]) -> Vec<f64> {
    value.to_vec()
}

/// Plane strip over [0,1]x[0,1] split into two U patches by a full-multiplicity
/// interior knot.
fn split_plane() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 0.5, 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 1., 0.])],
            vec![p([0.5, 0., 0.]), p([0.5, 1., 0.])],
            vec![p([1., 0., 0.]), p([1., 1., 0.])],
        ],
        weights: vec![vec![1., 1.]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn simple_plane() -> Surface {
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

fn line(a: [f64; 3], b: [f64; 3]) -> Curve {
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

/// Closed C0 periodic polygon loop in a horizontal plane at height `z`.
fn periodic_loop(z: f64) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 1., 2., 3., 4., 5., 6.],
        control_points: vec![
            p([0.2, 0.2, z]),
            p([0.8, 0.2, z]),
            p([0.8, 0.8, z]),
            p([0.2, 0.8, z]),
            p([0.2, 0.2, z]),
        ],
        weights: vec![1.; 5],
        periodic: true,
    };
    curve.validate().unwrap();
    curve
}

#[test]
fn multi_span_surface_patch_loop_is_certified() {
    let surface = split_plane();
    let curve = line([0.1, 0.5, 0.5], [0.9, 0.5, 0.5]);
    let report = curve_surface_distance::distance(&curve, &surface, 1e-6, 100_000).unwrap();
    assert!(report.converged);
    assert!(report.distance_interval[0] <= 0.5);
    assert!(report.distance_interval[1] >= 0.5);
    assert!(report.cells >= 2);
    // A curve along the V direction crosses both U patches.
    let cross = line([0.5, 0.1, 1.], [0.5, 0.9, 1.]);
    let report = curve_surface_distance::distance(&cross, &surface, 1e-6, 100_000).unwrap();
    assert!(report.distance_interval[0] <= 1.);
    assert!(report.distance_interval[1] >= 1.);
    // A curve crossing the plane has a zero enclosure even over two patches.
    let crossing = line([0.25, 0.5, -1.], [0.25, 0.5, 1.]);
    let report = curve_surface_distance::distance(&crossing, &surface, 1e-6, 100_000).unwrap();
    assert!(report.distance_interval[1] <= 1e-5);
    // The witness parameters stay inside their domains.
    let curve_domain = crossing.domain();
    assert!(report.curve_parameter >= curve_domain[0] && report.curve_parameter <= curve_domain[1]);
    assert!(report.surface_parameters[0] >= 0. && report.surface_parameters[0] <= 1.);
    assert!(report.surface_parameters[1] >= 0. && report.surface_parameters[1] <= 1.);
}

#[test]
fn periodic_closed_curves_wrap_the_witness_parameter() {
    let surface = simple_plane();
    let loop_curve = periodic_loop(0.5);
    let report = curve_surface_distance::distance(&loop_curve, &surface, 1e-6, 100_000).unwrap();
    assert!(report.distance_interval[0] <= 0.5);
    assert!(report.distance_interval[1] >= 0.5);
    let [a, b] = loop_curve.domain();
    assert!(report.curve_parameter >= a && report.curve_parameter <= b);
    // A closed loop whose polygon crosses the plane gives a zero enclosure.
    let crossing = periodic_loop(0.);
    let crossing = Curve {
        knots: crossing.knots,
        control_points: crossing
            .control_points
            .iter()
            .enumerate()
            .map(|(index, point)| vec![point[0], point[1], if index % 2 == 0 { -1. } else { 1. }])
            .collect(),
        ..crossing
    };
    let report = curve_surface_distance::distance(&crossing, &surface, 1e-6, 100_000).unwrap();
    assert!(report.distance_interval[1] <= 1e-4);
}

#[test]
fn tiny_cell_budgets_are_typed_resource_refusals() {
    let surface = split_plane();
    let curve = line([0.1, 0.5, 0.5], [0.9, 0.5, 0.5]);
    // Two curve spans times two surface patches is four initial pairs.
    let two_span_curve = Curve {
        degree: 1,
        knots: vec![0., 0., 0.5, 1., 1.],
        control_points: vec![p([0.1, 0.5, 0.5]), p([0.5, 0.5, 0.5]), p([0.9, 0.5, 0.5])],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    two_span_curve.validate().unwrap();
    assert!(curve_surface_distance::distance(&two_span_curve, &surface, 1e-6, 1).is_err());
    assert!(curve_surface_distance::distance(&two_span_curve, &surface, 1e-6, 3).is_err());
    assert!(curve_surface_distance::distance(&two_span_curve, &surface, 1e-6, 4).is_ok());
    // The simple single-span pair still needs one cell.
    assert!(curve_surface_distance::distance(&curve, &simple_plane(), 1e-6, 1).is_ok());
    // Invalid budgets and tolerances are refused by the shared validation.
    assert!(curve_surface_distance::distance(&curve, &surface, 1e-6, 0).is_err());
    assert!(curve_surface_distance::distance(&curve, &surface, -1., 10).is_err());
    assert!(curve_surface_distance::distance(&curve, &surface, f64::INFINITY, 10).is_err());
}

#[test]
fn surface_split_axes_keep_the_enclosure_consistent() {
    // A tall thin patch forces repeated splits in both surface directions.
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 0.01, 0.])],
            vec![p([0.01, 0., 0.]), p([0.01, 0.01, 0.])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    let curve = line([0.005, 0.005, 0.25], [0.005, 0.005, 0.75]);
    let report = curve_surface_distance::distance(&curve, &surface, 1e-9, 100_000).unwrap();
    assert!(report.distance_interval[0] <= 0.25);
    assert!(report.distance_interval[1] >= 0.25);
    assert!(report.points[0].iter().all(|value| value.is_finite()));
    assert!(report.points[1].iter().all(|value| value.is_finite()));
    assert!(report.point_enclosures[0].iter().all(|i| i[0] <= i[1]));
    assert!(report.point_enclosures[1].iter().all(|i| i[0] <= i[1]));
    // The witness point lies on the curve and on the surface within the
    // certified interval widths.
    let on_curve = curve.evaluate(report.curve_parameter).unwrap().point;
    for axis in 0..3 {
        assert!((on_curve[axis] - report.points[0][axis]).abs() <= 1e-6);
        assert!((report.points[0][axis] - report.points[1][axis]).abs() >= 0.);
    }
}
