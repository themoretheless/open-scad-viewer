use super::*;
use crate::{cad_body_keypoints, cad_sketch_keypoints};
use value_codec::from_value;

/// Ten pixels to a millimetre, seen from above.
const TOP: [f64; 12] = [10., 0., 0., 0., 0., -10., 0., 0., 0., 0., 0., 1.];

fn keep(mut found: Value) -> String {
    found["op"] = json!("cad_snap_targets");
    from_value(targets(found).unwrap()).unwrap()
}

fn request(shapes: &Value, point: Point) -> Value {
    json!({
        "shapes": shapes, "point": point, "view": TOP, "radius": 10., "grid": 0.,
        "gridAxes": [0, 1, 2], "geometry": true, "keypoints": true, "relations": true, "guides": false
    })
}

fn caught(v: Value) -> (Point, Option<String>) {
    let found = snap(v).unwrap();
    (
        field(&found, "point").unwrap(),
        from_value(found["kind"].clone()).unwrap(),
    )
}

fn close(a: Point, b: Point) {
    let far = a
        .iter()
        .zip(b)
        .map(|(a, b)| (a - b).abs())
        .fold(0., f64::max);
    assert!(far < 1e-9, "{a:?} is not {b:?}");
}

fn rounded_sketch() -> Value {
    let half = std::f64::consts::FRAC_1_SQRT_2;
    json!({"closed": true, "points": [], "retainedProfile": {"loops": [[
        {"degree": 1, "knots": [0., 0., 0.25, 1., 1.], "weights": [1., 1., 1.],
         "controlPoints": [[0., 10.], [0., 0.], [10., 0.]]},
        {"degree": 2, "knots": [0., 0., 0., 1., 1., 1.], "weights": [1., half, 1.],
         "controlPoints": [[10., 0.], [10., 10.], [0., 10.]]}
    ]]}})
}

#[test]
fn kept_targets_of_a_sketch_are_caught_in_its_plane() {
    let found = cad_sketch_keypoints::geometry(json!({"sketch": rounded_sketch()})).unwrap();
    assert_eq!(found["lines"].as_array().unwrap().len(), 2);
    assert_eq!(found["curves"][0]["breaks"].as_array().unwrap().len(), 17);
    let corner = &found["curves"][0]["curve"]["controlPoints"][1];
    assert_eq!(from_value::<Point>(corner.clone()).unwrap(), [10., 10., 0.]);
    let kept = keep(found);
    // The plane stands upright, so its second axis is seen as a point.
    let plane = json!({"origin": [5., 0., 0.], "u": [0., 1., 0.], "v": [0., 0., 1.]});
    let shapes = json!([{"targets": kept, "plane": plane}]);
    let mut on_curve = request(&shapes, [5., 8.0, 6.05]);
    on_curve["view"] = json!([0., 10., 0., 0., 0., 0., -10., 0., 0., 0., 0., 1.]);
    let (point, kind) = caught(on_curve);
    assert_eq!(kind.as_deref(), Some("edge"));
    assert!((point[1].hypot(point[2]) - 10.).abs() < 1e-9 && point[0] == 5.);

    assert!(targets(json!({"dispose": kept})).unwrap().is_null());
    assert!(targets(json!({"dispose": kept})).unwrap().is_null());
    assert!(snap(request(&shapes, [0.; 3])).is_err());
    assert_eq!(REGISTRY.with_borrow(|r| r.targets), 0);
}

#[test]
fn targets_of_a_body_name_the_edges_their_curves_belong_to() {
    let model = brep_core::cylinder(5., 10.).unwrap();
    let mesh =
        crate::dispatch(json!({"op": "brep_nurbs_tessellate", "model": model, "segments": 8}));
    let mesh = mesh.unwrap();
    let found = cad_body_keypoints::geometry(json!({"mesh": mesh, "brep": model})).unwrap();
    for curve in found["curves"].as_array().unwrap() {
        let edge: usize = field(curve, "edge").unwrap();
        let breaks: Vec<f64> = field(curve, "breaks").unwrap();
        let [first, last] = model.edges[edge].curve.domain();
        assert_eq!((breaks[0], breaks[16], breaks.len()), (first, last, 17));
    }
}

#[test]
fn a_polygon_marks_its_centers_corners_and_sides() {
    let kinds = |points: Value, closed: bool| {
        let sketch = json!({"sketch": {"closed": closed, "points": points}});
        let found = cad_sketch_keypoints::geometry(sketch).unwrap();
        let kinds: Vec<_> = found["points"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["kind"].as_str().unwrap().to_owned())
            .collect();
        (kinds, found["lines"].as_array().unwrap().len())
    };
    let square = json!([[0., 0.], [4., 0.], [4., 4.], [0., 4.]]);
    let (whole, sides) = kinds(square.clone(), true);
    assert_eq!((whole.len(), sides), (9, 4));
    assert_eq!(
        whole.iter().filter(|kind| kind.ends_with("center")).count(),
        1
    );
    let (open, sides) = kinds(square, false);
    assert_eq!((open.len(), sides), (7, 3));
    let (corner, _) = kinds(json!([[0., 0.], [4., 0.], [0., 4.]]), true);
    assert_eq!(
        corner
            .iter()
            .filter(|kind| kind.ends_with("center"))
            .count(),
        2
    );
}

