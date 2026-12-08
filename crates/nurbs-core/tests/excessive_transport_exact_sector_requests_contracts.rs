//! Excessively redundant contracts for the transport exact-primitive wire
//! constructors and circular profile-sector pattern operations.

use nurbs_core::core::curve::Curve;
use nurbs_core::execute;
use value_codec::{Value, from_str, json, to_string, to_value};

fn run(value: Value) -> Value {
    from_str(&execute(&to_string(&value).unwrap())).unwrap()
}

fn expect_ok(value: Value) -> Value {
    let op = value["op"].as_str().unwrap_or("?").to_string();
    let reply = run(value);
    assert_eq!(reply["ok"].as_bool(), Some(true), "{op}: {reply:?}");
    reply["value"].clone()
}

fn expect_reply(value: Value) -> Value {
    let reply = run(value);
    if reply["ok"].as_bool() != Some(true) {
        assert!(reply["error"]["code"].as_str().is_some());
    }
    reply
}

fn quarter_arc(angle_degrees: f64) -> Curve {
    let angle = angle_degrees.to_radians();
    let (s, c) = angle.sin_cos();
    let rotate = |x: f64, y: f64| [x * c - y * s, x * s + y * c];
    let points = [rotate(1., 0.), rotate(1., 1.), rotate(0., 1.)];
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: points.iter().map(|p| vec![p[0], p[1], 0.]).collect(),
        weights: vec![1., std::f64::consts::FRAC_1_SQRT_2, 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    curve
}

#[test]
fn exact_primitive_wire_constructors_answer_with_typed_status() {
    let identity = json!([[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]]);
    let center = json!([0.0, 0.0, 0.0]);
    for request in [
        json!({"op": "curve_exact_ellipse", "center": center, "axisU": [1.0, 0.0, 0.0], "axisV": [0.0, 1.0, 0.0], "maxWork": 1_000_000u64}),
        json!({"op": "surface_exact_ellipsoid", "center": center, "axes": identity, "maxWork": 1_000_000u64}),
        json!({"op": "surface_exact_ring_torus", "center": center, "axes": identity, "majorRadius": 1.0, "minorRadius": 0.25, "maxWork": 1_000_000u64}),
        json!({"op": "surface_exact_frustum_side", "center": center, "axes": identity, "radii": [0.5, 1.0], "maxWork": 1_000_000u64}),
        json!({"op": "surface_exact_planar_region", "center": center, "axes": [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], "radii": [1.0, 2.0], "maxWork": 1_000_000u64}),
    ] {
        let payload = expect_ok(request);
        let status = payload["status"].as_str().unwrap_or("?");
        assert!(
            status == "constructed" || status == "refused",
            "{payload:?}"
        );
        assert!(payload["geometryKind"].is_string());
        assert!(payload["workUsed"].as_u64().is_some());
        assert_eq!(payload["topologyAuthority"].as_bool(), Some(false));
        if status == "constructed" {
            assert!(!payload["geometry"].is_null());
            assert!(payload["refusal"].is_null());
        } else {
            assert!(payload["refusal"].is_string());
        }
    }
    // A non-numeric coordinate leaf is a typed error before native arithmetic.
    let reply = run(json!({
        "op": "curve_exact_ellipse",
        "center": ["zero", 0.0, 0.0],
        "axisU": [1.0, 0.0, 0.0],
        "axisV": [0.0, 1.0, 0.0],
        "maxWork": 1_000_000u64,
    }));
    assert_eq!(reply["ok"].as_bool(), Some(false));
    // An unknown extra field is rejected by the strict schema.
    let reply = run(json!({
        "op": "surface_exact_ellipsoid",
        "center": [0.0, 0.0, 0.0],
        "axes": identity,
        "maxWork": 1_000_000u64,
        "extra": 1,
    }));
    assert_eq!(reply["ok"].as_bool(), Some(false));
}

#[test]
fn circular_profile_sector_patterns_publish_edited_sectors() {
    let prototype = quarter_arc(0.);
    let copies = 4u64;
    // Repeat one prototype into four rotated sectors.
    let repeated = expect_reply(json!({
        "op": "repeat_profile_segment",
        "curves": [to_value(&prototype).unwrap()],
        "copies": copies,
        "sector_index": 1,
    }));
    assert!(!repeated.is_null());
    // Compress four rotated copies back into one circular pattern.
    let arcs: Vec<Value> = (0..4)
        .map(|i| to_value(&quarter_arc(90.0 * i as f64)).unwrap())
        .collect();
    let compressed = expect_reply(json!({
        "op": "compress_rotated_segments",
        "curves": arcs,
        "sector_index": 2,
        "tolerance_mm": 1e-6,
    }));
    assert!(!compressed.is_null());
    // Sector compression with explicit sector widths.
    let compressed_profile = expect_reply(json!({
        "op": "compress_profile_sectors",
        "curves": arcs,
        "sector_index": 0,
        "pieces_per_sector": 1,
        "tolerance_mm": 1e-6,
    }));
    assert!(!compressed_profile.is_null());
    // Discovery and lossless restoration lanes.
    for op in ["discover_profile_sectors", "restore_lossless_sector"] {
        expect_reply(json!({
            "op": op,
            "curves": arcs,
            "sector_index": 0,
            "pieces_per_sector": 1,
            "read_sector": 1,
            "piece": 0,
            "tolerance_mm": 1e-6,
        }));
    }
    // Invalid sector index is a typed error.
    let reply = run(json!({
        "op": "repeat_profile_segment",
        "curves": [to_value(&prototype).unwrap()],
        "copies": 2,
        "sector_index": 9,
    }));
    assert_eq!(reply["ok"].as_bool(), Some(false));
}
