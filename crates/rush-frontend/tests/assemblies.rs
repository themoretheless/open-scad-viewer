use rush_frontend::compile;
use value_codec::json;

fn refused(source: &str) -> String {
    compile(source).unwrap_err().message
}

#[test]
fn an_assembly_is_written_as_records() {
    let source = r#"
param crank: 30deg range 0deg..360deg
bar = box([10mm, 2mm, 1mm])
show assembly(
  frame: {part: box([40mm, 4mm, 1mm]), at: [0mm, 0mm, -1mm], anchors: {left: [0mm, 0mm, 0mm], bore: {at: [0mm, 0mm, 0mm], turn: [0deg, 90deg, 0deg]}}},
  crank: {part: bar, on: "frame.left", by: "near", hinge: crank, limits: [0deg, 360deg], anchors: {near: [0mm, 0mm, 0mm], far: [10mm, 0mm, 0mm]}},
  piston: {part: bar, on: "frame.bore", by: "axis", slide: 40mm, limits: [0mm, 60mm], free: true, gap: 1mm, anchors: {axis: {}}},
  close: [{point: ["crank.far", "piston.axis"]}, {id: "second", hinge: ["crank.far", "frame.left"]}]
)"#;
    let graph = compile(source).unwrap();
    let node = graph["nodes"].as_array().unwrap().last().unwrap();
    assert_eq!(node["op"], "assembly");
    let parts = &node["components"];
    assert_eq!(parts[0]["id"], "frame");
    assert_eq!(parts[0]["anchors"][1]["id"], "bore");
    assert_eq!(parts[0]["anchors"][0]["rotation"], json!([0, 0, 0]));
    assert_eq!(parts[1]["mate"]["component"], "frame");
    assert_eq!(parts[1]["mate"]["joint"]["kind"], "revolute");
    assert_eq!(
        parts[1]["mate"]["joint"]["position"],
        json!({"param": "crank"})
    );
    assert!(parts[1]["mate"]["joint"]["free"].is_null());
    assert_eq!(parts[2]["mate"]["joint"]["kind"], "slider");
    assert_eq!(parts[2]["mate"]["joint"]["free"], true);
    assert_eq!(parts[1]["input"], parts[2]["input"]);
    assert_eq!(
        node["closures"],
        json!([
            {"id": "closure1", "kind": "point", "a": {"component": "crank", "anchor": "far"}, "b": {"component": "piston", "anchor": "axis"}},
            {"id": "second", "kind": "hinge", "a": {"component": "crank", "anchor": "far"}, "b": {"component": "frame", "anchor": "left"}},
        ])
    );
}

#[test]
fn a_sketch_is_written_as_records() {
    let source = r#"
param width: 20mm range 5mm..50mm
plate = sketch(
  points: {a: [0mm, 0mm], b: [19mm, 1mm], c: [21mm, 9mm], d: [-1mm, 11mm], m: [9mm, 5mm]},
  outline: ["a", "b", "c", "d"],
  circles: {hole: {center: "m", radius: 3mm}},
  holes: ["hole"],
  rules: [{fix: "a", at: [0mm, 0mm]}, {horizontal: ["a", "b"]}, {distance: ["a", "b"], value: width}, {id: "bore", radius: "hole", value: 3mm}],
  loose: true
)
show plate.extrude(3mm)"#;
    let graph = compile(source).unwrap();
    let node = &graph["nodes"][0];
    assert_eq!(node["op"], "sketch");
    assert_eq!(node["points"].as_array().unwrap().len(), 5);
    assert_eq!(node["boundary"], json!(["a", "b", "c", "d"]));
    assert_eq!(
        node["constraints"][1],
        json!({"id": "rule2", "kind": "horizontal", "a": "a", "b": "b"})
    );
    assert_eq!(node["constraints"][2]["value"], json!({"param": "width"}));
    assert_eq!(node["constraints"][3]["id"], "bore");
    assert_eq!(node["constraints"][3]["circle"], "hole");
    assert_eq!(node["allow_underconstrained"], true);
}

#[test]
fn mistakes_name_the_part_and_the_field() {
    let part =
        |fields: &str| format!("show assembly(base: {{part: box([1mm, 1mm, 1mm]){fields}}})");
    assert!(refused(&part(", height: 3")).contains("Component base does not take height"));
    assert!(refused(&part(", on: \"other\", by: \"x\"")).contains("such as \"base.top\""));
    assert!(refused(&part(", on: \"a.b\"")).contains("Component base needs by"));
    assert!(refused(&part(", on: \"a.b\", by: \"x\", hinge: 3deg")).contains("needs limits"));
    assert!(refused("show assembly(base: {at: [0, 0, 0]})").contains("Component base needs part"));
    assert!(refused("show assembly()").contains("needs components"));
    let sketch = |rule: &str| {
        format!(
            "show sketch(points: {{a: [0, 0], b: [1, 0], c: [0, 1]}}, rules: [{rule}]).extrude(1)"
        )
    };
    assert!(refused(&sketch("{level: [\"a\", \"b\"]}")).contains("Sketch rule 1 needs one of fix"));
    assert!(refused(&sketch("{horizontal: \"a\"}")).contains("holds 2 names"));
    assert!(refused(&sketch("{distance: [\"a\", \"b\"]}")).contains("needs value"));
}

#[test]
fn masses_and_friction_are_written_beside_the_joint() {
    let source = r#"// @rush/1
bar = box([10mm, 2mm, 2mm])
show assembly(
  base: {part: bar, anchors: {pin: [0mm, 0mm, 0mm]}},
  arm: {part: bar, on: "base.pin", by: "end", hinge: 10deg, limits: [0deg, 90deg], friction: 4,
    mass: {grams: 20, center: [5mm, 0mm, 0mm], inertia: [10, 20, 20]}, anchors: {end: {}}},
  tip: {part: bar, on: "arm.end", by: "end", mass: 3, anchors: {end: {}}}
)
"#;
    let found = rush_frontend::compile(source).unwrap();
    let nodes = found["nodes"].as_array().unwrap();
    let node = nodes.iter().find(|n| n["op"] == "assembly").unwrap();
    let parts = node["components"].as_array().unwrap();
    assert_eq!(parts[1]["mate"]["joint"]["friction"], 4);
    assert_eq!(parts[1]["mass"]["grams"], 20);
    assert_eq!(parts[1]["mass"]["inertia"][0], 10);
    assert_eq!(parts[2]["mass"]["center"][2], 0);
}
