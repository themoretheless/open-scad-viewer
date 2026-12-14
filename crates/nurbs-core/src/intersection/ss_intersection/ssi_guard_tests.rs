//! Guard/budget regression tests for surface/surface subdivision.
use super::*;
use crate::numerics::guards::Budget;

fn plane(z: f64) -> Surface {
    Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        weights: vec![vec![1.; 2]; 2],
        control_points: vec![
            vec![vec![0., 0., z], vec![0., 1., z]],
            vec![vec![1., 0., z], vec![1., 1., z]],
        ],
        periodic_u: false,
        periodic_v: false,
    }
}

#[test]
fn nan_control_point_is_rejected_at_the_boundary() {
    let a = plane(0.);
    let mut b = plane(0.5);
    b.control_points[0][0][2] = f64::NAN;
    let err = intersect_surface_surface_report(&a, &b, None)
        .err()
        .expect("invalid intersection input must fail");
    assert_eq!(err.code, crate::INVALID_INPUT, "{err:?}");
}

#[test]
fn crossing_planes_resolve_with_guards_active() {
    // Plane z=0 against the tilted plane z=x-0.5: one exact branch.
    let a = plane(0.);
    let mut b = plane(0.);
    for row in &mut b.control_points {
        for p in row {
            p[2] = p[0] - 0.5;
            p[0] = 0.5;
        }
    }
    let r = intersect_surface_surface_report(&a, &b, None).unwrap();
    assert!(!r.components.is_empty());
}

#[test]
fn marching_guard_matches_continuation_cap() {
    let mut guard = Budget::with_iterations(MAX_CONTINUATION)
        .unwrap()
        .guard("ssi_marching");
    for _ in 0..MAX_CONTINUATION {
        guard.tick().unwrap();
    }
    let err = guard.tick().unwrap_err();
    assert_eq!(err.code, crate::RESOURCE_LIMIT, "{err:?}");
    assert!(err.contains("ssi_marching"));
}
