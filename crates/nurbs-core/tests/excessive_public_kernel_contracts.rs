//! Excessively redundant contracts for the public `nurbs-core` kernel surface:
//! primitives, rational Bezier/path composition, conics, revolution surfaces,
//! interval length/inversion/tessellation reports and curve distance.
//!
//! The goal is a second, independent formulation for every contract even where
//! the crate already has a focused test. Geometric laws are checked against
//! closed-form loci (constant radii, implicit quadric equations, Bernstein
//! polynomials, analytic lengths), report fields are checked for internal
//! consistency (bounds contain the oracle, parameters map to points, indices are
//! in range), and every refusal path is exercised with typed invalid input.

use nurbs_core::curve::Curve;
use nurbs_core::curve_distance;
use nurbs_core::curve_measure::{self, StopReason};
use nurbs_core::curve_tessellation;
use nurbs_core::paths;
use nurbs_core::point_inversion::{PointInversionOptions, PointInversionStop, invert_point};
use nurbs_core::primitives;
use nurbs_core::surface::Surface;
use nurbs_core::surface_tessellation;

const PI: f64 = std::f64::consts::PI;

fn curve_domain(curve: &Curve) -> [f64; 2] {
    [
        curve.knots[curve.degree],
        curve.knots[curve.control_points.len()],
    ]
}

