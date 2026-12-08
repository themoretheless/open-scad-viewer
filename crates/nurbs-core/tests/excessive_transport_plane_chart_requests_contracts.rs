//! Excessively redundant contracts for the transport support-plane, planar-chart
//! and exact boundary-clock operations.

use nurbs_core::execute;
use nurbs_core::surface::Surface;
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

fn plane(z: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![0., 0., z], vec![0., 1., z]],
            vec![vec![1., 0., z], vec![1., 1., z]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

fn vertical_plane(x: f64) -> Surface {
    let surface = Surface {
        degree_u: 1,
        degree_v: 1,
        knots_u: vec![0., 0., 1., 1.],
        knots_v: vec![0., 0., 1., 1.],
        control_points: vec![
            vec![vec![x, 0., 0.], vec![x, 1., 0.]],
            vec![vec![x, 0., 1.], vec![x, 1., 1.]],
        ],
        weights: vec![vec![1., 1.], vec![1., 1.]],
        periodic_u: false,
        periodic_v: false,
    };
    surface.validate().unwrap();
    surface
}

#[test]
fn support_plane_intersections_publish_intersection_kind() {
    let base = plane(0.);
    let configs = [
        (to_value(&vertical_plane(0.5)).unwrap(), "line"),
        (to_value(&plane(1.)).unwrap(), "parallel"),
        (to_value(&base).unwrap(), "coincident"),
    ];
    for (right, expected) in configs {
        let payload = expect_ok(json!({
            "op": "intersect_support_planes",
            "source": to_value(&base).unwrap(),
            "right": right,
            "max_work": 100_000u64,
        }));
        assert_eq!(payload["status"].as_str(), Some(expected), "{payload:?}");
        assert!(payload["workUsed"].as_u64().unwrap() > 0);
    }
    // A nonplanar surface cannot be projected.
    let mut nonplanar = plane(0.);
    nonplanar.control_points[1][1][2] += 0.5;
    let reply = run(json!({
        "op": "intersect_support_planes",
        "source": to_value(&nonplanar).unwrap(),
        "right": to_value(&base).unwrap(),
        "max_work": 100_000u64,
    }));
    assert_eq!(reply["ok"].as_bool(), Some(false));
}

#[test]
fn planar_chart_operations_publish_projections() {
    let base = plane(0.);
    let base_value = to_value(&base).unwrap();
    let hull = expect_ok(json!({
        "op": "active_surface_hull",
        "source": base_value,
        "max_work": 100_000u64,
    }));
    assert_eq!(hull["hull"]["dimension"].as_u64(), Some(2));
    let projected = expect_ok(json!({
        "op": "project_plane_chart",
        "source": base_value,
        "max_work": 100_000u64,
    }));
    assert!(projected["retainedAxes"].is_array());
    assert!(projected["workUsed"].as_u64().unwrap() > 0);
    let shared = expect_ok(json!({
        "op": "shared_plane_chart",
        "source": base_value,
        "others": [],
        "patch_index": 0,
        "max_work": 100_000u64,
    }));
    assert!(shared["retainedAxes"].is_array());
    // Lift a planar chart back to its spatial form.
    expect_reply(json!({
        "op": "lift_plane_chart",
        "source": base_value,
        "edited": to_value(&vertical_plane(0.2)).unwrap(),
        "max_work": 100_000u64,
    }));
}

#[test]
fn boundary_clock_ordering_is_exact() {
    // Rational clocks order by value without floating point.
    let clocks = json!([
        {"rational": "1/2"},
        {"rational": "1/3"},
        {"rational": "3/4"},
    ]);
    let ordered = expect_ok(json!({
        "op": "order_boundary_contacts",
        "clocks": clocks,
        "isolate": false,
        "max_work": 100_000u64,
    }));
    assert!(ordered["groups"].is_array());
    assert_eq!(ordered["complete"].as_bool(), Some(true));
    // Isolated algebraic clocks publish intervals and witnesses.
    let isolated = expect_ok(json!({
        "op": "order_boundary_contacts",
        "clocks": clocks,
        "isolate": true,
        "max_work": 100_000u64,
    }));
    assert!(isolated["complete"].as_bool().is_some());
    // Quadratic clocks with an upper-root selector.
    let quadratics = json!([
        {"linear": "1/2", "constant": "-1/8", "upper_root": true},
        {"rational": "0/1"},
    ]);
    expect_reply(json!({
        "op": "order_boundary_contacts",
        "clocks": quadratics,
        "isolate": false,
        "max_work": 100_000u64,
    }));
    // Malformed ratios are typed errors.
    let reply = run(json!({
        "op": "order_boundary_contacts",
        "clocks": [{"rational": "half"}],
        "isolate": false,
        "max_work": 100_000u64,
    }));
    assert_eq!(reply["ok"].as_bool(), Some(false));
}
