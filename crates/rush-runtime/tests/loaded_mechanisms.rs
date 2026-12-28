//! Inertia, weight and friction at the driven joint, against formulas.
use rush_runtime::compile;
use value_codec::{Value, json};

fn built(components: Value, closures: Value) -> Result<Value, (String, String)> {
    let mut product = json!({"id": "product", "op": "assembly", "components": components});
    if !closures.is_null() {
        product["closures"] = closures;
    }
    let document = json!({
        "language": "rush/ir-1", "units": "mm", "parameters": [], "root": "product",
        "nodes": [{"id": "bar", "op": "box", "size": [1, 1, 1]}, product],
    });
    compile(document).map_err(|e| (e.code.to_string(), e.message.to_string()))
}

fn number(v: &Value) -> f64 {
    v.as_f64().unwrap_or(f64::NAN)
}

fn near(found: &Value, expected: f64) {
    let found = number(found);
    let slack = 1e-5 * expected.abs().max(1.);
    assert!((found - expected).abs() < slack, "{found} {expected}");
}

/// An arm of 100 that turns in the upright plane, `angle` above the floor.
fn arm(angle: f64, mass: Value) -> Value {
    json!([
        {"id": "base", "input": "bar",
         "anchors": [{"id": "pin", "origin": [0, 0, 0], "rotation": [90, 0, 0]}],
         "placement": {"origin": [5, 6, 7], "rotation": [0, 0, 0]}},
        {"id": "arm", "input": "bar", "mass": mass,
         "anchors": [{"id": "end", "origin": [0, 0, 0], "rotation": [0, 0, 0]}],
         "mate": {"component": "base", "anchor": "pin", "own_anchor": "end", "gap": 0,
                  "rotation": [0, 0, 0],
                  "joint": {"kind": "revolute", "position": angle, "min": -180, "max": 180, "friction": 12}}},
    ])
}

#[test]
fn an_arm_is_held_against_its_weight() {
    for angle in [-70., 0., 25., 90.] {
        let mass = json!({"grams": 200, "center": [100, 0, 0], "inertia": [5000, 40000, 42000]});
        let found = built(arm(angle, mass), Value::Null).unwrap();
        let drive = &found["mechanisms"][0]["drives"][0];
        assert_eq!(drive["component"], "arm");
        assert_eq!(drive["status"], "moves");
        near(&drive["load"]["inertia"], 200. * 1e4 + 42000.);
        assert_eq!(number(&drive["load"]["inertia_change"]), 0.);
        let held = 0.2 * 9.80665 * 100. * f64::to_radians(angle).cos();
        near(&drive["load"]["holding"], held);
        near(&drive["load"]["friction"], 12.);
    }
}

#[test]
fn a_crank_carries_the_piston_and_the_friction_of_the_bore() {
    let turning = |position: f64, free: bool| json!({"kind": "revolute", "position": position, "min": -360, "max": 360, "free": free});
    let end = |id: &str, x: f64| json!({"id": id, "origin": [x, 0, 0], "rotation": [0, 0, 0]});
    let mate = |to: [&str; 2], own: &str, joint: Value| {
        json!({
            "component": to[0], "anchor": to[1], "own_anchor": own, "gap": 0,
            "rotation": [0, 0, 0], "joint": joint,
        })
    };
    for crank in [20., 75., 140., 250.] {
        let parts = json!([
            {"id": "frame", "input": "bar",
             "anchors": [end("shaft", 0.), {"id": "bore", "origin": [0, 0, 0], "rotation": [0, 90, 0]}],
             "placement": {"origin": [0, 0, 0], "rotation": [0, 0, 0]}},
            {"id": "crank", "input": "bar", "anchors": [end("near", 0.), end("far", 10.)],
             "mate": mate(["frame", "shaft"], "near", turning(crank, false))},
            {"id": "rod", "input": "bar", "anchors": [end("near", 0.), end("far", 40.)],
             "mate": mate(["crank", "far"], "near", turning(-10., true))},
            {"id": "piston", "input": "bar", "mass": {"grams": 30, "center": [0, 0, 0]},
             "anchors": [end("axis", 0.), {"id": "pin", "origin": [0, 0, 0], "rotation": [0, -90, 0]}],
             "mate": mate(["frame", "bore"], "axis",
                json!({"kind": "slider", "position": 40, "min": 0, "max": 60, "free": true, "friction": 2}))},
        ]);
        let closures = json!([{"id": "pin", "kind": "hinge",
            "a": {"component": "rod", "anchor": "far"}, "b": {"component": "piston", "anchor": "pin"}}]);
        let found = built(parts, closures).unwrap();
        let load = &found["mechanisms"][0]["drives"][0]["load"];
        // How far the piston goes per radian, and how that changes.
        let place = |a: f64| 10. * a.cos() + (1600. - (10. * a.sin()).powi(2)).sqrt();
        let a = f64::to_radians(crank);
        let first = |a: f64| (place(a + 1e-4) - place(a - 1e-4)) / 2e-4;
        let second = (first(a + 1e-3) - first(a - 1e-3)) / 2e-3;
        near(&load["inertia"], 30. * first(a).powi(2));
        near(&load["inertia_change"], 60. * first(a) * second);
        near(&load["holding"], 0.);
        near(&load["friction"], 2. * first(a).abs());
    }
}

#[test]
fn impossible_masses_are_refused() {
    for mass in [
        json!({"grams": 0, "center": [0, 0, 0]}),
        json!({"grams": 1, "center": [0, 0, 0], "inertia": [1, 1, 3]}),
        json!({"grams": 1, "center": [0, 0, 0], "inertia": [-1, 1, 1]}),
    ] {
        let (code, _) = built(arm(0., mass), Value::Null).unwrap_err();
        assert_eq!(code, "invalid_assembly");
    }
}

#[test]
fn a_component_without_a_place_is_refused_before_the_search() {
    let mut parts = arm(0., json!({"grams": 1, "center": [0, 0, 0]}));
    parts[1].as_object_mut().unwrap().remove("mate");
    let (code, message) = built(parts, Value::Null).unwrap_err();
    assert_eq!(code, "invalid_assembly");
    assert!(
        message.contains("exactly one placement or mate"),
        "{message}"
    );
}