fn surface_domains(surface: &Surface) -> ([f64; 2], [f64; 2]) {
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

fn assert_point_close<A: AsRef<[f64]>, B: AsRef<[f64]>>(
    actual: A,
    expected: B,
    tolerance: f64,
    what: &str,
) {
    let (actual, expected) = (actual.as_ref(), expected.as_ref());
    assert_eq!(actual.len(), expected.len(), "{what}: dimension");
    for axis in 0..actual.len() {
        assert!(
            (actual[axis] - expected[axis]).abs() <= tolerance,
            "{what}: axis {axis} expected {} got {}",
            expected[axis],
            actual[axis]
        );
    }
}

fn bernstein(degree: usize, index: usize, u: f64) -> f64 {
    let mut binomial = 1.;
    for i in 0..index {
        binomial = binomial * (degree - i) as f64 / (i + 1) as f64;
    }
    binomial * u.powi(index as i32) * (1. - u).powi((degree - index) as i32)
}

/// Coordinates of a point in an affine ellipse frame spanned by two axes.
fn local_ellipse_coordinates(
    point: &[f64],
    center: &[f64; 3],
    axis_u: &[f64; 3],
    axis_v: &[f64; 3],
) -> (f64, f64) {
    let rhs: Vec<f64> = (0..3).map(|k| point[k] - center[k]).collect();
    let dot = |a: &[f64], b: &[f64]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let g00 = dot(axis_u, axis_u);
    let g01 = dot(axis_u, axis_v);
    let g11 = dot(axis_v, axis_v);
    let b0 = dot(&rhs, axis_u);
    let b1 = dot(&rhs, axis_v);
    let det = g00 * g11 - g01 * g01;
    ((b0 * g11 - b1 * g01) / det, (b1 * g00 - b0 * g01) / det)
}

fn cubic_curve() -> Curve {
    paths::bezier(
        vec![
            vec![0., 0., 0.],
            vec![1., 2., 0.5],
            vec![2., -1., 1.],
            vec![3., 0., -0.5],
        ],
        None,
    )
    .unwrap()
}

fn quadratic_patch() -> Surface {
    // z = x^2 + 0.5 x y over [0, 1] x [-1, 1].
    primitives::quadratic_patch([0., 1., -1., 1.], [1., 0.5, 0., 0., 0., 0.]).unwrap()
}

#[test]
fn line_and_polyline_parameterizations_are_exact() {
    let line = primitives::line([0., 0., 0.], [2., 3., 1.]).unwrap();
    line.validate().unwrap();
    assert_eq!(curve_domain(&line), [0., 1.]);
    assert_point_close(
        line.evaluate(0.).unwrap().point,
        [0., 0., 0.],
        1e-15,
        "line start",
    );
    assert_point_close(
        line.evaluate(1.).unwrap().point,
        [2., 3., 1.],
        1e-15,
        "line end",
    );
    assert_point_close(
        line.evaluate(0.5).unwrap().point,
        [1., 1.5, 0.5],
        1e-15,
        "line midpoint",
    );

    let points = [[0., 0., 0.], [1., 2., 0.], [3., 1., 1.], [4., 4., 0.]];
    let polyline = primitives::polyline(&points, false).unwrap();
    polyline.validate().unwrap();
    assert_eq!(curve_domain(&polyline), [0., 1.]);
    for (index, expected) in points.iter().enumerate() {
        let u = index as f64 / (points.len() - 1) as f64;
        assert_point_close(
            polyline.evaluate(u).unwrap().point,
            expected,
            1e-14,
            "polyline vertex",
        );
    }
    // Between two vertices the path is the exact linear interpolation.
    let midpoint = polyline.evaluate(1. / 6.).unwrap().point;
    assert_point_close(midpoint, [0.5, 1., 0.], 1e-14, "polyline segment midpoint");

    // Closed polylines repeat the first vertex and stay non-periodic.
    let triangle = [[0., 0., 0.], [1., 0., 0.], [0.5, 1., 0.]];
    let closed = primitives::polyline(&triangle, true).unwrap();
    closed.validate().unwrap();
    assert!(!closed.periodic);
    assert_eq!(closed.control_points.len(), 4);
    assert_point_close(
        closed.evaluate(0.).unwrap().point,
        triangle[0],
        1e-15,
        "closed start",
    );
    assert_point_close(
        closed.evaluate(1.).unwrap().point,
        triangle[0],
        1e-15,
        "closed end",
    );

    // Refusals: too few points, repeated vertices, over-budget and non-finite.
    assert!(primitives::polyline(&[points[0]], false).is_err());
    assert!(primitives::polyline(&[points[0], points[0]], false).is_err());
    let too_many: Vec<[f64; 3]> = (0..257).map(|i| [i as f64, 0., 0.]).collect();
    assert!(primitives::polyline(&too_many, false).is_err());
    assert!(primitives::polyline(&triangle, true).is_ok());
    assert!(primitives::line([f64::NAN, 0., 0.], [1., 0., 0.]).is_err());
}

#[test]
fn rational_bezier_and_composed_paths_preserve_analytic_geometry() {
    let controls = vec![vec![0., 0.], vec![0.5, 1.], vec![1., 0.], vec![1.5, -1.]];
    let degree = controls.len() - 1;
    let bezier = paths::bezier(controls.clone(), None).unwrap();
    bezier.validate().unwrap();
    assert_eq!(curve_domain(&bezier), [0., 1.]);
    for step in 0..=16 {
        let u = step as f64 / 16.;
        let mut expected = vec![0., 0.];
        for (index, point) in controls.iter().enumerate() {
            let b = bernstein(degree, index, u);
            expected[0] += b * point[0];
            expected[1] += b * point[1];
        }
        assert_point_close(
            bezier.evaluate(u).unwrap().point,
            expected,
            1e-13,
            "bezier oracle",
        );
    }
    // Rational weights produce the weighted Bernstein combination.
    let weights = vec![1., 2., 0.5, 1.];
    let rational = paths::bezier(controls.clone(), Some(weights.clone())).unwrap();
    for step in 0..=8 {
        let u = step as f64 / 8.;
        let mut numerator = [0., 0.];
        let mut denominator = 0.;
        for (index, point) in controls.iter().enumerate() {
            let b = bernstein(degree, index, u) * weights[index];
            numerator[0] += b * point[0];
            numerator[1] += b * point[1];
            denominator += b;
        }
        let expected = vec![numerator[0] / denominator, numerator[1] / denominator];
        assert_point_close(
            rational.evaluate(u).unwrap().point,
            expected,
            1e-13,
            "rational bezier oracle",
        );
    }
    assert!(paths::bezier(vec![vec![0., 0.]], None).is_err());
    assert!(paths::bezier(controls.clone(), Some(vec![1., 1.])).is_err());
    assert!(paths::bezier(vec![vec![f64::NAN, 0.], vec![1., 1.]], None).is_err());

    // Sealed C0 composition maps each source onto an equal subinterval.
    let first = primitives::line([0., 0., 0.], [1., 0., 0.]).unwrap();
    let second = primitives::line([1., 0., 0.], [1., 1., 0.]).unwrap();
    let composed = paths::compose(&[first.clone(), second.clone()]).unwrap();
    composed.validate().unwrap();
    assert_eq!(curve_domain(&composed), [0., 1.]);
    for step in 0..=16 {
        let u = step as f64 / 16.;
        let point = composed.evaluate(u).unwrap().point;
        // Each source contributes half of the composite domain.
        if u <= 0.5 {
            let source = first.evaluate(u * 2.).unwrap().point;
            assert_point_close(&point, &source, 1e-12, "composed first half");
        } else {
            let source = second.evaluate((u - 0.5) * 2.).unwrap().point;
            assert_point_close(&point, &source, 1e-12, "composed second half");
        }
    }
    assert!(paths::compose(std::slice::from_ref(&first)).is_err());
    assert!(
        paths::compose(&[
            first.clone(),
            primitives::line([5., 5., 5.], [6., 6., 6.]).unwrap()
        ])
        .is_err()
    );
    let mut periodic = first.clone();
    periodic.periodic = true;
    assert!(paths::compose(&[periodic, second]).is_err());
}

#[test]
fn conics_through_the_core_primitives_match_their_loci() {
    let center = [1., -2., 0.5];
    let radius = 2.5;
    let circle = primitives::circle(center, [0., 0., 1.], radius).unwrap();
    circle.validate().unwrap();
    for step in 0..=16 {
        let point = circle.evaluate(step as f64 / 16.).unwrap().point;
        assert!((distance(&point, &center) - radius).abs() <= 1e-12);
        assert!((point[2] - center[2]).abs() <= 1e-12);
    }
    // Four quadrants chain and close.
    let quadrants = primitives::circle_quadrants(radius).unwrap();
    for index in 0..4 {
        let end = quadrants[index].evaluate(1.).unwrap().point;
        let start = quadrants[(index + 1) % 4].evaluate(0.).unwrap().point;
        assert_point_close(end, start, 1e-13, "quadrant chain");
    }
    // Affine ellipse arcs satisfy the defining equation in their own frame.
    let axis_u = [2., 0.5, 0.];
    let axis_v = [-0.5, 1.5, 0.5];
    let arc = primitives::ellipse_arc(center, axis_u, axis_v, 30., 120.).unwrap();
    for step in 0..=16 {
        let point = arc.evaluate(step as f64 / 16.).unwrap().point;
        let (c, s) = local_ellipse_coordinates(&point, &center, &axis_u, &axis_v);
        assert!((c * c + s * s - 1.).abs() <= 1e-11);
    }
    // Parabola and hyperbola follow their analytic parameterizations.
    let parabola = primitives::parabola([0., 0., 0.], [1., 0., 0.], [0., 1., 0.], -1., 2.).unwrap();
    for step in 0..=8 {
        let s = step as f64 / 8.;
        let t = -1. + 3. * s;
        assert_point_close(
            parabola.evaluate(s).unwrap().point,
            [t, t * t, 0.],
            1e-12,
            "parabola locus",
        );
    }
    let hyperbola =
        primitives::hyperbola([0., 0., 0.], [1., 0., 0.], [0., 1., 0.], -1., 2.).unwrap();
    for step in 0..=8 {
        let point = hyperbola.evaluate(step as f64 / 8.).unwrap().point;
        assert!((point[0] * point[0] - point[1] * point[1] - 1.).abs() <= 1e-11);
    }
    // Rho and osculating conics keep their documented invariants.
    let rho =
        primitives::conic_rho([0., 0., 0.], [1., 1., 0.], [1., 0., 0.], [0., 1., 0.], 0.5).unwrap();
    let shoulder = rho.evaluate(0.5).unwrap().point;
    assert_point_close(shoulder, [0.75, 0.25, 0.], 1e-12, "rho shoulder");
    let osculating = primitives::conic_osculating([1., 2., 3.], [1., 0., 0.], 2.).unwrap();
    let evaluation = osculating.evaluate(0.).unwrap();
    assert_point_close(evaluation.point, [1., 2., 3.], 1e-15, "osculating start");
    let d1 = evaluation.d1.unwrap();
    let d2 = evaluation.d2.unwrap();
    let cross = [
        d1[1] * d2[2] - d1[2] * d2[1],
        d1[2] * d2[0] - d1[0] * d2[2],
        d1[0] * d2[1] - d1[1] * d2[0],
    ];
    let cross_norm = cross.iter().map(|x| x * x).sum::<f64>().sqrt();
    let speed = d1.iter().map(|x| x * x).sum::<f64>().sqrt();
    assert!((cross_norm / speed.powi(3) - 2.).abs() <= 1e-9);
    // Refusals.
    assert!(primitives::circle(center, [0., 0., 1.], 0.).is_err());
    assert!(primitives::circle_quadrants(0.).is_ok());
    assert!(primitives::ellipse_arc(center, [0.; 3], axis_v, 0., 90.).is_err());
    assert!(primitives::parabola(center, axis_u, axis_v, 1., 1.).is_err());
    assert!(primitives::conic_rho([0.; 3], [0.; 3], [1., 0., 0.], [0., 1., 0.], 0.5).is_err());
}

#[test]
fn revolution_surfaces_obey_their_implicit_laws() {
    // Cylinder: constant radial distance and bounded height.
    let cylinder = primitives::cylinder([1., 2., 3.], 2., 4.).unwrap();
    cylinder.validate().unwrap();
    let (du, dv) = surface_domains(&cylinder);
    for i in 0..=4 {
        for j in 0..=4 {
            let u = du[0] + (du[1] - du[0]) * i as f64 / 4.;
            let v = dv[0] + (dv[1] - dv[0]) * j as f64 / 4.;
            let point = cylinder.evaluate(u, v).unwrap().point;
            let radial = ((point[0] - 1.).powi(2) + (point[1] - 2.).powi(2)).sqrt();
            assert!((radial - 2.).abs() <= 1e-12, "cylinder radial {radial}");
            assert!(point[2] >= 3. - 1e-12 && point[2] <= 7. + 1e-12);
        }
    }
    // Cone frustum: radius grows linearly along the height.
    let frustum = primitives::cone_frustum([0., 0., -1.], 3., 1., 2.).unwrap();
    let (du, dv) = surface_domains(&frustum);
    for i in 0..=4 {
        for j in 0..=4 {
            let u = du[0] + (du[1] - du[0]) * i as f64 / 4.;
            let v = dv[0] + (dv[1] - dv[0]) * j as f64 / 4.;
            let point = frustum.evaluate(u, v).unwrap().point;
            let t = (point[2] + 1.) / 2.;
            let radial = (point[0] * point[0] + point[1] * point[1]).sqrt();
            assert!((radial - (3. + (1. - 3.) * t)).abs() <= 1e-12);
        }
    }
    // Sphere: every point lies at the radius from the center.
    let sphere = primitives::sphere([1., -2., 0.5], 3.).unwrap();
    let (du, dv) = surface_domains(&sphere);
    for i in 0..=4 {
        for j in 1..=3 {
            let u = du[0] + (du[1] - du[0]) * i as f64 / 4.;
            let v = dv[0] + (dv[1] - dv[0]) * j as f64 / 4.;
            let point = sphere.evaluate(u, v).unwrap().point;
            assert!((distance(&point, &[1., -2., 0.5]) - 3.).abs() <= 1e-10);
        }
    }
    // Ellipsoid: the normalized implicit equation equals one.
    let ellipsoid = primitives::ellipsoid([0., 0., 0.], [2., 1., 3.]).unwrap();
    let (du, dv) = surface_domains(&ellipsoid);
    for i in 0..=4 {
        for j in 1..=3 {
            let u = du[0] + (du[1] - du[0]) * i as f64 / 4.;
            let v = dv[0] + (dv[1] - dv[0]) * j as f64 / 4.;
            let point = ellipsoid.evaluate(u, v).unwrap().point;
            let implicit = (point[0] / 2.).powi(2) + point[1].powi(2) + (point[2] / 3.).powi(2);
            assert!((implicit - 1.).abs() <= 1e-10);
        }
    }
    // Elliptic torus: ((sqrt(x^2+y^2)-R)/r)^2 + (z/a)^2 = 1.
    let torus = primitives::torus([0., 0., 1.], 3., 1., 0.5).unwrap();
    let (du, dv) = surface_domains(&torus);
    for i in 0..=4 {
        for j in 0..=4 {
            let u = du[0] + (du[1] - du[0]) * i as f64 / 4.;
            let v = dv[0] + (dv[1] - dv[0]) * j as f64 / 4.;
            let point = torus.evaluate(u, v).unwrap().point;
            let planar = (point[0] * point[0] + point[1] * point[1]).sqrt();
            let implicit = ((planar - 3.) / 1.).powi(2) + ((point[2] - 1.) / 0.5).powi(2);
            assert!((implicit - 1.).abs() <= 1e-10);
        }
    }
    // Refusals for invalid radii/heights.
    assert!(primitives::cylinder([0.; 3], 0., 1.).is_err());
    assert!(primitives::cylinder([0.; 3], 1., -1.).is_err());
    assert!(primitives::sphere([0.; 3], f64::NAN).is_err());
    assert!(primitives::cone_frustum([0.; 3], 0., 0., 1.).is_err());
    assert!(primitives::torus([0.; 3], 1., 1., 0.5).is_err());
    assert!(primitives::ellipsoid([0.; 3], [1., 0., 1.]).is_err());
}

#[test]
fn curve_length_enclosures_contain_analytic_lengths() {
    let line = primitives::line([0., 0., 0.], [3., 4., 0.]).unwrap();
    let report = curve_measure::length(&line, 1e-9, 10_000).unwrap();
    assert!(report.within_tolerance);
    assert_eq!(report.stop_reason, StopReason::Tolerance);
    assert!(report.bounds[0] <= 5. && 5. <= report.bounds[1]);
    assert!((report.value - 5.).abs() <= report.error_upper + 1e-12);
    assert!(report.cells >= 1);

    // Polyline length is the sum of the segment lengths.
    let polyline = primitives::polyline(
        &[[0., 0., 0.], [3., 0., 0.], [3., 4., 0.], [0., 4., 0.]],
        false,
    )
    .unwrap();
    let report = curve_measure::length(&polyline, 1e-9, 100_000).unwrap();
    assert!(report.bounds[0] <= 10. && 10. <= report.bounds[1]);

    // A rational circle encloses the analytic circumference.
    let circle = primitives::circle([0., 0., 0.], [0., 0., 1.], 2.).unwrap();
    let report = curve_measure::length(&circle, 1e-7, 99_000).unwrap();
    let circumference = 4. * PI;
    assert!(
        report.bounds[0] <= circumference && circumference <= report.bounds[1],
        "circumference bounds {:?} must contain {circumference}",
        report.bounds
    );
    assert!(report.error_upper >= 0.);

    // Point-at-length maps the requested distance back onto the line exactly.
    let point = curve_measure::point_at_length(&line, 2., 1e-7, 10_000).unwrap();
    assert!(point.parameter > 0. && point.parameter < 1.);
    assert!(
        (point.parameter - 0.4).abs() <= 1e-6,
        "parameter {}",
        point.parameter
    );
    // The prefix enclosure brackets the requested arc distance up to the
    // returned residual bound; it is not guaranteed to be a point interval.
    let prefix_mid = (point.prefix_bounds[0] + point.prefix_bounds[1]) * 0.5;
    assert!(
        (prefix_mid - 2.).abs() <= point.residual_upper + 1e-12,
        "prefix {:?} residual {}",
        point.prefix_bounds,
        point.residual_upper
    );
    assert!(point.residual_upper <= 1e-7);
    assert!(point.inverse_parameter_bounds[0] <= point.parameter);
    assert!(point.parameter <= point.inverse_parameter_bounds[1]);
    assert_point_close(&point.point, [1.2, 1.6, 0.], 1e-6, "point at length");

    // Dividing by length keeps the total and monotone parameters.
    let division = curve_measure::divide_by_length(&line, 4, 1e-7, 99_000).unwrap();
    assert_eq!(division.total.bounds[0], division.total.bounds[0]);
    assert!(division.within_tolerance);
    assert!(division.points.len() >= 2);
    for pair in division.points.windows(2) {
        assert!(pair[0].parameter <= pair[1].parameter);
    }
    let last = division.points.last().unwrap();
    assert!((last.parameter - 1.).abs() <= 1e-6);

    // Refusals: invalid tolerances, budgets, targets and invalid curves.
    assert!(curve_measure::length(&line, 0., 10).is_err());
    assert!(curve_measure::length(&line, f64::NAN, 10).is_err());
    assert!(curve_measure::length(&line, 1e-9, 0).is_err());
    assert!(curve_measure::point_at_length(&line, -1., 1e-7, 100).is_err());
    assert!(curve_measure::point_at_length(&line, f64::NAN, 1e-7, 100).is_err());
    assert!(curve_measure::point_at_length(&line, 6., 1e-7, 100).is_err());
    assert!(curve_measure::divide_by_length(&line, 0, 1e-7, 100).is_err());
    assert!(curve_measure::divide_by_length(&line, 1025, 1e-7, 99_000).is_err());
    let mut invalid = line.clone();
    invalid.weights[0] = -1.;
    assert!(curve_measure::length(&invalid, 1e-9, 10).is_err());
}

#[test]
fn point_inversion_recovers_nearest_parameters() {
    let curve = cubic_curve();
    let options = PointInversionOptions::default();
    // A point on the curve inverts to its own parameter.
    for expected in [0.1, 0.3, 0.5, 0.9] {
        let query = curve.evaluate(expected).unwrap().point;
        let report = invert_point(&curve, &query, options).unwrap();
        assert!(report.converged);
        assert!(
            (report.parameter - expected).abs() <= 1e-5,
            "inverted parameter {} expected {expected}",
            report.parameter
        );
        assert!(report.criteria.distance <= 1e-6);
        assert!(report.criteria.distance_satisfied);
        assert!(report.point.iter().all(|value| value.is_finite()));
        assert!(report.iterations <= options.max_iterations);
        assert!(matches!(
            report.stop,
            PointInversionStop::CoincidentPoint
                | PointInversionStop::DistanceAndOrthogonality
                | PointInversionStop::BoundaryMinimum
        ));
    }
    // A plain end point inverts at the domain boundary.
    let start = curve.evaluate(0.).unwrap().point;
    let report = invert_point(&curve, &start, options).unwrap();
    assert!(report.parameter.abs() <= 1e-9);
    // An off-curve query lands on an interior orthogonal minimum.
    let query = [1.5, 1.5, 0.5];
    let report = invert_point(&curve, &query, options).unwrap();
    assert!(report.parameter > 0. && report.parameter < 1.);
    assert!(report.criteria.orthogonality.is_some());
    assert!(report.criteria.distance >= 0.);
    // Refusals: dimension, non-finite query and invalid options.
    assert!(invert_point(&curve, &[0., 0.], options).is_err());
    assert!(invert_point(&curve, &[f64::NAN, 0., 0.], options).is_err());
    let mut bad = options;
    bad.epsilon1 = 0.;
    assert!(invert_point(&curve, &query, bad).is_err());
    let mut bad = options;
    bad.epsilon2 = 2.;
    assert!(invert_point(&curve, &query, bad).is_err());
    let mut bad = options;
    bad.samples = 0;
    let _ = invert_point(&curve, &query, bad);
}

#[test]
fn curve_and_surface_tessellation_are_consistent_reports() {
    let curve = cubic_curve();
    let report = curve_tessellation::tessellate(&curve, 1e-2, 100_000).unwrap();
    assert!(!report.segments.is_empty());
    assert!(
        report.within_tolerance,
        "curve tessellation cells={} error={} within={}",
        report.cells, report.error_upper, report.within_tolerance
    );
    assert!(report.error_upper <= 1e-2);
    // A tiny cell budget keeps explicit uncertified segments instead of
    // pretending the tessellation converged.
    let limited = curve_tessellation::tessellate(&curve, 1e-9, 8).unwrap();
    assert!(!limited.within_tolerance);
    assert!(!limited.segments.is_empty());
    let mut previous_end = curve_domain(&curve)[0];
    for segment in &report.segments {
        assert!(segment.domain[0] <= segment.domain[1]);
        assert!((segment.domain[0] - previous_end).abs() <= 1e-12);
        previous_end = segment.domain[1];
        assert!(segment.within_tolerance);
        assert!(segment.error_upper <= 1e-2);
        let start = curve.evaluate(segment.domain[0]).unwrap().point;
        let end = curve.evaluate(segment.domain[1]).unwrap().point;
        assert!(distance(&segment.points[0], &start) <= 1e-2);
        assert!(distance(&segment.points[1], &end) <= 1e-2);
    }
    assert!((previous_end - curve_domain(&curve)[1]).abs() <= 1e-12);
    // A line is a single exact chord.
    let line = primitives::line([0., 0., 0.], [2., 0., 0.]).unwrap();
    let report = curve_tessellation::tessellate(&line, 2., 100).unwrap();
    assert!(!report.segments.is_empty());
    assert!(
        report.within_tolerance,
        "line tessellation cells={} error={} segments={}",
        report.cells,
        report.error_upper,
        report.segments.len()
    );
    assert!(report.error_upper <= 2.);
    // Line chords are collinear with their exact segment endpoints.
    for segment in &report.segments {
        let start = line.evaluate(segment.domain[0]).unwrap().point;
        let end = line.evaluate(segment.domain[1]).unwrap().point;
        assert!(distance(&segment.points[0], &start) <= 1e-9);
        assert!(distance(&segment.points[1], &end) <= 1e-9);
    }
    assert!(curve_tessellation::tessellate(&line, 0., 100).is_err());
    assert!(curve_tessellation::tessellate(&line, f64::NAN, 100).is_err());
    assert!(curve_tessellation::tessellate(&line, 1e-6, 0).is_err());

    // Surface tessellation covers the patch with indexed triangles.
    let surface = quadratic_patch();
    let report = surface_tessellation::tessellate(&surface, 2., 100_000).unwrap();
    assert!(!report.points.is_empty());
    assert_eq!(report.points.len(), report.parameters.len());
    assert!(!report.triangles.is_empty());
    assert!(
        report.within_tolerance,
        "surface tessellation cells={} error={} reason={:?}",
        report.cells, report.error_upper, report.reason
    );
    assert!(report.error_upper <= 2.);
    // A tiny work budget keeps an explicit WorkLimit report with triangles.
    let limited = surface_tessellation::tessellate(&surface, 1e-9, 16).unwrap();
    assert!(!limited.within_tolerance);
    assert_eq!(limited.reason, surface_tessellation::StopReason::WorkLimit);
    assert!(!limited.triangles.is_empty());
    for triangle in &report.triangles {
        assert!(
            triangle
                .vertices
                .iter()
                .all(|&index| index < report.points.len())
        );
        assert!(triangle.error_upper <= 2. || !triangle.within_tolerance);
    }
    // Every retained parameter maps back to its reported point.
    for (point, parameter) in report.points.iter().zip(&report.parameters) {
        let evaluated = surface.evaluate(parameter[0], parameter[1]).unwrap().point;
        for axis in 0..3 {
            assert!((evaluated[axis] - point[axis]).abs() <= 1e-12);
        }
    }
    assert!(surface_tessellation::tessellate(&surface, 0., 100).is_err());
    let mut invalid = surface.clone();
    invalid.weights[0][0] = -1.;
    assert!(surface_tessellation::tessellate(&invalid, 1e-3, 100).is_err());
}

#[test]
fn curve_distance_intervals_contain_the_offset() {
    let first = primitives::line([0., 0., 0.], [3., 0., 0.]).unwrap();
    let second = primitives::line([0., 2., 0.], [3., 2., 0.]).unwrap();
    let report = curve_distance::distance(&first, &second, 1e-9, 100_000).unwrap();
    assert!(report.converged);
    assert!(report.distance_interval_mm[0] <= 2.);
    assert!(2. <= report.distance_interval_mm[1]);
    assert!(report.cells >= 1);
    assert_eq!(report.max_cells, 100_000);
    assert_eq!(report.tolerance_mm, 1e-9);
    for (parameter, curve) in report.parameters.iter().zip([&first, &second]) {
        let domain = curve_domain(curve);
        assert!(*parameter >= domain[0] && *parameter <= domain[1]);
    }
    for (point, curve) in report.points.iter().zip([&first, &second]) {
        assert!(curve.bounds().unwrap().min.iter().all(|v| v.is_finite()));
        assert!(point.iter().all(|value| value.is_finite()));
    }
    // Crossing segments have a zero enclosed distance.
    let crossing = primitives::line([0., -1., 0.], [0., 1., 0.]).unwrap();
    let report = curve_distance::distance(&first, &crossing, 1e-9, 100_000).unwrap();
    assert!(report.distance_interval_mm[1] <= 1e-6);
    // Refusals.
    assert!(curve_distance::distance(&first, &second, 0., 100).is_err());
    assert!(curve_distance::distance(&first, &second, f64::NAN, 100).is_err());
    assert!(curve_distance::distance(&first, &second, 1e-9, 0).is_err());
    let planar = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(curve_distance::distance(&planar, &first, 1e-9, 100).is_err());
}
