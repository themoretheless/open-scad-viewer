//! Excessively redundant contracts for the nominal bevel-gear parameter
//! derivation, the qualified multi-patch flank and the placed teeth lane.

use nurbs_core::involute::{
    BevelGearSpec, SphericalInvoluteSpec, derive_bevel_gear_parameters, qualified_bevel_teeth,
    qualified_straight_bevel_patches,
};

fn flank_source() -> SphericalInvoluteSpec {
    SphericalInvoluteSpec {
        base_cone_angle: 0.5,
        roll: [0., 0.5],
    }
}

#[test]
fn derived_parameter_bounds_are_ordered() {
    let bounds = derive_bevel_gear_parameters(BevelGearSpec::default()).unwrap();
    let ordered = |[lo, hi]: [f64; 2]| lo.is_finite() && hi.is_finite() && lo <= hi;
    assert!(ordered(bounds.base_cone_angle));
    assert!(ordered(bounds.tip_cone_angle));
    assert!(ordered(bounds.root_cone_angle));
    assert!(ordered(bounds.pitch_roll));
    assert!(ordered(bounds.half_pitch_tooth_angle));
    assert!(ordered(bounds.pitch_involute_azimuth));
    assert!(ordered(bounds.tooth_step));
    for axis in bounds.cone_distances {
        assert!(ordered(axis));
        assert!(axis[0] > 0.);
    }
    for roll in bounds.roll {
        assert!(ordered(roll));
    }
    // A larger tooth count shrinks the tooth step.
    let more = BevelGearSpec {
        teeth: BevelGearSpec::default().teeth * 2,
        ..BevelGearSpec::default()
    };
    let wider = derive_bevel_gear_parameters(more).unwrap();
    assert!(wider.tooth_step[1] <= bounds.tooth_step[0] + 1e-12);
    // Invalid geometry is refused.
    let invalid = BevelGearSpec {
        teeth: 0,
        ..BevelGearSpec::default()
    };
    assert!(derive_bevel_gear_parameters(invalid).is_err());
}

#[test]
fn qualified_patches_and_teeth_reverify() {
    let distances = [5., 10.];
    let patches = qualified_straight_bevel_patches(flank_source(), distances, 0.1, 4).unwrap();
    assert!(!patches.patches().is_empty());
    assert_eq!(patches.cone_distances(), distances);
    for surface in patches.patches() {
        surface.validate().unwrap();
    }
    assert!(patches.certificate().error_upper.is_finite());
    patches.reverify().unwrap();
    // Placed teeth reuse the qualified nominal flank per tooth pair.
    let spec = BevelGearSpec {
        teeth: 6,
        ..BevelGearSpec::default()
    };
    let teeth = qualified_bevel_teeth(spec, 0.2, 4, 64).unwrap();
    assert!(!teeth.flanks().is_empty());
    assert_eq!(teeth.specification().teeth, 6);
    for flank in teeth.flanks() {
        assert!(!flank.patches.is_empty());
        for patch in &flank.patches {
            patch.validate().unwrap();
        }
    }
    assert!(teeth.certificate().world_error_upper.is_finite());
    assert!(teeth.certificate().flanks > 0 && teeth.certificate().surfaces > 0);
    teeth.reverify().unwrap();
    // Refusals: tolerance 0, zero patches, tiny surface budget.
    assert!(qualified_straight_bevel_patches(flank_source(), distances, 0., 4).is_err());
    assert!(qualified_straight_bevel_patches(flank_source(), distances, 0.1, 0).is_err());
    assert!(qualified_bevel_teeth(spec, 0., 4, 64).is_err());
}
