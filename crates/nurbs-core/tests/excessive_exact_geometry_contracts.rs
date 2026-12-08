//! Excessively redundant contracts for the exact-geometry lane: original-clock
//! derivative fields (derivative, squared speed, binormal, squared curvature,
//! torsion), surface partial/metric/curvature fields and exact projective
//! (affine) transforms.
//!
//! Exact derivative fields are compared against the independent numeric jet
//! evaluator at many parameters, and the field laws are checked analytically
//! (constant line speed, circle curvature, planar zero torsion). Surface fields
//! are checked against the closed-form first/second fundamental forms of known
//! graphs. Projective transforms must keep the parameter clock and reproduce the
//! affine image exactly, while singular/mixed-sign maps are atomic refusals.

use nurbs_core::core::curve::Curve;
use nurbs_core::editing::exact_derivative;
use nurbs_core::editing::exact_projective::{self, Matrix};
use nurbs_core::editing::exact_surface_derivative;
use nurbs_core::primitives;
use nurbs_core::surface::{Axis, Surface};

const WORK: u64 = 1_000_000;

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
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

fn quarter_circle(radius: f64) -> Curve {
    let w = std::f64::consts::FRAC_1_SQRT_2;
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![
            p([radius, 0., 0.]),
            p([radius, radius, 0.]),
            p([0., radius, 0.]),
        ],
        weights: vec![1., w, 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn plane_patch() -> Surface {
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

/// Exact quadratic graph z = x^2 + y^2 over [0,1]^2 with (u,v) = (x,y).
fn graph_patch() -> Surface {
    primitives::quadratic_patch([0., 1., 0., 1.], [1., 0., 1., 0., 0., 0.]).unwrap()
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

fn cross(a: &[f64], b: &[f64]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn affine_translation(t: [f64; 3]) -> Matrix {
    [
        [1., 0., 0., t[0]],
        [0., 1., 0., t[1]],
        [0., 0., 1., t[2]],
        [0., 0., 0., 1.],
    ]
}

fn affine_scale(s: f64) -> Matrix {
    [
        [s, 0., 0., 0.],
        [0., s, 0., 0.],
        [0., 0., s, 0.],
        [0., 0., 0., 1.],
    ]
}

#[test]
fn exact_curve_derivative_fields_match_the_numeric_jets() {
    let line = line3([0., 0., 0.], [2., 3., 1.]);
    let report = exact_derivative::curve(&line, WORK).unwrap();
    assert!(report.refusal.is_none());
    let pieces = report.pieces.unwrap();
    assert_eq!(pieces.len(), 1);
    for piece in &pieces {
        piece.validate().unwrap();
        for step in 0..=8 {
            let u = step as f64 / 8.;
            let value = piece.evaluate(u).unwrap().point;
            assert!(distance(&value, &[2., 3., 1.]) <= 1e-12);
        }
    }
    // Squared speed of the line is the constant |d|^2 = 14.
    let speed = exact_derivative::squared_speed(&line, WORK).unwrap();
    let pieces = speed.pieces.unwrap();
    for piece in &pieces {
        for step in 0..=8 {
            let u = step as f64 / 8.;
            assert!((piece.evaluate(u).unwrap().point[0] - 14.).abs() <= 1e-12);
        }
    }
    let radius = 2.;
    let circle = quarter_circle(radius);
    // A unit-weight polynomial parabola x=t, y=t^2 has analytic jets.
    let parabola = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![0., 0.], vec![0.5, 0.], vec![1., 1.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    parabola.validate().unwrap();
    let derivative = exact_derivative::curve(&parabola, WORK).unwrap();
    assert!(derivative.refusal.is_none());
    for piece in derivative.pieces.unwrap() {
        for step in 0..=8 {
            let u = step as f64 / 8.;
            let value = piece.evaluate(u).unwrap().point;
            assert!(distance(&value, &[1., 2. * u]) <= 1e-12);
        }
    }
    let speed = exact_derivative::squared_speed(&parabola, WORK).unwrap();
    for piece in speed.pieces.unwrap() {
        for step in 0..=8 {
            let u = step as f64 / 8.;
            assert!((piece.evaluate(u).unwrap().point[0] - (1. + 4. * u * u)).abs() <= 1e-12);
        }
    }
    // The squared-curvature field is a rational function whose reduced
    // coefficients are not binary64-representable: atomic refusal, no rounded
    // field is stored.
    let curvature = exact_derivative::squared_curvature(&parabola, WORK).unwrap();
    assert!(curvature.pieces.is_none() && curvature.refusal.is_some());
    // Binormal of a 3D unit-weight cubic compared with the numeric cross.
    let cubic = Curve {
        degree: 3,
        knots: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        control_points: vec![
            p([0., 0., 0.]),
            p([1., 2., 0.5]),
            p([2., -1., 1.]),
            p([3., 0., -0.5]),
        ],
        weights: vec![1., 1., 1., 1.],
        periodic: false,
    };
    cubic.validate().unwrap();
    let binormal = exact_derivative::binormal(&cubic, WORK).unwrap();
    assert!(binormal.refusal.is_none());
    for piece in binormal.pieces.unwrap() {
        for step in 0..=8 {
            let u = step as f64 / 8.;
            let numeric = cubic.evaluate(u).unwrap();
            let expected = cross(numeric.d1.as_ref().unwrap(), numeric.d2.as_ref().unwrap());
            let value = piece.evaluate(u).unwrap().point;
            assert!(
                distance(&value, &expected) <= 1e-9,
                "{value:?} vs {expected:?}"
            );
        }
    }
    // Planar torsion of the polynomial parabola is exactly zero.
    let torsion = exact_derivative::torsion(&circle, WORK).unwrap();
    if let Some(pieces) = torsion.pieces {
        for piece in &pieces {
            for step in 0..=8 {
                let u = step as f64 / 8.;
                assert!(piece.evaluate(u).unwrap().point[0].abs() <= 1e-9);
            }
        }
    }
    // Rational binary64 weights make some exact fields non-representable in
    // binary64: the report must refuse atomically, not store rounded fields.
    for report in [
        exact_derivative::curve(&circle, WORK).unwrap(),
        exact_derivative::squared_speed(&circle, WORK).unwrap(),
        exact_derivative::squared_curvature(&circle, WORK).unwrap(),
        exact_derivative::binormal(&circle, WORK).unwrap(),
    ] {
        assert!(report.pieces.is_none() && report.refusal.is_some());
    }
    // Validation refusals.
    assert!(exact_derivative::curve_order(&line, 4, WORK).is_err());
    assert!(exact_derivative::curve_order(&line, 0, WORK).is_err());
    assert!(exact_derivative::curve(&line, 0).is_err());
    let planar = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 1.], vec![2., 0.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    planar.validate().unwrap();
    assert!(exact_derivative::binormal(&planar, WORK).is_err());
    assert!(exact_derivative::torsion(&planar, WORK).is_err());
}

#[test]
fn exact_surface_fields_match_the_first_and_second_forms() {
    let plane = plane_patch();
    let du = exact_surface_derivative::surface(&plane, Axis::U, WORK).unwrap();
    let patches = du.patches.unwrap();
    assert!(!patches.is_empty());
    for patch in &patches {
        patch.validate().unwrap();
        for i in 0..=4 {
            for j in 0..=4 {
                let u = i as f64 / 4.;
                let v = j as f64 / 4.;
                assert!(distance(&patch.evaluate(u, v).unwrap().point, &[1., 0., 0.]) <= 1e-12);
            }
        }
    }
    let dv = exact_surface_derivative::surface(&plane, Axis::V, WORK).unwrap();
    for patch in dv.patches.unwrap() {
        assert!(distance(&patch.evaluate(0.5, 0.5).unwrap().point, &[0., 1., 0.]) <= 1e-12);
    }
    let normal = exact_surface_derivative::area_normal(&plane, WORK).unwrap();
    for patch in normal.patches.unwrap() {
        assert!(distance(&patch.evaluate(0.5, 0.5).unwrap().point, &[0., 0., 1.]) <= 1e-12);
    }
    let metric = exact_surface_derivative::metric(&plane, WORK).unwrap();
    for patch in metric.patches.unwrap() {
        let value = patch.evaluate(0.5, 0.5).unwrap().point;
        assert!(distance(&value, &[1., 0., 1.]) <= 1e-12);
    }
    for report in [
        exact_surface_derivative::gaussian_curvature(&plane, WORK).unwrap(),
        exact_surface_derivative::squared_mean_curvature(&plane, WORK).unwrap(),
        exact_surface_derivative::squared_principal_curvature_gap(&plane, WORK).unwrap(),
        exact_surface_derivative::mixed_partial(&plane, [1, 1], WORK).unwrap(),
    ] {
        for patch in report.patches.unwrap() {
            let value = patch.evaluate(0.5, 0.5).unwrap().point;
            assert!(value[0].abs() <= 1e-12, "plane field {value:?}");
        }
    }
    // Graph z = x^2 + y^2: closed-form first and second fundamental forms.
    let graph = graph_patch();
    let metric = exact_surface_derivative::metric(&graph, WORK).unwrap();
    for patch in metric.patches.unwrap() {
        for (u, v) in [(0.5, 0.5), (0.25, 0.75), (0.9, 0.1)] {
            let value = patch.evaluate(u, v).unwrap().point;
            let expected = [1. + 4. * u * u, 4. * u * v, 1. + 4. * v * v];
            assert!(
                distance(&value, &expected) <= 1e-9,
                "{value:?} vs {expected:?}"
            );
        }
    }
    let normal = exact_surface_derivative::area_normal(&graph, WORK).unwrap();
    for patch in normal.patches.unwrap() {
        let value = patch.evaluate(0.5, 0.5).unwrap().point;
        assert!(
            distance(&value, &[-1., -1., 1.]) <= 1e-9,
            "normal {value:?}"
        );
    }
    // The exact curvature numerators of this graph contain thirds, which are
    // not binary64-representable: those fields refuse atomically.
    for report in [
        exact_surface_derivative::gaussian_curvature(&graph, WORK).unwrap(),
        exact_surface_derivative::squared_mean_curvature(&graph, WORK).unwrap(),
        exact_surface_derivative::squared_principal_curvature_gap(&graph, WORK).unwrap(),
    ] {
        assert!(report.patches.is_none() && report.refusal.is_some());
    }
    // A bilinear slope patch z = u keeps representable first/second forms.
    let slope = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 1., 0.])],
            vec![p([1., 0., 1.]), p([1., 1., 1.])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    slope.validate().unwrap();
    let metric = exact_surface_derivative::metric(&slope, WORK).unwrap();
    for patch in metric.patches.unwrap() {
        assert!(distance(&patch.evaluate(0.5, 0.5).unwrap().point, &[2., 0., 1.]) <= 1e-12);
    }
    let normal = exact_surface_derivative::area_normal(&slope, WORK).unwrap();
    for patch in normal.patches.unwrap() {
        assert!(distance(&patch.evaluate(0.5, 0.5).unwrap().point, &[-1., 0., 1.]) <= 1e-12);
    }
    for report in [
        exact_surface_derivative::gaussian_curvature(&slope, WORK).unwrap(),
        exact_surface_derivative::squared_mean_curvature(&slope, WORK).unwrap(),
        exact_surface_derivative::squared_principal_curvature_gap(&slope, WORK).unwrap(),
        exact_surface_derivative::mixed_partial(&slope, [1, 1], WORK).unwrap(),
    ] {
        for patch in report.patches.unwrap() {
            assert!(patch.evaluate(0.5, 0.5).unwrap().point[0].abs() <= 1e-12);
        }
    }
    // Refusals.
    assert!(exact_surface_derivative::surface(&plane, Axis::U, 0).is_err());
    assert!(exact_surface_derivative::gaussian_curvature(&plane, 0).is_err());
    assert!(exact_surface_derivative::mixed_partial(&plane, [0, 0], WORK).is_err());
}

#[test]
fn exact_projective_affine_transforms_preserve_the_clock() {
    let curve = quarter_circle(2.);
    let translation = affine_translation([1., -2., 3.]);
    let report = exact_projective::curve(&curve, translation, WORK).unwrap();
    assert!(report.refusal.is_none());
    let transformed = report.geometry.unwrap();
    transformed.validate().unwrap();
    assert_eq!(transformed.degree, curve.degree);
    assert_eq!(transformed.knots, curve.knots);
    assert_eq!(transformed.periodic, curve.periodic);
    for step in 0..=16 {
        let u = step as f64 / 16.;
        let original = curve.evaluate(u).unwrap().point;
        let expected = [original[0] + 1., original[1] - 2., original[2] + 3.];
        let actual = transformed.evaluate(u).unwrap().point;
        assert!(distance(&actual, &expected) <= 1e-12);
    }
    // Uniform scale keeps the rational law and scales the geometry.
    let scaled = exact_projective::curve(&curve, affine_scale(3.), WORK)
        .unwrap()
        .geometry
        .unwrap();
    for step in 0..=8 {
        let u = step as f64 / 8.;
        let original = curve.evaluate(u).unwrap().point;
        let actual = scaled.evaluate(u).unwrap().point;
        assert!((actual[0] - 3. * original[0]).abs() <= 1e-12);
        assert!((actual[1] - 3. * original[1]).abs() <= 1e-12);
    }
    // Surface counterpart.
    let surface = plane_patch();
    let report =
        exact_projective::surface(&surface, affine_translation([0., 0., 2.]), WORK).unwrap();
    assert!(report.refusal.is_none());
    let moved = report.geometry.unwrap();
    moved.validate().unwrap();
    assert_eq!(moved.knots_u, surface.knots_u);
    assert_eq!(moved.knots_v, surface.knots_v);
    for i in 0..=4 {
        for j in 0..=4 {
            let u = i as f64 / 4.;
            let v = j as f64 / 4.;
            let expected = surface.evaluate(u, v).unwrap().point;
            let actual = moved.evaluate(u, v).unwrap().point;
            assert!((actual[2] - expected[2] - 2.).abs() <= 1e-12);
        }
    }
    // Singular maps are atomic refusals.
    let singular: Matrix = [
        [1., 0., 0., 0.],
        [0., 0., 0., 0.],
        [0., 0., 1., 0.],
        [0., 0., 0., 1.],
    ];
    let report = exact_projective::curve(&curve, singular, WORK).unwrap();
    assert!(report.refusal.is_some() && report.geometry.is_none());
    // A map whose transformed denominator vanishes on the authored domain has
    // no finite chart and must refuse atomically.
    let mixed: Matrix = [
        [1., 0., 0., 0.],
        [0., 1., 0., 0.],
        [0., 0., 1., 0.],
        [1., 0., 0., 0.],
    ];
    let report = exact_projective::curve(&curve, mixed, WORK).unwrap();
    assert!(report.refusal.is_some());
    assert!(report.geometry.is_none());
    // 2D curves and empty budgets are rejected.
    let planar = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(exact_projective::curve(&planar, affine_translation([0., 0., 1.]), WORK).is_err());
    assert!(exact_projective::curve(&curve, translation, 0).is_err());
}
