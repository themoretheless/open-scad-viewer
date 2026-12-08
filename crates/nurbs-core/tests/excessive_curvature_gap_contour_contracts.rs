//! Excessively redundant contracts for curvature-gap threshold refinement,
//! contour chart slope/second derivative, plane sectioning and point distance.
//!
//! Representable surfaces (plane, slope) have an identically zero squared gap,
//! which fixes the refinement classification to `AtMost` and the threshold
//! graph to `NoContour`; curved graph patches are only required to publish an
//! explicit graph (or a typed refusal) and never a fabricated contour.

use nurbs_core::core::curve::Curve;
use nurbs_core::editing::exact_surface_derivative::{
    self, Axis, CurvatureGapComparison, CurvatureGapContourSpec, CurvatureGapGraph,
};
use nurbs_core::surface::Surface;

const WORK: u64 = 1_000_000;

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn plane() -> Surface {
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

fn slope() -> Surface {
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

fn graph() -> Surface {
    nurbs_core::primitives::quadratic_patch([0., 1., 0., 1.], [1., 0., 1., 0., 0., 0.]).unwrap()
}

#[test]
fn zero_gap_refinement_is_a_single_at_most_leaf() {
    for surface in [plane(), slope()] {
        let audit = exact_surface_derivative::refine_curvature_gap(&surface, 0.5, 4, WORK).unwrap();
        assert!(audit.refusal.is_none());
        let regions = audit.regions.expect("zero gap refines trivially");
        assert_eq!(regions.len(), 1);
        assert_eq!(regions[0].unit_domain, [[0., 1.], [0., 1.]]);
        assert_eq!(regions[0].comparison, CurvatureGapComparison::AtMost);
        assert!(audit.work_used > 0);
    }
    // A positive level must be positive, depth bounded and work valid.
    assert!(exact_surface_derivative::refine_curvature_gap(&plane(), 0., 4, WORK).is_err());
    assert!(exact_surface_derivative::refine_curvature_gap(&plane(), -1., 4, WORK).is_err());
    assert!(exact_surface_derivative::refine_curvature_gap(&plane(), 0.5, 9, WORK).is_err());
    assert!(exact_surface_derivative::refine_curvature_gap(&plane(), 0.5, 4, 0).is_err());
    // A curved graph over the same level refines with explicit comparisons.
    let audit = exact_surface_derivative::refine_curvature_gap(&graph(), 0.2, 3, WORK).unwrap();
    if let Some(regions) = audit.regions {
        assert!(!regions.is_empty());
        for region in &regions {
            assert!(region.unit_domain[0][0] >= 0. && region.unit_domain[0][1] <= 1.);
            assert!(region.unit_domain[1][0] >= 0. && region.unit_domain[1][1] <= 1.);
            assert!(region.unit_domain[0][0] <= region.unit_domain[0][1]);
            assert!(region.unit_domain[1][0] <= region.unit_domain[1][1]);
        }
    }
}

#[test]
fn slope_and_second_derivative_require_a_unique_contour_branch() {
    let surface = plane();
    let slope =
        exact_surface_derivative::curvature_gap_graph_slope(&surface, [1, 1], Axis::U, 0.5, WORK)
            .unwrap();
    assert!(slope.refusal.is_none());
    assert!(slope.slope.is_none());
    assert_eq!(slope.domain, [[0., 1.], [0., 1.]]);
    assert_eq!(slope.graph, Some(CurvatureGapGraph::NoContour));
    assert!(slope.work_used > 0);
    let second = exact_surface_derivative::curvature_gap_graph_second_derivative(
        &surface,
        [1, 1],
        Axis::U,
        0.5,
        WORK,
    )
    .unwrap();
    assert!(second.refusal.is_none());
    assert!(second.second_derivative.is_none());
    assert_eq!(second.graph, Some(CurvatureGapGraph::NoContour));
    // A graph patch either certifies a unique branch with finite bounds or
    // keeps the status explicit; no bounds without a unique graph.
    let curved = graph();
    let slope =
        exact_surface_derivative::curvature_gap_graph_slope(&curved, [2, 2], Axis::U, 0.2, WORK)
            .unwrap();
    assert!(slope.refusal.is_none());
    assert_eq!(
        slope.slope.is_some(),
        matches!(slope.graph, Some(CurvatureGapGraph::Unique { .. }))
    );
    if let Some(bounds) = slope.slope {
        assert!(bounds[0] <= bounds[1]);
    }
    // Invalid requests are typed errors, not silent reports.
    assert!(
        exact_surface_derivative::curvature_gap_graph_slope(&surface, [2, 2], Axis::U, 0.5, WORK)
            .is_err()
    );
    assert!(
        exact_surface_derivative::curvature_gap_graph_slope(
            &surface,
            [1, 1],
            Axis::U,
            f64::NAN,
            WORK
        )
        .is_err()
    );
}

#[test]
fn contour_section_and_point_distance_are_explicit() {
    let surface = plane();
    let spec = CurvatureGapContourSpec {
        surface: &surface,
        span: [1, 1],
        axis: Axis::U,
        level: 0.5,
        transverse: &[0., 1.],
        root_depth: 4,
    };
    let audit =
        exact_surface_derivative::section_curvature_gap_contour(spec, [0., 0., 1.], 0., WORK)
            .unwrap();
    assert!(audit.refusal.is_none());
    assert_eq!(audit.graph, Some(CurvatureGapGraph::NoContour));
    assert!(audit.events.is_none(), "no contour means no plane events");
    assert!(audit.work_used > 0);
    // Zero normal is rejected.
    assert!(
        exact_surface_derivative::section_curvature_gap_contour(spec, [0., 0., 0.], 0., WORK)
            .is_err()
    );
    // Distance to a non-existing contour publishes no bounds.
    let distance = exact_surface_derivative::distance_to_curvature_gap_contour(
        &surface,
        [1, 1],
        Axis::U,
        0.5,
        [0.5, 0.5, 0.5],
        &[0., 1.],
        4,
        WORK,
    )
    .unwrap();
    assert!(distance.refusal.is_none());
    assert!(distance.distance_bounds.is_none());
    assert!(distance.upper_segment.is_none());
    // Non-finite query points are rejected.
    assert!(
        exact_surface_derivative::distance_to_curvature_gap_contour(
            &surface,
            [1, 1],
            Axis::U,
            0.5,
            [f64::NAN, 0.5, 0.5],
            &[0., 1.],
            4,
            WORK
        )
        .is_err()
    );
    // Helper keeps the curve import exercised.
    let _ = Curve {
        degree: 1,
        knots: vec![0., 0., 1., 1.],
        control_points: vec![p([0., 0., 0.]), p([1., 0., 0.])],
        weights: vec![1., 1.],
        periodic: false,
    };
}
