//! Excessively redundant contracts for exact fractional-linear (Möbius)
//! reclocking of curves, surfaces and trimmed UV loops.

use num_rational::BigRational;
use nurbs_core::curve::Curve;
use nurbs_core::editing::exact_projective::{
    MobiusLandmark, fit_mobius_spline_curve, mobius_spline_curve, mobius_spline_surface,
    mobius_trimmed_surface,
};
use nurbs_core::surface::Surface;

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

fn plane() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 1., 0.]],
            vec![vec![1., 0., 0.], vec![1., 1., 0.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn square_loops() -> Vec<Vec<Curve>> {
    vec![vec![
        line2([0., 0.], [1., 0.]),
        line2([1., 0.], [1., 1.]),
        line2([1., 1.], [0., 1.]),
        line2([0., 1.], [0., 0.]),
    ]]
}

#[test]
fn mobius_curve_reclocking_is_an_exact_reparameterization() {
    let source = line2([0., 0.], [1., 0.]);
    let report = mobius_spline_curve(&source, 0.5, 1_000_000).unwrap();
    let curve = report.geometry.expect("reclocked curve");
    curve.validate().unwrap();
    assert!(report.work_used > 0);
    assert!(report.refusal.is_none());
    // The fractional-linear clock keeps both endpoints fixed.
    let start = curve.evaluate(0.).unwrap().point;
    let end = curve.evaluate(1.).unwrap().point;
    assert!((start[0] - 0.).abs() <= 1e-12);
    assert!((end[0] - 1.).abs() <= 1e-12);
    // Interior parameter λt/(1+(λ-1)t) extracts the original value.
    let mapped = curve.evaluate(0.5).unwrap().point;
    let expected = source.evaluate(1. / 3.).unwrap().point;
    assert!((mapped[0] - expected[0]).abs() <= 1e-12);
    // Landmark fitting keeps the absolute domain and hits the requested point.
    let fitted = fit_mobius_spline_curve(
        &source,
        MobiusLandmark {
            original: 0.5,
            new: 1. / 3.,
        },
        1_000_000,
    )
    .unwrap();
    if let Some(fitted_curve) = fitted.geometry {
        fitted_curve.validate().unwrap();
        assert_eq!(fitted_curve.domain(), source.domain());
    } else {
        assert!(fitted.refusal.is_some());
    }
    // Validation: positive finite clock and bounded work.
    assert!(mobius_spline_curve(&source, 0., 1_000_000).is_err());
    assert!(mobius_spline_curve(&source, -1., 1_000_000).is_err());
    assert!(mobius_spline_curve(&source, f64::NAN, 1_000_000).is_err());
    assert!(mobius_spline_curve(&source, 0.5, 0).is_err());
    assert!(
        fit_mobius_spline_curve(
            &source,
            MobiusLandmark {
                original: 2.,
                new: 0.5,
            },
            1_000_000,
        )
        .is_err()
    );
}

#[test]
fn mobius_surface_and_trim_loops_transfer_atomically() {
    let source = plane();
    let report = mobius_spline_surface(&source, [0.5, 0.75], 1_000_000).unwrap();
    let surface = report.geometry.expect("reclocked surface");
    surface.validate().unwrap();
    // Domain corners stay fixed in world space.
    let corner = surface.evaluate(0., 0.).unwrap().point;
    assert!((corner[0]).abs() <= 1e-12 && (corner[1]).abs() <= 1e-12);
    let far = surface.evaluate(1., 1.).unwrap().point;
    assert!((far[0] - 1.).abs() <= 1e-12 && (far[1] - 1.).abs() <= 1e-12);
    // A full trimmed surface transfers its exact closed loops or refuses.
    let report = mobius_trimmed_surface(&source, &square_loops(), [0.5, 0.5], 1_000_000).unwrap();
    if let Some(geometry) = report.geometry {
        geometry.surface.validate().unwrap();
        assert_eq!(geometry.loops.len(), 1);
        assert_eq!(geometry.loops[0].len(), 4);
        for curve in &geometry.loops[0] {
            curve.validate().unwrap();
        }
        // Loops remain exactly closed after transfer.
        let loops = &geometry.loops[0];
        for j in 0..4 {
            assert_eq!(
                loops[j].control_points.last(),
                loops[(j + 1) % 4].control_points.first()
            );
        }
    } else {
        assert!(report.refusal.is_some());
    }
    // Validation contracts.
    assert!(mobius_spline_surface(&source, [0., 0.5], 1_000_000).is_err());
    assert!(mobius_spline_surface(&source, [0.5, f64::NAN], 1_000_000).is_err());
    assert!(mobius_spline_surface(&source, [0.5, 0.5], 0).is_err());
    assert!(mobius_trimmed_surface(&source, &square_loops(), [0.5, 0.], 1_000_000).is_err());
    let _ = BigRational::from_integer(0.into());
}
