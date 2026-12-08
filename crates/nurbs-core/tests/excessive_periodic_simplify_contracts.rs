//! Excessively redundant contracts for periodic period repetition/reduction
//! and native UV point classification against lifted closed polygons.
//!
//! Repeating `turns` copies must duplicate the active domain exactly, and
//! reducing the repeated storage must return the original one-turn geometry.
//! Even-odd classification is checked with strictly inside, outside and
//! boundary queries.

use nurbs_core::editing::exact_periodic_surface::{
    PeriodicPathLocation, classify_exact_periodic_surface_path_point,
    classify_exact_periodic_surface_path_points, reduce_exact_periodic_surface_period,
    repeat_exact_periodic_surface_period,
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

fn u_domain(surface: &Surface) -> [f64; 2] {
    [
        surface.knots_u[surface.degree_u],
        surface.knots_u[surface.control_points.len()],
    ]
}

fn rectangle(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]
}

#[test]
fn classification_uses_even_odd_fill_inside_and_boundary() {
    let surface = periodic_sheet();
    // The shortest-step lift requires edge steps below half the period (1.5).
    let contour = rectangle(0.5, 0.2, 1.2, 0.8);
    let inside =
        classify_exact_periodic_surface_path_point(&surface, &contour, [1., 0.5], WORK).unwrap();
    assert!(inside.refusal.is_none());
    assert_eq!(inside.location, Some(PeriodicPathLocation::Inside));
    assert!(inside.work_used > 0);
    let outside =
        classify_exact_periodic_surface_path_point(&surface, &contour, [0.1, 0.9], WORK).unwrap();
    assert_eq!(outside.location, Some(PeriodicPathLocation::Outside));
    let boundary =
        classify_exact_periodic_surface_path_point(&surface, &contour, [0.5, 0.5], WORK).unwrap();
    assert_eq!(boundary.location, Some(PeriodicPathLocation::Boundary));
    // Batch classification returns one entry per query in order.
    let queries = [[1., 0.5], [0.1, 0.9], [0.5, 0.5], [1.1, 0.3]];
    let batch =
        classify_exact_periodic_surface_path_points(&surface, &contour, &queries, WORK).unwrap();
    let locations = batch.locations.expect("batch locations");
    assert_eq!(locations.len(), queries.len());
    assert_eq!(locations[0], PeriodicPathLocation::Inside);
    assert_eq!(locations[1], PeriodicPathLocation::Outside);
    assert_eq!(locations[2], PeriodicPathLocation::Boundary);
    assert!(batch.refused_query.is_none());
    // Zero budget is a typed error.
    assert!(classify_exact_periodic_surface_path_point(&surface, &contour, [1., 0.5], 0).is_err());
}

#[test]
fn repeating_and_reducing_turns_roundtrips_the_geometry() {
    let surface = periodic_sheet();
    let [lo, hi] = u_domain(&surface);
    let period = hi - lo;
    let repeated = repeat_exact_periodic_surface_period(&surface, Axis::U, 2, WORK).unwrap();
    assert!(repeated.refusal.is_none(), "refusal {:?}", repeated.refusal);
    let double = repeated.surface.expect("repeated surface");
    double.validate().unwrap();
    assert!(double.periodic_u);
    let [dlo, dhi] = u_domain(&double);
    assert!((dhi - dlo - 2. * period).abs() <= 1e-12, "{dlo} {dhi}");
    // Every turn repeats the same geometry.
    for step in 0..=4 {
        let u = lo + step as f64 * period / 4.;
        let base = surface.evaluate(u, 0.5).unwrap().point;
        let next = double.evaluate(u + period, 0.5).unwrap().point;
        for axis in 0..3 {
            assert!((base[axis] - next[axis]).abs() <= 1e-12);
        }
    }
    // Reducing the doubled storage returns the original one-turn surface.
    let reduced = reduce_exact_periodic_surface_period(&double, Axis::U, WORK).unwrap();
    assert!(reduced.refusal.is_none(), "refusal {:?}", reduced.refusal);
    assert_eq!(reduced.turns, 2);
    let single = reduced.surface.expect("reduced surface");
    single.validate().unwrap();
    assert!(single.periodic_u);
    let [rlo, rhi] = u_domain(&single);
    assert!((rhi - rlo - period).abs() <= 1e-12);
    for step in 0..=4 {
        let u = lo + step as f64 * period / 4.;
        let reference = surface.evaluate(u, 0.5).unwrap().point;
        let actual = single.evaluate(u, 0.5).unwrap().point;
        for axis in 0..3 {
            assert!((reference[axis] - actual[axis]).abs() <= 1e-12);
        }
    }
    // Refusals: zero turns, zero budget, nonperiodic axis reduction.
    assert!(repeat_exact_periodic_surface_period(&surface, Axis::U, 0, WORK).is_err());
    assert!(repeat_exact_periodic_surface_period(&surface, Axis::U, 2, 0).is_err());
    let nonperiodic = reduce_exact_periodic_surface_period(&surface, Axis::V, WORK).unwrap();
    assert!(nonperiodic.surface.is_none());
    assert!(nonperiodic.refusal.is_some());
}
