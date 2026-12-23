//! Excessively redundant contracts for assembling clamped strips into
//! periodic surface storage and for lifting/winding sampled periodic paths.
//!
//! The ring strips share literal seam poles/weights, so the assembly must
//! succeed and produce a periodic surface that can be opened again; sampled
//! paths crossing the seam must lift with shortest signed steps and count one
//! exact turn.

use nurbs_core::editing::exact_periodic_surface::{
    assemble_exact_periodic_surface_axis, evaluate_exact_wrapped_surface_point,
    exact_periodic_surface_path_winding, lift_exact_periodic_surface_path,
    open_exact_periodic_surface_axis,
};
use nurbs_core::surface::{Axis, Surface};

const WORK: u64 = 1_000_000;

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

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

/// Ring strip starting at the given XY pole pair; U domain `[lo, lo + 1]`.
fn ring_strip(first: [f64; 2], second: [f64; 2], lo: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![lo, lo, lo + 1., lo + 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([first[0], first[1], 0.]), p([first[0], first[1], 1.])],
            vec![p([second[0], second[1], 0.]), p([second[0], second[1], 1.])],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn ring_strips_assemble_into_periodic_storage() {
    let a = ring_strip([1., 0.], [0., 1.], 0.);
    let b = ring_strip([0., 1.], [1., 0.], 1.);
    let report =
        assemble_exact_periodic_surface_axis(&[a.clone(), b.clone()], Axis::U, WORK).unwrap();
    assert!(report.refusal.is_none(), "refusal {:?}", report.refusal);
    let assembled = report.surface.expect("assembled surface");
    assembled.validate().unwrap();
    assert!(assembled.periodic_u);
    assert!(!assembled.periodic_v);
    assert!(report.work_used > 0);
    // The assembled ring wraps back to the first pole.
    let [lo, hi] = [
        assembled.knots_u[assembled.degree_u],
        assembled.knots_u[assembled.control_points.len()],
    ];
    let period = hi - lo;
    let a_point = evaluate_exact_wrapped_surface_point(&assembled, [lo + 0.25, 0.5], WORK)
        .unwrap()
        .point
        .expect("point");
    let wrapped = evaluate_exact_wrapped_surface_point(&assembled, [lo + 0.25 + period, 0.5], WORK)
        .unwrap()
        .point
        .expect("wrapped point");
    for axis in 0..3 {
        assert!((a_point[axis] - wrapped[axis]).abs() <= 1e-12);
    }
    // Opening the assembled surface succeeds again.
    let opened = open_exact_periodic_surface_axis(&assembled, Axis::U, WORK).unwrap();
    assert!(opened.surface.is_some());
    // Refusals: too few strips and mismatched seam poles.
    assert!(assemble_exact_periodic_surface_axis(std::slice::from_ref(&a), Axis::U, WORK).is_err());
    let mismatched = ring_strip([0., 2.], [1., 0.], 1.);
    let report = assemble_exact_periodic_surface_axis(&[a, mismatched], Axis::U, WORK).unwrap();
    assert!(report.refusal.is_some());
    assert!(report.surface.is_none());
    assert!(assemble_exact_periodic_surface_axis(&[b.clone(), b], Axis::U, 0).is_err());
}

#[test]
fn sampled_paths_lift_across_the_seam_and_count_winding() {
    let surface = periodic_sheet();
    // Crossing the seam from 2.5 to 0.5 within the half-open domain.
    let native = [
        [2.75, 0.5],
        [0.0, 0.5],
        [0.0, 0.8],
        [2.75, 0.8],
        [2.75, 0.5],
    ];
    let lift = lift_exact_periodic_surface_path(&surface, &native, WORK).unwrap();
    assert!(lift.refusal.is_none(), "refusal {:?}", lift.refusal);
    let lifted = lift.parameters.expect("lifted parameters");
    assert_eq!(lifted.len(), native.len());
    // U lifts continuously across the seam (0.1 becomes 3.1 in the same chart).
    assert!((lifted[1][0] - 3.).abs() <= 1e-12);
    assert!((lifted[1][1] - 0.5).abs() <= 1e-12);
    assert!(lift.work_used > 0);
    // A full counter-clockwise passage counts one exact turn.
    let closed = [[0.5, 0.5], [1.5, 0.5], [2.5, 0.5], [0.5, 0.5]];
    let winding = exact_periodic_surface_path_winding(&surface, &closed, WORK).unwrap();
    assert!(winding.refusal.is_none(), "refusal {:?}", winding.refusal);
    assert_eq!(winding.winding.expect("winding"), [1, 0]);
    // Refusals: open winding path, out-of-domain samples, zero budgets.
    assert!(
        exact_periodic_surface_path_winding(&surface, &[[0.5, 0.5], [1.5, 0.5]], WORK).is_err()
    );
    assert!(lift_exact_periodic_surface_path(&surface, &[[3.5, 0.5]], WORK).is_err());
    assert!(lift_exact_periodic_surface_path(&surface, &native, 0).is_err());
}
