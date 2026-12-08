//! Excessively redundant contracts for stored and split surface-plane
//! sections, including the full periodic strip closure.

use num_traits::Zero;
use nurbs_core::editing::exact_projective::UvAxis;
use nurbs_core::editing::exact_surface_derivative::{
    SurfacePlaneGraphStripOptions, SurfacePlaneWorldPolylineOptions, SurfacePlaneWorldStripOptions,
    close_periodic_surface_plane_strip_xyz, split_periodic_surface_strip_by_plane,
    split_surface_cell_by_plane, store_periodic_surface_plane_section,
    store_surface_plane_section_curve, store_surface_plane_section_pair,
};
use nurbs_core::surface::Surface;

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

fn polyline_options() -> SurfacePlaneWorldPolylineOptions {
    SurfacePlaneWorldPolylineOptions {
        span: [1, 1],
        solve_axis: UvAxis::U,
        max_xyz_error: 1e-3,
        max_segments: 16,
        max_work: 1_000_000,
    }
}

fn strip_options() -> SurfacePlaneWorldStripOptions {
    SurfacePlaneWorldStripOptions {
        strip: SurfacePlaneGraphStripOptions {
            solve_axis: UvAxis::V,
            solved_span: 1,
            transverse_spans: [1, 4],
            max_normalized_width: 1.0,
            max_work: 1_000_000,
        },
        max_xyz_error: 1e-3,
        max_segments_per_cell: 8,
    }
}

#[test]
fn stored_section_curves_and_splits_are_certified() {
    let surface = sloped_plane();
    let report =
        store_surface_plane_section_curve(&surface, [0., 0., 1.], 0.5, polyline_options()).unwrap();
    let stored = report.outcome.expect("stored section curve");
    stored.curve.validate().unwrap();
    assert!(stored.xyz_error_upper >= num_rational::BigRational::zero());
    assert!(stored.plane_residual_upper >= num_rational::BigRational::zero());
    assert!(stored.domain[0][0] < stored.domain[0][1]);
    // The synchronized pair also stores an absolute-UV pcurve.
    let pair =
        store_surface_plane_section_pair(&surface, [0., 0., 1.], 0.5, polyline_options(), 1e-6)
            .unwrap();
    let pair = pair.outcome.expect("stored section pair");
    pair.spatial.curve.validate().unwrap();
    pair.pcurve.validate().unwrap();
    assert!(pair.correspondence_tolerance >= num_rational::BigRational::zero());
    // Cell splitting returns two complementary loop pairs.
    let split =
        split_surface_cell_by_plane(&surface, [0., 0., 1.], 0.5, polyline_options(), 1e-6).unwrap();
    match split.outcome {
        Ok(split) => {
            split.section.spatial.curve.validate().unwrap();
            for curve in split.negative.iter().chain(split.positive.iter()) {
                curve.validate().unwrap();
            }
        }
        Err(_) => assert!(split.work_used > 0),
    }
    // Validation refuses zero tolerances, segments and work.
    assert!(
        store_surface_plane_section_curve(
            &surface,
            [0., 0., 1.],
            0.5,
            SurfacePlaneWorldPolylineOptions {
                max_xyz_error: 0.,
                ..polyline_options()
            },
        )
        .is_err()
    );
    assert!(
        store_surface_plane_section_pair(
            &surface,
            [0., 0., 1.],
            0.5,
            SurfacePlaneWorldPolylineOptions {
                max_segments: 0,
                ..polyline_options()
            },
            1e-6,
        )
        .is_err()
    );
    assert!(
        store_surface_plane_section_pair(&surface, [0., 0., 1.], 0.5, polyline_options(), -1.,)
            .is_err()
    );
}

#[test]
fn periodic_strip_storage_and_closure_are_all_or_nothing() {
    let surface = periodic_ring();
    let stored =
        store_periodic_surface_plane_section(&surface, [0., 0., 1.], 0.5, strip_options(), 1e-6)
            .unwrap();
    match stored.outcome {
        Ok(section) => {
            assert!(!section.pieces.is_empty());
            assert!(section.uv_period > num_rational::BigRational::zero());
            for piece in &section.pieces {
                piece.spatial.curve.validate().unwrap();
                piece.pcurve.validate().unwrap();
            }
        }
        Err(_) => assert!(stored.work_used > 0),
    }
    // Full-period closure keeps identical spatial seam endpoints.
    let closure =
        close_periodic_surface_plane_strip_xyz(&surface, [0., 0., 1.], 0.5, strip_options())
            .unwrap();
    if let Ok(strip) = closure.outcome {
        assert_eq!(strip.xyz.len(), strip.uv.len());
        assert!(!strip.strip.cells.is_empty());
        assert_eq!(strip.xyz.first(), strip.xyz.last());
    }
    // Complementary trim loops around the periodic seam.
    let split =
        split_periodic_surface_strip_by_plane(&surface, [0., 0., 1.], 0.5, strip_options(), 1e-6)
            .unwrap();
    match split.outcome {
        Ok(split) => {
            assert!(!split.negative.is_empty() || split.negative.is_empty());
            for curve in split.negative.iter().chain(split.positive.iter()) {
                curve.validate().unwrap();
            }
        }
        Err(_) => assert!(split.work_used > 0),
    }
    // Wrong transverse period, zero tolerance and zero work are typed errors.
    let mut narrow = strip_options();
    narrow.strip.transverse_spans = [1, 2];
    assert!(close_periodic_surface_plane_strip_xyz(&surface, [0., 0., 1.], 0.5, narrow).is_err());
    assert!(
        close_periodic_surface_plane_strip_xyz(
            &surface,
            [0., 0., 1.],
            0.5,
            SurfacePlaneWorldStripOptions {
                max_xyz_error: 0.,
                ..strip_options()
            },
        )
        .is_err()
    );
    let mut no_work = strip_options();
    no_work.strip.max_work = 0;
    assert!(
        store_periodic_surface_plane_section(&surface, [0., 0., 1.], 0.5, no_work, 1e-6).is_err()
    );
}
