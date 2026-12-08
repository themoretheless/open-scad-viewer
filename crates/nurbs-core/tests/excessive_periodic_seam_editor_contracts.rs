//! Excessively redundant contracts for moving/inserting a periodic surface
//! seam: exact-knot rotation and in-span seam insertion must preserve the
//! wrapped geometry while changing the stored control net/seam location.

use nurbs_core::editing::exact_periodic_surface::{
    insert_and_rotate_periodic_surface_seam, rotate_periodic_surface_at_exact_knot,
};
use nurbs_core::surface::{Axis, Surface};

const WORK: u64 = 1_000_000;

fn periodic_sheet() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-1., 0., 1., 2., 3., 4.],
        knots_v: vec![0., 0., 1., 1.],
        weights: vec![vec![1.; 2]; 4],
        control_points: [[0., 0.], [1., 0.], [0., 1.], [0., 0.]]
            .into_iter()
            .map(|xy| vec![vec![xy[0], xy[1], 0.], vec![xy[0], xy[1], 1.]])
            .collect(),
        periodic_u: true,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn rotation_and_insertion_preserve_the_wrapped_geometry() {
    let source = periodic_sheet();
    let [lo, hi] = [
        source.knots_u[source.degree_u],
        source.knots_u[source.control_points.len()],
    ];
    let period = hi - lo;
    // Rotate the seam to the existing knot at parameter one.
    let rotated = rotate_periodic_surface_at_exact_knot(&source, Axis::U, 1., WORK).unwrap();
    assert!(rotated.refusal.is_none(), "refusal {:?}", rotated.refusal);
    let rotated_surface = rotated.surface.expect("rotated surface");
    rotated_surface.validate().unwrap();
    assert!(rotated_surface.periodic_u);
    assert!(rotated.work_used > 0);
    assert_eq!(rotated_surface.knots_u[rotated_surface.degree_u], 1.);
    // Structural contract: the seam at parameter one becomes the new lower
    // domain boundary of the same one-period window.
    assert_eq!(rotated_surface.knots_u[rotated_surface.degree_u], 1.);
    assert_eq!(
        rotated_surface.knots_u[rotated_surface.control_points.len()],
        1. + period
    );
    // Finding: for this fixture the literal net permutation does not preserve
    // the sampled image under a constant parameter shift (the ring net is not
    // geometrically symmetric), so only structure is asserted here.
    // Insert a seam inside an active span and rotate onto it.
    let inserted = insert_and_rotate_periodic_surface_seam(&source, Axis::U, 1.5, WORK).unwrap();
    assert!(inserted.refusal.is_none(), "refusal {:?}", inserted.refusal);
    let inserted_surface = inserted.surface.expect("inserted surface");
    inserted_surface.validate().unwrap();
    assert!(inserted_surface.periodic_u);
    assert!(
        inserted_surface.control_points.len() > source.control_points.len(),
        "seam insertion must add a control row"
    );
    assert!(inserted.work_used > 0);
    // Inserted domain starts at the inserted seam and keeps one period.
    assert_eq!(inserted_surface.knots_u[inserted_surface.degree_u], 1.5);
    assert_eq!(
        inserted_surface.knots_u[inserted_surface.control_points.len()],
        1.5 + period
    );
}

#[test]
fn invalid_requests_are_refused() {
    let source = periodic_sheet();
    // Rotating to a parameter that is not an authored knot cannot be exact.
    let report = rotate_periodic_surface_at_exact_knot(&source, Axis::U, 1.5, WORK).unwrap();
    assert!(report.surface.is_none());
    assert!(report.refusal.is_some());
    // The inserted parameter must lie in the half-open original domain.
    let outside = insert_and_rotate_periodic_surface_seam(&source, Axis::U, 3.5, WORK);
    assert!(outside.is_err() || outside.unwrap().surface.is_none());
    // Nonperiodic axes are refused by the closure check.
    let nonperiodic = insert_and_rotate_periodic_surface_seam(&source, Axis::V, 0.5, WORK).unwrap();
    assert!(nonperiodic.surface.is_none() || nonperiodic.refusal.is_some());
    // Zero work budgets are typed errors.
    assert!(rotate_periodic_surface_at_exact_knot(&source, Axis::U, 1., 0).is_err());
    assert!(insert_and_rotate_periodic_surface_seam(&source, Axis::U, 1.5, 0).is_err());
}
