use value_codec::Value;

fn run(source: &str, ok: bool) -> Value {
    let compiled = languages_bridge::execute_rush_frontend(&format!("// @rush/1\n{source}"));
    let r: Value = value_codec::from_str(&compiled).unwrap();
    assert_eq!(r["ok"].as_bool(), Some(ok), "{source}: {compiled}");
    r["value"]["resolved_document"].clone()
}
const PANEL: &str = "base = line_curve(start:[0mm,0mm,2mm],end:[3mm,0mm,2mm])\npanel = base.surface_extrude([0mm,3mm,0mm])";
#[test]
fn shell_direction_faces_and_lengths_are_preserved() {
    let s = "show brep_box([0mm,0mm,0mm],[10mm,8mm,6mm]).brep_miter_shell([0,2],1mm,\"outward\",6000).brep_tessellate(4)";
    let c = run(s, true);
    let nodes = c["nodes"].as_array().unwrap();
    assert_eq!(nodes[1]["op"].as_str(), Some("brep_miter_shell"));
    assert_eq!(nodes[1]["shell_direction"].as_str(), Some("outward"));
    assert_eq!(nodes[1]["openings"][1].as_f64(), Some(2.));
    assert_eq!(nodes[1]["max_cells"].as_f64(), Some(6000.));
    for invalid in [
        s.replace("1mm", "1deg"),
        s.replace("outward", "auto"),
        s.replace("[0,2]", "[0,1mm]"),
        s.replace("6000", "-3"),
        s.replace("6000", "0"),
        s.replace("6000", "1.5"),
    ] {
        run(&invalid, false);
    }
}
#[test]
fn graph_and_skin_modifiers_keep_signed_mm_and_distinct_tolerances() {
    let graph = format!("{PANEL}\nshow panel.brep_graph_column(-2mm).brep_tessellate(4)");
    let c = run(&graph, true);
    assert_eq!(c["nodes"][2]["floor_mm"].as_f64(), Some(-2.));
    assert_eq!(c["nodes"][2]["tolerance_mm"].as_f64(), Some(1e-6));
    run(&graph.replace("-2mm", "1deg"), false);
    let skin = format!(
        "{PANEL}\nshow panel.brep_thicken_surface(-0.5mm,0.001mm,0.0001mm,1000).brep_tessellate(4)"
    );
    let c = run(&skin, true);
    assert_eq!(c["nodes"][2]["thickness_mm"].as_f64(), Some(-0.5));
    assert_eq!(c["nodes"][2]["normal_tolerance_mm"].as_f64(), Some(0.001));
    assert_eq!(c["nodes"][2]["tolerance_mm"].as_f64(), Some(0.0001));
    run(&skin.replace("0.001mm", "1deg"), false);
    run(&skin.replace("0.0001mm", "1deg"), false);
    run("show brep_graph_column(1mm)", false);
}

