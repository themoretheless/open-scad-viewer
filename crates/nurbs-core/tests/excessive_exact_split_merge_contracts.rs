//! Excessively redundant contracts for exact tensor split/tile and structural
//! surface strip/grid merge.

use nurbs_core::editing::exact_surface_knot_insertion::{
    split_tensor_surface, tile_tensor_surface,
};
use nurbs_core::editing::exact_surface_merge::{
    infer_surface_grid_layout, merge, merge_surface_grid, merge_surface_strip,
};
use nurbs_core::surface::{Axis, Surface};

fn panel(x0: f64, x1: f64, y0: f64, y1: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![x0, x0, x1, x1],
        knots_v: vec![y0, y0, y1, y1],
        control_points: vec![
            vec![vec![x0, y0, 0.], vec![x0, y1, 0.]],
            vec![vec![x1, y0, 0.], vec![x1, y1, 0.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn exact_tensor_split_and_tiling_share_seams() {
    let source = panel(0., 2., 0., 2.);
    let split = split_tensor_surface(&source, Axis::U, 1., 1_000_000).unwrap();
    assert!(split.refusal.is_none());
    let [left, right] = split.parts.expect("split parts");
    left.validate().unwrap();
    right.validate().unwrap();
    assert_eq!(left.knots_u[0], 0.);
    assert_eq!(left.knots_u[left.knots_u.len() - 1], 1.);
    assert_eq!(right.knots_u[0], 1.);
    assert_eq!(right.knots_u[right.knots_u.len() - 1], 2.);
    // Shared seam control rows are identical.
    let seam_left = left.control_points.last().unwrap();
    let seam_right = right.control_points.first().unwrap();
    assert_eq!(seam_left, seam_right);
    // A 2x2 tiling publishes every tile with absolute UV clocks.
    let tiling = tile_tensor_surface(&source, &[1.], &[1.], 1_000_000).unwrap();
    assert!(tiling.refusal.is_none());
    let patches = tiling.patches.expect("tiled patches");
    assert_eq!(patches.len(), 4);
    assert_eq!(tiling.columns, 2);
    assert_eq!(tiling.rows, 2);
    for patch in &patches {
        patch.validate().unwrap();
        assert_eq!(patch.control_points.len(), 2);
    }
    // Validation contracts.
    assert!(split_tensor_surface(&source, Axis::U, 1., 0).is_err());
    assert!(tile_tensor_surface(&source, &[], &[], 0).is_err());
}

#[test]
fn structural_strip_and_grid_merges_are_all_or_nothing() {
    let first = panel(0., 1., 0., 1.);
    let second = panel(1., 2., 0., 1.);
    let merged = merge(&first, &second, Axis::U).unwrap();
    let surface = merged.surface.expect("merged strip surface");
    surface.validate().unwrap();
    assert_eq!(surface.control_points.len(), 3);
    assert!(merged.refusal.is_none());
    // Strip merge over the same pair removes the seam knot.
    let strip = merge_surface_strip(&[first.clone(), second.clone()], Axis::U, 1_000_000).unwrap();
    let strip_surface = strip.surface.expect("strip surface");
    strip_surface.validate().unwrap();
    assert!(strip.removed_knots >= 1);
    // 2x2 grid merge reconstructs the full panel.
    let grid = vec![
        panel(0., 1., 0., 1.),
        panel(1., 2., 0., 1.),
        panel(0., 1., 1., 2.),
        panel(1., 2., 1., 2.),
    ];
    let merged = merge_surface_grid(&grid, 2, 1_000_000).unwrap();
    let grid_surface = merged.surface.expect("grid surface");
    grid_surface.validate().unwrap();
    assert!(grid_surface.control_points.len() >= 2);
    assert!(grid_surface.control_points[0].len() >= 2);
    assert_eq!(
        grid_surface.knots_u.len(),
        grid_surface.control_points.len() + grid_surface.degree_u + 1
    );
    assert_eq!(
        grid_surface.knots_v.len(),
        grid_surface.control_points[0].len() + grid_surface.degree_v + 1
    );
    // Layout inference recovers the same rectangular break structure.
    let audit = infer_surface_grid_layout(&grid, 1_000_000).unwrap();
    let layout = audit.layout.expect("inferred layout");
    assert_eq!(layout.u_breaks.len(), 3);
    assert_eq!(layout.v_breaks.len(), 3);
    assert_eq!(layout.order.len(), 4);
    // Mismatched geometry refuses instead of publishing a partial chart.
    let shifted = panel(1., 2., 0.5, 1.5);
    let refused = merge(&first, &shifted, Axis::U).unwrap();
    assert!(refused.surface.is_none());
    assert!(refused.refusal.is_some());
    // Validation contracts.
    assert!(merge_surface_strip(std::slice::from_ref(&first), Axis::U, 1_000_000).is_err());
    assert!(merge_surface_grid(&grid, 3, 1_000_000).is_err());
    assert!(infer_surface_grid_layout(&[], 1_000_000).is_err());
}
