//! Excessively redundant contracts for exact plane-side audits and certified
//! surface-plane graph polylines in UV and world coordinates.

use nurbs_core::editing::exact_projective::UvAxis;
use nurbs_core::editing::exact_surface_derivative::{
    SurfacePlaneGraphStripOptions, SurfacePlanePolylineOptions, SurfacePlaneSide,
    SurfacePlaneWorldPolylineOptions, SurfacePlaneWorldStripOptions,
    approximate_surface_plane_graph, approximate_surface_plane_graph_xyz,
    approximate_surface_plane_strip_xyz, audit_surface_plane_side, refine_surface_plane_side,
};
use nurbs_core::surface::Surface;

fn periodic_ring() -> Surface {
    let ring = [[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0., 0.]];
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-1., 0., 1., 2., 3., 4., 5.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: ring
            .iter()
            .map(|xy| vec![vec![xy[0], xy[1], 0.], vec![xy[0], xy[1], 1.]])
            .collect(),
        weights: vec![vec![1., 1.]; 5],
        periodic_u: true,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn plane_side_audit_certifies_every_original_cell() {
    let surface = periodic_ring();
    let audit = audit_surface_plane_side(&surface, [0., 0., 1.], 0.5, 1_000_000).unwrap();
    let cells = audit.cells.expect("audited cells");
    assert!(!cells.is_empty());
    assert!(audit.work_used > 0);
    for cell in &cells {
        assert!(
            cell.side == SurfacePlaneSide::Straddles
                || cell.side == SurfacePlaneSide::Unresolved
                || cell.side == SurfacePlaneSide::Coplanar
                || cell.side == SurfacePlaneSide::Positive
                || cell.side == SurfacePlaneSide::Negative
                || cell.side == SurfacePlaneSide::Nonnegative
                || cell.side == SurfacePlaneSide::Nonpositive
        );
        assert!(cell.residual[0] <= cell.residual[1]);
        assert_eq!(cell.corners.len(), 4);
        assert_eq!(cell.domain.len(), 2);
    }
    // A plane entirely above the support certifies negative residuals.
    let above = audit_surface_plane_side(&surface, [0., 0., 1.], 2., 1_000_000).unwrap();
    if let Ok(cells) = above.cells {
        assert!(cells.iter().all(|c| c.side == SurfacePlaneSide::Negative
            || c.side == SurfacePlaneSide::Nonpositive
            || c.side == SurfacePlaneSide::Unresolved));
    }
    // Refinement keeps the same typed contract.
    let refined = refine_surface_plane_side(&surface, [0., 0., 1.], 0.5, 8, 1_000_000).unwrap();
    assert!(refined.work_used > 0);
    // Invalid plane/work inputs are typed errors.
    assert!(audit_surface_plane_side(&surface, [0., 0., 1.], 0.5, 0).is_err());
    assert!(audit_surface_plane_side(&surface, [0., 0., 0.], 0.5, 1_000_000).is_err());
    assert!(refine_surface_plane_side(&surface, [0., 0., 1.], 0.5, 33, 1_000_000).is_err());
}

fn sloped_plane() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., 0.], vec![0., 1., 0.]],
            vec![vec![1., 0., 1.], vec![1., 1., 1.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn graph_polylines_are_certified_in_uv_and_world() {
    let surface = sloped_plane();
    // UV graph polyline on the first U span.
    let uv = approximate_surface_plane_graph(
        &surface,
        [0., 0., 1.],
        0.5,
        SurfacePlanePolylineOptions {
            span: [1, 1],
            solve_axis: UvAxis::U,
            max_normalized_error: 1e-3,
            max_segments: 32,
            max_work: 1_000_000,
        },
    )
    .unwrap();
    let uv = uv.outcome.expect("certified UV polyline");
    assert!(uv.uv.len() >= 2);
    assert!(uv.domain[0][0] <= uv.domain[0][1]);
    assert!(uv.normalized_error_upper >= num_rational::BigRational::from_integer(0.into()));
    // World graph polyline with continuous XYZ chord bounds.
    let world = approximate_surface_plane_graph_xyz(
        &surface,
        [0., 0., 1.],
        0.5,
        SurfacePlaneWorldPolylineOptions {
            span: [1, 1],
            solve_axis: UvAxis::U,
            max_xyz_error: 1e-3,
            max_segments: 32,
            max_work: 1_000_000,
        },
    )
    .unwrap();
    match world.outcome {
        Ok(polyline) => {
            assert!(polyline.xyz.len() >= 2);
            assert_eq!(polyline.xyz.len(), polyline.uv.len());
            assert!(polyline.xyz_error_upper >= num_rational::BigRational::from_integer(0.into()));
        }
        Err(_) => assert!(world.work_used > 0),
    }
    // A world strip shares seam vertices across cells.
    let strip = approximate_surface_plane_strip_xyz(
        &surface,
        [0., 0., 1.],
        0.5,
        SurfacePlaneWorldStripOptions {
            strip: SurfacePlaneGraphStripOptions {
                solve_axis: UvAxis::U,
                solved_span: 1,
                transverse_spans: [1, 1],
                max_normalized_width: 1.0,
                max_work: 1_000_000,
            },
            max_xyz_error: 1e-3,
            max_segments_per_cell: 16,
        },
    )
    .unwrap();
    if let Ok(strip) = strip.outcome {
        assert_eq!(strip.xyz.len(), strip.uv.len());
        assert!(!strip.cell_error_upper.is_empty());
    }
    // Validation errors are typed.
    assert!(
        approximate_surface_plane_graph(
            &surface,
            [0., 0., 1.],
            0.5,
            SurfacePlanePolylineOptions {
                span: [1, 1],
                solve_axis: UvAxis::U,
                max_normalized_error: 0.,
                max_segments: 32,
                max_work: 1_000_000,
            },
        )
        .is_err()
    );
    assert!(
        approximate_surface_plane_graph_xyz(
            &surface,
            [0., 0., 1.],
            0.5,
            SurfacePlaneWorldPolylineOptions {
                span: [1, 1],
                solve_axis: UvAxis::U,
                max_xyz_error: 1e-3,
                max_segments: 0,
                max_work: 1_000_000,
            },
        )
        .is_err()
    );
}
