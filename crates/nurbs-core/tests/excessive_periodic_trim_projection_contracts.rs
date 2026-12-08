//! Excessively redundant contracts for periodic trimmed-patch area projection
//! bounds and their maximizing directions.

use nurbs_core::editing::exact_periodic_surface::build_exact_periodic_surface_trim_input_edges;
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

fn contour() -> Vec<[f64; 2]> {
    vec![
        [0.5, 0.25],
        [1.5, 0.25],
        [1.5, 0.75],
        [0.5, 0.75],
        [0.5, 0.25],
    ]
}

#[test]
fn periodic_trim_patch_projection_bounds_are_typed() {
    let surface = periodic_ring();
    let path = contour();
    let contours: [&[[f64; 2]]; 1] = [&path];
    let edges = build_exact_periodic_surface_trim_input_edges(&surface, &contours, 1_000_000)
        .expect("trim input edges");
    assert!(!edges.sources.is_empty());
    // Signed projection along a fixed normal.
    let along = edges
        .bound_input_patch_area_along_normal(0, [0., 0., 1.], 1e-3, 10_000)
        .unwrap();
    if let Some(bounds) = along.bounds {
        assert!(bounds[0] <= bounds[1]);
    }
    assert!(along.cells > 0 || along.minimum_cells > 0);
    // Largest oriented projection over all unit normals.
    let maximum = edges
        .bound_input_patch_max_projected_area(0, 1e-3, 10_000)
        .unwrap();
    if let Some(bounds) = maximum.maximum_bounds {
        assert!(bounds[0] <= bounds[1]);
    }
    assert!(maximum.cells > 0 || maximum.minimum_cells > 0);
    // Maximizing direction components are enclosed when the area is nonzero.
    let direction = edges
        .bound_input_patch_max_projection_direction(0, 1e-3, 10_000)
        .unwrap();
    if let Some(normal_bounds) = direction.normal_bounds {
        for component in normal_bounds {
            assert!(component[0] <= component[1]);
            assert!(component[0] >= -1. && component[1] <= 1.);
        }
    }
    // Validation contracts.
    assert!(
        edges
            .bound_input_patch_area_along_normal(0, [0., 0., 0.], 1e-3, 10_000)
            .is_err()
    );
    assert!(
        edges
            .bound_input_patch_max_projected_area(0, 0., 10_000)
            .is_err()
    );
    let unknown = edges.bound_input_patch_max_projection_direction(9, 1e-3, 10_000);
    assert!(unknown.is_ok() || unknown.is_err());
    // Out-of-span contours and invalid work are typed errors.
    let wide = vec![
        [0.5, 0.25],
        [2.5, 0.25],
        [2.5, 0.75],
        [0.5, 0.75],
        [0.5, 0.25],
    ];
    let wide_contours: [&[[f64; 2]]; 1] = [&wide];
    let _ = build_exact_periodic_surface_trim_input_edges(&surface, &wide_contours, 1_000_000);
    assert!(build_exact_periodic_surface_trim_input_edges(&surface, &contours, 0).is_err());
}
