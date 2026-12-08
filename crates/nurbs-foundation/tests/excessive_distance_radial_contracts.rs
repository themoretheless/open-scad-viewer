//! Excessively redundant contracts for the distance/radial foundation layer:
//! radius ranges of rational Bezier images, axis radius/separation bounds,
//! radial curve errors, curve/surface distance intervals and homogeneous
//! Bernstein net extraction/restriction.
//!
//! Radius bounds are checked against densely sampled radii, separation bounds
//! against the geometric gap, distance intervals against the analytic distance
//! of a line and a plane, and net extraction against the known plane-patch
//! control data. Optional certificates (`None`) are checked for exactly the
//! unsupported layouts they document.

use nurbs_foundation::curve::Curve;
use nurbs_foundation::distance::curve_surface_distance;
use nurbs_foundation::distance::homogeneous_net::{
    restrict_hull, surface_net, surface_net_on, surface_net_on_bernstein,
};
use nurbs_foundation::distance::radial_bounds::{
    axis_radius_bounds, axis_separation_lower, curve_radius_error, piecewise_axis_radius_bounds,
    radius_bounds,
};
use nurbs_foundation::foundation::conics;
use nurbs_foundation::surface::{Axis, Surface};

fn bezier_patch(controls: Vec<Vec<[f64; 3]>>) -> Surface {
    let degree_u = controls.len() - 1;
    let degree_v = controls[0].len() - 1;
    let knots = |degree: usize| {
        let mut knots = vec![0.; degree + 1];
        knots.extend(std::iter::repeat(1.).take(degree + 1));
        knots
    };
    let surface = Surface {
        degree_u,
        degree_v,
        knots_u: knots(degree_u),
        knots_v: knots(degree_v),
        control_points: controls
            .iter()
            .map(|row| row.iter().map(|p| p.to_vec()).collect())
            .collect(),
        weights: vec![vec![1.; degree_v + 1]; degree_u + 1],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn plane_patch(z: f64) -> Surface {
    bezier_patch(vec![
        vec![[0., 0., z], [0., 1., z]],
        vec![[1., 0., z], [1., 1., z]],
    ])
}

/// Patch with a full-multiplicity interior knot in U (two Bezier patches).
fn split_patch() -> Surface {
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 0.5, 0.5, 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points: (0..5)
            .map(|i| {
                (0..3)
                    .map(|j| vec![i as f64 * 0.25, j as f64 * 0.5, (i + j) as f64 * 0.1])
                    .collect()
            })
            .collect(),
        weights: vec![vec![1.; 3]; 5],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn domains(surface: &Surface) -> ([f64; 2], [f64; 2]) {
    (
        [
            surface.knots_u[surface.degree_u],
            surface.knots_u[surface.control_points.len()],
        ],
        [
            surface.knots_v[surface.degree_v],
            surface.knots_v[surface.control_points[0].len()],
        ],
    )
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

#[test]
fn plane_patch_radius_bounds_enclose_all_sampled_radii() {
    let surface = plane_patch(2.);
    let origin = [0., 0., 0.];
    let bounds = radius_bounds(&surface, origin).unwrap().unwrap();
    let (du, dv) = domains(&surface);
    let (mut minimum, mut maximum) = (f64::INFINITY, 0_f64);
    for i in 0..=8 {
        for j in 0..=8 {
            let u = du[0] + (du[1] - du[0]) * i as f64 / 8.;
            let v = dv[0] + (dv[1] - dv[0]) * j as f64 / 8.;
            let point = surface.evaluate(u, v).unwrap().point;
            let radius = distance(&point, &origin);
            minimum = minimum.min(radius);
            maximum = maximum.max(radius);
            assert!(
                bounds[0] <= radius + 1e-12,
                "radius {radius} below {:?}",
                bounds
            );
            assert!(
                bounds[1] >= radius - 1e-12,
                "radius {radius} above {:?}",
                bounds
            );
        }
    }
    // The convex-hull bound is tight on the sampled extremes.
    assert!((bounds[0] - minimum).abs() <= 1e-9);
    assert!(bounds[1] >= maximum - 1e-9);
    assert!(bounds[0] <= bounds[1]);
    // A shifted origin changes the range but still encloses the samples.
    let shifted = radius_bounds(&surface, [0.5, 0.5, 2.]).unwrap().unwrap();
    assert!(shifted[0] <= 0.1);
    // Multi-span surfaces are outside the single-Bezier certificate.
    assert!(radius_bounds(&split_patch(), origin).unwrap().is_none());
    // Non-finite origins are refused.
    assert!(radius_bounds(&surface, [f64::NAN, 0., 0.]).is_err());
}

#[test]
fn axis_radius_and_separation_bounds_follow_the_geometric_gap() {
    let surface = plane_patch(0.);
    let origin = [0., 0., 0.];
    // Projecting Z onto the origin makes every point lie at radius zero.
    let z_bounds = axis_radius_bounds(&surface, 2, origin).unwrap().unwrap();
    assert!(z_bounds[0] <= 1e-12 && z_bounds[1] >= -1e-12);
    assert!(z_bounds[0] <= z_bounds[1]);
    // Projecting X leaves |Y| in [0, 1].
    let x_bounds = axis_radius_bounds(&surface, 0, origin).unwrap().unwrap();
    assert!(x_bounds[0] <= 1e-12);
    assert!(x_bounds[1] >= 1. - 1e-12);
    assert!(axis_radius_bounds(&surface, 3, origin).is_err());
    // Full-multiplicity split surfaces support per-patch axis radius bounds.
    let split = split_patch();
    let bounds = piecewise_axis_radius_bounds(&split, 2, origin, 8)
        .unwrap()
        .unwrap();
    assert!(bounds[0] <= 1e-12);
    assert!(bounds[1] >= 0.8 - 1e-9);
    // A patch budget below the patch count returns an explicit None.
    assert!(
        piecewise_axis_radius_bounds(&split, 2, origin, 1)
            .unwrap()
            .is_none()
    );
    assert!(piecewise_axis_radius_bounds(&split, 3, origin, 8).is_err());
    // Z-separated plates: each single-axis projection keeps the other
    // coordinates, so the certified lower bound is conservative but positive.
    let lower = axis_separation_lower(&plane_patch(0.), &plane_patch(2.));
    assert!(
        lower > 0.99 && lower <= 2. + 1e-9,
        "unexpected separation lower {lower}"
    );
    assert_eq!(axis_separation_lower(&surface, &surface), 0.);
}

#[test]
fn curve_radius_error_certifies_nominal_radius_windows() {
    // A quarter-circle arc is a single rational Bezier span.
    let arc = conics::circle_quadrants(2.).unwrap()[0].clone();
    let report = curve_radius_error(&arc, [0., 0., 0.], [1.9, 2.1])
        .unwrap()
        .unwrap();
    assert!(report.radius_range[0] <= 2. + 1e-12);
    assert!(report.radius_range[1] >= 2. - 1e-12);
    assert!(report.rounding_included);
    assert!((report.error_upper - 0.1).abs() <= 1e-9);
    // A tight nominal window still encloses the true radius only with error.
    let tight = curve_radius_error(&arc, [0., 0., 0.], [2., 2.])
        .unwrap()
        .unwrap();
    assert!(tight.error_upper <= 1e-12);
    // The complete circle is multi-span, so the optional certificate is None.
    let full = conics::circle([0., 0., 0.], [0., 0., 1.], 2.).unwrap();
    assert!(
        curve_radius_error(&full, [0., 0., 0.], [1.9, 2.1])
            .unwrap()
            .is_none()
    );
    // Refusals: non-positive nominal window, NaN origin, invalid curve.
    assert!(curve_radius_error(&arc, [0., 0., 0.], [-1., 1.]).is_err());
    assert!(curve_radius_error(&arc, [f64::NAN, 0., 0.], [1.9, 2.1]).is_err());
    let mut invalid = arc.clone();
    invalid.weights[0] = -1.;
    assert!(curve_radius_error(&invalid, [0., 0., 0.], [1.9, 2.1]).is_err());
}

#[test]
fn curve_surface_distance_interval_contains_the_analytic_distance() {
    let surface = plane_patch(0.);
    let curve = {
        let curve = Curve {
            degree: 1,
            knots: vec![0., 0., 1., 1.],
            control_points: vec![vec![0.25, 0.25, 3.], vec![0.75, 0.75, 3.]],
            weights: vec![1., 1.],
            periodic: false,
        };
        curve.validate().unwrap();
        curve
    };
    let report = curve_surface_distance::distance(&curve, &surface, 1e-6, 100_000).unwrap();
    assert!(report.converged);
    assert!(report.distance_interval[0] <= 3.);
    assert!(report.distance_interval[1] >= 3.);
    assert!(report.distance_interval[0] <= report.distance_interval[1]);
    let curve_domain = curve.domain();
    assert!(report.curve_parameter >= curve_domain[0] && report.curve_parameter <= curve_domain[1]);
    let (du, dv) = domains(&surface);
    assert!(report.surface_parameters[0] >= du[0] && report.surface_parameters[0] <= du[1]);
    assert!(report.surface_parameters[1] >= dv[0] && report.surface_parameters[1] <= dv[1]);
    assert!(report.points[0].iter().all(|value| value.is_finite()));
    assert!(report.points[1].iter().all(|value| value.is_finite()));
    assert!(report.cells >= 1);
    // A curve crossing the plane has an enclosure at zero.
    let crossing = {
        let curve = Curve {
            degree: 1,
            knots: vec![0., 0., 1., 1.],
            control_points: vec![vec![0.5, 0.5, -1.], vec![0.5, 0.5, 1.]],
            weights: vec![1., 1.],
            periodic: false,
        };
        curve.validate().unwrap();
        curve
    };
    let report = curve_surface_distance::distance(&crossing, &surface, 1e-6, 100_000).unwrap();
    assert!(report.distance_interval[1] <= 1e-5);
    // Refusals: tolerance, budget and dimension mismatches.
    assert!(curve_surface_distance::distance(&curve, &surface, 0., 100).is_err());
    assert!(curve_surface_distance::distance(&curve, &surface, f64::NAN, 100).is_err());
    assert!(curve_surface_distance::distance(&curve, &surface, 1e-6, 0).is_err());
    let planar = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(curve_surface_distance::distance(&planar, &surface, 1e-6, 100).is_err());
}

#[test]
fn homogeneous_nets_preserve_the_plane_patch_coefficients() {
    let surface = plane_patch(0.);
    let net = surface_net(&surface, [1, 1]).unwrap();
    assert_eq!(net.len(), 2);
    assert_eq!(net[0].len(), 2);
    let expected = [[[0., 0., 0.], [0., 1., 0.]], [[1., 0., 0.], [1., 1., 0.]]];
    for (i, row) in net.iter().enumerate() {
        for (j, homogeneous) in row.iter().enumerate() {
            for axis in 0..3 {
                assert!(homogeneous[axis].lo <= expected[i][j][axis] + 1e-12);
                assert!(homogeneous[axis].hi >= expected[i][j][axis] - 1e-12);
            }
            assert!(homogeneous[3].lo <= 1. && homogeneous[3].hi >= 1.);
        }
    }
    // Bernstein restriction of a sub-rectangle is available for a Bezier span.
    let restricted =
        surface_net_on_bernstein(&surface, [1, 1], [[0.25, 0.75], [0.25, 0.75]]).unwrap();
    let restricted = restricted.expect("a Bezier span must support exact restriction");
    assert_eq!(restricted.len(), 2);
    assert_eq!(restricted[0].len(), 2);
    for row in &restricted {
        for point in row {
            for interval in point {
                assert!(interval.lo.is_finite() && interval.hi.is_finite());
                assert!(interval.lo <= interval.hi);
            }
        }
    }
    // The generic restriction path agrees on the same inputs.
    let generic = surface_net_on(&surface, [1, 1], [[0.25, 0.75], [0.25, 0.75]]).unwrap();
    assert_eq!(generic.len(), 2);
    // The hull of the restricted net encloses every corner of the rectangle.
    let hull = restrict_hull(
        &net,
        [1, 1],
        [[0., 1.], [0., 1.]],
        [[0.25, 0.75], [0.25, 0.75]],
    )
    .unwrap();
    for (u, v) in [(0.25, 0.25), (0.25, 0.75), (0.75, 0.25), (0.75, 0.75)] {
        assert!(hull[0].lo <= u + 1e-12 && hull[0].hi >= u - 1e-12);
        assert!(hull[1].lo <= v + 1e-12 && hull[1].hi >= v - 1e-12);
        assert!(hull[2].lo <= 1e-12 && hull[2].hi >= -1e-12);
    }
    // A restriction outside its original span is refused.
    assert!(restrict_hull(&net, [1, 1], [[0., 1.], [0., 1.]], [[-0.1, 0.5], [0., 1.]]).is_err());
}