#[test]
fn ridge_layout_and_independent_end_dimensions_use_lengths() {
    let source = r#"show brep_ridge_corner([0mm,0mm,18mm],[[-12mm,-12mm,6mm],[12mm,-12mm,6mm],[12mm,12mm,6mm],[-12mm,12mm,6mm]],0mm,[7mm,1mm,8mm,0.75mm],[3mm,8mm],trim_to_walls:true).brep_tessellate(4)"#;
    let doc = run(source, true);
    let node = &doc["nodes"][0];
    assert_eq!(node["trim_to_walls"].as_bool(), Some(true));
    assert_eq!(node["tolerance_mm"].as_f64(), Some(1e-7));
    run(&source.replace(",0.75mm", ""), false);
    run(&source.replace("18mm", "18deg"), false);
    run(&source.replace("7mm", "1deg"), false);
    let source = r#"show brep_tube(12mm,5mm,10mm).brep_finish_bore(5mm,"round",[0.5mm],"chamfer",[1mm,2mm],[8mm,11mm,1mm,9mm]).brep_tessellate(4)"#;
    let doc = run(source, true);
    let node = &doc["nodes"][1];
    assert_eq!(node["bottom_end"].as_str(), Some("round"));
    assert_eq!(node["channel_mm"][1].as_f64(), Some(11.));
    run(&source.replace("11mm", "1deg"), false);
    run(&source.replace("0.5mm", "0.5deg"), false);
    for bad in ["soft", "sharp", "counterbore"] {
        run(&source.replace("round", bad), false);
    }
    run(&source.replace("1mm,2mm", "1mm"), false);
    run(&source.replace("0.5mm", "").replace("round", "sharp"), true);
}
#[test]
fn shared_edge_tolerance_is_an_optional_positive_length() {
    let source = "show brep_tube(12mm,5mm,10mm).brep_tessellate(4,0.01mm)";
    for s in [
        source.to_owned(),
        source.replace("0.01mm", "edge_tolerance_mm:0.01mm"),
    ] {
        let c = run(&s, true);
        assert_eq!(c["nodes"][1]["edge_tolerance_mm"].as_f64(), Some(0.01));
    }
    for bad in ["1deg", "0mm", "-1mm"] {
        run(&source.replace("0.01mm", bad), false);
    }
}

const DIRECT_BOX: &str = "stock = brep_box([0mm,0mm,0mm],[10mm,8mm,6mm])";
#[test]
fn direct_modifiers_have_dimensional_arguments_and_persistent_selectors() {
    let input = |s: &str| format!("{DIRECT_BOX}\nshow stock.{s}.brep_tessellate(4)");
    for cmd in [
        "brep_move_face(2,[1mm,-2mm,3mm])",
        "brep_offset_face(0,1cm,\"strict\")",
        "brep_tweak_face(0,[1mm,0mm,2mm],[0,1,0],1rad)",
        "brep_replace_support(3,\"tube\",[8mm,4mm])",
        "brep_delete_face(0,\"patch\")",
        "brep_snap_face(2,0.02mm)",
        "brep_recognize_features()",
        "brep_remove_feature(\"hole\",[2,3])",
        "brep_defeature(true,false,false,true)",
        "brep_split_face(2,[1,4])",
        "brep_join_faces(5)",
        "brep_merge_grid([0,1,2,3])",
        "brep_split_edge(2,0.5)",
        "brep_join_edges(1,8)",
        "brep_round_edge(3,1mm)",
        "brep_bevel_edge(1,1mm)",
        "brep_fillet([1],1mm,end_radius:0.2cm)",
        "brep_smooth_edge([1],1mm)",
        "brep_smooth_edge({direction:[0,0,1]},1mm,2mm)",
        "brep_history_start().brep_history_checkout(0)",
        "brep_history_start().brep_offset_face(1,2mm).brep_history_suppress(0,true)",
        "brep_history_start().brep_history_move(1,0).brep_history_remove(1)",
    ] {
        run(&input(cmd), true);
    }
    let s = input("brep_offset_face(\"f:0123456789abcdef0123456789abcdef\",1cm)");
    let n = run(&s, true);
    assert_eq!(
        n["nodes"][1]["face"].as_str(),
        Some("f:0123456789abcdef0123456789abcdef")
    );
    assert_eq!(n["nodes"][1]["distance_mm"].as_f64(), Some(10.));
    assert_eq!(n["nodes"][1]["offset_scope"].as_str(), Some("strict"));
    let doc = run(
        &format!(
            "{DIRECT_BOX}\n{PANEL}\nshow stock.brep_replace_surface(1,panel).brep_tessellate(4)"
        ),
        true,
    );
    assert_eq!(doc["nodes"][3]["target_geometry"], doc["nodes"][2]["id"]);
}
#[test]
fn reject_misdimensioned_edits_before_calling_geometry() {
    for cmd in [
        "brep_fillet([1],1mm,end_radius:2deg)",
        "brep_smooth_edge([1],1deg)",
        "brep_smooth_edge([1],1mm,2deg)",
        "brep_offset_face(0,1deg)",
        "brep_offset_face(1mm,2mm)",
        "brep_offset_face(\"e:0123456789abcdef0123456789abcdef\",1mm)",
        "brep_split_edge(\"e:xyz\",0.5)",
        "brep_move_face(0,[1mm,2mm,3deg])",
        "brep_tweak_face(0,[0mm,0mm,0mm],[0,1mm,0],2deg)",
        "brep_tweak_face(0,[0mm,0mm,0mm],[0,1,0],2mm)",
        "brep_replace_support(0,\"torus\",[1mm])",
        "brep_replace_support(0,\"sphere\",[1mm,2mm])",
        "brep_split_edge(0,1mm)",
        "brep_split_face(0,[0,0])",
        "brep_split_face(0,[0,1mm])",
        "brep_defeature(false,false,false)",
        "brep_history_checkout(65)",
        "brep_history_move(0,-1)",
        "brep_history_remove(1.5)",
    ] {
        run(
            &format!("{DIRECT_BOX}\nshow stock.{cmd}.brep_tessellate(4)"),
            false,
        );
    }
}

