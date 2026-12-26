use brep_core::{Model, analysis::mass_properties};
use nurbs_core::curve::Curve;
use value_codec::{Value, json};

fn call(v: Value) -> Value {
    let label = (
        v["action"].clone(),
        v["change"]["type"].clone(),
        v["edit"]["kind"].clone(),
    );
    bridge_cad::request(v).unwrap_or_else(|e| panic!("{label:?} {e:?}"))
}
fn op(m: &Model, v: Value) -> Value {
    call(json!({"op":"brep_direct_edit","model":m,"edit":v}))
}
fn submit(s: &Value, change: Value) -> Value {
    json!({"op":"brep_direct_history","action":"commit","document":s["document"],"current":s["model"],"change":change})
}
fn commit(s: &Value, change: Value) -> Value {
    call(submit(s, change))
}
fn action(s: &Value, k: &str) -> Value {
    json!({"op":"brep_direct_history","action":k,"document":s["document"],"current":s["model"]})
}
fn model(s: &Value) -> Model {
    value_codec::from_value(s["model"].clone()).unwrap()
}
fn vol(s: &Value, expected: f64) {
    let actual = mass_properties(&model(s), 1e-6, 1000000)
        .unwrap()
        .signed_volume_mm3;
    assert!(
        (actual - expected).abs() <= 1e-6 * expected.abs(),
        "{actual} vs {expected}"
    );
}
fn torus() -> Value {
    call(
        json!({"op":"brep_direct_history","action":"create","model":{"kind":"torus","major":7.,"minor":2.,"center":[3.,4.,-1.],"axis":[0.,0.6,0.8]}}),
    )
}
fn push(id: &str, edit: Value) -> Value {
    json!({"type":"append","edit":edit,"id":id})
}
fn journal() -> Value {
    let s = torus();
    let a = commit(
        &s,
        push(
            "size",
            json!({"kind":"offset","scope":"carrier","face":4,"distanceMm":0.5}),
        ),
    );
    assert!(a["steps"][0]["edit"]["face"].is_string());
    let b = commit(
        &a,
        push(
            "shift",
            json!({"kind":"move","scope":"carrier","face":8,"vectorMm":[2.,-4.,1.]}),
        ),
    );
    let c = commit(
        &b,
        json!({"type":"append","id":"radius","dependsOn":["size"],
        "edit":{"kind":"replace","face":3,"target":{"kind":"torus","majorMm":8.,"minorMm":1.5}}}),
    );
    vol(&c, 2. * std::f64::consts::PI.powi(2) * 8. * 2.25);
    c
}
#[test]
fn explicit_and_inferred_dependencies_govern_transactional_reorder_and_replay() {
    let s = journal();
    assert_eq!(s["steps"][0]["allowed"], json!([0, 1]));
    let bad = submit(&s, json!({"type":"reorder","id":"size","index":2}));
    assert_eq!(
        bridge_cad::request(bad).unwrap_err().code,
        "BREP_FEATURE_REORDER_CONFLICT"
    );
    let r = commit(&s, json!({"type":"reorder","id":"shift","index":0}));
    assert_eq!(r["steps"][0]["id"], json!("shift"));
    let off = commit(&r, json!({"type":"suppress","id":"size","suppressed":true}));
    assert_eq!(off["steps"][2]["dangling"], json!(true));
    assert!(off["steps"][2]["report"].is_null());
    vol(&off, 2. * std::f64::consts::PI.powi(2) * 7. * 4.);
    let undo = call(action(&off, "undo"));
    assert_eq!(undo["model"], r["model"]);
    let back = call(action(&undo, "undo"));
    assert_eq!(back["steps"], s["steps"]);
    let redo = call(action(&undo, "redo"));
    assert_eq!(redo, off);
    let replay: Value =
        value_codec::from_str(&value_codec::to_string(&action(&redo, "replay")).unwrap()).unwrap();
    let copy = call(replay);
    assert_eq!(copy["resultHash"], redo["resultHash"]);
    let mut edit = undo["steps"][1]["edit"].clone();
    edit["distanceMm"] = json!(-0.25);
    let branch = commit(&undo, json!({"type":"revise","id":"size","edit":edit}));
    assert!(bridge_cad::request(action(&branch, "redo")).is_err());
    let blocked = submit(&branch, json!({"type":"remove","id":"size"}));
    assert!(bridge_cad::request(blocked).is_err());
    let simpler = commit(&branch, json!({"type":"remove","id":"radius"}));
    vol(
        &simpler,
        2. * std::f64::consts::PI.powi(2) * 7. * 1.75 * 1.75,
    );
}
#[test]
fn replay_rejects_stale_stock_parameters_future_events_and_current_geometry() {
    let s = call(action(&journal(), "undo"));
    for i in 0..7 {
        let mut x = action(&s, "replay");
        match i {
            0 => x["document"]["source"]["major"] = json!(7.1),
            1 => x["document"]["events"][0]["change"]["edit"]["distanceMm"] = json!(0.6),
            2 => x["document"]["events"][2]["resultHash"] = json!("a".repeat(64)),
            3 => x["current"]["vertices"][0]["point"][1] = json!(999),
            4 => x["document"]["cursor"] = json!(50),
            5 => x["document"]["events"][1]["digest"] = json!("b".repeat(64)),
            _ => x["document"]["root"] = json!("none"),
        }
        assert!(bridge_cad::request(x).is_err(), "payload {i}");
    }
    let q = submit(
        &s,
        push(
            "bad",
            json!({"kind":"offset","face":99,"scope":"carrier","distanceMm":0.4}),
        ),
    );
    assert!(bridge_cad::request(q).is_err());
    assert_eq!(call(action(&s, "replay"))["model"], s["model"]);
}
fn circle(x: f64, r: f64) -> Vec<Curve> {
    let xy = [[1., 0.], [0., -1.], [-1., 0.], [0., 1.]];
    (0..4)
        .map(|i| {
            let a = xy[i];
            let b = xy[(i + 1) % 4];
            Curve {
                degree: 2,
                knots: vec![0., 0., 0., 1., 1., 1.],
                weights: vec![1., std::f64::consts::FRAC_1_SQRT_2, 1.],
                periodic: false,
                control_points: [a, [a[0] + b[0], a[1] + b[1]], b]
                    .into_iter()
                    .map(|p| vec![x + p[0] * r, 5. + p[1] * r])
                    .collect(),
            }
        })
        .collect()
}
fn stock() -> Model {
    let p = [[0., 0.], [20., 0.], [20., 10.], [0., 10.]];
    let outline = (0..4)
        .map(|i| Curve::from_polyline(vec![p[i].to_vec(), p[(i + 1) % 4].to_vec()]).unwrap())
        .collect();
    brep_core::prism::extrude(&[outline, circle(4., 1.), circle(13., 2.)], 0., 3.).unwrap()
}
#[test]
fn selective_removal_and_dry_run_distinguish_two_holes() {
    let m = stock();
    let found = op(&m, json!({"kind":"recognize"}));
    let holes = found["report"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["kind"].as_str() == Some("hole"))
        .collect::<Vec<_>>();
    assert_eq!(holes.len(), 2, "{:?}", found["report"]);
    let hole = holes
        .iter()
        .find(|v| v["size"]["diameterMm"].as_f64().unwrap() < 3.)
        .unwrap();
    let remove = json!({"kind":"remove","feature":"hole","faceIds":hole["faceIds"]});
    let x = op(&m, remove.clone());
    vol(&x, 600. - 12. * std::f64::consts::PI);
    let changed = model(&x);
    let rejected =
        bridge_cad::request(json!({"op":"brep_direct_edit","model":changed,"edit":remove}));
    assert!(rejected.is_err());
    let mut edit =
        json!({"kind":"defeature","fillets":false,"holes":true,"pockets":false,"dryRun":true});
    let dry = op(&m, edit.clone());
    assert_eq!(model(&dry), m);
    assert_eq!(
        dry["report"]["removedFeatures"].as_array().unwrap().len(),
        2
    );
    edit["dryRun"] = json!(false);
    let done = op(&m, edit);
    vol(&done, 600.);
    assert_eq!(
        done["report"]["removedFeatures"],
        dry["report"]["removedFeatures"]
    );
}
#[test]
fn planar_shards_and_a_fillet_are_discovered_and_closed_by_their_native_routes() {
    let m = brep_core::cuboid([0.; 3], [40., 30., 20.]).unwrap();
    let tool = brep_core::cuboid([2., 2., 2.], [38., 28., 22.]).unwrap();
    let pocket = brep_core::boolean(&m, &tool, "difference").unwrap();
    let edge = m
        .edges
        .iter()
        .position(|e| {
            let [a, b] = e.vertices.map(|v| m.vertices[v].point);
            a[2] != b[2]
        })
        .unwrap();
    let first = call(json!({"op":"brep_direct_history","action":"create","model":m}));
    let fillet = commit(
        &first,
        push("round", json!({"kind":"fillet","edge":edge,"radiusMm":1.})),
    );
    for (part, kind) in [(&pocket, "pocket"), (&model(&fillet), "fillet")] {
        let f = op(part, json!({"kind":"recognize"}));
        let found = f["report"]["features"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["kind"].as_str() == Some(kind))
            .unwrap();
        let action = json!({"kind":"remove","feature":kind,"faceIds":found["faceIds"]});
        let out = op(part, action.clone());
        vol(&out, 24000.);
        if kind == "fillet" {
            let restored = commit(&fillet, push("simplify", action));
            assert_eq!(restored["steps"][1]["dependsOn"], json!(["round"]));
            vol(&restored, 24000.);
            assert!(
                bridge_cad::request(submit(
                    &restored,
                    json!({"type":"reorder","id":"simplify","index":0})
                ))
                .is_err()
            );
        }
    }
}
#[test]
fn refuses_unknown_stock_options_repeated_dependencies_and_distinguishes_stale_sources() {
    let s = torus();
    let mut x = s["document"]["source"].clone();
    x["fallback"] = json!(true);
    assert!(
        bridge_cad::request(json!({"op":"brep_direct_history","action":"create","model":x}))
            .is_err()
    );
    let edit = json!({"kind":"offset","scope":"carrier","face":4,"distanceMm":0.5});
    let a = commit(&s, push("size", edit.clone()));
    assert!(
        bridge_cad::request(submit(
            &a,
            json!({"type":"append","id":"copy","edit":edit,"dependsOn":["size","size"]})
        ))
        .is_err()
    );
    let mut q = action(&a, "undo");
    q["current"] = s["model"].clone();
    assert_eq!(
        bridge_cad::request(q).unwrap_err().code,
        "BREP_DIRECT_HISTORY_STALE"
    );
    let mut q = action(&a, "replay");
    q["document"]["events"][0]["change"]["id"] = json!("changed");
    assert_eq!(
        bridge_cad::request(q).unwrap_err().code,
        "BREP_DIRECT_HISTORY_INVALID"
    );
}
#[test]
fn split_vertices_drive_a_face_cut_and_suppression_tracks_new_topology() {
    let initial = call(
        json!({"op":"brep_direct_history","action":"create","model":{"kind":"block","min":[0.,0.,0.],"max":[8.,9.,10.]}}),
    );
    let m = model(&initial);
    let f = 0;
    let ring = &m.loops[m.faces[f].outer].coedges;
    let edge = ring[0].edge;
    let opposite = ring[2].edge;
    let a = commit(
        &initial,
        push(
            "a",
            json!({"kind":"split-edge","edge":edge,"parameter":0.375}),
        ),
    );
    let b = commit(
        &a,
        push(
            "b",
            json!({"kind":"split-edge","edge":opposite,"parameter":0.625}),
        ),
    );
    let positions = [m.vertices.len(), m.vertices.len() + 1];
    let divided = commit(
        &b,
        push(
            "cut",
            json!({"kind":"split-face","face":f,"vertices":positions}),
        ),
    );
    assert_eq!(divided["steps"][2]["dependsOn"], json!(["a", "b"]));
    assert_eq!(
        divided["steps"][2]["edit"]["vertices"][0],
        a["steps"][0]["report"]["vertexId"]
    );
    assert_eq!(
        divided["steps"][2]["edit"]["vertices"][1],
        b["steps"][1]["report"]["vertexId"]
    );
    assert_eq!(model(&divided).faces.len(), 7);
    vol(&divided, 720.);
    let merged = commit(
        &divided,
        push(
            "join",
            json!({"kind":"join-faces","edge":divided["steps"][2]["report"]["edgeId"]}),
        ),
    );
    assert_eq!(merged["steps"][3]["dependsOn"], json!(["cut"]));
    let whole = commit(
        &merged,
        push(
            "erase",
            json!({"kind":"join-edges","edge":m.edges.len(),"vertex":positions[0]}),
        ),
    );
    assert_eq!(whole["steps"][4]["dependsOn"], json!(["a"]));
    assert_eq!(model(&whole).edges.len(), m.edges.len() + 1);
    assert_eq!(call(action(&whole, "replay"))["model"], whole["model"]);
    let skipped = commit(
        &whole,
        json!({"type":"suppress","id":"a","suppressed":true}),
    );
    assert_eq!(model(&skipped).faces.len(), 6);
    assert_eq!(model(&skipped).edges.len(), m.edges.len() + 1);
    assert!(skipped["steps"][2]["report"].is_null());
    assert!(skipped["steps"][3]["report"].is_null());
    assert!(skipped["steps"][4]["report"].is_null());
    assert_eq!(call(action(&skipped, "undo"))["model"], whole["model"]);
    vol(&whole, 720.);
}

