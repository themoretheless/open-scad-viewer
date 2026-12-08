//! Excessively redundant contracts for assembly centroid, line inertia,
//! two-plane unbalance decomposition, balance classification and planar
//! first moments.

use nurbs_core::surface_measure::{
    BalanceTolerance, InstalledCounterweightBounds, SurfaceAssemblyMassBounds,
    bound_assembly_balance_about_line, bound_assembly_first_mass_moment_about_plane,
    bound_assembly_inertia_about_line, bound_assembly_two_plane_unbalance,
    bound_mass_weighted_centroid, bound_mass_weighted_centroid_plane_distance,
    bound_two_plane_residual_unbalance,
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

fn assembly() -> [SurfaceAssemblyMassBounds; 2] {
    [piece([1., 0., 0.], 1.), piece([3., 0., 0.], 3.)]
}

#[test]
fn centroid_inertia_and_planar_moments_match_the_point_masses() {
    let pieces = assembly();
    // Weighted centroid: (1*1 + 3*3) / 4 = 2.5.
    let centroid = bound_mass_weighted_centroid(&pieces).unwrap();
    assert_contains(centroid[0], 2.5, 1e-12, "centroid x");
    assert_contains(centroid[1], 0., 1e-12, "centroid y");
    assert_contains(centroid[2], 0., 1e-12, "centroid z");
    // Inertia about the Z axis: 1*1^2 + 3*3^2 = 28.
    let inertia = bound_assembly_inertia_about_line(&pieces, [0., 0., 0.], [0., 0., 1.]).unwrap();
    assert_contains(inertia, 28., 1e-12, "line inertia");
    // Signed centroid distance from the plane x = 0 is 2.5.
    let distance =
        bound_mass_weighted_centroid_plane_distance(&pieces, [0., 0., 0.], [1., 0., 0.]).unwrap();
    assert_contains(distance, 2.5, 1e-12, "centroid plane distance");
    // First mass moment about that plane: 1*1 + 3*3 = 10.
    let moment =
        bound_assembly_first_mass_moment_about_plane(&pieces, [0., 0., 0.], [1., 0., 0.]).unwrap();
    assert_contains(moment, 10., 1e-12, "first mass moment");
    // Refusals: empty assemblies and zero normals.
    assert!(bound_mass_weighted_centroid(&[]).is_err());
    assert!(bound_assembly_inertia_about_line(&pieces, [0., 0., 0.], [0., 0., 0.]).is_err());
    assert!(
        bound_assembly_first_mass_moment_about_plane(&pieces, [0., 0., 0.], [0., 0., 0.]).is_err()
    );
}

#[test]
fn two_plane_unbalance_and_balance_status() {
    let pieces = assembly();
    // Static unbalance about Z is the vector (10, 0, 0); zero couple.
    let planes =
        bound_assembly_two_plane_unbalance(&pieces, [0., 0., 0.], [0., 0., 1.], [1., 3.]).unwrap();
    assert_contains(planes[0][0], 15., 1e-9, "plane 0 x");
    assert_contains(planes[1][0], -5., 1e-9, "plane 1 x");
    for plane in planes {
        assert!(plane.iter().all(|axis| axis[0] <= axis[1]));
    }
    // The centre of mass is 2.5 from the Z axis: outside a 0.1 tolerance.
    let (bounds, status) =
        bound_assembly_balance_about_line(&pieces, [0., 0., 0.], [0., 0., 1.], 0.1).unwrap();
    assert_contains(bounds, 2.5, 1e-12, "balance radius");
    assert_eq!(status, BalanceTolerance::Outside);
    let (_, status) =
        bound_assembly_balance_about_line(&pieces, [0., 0., 0.], [0., 0., 1.], 5.).unwrap();
    assert_eq!(status, BalanceTolerance::Within);
    // Installed counterweights cancel both equivalent plane vectors.
    let counterweights = [
        InstalledCounterweightBounds {
            mass_bounds: [1., 1.],
            radial_offset_bounds: [[-15., -15.], [0., 0.], [0., 0.]],
        },
        InstalledCounterweightBounds {
            mass_bounds: [1., 1.],
            radial_offset_bounds: [[5., 5.], [0., 0.], [0., 0.]],
        },
    ];
    let (residual, report) =
        bound_two_plane_residual_unbalance(planes, counterweights, [0.5, 0.5]).unwrap();
    for plane in residual {
        for axis in plane {
            assert_contains(axis, 0., 1e-9, "residual component");
        }
    }
    assert_eq!(report.overall_status, BalanceTolerance::Within);
    // Refusals: descending planes and negative installed mass.
    assert!(
        bound_assembly_two_plane_unbalance(&pieces, [0., 0., 0.], [0., 0., 1.], [3., 1.]).is_err()
    );
    assert!(bound_assembly_balance_about_line(&pieces, [0., 0., 0.], [0., 0., 1.], -1.).is_err());
    let negative = [
        InstalledCounterweightBounds {
            mass_bounds: [-1., -1.],
            radial_offset_bounds: [[0., 0.], [0., 0.], [0., 0.]],
        },
        InstalledCounterweightBounds {
            mass_bounds: [0., 0.],
            radial_offset_bounds: [[0., 0.], [0., 0.], [0., 0.]],
        },
    ];
    let planes =
        bound_assembly_two_plane_unbalance(&pieces, [0., 0., 0.], [0., 0., 1.], [1., 3.]).unwrap();
    assert!(bound_two_plane_residual_unbalance(planes, negative, [0.5, 0.5]).is_err());
}
