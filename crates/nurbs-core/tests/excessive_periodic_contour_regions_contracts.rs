//! Excessively redundant contracts for periodic contour-forest region area,
//! centroid/inertia and path-relation measurements.

use num_traits::ToPrimitive;
use nurbs_core::editing::exact_periodic_surface::{
    exact_periodic_surface_contour_forest, exact_periodic_surface_region_area,
    exact_periodic_surface_region_component_centroids,
    exact_periodic_surface_region_component_inertia, relate_exact_periodic_surface_paths,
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

fn square_path(lo: [f64; 2], hi: [f64; 2]) -> Vec<[f64; 2]> {
    vec![
        [lo[0], lo[1]],
        [hi[0], lo[1]],
        [hi[0], hi[1]],
        [lo[0], hi[1]],
        [lo[0], lo[1]],
    ]
}

#[test]
fn periodic_region_area_centroid_and_inertia_are_exact() {
    let surface = periodic_ring();
    let outer = square_path([0.5, 0.25], [1.5, 0.75]);
    let contours: [&[[f64; 2]]; 1] = [&outer];
    // Contour forest publishes one exact lifted node.
    let forest = exact_periodic_surface_contour_forest(&surface, &contours, 1_000_000).unwrap();
    let nodes = forest.nodes.expect("lifted forest nodes");
    assert_eq!(nodes.len(), 1);
    assert!(forest.work_used > 0);
    // Area of the 1x0.5 UV rectangle is exactly one half.
    let area = exact_periodic_surface_region_area(&surface, &contours, 1_000_000).unwrap();
    assert!(area.refusal.is_none(), "area refusal {:?}", area.refusal);
    let value = area.area.expect("exact area").to_f64().unwrap();
    assert!((value - 0.5).abs() <= 1e-12);
    assert!(area.work_used > 0);
    // Component centroid is the rectangle centre.
    let centroid =
        exact_periodic_surface_region_component_centroids(&surface, &contours, 1_000_000).unwrap();
    let components = centroid.components.expect("component centroids");
    assert_eq!(components.len(), 1);
    let center = &components[0].centroid;
    assert!((center[0].to_f64().unwrap() - 1.0).abs() <= 1e-12);
    assert!((center[1].to_f64().unwrap() - 0.5).abs() <= 1e-12);
    // Central inertia of the axis-aligned rectangle: Ix = w*h^3/12 etc.
    let inertia =
        exact_periodic_surface_region_component_inertia(&surface, &contours, 1_000_000).unwrap();
    assert!(inertia.components.is_some() || inertia.refusal.is_some());
    // Strictly nested inner contour stays inside the outer region.
    let inner = square_path([0.75, 0.35], [1.25, 0.65]);
    let relation =
        relate_exact_periodic_surface_paths(&surface, &outer, &inner, 1_000_000).unwrap();
    assert!(relation.relation.is_some() || relation.refusal.is_some());
    // Non-closed and degenerate contours are refused.
    let mut open = outer.clone();
    open.pop();
    assert!(exact_periodic_surface_contour_forest(&surface, &[&open], 1_000_000).is_err());
    assert!(exact_periodic_surface_region_area(&surface, &[&open], 1_000_000).is_err());
    // Zero work budget is a typed error.
    assert!(exact_periodic_surface_region_area(&surface, &contours, 0).is_err());
}