fn placement(s: &Value, m: [[f64; 4]; 4]) -> Value {
    let mut v = action(s, "place");
    v["matrix"] = json!(m);
    v
}

#[test]
fn place_preserves_every_cursor_and_binds_world_geometry_to_local_edits() {
    let root = call(json!({"op":"brep_direct_history","action":"create",
        "model":{"kind":"block","min":[0,0,0],"max":[10,8,6]}}));
    let step = commit(
        &root,
        push(
            "raise",
            json!({"kind":"offset","face":1,"scope":"strict","distanceMm":1.}),
        ),
    );
    let side = commit(
        &step,
        push("round", json!({"kind":"fillet","edge":0,"radiusMm":1.})),
    );
    let undone = call(action(&side, "undo"));
    let rotate = [
        [0., 0., 1., 2.],
        [1., 0., 0., 3.],
        [0., 1., 0., 4.],
        [0., 0., 0., 1.],
    ];
    let placed = call(placement(&undone, rotate));
    assert_eq!(placed["document"]["cursor"], 1);
    assert_eq!(placed["document"]["events"].as_array().unwrap().len(), 2);
    assert_eq!(
        placed["document"]["source"]["stock"],
        root["document"]["source"]
    );
    assert_eq!(
        model(&placed),
        brep_core::transform::affine(&model(&step), rotate).unwrap()
    );
    assert_eq!(
        model(&call(action(&placed, "redo"))),
        brep_core::transform::affine(&model(&side), rotate).unwrap()
    );
    assert_eq!(
        model(&call(action(&placed, "undo"))),
        brep_core::transform::affine(&model(&root), rotate).unwrap()
    );
    let frame2 = [
        [1., 0., 0., -2.],
        [0., 1., 0., -3.],
        [0., 0., 1., 2.],
        [0., 0., 0., 1.],
    ];
    let again = call(placement(&placed, frame2));
    assert_eq!(
        again["document"]["source"]["stock"],
        root["document"]["source"]
    );
    assert_eq!(
        model(&again),
        brep_core::transform::affine(&model(&placed), frame2).unwrap()
    );
    let e = &placed["steps"][0]["edit"];
    let resized = commit(
        &placed,
        json!({"type":"revise","id":"raise","edit":{
        "kind":"offset","face":e["face"],"scope":"strict","distanceMm":2.}}),
    );
    let local = commit(
        &root,
        push(
            "raise",
            json!({"kind":"offset","face":1,"scope":"strict","distanceMm":2.}),
        ),
    );
    assert_eq!(
        model(&resized),
        brep_core::transform::affine(&model(&local), rotate).unwrap()
    );
    assert!(bridge_cad::request(action(&resized, "redo")).is_err());
    let mut wrong = action(&placed, "replay");
    wrong["document"]["source"]["matrix"][1][3] = json!(5.);
    assert!(bridge_cad::request(wrong).is_err());
    let mut stale = placement(&placed, frame2);
    stale["current"] = step["model"].clone();
    assert!(bridge_cad::request(stale).is_err());
    let mut collapsed = frame2;
    collapsed[0][0] = 0.;
    assert!(bridge_cad::request(placement(&placed, collapsed)).is_err());
}

