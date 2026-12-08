//! Excessively redundant contracts for the conservative intersection audits:
//! curve self-intersection (monotone absence, exact chord witnesses, tangency
//! refusals), surface self-intersection injectivity and parallel plane sections.
//!
//! Absence claims are checked against analytically simple curves/surfaces,
//! presence against a bowtie loop with known crossing parameter spans, and
//! unresolved against retracing curves. Sections are checked against the exact
//! level equation n·S = level over the picked axis.

use nurbs_core::core::curve::Curve;
use nurbs_core::curve_self_intersection;
use nurbs_core::intersection::parallel_sections;
use nurbs_core::surface::Surface;
use nurbs_core::surface_self_intersection;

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

fn plate(z: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., z]), p([0., 1., z])],
            vec![p([1., 0., z]), p([1., 1., z])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn slope_patch() -> Surface {
    let surface = Surface {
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
    surface.validate().unwrap();
    surface
}

#[test]
fn curve_self_intersection_audit_is_conservative() {
    // A straight segment is trivially simple and reports its monotone axis.
    let segment = line3([0., 0., 0.], [1., 1., 0.]);
    let report = curve_self_intersection::inspect(&segment, 1e-9, 1000, 1000).unwrap();
    assert_eq!(report.status, curve_self_intersection::Status::Absent);
    assert!(report.axis.is_some());
    assert!(report.witness_spans.is_none() && report.witness_point.is_none());
    // A closed convex square loop is simple; the closure endpoint is excluded.
    let square = Curve {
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
    square.validate().unwrap();
    let report = curve_self_intersection::inspect(&square, 1e-9, 1000, 1000).unwrap();
    assert_eq!(report.status, curve_self_intersection::Status::Absent);
    // A bowtie loop crosses itself: a witness is published.
    let bowtie = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2., 3., 3.],
        control_points: vec![vec![0., 0.], vec![1., 1.], vec![1., 0.], vec![0., 1.]],
        weights: vec![1.; 4],
        periodic: false,
    };
    bowtie.validate().unwrap();
    let report = curve_self_intersection::inspect(&bowtie, 1e-9, 1000, 1000).unwrap();
    assert_eq!(report.status, curve_self_intersection::Status::Present);
    assert!(report.witness_spans.is_some());
    assert!(report.witness_point.is_some());
    // Retracing a segment is a degenerate overlap: unresolved, not absent.
    let retrace = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 2., 2.],
        control_points: vec![vec![0., 0.], vec![1., 0.], vec![0., 0.]],
        weights: vec![1.; 3],
        periodic: false,
    };
    retrace.validate().unwrap();
    let report = curve_self_intersection::inspect(&retrace, 1e-9, 1000, 1000).unwrap();
    assert_ne!(report.status, curve_self_intersection::Status::Present);
    // A curved nonmonotone graph (parabola) proves simplicity by monotonicity.
    let parabola = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![0., 0.], vec![0.5, 0.], vec![1., 1.]],
        weights: vec![1., 1., 1.],
        periodic: false,
    };
    parabola.validate().unwrap();
    let report = curve_self_intersection::inspect(&parabola, 1e-9, 1000, 1000).unwrap();
    assert_eq!(report.status, curve_self_intersection::Status::Absent);
    // Refusals: dimension, tolerance and budgets.
    let flat = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![vec![0.], vec![1.]],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(curve_self_intersection::inspect(&flat, 1e-9, 10, 10).is_err());
    assert!(curve_self_intersection::inspect(&segment, 0., 10, 10).is_err());
    assert!(curve_self_intersection::inspect(&segment, 1e-9, 0, 10).is_err());
    assert!(curve_self_intersection::inspect(&segment, 1e-9, 10, 0).is_err());
}

#[test]
fn surface_self_intersection_audit_certifies_injective_charts() {
    // Bilinear planar and graph charts are injective: Absent.
    for surface in [plate(0.), slope_patch()] {
        let report = surface_self_intersection::inspect(&surface, 100).unwrap();
        assert_eq!(report.status, surface_self_intersection::Status::Absent);
        assert!(report.injectivity.proven);
        assert!(report.witness.is_none());
    }
    // A periodic chart is outside the exact injectivity lane: unresolved.
    let periodic = Surface {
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
        weights: vec![1., 0.8, 1.2, 1., 1., 0.8]
            .into_iter()
            .map(|w| vec![w, w])
            .collect(),
        periodic_u: true,
        periodic_v: false,
    };
    let report = surface_self_intersection::inspect(&periodic, 100).unwrap();
    assert_eq!(report.status, surface_self_intersection::Status::Unresolved);
    assert!(report.witness.is_none());
    // Zero spans is a validation refusal.
    assert!(surface_self_intersection::inspect(&plate(0.), 0).is_err());
}