#[test]
fn combined_edge_laws_keep_ids_units_and_supports_separate() {
    let cmd = |row: &str| {
        format!("{DIRECT_BOX}\nshow stock.brep_blend_edges([{row}]).brep_tessellate(4)")
    };
    let doc = run(
        &cmd(
            r#"["round",8,[1mm,0.2cm]],["g2",9,5,[1mm],[1.3mm,1.6mm]],["g3",10,3,[1mm],[2mm]],["chamfer",11,4,[0.8mm],[1mm]]"#,
        ),
        true,
    );
    let rows = &doc["nodes"][1]["finishes"];
    assert_eq!(rows[0][2][1].as_f64(), Some(2.));
    assert_eq!(rows[1][2].as_f64(), Some(5.));
    assert_eq!(rows[1][4][0].as_f64(), Some(1.3));
    run(
        &cmd(r#"["round","e:0123456789abcdef0123456789abcdef",[2mm]]"#),
        true,
    );
    for row in [
        r#"["round",8,[2deg]]"#,
        r#"["round",8,[0mm]]"#,
        r#"["round",8,[]]"#,
        r#"["g2",9,1mm,[1mm],[2mm]]"#,
        r#"["g3",9,1,[1deg],[2mm]]"#,
        r#"["g2",8,5,[1mm]]"#,
        r#"["round",8,[1mm]],["chamfer",8,2,[1mm],[1mm]]"#,
        r#"["round","f:0123456789abcdef0123456789abcdef",[2mm]]"#,
    ] {
        run(&cmd(row), false);
    }
}

#[test]
fn lightening_parameters_preserve_dimensions_and_pattern_selection() {
    let valid = format!(
        r#"{DIRECT_BOX}
show stock.brep_lighten("web","y",5mm,1.2mm,0.2mm,1mm,0mm,0.4mm,2,42,0.6).brep_tessellate(4)"#
    );
    let d = run(&valid, true);
    let cut = &d["nodes"][1];
    assert_eq!(cut["op"].as_str(), Some("brep_lighten"));
    assert_eq!(cut["pattern"].as_str(), Some("web"));
    assert_eq!(cut["cut_axis"].as_str(), Some("y"));
    assert_eq!(cut["cell_mm"].as_f64(), Some(5.));
    assert_eq!(cut["seed"].as_f64(), Some(42.));
    for (from, to) in [
        ("web", "box"),
        ("\"y\"", "\"yz\""),
        ("1.2mm", "1.2deg"),
        ("5mm", "2mm"),
        ("0.4mm", "0.7mm"),
        ("42", "1.5"),
        ("42", "4mm"),
        ("0.6", "1.3"),
        (",2,42", ",0,42"),
        ("0.2mm", "-1mm"),
    ] {
        run(&valid.replace(from, to), false);
    }
}
