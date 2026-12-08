//! Excessively redundant contracts for the transport engineering-profile
//! primitive operations: every profile constructor must publish encoded
//! geometry or a typed error envelope.

use nurbs_core::execute;
use value_codec::{Value, from_str, json, to_string};

fn run(value: Value) -> Value {
    from_str(&execute(&to_string(&value).unwrap())).unwrap()
}

fn expect_ok(value: Value) -> Value {
    let reply = run(value);
    assert_eq!(reply["ok"].as_bool(), Some(true), "reply {reply:?}");
    let payload = reply["value"].clone();
    assert!(!payload.is_null(), "empty payload");
    payload
}

fn expect_error(value: Value) {
    let reply = run(value);
    assert_eq!(reply["ok"].as_bool(), Some(false), "reply {reply:?}");
    assert!(reply["error"]["code"].as_str().is_some());
    assert!(!reply["error"]["message"].as_str().unwrap_or("").is_empty());
}

#[test]
fn engineering_profile_operations_publish_encoded_profiles() {
    let center = json!([0.0, 0.0, 0.0]);
    for request in [
        json!({"op": "rounded_rectangle_profile", "center": center, "width": 2.0, "height": 1.0, "radius": 0.2}),
        json!({"op": "capsule_profile", "center": center, "straight": 1.0, "radius": 0.3}),
        json!({"op": "keyway_profile", "mouth": center, "width": 0.5, "depth": 0.3}),
        json!({"op": "t_slot_profile", "mouth": center, "neck_width": 0.3, "flange_width": 0.6, "neck_depth": 0.2, "total_depth": 0.4}),
        json!({"op": "dovetail_profile", "mouth": center, "mouth_width": 0.4, "base_width": 0.6, "depth": 0.3}),
        json!({"op": "poly_v_belt_profile", "center": center, "ribs": 3, "pitch": 0.02, "back_thickness": 0.01, "rib_height": 0.01}),
        json!({"op": "toothed_belt_profile", "center": center, "teeth": 10, "pitch": 0.01, "base_width": 0.005, "tip_width": 0.003, "back_thickness": 0.002, "tooth_height": 0.004}),
        json!({"op": "o_ring_groove_profile", "mouth": center, "width": 0.4, "depth": 0.2, "radius": 0.05}),
        json!({"op": "retaining_ring_profile", "center": center, "inner_radius": 0.4, "outer_radius": 0.5, "gap_degrees": 30.0}),
        json!({"op": "hex_fastener_profile", "center": center, "across_flats": 0.8}),
        json!({"op": "square_fastener_profile", "center": center, "across_flats": 0.6}),
    ] {
        let payload = expect_ok(request);
        assert!(payload.is_object() || payload.is_array(), "{payload:?}");
    }
    // The annular sector publishes an encoded surface.
    let sector = expect_ok(json!({
        "op": "annular_sector_surface",
        "center": center,
        "normal": [0.0, 0.0, 1.0],
        "inner_radius": 0.5,
        "outer_radius": 1.0,
        "start_degrees": 0.0,
        "sweep_degrees": 90.0,
    }));
    assert!(sector.is_object() || sector.is_array());
    // Invalid profile data is a typed error envelope.
    expect_error(
        json!({"op": "rounded_rectangle_profile", "center": center, "width": 0.2, "height": 0.2, "radius": 0.5}),
    );
    expect_error(json!({"op": "hex_fastener_profile", "center": center, "across_flats": -1.0}));
    expect_error(
        json!({"op": "retaining_ring_profile", "center": center, "inner_radius": 0.6, "outer_radius": 0.5, "gap_degrees": 30.0}),
    );
    expect_error(
        json!({"op": "annular_sector_surface", "center": center, "normal": [0.0, 0.0, 0.0], "inner_radius": 0.5, "outer_radius": 1.0, "start_degrees": 0.0, "sweep_degrees": 90.0}),
    );
}