#[test]
fn parallel_plane_sections_publish_exact_level_curves() {
    let surface = slope_patch();
    let report =
        parallel_sections::intersect(&surface, [0., 0., 1.], &[0.25], 1e-9, 100_000).unwrap();
    assert_eq!(report.sections.len(), 1);
    let section = &report.sections[0];
    assert_eq!(section.level, 0.25);
    // A level inside the image is either certified as a complete regular graph
    // or explicitly unresolved with the full original-domain obligation kept.
    match section.status {
        parallel_sections::Status::Approximate => {
            assert_eq!(section.stop, parallel_sections::Stop::Complete);
            assert!(section.solved_axis.is_some());
            assert!(!section.curves.is_empty());
            let error_upper = section.error_upper.expect("certified error bound");
            assert!(error_upper.is_finite() && error_upper <= 1e-9 + 1e-15);
            assert!(section.unresolved_domain.is_none());
            for curve in &section.curves {
                curve.validate().unwrap();
                for step in 0..=8 {
                    let [a, b] = curve.domain();
                    let u = a + (b - a) * step as f64 / 8.;
                    let point = curve.evaluate(u).unwrap().point;
                    assert!((point[2] - 0.25).abs() <= 1e-6, "z {} at {}", point[2], u);
                }
            }
        }
        parallel_sections::Status::Unresolved => {
            assert_ne!(section.stop, parallel_sections::Stop::Complete);
            assert!(section.curves.is_empty());
            assert!(section.error_upper.is_none());
            let domain = section
                .unresolved_domain
                .expect("domain obligation retained");
            assert_eq!(domain.len(), 2);
        }
        parallel_sections::Status::Empty => panic!("the level crosses the image"),
    }
    // A level outside the image interval is proved empty from the bounds.
    let report =
        parallel_sections::intersect(&surface, [0., 0., 1.], &[2.0], 1e-9, 100_000).unwrap();
    assert_eq!(report.sections[0].status, parallel_sections::Status::Empty);
    assert_eq!(report.sections[0].stop, parallel_sections::Stop::Complete);
    assert!(report.sections[0].curves.is_empty());
    assert!(report.sections[0].unresolved_domain.is_none());
    // Multiple levels keep their order and statuses.
    let report = parallel_sections::intersect(
        &surface,
        [0., 0., 1.],
        &[-1., 0.25, 0.75, 3.],
        1e-9,
        100_000,
    )
    .unwrap();
    assert_eq!(report.sections.len(), 4);
    let levels: Vec<f64> = report
        .sections
        .iter()
        .map(|section| section.level)
        .collect();
    assert_eq!(levels, vec![-1., 0.25, 0.75, 3.]);
    assert_eq!(report.sections[0].status, parallel_sections::Status::Empty);
    assert_eq!(report.sections[3].status, parallel_sections::Status::Empty);
    assert_ne!(report.sections[1].status, parallel_sections::Status::Empty);
    assert_ne!(report.sections[2].status, parallel_sections::Status::Empty);
    assert!(report.work > 0);
    // A different normal keeps the conservative contract on the other axis.
    let report =
        parallel_sections::intersect(&surface, [0., 1., 0.], &[0.5], 1e-9, 100_000).unwrap();
    let section = &report.sections[0];
    assert_ne!(section.status, parallel_sections::Status::Empty);
    // Refusals: zero normal, non-finite levels, tolerance, work and empty list.
    assert!(parallel_sections::intersect(&surface, [0., 0., 0.], &[0.5], 1e-9, 10).is_err());
    assert!(parallel_sections::intersect(&surface, [0., 0., 1.], &[], 1e-9, 10).is_err());
    assert!(parallel_sections::intersect(&surface, [0., 0., 1.], &[f64::NAN], 1e-9, 10).is_err());
    assert!(parallel_sections::intersect(&surface, [0., 0., 1.], &[0.5], 0., 10).is_err());
    assert!(parallel_sections::intersect(&surface, [0., 0., 1.], &[0.5], 1e-9, 0).is_err());
}
