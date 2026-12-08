//! Excessively redundant contracts for nominal spur-gear parameter bounds,
//! external contact ratio, tip/root clearance margins and tooth chord bounds.
//!
//! The authored module/tooth data fixes the pitch radius analytically; standard
//! 20-tooth 20-degree pairs have contact ratio near 1.6 and positive tip-root
//! clearance at standard centre distance.

use nurbs_core::involute::{
    SpurMesh, derive_gear_parameter_bounds, external_spur_contact_ratio_bounds,
    spur_tip_root_clearance_bounds, spur_tooth_chord_bounds,
};

fn assert_contains(bounds: [f64; 2], expected: f64, tolerance: f64, what: &str) {
    assert!(
        bounds[0] <= expected + tolerance && expected - tolerance <= bounds[1],
        "{what}: {expected} not in {bounds:?}"
    );
}

#[test]
fn nominal_gear_parameters_follow_the_module() {
    let bounds = derive_gear_parameter_bounds(2., 20, 20., 0.5, 0.1, false).unwrap();
    assert_contains(bounds.pitch_radius, 20., 1e-9, "pitch radius");
    // Tip and root radii bracket the pitch circle for external gears.
    assert!(bounds.tip_radius[0] > bounds.pitch_radius[1]);
    assert!(bounds.root_radius[1] < bounds.pitch_radius[0]);
    assert!(bounds.root_radius[0] > 0.);
    assert!(bounds.base_radius[0] < bounds.pitch_radius[0]);
    // All published intervals are nonempty.
    for interval in [
        bounds.pitch_radius,
        bounds.base_radius,
        bounds.tip_radius,
        bounds.root_radius,
        bounds.roll_start,
        bounds.roll_end,
        bounds.half_base_angle,
        bounds.tooth_step,
        bounds.half_low_angle,
        bounds.half_high_angle,
    ] {
        assert!(interval[0] <= interval[1], "{interval:?}");
    }
    // An internal ring cuts its tip inside the pitch circle and its root
    // extends outward.
    let internal = derive_gear_parameter_bounds(2., 20, 20., 0.5, 0.1, true).unwrap();
    assert!(internal.tip_radius[1] < internal.pitch_radius[0]);
    assert!(internal.root_radius[0] > internal.pitch_radius[1]);
    // Refusals: unsupported module/tooth count/pressure/allowances.
    assert!(derive_gear_parameter_bounds(0.01, 20, 20., 0.5, 0.1, false).is_err());
    assert!(derive_gear_parameter_bounds(2., 2, 20., 0.5, 0.1, false).is_err());
    assert!(derive_gear_parameter_bounds(2., 20, 5., 0.5, 0.1, false).is_err());
    assert!(derive_gear_parameter_bounds(2., 20, 20., -1., 0.1, false).is_err());
    assert!(derive_gear_parameter_bounds(2., 20, 20., 0.5, f64::NAN, false).is_err());
}

#[test]
fn contact_ratio_and_clearance_are_positive_for_standard_pairs() {
    let ratio = external_spur_contact_ratio_bounds(2., [20, 20], 20.).unwrap();
    assert!(ratio[0] <= ratio[1]);
    assert!(ratio[0] > 1.3 && ratio[1] < 2.2, "ratio {ratio:?}");
    // Standard centre distance (sum of pitch radii): clearance is the authored
    // quarter-module allowance.
    let margins =
        spur_tip_root_clearance_bounds(2., [20, 20], [0.5, 0.5], SpurMesh::External, 40.).unwrap();
    for margin in margins {
        assert!(margin[0] <= margin[1]);
        assert_contains(margin, 0.5, 0.05, "tip-root margin");
    }
    // A centre distance that closes the gap reports overlap.
    let overlap =
        spur_tip_root_clearance_bounds(2., [20, 20], [0.5, 0.5], SpurMesh::External, 38.).unwrap();
    assert!(overlap[0][1] < 0., "overlap {overlap:?}");
    // Tooth chord at the pitch circle is close to half the circular pitch.
    let chord = spur_tooth_chord_bounds(2., 20, 20., 0.5, 0.1, 20.).unwrap();
    assert!(chord.chord_length[0] <= chord.chord_length[1]);
    assert!(
        chord.chord_length[0] > 1. && chord.chord_length[1] < 4.,
        "{chord:?}"
    );
    assert!(chord.depth_from_tip[0] <= chord.depth_from_tip[1]);
    // Refusals: invalid module/pressure/centre distance.
    assert!(external_spur_contact_ratio_bounds(0., [20, 20], 20.).is_err());
    assert!(external_spur_contact_ratio_bounds(2., [20, 20], 5.).is_err());
    assert!(
        spur_tip_root_clearance_bounds(2., [20, 20], [0.5, 0.5], SpurMesh::External, 0.).is_err()
    );
}
