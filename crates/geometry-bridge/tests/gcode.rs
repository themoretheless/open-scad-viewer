use geometry_bridge::dispatch;
use value_codec::{Value, json};

fn request(op: &str) -> Value {
    let mesh = polygon_core::solid::primitives::cube([10., 10., 10.], false).unwrap();
    json!({"op": op, "mesh": mesh, "zMin": 0., "zMax": 1., "layerHeightMm": 0.2})
}

#[test]
fn export_is_verified_and_preview_is_independently_readable() {
    let result = dispatch(request("mesh_gcode")).unwrap();
    assert_eq!(result["layerCount"], 5);
    assert_eq!(result["preview"]["layers"], 5);
    assert_eq!(
        result["dialect"].as_str().unwrap(),
        "open-scad-viewer/print-preview 2"
    );
    let preview = dispatch(json!({"op": "gcode_preview", "gcode": result["gcode"]})).unwrap();
    assert_eq!(preview, result["preview"]);
    assert!(preview["extrusionMm"].as_f64().unwrap() > 0.);
    assert!(preview["depositedVolumeMm3"].as_f64().unwrap() > 0.);
    assert!(preview["estimatedTimeS"].as_f64().unwrap() > 0.);
    assert_eq!(preview["bounds"]["max"][2], 0.8);
    let moves = preview["moves"].as_array().unwrap();
    assert!(moves.iter().any(|m| m["extruded"] == json!(true)));
    assert!(moves.iter().any(|m| m["layerIndex"] == 4));
}

#[test]
fn job_export_returns_print_job_and_gcode_3mf() {
    use base64::Engine;
    let result = dispatch(request("mesh_gcode_job")).unwrap();
    assert_eq!(
        result["dialect"].as_str().unwrap(),
        "open-scad-viewer/print-job 1"
    );
    let gcode = result["gcode"].as_str().unwrap();
    assert!(gcode.contains("M109"));
    assert!(gcode.contains("M190"));
    let preview = dispatch(json!({"op": "gcode_preview", "gcode": gcode})).unwrap();
    assert_eq!(preview["layers"], result["preview"]["layers"]);
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(result["gcode3mfBase64"].as_str().unwrap())
        .unwrap();
    assert!(bytes.starts_with(b"PK"));
    let extracted = gcode_core::extract_gcode_3mf(&bytes).unwrap();
    assert_eq!(extracted, gcode);
    let model = gcode_core::extract_member_3mf(&bytes, "3D/3dmodel.model").unwrap();
    assert!(model.contains("<triangle"));
    assert_eq!(result["flavor"].as_str().unwrap(), "marlin");
}

#[test]
fn job_export_honours_flavor_and_rejects_unknown_names() {
    let mut klipper = request("mesh_gcode_job");
    klipper["flavor"] = json!("klipper");
    let result = dispatch(klipper).unwrap();
    assert_eq!(result["flavor"].as_str().unwrap(), "klipper");
    let gcode = result["gcode"].as_str().unwrap();
    assert!(gcode.contains(";FLAVOR:Klipper"));
    assert!(gcode.contains("TEMPERATURE_WAIT SENSOR=extruder"));
    assert!(!gcode.contains("M200"));
    let inspected = dispatch(json!({"op": "gcode_parse", "gcode": gcode})).unwrap();
    assert_eq!(inspected["native"], json!(true));
    assert_eq!(inspected["flavor"].as_str().unwrap(), "Klipper");
    assert_eq!(inspected["preview"]["layers"], result["preview"]["layers"]);

    let mut rrf = request("mesh_gcode_job");
    rrf["flavor"] = json!("RRF");
    let result = dispatch(rrf).unwrap();
    assert_eq!(result["flavor"].as_str().unwrap(), "reprapfirmware");
    assert!(result["gcode"].as_str().unwrap().contains("G10 P0"));

    let mut bad = request("mesh_gcode_job");
    bad["flavor"] = json!("sailfish");
    assert!(dispatch(bad).is_err());
    let mut wrong_type = request("mesh_gcode_job");
    wrong_type["flavor"] = json!(3);
    assert!(dispatch(wrong_type).is_err());
}

#[test]
fn foreign_slicer_files_are_previewed_tolerantly_with_detection() {
    let cura = ";FLAVOR:Marlin\n;Generated with Cura_SteamEngine 5.6\nM82\nG28\nG92 E0\n;LAYER_COUNT:2\n;LAYER:0\nG0 X0 Y0 Z0.2 F6000\nG1 X10 Y0 E1 F1200\n;LAYER:1\nG0 Z0.4\nG1 X0 Y0 E2\n";
    let result = dispatch(json!({"op": "gcode_parse", "gcode": cura})).unwrap();
    assert_eq!(result["native"], json!(false));
    assert_eq!(result["generator"].as_str().unwrap(), "Cura");
    assert_eq!(result["flavor"].as_str().unwrap(), "Marlin");
    assert_eq!(result["preview"]["layers"], 2);
    assert!(result["dialect"].as_str().unwrap().contains("tolerant"));
    let flat = dispatch(json!({"op": "gcode_preview", "gcode": cura})).unwrap();
    assert_eq!(flat, result["preview"]);
    // Native preview files remain strict even through the tolerant entry point.
    let broken = format!("; {}\nG1 X0 Y0\n", slicer_core::GCODE_DIALECT);
    assert!(dispatch(json!({"op": "gcode_parse", "gcode": broken})).is_err());
}

