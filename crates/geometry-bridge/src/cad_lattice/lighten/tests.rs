use super::*;
use crate::dispatch;
fn body(id: &str, exact: bool) -> Value {
    let mut mesh = polygon_core::solid::primitives::cube([16., 10., 20.], false).unwrap();
    for p in mesh.positions.chunks_exact_mut(3) {
        p[0] += 60.;
        p[1] += 2.;
        p[2] -= 17.;
    }
    let mut item = json!({"id":id,"name":"part","group":"body1","mesh":encode(mesh).unwrap()});
    if exact {
        item["brep"] = encode(brep_core::cuboid([60., 2., -17.], [76., 12., 3.]).unwrap()).unwrap();
    }
    item
}
fn options() -> Value {
    json!({"op":"cad_lightening","pattern":"grid","axis":"y","cell":9,"rib":1.2,"rim":1,
        "bottom":0,"top":0,"lineWidth":0.4,"perimeters":2,"seed":42,"jitter":0.4})
}
fn mesh_volume(b: &Value) -> f64 {
    let m: Mesh = field(b, "mesh").unwrap();
    let stats = m.inspect().unwrap();
    assert!(stats.closed);
    assert_eq!(stats.degenerate_triangles, 0);
    assert_eq!(stats.orientation_conflicts, 0);
    stats.signed_volume_mm3
}
#[test]
fn ordered_mixed_selection_applies_the_same_y_frame_and_replays_exact_stock() {
    let mut v = options();
    let base = body("retained", true);
    v["bodies"] = json!([base, body("polygon", false)]);
    let out = dispatch(v).unwrap();
    let parts = out.as_array().unwrap();
    assert_eq!(parts.len(), 2);
    assert_eq!(parts[0]["id"].as_str(), Some("retained"));
    assert_eq!(parts[1]["id"].as_str(), Some("polygon"));
    for b in parts {
        assert_eq!(b["group"].as_str(), Some("body1"));
        let actual = mesh_volume(b);
        assert!(
            (actual - (3200. - 4. * 7.8 * 5.8 * 10.)).abs() < 1e-5,
            "volume {actual}"
        );
    }
    assert!(parts[1].get("brep").is_none() && parts[1].get("directJournal").is_none());
    let b = &parts[0];
    let r=bridge_cad::request(json!({"op":"brep_direct_history","action":"undo","document":b["directJournal"],"current":b["brep"]})).unwrap();
    let m: brep_core::Model = field(&r, "model").unwrap();
    assert_eq!(m, field(&base, "brep").unwrap());
}
#[test]
fn stale_histories_duplicate_ids_or_spatial_edits_cannot_publish_partial_results() {
    let mut v = options();
    let a = body("a", true);
    let mut b = body("b", true);
    let other=bridge_cad::request(json!({"op":"brep_direct_history","action":"create","model":{"kind":"block","min":[0,0,0],"max":[10,10,10]}})).unwrap();
    b["directJournal"] = other["document"].clone();
    v["bodies"] = json!([a, b]);
    assert_eq!(
        dispatch(v.clone()).unwrap_err().code,
        "BREP_DIRECT_HISTORY_STALE"
    );
    for items in [json!([]), json!([a, a]), json!([b])] {
        v["bodies"] = items;
        assert!(dispatch(v.clone()).is_err());
    }
    for field in [
        "instance",
        "featureHistory",
        "exactFullRound",
        "livePattern",
    ] {
        let mut item = a.clone();
        item[field] = json!({});
        v["bodies"] = json!([item]);
        assert!(dispatch(v.clone()).is_err());
    }
    let mut v = options();
    v["bodies"] = json!([a]);
    v["pattern"] = json!("spatial");
    assert!(dispatch(v).is_err());
}
#[test]
fn one_authoritative_transaction_appends_to_a_placed_journal_and_seals_voids() {
    let mut v = options();
    let mut b = body("c", true);
    let s = bridge_cad::request(
        json!({"op":"brep_direct_history","action":"create","model":b["brep"]}),
    )
    .unwrap();
    let placed = bridge_cad::request(
        json!({"op":"brep_direct_history","action":"place","document":s["document"],
        "matrix":[[0,0,1,2],[1,0,0,3],[0,1,0,4],[0,0,0,1]]}),
    )
    .unwrap();
    b["brep"] = placed["model"].clone();
    b["directJournal"] = placed["document"].clone();
    v["bodies"] = json!([b]);
    v["top"] = json!(3.);
    v["bottom"] = json!(2.);
    let out = &dispatch(v).unwrap()[0];
    assert!((mesh_volume(out) - (3200. - 4. * 7.8 * 5.8 * 5.)).abs() < 1e-5);
    let replay=bridge_cad::request(json!({"op":"brep_direct_history","action":"replay","document":out["directJournal"],"current":out["brep"]})).unwrap();
    assert_eq!(replay["steps"].as_array().unwrap().len(), 1);
    assert_eq!(
        replay["steps"].as_array().unwrap()[0]["report"]["closedCavities"].as_f64(),
        Some(4.)
    );
    let m: brep_core::Model = field(&replay, "model").unwrap();
    assert_eq!(m.bodies[0].inner_shells.len(), 4);
    assert!(m.vertices.iter().all(|v| v.point[1] >= 63.));
}
