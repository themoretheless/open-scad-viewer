//! Excessively redundant contracts for the source-complete thread trim
//! coverage certificate: exact affine partitions, retained/excluded census and
//! bounded original/stored isotopy.

use nurbs_core::construct::curves::thread::{Spec, certify_trim_candidates, trim_candidates};

fn certificate(
    z_bounds: [f64; 2],
) -> nurbs_core::construct::curves::thread::TrimCoverageCertificate {
    let spec = Spec::default();
    let trims = trim_candidates(spec, z_bounds, 1e-3).unwrap();
    assert!(trims.unresolved.is_empty());
    certify_trim_candidates(spec, &trims, 1e-6, 1e-3, 2560).unwrap()
}

#[test]
fn complete_slab_census_is_certified() {
    // Generous slab: 14 retained and 6 excluded original patches out of 20.
    let wide = certificate([-1., 1.]);
    assert_eq!(wide.source_patches, 20);
    assert_eq!(wide.retained_patches, 14);
    assert_eq!(wide.excluded_patches, 6);
    assert_eq!(
        wide.retained_patches + wide.excluded_patches,
        wide.source_patches
    );
    assert!(wide.exact_affine_partition);
    assert!(wide.stored_uv_isotopy_certified);
    assert!(wide.max_affine_z_error_upper >= 0.);
    assert!(wide.max_uv_error_upper >= 0.);
    assert!(wide.axial_error_band_upper >= 0.);
    // Narrow slab retains exactly one patch.
    let narrow = certificate([-0.05, 0.05]);
    assert_eq!(narrow.retained_patches, 1);
    assert_eq!(narrow.excluded_patches, 19);
    // Canonical positive slab around zero also certifies.
    let small = certificate([0., 0.001]);
    assert_eq!(small.source_patches, 20);
    // A window with unresolved candidates cannot be certified.
    let spec = Spec::default();
    let unresolved = trim_candidates(spec, [-0.5, 0.5], 1e-3).unwrap();
    assert!(!unresolved.unresolved.is_empty());
    assert!(certify_trim_candidates(spec, &unresolved, 1e-6, 1e-3, 2560).is_err());
    // Invalid tolerances, patch caps and candidates are refused.
    let trims = trim_candidates(spec, [-1., 1.], 1e-3).unwrap();
    assert!(certify_trim_candidates(spec, &trims, 0., 1e-3, 2560).is_err());
    assert!(certify_trim_candidates(spec, &trims, 1e-6, 0., 2560).is_err());
    assert!(certify_trim_candidates(spec, &trims, 1e-6, 1e-3, 10).is_err());
    let mut tampered = trim_candidates(spec, [-1., 1.], 1e-3).unwrap();
    tampered.excluded.pop();
    assert!(certify_trim_candidates(spec, &tampered, 1e-6, 1e-3, 2560).is_err());
    // Finding: the two-turn source census leaves one unresolved candidate in
    // the broad slab, so the complete-coverage certificate refuses atomically.
    let two_turns = Spec {
        turns: 2,
        ..Spec::default()
    };
    let trims = trim_candidates(two_turns, [-1., 1.], 1e-3).unwrap();
    assert!(!trims.unresolved.is_empty());
    assert!(certify_trim_candidates(two_turns, &trims, 1e-6, 1e-3, 2560).is_err());
}
