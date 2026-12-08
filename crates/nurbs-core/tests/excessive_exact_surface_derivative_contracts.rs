//! Excessively redundant contracts for exact original-clock surface partial
//! fields and the curvature kernels derived from them.

use nurbs_core::editing::exact_surface_derivative::{
    Axis, area_normal, gaussian_curvature, metric, mixed_partial, squared_mean_curvature,
    squared_principal_curvature_gap, surface,
};
use nurbs_core::surface::Surface;

const WORK: u64 = 1_000_000;

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// z = u*v hyperbolic paraboloid (degree 2 in both directions).
fn saddle() -> Surface {
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 0.5, 0.], vec![0., 1., 0.]],
            vec![vec![0.5, 0., 0.], vec![0.5, 0.5, 0.25], vec![0.5, 1., 0.]],
            vec![vec![1., 0., 0.], vec![1., 0.5, 0.], vec![1., 1., 0.]],
        ],
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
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

fn numeric_curvature(s: &Surface, u: f64, v: f64) -> (f64, f64, f64) {
    let e = s.evaluate(u, v).unwrap();
    let (su, sv) = e.first_derivatives().expect("first derivatives");
    let (suu, suv, svv) = e.second_derivatives().expect("second derivatives");
    let ee = dot(su, su);
    let f = dot(su, sv);
    let g = dot(sv, sv);
    let n = cross(su, sv);
    let norm = dot(n, n).sqrt();
    let l = dot(suu, n) / norm;
    let m = dot(suv, n) / norm;
    let nn = dot(svv, n) / norm;
    let denominator = ee * g - f * f;
    let k = (l * nn - m * m) / denominator;
    let h = (ee * nn - 2. * f * m + g * l) / (2. * denominator);
    (k, h, 4. * h * h - 4. * k)
}

fn patch_value(report_patches: &[Surface], u: f64, v: f64) -> [f64; 3] {
    report_patches[0].evaluate(u, v).unwrap().point
}

#[test]
fn exact_partial_fields_match_numeric_derivatives() {
    let s = saddle();
    // U-major exact derivative field equals the numeric first derivative.
    let report = surface(&s, Axis::U, WORK).unwrap();
    assert!(report.refusal.is_none());
    let patches = report.patches.expect("U derivative patches");
    assert!(!patches.is_empty());
    assert!(report.work_used > 0);
    for u in [0.2, 0.5, 0.8] {
        for v in [0.2, 0.5, 0.8] {
            let exact = patch_value(&patches, u, v);
            let (su, _) = s.evaluate(u, v).unwrap().first_derivatives().unwrap();
            for axis in 0..3 {
                assert!((exact[axis] - su[axis]).abs() <= 1e-9, "u {u} v {v}");
            }
        }
    }
    let report = surface(&s, Axis::V, WORK).unwrap();
    let patches = report.patches.expect("V derivative patches");
    for u in [0.25, 0.75] {
        let exact = patch_value(&patches, u, 0.4);
        let (_, sv) = s.evaluate(u, 0.4).unwrap().first_derivatives().unwrap();
        for axis in 0..3 {
            assert!((exact[axis] - sv[axis]).abs() <= 1e-9);
        }
    }
    // Mixed second partial matches the numeric duv field.
    let report = mixed_partial(&s, [1, 1], WORK).unwrap();
    let patches = report.patches.expect("mixed partial patches");
    for u in [0.3, 0.7] {
        let exact = patch_value(&patches, u, 0.5);
        let (_, duv, _) = s.evaluate(u, 0.5).unwrap().second_derivatives().unwrap();
        for axis in 0..3 {
            assert!((exact[axis] - duv[axis]).abs() <= 1e-9);
        }
    }
    // The area-normal field is the numeric cross product of the tangents.
    let report = area_normal(&s, WORK).unwrap();
    let patches = report.patches.expect("area normal patches");
    let normal = patch_value(&patches, 0.5, 0.5);
    let (su, sv) = s.evaluate(0.5, 0.5).unwrap().first_derivatives().unwrap();
    let expected = cross(su, sv);
    for axis in 0..3 {
        assert!((normal[axis] - expected[axis]).abs() <= 1e-9);
    }
    // Metric field publishes the first fundamental form of the flat plane.
    let flat = plane();
    let report = metric(&flat, WORK).unwrap();
    assert!(
        report.patches.is_some(),
        "metric refusal {:?}",
        report.refusal
    );
    assert!(report.refusal.is_none());
    // Invalid work budgets are refused without a partial field.
    assert!(surface(&s, Axis::U, 0).is_err());
    assert!(mixed_partial(&s, [1, 1], 0).is_err());
    // Finding: the quadratic saddles' exact Gaussian curvature is not
    // representable as stored NURBS data and the kernel refuses atomically.
    let curved = gaussian_curvature(&s, WORK).unwrap();
    assert!(curved.patches.is_none());
    assert_eq!(
        curved.refusal,
        Some(nurbs_core::editing::exact_surface_derivative::Refusal::NotRepresentable)
    );
}

#[test]
fn curvature_kernels_match_the_numeric_oracle() {
    // A flat plane has identically zero curvature kernels.
    let s = plane();
    let kernels: [(&str, nurbs_core::editing::exact_surface_derivative::Report); 3] = [
        ("gaussian", gaussian_curvature(&s, WORK).unwrap()),
        ("mean", squared_mean_curvature(&s, WORK).unwrap()),
        ("gap", squared_principal_curvature_gap(&s, WORK).unwrap()),
    ];
    for (name, report) in kernels {
        assert!(report.refusal.is_none(), "{name}: {:?}", report.refusal);
        let patches = report.patches.expect("curvature patches");
        assert!(!patches.is_empty());
        for u in [0.1, 0.5, 0.9] {
            for v in [0.1, 0.5, 0.9] {
                let (k, h, gap) = numeric_curvature(&s, u, v);
                let expected = match name {
                    "gaussian" => k,
                    "mean" => h * h,
                    _ => gap,
                };
                let actual = patch_value(&patches, u, v)[0];
                assert!(
                    (actual - expected).abs() <= 1e-6,
                    "{name} at ({u},{v}): {actual} vs {expected}"
                );
            }
        }
    }
    // Zero budgets are refused.
    assert!(gaussian_curvature(&s, 0).is_err());
    assert!(squared_mean_curvature(&s, 0).is_err());
}
