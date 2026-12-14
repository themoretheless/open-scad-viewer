use bridge_cad::{dispatch, request};
use bridge_codec::{Routed, Value, json};
use std::io::Write;
use std::process::{Command, Stdio};

fn flat() -> Value {
    json!({"degreeU":1,"degreeV":1,"knotsU":[0,0,1,1],"knotsV":[0,0,1,1],
        "controlPoints":[[[0,0,0.25],[0,1,0.25]],[[1,0,0.25],[1,1,0.25]]],
        "weights":[[1,1],[1,1]]})
}

fn invoke(bytes: &[u8]) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_osv-cad-kernel"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(bytes).unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success(), "{:?}", result.stderr);
    let text = std::str::from_utf8(&result.stdout).unwrap();
    assert_eq!(text.lines().count(), 1);
    value_codec::from_str_strict(text).unwrap()
}

#[test]
fn native_protocol_returns_one_typed_envelope_even_for_invalid_input() {
    for text in [
        b"".as_slice(),
        b"{",
        b"[]",
        b"{\"op\":1}",
        b"{}{}",
        b"\xff\xff",
        b"{\"op\":\"brep_make_box\",\"op\":\"brep_make_box\"}",
    ] {
        let reply = invoke(text);
        assert_eq!(reply["ok"], json!(false));
        assert_eq!(reply["error"]["code"], json!("GEOMETRY_INVALID_INPUT"));
    }
    let reply = invoke(&vec![b' '; 4 * 1024 * 1024 + 1]);
    assert_eq!(reply["ok"], json!(false));
    assert!(
        reply["error"]["message"]
            .as_str()
            .unwrap()
            .contains("4 MiB")
    );
    let reply = invoke(
        json!({"op":"nurbs_affine_chart","surface":flat(),"points":[[0.25,0.75,3],[1.25,0,0.25]]})
            .to_string()
            .as_bytes(),
    );
    assert_eq!(reply["ok"], json!(true));
    let p = &reply["value"]["projections"];
    assert_eq!(p[0]["inside"], json!(true));
    assert_eq!(p[0]["onPlane"], json!(false));
    assert_eq!(p[0]["uv"], json!([0.25, 0.75]));
    assert_eq!(p[1]["inside"], json!(false));
    assert_eq!(p[1]["onPlane"], json!(true));
}

#[test]
fn incomplete_parameters_are_refused_and_unowned_requests_can_be_routed_onward() {
    let unowned = json!({"op":"cad_sketch_measure","coordinates":[1,2]});
    let Routed::Unhandled(original) = dispatch(unowned.clone()) else {
        panic!()
    };
    assert_eq!(original, unowned);
    for bad in [
        unowned,
        json!({"op":"brep_intersect_fake"}),
        json!({"op":"nurbs_extend_surface","surface":flat(),"end":"stop","axis":"u","continuity":"c2"}),
        json!({"op":"nurbs_extend_surface","surface":flat(),"end":"stop","axis":"u","continuity":"c2","targetParameter":2,"lengthMm":1}),
        json!({"op":"nurbs_extend_curve","curve":{},"end":"start","targetParameter":-1,"continuity":"g1"}),
        json!({"op":"nurbs_affine_chart","surface":flat(),"points":vec![[0.;3];1025]}),
        json!({"op":"brep_sheet_boolean","operation":"sheetUnion","first":{},"second":{}}),
        json!({"op":"brep_repair_surface_seams","model":{}}),
        json!({"op":"brep_validate_continuous","model":{}}),
        json!({"op":"brep_make_uv_sheet","surface":flat(),"regions":[],"reversed":false,"toleranceMm":1e-7}),
    ] {
        assert!(request(bad.clone()).is_err(), "{bad}");
    }
}

#[test]
fn box_sheet_trim_and_continuous_mass_properties_use_one_wire_model() {
    let first = request(json!({"op":"brep_make_box","min":[0,0,0],"max":[1,1,1]})).unwrap();
    let sheet = request(json!({"op":"brep_make_uv_sheet","surface":flat(),
        "regions":[{"outer":[[0,0],[1,0],[1,1],[0,1]],"holes":[]}],
        "reversed":false,"toleranceMm":1e-7}))
    .unwrap();
    let cut = request(json!({"op":"brep_sheet_boolean","first":first["model"],
        "second":sheet["model"],"operation":"trimSolidBySheet"}))
    .unwrap();
    let report = request(json!({"op":"brep_validate_continuous","model":cut["model"],
        "maxCells":100000,"tolerance":1e-9,"massProperties":true}))
    .unwrap();
    let mass = &report["massProperties"];
    assert!((mass["signedVolumeMm3"].as_f64().unwrap() - 0.25).abs() < 1e-12);
    assert!((mass["centroid"][2].as_f64().unwrap() - 0.125).abs() < 1e-12);
    assert!(
        cut["model"]["bodies"]
            .as_array()
            .is_some_and(|a| a.len() == 1)
    );
}