#[test]
fn flank_history_rejects_stale_recipes_and_recovers_the_actual_body() {
    let spec = json!({"kind":"gear","module":1.5,"teeth":6,"height":4.,"helixAngle":-12.,"herringbone":true});
    let base = call(json!({"op":"brep_direct_history","action":"create","model":spec}));
    let mut edit = json!({"kind":"tooth","gear":spec,"sector":5,"flank":1,"pole":2,
        "offsetMm":[0.001,-0.0005],"preserveTangents":true});
    let first = commit(&base, push("flank", edit.clone()));
    let report = &first["steps"][0]["report"];
    assert_eq!(report["capability"], json!("gear-flank-control"));
    assert_eq!(report["closed"], json!(true));
    assert_eq!(report["nominalInvoluteCertified"], json!(false));
    assert_eq!(report["tangentControlsPreserved"], json!(true));
    let body = model(&first);
    assert_eq!(body.1, model(&base).1);
    let e = body
        .1
        .edges
        .iter()
        .position(|id| json!(id.to_string()) == report["bottomEdgeId"])
        .unwrap();
    assert_eq!(
        report["controlAfterMm"],
        json!(&body.edges[e].curve.control_points[2][..2])
    );
    assert_ne!(first["resultHash"], base["resultHash"]);
    let off = commit(
        &first,
        json!({"type":"suppress","id":"flank","suppressed":true}),
    );
    assert_eq!(off["resultHash"], base["resultHash"]);
    assert_eq!(
        call(action(&off, "undo"))["resultHash"],
        first["resultHash"]
    );
    let revise = |v: &Value| submit(&first, json!({"type":"revise","id":"flank","edit":v}));
    edit["offsetMm"] = json!([0., 0.002]);
    let branch = call(revise(&edit));
    assert_ne!(branch["resultHash"], first["resultHash"]);
    for (key, val) in [
        ("kind", json!("block")),
        ("teeth", json!(7)),
        ("height", json!(3.)),
        ("unknown", json!(false)),
    ] {
        let mut bad = edit.clone();
        bad["gear"][key] = val;
        assert!(bridge_cad::request(revise(&bad)).is_err());
    }
    let mut stale = action(&first, "replay");
    stale["current"] = branch["model"].clone();
    assert!(bridge_cad::request(stale).is_err());
}

