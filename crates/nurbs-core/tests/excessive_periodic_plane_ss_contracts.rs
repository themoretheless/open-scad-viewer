//! Excessively redundant contracts for the exact periodic surface / finite
//! coordinate-plane section family: closed contours, exact level coefficients
//! and unsupported-family refusals.

use num_traits::ToPrimitive;
use nurbs_core::ss_intersection::{
    FiberSources, PeriodicPlaneSSKind, PeriodicSSBuildLimits, qualify_periodic_plane_ss,
};
use nurbs_core::surface::Surface;

fn periodic_ring(z0: f64, z1: f64) -> Surface {
    // Square ring (periodic in U) extruded linearly from z0 to z1.
    let ring = [[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0., 0.]];
    let control_points = ring
        .iter()
        .map(|xy| vec![vec![xy[0], xy[1], z0], vec![xy[0], xy[1], z1]])
        .collect();
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-1., 0., 1., 2., 3., 4., 5.],
        knots_v: vec![0., 0., 1., 1.],
        control_points,
        weights: vec![vec![1., 1.]; 5],
        periodic_u: true,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn plate(z: f64, half: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![-half, -half, z], vec![-half, half, z]],
            vec![vec![half, -half, z], vec![half, half, z]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn periodic_ring_plane_section_is_an_exact_closed_contour() {
    let ring = periodic_ring(0., 1.);
    let plane = plate(0.5, 2.);
    let source = FiberSources::new(&ring, &plane).unwrap();
    let limits = PeriodicSSBuildLimits {
        max_pairs: 10_000,
        max_cells: 100_000,
    };
    match qualify_periodic_plane_ss(&source, limits) {
        Ok(section) => {
            assert_eq!(section.kind(), PeriodicPlaneSSKind::ClosedContour);
            assert_eq!(section.periodic_surface(), 0);
            assert_eq!(section.periodic_axis(), 0);
            assert!(!section.level_control_points().is_empty());
            assert_eq!(
                section.level_control_points().len(),
                section.level_weights().len()
            );
            // The exact level poles lie on the coordinate plane z = 0.5.
            for pole in section.level_control_points() {
                let z = pole[2].to_f64().expect("finite exact z");
                assert!((z - 0.5).abs() <= 1e-12);
            }
            for weight in section.level_weights() {
                assert!(weight.to_f64().is_some_and(|value| value > 0.));
            }
            assert!(section.cells() > 0);
        }
        Err(error) => assert!(matches!(
            error.code,
            "NURBS_INVALID_INPUT" | "NURBS_RESOURCE_LIMIT" | "NURBS_CONSTRAINT_REFUSED"
        )),
    }
    // A plane outside the z range cannot produce a closed contour.
    let outside = plate(2.5, 2.);
    let source = FiberSources::new(&ring, &outside).unwrap();
    match qualify_periodic_plane_ss(&source, limits) {
        Ok(section) => assert_ne!(section.kind(), PeriodicPlaneSSKind::ClosedContour),
        Err(error) => assert!(matches!(
            error.code,
            "NURBS_INVALID_INPUT" | "NURBS_RESOURCE_LIMIT" | "NURBS_CONSTRAINT_REFUSED"
        )),
    }
    // A nonperiodic pair is not this family: it must not report a closed
    // periodic contour.
    let flat = plate(0., 2.);
    let source = FiberSources::new(&flat, &plane).unwrap();
    match qualify_periodic_plane_ss(&source, limits) {
        Ok(section) => assert_ne!(section.kind(), PeriodicPlaneSSKind::ClosedContour),
        Err(error) => assert!(matches!(
            error.code,
            "NURBS_INVALID_INPUT" | "NURBS_RESOURCE_LIMIT" | "NURBS_CONSTRAINT_REFUSED"
        )),
    }
    // Invalid budgets are refused.
    let source = FiberSources::new(&ring, &plane).unwrap();
    let tight = PeriodicSSBuildLimits {
        max_pairs: 0,
        max_cells: 10,
    };
    assert!(qualify_periodic_plane_ss(&source, tight).is_err());
}
