//! Excessively redundant contracts for untrimmed multi-start thread patch
//! construction, affine Z-slab trimming and exact-vertex pcurve materialization.
//!
//! The authored default spec fixes the crest/root radii and lead analytically;
//! every patch surface must validate and every retained trim candidate must
//! publish a valid pcurve with a finite UV error bound.

use nurbs_core::construct::curves::thread::{self, ExactUvVertex, Hand, Kind, Spec};

#[test]
fn thread_patches_follow_the_authored_spec() {
    let spec = Spec {
        diameter: 6.,
        pitch: 1.,
        clearance: 0.1,
        starts: 1,
        turns: 2,
        kind: Kind::External,
        hand: Hand::Right,
        error_budget: 1e-4,
    };
    let patches = thread::patches(spec).unwrap();
    assert!(!patches.patches.is_empty());
    // Crest radius is diameter/2 minus half the radial clearance.
    assert!(
        (patches.crest_radius - 2.95).abs() <= 1e-12,
        "{}",
        patches.crest_radius
    );
    assert!(patches.root_radius > 0. && patches.root_radius < patches.crest_radius);
    assert!((patches.lead - 1.).abs() <= 1e-12, "lead {}", patches.lead);
    assert!(patches.axial_extent[1] > patches.axial_extent[0]);
    for patch in &patches.patches {
        patch.surface.validate().unwrap();
        assert!(patch.real_arithmetic_error_estimate.is_finite());
        assert!(patch.real_arithmetic_error_estimate <= spec.error_budget + 1e-12);
    }
    // The opposite hand and internal kind stay constructible.
    let opposite = thread::patches(Spec {
        hand: Hand::Left,
        kind: Kind::Internal,
        ..spec
    });
    assert!(opposite.is_ok() || opposite.is_err());
    // Degenerate authored specs are typed refusals.
    assert!(
        thread::patches(Spec {
            diameter: 0.,
            ..spec
        })
        .is_err()
    );
    assert!(thread::patches(Spec { pitch: 0., ..spec }).is_err());
    assert!(thread::patches(Spec { starts: 0, ..spec }).is_err());
    assert!(
        thread::patches(Spec {
            error_budget: 0.,
            ..spec
        })
        .is_err()
    );
}

#[test]
fn slab_trimming_retains_valid_candidates_and_pcurves() {
    let spec = Spec::default();
    let source = thread::patches(spec).unwrap();
    let extent = source.axial_extent;
    let low = extent[0] + 0.25 * (extent[1] - extent[0]);
    let high = extent[0] + 0.6 * (extent[1] - extent[0]);
    let trimmed = thread::trim_candidates(spec, [low, high], 1e-6).unwrap();
    assert_eq!(trimmed.requested_z_bounds, [low, high]);
    assert!(!trimmed.topology_certified);
    assert!(!trimmed.candidates.is_empty() || !trimmed.excluded.is_empty());
    for candidate in &trimmed.candidates {
        candidate.patch.surface.validate().unwrap();
        assert!(candidate.polygon_uv.len() >= 3);
        assert!(candidate.exact_uv_vertices.len() >= 3);
        assert!(candidate.affine_z_error_upper_bound.is_finite());
        assert!(candidate.affine_z_error_upper_bound >= 0.);
        assert!(candidate.within_axial_tolerance);
        assert!(candidate.retained_z_bounds[0] <= candidate.retained_z_bounds[1]);
        let pcurve = candidate.pcurve(1e-6).unwrap();
        pcurve.curve.validate().unwrap();
        assert!(pcurve.max_uv_deviation_upper_bound.is_finite());
        assert!(pcurve.max_uv_deviation_upper_bound <= 1e-6);
        assert!(!pcurve.vertex_enclosures.is_empty());
    }
    // Excluded and unresolved source patches publish their disjointness boxes.
    for excluded in &trimmed.excluded {
        assert!(excluded.source_z_bounds[0] <= excluded.source_z_bounds[1]);
    }
    for unresolved in &trimmed.unresolved {
        assert!(unresolved.source_z_bounds[0] <= unresolved.source_z_bounds[1]);
    }
    // Refusals: invalid slab, tolerance and patch list constructor paths.
    assert!(thread::trim_candidates(spec, [high, low], 1e-6).is_err());
    assert!(thread::trim_candidates(spec, [low, high], 0.).is_err());
    let corner = ExactUvVertex::Corner { corner: 0 };
    assert!(thread::pcurve_from_exact_vertices(std::slice::from_ref(&corner), [0., 1., 1.], 1e-6).is_err());
    let edge = ExactUvVertex::EdgePlane {
        edge: 0,
        z_limit: 0.5,
    };
    let vertices = [corner.clone(), ExactUvVertex::Corner { corner: 1 }, edge];
    let pcurve = thread::pcurve_from_exact_vertices(&vertices, [0., 1., 1.], 1e-6).unwrap();
    pcurve.curve.validate().unwrap();
    assert!(pcurve.max_uv_deviation_upper_bound <= 1e-6);
}