#[test]
fn query_enclosures_and_multiplicities_survive_the_transport() {
    let c = json!({"degree":2,"knots":[0,0,0,1,1,1],"controlPoints":[[0,0,1],[1,0,-2],[2,0,4]],"weights":[1,1,1]});
    let result = request(
        json!({"op":"brep_intersect_curve_plane","curve":c,"plane":{"normal":[0,0,1],"offset":0}}),
    )
    .unwrap();
    assert_eq!(result["permitsTopologyChange"], json!(false));
    let event = &result["components"][0]["curve"];
    assert_eq!(event["multiplicity"], json!(2));
    assert!(event["parameterInterval"][0].as_f64().unwrap() <= 1. / 3.);
    assert!(event["parameterInterval"][1].as_f64().unwrap() >= 1. / 3.);
    let s = json!({"degreeU":1,"degreeV":1,"knotsU":[0,0,1,1],"knotsV":[0,0,1,1],
        "controlPoints":[[[0,0,0],[0,1,0]],[[1,0,0],[1,1,1]]],"weights":[[1,1],[1,1]]});
    let line = json!({"degree":1,"knots":[0,0,1,1],"controlPoints":[[0.25,0.5,-1],[0.25,0.5,1]],"weights":[1,1]});
    let r = request(json!({"op":"brep_intersect_curve_surface","curve":line,"surface":s})).unwrap();
    let hit = &r["components"][0];
    assert_eq!(hit["proof"], json!("original_interval_krawczyk"));
    assert_eq!(hit["crossingSign"], json!(1));
    assert_eq!(hit["uvBox"].as_array().unwrap().len(), 4);
    assert_eq!(hit["positionBounds"].as_array().unwrap().len(), 3);
    assert_eq!(r["permitsTopologyChange"], json!(false));
}

#[test]
fn graph_documents_replay_the_complete_operation_and_reject_forged_results() {
    let column = |z: f64, floor: f64| {
        json!({
            "roof":{"degreeU":1,"degreeV":1,"knotsU":[0,0,1,1],"knotsV":[0,0,1,1],
            "controlPoints":[[[0,0,z],[0,1,z]],[[1,0,z],[1,1,z+0.25]]],"weights":[[1,1],[1,1]]},
            "floorMm":floor,"toleranceMm":1e-7
        })
    };
    let capture = json!({"op":"brep_graph_snapshot","action":"capture",
        "first":column(2.,0.),"second":column(3.,1.),"operation":"xor"});
    let r = request(capture).unwrap();
    let restore =
        |s: &Value| request(json!({"op":"brep_graph_snapshot","action":"restore","snapshot":s}));
    let s = &r["snapshot"];
    assert_eq!(s["model"]["bodies"].as_array().unwrap().len(), 2);
    assert_eq!(restore(s).unwrap(), r);
    let mut forged = s.clone();
    forged["model"]["topologyIds"]["faces"][0] = json!("f:00000000000000000000000000000000");
    assert!(restore(&forged).is_err());
    let mut forged = s.clone();
    forged["operation"] = json!("difference");
    assert!(restore(&forged).is_err());
    let mut forged = s.clone();
    forged["model"]["vertices"][0]["point"][0] = json!(999.);
    assert!(restore(&forged).is_err());
    for (k, v) in [("format", json!("not-graph")), ("bypass", json!(true))] {
        let mut forged = s.clone();
        forged[k] = v;
        assert!(restore(&forged).is_err());
    }
}

#[test]
fn full_round_exchange_replays_all_edits_and_preserves_the_rational_authority() {
    let source = request(json!({"op":"brep_make_box","min":[0,0,0],"max":[4,8,6]})).unwrap();
    let root = request(
        json!({"op":"brep_full_round","action":"create","source":source["model"],"faces":[5,4,3]}),
    )
    .unwrap();
    let ids = &source["model"]["topologyIds"]["faces"];
    let edit = request(
        json!({"op":"brep_full_round","action":"reselect","history":root["document"],
        "faceIds":[ids[3],ids[2],ids[5]]}),
    )
    .unwrap();
    let history = &edit["document"];
    let copy = history.clone();
    let exchange = |h: &Value, n: usize| {
        request(json!({"op":"brep_full_round","action":"exchange","history":h,"maxCells":n}))
    };
    let out = exchange(history, 100_000).unwrap();
    assert_eq!(out["cursor"], json!(1));
    assert_eq!(out["permitsTopologyChange"], json!(false));
    assert_eq!(out["sourceRepresentation"], json!("rational-brep"));
    assert_eq!(out["representation"], json!("binary64-brep"));
    let model: brep_core::Model = bridge_codec::field(&out, "model").unwrap();
    model.validate_continuous(100_000).unwrap();
    assert!(out["supportErrorUpperMm"].as_f64().unwrap() <= model.tolerance_mm / 4.);
    assert_eq!(model.bodies.len(), 1);
    assert_eq!(history, &copy);
    assert!(exchange(history, 0).is_err());
    assert!(exchange(history, 1_000_001).is_err());
    let mut forged = copy;
    forged["revisions"][0]["artifact"]["faces"] = json!([1, 1, 1]);
    assert!(exchange(&forged, 100_000).is_err());
}
