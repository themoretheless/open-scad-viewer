//! Excessively redundant contracts for the parametric curve constructors:
//! helix (cylindrical/elliptic), Archimedean spiral, catenary, logarithmic
//! spiral and Lissajous trajectories.
//!
//! Every curve is checked against its authored analytic formula on a dense
//! parameter grid within the published real-arithmetic error estimate, and all
//! constructors are checked for their typed validation refusals.

use nurbs_core::construct::curves::archimedean_spiral;
use nurbs_core::construct::curves::catenary;
use nurbs_core::construct::curves::helix;
use nurbs_core::construct::curves::lissajous;
use nurbs_core::construct::curves::logarithmic_spiral;

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

fn check_grid(
    curve: &nurbs_core::core::curve::Curve,
    expected: impl Fn(f64) -> [f64; 3],
    estimate: f64,
) {
    curve.validate().unwrap();
    assert_eq!(curve.domain(), [0., 1.]);
    for step in 0..=64 {
        let t = step as f64 / 64.;
        let actual = curve.evaluate(t).unwrap().point;
        let expected = expected(t);
        assert!(
            distance(&actual, &expected) <= estimate + 1e-12,
            "t {t}: {actual:?} vs {expected:?} (estimate {estimate})"
        );
    }
}

#[test]
fn helix_constructor_follows_the_cylindrical_law() {
    let report = helix::approximate([1., 2., 3.], 2., 5., 2., 0., 1e-3).unwrap();
    assert!(report.real_arithmetic_error_estimate <= 1e-3);
    assert!(report.real_arithmetic_error_estimate > 0.);
    assert!(report.spans >= 1);
    check_grid(
        &report.curve,
        |t| {
            let angle = 2. * std::f64::consts::PI * 2. * t;
            [1. + 2. * angle.cos(), 2. + 2. * angle.sin(), 3. + 5. * t]
        },
        report.real_arithmetic_error_estimate,
    );
    // Elliptic helix keeps the authored XY radii.
    let elliptical = helix::approximate_elliptic([0., 0., -1.], 2., 1., 3., 1., 0., 1e-2).unwrap();
    check_grid(
        &elliptical.curve,
        |t| {
            let angle = 2. * std::f64::consts::PI * t;
            [2. * angle.cos(), 1. * angle.sin(), -1. + 3. * t]
        },
        elliptical.real_arithmetic_error_estimate,
    );
    // Refusals: non-positive radius, non-finite height/turns, tiny budgets.
    assert!(helix::approximate([0.; 3], 0., 1., 1., 0., 1e-3).is_err());
    assert!(helix::approximate([0.; 3], 1., f64::NAN, 1., 0., 1e-3).is_err());
    assert!(helix::approximate([0.; 3], 1., 1., f64::NAN, 0., 1e-3).is_err());
    assert!(helix::approximate([0.; 3], 1., 1., 1., 0., 0.).is_err());
}

#[test]
fn archimedean_and_logarithmic_spirals_follow_their_radius_laws() {
    let archimedean =
        archimedean_spiral::approximate([3., 4., 5.], 1., 2., 0., 360., 1e-3).unwrap();
    check_grid(
        &archimedean.curve,
        |t| {
            let angle = std::f64::consts::TAU * t;
            let radius = 1. + t;
            [3. + radius * angle.cos(), 4. + radius * angle.sin(), 5.]
        },
        archimedean.real_arithmetic_error_estimate,
    );
    assert!(archimedean_spiral::approximate([0.; 3], 1., 2., 0., 0., 1e-3).is_err());
    assert!(archimedean_spiral::approximate([0.; 3], 1., 2., 0., 360., 0.).is_err());
    // Logarithmic spiral: r(theta) = radius * exp(growth * (theta - start)).
    let logarithmic =
        logarithmic_spiral::approximate([0., 0., 0.], 1., 0.5, 0., std::f64::consts::PI, 1e-2)
            .unwrap();
    check_grid(
        &logarithmic.curve,
        |t| {
            let theta = std::f64::consts::PI * t;
            let radius = (0.5 * theta).exp();
            [radius * theta.cos(), radius * theta.sin(), 0.]
        },
        logarithmic.real_arithmetic_error_estimate,
    );
    assert!(logarithmic_spiral::approximate([0.; 3], 0., 0.5, 0., 1., 1e-2).is_err());
    assert!(logarithmic_spiral::approximate([0.; 3], 1., 0.5, 1., 0., 1e-2).is_err());
}

#[test]
fn catenary_and_lissajous_follow_their_closed_forms() {
    let catenary = catenary::approximate([0., 0., 0.], 2., -1., 1., 1e-2).unwrap();
    let estimate = catenary.fit.real_arithmetic_error_estimate;
    assert!(catenary.fit.budget == 1e-2);
    check_grid(
        &catenary.fit.curve,
        |t| {
            let x = -1. + 2. * t;
            let y = 2. * ((x / 2.).cosh() - 1.);
            [x, y, 0.]
        },
        estimate,
    );
    assert!(catenary::approximate([0.; 3], 0., -1., 1., 1e-2).is_err());
    assert!(catenary::approximate([0.; 3], 2., 1., -1., 1e-2).is_err());
    // Lissajous: P_d = amplitude_d * sin(phase_d + 2*pi*frequency_d*t).
    let lissajous = lissajous::approximate(
        [0.5, -0.5, 0.],
        [1., 2., 3.],
        [1., 1., 2.],
        [0., 90., 0.],
        1e-2,
    )
    .unwrap();
    check_grid(
        &lissajous.curve,
        |t| {
            let phase = [0_f64, std::f64::consts::FRAC_PI_2, 0_f64];
            let omega = [
                std::f64::consts::TAU,
                std::f64::consts::TAU,
                2. * std::f64::consts::TAU,
            ];
            let amplitudes = [1., 2., 3.];
            [
                0.5 + amplitudes[0] * (phase[0] + omega[0] * t).sin(),
                -0.5 + amplitudes[1] * (phase[1] + omega[1] * t).sin(),
                amplitudes[2] * (phase[2] + omega[2] * t).sin(),
            ]
        },
        lissajous.real_arithmetic_error_estimate,
    );
    // Refusals: no varying axis and invalid budgets.
    assert!(lissajous::approximate([0.; 3], [0.; 3], [1.; 3], [0.; 3], 1e-2).is_err());
    assert!(lissajous::approximate([0.; 3], [1.; 3], [0.; 3], [0.; 3], 1e-2).is_err());
    assert!(lissajous::approximate([0.; 3], [1.; 3], [1.; 3], [0.; 3], 0.).is_err());
    let _ = p([0., 0., 0.]);
}