/// A countersunk through hole in the middle of the top of a 40 x 30 x 20 block.
fn drilled(face: usize) -> Value {
    json!({"kind":"hole","face":face,"centerMm":[20,15,20],"diameterMm":8,"through":true,"depthMm":12,
        "head":"countersink","headDiameterMm":14,"headDepthMm":3,"headAngleDeg":90,"pointAngleDeg":118})
}

#[test]
fn a_hole_is_drilled_again_when_its_body_or_its_sizes_change() {
    use std::f64::consts::PI;
    let start = call(json!({"op":"brep_direct_history","action":"create",
        "model":{"kind":"block","min":[0,0,0],"max":[40,30,20]}}));
    let top = model(&start).faces.iter().position(|f| f.surface.control_points.iter().flatten().all(|p| p[2] == 20.)).unwrap();
    let mut lift = json!({"kind":"move","face":top,"vectorMm":[0,0,5],"scope":"plane"});
    let one = commit(&start, push("lift", lift.clone()));
    lift["face"] = one["steps"][0]["edit"]["face"].clone();
    let raised = model(&one);
    let top = raised.faces.iter().position(|f| f.surface.control_points.iter().flatten().all(|p| p[2] == 25.)).unwrap();
    let mut hole = drilled(top);
    let two = commit(&one, push("bore", hole.clone()));
    // The countersink is 3 mm high and removes 31 pi per millimetre.
    vol(&two, 1200. * 25. - PI * (31. * 3. + 16. * 22.));
    // A thicker block: the same hole goes through all of it.
    lift["vectorMm"] = json!([0, 0, 10]);
    let three = commit(&two, json!({"type":"revise","id":"lift","edit":lift}));
    vol(&three, 1200. * 30. - PI * (31. * 3. + 16. * 27.));
    hole = three["steps"][1]["edit"].clone();
    for (key, value) in [("through", json!(false)), ("head", json!("none")), ("pointAngleDeg", json!(90))] {
        hole[key] = value;
    }
    let four = commit(&three, json!({"type":"revise","id":"bore","edit":hole}));
    vol(&four, 1200. * 30. - PI * (16. * 12. + 16. * 4. / 3.));
    assert_eq!(four["steps"][1]["report"]["through"], json!(false));
    vol(&commit(&four, json!({"type":"suppress","id":"bore","suppressed":true})), 1200. * 30.);
    for (key, value) in [("diameterMm", json!(0)), ("pointAngleDeg", json!(5)), ("head", json!("slot")), ("diameterMm", json!(60))] {
        let mut bad = hole.clone();
        bad[key] = value;
        assert!(bridge_cad::request(submit(&four, json!({"type":"revise","id":"bore","edit":bad}))).is_err(), "{key}");
    }
}

