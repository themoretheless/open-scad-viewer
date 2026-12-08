//! Excessively redundant contracts for the transport exact periodic-surface
//! edit operations on an original periodic ring support.

use nurbs_core::execute;
use nurbs_core::surface::Surface;
use value_codec::{Value, from_str, from_value, json, to_string, to_value};

fn run(value: Value) -> Value {
    from_str(&execute(&to_string(&value).unwrap())).unwrap()
}

fn surface() -> Surface {
    let ring = [[0., 0.], [1., 0.], [1., 1.], [0., 1.], [0., 0.]];
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![-1., 0., 1., 2., 3., 4., 5.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: ring
            .iter()
            .map(|xy| vec![vec![xy[0], xy[1], 0.], vec![xy[0], xy[1], 1.]])
            .collect(),
        weights: vec![vec![1., 1.]; 5],
        periodic_u: true,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn request(op: &str, extra: Value) -> Value {
    let mut value = json!({
        "op": op,
        "surface": to_value(&surface()).unwrap(),
        "max_work": 1_000_000u64,
    });
    for (key, item) in extra.as_object().unwrap() {
        value[key] = item.clone();
    }
    value
}

fn decode_surface(value: &Value) -> Surface {
    let surface: Surface = from_value(value.clone()).unwrap();
    surface.validate().unwrap();
    surface
}

#[test]
fn exact_periodic_surface_edits_publish_valid_geometry() {
    // Seam rotation and insertion.
    for (op, extra) in [
        (
            "rotate_periodic_surface_at_exact_knot",
            json!({"axis": "u", "parameter": 1.0}),
        ),
        (
            "insert_and_rotate_periodic_surface_seam",
            json!({"axis": "u", "parameter": 1.5}),
        ),
        ("open_exact_periodic_surface_axis", json!({"axis": "u"})),
        (
            "restrict_exact_periodic_surface_axis",
            json!({"axis": "u", "interval": [0.5, 2.5]}),
        ),
        (
            "restrict_exact_periodic_surface_over_turns",
            json!({"axis": "u", "interval": [0.5, 6.5]}),
        ),
    ] {
        let reply = run(request(op, extra));
        assert_eq!(reply["ok"].as_bool(), Some(true), "{op}: {reply:?}");
        decode_surface(&reply["value"]);
    }
    // Period algebra: simplify, reduce and repeat all publish either geometry
    // or a typed refusal.
    for (op, extra) in [
        ("simplify_exact_periodic_surface_axis", json!({"axis": "u"})),
        ("reduce_exact_periodic_surface_period", json!({"axis": "u"})),
        (
            "repeat_exact_periodic_surface_period",
            json!({"axis": "u", "turns": 2}),
        ),
        (
            "remove_exact_periodic_surface_knot",
            json!({"axis": "u", "knot": 1.0}),
        ),
        (
            "remove_exact_periodic_surface_seam_knot",
            json!({"axis": "u", "anchor": 1.0}),
        ),
    ] {
        let reply = run(request(op, extra));
        if reply["ok"].as_bool() == Some(true) {
            decode_surface(&reply["value"]);
        } else {
            assert!(reply["error"]["code"].as_str().is_some(), "{op}: {reply:?}");
        }
    }
    // Partition into strips: one part is published when the cut pattern is valid.
    let reply = run(request(
        "partition_exact_periodic_surface_axis",
        json!({"axis": "u", "seam": 0.0, "cuts": [1.0, 2.0, 3.0], "part": 1}),
    ));
    if reply["ok"].as_bool() == Some(true) {
        decode_surface(&reply["value"]);
    } else {
        assert!(reply["error"]["code"].as_str().is_some());
    }
    // Invalid axes and work budgets are typed errors.
    for extra in [json!({"axis": "w"})] {
        let reply = run(request("open_exact_periodic_surface_axis", extra));
        assert_eq!(reply["ok"].as_bool(), Some(false));
    }
    let mut invalid_work = request("open_exact_periodic_surface_axis", json!({"axis": "u"}));
    invalid_work["max_work"] = json!(0u64);
    assert_eq!(run(invalid_work)["ok"].as_bool(), Some(false));
}
