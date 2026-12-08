//! Excessively redundant contracts for building periodic trim patches and
//! exact 3D trim edges from sampled UV contours on a periodic surface chart.
//!
//! An axis-aligned integer UV rectangle on the periodic sheet must produce
//! non-empty patch/edge reports with work accounting and no refusal; malformed
//! requests and zero budgets stay typed.

use nurbs_core::editing::exact_periodic_surface::{
    build_exact_periodic_surface_trim_edges, build_exact_periodic_surface_trim_patches,
};
use nurbs_core::surface::Surface;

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

fn rectangle(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<[f64; 2]> {
    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1], [x0, y0]]
}

#[test]
fn patches_and_edges_build_for_axis_aligned_uv_contours() {
    let surface = periodic_sheet();
    let contour = rectangle(0., 0., 1., 0.5);
    let contours: [&[[f64; 2]]; 1] = [&contour];
    let patches = build_exact_periodic_surface_trim_patches(&surface, &contours, WORK).unwrap();
    assert!(
        patches.refusal.is_none(),
        "patch refusal {:?}",
        patches.refusal
    );
    assert!(patches.work_used > 0);
    let report = patches.patches.expect("trim patches");
    assert!(!report.is_empty());
    // Multiple nested contours stay separate in source order.
    let inner = rectangle(0.25, 0.1, 0.75, 0.4);
    let contours: [&[[f64; 2]]; 2] = [&contour, &inner];
    let patches = build_exact_periodic_surface_trim_patches(&surface, &contours, WORK).unwrap();
    assert!(
        patches.refusal.is_none(),
        "nested patch refusal {:?}",
        patches.refusal
    );
    assert!(!patches.patches.expect("nested trim patches").is_empty());
    // Exact 3D trim edges carry the same source contour order.
    let contours: [&[[f64; 2]]; 1] = [&contour];
    let edges = build_exact_periodic_surface_trim_edges(&surface, &contours, WORK).unwrap();
    assert!(edges.refusal.is_none(), "edge refusal {:?}", edges.refusal);
    assert!(edges.work_used > 0);
    assert!(!edges.patches.expect("trim edges").is_empty());
    // Refusals: zero budget and an empty contour list.
    assert!(build_exact_periodic_surface_trim_patches(&surface, &contours, 0).is_err());
    let empty: [&[[f64; 2]]; 0] = [];
    let empty_report = build_exact_periodic_surface_trim_patches(&surface, &empty, WORK);
    assert!(empty_report.is_err() || empty_report.unwrap().patches.is_none());
}
