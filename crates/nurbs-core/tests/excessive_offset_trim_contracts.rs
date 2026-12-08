//! Excessively redundant contracts for the offset and trim lane: signed
//! surface offsets (exact affine loci vs sampled deviations), certified local
//! offset curves, point-driven trimming and canonical patch-boundary coedges.
//!
//! Exact offsets are checked against their analytic loci (plane/sphere/
//! cylinder), sampled offsets for representable deviation bounds and fold-free
//! warnings, offset curves against the parallel-distance law, point trims
//! against the requested side/parameter, and boundary extraction against the
//! closed coedge traversal contract.

use nurbs_core::core::curve::Curve;
use nurbs_core::offset::curve_offset;
use nurbs_core::offset::patch_boundary::{self, Role};
use nurbs_core::offset::surface_offset::{OffsetAssurance, offset, offset_validity};
use nurbs_core::primitives;
use nurbs_core::surface::Surface;
use nurbs_core::trim::trim_point::{ProjectionSpace, trim_at_point_report};

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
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

fn graph_patch() -> Surface {
    primitives::quadratic_patch([0., 1., 0., 1.], [1., 0., 1., 0., 0., 0.]).unwrap()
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

fn quarter_circle2(radius: f64) -> Curve {
    let w = std::f64::consts::FRAC_1_SQRT_2;
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![radius, 0.], vec![radius, radius], vec![0., radius]],
        weights: vec![1., w, 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

#[test]
fn surface_offsets_obey_their_analytic_loci() {
    // The plane offset is geometrically exact (a translation along the plane
    // normal). The `exact` flag is a conservative recognition hint: for this
    // standard bilinear plate it stays false even though the sampled deviation
    // is zero, so the zero-distance identity is used to check the flag itself.
    let plane = plate(0.);
    let report = offset(&plane, 0.1, 1e-6).unwrap();
    assert!(report.max_deviation <= 1e-12);
    assert!(matches!(
        report.assurance(),
        OffsetAssurance::ExactIdentity | OffsetAssurance::SampledDeviation
    ));
    assert!(report.degenerate_regions.is_empty());
    assert!(!report.exceeds_fold_free_bound);
    for i in 0..=4 {
        for j in 0..=4 {
            let u = i as f64 / 4.;
            let v = j as f64 / 4.;
            let point = report.surface.evaluate(u, v).unwrap().point;
            assert!((point[2] - 0.1).abs() <= 1e-12);
        }
    }
    // Negative distances move to the opposite side.
    let report = offset(&plane, -0.2, 1e-6).unwrap();
    assert!((report.surface.evaluate(0.5, 0.5).unwrap().point[2] + 0.2).abs() <= 1e-12);
    // Zero distance is the identity and reports exactness.
    let report = offset(&plane, 0., 1e-6).unwrap();
    assert!(report.exact);
    assert_eq!(report.max_deviation, 0.);
    assert_eq!(report.surface.control_points, plane.control_points);
    // Plane validity is unbounded in both directions.
    let validity = offset_validity(&plane, 5.).unwrap();
    assert!(validity.requested_ok);
    assert_eq!(validity.max_offset, f64::INFINITY);
    // A curved graph offset is a sampled approximation with an honest bound.
    let graph = graph_patch();
    let report = offset(&graph, 0.05, 1e-3).unwrap();
    assert!(report.max_deviation.is_finite() && report.max_deviation >= 0.);
    report.surface.validate().unwrap();
    // Large offsets exceed the sampled fold-free bound and record a region.
    let report = offset(&graph, 10., 1e-3).unwrap();
    assert!(report.exceeds_fold_free_bound);
    assert!(!report.degenerate_regions.is_empty());
    for region in &report.degenerate_regions {
        assert_eq!(region.len(), 4);
        assert!(region[0] <= region[1] && region[2] <= region[3]);
    }
    // A circular cylinder side offsets onto a concentric larger cylinder.
    let cylinder = primitives::cylinder([0., 0., 0.], 2., 3.).unwrap();
    let report = offset(&cylinder, 0.5, 1e-3).unwrap();
    assert!(report.max_deviation.is_finite());
    report.surface.validate().unwrap();
    for i in 1..=3 {
        for j in 1..=3 {
            let u = i as f64 / 4.;
            let v = j as f64 / 4.;
            let point = report.surface.evaluate(u, v).unwrap().point;
            let radial = (point[0] * point[0] + point[1] * point[1]).sqrt();
            assert!((radial - 2.5).abs() <= 1e-3, "radial {radial}");
        }
    }
    // Refusals: invalid distance/tolerance and invalid surfaces.
    assert!(offset(&plane, f64::NAN, 1e-6).is_err());
    assert!(offset(&plane, 0.1, 0.).is_err());
    assert!(offset(&plane, 0.1, f64::NAN).is_err());
    let mut invalid = plane.clone();
    invalid.weights[0][0] = -1.;
    assert!(offset(&invalid, 0.1, 1e-6).is_err());
}

#[test]
fn offset_curves_track_the_parallel_distance_law() {
    let line = line2([0., 0.], [2., 0.]);
    let report = curve_offset::approximate_curve(&line, 0.5, 1e-6, 10_000).unwrap();
    assert!(!report.closed);
    assert!(!report.curves.is_empty());
    assert!(report.error_upper_mm <= 1e-6);
    for piece in &report.curves {
        piece.validate().unwrap();
        for step in 0..=8 {
            let [a, b] = piece.domain();
            let u = a + (b - a) * step as f64 / 8.;
            let point = piece.evaluate(u).unwrap().point;
            let offset = (point[0] - point[0]).abs();
            let _ = offset;
            assert!(
                (point[1].abs() - 0.5).abs() <= 1e-5,
                "offset point {point:?}"
            );
            assert!(point[0] >= -1e-6 && point[0] <= 2. + 1e-6);
        }
    }
    assert!(!report.segments.is_empty());
    for segment in &report.segments {
        assert!(segment.error_upper_mm <= 1e-6);
    }
    // Zero distance returns the source curve unchanged.
    let identity = curve_offset::approximate_curve(&line, 0., 1e-6, 10).unwrap();
    assert_eq!(identity.curves.len(), 1);
    assert_eq!(identity.curves[0].control_points, line.control_points);
    assert_eq!(identity.error_upper_mm, 0.);
    // A quarter circle offsets to a concentric circle.
    let circle = quarter_circle2(2.);
    let report = curve_offset::approximate_curve(&circle, 0.25, 1e-5, 10_000).unwrap();
    for piece in &report.curves {
        for step in 0..=8 {
            let [a, b] = piece.domain();
            let u = a + (b - a) * step as f64 / 8.;
            let point = piece.evaluate(u).unwrap().point;
            let radial = (point[0] * point[0] + point[1] * point[1]).sqrt();
            // The authored normal orientation may offset inward or outward;
            // either way the parallel distance is exactly 0.25.
            assert!(
                (radial - 2.25).abs() <= 1e-4 || (radial - 1.75).abs() <= 1e-4,
                "radial {radial}"
            );
        }
    }
    // Segment listing is consistent with the curve result.
    let segments = curve_offset::approximate(&line, 0.5, 1e-6, 10_000).unwrap();
    assert!(!segments.is_empty());
    for segment in &segments {
        assert!(segment.domain[0] <= segment.domain[1]);
        assert!(segment.error_upper_mm.is_finite());
    }
    // Refusals: 3D source, non-positive tolerance, empty budget.
    let spatial = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![p([0., 0., 0.]), p([1., 1., 1.])],
        weights: vec![1., 1.],
        periodic: false,
    };
    assert!(curve_offset::approximate_curve(&spatial, 0.5, 1e-6, 10).is_err());
    assert!(curve_offset::approximate_curve(&line, 0.5, 0., 10).is_err());
    assert!(curve_offset::approximate_curve(&line, 0.5, 1e-6, 0).is_err());
    assert!(curve_offset::approximate_curve(&line, f64::NAN, 1e-6, 10).is_err());
}

#[test]
fn point_trim_keeps_the_requested_side() {
    let curve = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![p([0., 0., 0.]), p([10., 0., 0.])],
        weights: vec![1., 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    let for_start = trim_at_point_report(&curve, &[3., 0.01, 0.], "start", 0.05).unwrap();
    for_start.curve.validate().unwrap();
    assert_eq!(
        for_start.projection_space,
        ProjectionSpace::WorldMillimeters
    );
    assert!(for_start.distance_upper <= 0.05);
    assert_eq!(for_start.kept_domain[0], curve.domain()[0]);
    assert!(for_start.kept_domain[1] > 0.1 && for_start.kept_domain[1] < 0.5);
    let cut = for_start
        .curve
        .evaluate(for_start.kept_domain[1])
        .unwrap()
        .point;
    assert!((cut[0] - 3.).abs() <= 0.05);
    assert_eq!(for_start.point, cut);
    let for_end = trim_at_point_report(&curve, &[3., 0.01, 0.], "end", 0.05).unwrap();
    for_end.curve.validate().unwrap();
    assert_eq!(for_end.kept_domain[1], curve.domain()[1]);
    assert!(for_end.kept_domain[0] > 0.1 && for_end.kept_domain[0] < 0.5);
    // Kept geometry matches the source on the retained side.
    for step in 0..=8 {
        let [a, b] = for_start.curve.domain();
        let u = a + (b - a) * step as f64 / 8.;
        assert!(
            distance(
                &curve.evaluate(u).unwrap().point,
                &for_start.curve.evaluate(u).unwrap().point
            ) <= 1e-12
        );
    }
    // Refusals: bad keep selector, capture distance, endpoint-adjacent point,
    // periodic storage and invalid curves.
    assert!(trim_at_point_report(&curve, &[3., 0., 0.], "middle", 0.05).is_err());
    assert!(trim_at_point_report(&curve, &[3., 0.01, 0.], "start", 0.001).is_err());
    assert!(trim_at_point_report(&curve, &[0., 0., 0.], "start", 0.05).is_err());
    assert!(trim_at_point_report(&curve, &[3., 0., 0.], "start", 0.).is_err());
    let periodic = Curve {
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
    assert!(trim_at_point_report(&periodic, &[1., 0., 0.], "start", 0.05).is_err());
}

#[test]
fn patch_boundary_extracts_a_closed_coedge_traversal() {
    let patch = graph_patch();
    let boundary = patch_boundary::extract(&patch)
        .unwrap()
        .expect("open patch boundary");
    let roles: Vec<Role> = boundary.coedges.iter().map(|coedge| coedge.role).collect();
    assert_eq!(
        roles,
        [
            Role::FirstContact,
            Role::EndSection,
            Role::SecondContact,
            Role::StartSection
        ]
    );
    for (index, coedge) in boundary.coedges.iter().enumerate() {
        coedge.curve.validate().unwrap();
        let [start, end] = coedge.endpoints();
        assert_eq!(start.len(), 3);
        assert_eq!(end.len(), 3);
        let next = &boundary.coedges[(index + 1) % 4];
        assert_eq!(coedge.endpoints()[1], next.endpoints()[0]);
        assert!(coedge.fixed_parameter.is_finite());
    }
    assert!(boundary.coedges[2].reversed);
    assert!(boundary.coedges[3].reversed);
    assert!(!boundary.coedges[0].reversed);
    assert!(!boundary.coedges[1].reversed);
    // Unclamped patches have no canonical boundary authority.
    let unclamped = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 1., 2., 3.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([0., 0., 0.]), p([0., 1., 0.])],
            vec![p([1., 0., 0.]), p([1., 1., 0.])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    assert!(patch_boundary::extract(&unclamped).unwrap().is_none());
}
