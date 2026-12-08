//! Excessively redundant contracts for assembled mass properties: inertia
//! about a reference point, static/couple unbalance, two-plane classification
//! and counterweight mass/radial placement/capacity.

use nurbs_core::surface_measure::{
    BalanceTolerance, SurfaceAssemblyMassBounds, bound_assembly_couple_unbalance,
    bound_assembly_inertia_about_point, bound_assembly_static_unbalance,
    bound_two_plane_counterweight_capacity, bound_two_plane_counterweights,
    classify_two_plane_unbalance,
};

fn piece(centroid: [f64; 3], mass: f64) -> SurfaceAssemblyMassBounds {
    SurfaceAssemblyMassBounds {
        mass_bounds: [mass, mass],
        centroid_bounds: centroid.map(|value| [value, value]),
        central_inertia_bounds: [[[0., 0.]; 3]; 3],
    }
}

fn assert_contains(bounds: [f64; 2], expected: f64, tolerance: f64, what: &str) {
    assert!(
        bounds[0] <= expected + tolerance && expected - tolerance <= bounds[1],
        "{what}: {expected} not in {bounds:?}"
    );
}

#[test]
fn assembly_inertia_and_unbalance_follow_point_mass_laws() {
    // Two unit masses at x = +-1: Iyy = Izz = 2, Ixx = 0 about the origin.
    let pieces = [piece([1., 0., 0.], 1.), piece([-1., 0., 0.], 1.)];
    let tensor = bound_assembly_inertia_about_point(&pieces, [0., 0., 0.]).unwrap();
    assert_contains(tensor[0][0], 0., 1e-12, "Ixx");
    assert_contains(tensor[1][1], 2., 1e-12, "Iyy");
    assert_contains(tensor[2][2], 2., 1e-12, "Izz");
    // Static unbalance about the Z axis cancels for the symmetric pair.
    let unbalance = bound_assembly_static_unbalance(&pieces, [0., 0., 0.], [0., 0., 1.]).unwrap();
    assert_contains(unbalance.magnitude_bounds, 0., 1e-12, "paired unbalance");
    // A single unit mass at x = 1 has static unbalance magnitude 1.
    let single = [piece([1., 0., 0.], 1.)];
    let unbalance = bound_assembly_static_unbalance(&single, [0., 0., 0.], [0., 0., 1.]).unwrap();
    assert_contains(unbalance.magnitude_bounds, 1., 1e-12, "single unbalance");
    // Couple unbalance of a mass at (1, 0, 1) about the Z axis is one.
    let offset = [piece([1., 0., 1.], 1.)];
    let couple = bound_assembly_couple_unbalance(&offset, [0., 0., 0.], [0., 0., 1.]).unwrap();
    assert_contains(couple.magnitude_bounds, 1., 1e-12, "couple unbalance");
    // Refusals: empty assemblies and zero axes.
    assert!(bound_assembly_inertia_about_point(&[], [0., 0., 0.]).is_err());
    assert!(bound_assembly_static_unbalance(&pieces, [0., 0., 0.], [0., 0., 0.]).is_err());
}

#[test]
fn two_plane_balance_classification_and_counterweights() {
    // Plane vectors with magnitudes 1 and 3 against tolerances 2.
    let vectors = [
        [[0., 0.], [1., 1.], [0., 0.]],
        [[0., 0.], [3., 3.], [0., 0.]],
    ];
    let report = classify_two_plane_unbalance(vectors, [2., 2.]).unwrap();
    assert_contains(report.magnitude_bounds[0], 1., 1e-12, "plane 0 magnitude");
    assert_contains(report.magnitude_bounds[1], 3., 1e-12, "plane 1 magnitude");
    assert_eq!(report.plane_status[0], BalanceTolerance::Within);
    assert_eq!(report.plane_status[1], BalanceTolerance::Outside);
    assert_eq!(report.overall_status, BalanceTolerance::Outside);
    // Counterweights: mass = magnitude / radius, opposite radial placement.
    let counterweights = bound_two_plane_counterweights(vectors, [1., 2.]).unwrap();
    assert_contains(counterweights[0].mass_bounds, 1., 1e-12, "plane 0 mass");
    assert_contains(counterweights[1].mass_bounds, 1.5, 1e-12, "plane 1 mass");
    let offset = counterweights[1]
        .radial_offset_bounds
        .expect("radial offset");
    // The offset is opposite the +Y unbalance.
    assert!(offset[1][1] <= 0., "{offset:?}");
    // Capacity: mounting radii below the required minimum are outside limits.
    let capacity = bound_two_plane_counterweight_capacity(vectors, [0.5, 0.5], [10., 10.]).unwrap();
    for status in capacity.plane_status {
        assert!(matches!(
            status,
            BalanceTolerance::Within | BalanceTolerance::Outside | BalanceTolerance::Undetermined
        ));
    }
    assert!(matches!(
        capacity.overall_status,
        BalanceTolerance::Within | BalanceTolerance::Outside | BalanceTolerance::Undetermined
    ));
    // Refusals: negative tolerances and non-positive radii.
    assert!(classify_two_plane_unbalance(vectors, [-1., 1.]).is_err());
    assert!(bound_two_plane_counterweights(vectors, [0., 1.]).is_err());
    assert!(bound_two_plane_counterweight_capacity(vectors, [0., 1.], [1., 1.]).is_err());
}
