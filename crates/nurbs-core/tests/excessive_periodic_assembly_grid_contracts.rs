//! Excessively redundant contracts for periodic strip assembly with exact
//! weight gauges and for doubly periodic patch-grid assembly.
//!
//! A two-strip control ring with globally scaled weights must assemble into a
//! single periodic axis; a 2x2 grid of bilinear patches with wrapped poles
//! must assemble into doubly periodic storage with the same geometry.

use nurbs_core::editing::exact_periodic_surface::{
    assemble_doubly_periodic_surface_with_exact_weight_scaling,
    assemble_exact_doubly_periodic_surface, assemble_exact_periodic_surface_axis,
    assemble_periodic_surface_axis_with_exact_weight_scaling, evaluate_exact_wrapped_surface_point,
};
use nurbs_core::surface::{Axis, Surface};

const WORK: u64 = 1_000_000;

fn p(v: [f64; 3]) -> Vec<f64> {
    v.to_vec()
}

fn ring_strip(first: [f64; 2], second: [f64; 2], lo: f64, weights: [f64; 2]) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![lo, lo, lo + 1., lo + 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![p([first[0], first[1], 0.]), p([first[0], first[1], 1.])],
            vec![p([second[0], second[1], 0.]), p([second[0], second[1], 1.])],
        ],
        weights: vec![vec![weights[0]; 2], vec![weights[1]; 2]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn grid_patch(i: usize, j: usize, scale: f64) -> Surface {
    // A two-pole ring closes after one span in either direction.
    let poles = [[1., 0.], [0., 1.]];
    let pole = |index: usize| {
        let index = index % 2;
        p([poles[index][0], poles[index][1], 0.])
    };
    let p00 = pole(i + j);
    let p10 = pole(i + 1 + j);
    let p01 = pole(i + j + 1);
    let p11 = pole(i + 1 + j + 1);
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![i as f64, i as f64, i as f64 + 1., i as f64 + 1.],
        knots_v: vec![j as f64, j as f64, j as f64 + 1., j as f64 + 1.],
        control_points: vec![vec![p00, p01], vec![p10, p11]],
        weights: vec![vec![scale; 2], vec![scale; 2]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn distance(a: &[f64], b: &[f64]) -> f64 {
    a.iter()
        .zip(b)
        .map(|(x, y)| (x - y) * (x - y))
        .sum::<f64>()
        .sqrt()
}

#[test]
fn weight_scaled_strips_assemble_into_a_periodic_axis() {
    let scaled = ring_strip([1., 0.], [0., 1.], 0., [2., 2.]);
    let plain = ring_strip([0., 1.], [1., 0.], 1., [1., 1.]);
    let report =
        assemble_periodic_surface_axis_with_exact_weight_scaling(&[scaled, plain], Axis::U, WORK)
            .unwrap();
    assert!(report.refusal.is_none(), "refusal {:?}", report.refusal);
    let surface = report.surface.expect("assembled surface");
    surface.validate().unwrap();
    assert!(surface.periodic_u);
    let [lo, hi] = [
        surface.knots_u[surface.degree_u],
        surface.knots_u[surface.control_points.len()],
    ];
    let period = hi - lo;
    let first = evaluate_exact_wrapped_surface_point(&surface, [lo + 0.25, 0.5], WORK)
        .unwrap()
        .point
        .expect("point");
    let wrapped = evaluate_exact_wrapped_surface_point(&surface, [lo + 0.25 + period, 0.5], WORK)
        .unwrap()
        .point
        .expect("wrapped point");
    assert!(distance(&first, &wrapped) <= 1e-12);
    // Unscaled assembly also accepts literal identical weights.
    let left = ring_strip([1., 0.], [0., 1.], 0., [1., 1.]);
    let right = ring_strip([0., 1.], [1., 0.], 1., [1., 1.]);
    let report = assemble_exact_periodic_surface_axis(&[left, right], Axis::U, WORK).unwrap();
    assert!(report.surface.is_some());
}

#[test]
fn doubly_periodic_grid_assembles_with_and_without_scale() {
    let grid: Vec<Vec<Surface>> = (0..2)
        .map(|i| (0..2).map(|j| grid_patch(i, j, 1.)).collect())
        .collect();
    let report = assemble_exact_doubly_periodic_surface(&grid, WORK).unwrap();
    assert!(report.refusal.is_none(), "refusal {:?}", report.refusal);
    let surface = report.surface.expect("doubly periodic surface");
    surface.validate().unwrap();
    assert!(surface.periodic_u && surface.periodic_v);
    let [u0, u1] = [
        surface.knots_u[surface.degree_u],
        surface.knots_u[surface.control_points.len()],
    ];
    let [v0, v1] = [
        surface.knots_v[surface.degree_v],
        surface.knots_v[surface.control_points[0].len()],
    ];
    let point = evaluate_exact_wrapped_surface_point(&surface, [u0 + 0.25, v0 + 0.75], WORK)
        .unwrap()
        .point
        .expect("grid point");
    let shifted = evaluate_exact_wrapped_surface_point(
        &surface,
        [u0 + 0.25 + (u1 - u0), v0 + 0.75 + (v1 - v0)],
        WORK,
    )
    .unwrap()
    .point
    .expect("shifted grid point");
    assert!(distance(&point, &shifted) <= 1e-12);
    // Per-patch positive scales are removed exactly; the geometry matches.
    let scaled: Vec<Vec<Surface>> = (0..2)
        .map(|i| {
            (0..2)
                .map(|j| grid_patch(i, j, if (i + j) % 2 == 0 { 2. } else { 0.5 }))
                .collect()
        })
        .collect();
    let report = assemble_doubly_periodic_surface_with_exact_weight_scaling(&scaled, WORK).unwrap();
    assert!(
        report.refusal.is_none(),
        "scaled refusal {:?}",
        report.refusal
    );
    let scaled_surface = report.surface.expect("scaled doubly periodic surface");
    scaled_surface.validate().unwrap();
    let scaled_point =
        evaluate_exact_wrapped_surface_point(&scaled_surface, [u0 + 0.25, v0 + 0.75], WORK)
            .unwrap()
            .point
            .expect("scaled point");
    assert!(distance(&point, &scaled_point) <= 1e-9);
    // Refusals: single strip, non-rectangular grid, zero budget.
    let single = [grid_patch(0, 0, 1.)];
    assert!(assemble_exact_periodic_surface_axis(&single, Axis::U, WORK).is_err());
    let ragged: Vec<Vec<Surface>> = vec![
        vec![grid_patch(0, 0, 1.)],
        vec![grid_patch(1, 0, 1.), grid_patch(1, 1, 1.)],
    ];
    assert!(assemble_exact_doubly_periodic_surface(&ragged, WORK).is_err());
    assert!(assemble_exact_doubly_periodic_surface(&grid, 0).is_err());
}
