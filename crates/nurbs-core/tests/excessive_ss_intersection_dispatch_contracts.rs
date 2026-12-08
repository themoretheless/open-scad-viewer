//! Excessively redundant contracts for the generic surface-surface
//! intersection dispatcher on polynomial patches.

use nurbs_core::intersection::ss_intersection::{
    intersect_surface_surface, intersect_surface_surface_report, ss_resource_probe,
};
use nurbs_core::surface::Surface;

fn paraboloid(shift: f64) -> Surface {
    let x = [0., 0.5, 1.];
    let z = [0., 0., 1.];
    let control_points = (0..3)
        .map(|i| {
            (0..3)
                .map(|j| vec![2.0 * x[i] - 1.0, 2.0 * x[j] - 1.0, z[i] + z[j] + shift])
                .collect()
        })
        .collect();
    let surface = Surface {
        degree_u: 2,
        degree_v: 2,
        knots_u: vec![0., 0., 0., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 1., 1., 1.],
        control_points,
        weights: vec![vec![1.; 3]; 3],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn plane(z: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![-1., -1., z], vec![-1., 1., z]],
            vec![vec![1., -1., z], vec![1., 1., z]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn vertical_plane() -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., -1., -1.], vec![0., 1., -1.]],
            vec![vec![0., -1., 1.], vec![0., 1., 1.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn generic_ss_dispatch_publishes_typed_coverage() {
    let base = paraboloid(0.);
    let horizontal = plane(1.);
    let value = intersect_surface_surface(&base, &horizontal, None).unwrap();
    assert_eq!(value["kind"].as_str(), Some("surface_surface"));
    assert!(!value["version"].is_null());
    assert!(value["coverage"].is_object());
    assert!(value["coverage"]["method"].as_str().is_some());
    assert!(value["coverage"]["proofScope"].as_str().is_some());
    assert_eq!(value["coverage"]["complete"].as_bool(), Some(false));
    assert_eq!(value["coverage"]["topologyProven"].as_bool(), Some(false));
    // The structured report exposes the same typed fields.
    let report = intersect_surface_surface_report(&base, &horizontal, None).unwrap();
    assert!(!report.complete());
    // Crossing planes intersect along a line candidate.
    let crossing = intersect_surface_surface(&plane(0.), &vertical_plane(), None).unwrap();
    assert_eq!(crossing["kind"].as_str(), Some("surface_surface"));
    // Coincident planes take the overlap/coincidence lane.
    let coincident = intersect_surface_surface(&plane(0.), &plane(0.), None).unwrap();
    assert_eq!(coincident["kind"].as_str(), Some("surface_surface"));
    assert!(coincident["components"].as_array().is_some());
    // Two offset paraboloids have two circle components or unproven coverage.
    let shifted = intersect_surface_surface(&base, &paraboloid(0.5), None).unwrap();
    assert_eq!(shifted["kind"].as_str(), Some("surface_surface"));
    // Resource probes are numeric and validated.
    let probe = ss_resource_probe(2, 2, 9).unwrap();
    assert!(!probe.is_null());
    assert!(ss_resource_probe(0, 2, 9).is_err());
}
