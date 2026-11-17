use brep_core::{Model, cuboid};
use geometry_bridge::{brep, dispatch};
use value_codec::{Value, json, to_value};

const OPS: [&str; 6] = [
    "brep_nurbs_inspect",
    "brep_nurbs_tessellate",
    "brep_nurbs_display",
    "brep_nurbs_certified_tessellate",
    "brep_nurbs_certified_freeform_tessellate",
    "brep_nurbs_to_polygon",
];

#[test]
fn owned_requests_match_typed_inspection_and_tessellation() {
    for model in [
        cuboid([0.; 3], [2., 3., 4.]).unwrap(),
        brep_core::sphere(2.).unwrap(),
    ] {
        let actual = dispatch(json!({"op":OPS[0], "model":model})).unwrap();
        assert_eq!(actual, to_value(model.validate().unwrap()).unwrap());
        for segments in [1, 4] {
            let actual =
                dispatch(json!({"op":OPS[1], "model":model, "segments":segments})).unwrap();
            let expected = brep::nurbs(&model, segments).unwrap();
            assert_eq!(actual, to_value(&expected).unwrap());
            let polygon = polygon_core::solid::brep::from_mesh(
                &expected.built.mesh,
                Some(&expected.face_ids),
            )
            .unwrap();
            assert_eq!(
                dispatch(json!({"op":OPS[5], "model":model, "segments":segments})).unwrap(),
                to_value(polygon).unwrap()
            );
        }
    }
}

#[test]
fn certified_options_survive_model_consumption() {
    let model = cuboid([0.; 3], [2., 3., 4.]).unwrap();
    for tolerance in [0.01, 0.1] {
        for (op, expected) in [
            (
                OPS[3],
                to_value(brep::certified_nurbs(&model, tolerance, 20000).unwrap()).unwrap(),
            ),
            (
                OPS[4],
                to_value(brep::certified_freeform_nurbs(&model, tolerance, 20000).unwrap())
                    .unwrap(),
            ),
        ] {
            assert_eq!(
                dispatch(json!({"op":op,"model":model,"chordToleranceMm":tolerance})).unwrap(),
                expected
            );
        }
    }
    for op in [OPS[3], OPS[4]] {
        for max_triangles in [0, 11, 20001] {
            let error = dispatch(json!({"op":op,"model":model,
                "chordToleranceMm":0.1,"maxTriangles":max_triangles}))
            .unwrap_err();
            assert_eq!(error.code, "BREP_TESSELLATION_OPTIONS_INVALID");
        }
    }
}

#[test]
fn missing_and_malformed_models_retain_decode_errors_before_other_options() {
    for op in OPS {
        for bad in [
            Value::Null,
            json!(false),
            json!([]),
            json!({}),
            json!({"vertices":"invalid"}),
        ] {
            let expected = value_codec::from_value::<Model>(bad.clone()).unwrap_err();
            let error = dispatch(json!({"op":op, "model":bad})).unwrap_err();
            assert_eq!(error.code, "GEOMETRY_INVALID_INPUT");
            assert_eq!(error.message, format!("Invalid model: {expected}"));
        }
        let error = dispatch(json!({"op":op})).unwrap_err();
        assert_eq!(error.message, "Invalid model: Expected B-rep object");
    }
}

#[test]
fn display_still_checks_geometry_and_options() {
    let model = cuboid([0.; 3], [2., 3., 4.]).unwrap();
    let display = dispatch(json!({"op":OPS[2],"model":model,"segments":1})).unwrap();
    assert_eq!(display["surfaceArea"], json!(52.));
    assert_eq!(display["displayVertices"].as_array().unwrap().len(), 216);
    for op in [OPS[1], OPS[2], OPS[5]] {
        let error = dispatch(json!({"op":op,"model":model})).unwrap_err();
        assert!(error.message.starts_with("Invalid segments:"));
    }
    let mut bad = to_value(model).unwrap();
    bad["shells"][0]["faces"][0]["face"] = json!(999);
    for op in OPS {
        assert!(
            dispatch(json!({"op":op,"model":bad,"segments":1,"chordToleranceMm":0.1})).is_err()
        );
    }
}

#[test]
fn fillet_family_route_preserves_native_selection_and_refusal() {
    for model in [cuboid([0.; 3], [2., 3., 4.]).unwrap(), brep_core::sphere(2.).unwrap()] {
        for edges in [vec![], vec![0]] {
            let expected = brep_core::feature_family::constant_fillet_family(&model, &edges)
                .unwrap().name();
            assert_eq!(dispatch(json!({"op":"brep_nurbs_constant_fillet_family",
                "model":model,"edges":edges})).unwrap(), json!(expected));
        }
        let error = dispatch(json!({"op":"brep_nurbs_constant_fillet_family",
            "model":model,"edges":[model.edges.len()]})).unwrap_err();
        assert_eq!(error.code, "BREP_INVALID_INPUT");
    }
}


#[path = "../../brep-core/tests/support/mixed_boolean.rs"]
mod mixed_boolean_fixture;

#[test]
fn mixed_boolean_recovers_closed_models_across_the_bridge() {
    let a = mixed_boolean_fixture::bent_degree_one_box();
    let b = cuboid([0.25, -0.25, 0.5], [0.75, 1.25, 1.5]).unwrap();
    let requests = [
        ("intersection", 11. / 32., 1),
        ("union", 45. / 32., 1),
        ("difference", 21. / 32., 1),
        ("xor", 34. / 32., 2),
    ].map(|(operation, volume, bodies)| (
        json!({"op":"brep_nurbs_boolean", "operation":operation,"a":&a,"b":&b}), volume, bodies,
    ));
    if let Some(path) = std::env::var_os("OSV_MIXED_BOOLEAN_WASM_REQUESTS") {
        let fixture: Vec<_> = requests.iter().map(|(request, volume, bodies)| {
            json!({"request":request,"volume":volume,"bodies":bodies})
        }).collect();
        std::fs::write(path, value_codec::to_string(&fixture).unwrap()).unwrap();
    }
    for (request, expected, bodies) in requests {
        let response = dispatch(request).unwrap();
        let model: Model = value_codec::from_value(response).unwrap();
        assert_eq!(model.bodies.len(), bodies);
        assert!(brep_topology::explorer::boundary_edges(&model.0).is_empty());
        let volume = brep_core::analysis::mass_properties(&model, 1e-6, 100_000)
            .unwrap().signed_volume_mm3;
        assert!((volume - expected).abs() < 1e-6);
    }
}