#[test]
fn a_thread_follows_its_hole_as_a_designation_or_as_modeled_walls() {
    use std::f64::consts::PI;
    let start = call(json!({"op":"brep_direct_history","action":"create",
        "model":{"kind":"block","min":[0,0,0],"max":[30,20,10]}}));
    let at_height = |body: &Value, z: f64| {
        model(body).faces.iter().position(|f| f.surface.control_points.iter().flatten().all(|p| p[2] == z)).unwrap()
    };
    let mut lift = json!({"kind":"move","face":at_height(&start, 10.),"vectorMm":[0,0,2],"scope":"plane"});
    let one = commit(&start, push("lift", lift.clone()));
    lift["face"] = one["steps"][0]["edit"]["face"].clone();
    let mut hole = drilled(at_height(&one, 12.));
    for (key, value) in [
        ("centerMm", json!([15, 10, 12])),
        ("diameterMm", json!(6.8)),
        ("head", json!("none")),
        ("thread", json!({"form":"designation","diameterMm":8,"pitchMm":1.25,"left":false,"depthMm":10})),
    ] {
        hole[key] = value;
    }
    let two = commit(&one, push("tap", hole.clone()));
    vol(&two, 600. * 12. - PI * 3.4 * 3.4 * 12.);
    let thread = &two["steps"][1]["report"]["thread"];
    assert_eq!((thread["designation"].clone(), thread["turns"].clone()), (json!("M8\u{d7}1.25"), json!(8.)));
    let axis = |body: &Value| {
        let t = &body["steps"][1]["report"]["thread"];
        let point = |key: &str| bridge_codec::field::<Vec<f64>>(t, key).unwrap();
        (point("originMm"), point("direction"), point("spanMm"), t["present"] == true)
    };
    assert_eq!(axis(&two), (vec![15., 10., 12.], vec![0., 0., -1.], vec![0., 10.], true));
    // The walls of the drilled cylinder carry the thread, the flat floor and the faces of the block do not.
    let walls: Vec<usize> = field_list(&two["steps"][1]["report"]["thread"]);
    let bored = model(&two);
    assert!(!walls.is_empty() && walls.iter().all(|&i| bored.faces[i].surface.degree_u.max(bored.faces[i].surface.degree_v) > 1));
    // The axis moves with the body, and a scaled body has no thread of that size.
    let placed = |matrix: Value| {
        call(json!({"op":"brep_direct_history","action":"place","document":two["document"],"matrix":matrix}))
    };
    let turned = placed(json!([[0, -1, 0, 100], [1, 0, 0, 0], [0, 0, 1, -2], [0, 0, 0, 1]]));
    assert_eq!(axis(&turned), (vec![90., 15., 10.], vec![0., 0., -1.], vec![0., 10.], true));
    assert!(!axis(&placed(json!([[2, 0, 0, 0], [0, 2, 0, 0], [0, 0, 2, 0], [0, 0, 0, 1]]))).3);
    assert!(!axis(&placed(json!([[-1, 0, 0, 0], [0, 1, 0, 0], [0, 0, 1, 0], [0, 0, 0, 1]]))).3);
    // A thread starts where the cone is as wide as the thread, or on the floor of the counterbore.
    for (head, start) in [("countersink", 2. * 4. / 5.2), ("counterbore", 2.)] {
        let mut sunk = hole.clone();
        for (key, value) in [("head", json!(head)), ("headDiameterMm", json!(12)), ("headAngleDeg", json!(2. * (2.6_f64 / 2.).atan().to_degrees())), ("headDepthMm", json!(2))] {
            sunk[key] = value;
        }
        let span = axis(&commit(&one, push("tap", sunk))).2;
        assert!((span[0] - start).abs() < 1e-9 && span[1] == 10., "{head}: {span:?}");
    }
    assert!((field(thread, "minRemainingMm") - 2.).abs() < 1e-9, "{thread:?}");

    // A thinner body no longer holds 10 mm of thread, so the change of the base is refused as a whole.
    lift["vectorMm"] = json!([0, 0, -1]);
    assert!(bridge_cad::request(submit(&two, json!({"type":"revise","id":"lift","edit":lift.clone()}))).is_err());
    hole = two["steps"][1]["edit"].clone();
    for (key, value) in [("depthMm", json!(9)), ("diameterMm", json!(6)), ("diameterMm", json!(8)), ("through", json!(false))] {
        let mut bad = hole.clone();
        bad[key] = value;
        if key == "through" {
            bad["depthMm"] = json!(8);
        }
        let accepted = bridge_cad::request(submit(&two, json!({"type":"revise","id":"tap","edit":bad}))).is_ok();
        assert_eq!(accepted, key == "depthMm", "{key}");
    }

    // The same step with modeled walls, then a thicker base below it.
    hole["thread"] = json!({"form":"modeled","diameterMm":8,"pitchMm":1.25,"left":true,"depthMm":null});
    let three = commit(&two, json!({"type":"revise","id":"tap","edit":hole}));
    lift["vectorMm"] = json!([0, 0, 5]);
    let four = commit(&three, json!({"type":"revise","id":"lift","edit":lift}));
    let (r, s) = (4_f64, 4. - 5. * 3_f64.sqrt() / 16. * 1.25);
    let area = PI * (r * r / 8. + s * s / 4. + 5. / 24. * (r * r + r * s + s * s));
    for (body, height) in [(&three, 12.), (&four, 15.)] {
        let report = &body["steps"][1]["report"];
        assert!((field(report, "removedMm3") - area * height).abs() < 1e-3 * area * height, "{report:?}");
        assert_eq!(report["thread"]["designation"], json!("M8\u{d7}1.25-LH"));
        assert!((field(&report["thread"], "turns") - height / 1.25).abs() < 1e-9);
        assert!(field(&report["thread"], "errorUpperMm") < 0.01);
    }

    // Two starts climb twice as fast; the ISO form names the lead and the pitch.
    hole = four["steps"][1]["edit"].clone();
    hole["thread"]["starts"] = json!(2);
    let double = commit(&four, json!({"type":"revise","id":"tap","edit":hole.clone()}));
    let report = &double["steps"][1]["report"];
    assert!((field(report, "removedMm3") - area * 15.).abs() < 1e-3 * area * 15., "{report:?}");
    assert_eq!(report["thread"]["designation"], json!("M8\u{d7}Ph2.5P1.25-LH"));
    assert!((field(&report["thread"], "turns") - 6.).abs() < 1e-9);
    for starts in [json!(0), json!(9), json!(1.5)] {
        hole["thread"]["starts"] = starts;
        assert!(bridge_cad::request(submit(&four, json!({"type":"revise","id":"tap","edit":hole.clone()}))).is_err());
    }

    // A counterbore above the turns.
    hole = four["steps"][1]["edit"].clone();
    for (key, value) in [("head", json!("counterbore")), ("headDiameterMm", json!(13)), ("headDepthMm", json!(4))] {
        hole[key] = value;
    }
    let five = commit(&four, json!({"type":"revise","id":"tap","edit":hole.clone()}));
    let report = &five["steps"][1]["report"];
    let expected = area * 11. + PI * 6.5 * 6.5 * 4.;
    assert!((field(report, "removedMm3") - expected).abs() < 1e-3 * expected, "{report:?}");
    assert_eq!(field(&report["thread"], "lengthMm"), 11.);
    // Turns that start in a countersink; its faces are no part of the thread.
    hole["head"] = json!("countersink");
    let angle = hole["headAngleDeg"].as_f64().unwrap().to_radians() / 2.;
    let six = commit(&five, json!({"type":"revise","id":"tap","edit":hole.clone()}));
    let report = &six["steps"][1]["report"];
    let sink = (6.5 - s) / angle.tan();
    assert_eq!(field(&report["thread"], "lengthMm"), 15.);
    assert!((report["thread"]["leadInMm"][0].as_f64().unwrap() - sink).abs() < 1e-9, "{report:?}");
    let m = model(&six);
    let core = |f: usize| m.faces[f].surface.control_points.iter().flatten().any(|p| (p[0] - 15.).hypot(p[1] - 10.) > 6.);
    assert!(!field_list(&report["thread"]).into_iter().any(core));

    // The turns end at 8 mm and the hole goes on to a conical point at 11 mm.
    hole["head"] = json!("none");
    hole["thread"]["depthMm"] = json!(8);
    for (key, value) in [("through", json!(false)), ("depthMm", json!(11)), ("pointAngleDeg", json!(90))] {
        hole[key] = value;
    }
    let seven = commit(&six, json!({"type":"revise","id":"tap","edit":hole.clone()}));
    let report = &seven["steps"][1]["report"];
    assert_eq!((field(&report["thread"], "lengthMm"), field(&report["thread"], "coreMm")), (8., 3.));
    let expected = area * 8. + PI * s * s * (3. + s / 3.);
    assert!((field(report, "removedMm3") - expected).abs() < 2e-3 * expected, "{report:?}");
    // The turns run out in 2 mm of the plain part.
    hole["thread"]["runOutMm"] = json!(2);
    let faded = commit(&seven, json!({"type":"revise","id":"tap","edit":hole.clone()}));
    let next = &faded["steps"][1]["report"];
    let thread = &next["thread"];
    assert_eq!((field(thread, "lengthMm"), field(thread, "coreMm"), field(thread, "runOutMm")), (8., 1., 2.));
    assert!(field(next, "removedMm3") > field(report, "removedMm3") + 5.);
    assert!(field_list(thread).len() >= field_list(&report["thread"]).len());
    hole["thread"]["runOutMm"] = json!(3);
    assert!(bridge_cad::request(submit(&seven, json!({"type":"revise","id":"tap","edit":hole.clone()}))).is_err());
    hole["thread"].as_object_mut().unwrap().remove("runOutMm");
    for depth in [json!(11), json!(13), json!(null)] {
        hole["thread"]["depthMm"] = depth;
        assert!(bridge_cad::request(submit(&seven, json!({"type":"revise","id":"tap","edit":hole.clone()}))).is_err());
    }
}

