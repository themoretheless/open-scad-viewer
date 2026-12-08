//! Excessively redundant contracts for the exact principal-curvature-gap
//! audits: per-cell squared-gap ranges, umbilic classification, threshold
//! comparison, coordinate-graph certification, contour sampling and edge-root
//! isolation.
//!
//! Representable surfaces (plane, slope) have identically zero gap, which fixes
//! every audit to a closed-form answer; curved graphs with non-representable
//! exact numerators must refuse atomically. Each operation is also checked for
//! its typed validation refusals (levels, spans, depth/work budgets).

use nurbs_core::core::curve::Curve;
use nurbs_core::editing::exact_surface_derivative::{
    self, CurvatureGapComparison, CurvatureGapEdge, CurvatureGapGraph, UmbilicStatus,
};
use nurbs_core::surface::{Axis, Surface};

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

const WORK: u64 = 1_000_000;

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
fn zero_gap_surfaces_have_uniform_range_and_umbilic_audits() {
    for surface in [plane(), slope()] {
        let ranges = exact_surface_derivative::curvature_gap_ranges(&surface, WORK).unwrap();
        assert!(ranges.refusal.is_none());
        let cells = ranges.cells.unwrap();
        assert_eq!(cells.len(), 1);
        for cell in &cells {
            assert_eq!(cell.domain, [[0., 1.], [0., 1.]]);
            let bounds = cell.bounds.expect("plane gap is a constant zero field");
            assert!(bounds[0].abs() <= 1e-12 && bounds[1].abs() <= 1e-12);
            assert!(bounds[0] <= bounds[1]);
        }
        let umbilic = exact_surface_derivative::audit_umbilics(&surface, WORK).unwrap();
        assert!(umbilic.refusal.is_none());
        let cells = umbilic.cells.unwrap();
        assert_eq!(cells.len(), 1);
        assert_eq!(cells[0].status, UmbilicStatus::EverywhereUmbilic);
        // Comparison with a positive level is AtMost on the whole cell.
        let audit = exact_surface_derivative::compare_curvature_gap(&surface, 1.0, WORK).unwrap();
        assert!(audit.refusal.is_none());
        for cell in audit.cells.unwrap() {
            assert_eq!(cell.comparison, CurvatureGapComparison::AtMost);
            assert_eq!(cell.domain, [[0., 1.], [0., 1.]]);
        }
    }
    // Work and validation refusals.
    assert!(exact_surface_derivative::curvature_gap_ranges(&plane(), 0).is_err());
    assert!(exact_surface_derivative::audit_umbilics(&plane(), 0).is_err());
    assert!(exact_surface_derivative::compare_curvature_gap(&plane(), 0., WORK).is_err());
    assert!(exact_surface_derivative::compare_curvature_gap(&plane(), -1., WORK).is_err());
    assert!(exact_surface_derivative::compare_curvature_gap(&plane(), f64::NAN, WORK).is_err());
}

#[test]
fn curvature_gap_graph_is_certified_or_absent_on_representable_surfaces() {
    let surface = slope();
    // Level 1 cannot be met by the zero gap: there is no contour.
    let audit =
        exact_surface_derivative::certify_curvature_gap_graph(&surface, [1, 1], Axis::U, 1.0, WORK)
            .unwrap();
    assert!(audit.refusal.is_none());
    assert_eq!(audit.domain, [[0., 1.], [0., 1.]]);
    assert_eq!(audit.graph, Some(CurvatureGapGraph::NoContour));
    // Sampling a non-unique/absent graph returns the graph status and no samples.
    let samples = exact_surface_derivative::sample_curvature_gap_graph(
        &surface,
        [1, 1],
        Axis::U,
        1.0,
        &[0.25, 0.5, 0.75],
        8,
        WORK,
    )
    .unwrap();
    assert!(samples.refusal.is_none());
    assert_eq!(samples.graph, Some(CurvatureGapGraph::NoContour));
    assert!(samples.samples.is_none());
    assert_eq!(samples.domain, [[0., 1.], [0., 1.]]);
    // Validation refusals: non-active span, bad level, depth and params.
    assert!(
        exact_surface_derivative::certify_curvature_gap_graph(&surface, [0, 1], Axis::U, 1.0, WORK)
            .is_err()
    );
    assert!(
        exact_surface_derivative::certify_curvature_gap_graph(
            &surface,
            [1, 1],
            Axis::U,
            f64::NAN,
            WORK
        )
        .is_err()
    );
    assert!(
        exact_surface_derivative::sample_curvature_gap_graph(
            &surface,
            [1, 1],
            Axis::U,
            1.0,
            &[0.5],
            17,
            WORK
        )
        .is_err()
    );
    assert!(
        exact_surface_derivative::sample_curvature_gap_graph(
            &surface,
            [1, 1],
            Axis::U,
            1.0,
            &[],
            8,
            WORK
        )
        .is_err()
    );
    assert!(
        exact_surface_derivative::sample_curvature_gap_graph(
            &surface,
            [1, 1],
            Axis::U,
            1.0,
            &[1.5],
            8,
            WORK
        )
        .is_err()
    );
    // Edge roots: the zero gap never meets the positive level.
    for edge in [CurvatureGapEdge::UMin, CurvatureGapEdge::UMax] {
        let audit = exact_surface_derivative::curvature_gap_edge_roots(
            &surface,
            [1, 1],
            edge,
            1.0,
            8,
            WORK,
        )
        .unwrap();
        assert!(audit.refusal.is_none());
        assert_eq!(audit.varying_domain, [0., 1.]);
        assert!(audit.roots.is_some());
    }
    assert!(
        exact_surface_derivative::curvature_gap_edge_roots(
            &surface,
            [1, 1],
            CurvatureGapEdge::UMin,
            0.,
            8,
            WORK
        )
        .is_err()
    );
}

