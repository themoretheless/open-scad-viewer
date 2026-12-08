//! Excessively redundant contracts for the remaining nominal gear-parameter
//! lanes: twist, internal/mounted contact ratio, mounting windows, tip/root
//! clearance, thinning, backlash, bore stock and planetary layout counts.

use nurbs_core::involute::{
    SpurMesh, derive_gear_twist_bounds, external_gear_bore_stock,
    internal_spur_contact_ratio_bounds, mounted_internal_spur_backlash_bounds,
    mounted_spur_backlash_bounds, mounted_spur_contact_ratio_bounds,
    mounting_window_for_contact_ratio, planet_tip_gap_bounds, planetary_layout_counts,
    spur_backlash_over_mounting_range, spur_contact_ratio_over_mounting_range,
    spur_tip_root_clearance_bounds, spur_tooth_thinning_bounds,
};

fn ordered([lo, hi]: [f64; 2]) -> bool {
    lo.is_finite() && hi.is_finite() && lo <= hi
}

#[test]
fn twist_contact_ratio_and_mounting_windows() {
    // Zero helix gives zero twist; a positive helix gives positive twist.
    assert_eq!(derive_gear_twist_bounds(2., 20, 10., 0.).unwrap(), [0., 0.]);
    let positive = derive_gear_twist_bounds(2., 20, 10., 15.).unwrap();
    assert!(positive[0] > 0. && ordered(positive));
    let negative = derive_gear_twist_bounds(2., 20, 10., -15.).unwrap();
    assert!(negative[1] < 0. && ordered(negative));
    // Internal contact ratio is positive and ordered.
    let internal = internal_spur_contact_ratio_bounds(2., 20, 40, 20.).unwrap();
    assert!(internal[1] > 0. && ordered(internal));
    assert!(internal_spur_contact_ratio_bounds(2., 40, 20, 20.).is_err());
    // Mounted external pair at its standard centre distance overlaps.
    let external =
        mounted_spur_contact_ratio_bounds(2., [20, 40], 20., SpurMesh::External, 60.).unwrap();
    assert!(external[1] > 0. && ordered(external));
    let over_range =
        spur_contact_ratio_over_mounting_range(2., [20, 40], 20., SpurMesh::External, [58., 62.])
            .unwrap();
    assert!(over_range[0] <= external[0] + 1e-9);
    assert!(over_range[1] >= external[1] - 1e-9);
    // A low requested ratio admits a wide mounting window.
    let window =
        mounting_window_for_contact_ratio(2., [20, 40], 20., SpurMesh::External, 1.0).unwrap();
    assert!(window[0] > 0. && window[0] <= window[1]);
    // Refusals: invalid modules, meshes and requested ratios.
    assert!(derive_gear_twist_bounds(0., 20, 10., 15.).is_err());
    assert!(mounted_spur_contact_ratio_bounds(2., [20, 40], 20., SpurMesh::Internal, 60.).is_err());
    assert!(mounting_window_for_contact_ratio(2., [20, 40], 20., SpurMesh::External, 0.).is_err());
}

#[test]
fn clearance_thinning_backlash_and_bore_lanes() {
    let clearance =
        spur_tip_root_clearance_bounds(2., [20, 40], [0.25, 0.25], SpurMesh::External, 62.)
            .unwrap();
    for bounds in clearance {
        assert!(ordered(bounds));
    }
    // Chord thinning is clipped to the supported zero-to-half-module range.
    let thinning = spur_tooth_thinning_bounds(2., 20, 20., 0.25, 20., [3.0, 3.2]).unwrap();
    assert!(ordered(thinning));
    assert!(thinning[0] >= 0. && thinning[1] <= 1. + 1e-9);
    assert!(spur_tooth_thinning_bounds(2., 20, 20., 0.25, 20., [0., 5.2]).is_err());
    // Zero thinning gives the nominal transverse backlash of the pair.
    let backlash = mounted_spur_backlash_bounds(2., [20, 40], 20., [0., 0.], 62.).unwrap();
    assert!(ordered(backlash));
    let internal_backlash =
        mounted_internal_spur_backlash_bounds(2., [20, 40], 20., [0., 0.], 20.).unwrap();
    assert!(ordered(internal_backlash));
    let over_range = spur_backlash_over_mounting_range(
        2.,
        [20, 40],
        20.,
        [0., 0.],
        SpurMesh::External,
        [60., 62.],
    )
    .unwrap();
    assert!(ordered(over_range));
    // Bore stock: concentric nominal bore of diameter 5 leaves a web.
    let stock = external_gear_bore_stock(2., 20, 0.25, [0., 0.], 5., 1.).unwrap();
    assert!(ordered(stock.root_web_mm) && ordered(stock.diameter_limit_mm));
    assert!(external_gear_bore_stock(2., 20, 0.25, [f64::NAN, 0.], 5., 1.).is_err());
    // Planetary lanes.
    let gap = planet_tip_gap_bounds(2., [12, 12], [[30., 30.], [30., 30.]], [60., 60.]).unwrap();
    assert!(ordered(gap));
    let counts = planetary_layout_counts(2., 24, 12, 0.1).unwrap();
    assert!(!counts.is_empty());
    assert!(counts.iter().all(|count| (2..=256).contains(count)));
    assert!(planetary_layout_counts(2., 2, 12, 0.1).is_err());
}
