//! Excessively redundant contracts for the exact rational conics and the
//! periodic edit/seam certificates.
//!
//! Conics are checked against the closed-form trigonometric/hyperbolic
//! parameterization and against their defining geometric laws (constant
//! radius, plane membership, x^2 - y^2 = 1, rho shoulder interpolation,
//! osculating curvature). The periodic edits are checked against a proper
//! uniform-degree-two periodic fixture: split coverage tiles the fundamental
//! domain in the two cyclic pieces, the seam certificate publishes finite
//! residuals, and insert/remove/elevate/reduce either certify a bounded error
//! or roll back to the original curve while keeping the periodic storage.
//!
//! Refusal paths cover invalid radii/axes/sweeps/rho/tangencies and every
//! out-of-contract periodic edit argument.

use nurbs_foundation::curve::Curve;
use nurbs_foundation::foundation::conics;
use nurbs_foundation::foundation::periodic_edits::PeriodicEditOperation;
use nurbs_foundation::foundation::{
    edit_periodic_curve_report, edit_periodic_surface_report, split_periodic_curve_report,
};
use nurbs_foundation::surface::{Axis, Surface};

const DEG: f64 = std::f64::consts::PI / 180.;

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

fn add_scaled(center: &[f64; 3], axes: [(&[f64; 3], f64); 2]) -> [f64; 3] {
    let mut out = *center;
    for (axis, scale) in axes {
        for k in 0..3 {
            out[k] += axis[k] * scale;
        }
    }
    out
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

/// Coordinates `(cos(theta), sin(theta))` of a point in the affine ellipse frame
/// spanned by the two (not necessarily orthogonal) axis vectors.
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

/// Uniform periodic fixture: a closed rational quadratic loop over domain [2,6].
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
        weights: vec![1., 0.8, 1.2, 1., 1., 0.8],
        periodic: true,
    };
    curve.validate().unwrap();
    curve
}