#[test]
fn round_sketches_give_the_arc_itself() {
    let arc = |kind: &str, sweep: f64| {
        let analytic =
            json!({"kind": kind, "center": [1., 2.], "radius": 10., "start": 0., "sweep": sweep});
        let sketch = json!({"sketch": {"closed": true, "points": [], "analytic": analytic}});
        cad_sketch_keypoints::geometry(sketch).unwrap()
    };
    let circle = arc("circle", 360.);
    let quadrants = circle["points"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["kind"] == "quadrant");
    assert_eq!(quadrants.count(), 4);
    let shapes = json!([{"targets": keep(arc("arc", 90.))}]);
    assert_eq!(
        caught(request(&shapes, [11.05, 2.02, 0.])).1.as_deref(),
        Some("vertex")
    );
    assert_eq!(
        caught(request(&shapes, [7.3, 9.1, 0.])).1.as_deref(),
        Some("midpoint")
    );
    let (point, kind) = caught(request(&shapes, [9.6, 6.95, 0.]));
    assert_eq!(kind.as_deref(), Some("edge"));
    assert!(((point[0] - 1.).hypot(point[1] - 2.) - 10.).abs() < 1e-9);
    assert_eq!(caught(request(&shapes, [-6.07, -5.07, 0.])).1, None);
}

#[test]
fn a_move_keeps_to_its_axis_line_or_height() {
    let none = json!([]);
    let mut along = request(&none, [4.4, 1., 2.]);
    along["anchor"] = json!([0., 1., 2.]);
    along["axis"] = json!(0);
    along["gridAxes"] = json!([0]);
    along["grid"] = json!(1.);
    assert_eq!(caught(along), ([4., 1., 2.], Some("grid".into())));

    let mut sloped = request(&none, [2.7, 3.6, 0.]);
    sloped["anchor"] = json!([0., 0., 0.]);
    sloped["line"] = json!([0.6, 0.8, 0.]);
    sloped["grid"] = json!(2.);
    let (point, kind) = caught(sloped);
    close(point, [2.4, 3.2, 0.]);
    assert_eq!(kind.as_deref(), Some("grid"));

    let mut level = request(&none, [1.1, 2.2, 3.3]);
    level["level"] = json!(true);
    level["points"] = json!([
        {"point": [1.3, 2.2, 0.], "kind": "vertex"}, {"point": [1.5, 2.2, 3.3], "kind": "origin"}
    ]);
    assert_eq!(caught(level), ([1.5, 2.2, 3.3], Some("origin".into())));
    assert!(snap(json!({"point": [0., 0., 0.], "view": [1., 2.]})).is_err());
}

#[test]
fn the_pointer_of_a_scene_finds_the_sketch_plane_its_targets_and_levels() {
    // A parallel view of a hundred millimetres across eight hundred pixels.
    let matrix = [
        0.02, 0., 0., 0., 0., 0.02, 0., 0., 0., 0., 0.001, 0.5, 0., 0., 0., 1.,
    ];
    let corner = json!({"points": [
        {"point": [10., 10., 5.], "kind": "vertex"}, {"point": [20., 10., 5.1], "kind": "vertex"}
    ]});
    let kept = keep(corner);
    let plane = json!({"origin": [2., 3., 5.], "u": [0., 1., 0.], "v": [-1., 0., 0.]});
    let at = |x: f64, y: f64| {
        sketch_pointer(json!({
            "matrix": matrix, "size": [800., 800.], "cursor": [x, y], "plane": plane, "radius": 10.,
            "shapes": [{"targets": kept}], "level": [[-20., -30., 5.]], "levelRadius": 8.
        }))
        .unwrap()
    };
    let place = |found: &Value| field::<[f64; 2]>(found, "point").unwrap();
    let near = |a: [f64; 2], b: [f64; 2]| {
        assert!(
            (a[0] - b[0]).abs().max((a[1] - b[1]).abs()) < 1e-9,
            "{a:?} is not {b:?}"
        );
    };
    // (30, 20) of the scene.
    let free = at(640., 240.);
    near(place(&free), [17., -28.]);
    assert_eq!(free["caught"], json!(false));
    // Next to the corner that lies in the plane, and next to the one above it.
    let hit = at(484., 317.);
    near(place(&hit), [7., -8.]);
    assert_eq!(hit["caught"], json!(true));
    assert_eq!(at(560., 320.)["caught"], json!(false));
    // Level with a point of another sketch.
    let level = at(243., 200.);
    near(place(&level), [22., 22.]);
    assert_eq!(
        level["guides"],
        json!([{"vertical": true, "position": 240.}])
    );
    targets(json!({"dispose": kept})).unwrap();
}