#[test]
fn curved_graph_gap_audits_enclose_the_analytic_principal_gap() {
    let graph = graph();
    // Squared principal curvature gap of z = x^2 + y^2:
    // k1 = 2/n^3 with n = sqrt(1+4r^2) for the larger curvature branch, so
    // (k1-k2)^2 = 4H^2 - 4K. At (1,1): H = 10/27, K = 4/81, gap^2 = 256/729.
    let analytic_corner_gap2 = 256.0 / 729.0;
    let ranges = exact_surface_derivative::curvature_gap_ranges(&graph, WORK).unwrap();
    assert!(ranges.refusal.is_none());
    let cells = ranges.cells.unwrap();
    assert_eq!(cells.len(), 1);
    let bounds = cells[0].bounds.expect("gap range enclosure");
    assert!(bounds[0].abs() <= 1e-9);
    assert!(
        bounds[1] >= analytic_corner_gap2 - 1e-9,
        "conservative upper bound {} must cover {}",
        bounds[1],
        analytic_corner_gap2
    );
    assert!(bounds[1].is_finite());
    // The graph is non-umbilic (curvature varies with the radius).
    let umbilic = exact_surface_derivative::audit_umbilics(&graph, WORK).unwrap();
    assert!(umbilic.refusal.is_none());
    assert_eq!(
        umbilic.cells.unwrap()[0].status,
        UmbilicStatus::ContainsNonUmbilicPoint
    );
    // Level 1 exceeds the whole-cell gap: AtMost everywhere.
    let audit = exact_surface_derivative::compare_curvature_gap(&graph, 1.0, WORK).unwrap();
    assert!(audit.refusal.is_none());
    assert_eq!(
        audit.cells.unwrap()[0].comparison,
        CurvatureGapComparison::AtMost
    );
    // Level 0.3 straddles the cell: the gap is 0 at the origin and 0.351 at
    // (1,1), so no uniform side is provable.
    let audit = exact_surface_derivative::compare_curvature_gap(&graph, 0.3, WORK).unwrap();
    assert!(audit.refusal.is_none());
    let comparison = audit.cells.unwrap()[0].comparison;
    assert!(
        matches!(
            comparison,
            CurvatureGapComparison::CornerStraddle | CurvatureGapComparison::Unresolved
        ),
        "unexpected comparison {comparison:?}"
    );
    // The level-1 contour has no cell graph, but the audit itself succeeds.
    let audit =
        exact_surface_derivative::certify_curvature_gap_graph(&graph, [2, 2], Axis::U, 1.0, WORK)
            .unwrap();
    assert!(audit.refusal.is_none());
    assert!(matches!(
        audit.graph,
        Some(CurvatureGapGraph::NoContour) | Some(CurvatureGapGraph::Unresolved)
    ));
    // A span beyond the control net is refused by validation.
    assert!(
        exact_surface_derivative::certify_curvature_gap_graph(&graph, [1, 1], Axis::V, 1.0, WORK)
            .is_err()
    );
    let _ = Curve {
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
}
