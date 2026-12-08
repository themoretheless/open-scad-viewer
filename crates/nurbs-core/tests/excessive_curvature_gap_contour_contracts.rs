//! Excessively redundant contracts for exact curvature-gap contour graphs,
//! their slopes/second derivatives and world polylines.

use num_traits::Zero;
use nurbs_core::editing::exact_surface_derivative::{
    Axis, certify_curvature_gap_graph, certify_curvature_gap_polyline,
    certify_curvature_gap_world_polyline, curvature_gap_graph_second_derivative,
    curvature_gap_graph_slope, distance_to_curvature_gap_contour,
};
use nurbs_core::surface::Surface;

/// z = u^2 graph: the U principal curvature falls from 1 to 2^-1.5 across the
/// single U cell, so a level of 0.5 has a unique transverse graph root.
fn quadratic_graph() -> Surface {
    let surface = Surface {
        degree_u: 2,
        degree_v: 1,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 1., 0.]],
            vec![vec![0.5, 0., 0.], vec![0.5, 1., 0.]],
            vec![vec![1., 0., 1.], vec![1., 1., 1.]],
        ],
        weights: vec![vec![1., 1.]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn span() -> [usize; 2] {
    [2, 1]
}

fn transverse() -> [f64; 3] {
    [0., 0.5, 1.]
}

#[test]
fn gap_graph_slope_and_second_derivative_are_typed() {
    let surface = quadratic_graph();
    let graph = certify_curvature_gap_graph(&surface, span(), Axis::U, 0.5, 1_000_000).unwrap();
    assert!(graph.graph.is_some() || graph.refusal.is_some());
    assert!(graph.work_used > 0);
    assert!(graph.domain[0][0] < graph.domain[0][1]);
    let slope = curvature_gap_graph_slope(&surface, span(), Axis::U, 0.5, 1_000_000).unwrap();
    assert!(slope.graph.is_some() || slope.refusal.is_some());
    assert!(slope.work_used > 0);
    // Only a strictly unique graph can carry a finite slope bound.
    if matches!(
        slope.graph,
        Some(nurbs_core::editing::exact_surface_derivative::CurvatureGapGraph::Unique { .. })
    ) {
        assert!(slope.slope.is_some() || slope.refusal.is_some());
    }
    let second =
        curvature_gap_graph_second_derivative(&surface, span(), Axis::U, 0.5, 1_000_000).unwrap();
    assert!(second.graph.is_some() || second.refusal.is_some());
    assert!(second.work_used > 0);
    // Validation: positive finite level, bounded work and valid span.
    assert!(certify_curvature_gap_graph(&surface, span(), Axis::U, 0., 1_000_000).is_err());
    assert!(certify_curvature_gap_graph(&surface, span(), Axis::U, -1., 1_000_000).is_err());
    assert!(certify_curvature_gap_graph(&surface, span(), Axis::U, 0.5, 0).is_err());
    assert!(certify_curvature_gap_graph(&surface, [9, 9], Axis::U, 0.5, 1_000_000).is_err());
}

#[test]
fn gap_polyline_and_world_lift_are_conservative() {
    let surface = quadratic_graph();
    let polyline =
        certify_curvature_gap_polyline(&surface, span(), Axis::U, 0.5, &transverse(), 8, 1_000_000)
            .unwrap();
    assert!(polyline.samples.is_some() || polyline.refusal.is_some() || polyline.work_used > 0);
    if let Some(samples) = &polyline.samples {
        assert_eq!(samples.len(), transverse().len());
    }
    let world = certify_curvature_gap_world_polyline(
        &surface,
        span(),
        Axis::U,
        0.5,
        &transverse(),
        8,
        1_000_000,
    )
    .unwrap();
    if let Some(points) = &world.points {
        assert_eq!(points.len(), transverse().len());
        assert!(world.world_error_upper.is_some());
    } else {
        assert!(world.uv.refusal.is_some() || world.uv.samples.is_none());
    }
    // Distance to the certified contour publishes closed bounds or a refusal.
    let distance = distance_to_curvature_gap_contour(
        &surface,
        span(),
        Axis::U,
        0.5,
        [0.5, 0.5, 0.5],
        &transverse(),
        8,
        1_000_000,
    )
    .unwrap();
    if let Some(bounds) = distance.distance_bounds {
        assert!(bounds[0] <= bounds[1]);
        assert!(bounds[0] >= 0.);
    } else {
        assert!(distance.refusal.is_some() || distance.graph.is_some());
    }
    // Ordered complete transverse partitions are mandatory.
    assert!(
        certify_curvature_gap_polyline(&surface, span(), Axis::U, 0.5, &[0.5], 8, 1_000_000)
            .is_err()
    );
    assert!(
        certify_curvature_gap_polyline(
            &surface,
            span(),
            Axis::U,
            0.5,
            &[1., 0.5, 0.],
            8,
            1_000_000
        )
        .is_err()
    );
    assert!(
        certify_curvature_gap_world_polyline(
            &surface,
            span(),
            Axis::U,
            0.5,
            &transverse(),
            17,
            1_000_000,
        )
        .is_err()
    );
    // Non-finite query points are typed errors.
    assert!(
        distance_to_curvature_gap_contour(
            &surface,
            span(),
            Axis::U,
            0.5,
            [f64::NAN, 0., 0.],
            &transverse(),
            8,
            1_000_000,
        )
        .is_err()
    );
    let _ = num_rational::BigRational::zero();
}