/// Periodic cylinder: U wrapped as a rational quadratic loop, V linear and open.
fn periodic_cylinder() -> Surface {
    let surface = Surface {
        degree_u: 2,
        degree_v: 1,
        knots_u: (0..9).map(|i| i as f64).collect(),
        knots_v: vec![0., 0., 1., 1.],
        control_points: (0..6)
            .map(|i| {
                let angle = (i % 4) as f64 * std::f64::consts::FRAC_PI_2;
                vec![
                    vec![angle.cos(), angle.sin(), 0.],
                    vec![angle.cos(), angle.sin(), 3.],
                ]
            })
            .collect(),
        weights: (0..6)
            .map(|i| vec![1., 0.8, 1.2, 1., 1., 0.8][i])
            .map(|w| vec![w, w])
            .collect(),
        periodic_u: true,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn circle_quadrants_chain_counterclockwise_with_constant_radius() {
    let radius = 2.5;
    let arcs = conics::circle_quadrants(radius).unwrap();
    for (index, arc) in arcs.iter().enumerate() {
        arc.validate().unwrap();
        assert_eq!(arc.domain(), [0., 1.], "quadrant {index} domain");
        for step in 0..=16 {
            let point = arc.evaluate(step as f64 / 16.).unwrap().point;
            let radial = (point[0] * point[0] + point[1] * point[1]).sqrt();
            assert!(
                (radial - radius).abs() <= 1e-12,
                "quadrant {index} radius {radial}"
            );
            assert_eq!(point[2], 0.);
        }
    }
    for index in 0..3 {
        let end = arcs[index].evaluate(1.).unwrap().point;
        let start = arcs[index + 1].evaluate(0.).unwrap().point;
        assert_point_close(end, start, 1e-13, "quadrant chain");
    }
    let end = arcs[3].evaluate(1.).unwrap().point;
    let start = arcs[0].evaluate(0.).unwrap().point;
    assert_point_close(end, start, 1e-13, "quadrant loop closure");
    // Zero radius keeps four degenerate but valid arcs.
    let degenerate = conics::circle_quadrants(0.).unwrap();
    for arc in &degenerate {
        arc.validate().unwrap();
        for step in 0..=2 {
            let point = arc.evaluate(step as f64 / 2.).unwrap().point;
            assert_eq!(point, [0., 0., 0.]);
        }
    }
    // Negative radii retain the authored phase.
    let negative = conics::circle_quadrants(-radius).unwrap();
    negative[0].validate().unwrap();
    let start = negative[0].evaluate(0.).unwrap().point;
    assert_point_close(start, [-radius, 0., 0.], 1e-12, "signed quadrant start");
}

#[test]
fn circle_with_oblique_normal_lies_in_its_plane_at_a_constant_radius() {
    let center = [1., 2., -3.];
    let normal = [1., 1., 1.];
    let radius = 2.;
    let scale = (3f64).sqrt();
    let unit = normal.map(|x| x / scale);
    let circle = conics::circle(center, normal, radius).unwrap();
    circle.validate().unwrap();
    assert_eq!(circle.domain(), [0., 1.]);
    for step in 0..=32 {
        let point = circle.evaluate(step as f64 / 32.).unwrap().point;
        let radial = distance(&point, &center);
        assert!((radial - radius).abs() <= 1e-12, "oblique radius {radial}");
        let planar = (0..3)
            .map(|k| unit[k] * (point[k] - center[k]))
            .sum::<f64>();
        assert!(
            planar.abs() <= 1e-12,
            "oblique circle left its plane: {planar}"
        );
    }
    let start = circle.evaluate(0.).unwrap().point;
    let end = circle.evaluate(1.).unwrap().point;
    assert_point_close(start, end, 1e-12, "full circle closure");
    // The normal is unoriented: scaling it does not move the circle.
    let scaled = conics::circle(center, [2., 2., 2.], radius).unwrap();
    for step in 0..=8 {
        let u = step as f64 / 8.;
        assert_point_close(
            circle.evaluate(u).unwrap().point,
            scaled.evaluate(u).unwrap().point,
            1e-12,
            "normal scaling",
        );
    }
    // Reversing the normal reverses the traversal but keeps the point set.
    let reversed = conics::circle(center, [-1., -1., -1.], radius).unwrap();
    for step in 0..=8 {
        let u = step as f64 / 8.;
        let a = circle.evaluate(u).unwrap().point;
        let b = reversed.evaluate(1. - u).unwrap().point;
        assert_point_close(a, b, 1e-12, "reversed circle");
    }
    // Refusals.
    for bad_radius in [0., -1., f64::NAN, f64::INFINITY] {
        assert!(conics::circle(center, normal, bad_radius).is_err());
    }
    assert!(conics::circle(center, [0., 0., 0.], radius).is_err());
    assert!(conics::circle(center, [f64::NAN, 0., 1.], radius).is_err());
}

#[test]
fn ellipse_arc_matches_the_trigonometric_parameterization() {
    let center = [0.5, -1., 2.];
    let axis_u = [2., 1., 0.];
    let axis_v = [-1., 3., 1.];
    for (start, sweep) in [
        (0., 30.),
        (45., 90.),
        (-30., 180.),
        (10., 270.),
        (0., 360.),
        (90., -120.),
    ] {
        let arc = conics::ellipse_arc(center, axis_u, axis_v, start, sweep).unwrap();
        arc.validate().unwrap();
        for step in 0..=16 {
            let t = step as f64 / 16.;
            let evaluated = arc.evaluate(t).unwrap();
            // The rational quadratic arc is a projective, not affine,
            // parameterization of the angle, so the oracle is the defining
            // ellipse equation in its own affine frame.
            let (cos_theta, sin_theta) =
                local_ellipse_coordinates(&evaluated.point, &center, &axis_u, &axis_v);
            let residual = cos_theta * cos_theta + sin_theta * sin_theta - 1.;
            assert!(residual.abs() <= 1e-11, "ellipse locus residual {residual}");
            if let Some(d1) = evaluated.d1 {
                // The tangent must be parallel to the analytic ellipse tangent.
                let tangent = [
                    -sin_theta * axis_u[0] + cos_theta * axis_v[0],
                    -sin_theta * axis_u[1] + cos_theta * axis_v[1],
                    -sin_theta * axis_u[2] + cos_theta * axis_v[2],
                ];
                let cross = [
                    d1[1] * tangent[2] - d1[2] * tangent[1],
                    d1[2] * tangent[0] - d1[0] * tangent[2],
                    d1[0] * tangent[1] - d1[1] * tangent[0],
                ];
                let cross_norm = cross.iter().map(|x| x * x).sum::<f64>().sqrt();
                let d1_norm = d1.iter().map(|x| x * x).sum::<f64>().sqrt();
                let tangent_norm = tangent.iter().map(|x| x * x).sum::<f64>().sqrt();
                assert!(
                    cross_norm / (d1_norm * tangent_norm) <= 1e-9,
                    "ellipse tangent is not tangent to the conic"
                );
            }
        }
        // Endpoints and the exact half-angle midpoint follow the closed form.
        let start_theta = start * DEG;
        let expected = add_scaled(
            &center,
            [(&axis_u, start_theta.cos()), (&axis_v, start_theta.sin())],
        );
        assert_point_close(
            arc.evaluate(0.).unwrap().point,
            expected,
            1e-12,
            "ellipse start",
        );
        let end_theta = (start + sweep) * DEG;
        let expected = add_scaled(
            &center,
            [(&axis_u, end_theta.cos()), (&axis_v, end_theta.sin())],
        );
        assert_point_close(
            arc.evaluate(1.).unwrap().point,
            expected,
            1e-12,
            "ellipse end",
        );
        let mid_theta = (start + 0.5 * sweep) * DEG;
        let expected = add_scaled(
            &center,
            [(&axis_u, mid_theta.cos()), (&axis_v, mid_theta.sin())],
        );
        assert_point_close(
            arc.evaluate(0.5).unwrap().point,
            expected,
            1e-11,
            "ellipse midpoint",
        );
    }
    for (sweep, valid) in [(0., false), (360.5, false), (-361., false), (180., true)] {
        assert_eq!(
            conics::ellipse_arc(center, axis_u, axis_v, 0., sweep).is_ok(),
            valid,
            "sweep {sweep}"
        );
    }
    assert!(conics::ellipse_arc(center, [0., 0., 0.], axis_v, 0., 90.).is_err());
    assert!(conics::ellipse_arc(center, axis_u, [0., 0., 0.], 0., 90.).is_err());
    assert!(conics::ellipse_arc(center, axis_u, axis_v, f64::NAN, 90.).is_err());
}

#[test]
fn parabola_and_hyperbola_follow_their_analytic_loci() {
    let center = [1., -2., 0.5];
    let axis_u = [2., 0., 0.];
    let axis_v = [0., 3., 1.];
    let parabola = conics::parabola(center, axis_u, axis_v, -1., 2.).unwrap();
    parabola.validate().unwrap();
    for step in 0..=16 {
        let s = step as f64 / 16.;
        let t = -1. + 3. * s;
        let expected = add_scaled(&center, [(&axis_u, t), (&axis_v, t * t)]);
        assert_point_close(
            parabola.evaluate(s).unwrap().point,
            expected,
            1e-12,
            "parabola point",
        );
    }
    assert!(conics::parabola(center, axis_u, axis_v, 2., -1.).is_err());
    assert!(conics::parabola(center, [0.; 3], axis_v, 0., 1.).is_err());

    let hyperbola = conics::hyperbola([0., 0., 0.], [1., 0., 0.], [0., 1., 0.], -1., 2.).unwrap();
    hyperbola.validate().unwrap();
    for step in 0..=16 {
        let s = step as f64 / 16.;
        let point = hyperbola.evaluate(s).unwrap().point;
        assert!(
            (point[0] * point[0] - point[1] * point[1] - 1.).abs() <= 1e-11,
            "hyperbola locus x^2-y^2=1 violated at {s}: {point:?}"
        );
        assert_eq!(point[2], 0.);
    }
    let start = hyperbola.evaluate(0.).unwrap().point;
    assert_point_close(
        start,
        [(-1f64).cosh(), (-1f64).sinh(), 0.],
        1e-12,
        "hyperbola start",
    );
    let end = hyperbola.evaluate(1.).unwrap().point;
    assert_point_close(end, [2f64.cosh(), 2f64.sinh(), 0.], 1e-12, "hyperbola end");
    let middle = hyperbola.evaluate(0.5).unwrap().point;
    let mid: f64 = 0.5;
    assert_point_close(middle, [mid.cosh(), mid.sinh(), 0.], 1e-12, "hyperbola mid");
    assert!(conics::hyperbola([0.; 3], [1., 0., 0.], [0., 1., 0.], 1., 1.).is_err());
}

#[test]
fn rho_conic_interpolates_its_endpoints_and_shoulder() {
    let start = [0., 0., 0.];
    let end = [1., 1., 0.];
    let start_tangent = [1., 0., 0.];
    let end_tangent = [0., 1., 0.];
    // The tangent lines meet at (1, 0, 0).
    let shoulder_control = [1., 0., 0.];
    let chord_mid = [0.5, 0.5, 0.];
    for rho in [0.25, 0.5, 0.75] {
        let conic = conics::conic_rho(start, end, start_tangent, end_tangent, rho).unwrap();
        conic.validate().unwrap();
        assert_point_close(conic.evaluate(0.).unwrap().point, start, 1e-15, "rho start");
        assert_point_close(conic.evaluate(1.).unwrap().point, end, 1e-15, "rho end");
        let shoulder = conic.evaluate(0.5).unwrap().point;
        let expected = std::array::from_fn::<_, 3, _>(|axis| {
            (1. - rho) * chord_mid[axis] + rho * shoulder_control[axis]
        });
        assert_point_close(shoulder, expected, 1e-12, "rho shoulder");
        // The curve stays inside the control hull.
        let bounds = conic.bounds().unwrap();
        for axis in 0..2 {
            let control_min = conic
                .control_points
                .iter()
                .map(|p| p[axis])
                .fold(f64::INFINITY, f64::min);
            let control_max = conic
                .control_points
                .iter()
                .map(|p| p[axis])
                .fold(f64::NEG_INFINITY, f64::max);
            assert!((bounds.min[axis] - control_min).abs() <= 1e-12);
            assert!((bounds.max[axis] - control_max).abs() <= 1e-12);
        }
    }
    for rho in [0., 1., -0.5, f64::NAN] {
        assert!(conics::conic_rho(start, end, start_tangent, end_tangent, rho).is_err());
    }
    assert!(conics::conic_rho(start, start, start_tangent, end_tangent, 0.5).is_err());
    assert!(conics::conic_rho(start, end, [0.; 3], end_tangent, 0.5).is_err());
    // Parallel tangents have no intersection control point.
    assert!(conics::conic_rho(start, end, [1., 0., 0.], [1., 0., 0.], 0.5).is_err());
    assert!(conics::conic_rho(start, end, [1., 0., 0.], [2., 0., 0.], 0.5).is_err());
    assert!(conics::conic_rho([f64::NAN, 0., 0.], end, start_tangent, end_tangent, 0.5).is_err());
}

#[test]
fn osculating_conic_matches_point_tangent_and_curvature() {
    let point = [1., 2., 3.];
    let tangent = [1., 0., 0.];
    for curvature in [2., -2., 0.5] {
        let conic = conics::conic_osculating(point, tangent, curvature).unwrap();
        conic.validate().unwrap();
        assert_point_close(
            conic.evaluate(0.).unwrap().point,
            point,
            1e-15,
            "osculating start",
        );
        let evaluation = conic.evaluate(0.).unwrap();
        let d1 = evaluation.d1.expect("first derivative");
        let d2 = evaluation.d2.expect("second derivative");
        let cross = [
            d1[1] * d2[2] - d1[2] * d2[1],
            d1[2] * d2[0] - d1[0] * d2[2],
            d1[0] * d2[1] - d1[1] * d2[0],
        ];
        let cross_norm = cross.iter().map(|x| x * x).sum::<f64>().sqrt();
        let speed = d1.iter().map(|x| x * x).sum::<f64>().sqrt();
        assert!(
            (cross_norm / speed.powi(3) - curvature.abs()).abs() <= 1e-9,
            "osculating curvature mismatch"
        );
        // The normalized tangent is the requested direction (unoriented).
        let normalized: Vec<f64> = d1.iter().map(|x| x / speed).collect();
        let dot =
            normalized[0] * tangent[0] + normalized[1] * tangent[1] + normalized[2] * tangent[2];
        assert!((dot.abs() - 1.).abs() <= 1e-12, "osculating tangent {dot}");
    }
    assert!(conics::conic_osculating(point, tangent, 0.).is_err());
    assert!(conics::conic_osculating(point, tangent, f64::NAN).is_err());
    assert!(conics::conic_osculating(point, [0.; 3], 2.).is_err());
    assert!(conics::conic_osculating([f64::NAN, 0., 0.], tangent, 2.).is_err());
}

#[test]
fn periodic_split_tiles_the_fundamental_domain_and_certifies_the_seam() {
    let curve = periodic_curve();
    let [a, b] = curve.domain();
    let split = split_periodic_curve_report(&curve, 4., None).unwrap();
    assert_eq!(split.coverage, [[4., b], [a, 4.]]);
    assert_eq!(split.curves[0].domain(), [4., b]);
    assert_eq!(split.curves[1].domain(), [a, 4.]);
    for piece in &split.curves {
        piece.validate().unwrap();
    }
    // The two pieces reproduce the original geometry on their own domains.
    for step in 0..=16 {
        let u = 4. + (b - 4.) * step as f64 / 16.;
        assert!(
            distance(
                &split.curves[0].evaluate(u).unwrap().point,
                &curve.evaluate(u).unwrap().point
            ) <= 1e-12
        );
        let v = a + (4. - a) * step as f64 / 16.;
        assert!(
            distance(
                &split.curves[1].evaluate(v).unwrap().point,
                &curve.evaluate(v).unwrap().point
            ) <= 1e-12
        );
    }
    assert_eq!(split.seam.domain, [a, b]);
    assert!((split.seam.period - (b - a)).abs() <= 1e-15);
    assert!(split.seam.c0.residual_upper.is_some());
    assert!(split.seam.c0.residual_upper.unwrap().is_finite());
    assert_eq!(split.tolerance.entity_error_bounds().maximum_mm, 1e-6);
    // Out-of-domain and non-periodic splits are refused.
    assert!(split_periodic_curve_report(&curve, a, None).is_err());
    assert!(split_periodic_curve_report(&curve, b, None).is_err());
    assert!(split_periodic_curve_report(&curve, 1.5, None).is_err());
    let open = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![1., 1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    open.validate().unwrap();
    assert!(split_periodic_curve_report(&open, 0.5, None).is_err());
}

#[test]
fn periodic_curve_edits_certify_or_roll_back_without_losing_the_seam() {
    let source = periodic_curve();
    for (operation, parameter, degree) in [
        (PeriodicEditOperation::Insert, 3.5, 0),
        (PeriodicEditOperation::Remove, 3., 0),
        (PeriodicEditOperation::Elevate, 0., 3),
        (PeriodicEditOperation::Reduce, 0., 1),
    ] {
        let report =
            edit_periodic_curve_report(&source, operation, parameter, degree, 10., None).unwrap();
        assert_eq!(report.evidence.operation, operation);
        assert!(report.evidence.accepted);
        assert!(report.evidence.error_upper.is_finite());
        assert_eq!(report.evidence.budget, 10.);
        assert!(report.curve.periodic);
        report.curve.validate().unwrap();
        assert_eq!(report.seam.domain, source.domain());
        assert!(report.seam.c0.residual_upper.unwrap().is_finite());
        // The accepted edit stays inside the certified error envelope.
        for step in 0..=16 {
            let [a, b] = source.domain();
            let u = a + (b - a) * step as f64 / 16.;
            assert!(
                distance(
                    &source.evaluate(u).unwrap().point,
                    &report.curve.evaluate(u).unwrap().point
                ) <= report.evidence.error_upper + 1e-12
            );
        }
        // A zero budget rolls the candidate back to the source definition.
        let rollback =
            edit_periodic_curve_report(&source, operation, parameter, degree, 0., None).unwrap();
        assert!(!rollback.evidence.accepted);
        assert_eq!(rollback.curve, source);
        assert!(rollback.evidence.error_upper >= 0.);
    }
    // Invalid operations/parameters are typed refusals.
    assert!(
        edit_periodic_curve_report(&source, PeriodicEditOperation::Insert, 1.5, 0, 10., None)
            .is_err()
    );
    assert!(
        edit_periodic_curve_report(&source, PeriodicEditOperation::Insert, 6., 0, 10., None)
            .is_err()
    );
    assert!(
        edit_periodic_curve_report(&source, PeriodicEditOperation::Remove, 2., 0, 10., None)
            .is_err()
    );
    assert!(
        edit_periodic_curve_report(&source, PeriodicEditOperation::Remove, 3.5, 0, 10., None)
            .is_err()
    );
    assert!(
        edit_periodic_curve_report(&source, PeriodicEditOperation::Elevate, 0., 2, 10., None)
            .is_err()
    );
    assert!(
        edit_periodic_curve_report(&source, PeriodicEditOperation::Reduce, 0., 2, 10., None)
            .is_err()
    );
    assert!(
        edit_periodic_curve_report(&source, PeriodicEditOperation::Reduce, 0., 0, 10., None)
            .is_err()
    );
    assert!(
        edit_periodic_curve_report(
            &periodic_curve(),
            PeriodicEditOperation::Insert,
            3.5,
            0,
            f64::NAN,
            None
        )
        .is_err()
    );
    let open = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![1., 1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(
        edit_periodic_curve_report(&open, PeriodicEditOperation::Insert, 0.5, 0, 10., None)
            .is_err()
    );
}

#[test]
fn periodic_surface_edits_report_their_transverse_sampling() {
    let source = periodic_cylinder();
    let report = edit_periodic_surface_report(
        &source,
        Axis::U,
        PeriodicEditOperation::Insert,
        3.5,
        0,
        10.,
        None,
    )
    .unwrap();
    assert!(matches!(report.axis, Axis::U));
    assert_eq!(report.sampled_transverse_lines, 33);
    assert!(report.evidence.error_upper.is_finite());
    assert!(report.evidence.error_upper >= 0.);
    assert!(report.evidence.accepted);
    assert!(report.surface.periodic_u);
    assert!(!report.surface.periodic_v);
    report.surface.validate().unwrap();
    assert_eq!(report.seam.domain, [2., 6.]);
    // The edit stays within its certified bound on a dense grid.
    for i in 0..=8 {
        for j in 0..=4 {
            let u = 2. + 4. * i as f64 / 8.;
            let v = j as f64 / 4.;
            assert!(
                distance(
                    &source.evaluate(u, v).unwrap().point,
                    &report.surface.evaluate(u, v).unwrap().point
                ) <= report.evidence.error_upper + 1e-12
            );
        }
    }
    // The non-periodic V axis cannot be edited through the periodic path.
    assert!(
        edit_periodic_surface_report(
            &source,
            Axis::V,
            PeriodicEditOperation::Insert,
            0.5,
            0,
            10.,
            None
        )
        .is_err()
    );
    // An invalid insertion parameter is refused.
    assert!(
        edit_periodic_surface_report(
            &source,
            Axis::U,
            PeriodicEditOperation::Insert,
            1.5,
            0,
            10.,
            None
        )
        .is_err()
    );
}
