//! Excessively redundant contracts for area/centroid/inertia/mass of periodic
//! trim patch sets.
//!
//! Patches are built from an axis-aligned UV rectangle on the periodic sheet;
//! the set total must equal the per-component area sum, the centroid and
//! central inertia must be published for positive retained area, and density
//! mass properties must scale the same areas.

use nurbs_core::editing::exact_periodic_surface::build_exact_periodic_surface_trim_patches;
use nurbs_core::surface::Surface;
use nurbs_core::surface_measure::{
    bound_component_mass_fractions, periodic_trim_patch_set_area,
    periodic_trim_patch_set_central_inertia, periodic_trim_patch_set_centroid,
    periodic_trim_patch_set_mass_with_density,
};
use nurbs_core::trim::periodic_patch::PeriodicTrimPatch;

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

fn patches() -> Vec<PeriodicTrimPatch> {
    let surface = periodic_sheet();
    let contour = rectangle(0., 0., 1., 0.5);
    let contours: [&[[f64; 2]]; 1] = [&contour];
    let report = build_exact_periodic_surface_trim_patches(&surface, &contours, WORK).unwrap();
    assert!(report.refusal.is_none(), "refusal {:?}", report.refusal);
    report.patches.expect("trim patches")
}

#[test]
fn patch_set_area_centroid_and_inertia_are_consistent() {
    let set = patches();
    assert!(!set.is_empty());
    let area = periodic_trim_patch_set_area(&set, 1e-2, 1e-6, 1_000, 1_000).unwrap();
    let total = area.total.area.expect("total trimmed area");
    assert!(total.bounds[0] > 0.);
    assert_eq!(area.components.len(), set.len());
    let component_sum: f64 = area
        .components
        .iter()
        .map(|component| component.value)
        .sum();
    assert!(
        (total.value - component_sum).abs() <= 1e-2,
        "total {} vs components {}",
        total.value,
        component_sum
    );
    let centroid = periodic_trim_patch_set_centroid(&set, 1e-2, 1e-6, 1_000, 1_000).unwrap();
    let bounds = centroid.centroid_bounds.expect("centroid bounds");
    for axis in bounds {
        assert!(axis[0] <= axis[1]);
    }
    assert!(centroid.measure.total.area.expect("centroid area").bounds[0] > 0.);
    let inertia = periodic_trim_patch_set_central_inertia(&set, 1e-2, 1e-6, 1_000, 1_000).unwrap();
    let tensor = inertia.central_inertia_bounds.expect("central inertia");
    for row in tensor {
        for entry in row {
            assert!(entry[0] <= entry[1]);
        }
    }
    // Refusals: invalid tolerances and budgets.
    assert!(periodic_trim_patch_set_area(&set, 0., 1e-6, 100, 100).is_err());
    assert!(periodic_trim_patch_set_area(&set, 1e-2, 0., 100, 100).is_err());
    assert!(periodic_trim_patch_set_area(&set, 1e-2, 1e-6, 0, 100).is_err());
}

#[test]
fn density_mass_and_fractions_follow_the_area() {
    let set = patches();
    let densities = vec![[2., 2.]];
    let report =
        periodic_trim_patch_set_mass_with_density(&set, &densities, 1e-2, 1e-6, 1_000, 1_000)
            .unwrap();
    let area = periodic_trim_patch_set_area(&set, 1e-2, 1e-6, 1_000, 1_000).unwrap();
    let area_value = area.total.area.expect("area").value;
    let total_mass = report.total_mass_bounds.expect("total mass");
    let expected_mass = 2. * area_value;
    assert!(
        total_mass[0] <= expected_mass + 1e-9 && expected_mass <= total_mass[1] + 1e-9,
        "{total_mass:?} vs {expected_mass}"
    );
    assert_eq!(report.component_mass_bounds.len(), set.len());
    let fractions = report
        .component_mass_fractions()
        .unwrap()
        .expect("mass fractions");
    assert_eq!(fractions.len(), set.len());
    for fraction in &fractions {
        assert!(fraction[0] >= 0. && fraction[1] <= 1.);
    }
    // Zero-total mass fractions are explicitly absent.
    assert!(
        bound_component_mass_fractions(&[[0., 0.], [0., 0.]])
            .unwrap()
            .is_none()
    );
    // Non-positive or mismatched densities are refused.
    assert!(
        periodic_trim_patch_set_mass_with_density(
            &set,
            &[[1., 1.], [1., 1.]],
            1e-3,
            1e-6,
            100,
            100
        )
        .is_err()
    );
    assert!(
        periodic_trim_patch_set_mass_with_density(&set, &[[0., 1.]], 1e-3, 1e-6, 100, 100).is_err()
    );
}
