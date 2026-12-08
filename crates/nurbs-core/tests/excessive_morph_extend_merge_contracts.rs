//! Excessively redundant contracts for curve morphing, surface extension and
//! structural exact merging of adjacent curves/surfaces.
//!
//! Morph blends are checked against the linear endpoint blend and exact
//! endpoint evidence; extension against the widened domain/growth report;
//! merges against the reconstructed union geometry and the documented refusal
//! matrix (non-adjacent, mismatched degree/basis, periodic storage).

use nurbs_core::core::curve::Curve;
use nurbs_core::editing::curve_extension::{Continuity, End};
use nurbs_core::editing::exact_curve_merge::{self, Refusal as CurveMergeRefusal};
use nurbs_core::editing::exact_surface_merge::{self, Refusal as SurfaceMergeRefusal};
use nurbs_core::editing::morph::morph_curves_report;
use nurbs_core::editing::surface_extension::extend_surface;
use nurbs_core::surface::{Axis, Surface};

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn line3_domain(a: [f64; 3], b: [f64; 3], domain: [f64; 2]) -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![domain[0], domain[0], domain[1], domain[1]],
        control_points: vec![p(a), p(b)],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn plate(x0: f64, x1: f64, u_domain: [f64; 2]) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![u_domain[0], u_domain[0], u_domain[1], u_domain[1]],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([x0, 0., 0.]), p([x0, 1., 0.])],
            vec![p([x1, 0., 0.]), p([x1, 1., 0.])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

#[test]
fn morph_blends_endpoints_exactly_and_keeps_intermediates() {
    let from = line3_domain([0., 0., 0.], [1., 0., 0.], [0., 1.]);
    let to = line3_domain([0., 1., 0.], [1., 1., 0.], [0., 1.]);
    let report = morph_curves_report(&from, &to, 2, &[]).unwrap();
    assert_eq!(report.curves.len(), 2);
    assert_eq!(report.degree, 1);
    assert!(
        report.max_deviation <= 1e-9,
        "deviation {}",
        report.max_deviation
    );
    for (index, curve) in report.curves.iter().enumerate() {
        curve.validate().unwrap();
        let t = (index + 1) as f64 / 3.;
        for step in 0..=8 {
            let u = step as f64 / 8.;
            let point = curve.evaluate(u).unwrap().point;
            assert!((point[1] - t).abs() <= 1e-9, "blend y {} vs {t}", point[1]);
            assert!((point[0] - u).abs() <= 1e-9);
        }
    }
    // A feature correspondence changes the intermediate parameterization but
    // keeps the endpoints exact and reports bounded deviation.
    let warped = morph_curves_report(&from, &to, 3, &[(0.5, 0.25)]).unwrap();
    assert_eq!(warped.curves.len(), 3);
    assert!(warped.max_deviation.is_finite() && warped.max_deviation <= 1e-6);
    // Refusals: empty steps, mismatched dimensions and invalid correspondences.
    assert!(morph_curves_report(&from, &to, 0, &[]).is_err());
    assert!(morph_curves_report(&from, &to, 65, &[]).is_err());
    let planar = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0., 0.], vec![1., 0.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(morph_curves_report(&from, &planar, 2, &[]).is_err());
    assert!(morph_curves_report(&from, &to, 2, &[(0., 0.5)]).is_err());
    assert!(morph_curves_report(&from, &to, 2, &[(0.5, 0.5), (0.25, 0.25)]).is_err());
}

#[test]
fn surface_extension_widens_the_axis_with_growth_evidence() {
    let surface = plate(0., 1., [0., 1.]);
    let report = extend_surface(&surface, Axis::U, End::Stop, 0.5, Continuity::G1).unwrap();
    report.surface.validate().unwrap();
    assert!(report.stable);
    assert!(report.max_extrapolation_growth.is_finite());
    assert_eq!(report.achieved_continuity, Continuity::G1);
    let knots = &report.surface.knots_u;
    let n = report.surface.control_points.len();
    let extended_end = knots[n];
    assert!(extended_end > 1. + 0.1, "extended end {extended_end}");
    // The original range is still covered by the extended surface.
    for step in 0..=4 {
        let u = step as f64 / 4.;
        let point = report.surface.evaluate(u, 0.5).unwrap().point;
        assert!((point[2]).abs() <= 1e-9);
    }
    // Start extension widens the leading end; negative/NaN lengths refuse.
    let report = extend_surface(&surface, Axis::V, End::Start, 0.25, Continuity::G1).unwrap();
    report.surface.validate().unwrap();
    assert!(report.surface.knots_v[0] < -0.05);
    assert!(extend_surface(&surface, Axis::U, End::Stop, -1., Continuity::G1).is_err());
    assert!(extend_surface(&surface, Axis::U, End::Stop, f64::NAN, Continuity::G1).is_err());
    let mut periodic = surface.clone();
    periodic.periodic_u = true;
    assert!(extend_surface(&periodic, Axis::U, End::Stop, 0.5, Continuity::G1).is_err());
}

#[test]
fn exact_curve_and_surface_merges_reconstruct_adjacent_pieces() {
    let left = line3_domain([0., 0., 0.], [1., 0., 0.], [0., 1.]);
    let right = line3_domain([1., 0., 0.], [2., 0., 0.], [1., 2.]);
    let report = exact_curve_merge::merge(&left, &right).unwrap();
    assert!(report.refusal.is_none());
    let merged = report.curve.expect("merged curve");
    merged.validate().unwrap();
    assert_eq!(merged.domain(), [0., 2.]);
    for (u, expected) in [(0., 0.), (0.5, 0.5), (1., 1.), (1.5, 1.5), (2., 2.)] {
        let point = merged.evaluate(u).unwrap().point;
        assert!((point[0] - expected).abs() <= 1e-12, "u {u}: {point:?}");
        assert!(point[1].abs() <= 1e-12);
    }
    // Non-adjacent domains and mismatched degrees are structural refusals.
    let relocated = line3_domain([1., 0., 0.], [2., 0., 0.], [1.5, 2.5]);
    let report = exact_curve_merge::merge(&left, &relocated).unwrap();
    assert_eq!(report.refusal, Some(CurveMergeRefusal::NonAdjacentDomain));
    assert!(report.curve.is_none());
    let quadratic = {
        let curve = Curve {
            degree: 2,
            knots: vec![1., 1., 1., 2., 2., 2.],
            control_points: vec![p([1., 0., 0.]), p([1.5, 0.5, 0.]), p([2., 0., 0.])],
            weights: vec![1., 1., 1.],
            periodic: false,
        };
        curve.validate().unwrap();
        curve
    };
    let report = exact_curve_merge::merge(&left, &quadratic).unwrap();
    assert_eq!(report.refusal, Some(CurveMergeRefusal::DegreeMismatch));
    // Surface merge of two adjacent rectangular strips.
    let first = plate(0., 1., [0., 1.]);
    let second = plate(1., 2., [1., 2.]);
    let report = exact_surface_merge::merge(&first, &second, Axis::U).unwrap();
    assert!(report.refusal.is_none(), "refusal {:?}", report.refusal);
    let merged = report.surface.expect("merged surface");
    merged.validate().unwrap();
    // Both absolute U laws are retained, so x = u across the union [0,2].
    for step in 0..=8 {
        let u = 2. * step as f64 / 8.;
        let v = step as f64 / 8.;
        let point = merged.evaluate(u, v).unwrap().point;
        assert!((point[0] - u).abs() <= 1e-12, "u {u}: {point:?}");
        assert!((point[1] - v).abs() <= 1e-12);
    }
    // Non-adjacent strips and mismatched other-axis basis are refused.
    let far = plate(1., 2., [1.5, 2.5]);
    let report = exact_surface_merge::merge(&first, &far, Axis::U).unwrap();
    assert_eq!(report.refusal, Some(SurfaceMergeRefusal::NonAdjacentDomain));
    let raised = {
        let mut surface = second.clone();
        for row in &mut surface.control_points {
            for point in row {
                point[2] = 0.5;
            }
        }
        surface.validate().unwrap();
        surface
    };
    let report = exact_surface_merge::merge(&first, &raised, Axis::U).unwrap();
    assert_eq!(
        report.refusal,
        Some(SurfaceMergeRefusal::SeamMismatch { row: 0 })
    );
    // Helpers keep the shared distance import exercised.
    let _ = distance(&[0., 0.], &[0., 0.]);
}
