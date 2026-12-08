//! Excessively redundant contracts for curvature-gap contour polylines,
//! world lifting, length/box bounds, adaptive refinement and pair distance.
//!
//! With a level above the maximum squared gap the graph has no contour, so
//! every downstream certificate must publish empty/None payloads with no
//! refusal and consume work; request validation stays typed.

use nurbs_core::editing::exact_surface_derivative::{self, Axis, CurvatureGapContourSpec};
use nurbs_core::surface::Surface;

const WORK: u64 = 1_000_000;
const TRANSVERSE: [f64; 3] = [0., 0.5, 1.];

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn plate() -> Surface {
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

fn graph() -> Surface {
    nurbs_core::primitives::quadratic_patch([0., 1., 0., 1.], [1., 0., 1., 0., 0., 0.]).unwrap()
}

#[test]
fn uv_and_world_polylines_are_empty_without_a_contour() {
    for (surface, span) in [(plate(), [1, 1]), (graph(), [2, 2])] {
        let polyline = exact_surface_derivative::certify_curvature_gap_polyline(
            &surface,
            span,
            Axis::U,
            0.5,
            &TRANSVERSE,
            6,
            WORK,
        )
        .unwrap();
        assert!(polyline.refusal.is_none());
        assert_eq!(polyline.domain, [[0., 1.], [0., 1.]]);
        assert!(polyline.samples.is_none());
        assert!(polyline.segment_error_upper.is_none());
        assert!(polyline.work_used > 0);
        let world = exact_surface_derivative::certify_curvature_gap_world_polyline(
            &surface,
            span,
            Axis::U,
            0.5,
            &TRANSVERSE,
            6,
            WORK,
        )
        .unwrap();
        assert!(world.points.is_none());
        assert!(world.world_error_upper.is_none());
        let length = exact_surface_derivative::measure_curvature_gap_contour(
            &surface,
            span,
            Axis::U,
            0.5,
            &TRANSVERSE,
            6,
            WORK,
        )
        .unwrap();
        assert!(length.segment_bounds.is_none());
        assert!(length.length_bounds.is_none());
        let bounds = exact_surface_derivative::bound_curvature_gap_contour(
            &surface,
            span,
            Axis::U,
            0.5,
            &TRANSVERSE,
            6,
            WORK,
        )
        .unwrap();
        assert!(bounds.segment_bounds.is_none());
        assert!(bounds.bounds.is_none());
    }
    // A transverse partition must include both span ends and increase.
    assert!(
        exact_surface_derivative::certify_curvature_gap_polyline(
            &plate(),
            [1, 1],
            Axis::U,
            0.5,
            &[0.5],
            6,
            WORK
        )
        .is_err()
    );
    assert!(
        exact_surface_derivative::certify_curvature_gap_polyline(
            &plate(),
            [1, 1],
            Axis::U,
            0.5,
            &[0., 1., 0.5],
            6,
            WORK
        )
        .is_err()
    );
    // Depth above the polyline limit is refused.
    assert!(
        exact_surface_derivative::certify_curvature_gap_polyline(
            &plate(),
            [1, 1],
            Axis::U,
            0.5,
            &TRANSVERSE,
            17,
            WORK
        )
        .is_err()
    );
}

#[test]
fn adaptive_refinement_is_explicit_about_stopping() {
    let options = exact_surface_derivative::AdaptiveCurvaturePolylineOptions {
        max_error: 1e-2,
        max_vertices: 64,
        root_depth: 6,
        max_work: WORK,
    };
    for surface in [plate(), graph()] {
        let span = if surface.degree_u == 1 {
            [1, 1]
        } else {
            [2, 2]
        };
        let adaptive = exact_surface_derivative::adapt_curvature_gap_polyline(
            &surface,
            span,
            Axis::U,
            0.5,
            options,
        )
        .unwrap();
        assert!(adaptive.polyline.refusal.is_none());
        assert!(adaptive.polyline.samples.is_none());
        if let Some(stop) = adaptive.stop {
            assert!(matches!(
                stop,
                exact_surface_derivative::CurvaturePolylineStop::ToleranceMet
                    | exact_surface_derivative::CurvaturePolylineStop::VertexLimit
                    | exact_surface_derivative::CurvaturePolylineStop::ParameterPrecision
            ));
        }
        // The second-order variant shares the same empty-contour contract.
        let second_order = exact_surface_derivative::adapt_curvature_gap_polyline_second_order(
            &surface,
            span,
            Axis::U,
            0.5,
            options,
        )
        .unwrap();
        assert!(second_order.polyline.samples.is_none());
    }
    // Invalid options are typed errors.
    assert!(
        exact_surface_derivative::adapt_curvature_gap_polyline(
            &plate(),
            [1, 1],
            Axis::U,
            0.5,
            exact_surface_derivative::AdaptiveCurvaturePolylineOptions {
                max_error: 0.,
                max_vertices: 0,
                root_depth: 6,
                max_work: WORK,
            }
        )
        .is_err()
    );
}

#[test]
fn pair_distance_of_two_empty_contours_publishes_no_bounds() {
    let surface = plate();
    let spec = CurvatureGapContourSpec {
        surface: &surface,
        span: [1, 1],
        axis: Axis::U,
        level: 0.5,
        transverse: &TRANSVERSE,
        root_depth: 6,
    };
    let report =
        exact_surface_derivative::distance_between_curvature_gap_contours(spec, spec, WORK)
            .unwrap();
    assert!(report.refusal.is_none());
    assert!(report.distance_bounds.is_none());
    assert!(report.upper_segments.is_none());
    assert_eq!(report.compared_pairs, 0);
    assert!(report.work_used > 0);
}
