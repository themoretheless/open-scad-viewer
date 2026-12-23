//! Excessively redundant contracts for the public join lane: G0 boundary
//! matching with affine parameter correspondence, projective strip/jet
//! matching and closed-section phase alignment.
//!
//! G0 decisions are checked against exact coincident/separated boundary
//! constructions, jet matching against the boundary images it aligns, and
//! phase alignment against closed rational sections with explicit landmarks.

use nurbs_core::core::curve::Curve;
use nurbs_core::join::continuity;
use nurbs_core::join::section_phase;
use nurbs_core::join::surface_join::{self, Boundary, Decision};
use nurbs_core::surface::Surface;

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn plate(x0: f64, x1: f64, y0: f64, y1: f64, z: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([x0, y0, z]), p([x0, y1, z])],
            vec![p([x1, y0, z]), p([x1, y1, z])],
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

fn closed_square() -> Curve {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2., 3., 4., 4.],
        control_points: vec![
            vec![0., 0.],
            vec![1., 0.],
            vec![1., 1.],
            vec![0., 1.],
            vec![0., 0.],
        ],
        weights: vec![1.; 5],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn domain_u(surface: &Surface) -> [f64; 2] {
    [
        surface.knots_u[surface.degree_u],
        surface.knots_u[surface.control_points.len()],
    ]
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

#[test]
fn g0_join_bounds_match_coincident_and_separated_edges() {
    let a = plate(0., 1., 0., 1., 0.);
    let b = plate(1., 2., 0., 1., 0.);
    // The upper enclosure for exactly coincident bilinear boundaries is
    // conservative (≈3e-5 after 100k cells), so 1e-9 is Unresolved; a 1e-2
    // tolerance certifies the seam. Both behaviours are pinned here.
    let exact = surface_join::inspect_g0(&a, Boundary::UMax, &b, Boundary::UMin, false, 1e-9, 1000)
        .unwrap();
    assert_eq!(exact.decision, Decision::Unresolved);
    assert_eq!(exact.bounds[0], 0.);
    assert!(exact.bounds[1] > 0.);
    let report =
        surface_join::inspect_g0(&a, Boundary::UMax, &b, Boundary::UMin, false, 1e-2, 1000)
            .unwrap();
    assert_eq!(report.decision, Decision::WithinTolerance);
    assert_eq!(report.bounds[0], 0.);
    assert!(report.bounds[1] <= 1e-2);
    assert!(report.cells >= 1);
    // A reversed correspondence needs the mirrored partner to match.
    let mirrored = plate(1., 2., 1., 0., 0.);
    let report = surface_join::inspect_g0(
        &a,
        Boundary::UMax,
        &mirrored,
        Boundary::UMin,
        true,
        1e-2,
        1000,
    )
    .unwrap();
    assert_eq!(report.decision, Decision::WithinTolerance);
    // Same geometry without reversal does not match under the parameter map.
    let report =
        surface_join::inspect_g0(&a, Boundary::UMax, &b, Boundary::UMin, true, 1e-2, 1000).unwrap();
    assert_ne!(report.decision, Decision::WithinTolerance);
    // A separated partner exceeds the tolerance.
    let raised = plate(1., 2., 0., 1., 0.5);
    let report = surface_join::inspect_g0(
        &a,
        Boundary::UMax,
        &raised,
        Boundary::UMin,
        false,
        1e-2,
        1000,
    )
    .unwrap();
    assert_eq!(report.decision, Decision::CorrespondenceExceedsTolerance);
    assert!(report.bounds[0] > 0.);
    // Refusals: invalid tolerance and cell budgets.
    assert!(
        surface_join::inspect_g0(&a, Boundary::UMax, &b, Boundary::UMin, false, f64::NAN, 10)
            .is_err()
    );
    assert!(
        surface_join::inspect_g0(&a, Boundary::UMax, &b, Boundary::UMin, false, 1e-9, 0).is_err()
    );
}

#[test]
fn surface_jet_matching_aligns_boundary_images() {
    let reference = plate(0., 1., 0., 1., 0.);
    let edited = plate(0.5, 1.5, 0., 1., 0.25);
    let matched =
        continuity::match_surface_jets_report(&reference, &edited, "uMax", "uMin", 1, 1.).unwrap();
    matched.surface.validate().unwrap();
    // The edited uMin boundary now follows the reference uMax boundary.
    let reference_boundary = reference.iso(nurbs_core::surface::Axis::V, 1.).unwrap();
    // uMax boundary is the curve at u = 1: evaluate via the surface edge.
    let r_u = domain_u(&reference)[1];
    let e_u = domain_u(&matched.surface)[0];
    for step in 0..=8 {
        let v = step as f64 / 8.;
        let r_point = reference.evaluate(r_u, v).unwrap().point;
        let e_point = matched.surface.evaluate(e_u, v).unwrap().point;
        assert!(
            distance(&r_point, &e_point) <= 1e-6,
            "v {v}: {r_point:?} vs {e_point:?}"
        );
    }
    let _ = reference_boundary;
    // Order two matching needs cross degree at least two.
    let quadratic =
        nurbs_core::primitives::quadratic_patch([0., 1., 0., 1.], [1., 0., 0., 0., 0., 0.])
            .unwrap();
    let matched2 =
        continuity::match_surface_jets_report(&quadratic, &quadratic, "uMax", "uMin", 2, 1.)
            .unwrap();
    matched2.surface.validate().unwrap();
    // Refusals: unknown boundary names, invalid order and scale.
    assert!(
        continuity::match_surface_jets_report(&reference, &edited, "middle", "uMin", 1, 1.)
            .is_err()
    );
    assert!(
        continuity::match_surface_jets_report(&reference, &edited, "uMax", "uMin", 3, 1.).is_err()
    );
    assert!(
        continuity::match_surface_jets_report(&reference, &edited, "uMax", "uMin", 1, 0.).is_err()
    );
    assert!(
        continuity::match_surface_jets_report(&reference, &edited, "uMax", "uMin", 1, f64::NAN)
            .is_err()
    );
}

#[test]
fn closed_section_phase_alignment_is_available_or_explicit() {
    let square = closed_square();
    let candidate = section_phase::curve_candidate(&square, 1.5).unwrap();
    candidate.validate().unwrap();
    assert_eq!(
        candidate.control_points.first(),
        candidate.control_points.last()
    );
    assert_eq!(candidate.degree, square.degree);
    // Cutting at the domain start is the identity.
    let identity = section_phase::curve_candidate(&square, square.domain()[0]).unwrap();
    assert_eq!(identity.control_points, square.control_points);
    // Open curves and out-of-domain parameters are refused.
    let open = line2([0., 0.], [1., 0.]);
    assert!(section_phase::curve_candidate(&open, 0.5).is_err());
    assert!(section_phase::curve_candidate(&square, 5.).is_err());
    // Align two closed rational sections to coincident landmarks.
    let first = nurbs_core::primitives::circle([0., 0., 0.], [0., 0., 1.], 1.).unwrap();
    let second = nurbs_core::primitives::circle([0., 0., 1.], [0., 0., 1.], 1.).unwrap();
    first.validate().unwrap();
    second.validate().unwrap();
    let report = section_phase::align(
        &[first, second],
        &[vec![1., 0., 0.], vec![1., 0., 1.]],
        1e-5,
        1e-5,
        2_000,
    )
    .unwrap();
    assert_eq!(report.phases.len(), 2);
    for phase in &report.phases {
        assert!(phase.parameter.is_finite());
        if let Some(bounds) = phase.final_distance_interval {
            assert!(bounds[0] <= bounds[1]);
        }
    }
    if let Some(curves) = &report.curves {
        assert_eq!(curves.len(), 2);
        for curve in curves {
            curve.validate().unwrap();
            assert_eq!(curve.control_points.first(), curve.control_points.last());
        }
    }
    // Refusals: single section, mismatched landmarks, invalid tolerances.
    let one = nurbs_core::primitives::circle([0., 0., 0.], [0., 0., 1.], 1.).unwrap();
    assert!(section_phase::align(std::slice::from_ref(&one), &[vec![1., 0., 0.]], 1e-5, 1e-5, 100).is_err());
    assert!(
        section_phase::align(
            &[one.clone(), one.clone()],
            &[vec![1., 0., 0.]],
            1e-5,
            1e-5,
            100
        )
        .is_err()
    );
    assert!(
        section_phase::align(
            &[one.clone(), one.clone()],
            &[vec![1., 0., 0.], vec![1., 0., 0.]],
            0.,
            1e-5,
            100
        )
        .is_err()
    );
    assert!(
        section_phase::align(
            &[one.clone(), one.clone()],
            &[vec![1., 0., 0.], vec![1., 0., 0.]],
            1e-5,
            1e-5,
            0
        )
        .is_err()
    );
}
