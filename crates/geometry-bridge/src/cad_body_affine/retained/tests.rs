//! Exercise editor commands, not just history reconstruction.
use super::*;
use crate::dispatch;
use brep_core::{Model, transform::affine};
use bridge_cad::request;

const SHIFT: Matrix = [
    [1., 0., 0., 8.],
    [0., 1., 0., 2.],
    [0., 0., 1., -3.],
    [0., 0., 0., 1.],
];
const MIRROR: Matrix = [
    [-1., 0., 0., 10.],
    [0., 1., 0., 0.],
    [0., 0., 1., 0.],
    [0., 0., 0., 1.],
];

fn shift(b: Value) -> Result<Value> {
    let mut moved = dispatch(
        json!({"op":"cad_transform_bodies","bodies":[b],"delta":[8.,2.,-3.],"axis":[0.,0.,1.],"angle":0.,"scale":1.}),
    )?;
    Ok(moved[0].take())
}
fn mirror(b: Value) -> Value {
    let mut moved = dispatch(
        json!({"op":"cad_mirror_bodies","bodies":[b],"origin":[5.,0.,0.],"axis":[1.,0.,0.]}),
    )
    .unwrap();
    moved[0].take()
}
fn entry() -> Value {
    let cube = polygon_core::solid::primitives::cube([10., 8., 6.], false).unwrap();
    json!({"mesh":encode(cube).unwrap(),"group":"actuator","id":"body-67","name":"datum"})
}
fn model(v: &Value) -> Model {
    field(v, "model").unwrap()
}

#[test]
fn direct_redo_follows_both_placements_and_rejects_old_world_body() {
    let initial = request(json!({"op":"brep_direct_history","action":"create",
        "model":{"kind":"block","min":[0,0,0],"max":[10,8,6]}}))
    .unwrap();
    let edited=request(json!({"op":"brep_direct_history","action":"commit","document":initial["document"],
        "change":{"type":"append","id":"thickness","edit":{"kind":"offset","face":1,"scope":"strict","distanceMm":1.}}})).unwrap();
    let undo =
        request(json!({"op":"brep_direct_history","action":"undo","document":edited["document"]}))
            .unwrap();
    let mut b = entry();
    b["directJournal"] = undo["document"].clone();
    b["brep"] = undo["model"].clone();
    let mut moved = mirror(shift(b).unwrap());
    assert_eq!(moved["group"].as_str(), Some("actuator"));
    assert_eq!(
        field::<usize>(&moved["directJournal"], "cursor").unwrap(),
        0
    );
    let redone=request(json!({"op":"brep_direct_history","action":"redo","current":moved["brep"],"document":moved["directJournal"]})).unwrap();
    let expected = affine(&affine(&model(&edited), SHIFT).unwrap(), MIRROR).unwrap();
    assert_eq!(model(&redone), expected);
    let mesh: Mesh = field(&moved, "mesh").unwrap();
    assert_eq!(mesh.inspect().unwrap().signed_volume_mm3, 480.);
    moved["brep"] = undo["model"].clone();
    assert_eq!(shift(moved).unwrap_err().code, "BREP_DIRECT_HISTORY_STALE");
}
fn bore(radius: f64) -> Value {
    json!({"boreRadiusMm":radius,"cutHeightMm":10.,"ends":[{"kind":"sharp"},{"kind":"chamfer","widthMm":0.8,"depthMm":0.5}]})
}
#[test]
fn each_bore_revision_replays_in_the_composed_frame_and_keeps_its_dimensions() {
    let stock = json!({"kind":"tube","origin":[0,0,0],"axis":[0,0,1],"innerRadius":5,"outerRadius":12,"height":10});
    let first=request(json!({"op":"brep_feature_history","action":"create","kind":"bore","stock":stock,"plan":bore(6.)})).unwrap();
    let second=request(json!({"op":"brep_feature_history","action":"revise","document":first["document"],"plan":bore(7.)})).unwrap();
    let mut body = entry();
    body["featureHistory"] = second["document"].clone();
    body["brep"] = second["model"].clone();
    let mut moved = mirror(shift(body).unwrap());
    let undo=request(json!({"op":"brep_feature_history","action":"undo","current":moved["brep"],"document":moved["featureHistory"]})).unwrap();
    assert_eq!(undo["report"], first["report"]);
    assert_eq!(undo["reportFrame"].as_str(), Some("local"));
    let expected = affine(&affine(&model(&first), SHIFT).unwrap(), MIRROR).unwrap();
    // Composing the transforms before applying to a local point saves one rounding.
    let actual = model(&undo);
    for (a, b) in actual.vertices.iter().zip(&expected.vertices) {
        assert!(
            a.point
                .iter()
                .zip(b.point)
                .all(|(a, b)| (a - b).abs() < 1e-12)
        );
    }
    moved["featureHistory"] = undo["document"].clone();
    moved["brep"] = undo["model"].clone();
    moved["featureHistory"]["revisions"][1] = bore(15.);
    assert!(shift(moved.clone()).is_err());
    moved["featureHistory"]["revisions"][1] = bore(7.);
    moved["brep"] = first["model"].clone();
    assert_eq!(shift(moved).unwrap_err().code, "BREP_DIRECT_HISTORY_STALE");
}
#[test]
fn full_round_recreates_the_display_from_the_moved_rational_authority() {
    let source = brep_core::cuboid([0.; 3], [4., 8., 6.]).unwrap();
    let history =
        request(json!({"op":"brep_full_round","action":"create","source":source,"faces":[5,4,3]}))
            .unwrap();
    let mut b = entry();
    b["exactFullRound"] = json!({"history":history["document"],"segments":8});
    let b = shift(b).unwrap();
    assert!(b.get("brep").is_none());
    let mesh: Mesh = field(&b, "mesh").unwrap();
    assert!(mesh.inspect().unwrap().closed);
    let p: Vec<_> = mesh.positions.chunks_exact(3).collect();
    assert!(
        p.iter()
            .all(|p| p[0] >= 8. && p[0] <= 12. && p[2] >= -3. && p[2] <= 3.)
    );
    let recovered = request(
        json!({"op":"brep_full_round","action":"restore","history":b["exactFullRound"]["history"]}),
    )
    .unwrap();
    assert_eq!(
        recovered["selectedSourceFaceIds"],
        history["selectedSourceFaceIds"]
    );
    assert_ne!(recovered["document"], history["document"]);
}

#[test]
fn destructive_legacy_operations_cannot_publish_the_original_recipe_with_a_new_body() {
    let b = json!({"id":"base","exactFullRound":{"history":{}}});
    for op in [
        "cad_texture_body",
        "cad_thread_body",
        "cad_planar_edit",
        "cad_edge_edit",
        "cad_split_body",
        "cad_hole_body",
        "cad_draft_bodies",
        "cad_boolean_bodies",
    ] {
        let err = dispatch(json!({"op":op,"body":b,"bodies":[entry(),b]})).unwrap_err();
        assert!(err.message.contains("retained feature"), "{op} {err:?}");
    }
}
