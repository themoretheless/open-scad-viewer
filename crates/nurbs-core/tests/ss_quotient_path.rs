use nurbs_core::ss_intersection as ss;
#[path = "common/periodic_ss_wire.rs"]
mod fixture;
use fixture::wire;

#[test]
fn noncontractible_periodic_boundary_has_relative_material_transitions() {
    let wire = wire();
    wire.reverify().unwrap();
    assert!(ss::qualify_original_ss_winding(&wire, 0, [0.25, 0.25], Default::default()).is_err());
    for (a, b, odd) in [
        ([0.25, 0.25], [0.25, 0.75], true),
        ([3.99, 0.25], [4.01, 0.75], true),
        ([0.1, 0.25], [3.9, 0.25], false),
        ([8.25, 0.25], [8.25, 0.75], true),
    ] {
        let proof =
            ss::qualify_original_ss_path_parity(&wire, 0, a, b, Default::default()).unwrap();
        assert_eq!(proof.odd_crossings(), odd, "{a:?} -> {b:?}");
        proof.reverify().unwrap();
        let reversed =
            ss::qualify_original_ss_path_parity(&wire, 0, b, a, Default::default()).unwrap();
        assert_eq!(reversed.odd_crossings(), odd);
    }
    assert!(
        ss::qualify_original_ss_path_parity(
            &wire,
            0,
            [0.25, 0.5],
            [0.25, 0.75],
            ss::OriginalSsPathLimits {
                max_segments: 4,
                ..Default::default()
            }
        )
        .is_err()
    );
    assert!(
        ss::qualify_original_ss_path_parity(
            &wire,
            0,
            [0.25, 0.25],
            [8.25, 0.75],
            ss::OriginalSsPathLimits {
                max_periodic_copies: 1,
                ..Default::default()
            }
        )
        .is_err()
    );
}

#[test]
fn periodic_path_certifies_the_entire_target_box() {
    let wire = wire();
    let from = [3.9, 0.25];
    for (target, odd) in [
        ([[3.875, 4.125], [0.625, 0.875]], true),
        ([[3.875, 4.125], [0.125, 0.375]], false),
        ([[3.875, 4.125], [0.25, 0.25]], false),
        ([[7.875, 8.125], [0.625, 0.875]], true),
    ] {
        let proof = ss::qualify_original_ss_path_box_parity(&wire, 0, from, target, Default::default()).unwrap();
        assert_eq!(proof.odd_crossings(), odd);
        proof.reverify().unwrap();
    }
    let touching = [[3.875, 4.125], [0.5, 0.875]];
    assert!(ss::qualify_original_ss_path_box_parity(
        &wire, 0, from, touching, ss::OriginalSsPathLimits { max_segments: 64, ..Default::default() },
    ).is_err());
}

#[test]
fn planar_projection_reports_an_interior_boundary_station() {
    let wire = wire();
    let error = wire.winding_box(1, [[0.67, 0.68]; 2], Default::default()).unwrap_err();
    assert_eq!(error.message, "Original UV winding query contains an interior boundary station");
}