fn field(v: &Value, key: &str) -> f64 {
    v[key].as_f64().unwrap()
}

fn field_list(thread: &Value) -> Vec<usize> {
    bridge_codec::field(thread, "faces").unwrap()
}

#[test]
fn a_thread_on_a_rod_is_a_step_of_its_history() {
    let rod = json!({"kind":"cylinder","origin":[0,0,0],"axis":[0,0,1],"radius":4,"heights":[0,30]});
    let one = call(json!({"op":"brep_direct_history","action":"create","model":rod}));
    let ends = |state: &Value| -> Vec<String> {
        let m = model(state);
        let flat = |i: &usize| m.faces[*i].surface.degree_u.max(m.faces[*i].surface.degree_v) == 1;
        (0..m.faces.len()).filter(flat).map(|i| m.1.faces[i].to_string()).collect()
    };
    let edit = |face: &str, length: f64| json!({"kind":"boss-thread","face":face,"pitchMm":1.25,"left":false,"starts":1,"lengthMm":length});
    let two = commit(&one, push("t", edit(&ends(&one)[0], 12.)));
    let thread = &two["steps"][0]["report"]["thread"];
    assert_eq!(thread["designation"], "M8\u{d7}1.25");
    assert_eq!(thread["present"], true);
    let walls = field_list(thread);
    // Every turn has twenty walls; the shank and the ends are not among them.
    assert!(walls.len() > 180 && walls.len() + 7 == model(&two).faces.len(), "{} of {}", walls.len(), model(&two).faces.len());
    assert!(bridge_cad::request(submit(&one, push("x", edit(&ends(&one)[0], 30.)))).is_err());
    // A designated thread keeps the rod, may take all of it and names its four walls.
    let mut named = edit(&ends(&one)[0], 30.);
    named["form"] = json!("designation");
    let three = commit(&one, push("d", named.clone()));
    assert_eq!(model(&three).faces.len(), model(&one).faces.len());
    let thread = &three["steps"][0]["report"]["thread"];
    assert_eq!((thread["modeled"].as_bool(), thread["present"].as_bool()), (Some(false), Some(true)));
    assert_eq!(field_list(thread).len(), 4);
    named["lengthMm"] = json!(31.);
    assert!(bridge_cad::request(submit(&one, push("x", named.clone()))).is_err());
    named["form"] = json!("other");
    assert!(bridge_cad::request(submit(&one, push("x", named))).is_err());
}