#[test]
fn invalid_explicit_options_never_fall_back_to_defaults() {
    for op in ["mesh_toolpaths", "mesh_gcode", "mesh_gcode_job"] {
        for key in [
            "layerHeightMm",
            "lineWidthMm",
            "wallCount",
            "infillSpacingMm",
            "feedrateMmS",
            "travelFeedrateMmS",
            "filamentDiameterMm",
        ] {
            for value in [Value::Null, json!("0.2"), json!(false), json!(-1), json!(0)] {
                let mut req = request(op);
                req[key] = value;
                assert_eq!(
                    dispatch(req).unwrap_err().code,
                    "GEOMETRY_INVALID_INPUT",
                    "{op}/{key}"
                );
            }
        }
        for value in [json!(1.5), json!(9), json!(4294967297u64)] {
            let mut req = request(op);
            req["wallCount"] = value;
            assert_eq!(dispatch(req).unwrap_err().code, "GEOMETRY_INVALID_INPUT");
        }
    }
}

#[test]
fn no_downloadable_job_is_returned_for_an_empty_range() {
    for op in ["mesh_gcode", "mesh_gcode_job"] {
        let mut req = request(op);
        req["zMin"] = json!(20.);
        req["zMax"] = json!(21.);
        assert_eq!(dispatch(req).unwrap_err().code, "GCODE_EMPTY_PLAN");
    }
}

#[test]
fn preview_rejects_unsupported_modes_and_bad_inputs() {
    let result = dispatch(request("mesh_gcode")).unwrap();
    for command in ["G91", "M83", "G2 X1 Y1 I1", "G1 XNaN", "G1 ☃1"] {
        let text = format!("{}\n{command}\n", result["gcode"].as_str().unwrap());
        assert!(
            dispatch(json!({"op": "gcode_preview", "gcode": text})).is_err(),
            "{command}"
        );
    }
    assert!(dispatch(json!({"op": "gcode_preview", "gcode": 123})).is_err());
}

fn bead_job() -> Value {
    let mut v = request("mesh_gcode_job");
    v["beadLayers"] = json!(true);
    v
}

#[test]
fn bead_layers_print_above_the_bed_up_to_the_top_of_the_part() {
    let result = dispatch(bead_job()).unwrap();
    assert_eq!(result["layerCount"], 5);
    let bounds = &result["preview"]["bounds"];
    assert_eq!(bounds["min"][2], 0.2);
    assert_eq!(bounds["max"][2], 1.0);
    let mut wrong = bead_job();
    wrong["beadLayers"] = json!("yes");
    assert!(dispatch(wrong).is_err());
}

#[test]
fn machine_commands_follow_homing_and_heating_and_precede_the_shutdown() {
    let mut v = bead_job();
    v["printer"] = json!("voron-2.4-350");
    v["flavor"] = json!("klipper");
    v["homeAxes"] = json!(true);
    v["nozzleTempC"] = json!(235.);
    let plain = {
        let mut plain = v.clone();
        plain.as_object_mut().unwrap().remove("printer");
        dispatch(plain).unwrap()
    };
    let result = dispatch(v.clone()).unwrap();
    let gcode = result["gcode"].as_str().unwrap();
    let at = |text: &str| gcode.lines().position(|l| l.starts_with(text)).unwrap_or_else(|| panic!("{text}"));
    // Leveling needs a homed machine and a hot nozzle; the first layer comes after it.
    assert!(at("G28") < at("QUAD_GANTRY_LEVEL"));
    assert!(at("TEMPERATURE_WAIT") < at("QUAD_GANTRY_LEVEL"));
    assert!(at("QUAD_GANTRY_LEVEL") < at(";LAYER:0"));
    assert!(at(";LAYER:4") < at(";END_GCODE"));
    assert!(gcode.contains("TARGET=235"));
    assert_eq!(result["layerCount"], plain["layerCount"]);
    // Same beads; the tolerant reader sums rounded printed coordinates.
    let filament = |v: &Value| v["preview"]["extrusionMm"].as_f64().unwrap();
    assert!((filament(&result) - filament(&plain)).abs() < 1e-3, "{} {}", filament(&result), filament(&plain));

    // A template and a Z hop keep the order.
    let mut configured = v.clone();
    configured["startTemplate"] = json!("; before everything\nG92 E0");
    configured["zHopMm"] = json!(0.4);
    let text = dispatch(configured).unwrap()["gcode"].as_str().unwrap().to_owned();
    let line = |t: &str| text.lines().position(|l| l.starts_with(t)).unwrap();
    assert!(line("; before everything") < line("G28") && line("G28") < line("QUAD_GANTRY_LEVEL"));
    assert!(line("QUAD_GANTRY_LEVEL") < line(";LAYER:0"));
}

#[test]
fn a_machine_job_is_refused_off_the_bed_or_with_a_foreign_dialect() {
    let mut v = bead_job();
    v["printer"] = json!("prusa-mk3s");
    dispatch(v.clone()).unwrap();
    let code = |v: Value| dispatch(v).unwrap_err().to_string();
    let mut flavor = v.clone();
    flavor["flavor"] = json!("klipper");
    assert!(code(flavor).contains("flavor"));
    let mut inches = v.clone();
    inches["inches"] = json!(true);
    assert!(code(inches).contains("millimetre"));
    let mut unknown = v.clone();
    unknown["printer"] = json!("nothing");
    assert!(code(unknown).contains("Unknown printer"));
    let mesh = polygon_core::solid::primitives::cube([10., 10., 10.], true).unwrap();
    v["mesh"] = json!(mesh);
    assert!(code(v).contains("bed"));
}
