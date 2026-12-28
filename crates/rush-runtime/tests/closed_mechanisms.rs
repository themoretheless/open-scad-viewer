use rush_runtime::compile;
use value_codec::{Value, json};

fn anchor(id: &str, x: f64) -> Value {
    json!({"id": id, "origin": [x, 0, 0], "rotation": [0, 0, 0]})
}

fn link(id: &str, length: f64, to: [&str; 2], joint: Value) -> Value {
    json!({
        "id": id, "input": "bar", "anchors": [anchor("near", 0.), anchor("far", length)],
        "mate": {
            "component": to[0], "anchor": to[1], "own_anchor": "near", "gap": 0,
            "rotation": [0, 0, 0], "joint": joint,
        },
    })
}

fn turning(position: f64, free: bool) -> Value {
    json!({"kind": "revolute", "position": position, "min": -360, "max": 360, "free": free})
}

fn built(components: Vec<Value>, closures: Value) -> Result<Value, (String, String)> {
    let document = json!({
        "language": "rush/ir-1", "units": "mm", "parameters": [], "root": "product",
        "nodes": [
            {"id": "bar", "op": "box", "size": [1, 1, 1]},
            {"id": "product", "op": "assembly", "components": components, "closures": closures},
        ],
    });
    compile(document).map_err(|e| (e.code.to_string(), e.message.to_string()))
}

fn frame(anchors: Value) -> Value {
    json!({
        "id": "frame", "input": "bar", "anchors": anchors,
        "placement": {"origin": [0, 0, 0], "rotation": [0, 0, 0]},
    })
}

fn hinge(a: [&str; 2], b: [&str; 2], kind: &str) -> Value {
    json!([{
        "id": "pin", "kind": kind,
        "a": {"component": a[0], "anchor": a[1]}, "b": {"component": b[0], "anchor": b[1]},
    }])
}

fn number(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

/// Ground 40, crank 10, coupler 35, rocker 25; the crank is driven.
fn four_bar(crank: f64, coupler: f64, start: [f64; 2]) -> Result<Value, (String, String)> {
    let parts = vec![
        frame(json!([anchor("left", 0.), anchor("right", 40.)])),
        link("crank", 10., ["frame", "left"], turning(crank, false)),
        link(
            "coupler",
            coupler,
            ["crank", "far"],
            turning(start[0], true),
        ),
        link("rocker", 25., ["frame", "right"], turning(start[1], true)),
    ];
    built(parts, hinge(["coupler", "far"], ["rocker", "far"], "hinge"))
}

#[test]
fn a_four_bar_linkage_closes_at_every_crank_angle() {
    // The start of every position is the end of the one before, as when the crank turns.
    let mut start = [30., 110.];
    for step in 0..=36 {
        let crank = 10. * f64::from(step);
        let found = four_bar(crank, 35., start).unwrap();
        let mechanism = &found["mechanisms"][0];
        assert_eq!(mechanism["status"], "solved", "{crank}");
        assert_eq!(mechanism["remaining_freedom"], 0);
        assert!(number(&mechanism["closures"][0]["gap_mm"]) < 1e-6);
        start = [0, 1].map(|i| number(&mechanism["joints"][i]["position"]));
        // The pin stands 35 from the end of the crank and 25 from the right support.
        let rocker = start[1].to_radians();
        let pin = [40. + 25. * rocker.cos(), 25. * rocker.sin()];
        let end = [
            10. * crank.to_radians().cos(),
            10. * crank.to_radians().sin(),
        ];
        assert!(
            ((pin[0] - end[0]).hypot(pin[1] - end[1]) - 35.).abs() < 1e-6,
            "{crank}"
        );
        assert!(pin[1] > 0., "the linkage folded over at {crank}");
    }
    assert!(
        (start[1] - {
            let first = four_bar(0., 35., [30., 110.]).unwrap();
            number(&first["mechanisms"][0]["joints"][1]["position"])
        })
        .abs()
            < 1e-5
    );
}

#[test]
fn a_piston_stands_where_the_rod_holds_it() {
    for crank in [0., 35., 90., 180., 250.] {
        let parts = vec![
            frame(json!([
                anchor("shaft", 0.),
                {"id": "bore", "origin": [0, 0, 0], "rotation": [0, 90, 0]},
            ])),
            link("crank", 10., ["frame", "shaft"], turning(crank, false)),
            link("rod", 40., ["crank", "far"], turning(-10., true)),
            json!({
                "id": "piston", "input": "bar", "anchors": [
                    {"id": "axis", "origin": [0, 0, 0], "rotation": [0, 0, 0]},
                    {"id": "pin", "origin": [0, 0, 0], "rotation": [0, -90, 0]},
                ],
                "mate": {
                    "component": "frame", "anchor": "bore", "own_anchor": "axis", "gap": 0,
                    "rotation": [0, 0, 0],
                    "joint": {"kind": "slider", "position": 40, "min": 0, "max": 60, "free": true},
                },
            }),
        ];
        let found = built(parts, hinge(["rod", "far"], ["piston", "pin"], "hinge")).unwrap();
        let mechanism = &found["mechanisms"][0];
        let angle: f64 = f64::to_radians(crank);
        let expected = 10. * angle.cos() + (1600. - (10. * angle.sin()).powi(2)).sqrt();
        let position = number(&mechanism["joints"][1]["position"]);
        assert!(
            (position - expected).abs() < 1e-6,
            "{crank}: {position} {expected}"
        );
        // How far the piston goes per degree of the crank, by the same formula.
        let drive = &mechanism["drives"][0];
        assert_eq!(
            (&drive["component"], &drive["status"]),
            (&json!("crank"), &json!("moves"))
        );
        let speed = -10. * angle.sin()
            - 100. * angle.sin() * angle.cos() / (1600. - (10. * angle.sin()).powi(2)).sqrt();
        let rate = number(&drive["rates"][1]["rate"]);
        assert!(
            (rate - speed.to_radians()).abs() < 1e-7,
            "{crank}: {rate} {speed}"
        );
        // The placement follows the found position.
        let piston = &found["assembly_components"][3];
        assert_eq!(piston["id"], "piston");
        assert!((number(&piston["matrix"][3]) - expected).abs() < 1e-6);
    }
}

#[test]
fn free_joints_follow_the_driven_one_at_the_reported_rates() {
    let positions = |crank: f64| {
        let found = four_bar(crank, 35., [30., 110.]).unwrap();
        let mechanism = found["mechanisms"][0].clone();
        let at = [0, 1].map(|i| number(&mechanism["joints"][i]["position"]));
        (at, mechanism)
    };
    for crank in [20., 75., 140.] {
        let (_, mechanism) = positions(crank);
        let (more, less) = (positions(crank + 0.01).0, positions(crank - 0.01).0);
        let drives = mechanism["drives"].as_array().unwrap();
        assert_eq!(drives.len(), 1);
        assert_eq!(drives[0]["kind"], "revolute");
        for i in 0..2 {
            let rate = number(&drives[0]["rates"][i]["rate"]);
            let step = (more[i] - less[i]) / 0.02;
            assert!((rate - step).abs() < 1e-5, "{crank}: {rate} {step}");
        }
    }
}

#[test]
fn an_impossible_linkage_is_refused_with_the_gap() {
    let (code, message) = four_bar(180., 10., [0., 180.]).unwrap_err();
    assert_eq!(code, "open_mechanism");
    // From -10 to 40 there are 50, the bars reach 35.
    assert!(message.contains("pin stays open by 15.0"), "{message}");
}

#[test]
fn a_loose_chain_is_reported_as_movable() {
    let parts = vec![
        frame(json!([anchor("left", 0.), anchor("right", 40.)])),
        link("a", 20., ["frame", "left"], turning(40., true)),
        link("b", 20., ["a", "far"], turning(-50., true)),
        link("c", 20., ["b", "far"], turning(-50., true)),
    ];
    let found = built(parts, hinge(["c", "far"], ["frame", "right"], "point")).unwrap();
    assert_eq!(found["mechanisms"][0]["status"], "movable");
    assert_eq!(found["mechanisms"][0]["remaining_freedom"], 1);
}

#[test]
fn a_slide_leaves_the_distance_along_the_axis_open() {
    let parts = vec![
        frame(
            json!([anchor("left", 0.), {"id": "rail", "origin": [30, 0, 0], "rotation": [0, 0, 0]}]),
        ),
        link("arm", 30., ["frame", "left"], turning(20., true)),
    ];
    let mut arm = parts;
    arm[1]["mate"]["gap"] = json!(7);
    let found = built(
        arm.clone(),
        hinge(["frame", "rail"], ["arm", "far"], "slide"),
    )
    .unwrap();
    assert!(number(&found["mechanisms"][0]["joints"][0]["position"]).abs() < 1e-5);
    let (code, _) = built(arm, hinge(["frame", "rail"], ["arm", "far"], "hinge")).unwrap_err();
    assert_eq!(code, "open_mechanism");
}

#[test]
fn free_joints_and_closures_need_each_other() {
    let parts = |free| {
        vec![
            frame(json!([anchor("left", 0.), anchor("right", 40.)])),
            link("arm", 40., ["frame", "left"], turning(5., free)),
        ]
    };
    assert_eq!(
        built(parts(true), json!([])).unwrap_err().0,
        "invalid_assembly"
    );
    let pin = hinge(["arm", "far"], ["frame", "right"], "hinge");
    assert_eq!(
        built(parts(false), pin.clone()).unwrap_err().0,
        "invalid_assembly"
    );
    assert!(built(parts(true), pin).is_ok());
    let same = hinge(["arm", "far"], ["arm", "near"], "hinge");
    assert_eq!(built(parts(true), same).unwrap_err().0, "invalid_assembly");
    let unknown = hinge(["arm", "far"], ["frame", "top"], "hinge");
    assert_eq!(
        built(parts(true), unknown).unwrap_err().0,
        "invalid_assembly"
    );
}
