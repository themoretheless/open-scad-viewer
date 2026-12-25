use super::*;
use crate::nurbs_step_solid::freeform_cuboid_solid;
use crate::step_part21::{MAX_BYTES, MAX_INSTANCES, MAX_PARSE_DEPTH, lex, render_entity_value};
use crate::step_v3_export::{
    emit_curve_v5, enforce_output_limit, periodic_patch_grid_compatible, periodicized_step_v6,
};

fn append(target: &mut Model, source: Model) {
    let Model(source, _) = source;
    let (vo, eo, lo, fo, so) = (
        target.vertices.len(),
        target.edges.len(),
        target.loops.len(),
        target.faces.len(),
        target.shells.len(),
    );
    target.0.vertices.extend(source.vertices);
    target.0.edges.extend(source.edges.into_iter().map(|mut e| {
        e.vertices = [e.vertices[0] + vo, e.vertices[1] + vo];
        e
    }));
    target.0.loops.extend(source.loops.into_iter().map(|mut l| {
        for c in &mut l.coedges {
            c.edge += eo;
        }
        l
    }));
    target.0.faces.extend(source.faces.into_iter().map(|mut f| {
        f.outer += lo;
        for h in &mut f.holes {
            *h += lo;
        }
        f
    }));
    target
        .0
        .shells
        .extend(source.shells.into_iter().map(|mut s| {
            for f in &mut s.faces {
                f.face += fo;
            }
            s
        }));
    target
        .0
        .bodies
        .extend(source.bodies.into_iter().map(|mut b| {
            b.outer_shell += so;
            for s in &mut b.inner_shells {
                *s += so;
            }
            b
        }));
}

#[test]
fn partial_holed_revolution_is_not_mistaken_for_a_periodic_band() {
    let loops = vec![
        brep_core::sketch::polygon_wire(vec![[3., 0.], [6., 0.], [6., 4.], [3., 4.]]).unwrap(),
        brep_core::sketch::polygon_wire(vec![[4., 1.], [4., 3.], [5., 3.], [5., 1.]]).unwrap(),
    ];
    let model = brep_core::revolve_region_angle(&loops, 1e-7, 90.).unwrap();
    assert!(!periodic_patch_grid_compatible(&model, 4, 1));
    let periodic = periodicized_step_v6(&model).unwrap();
    assert_eq!(
        value_codec::to_value(&periodic).unwrap(),
        value_codec::to_value(&model).unwrap()
    );
    let (text, _, _) = export_step_v9(&model).unwrap();
    let (restored, _, _) = import_step_v9(&text).unwrap();
    restored.validate().unwrap();
    assert_eq!(restored.bodies.len(), 1);
    assert_eq!(
        restored
            .faces
            .iter()
            .filter(|face| face.holes.len() == 1)
            .count(),
        2
    );
}

fn identity_relationship_fixture() -> String {
    include_str!("../../../../tests/fixtures/step-v9/self-authored-ap242-cylinder.step")
        .replace(
            "#298=SHAPE_DEFINITION_REPRESENTATION(#297,#290);",
            "#298=SHAPE_DEFINITION_REPRESENTATION(#297,#299);",
        )
        .replace(
            "ENDSEC;\nEND-ISO",
            "#299=SHAPE_REPRESENTATION('',(),#289);\n#300=SHAPE_REPRESENTATION_RELATIONSHIP('','',#299,#290);\n#301=SHAPE_REPRESENTATION('PMI',(),#289);\n#302=SHAPE_REPRESENTATION_RELATIONSHIP('','',#299,#301);\nENDSEC;\nEND-ISO",
        )
}

#[test]
fn identity_relationship_selects_one_exact_root_and_retains_pmi_metadata() {
    let text = identity_relationship_fixture();
    let (model, _, report) = import_step_v10(&text).unwrap();
    assert_eq!(model.bodies.len(), 1);
    assert!(
        report
            .metadata_loss
            .iter()
            .any(|item| item.contains("non_exact_representations"))
    );

    let multiple_children = text.replace(
        "ENDSEC;\nEND-ISO",
        "#303=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#286),#289);\n#304=SHAPE_REPRESENTATION_RELATIONSHIP('','',#299,#303);\nENDSEC;\nEND-ISO",
    );
    assert!(
        import_step_v10(&multiple_children)
            .unwrap_err()
            .message
            .contains("Ambiguous multiple exact")
    );

    let body = text
        .split_once("DATA;\n")
        .unwrap()
        .1
        .split_once("#287=")
        .unwrap()
        .0;
    let mut independent = String::new();
    let mut remaining = body;
    while let Some(hash) = remaining.find('#') {
        independent.push_str(&remaining[..hash]);
        remaining = &remaining[hash + 1..];
        let digits = remaining.find(|c: char| !c.is_ascii_digit()).unwrap();
        let id: usize = remaining[..digits].parse().unwrap();
        independent.push_str(&format!("#{}", id + 1000));
        remaining = &remaining[digits..];
    }
    independent.push_str(remaining);
    let mut independent = independent.into_bytes();
    for index in 0..independent.len().saturating_sub(3) {
        if independent[index] == b'|'
            && matches!(
                independent[index + 1],
                b'v' | b'e' | b'l' | b'f' | b's' | b'b'
            )
            && independent[index + 2] == b':'
        {
            let digit = (independent[index + 3] as char).to_digit(16).unwrap();
            independent[index + 3] = char::from_digit(15 - digit, 16).unwrap() as u8;
        }
    }
    let independent = String::from_utf8(independent).unwrap();
    let multiple_roots = text.replace(
        "ENDSEC;\nEND-ISO",
        &format!("{independent}#303=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#1286),#289);\n#304=SHAPE_DEFINITION_REPRESENTATION(#297,#303);\nENDSEC;\nEND-ISO"),
    );
    let error = import_step_v10(&multiple_roots).unwrap_err();
    assert!(
        error.message.contains("Ambiguous multiple exact"),
        "{error:?}"
    );

    let cycle = text.replace(
        "ENDSEC;\nEND-ISO",
        "#303=SHAPE_REPRESENTATION('PMI cycle',(),#289);\n#304=SHAPE_REPRESENTATION_RELATIONSHIP('','',#301,#303);\n#305=SHAPE_REPRESENTATION_RELATIONSHIP('','',#303,#301);\nENDSEC;\nEND-ISO",
    );
    assert!(
        import_step_v10(&cycle)
            .unwrap_err()
            .message
            .contains("Cycle in identity representation")
    );
}

#[test]
fn presentation_pmi_metadata_is_ignored_without_becoming_exact_geometry() {
    let text = identity_relationship_fixture().replace(
        "ENDSEC;\nEND-ISO",
        "#303=SURFACE_STYLE_PARAMETER_LINE(#301,(U_DIRECTION_COUNT(2),V_DIRECTION_COUNT(2)));\n#304=SURFACE_STYLE_TRANSPARENT(0.5);\n#305=TESSELLATED_SHAPE_REPRESENTATION('auxiliary',(),#289);\n#306=CONCENTRICITY_TOLERANCE('','',#301,#301,(#301));\n#307=PRODUCT_DEFINITION_CONTEXT_ROLE('additional context','');\n#308=SYMMETRY_TOLERANCE('','',#301,#301,(#301));\n#309=ROUNDNESS_TOLERANCE('','',#301,#301,(#301));\n#310=CYLINDRICITY_TOLERANCE('','',#301,#301,(#301));\n#311=APPLIED_DOCUMENT_REFERENCE(#301,'');\n#312=TOTAL_RUNOUT_TOLERANCE('','',#301,#301,(#301));\n#313=OBJECT_ROLE('PMI');\n#314=LIMITS_AND_FITS('','',#301,#301);\n#315=DOCUMENT_PRODUCT_EQUIVALENCE('','',#301,#301);\n#316=ROLE_ASSOCIATION(#313,#301);\nENDSEC;\nEND-ISO",
    );
    let (model, _, report) =
        import_step_direct(&text, true, true, true, STEP_INTERCHANGE_V10_CAPABILITY).unwrap();
    assert_eq!(model.bodies.len(), 1);
    for ty in [
        "SURFACE_STYLE_PARAMETER_LINE",
        "SURFACE_STYLE_TRANSPARENT",
        "TESSELLATED_SHAPE_REPRESENTATION",
        "CONCENTRICITY_TOLERANCE",
        "PRODUCT_DEFINITION_CONTEXT_ROLE",
        "SYMMETRY_TOLERANCE",
        "ROUNDNESS_TOLERANCE",
        "CYLINDRICITY_TOLERANCE",
        "APPLIED_DOCUMENT_REFERENCE",
        "TOTAL_RUNOUT_TOLERANCE",
        "OBJECT_ROLE",
        "LIMITS_AND_FITS",
        "DOCUMENT_PRODUCT_EQUIVALENCE",
        "ROLE_ASSOCIATION",
    ] {
        assert!(
            report.ignored_entities.iter().any(|ignored| ignored == ty),
            "missing {ty}"
        );
    }
}

#[test]
fn product_assembly_frames_use_their_own_units() {
    let text = include_str!(
        "../../../../tests/fixtures/step-v6/self-authored-mixed-unit-product-assembly.step"
    )
    .replace("\r\n", "\n");
    let extra = "#700=CARTESIAN_POINT('',(1.,0.,0.));\n#701=AXIS2_PLACEMENT_3D('',#700,$,$);\n#702=CARTESIAN_POINT('',(100.,0.,0.));\n#703=AXIS2_PLACEMENT_3D('',#702,$,$);\n#704=ITEM_DEFINED_TRANSFORMATION('','',#701,#703);\n";
    let moved = text
        .replace(
            "#576,#13)REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#8)",
            "#576,#13)REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#704)",
        )
        .replace("ENDSEC;\nEND-ISO", &format!("{extra}ENDSEC;\nEND-ISO"));
    let (model, _, _) = import_step_v9(&moved).unwrap();
    let (retained, _, _) = crate::import_step_v10(&moved).unwrap();
    assert_eq!(retained.bodies.len(), 2);
    assert_eq!(retained.vertices, model.vertices);
    let max = model
        .vertices
        .iter()
        .map(|v| v.point[0])
        .fold(f64::NEG_INFINITY, f64::max);
    assert!((max - (304.8 + 100. - 25.4)).abs() < 1e-8);
}
#[test]
fn product_assembly_rejects_cycles_mismatched_products_and_geometry_containers() {
    let text = include_str!(
        "../../../../tests/fixtures/step-v6/self-authored-mixed-unit-product-assembly.step"
    )
    .replace("\r\n", "\n");
    let bad_item = text.replace(
        "SHAPE_REPRESENTATION('',(#7),#5)",
        "SHAPE_REPRESENTATION('',(#15),#5)",
    );
    assert!(
        import_step_v9(&bad_item)
            .unwrap_err()
            .message
            .contains("Unsupported geometry")
    );
    let bad_product = text.replace("'inch','inch','',#11,#582,$", "'inch','inch','',#11,#11,$");
    assert!(
        import_step_v9(&bad_product)
            .unwrap_err()
            .message
            .contains("endpoints disagree")
    );
    let extra = "#700=NEXT_ASSEMBLY_USAGE_OCCURRENCE('cycle','cycle','',#582,#11,$);\n#701=PRODUCT_DEFINITION_SHAPE('','',#700);\n#702=(REPRESENTATION_RELATIONSHIP('','',#13,#576)REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#8)SHAPE_REPRESENTATION_RELATIONSHIP());\n#703=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION(#702,#701);\n";
    let cycle = text.replace("ENDSEC;\nEND-ISO", &format!("{extra}ENDSEC;\nEND-ISO"));
    assert!(
        import_step_v9(&cycle)
            .unwrap_err()
            .message
            .contains("Cyclic")
    );
}
#[test]
fn imports_product_assembly_containers_with_mixed_leaf_units() {
    let text = include_str!(
        "../../../../tests/fixtures/step-v6/self-authored-mixed-unit-product-assembly.step"
    );
    let (model, _, report) = import_step_v9(text).unwrap();
    assert_eq!(model.bodies.len(), 2);
    assert_eq!(report.occurrence_identities.len(), 2);
    let mut max = [f64::NEG_INFINITY; 3];
    for vertex in &model.vertices {
        for (axis, bound) in max.iter_mut().enumerate() {
            *bound = bound.max(vertex.point[axis]);
        }
    }
    for (actual, expected) in max.into_iter().zip([304.8, 76.2, 101.6]) {
        assert!((actual - expected).abs() < 1e-8);
    }
    model.validate().unwrap();
}
#[test]
fn direct_roundtrip_preserves_topology_and_identity() {
    let model = freeform_cuboid_solid([0., 0., 0.], [2., 3., 4.]).unwrap();
    let (text, _, _) = export_step_v3(&model).unwrap();
    assert!(!text.contains("OSCAD_SOLID"));
    let (back, cert, report) = import_step_v3(&text).unwrap();
    assert_eq!(cert.capability, STEP_INTERCHANGE_V3_CAPABILITY);
    assert!(report.identity.preserved);
    assert_eq!(
        (
            back.vertices.len(),
            back.edges.len(),
            back.faces.len(),
            back.bodies.len()
        ),
        (8, 12, 6, 1)
    );
    assert_eq!(back.1.faces, model.1.faces);
}

#[test]
fn direct_more_than_32_bodies_and_metadata_free_identity() {
    let mut model = Model::empty(1e-7).unwrap();
    for i in 0..33 {
        append(
            &mut model,
            freeform_cuboid_solid([i as f64 * 2., 0., 0.], [i as f64 * 2. + 1., 1., 1.]).unwrap(),
        );
    }
    model.rebuild_topology_ids();
    model.validate().unwrap();
    let (text, _, _) = export_step_v3(&model).unwrap();
    let (back, _, report) = import_step_v3(&text).unwrap();
    assert_eq!(back.bodies.len(), 33);
    assert!(report.identity.preserved);

    let stripped = text
        .lines()
        .map(|line| {
            if let Some(start) = line.find("'OSCAD_TOPO/4|") {
                let end = line[start + 1..].find('\'').unwrap() + start + 1;
                format!("{}''{}", &line[..start], &line[end + 1..])
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let (_, _, external) = import_step_v3(&stripped).unwrap();
    assert!(!external.identity.preserved);
    assert!(external.identity.created_count > 32);
}

#[test]
fn entity_reorder_preserves_digest_bound_identity() {
    let model = freeform_cuboid_solid([0., 0., 0.], [1., 2., 3.]).unwrap();
    let (text, _, _) = export_step_v3(&model).unwrap();
    let mut rows = text
        .lines()
        .filter(|l| l.starts_with('#'))
        .collect::<Vec<_>>();
    rows.reverse();
    let reordered = text
        .lines()
        .filter(|l| !l.starts_with('#'))
        .chain(rows)
        .collect::<Vec<_>>()
        .join("\n");
    let (back, _, report) = import_step_v3(&reordered).unwrap();
    assert!(report.identity.preserved);
    assert_eq!(back.1.edges, model.1.edges);
}

#[test]
fn v9_import_accepts_only_v6_face_authored_chart_identity() {
    let model = freeform_cuboid_solid([0., 0., 0.], [2., 3., 4.]).unwrap();
    let (text, _, _) = export_step_v6(&model).unwrap();
    assert!(text.contains("|authored-chart-v1'"));

    let (back, _, report) = import_step_v9(&text).unwrap();
    assert!(report.identity.preserved);
    assert_eq!(back.1.faces, model.1.faces);

    let unknown = text.replace("|authored-chart-v1'", "|authored-chart-v2'");
    assert!(import_step_v9(&unknown)
        .unwrap_err()
        .message
        .contains("Unknown STEP /3 identity metadata version"));

    let non_face = text
        .lines()
        .map(|line| {
            if line.contains("VERTEX_POINT('OSCAD_TOPO/4|") {
                line.replacen("',", "|authored-chart-v1',", 1)
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(import_step_v9(&non_face)
        .unwrap_err()
        .message
        .contains("Unknown STEP /3 identity metadata version"));
}

#[test]
fn multiple_cavities_shared_edges_senses_and_metadata_mutation() {
    let mut model = Model::empty(1e-7).unwrap();
    append(
        &mut model,
        freeform_cuboid_solid([0., 0., 0.], [10., 10., 10.]).unwrap(),
    );
    append(
        &mut model,
        freeform_cuboid_solid([1., 1., 1.], [3., 3., 3.]).unwrap(),
    );
    append(
        &mut model,
        freeform_cuboid_solid([6., 6., 6.], [8., 8., 8.]).unwrap(),
    );
    model.0.bodies = vec![Body {
        outer_shell: 0,
        inner_shells: vec![1, 2],
    }];
    model.rebuild_topology_ids();
    model.validate().unwrap();
    let (text, _, _) = export_step_v3(&model).unwrap();
    let (back, _, _) = import_step_v3(&text).unwrap();
    assert_eq!(back.bodies[0].inner_shells.len(), 2);
    assert_eq!(
        (
            back.vertices.len(),
            back.edges.len(),
            back.loops.len(),
            back.faces.len(),
            back.shells.len(),
            back.bodies.len()
        ),
        (24, 36, 18, 18, 3, 1)
    );
    let uses = back
        .loops
        .iter()
        .flat_map(|l| &l.coedges)
        .fold(BTreeMap::new(), |mut m, c| {
            *m.entry(c.edge).or_insert(0usize) += 1;
            m
        });
    assert!(uses.values().all(|count| *count == 2));
    assert_eq!(
        back.loops
            .iter()
            .flat_map(|l| &l.coedges)
            .filter(|c| c.reversed)
            .count(),
        model
            .loops
            .iter()
            .flat_map(|l| &l.coedges)
            .filter(|c| c.reversed)
            .count()
    );

    let mutated = text.replacen("0.00000000000000000E0", "1.00000000000000000E-1", 1);
    let error = import_step_v3(&mutated).unwrap_err();
    assert!(matches!(
        error.code,
        "BREP_STEP_V3_REFUSED" | "BREP_INVALID_TOPOLOGY"
    ));
    let partial = text.replacen("OSCAD_TOPO/4|", "REMOVED_TOPO/3|", 1);
    assert!(
        import_step_v3(&partial)
            .unwrap_err()
            .message
            .contains("Partial")
    );
}

#[test]
fn lexer_accepts_comments_case_escapes_d_exponents_and_forward_refs() {
    let model = freeform_cuboid_solid([0., 0., 0.], [1., 1., 1.]).unwrap();
    let (text, _, _) = export_step_v3(&model).unwrap();
    let text = text
        .replace("DATA;", "DATA;/* 'ignored; text' */")
        .replace("CARTESIAN_POINT", "cartesian_point")
        .replace("0.00000000000000000e0", "0.0D0")
        .replace("OpenSCAD Viewer", "OpenSCAD ''Viewer''");
    import_step_v3(&text).unwrap();
}

#[test]
fn refuses_duplicate_missing_cycle_depth_and_unknown_reachable_geometry() {
    assert!(parse("#1=CARTESIAN_POINT('',(0.,0.,0.));#1=CARTESIAN_POINT('',(0.,0.,0.));").is_err());
    let entities = parse("#1=PRODUCT('',#2);#2=PRODUCT('',#1);").unwrap();
    assert!(reachable(&entities, &[1]).is_err());
    let model = freeform_cuboid_solid([0., 0., 0.], [1., 1., 1.]).unwrap();
    let (text, _, _) = export_step_v3(&model).unwrap();
    assert!(import_step_v3(&text.replacen("B_SPLINE_SURFACE_WITH_KNOTS", "PLANE", 1)).is_err());
    assert!(
        import_step_v3(&text.replace(
            "#1=CARTESIAN_POINT",
            "#1=CARTESIAN_POINT('',#999);#65000=CARTESIAN_POINT"
        ))
        .is_err()
    );
}

#[test]
fn parses_self_authored_analytic_and_conversion_fixtures() {
    let tetra =
        include_str!("../../../../tests/fixtures/step-v3/self-authored-analytic-tetra.step");
    let (model, _, report) = import_step_v3(tetra).unwrap();
    assert_eq!(
        (
            model.vertices.len(),
            model.edges.len(),
            model.loops.len(),
            model.faces.len(),
            model.shells.len(),
            model.bodies.len()
        ),
        (4, 6, 4, 4, 1, 1)
    );
    assert!(!report.identity.preserved);
    let (roundtrip, _, _) = export_step_v3(&model).unwrap();
    let (roundtrip, _, _) = import_step_v3(&roundtrip).unwrap();
    roundtrip.validate().unwrap();

    let analytic =
        include_str!("../../../../tests/fixtures/step-v3/self-authored-analytic-units.step");
    let entities = parse(analytic).unwrap();
    let arc = curve(&entities, 20, 3, 1.).unwrap();
    let ellipse = curve(&entities, 21, 3, 1.).unwrap();
    assert_eq!(arc.degree, 2);
    assert_eq!(ellipse.control_points.len(), 9);
    assert_eq!(
        length_scale(&entities, &entities.keys().copied().collect(), true).unwrap(),
        1.
    );

    let inch = include_str!("../../../../tests/fixtures/step-v3/self-authored-inch-chain.stp");
    let entities = parse(inch).unwrap();
    assert!(
        (length_scale(&entities, &entities.keys().copied().collect(), true).unwrap() - 25.4).abs()
            < 1e-12
    );

    let cyclic =
        include_str!("../../../../tests/fixtures/step-v3/self-authored-malformed-cycle.stp");
    let entities = parse(cyclic).unwrap();
    assert!(reachable(&entities, &[1]).is_err());
}

#[test]
fn periodic_analytic_surfaces_have_specific_typed_refusals() {
    for ty in [
        "CYLINDRICAL_SURFACE",
        "CONICAL_SURFACE",
        "SPHERICAL_SURFACE",
        "TOROIDAL_SURFACE",
    ] {
        let text = format!("#1={ty}('',#2,1.);");
        let entities = parse(&text).unwrap();
        let error = surface(&entities, 1, 1.).unwrap_err();
        assert_eq!(error.code, "BREP_STEP_V3_REFUSED");
        assert!(error.message.contains("parameterization"));
    }
}

#[test]
fn v4_maps_finite_analytic_carriers_and_endpoint_point_selectors() {
    let entities=parse("\
#1=CARTESIAN_POINT('',(0.,0.,0.));#2=DIRECTION('',(0.,0.,1.));#3=DIRECTION('',(1.,0.,0.));
#4=AXIS2_PLACEMENT_3D('',#1,#2,#3);#5=CYLINDRICAL_SURFACE('',#4,2.);
#6=CONICAL_SURFACE('',#4,2.,0.2);#7=SPHERICAL_SURFACE('',#4,2.);#8=TOROIDAL_SURFACE('',#4,4.,1.);
#9=CARTESIAN_POINT('',(1.,0.,0.));#10=DIRECTION('',(1.,0.,0.));#11=VECTOR('',#10,1.);
#12=LINE('',#9,#11);#13=CARTESIAN_POINT('',(2.,0.,0.));#14=TRIMMED_CURVE('',#12,(#9),(#13),.T.,.PARAMETER.);
").unwrap();
    for id in 5..=8 {
        let s = surface_v4(&entities, id, 1.).unwrap();
        assert!(
            (s.knots_u[s.knots_u.len() - s.degree_u - 1] - std::f64::consts::TAU).abs() < 1e-12
        );
        s.validate().unwrap();
    }
    let c = curve(&entities, 14, 3, 1.).unwrap();
    assert_eq!(c.control_points[0], vec![1., 0., 0.]);
    assert_eq!(c.control_points[1], vec![2., 0., 0.]);
}

#[test]
fn orphan_transform_does_not_move_direct_geometry() {
    let model = freeform_cuboid_solid([0., 0., 0.], [1., 1., 1.]).unwrap();
    let (text, _, _) = export_step_v3(&model).unwrap();
    let rows = "\
#60000=CARTESIAN_POINT('',(0.,0.,0.));
#60001=CARTESIAN_POINT('',(9.,8.,7.));
#60002=DIRECTION('',(0.,0.,1.));
#60003=DIRECTION('',(1.,0.,0.));
#60004=AXIS2_PLACEMENT_3D('',#60000,#60002,#60003);
#60005=AXIS2_PLACEMENT_3D('',#60001,#60002,#60003);
#60006=ITEM_DEFINED_TRANSFORMATION('orphan','',#60004,#60005);
";
    let with_orphan = text.replacen("ENDSEC;\nEND-ISO", &format!("{rows}ENDSEC;\nEND-ISO"), 1);
    let (back, _, report) = import_step_v3(&with_orphan).unwrap();
    assert_eq!(back.vertices[0].point, model.vertices[0].point);
    assert!(
        report
            .ignored_entities
            .contains(&"ITEM_DEFINED_TRANSFORMATION".into())
    );
}

#[test]
fn only_representation_reachable_rigid_transform_moves_geometry() {
    let model = freeform_cuboid_solid([0., 0., 0.], [1., 1., 1.]).unwrap();
    let (text, _, _) = export_step_v3(&model).unwrap();
    let entities = parse(&text).unwrap();
    let body = entities
        .iter()
        .find_map(|(id, _)| {
            call(&entities, *id)
                .ok()
                .and_then(|(ty, _)| (ty == "MANIFOLD_SOLID_BREP").then_some(*id))
        })
        .unwrap();
    let rows = format!(
        "\
#60000=CARTESIAN_POINT('',(0.,0.,0.));
#60001=CARTESIAN_POINT('',(9.,8.,7.));
#60002=DIRECTION('',(0.,0.,1.));
#60003=DIRECTION('',(1.,0.,0.));
#60004=AXIS2_PLACEMENT_3D('',#60000,#60002,#60003);
#60005=AXIS2_PLACEMENT_3D('',#60001,#60002,#60003);
#60006=ITEM_DEFINED_TRANSFORMATION('reachable','',#60004,#60005);
#60007=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#{body},#60006),#60008);
#60008=GEOMETRIC_REPRESENTATION_CONTEXT(3);
"
    );
    let placed = text.replacen("ENDSEC;\nEND-ISO", &format!("{rows}ENDSEC;\nEND-ISO"), 1);
    let (back, _, _) = import_step_v3(&placed).unwrap();
    for i in 0..3 {
        assert!(
            (back.vertices[0].point[i] - model.vertices[0].point[i] - [9., 8., 7.][i]).abs() < 1e-9
        );
    }

    let nonrigid = placed.replace(
        "ITEM_DEFINED_TRANSFORMATION('reachable','',#60004,#60005)",
        "CARTESIAN_TRANSFORMATION_OPERATOR_3D('',#60002,#60003,#60000,2.,$)",
    );
    assert!(
        import_step_v3(&nonrigid)
            .unwrap_err()
            .message
            .contains("nonuniform")
    );
}

#[test]
fn aggregate_parser_and_graph_budgets_refuse() {
    assert!(
        lex(&" ".repeat(MAX_BYTES + 1))
            .unwrap_err()
            .message
            .contains("16 MiB")
    );
    let nested = format!("#1=PRODUCT('',{});", "(".repeat(MAX_PARSE_DEPTH + 1))
        + &")".repeat(MAX_PARSE_DEPTH + 1);
    assert!(parse(&nested).unwrap_err().message.contains("depth"));
    let mut chain = String::new();
    for i in 1..=MAX_GRAPH_DEPTH + 2 {
        if i == MAX_GRAPH_DEPTH + 2 {
            chain.push_str(&format!("#{i}=PRODUCT('end');"));
        } else {
            chain.push_str(&format!("#{i}=PRODUCT('',#{});", i + 1));
        }
    }
    let entities = parse(&chain).unwrap();
    assert!(
        reachable(&entities, &[1])
            .unwrap_err()
            .message
            .contains("depth")
    );
    assert!(enforce_output_limit(&"x".repeat(MAX_OUTPUT_BYTES)).is_ok());
    assert!(
        enforce_output_limit(&"x".repeat(MAX_OUTPUT_BYTES + 1))
            .unwrap_err()
            .message
            .contains("16 MiB")
    );

    let mut instances = String::new();
    for id in 1..=MAX_INSTANCES + 1 {
        instances.push_str(&format!("#{id}=CARTESIAN_POINT('',(0.,0.,0.));"))
    }
    assert!(parse(&instances).unwrap_err().message.contains(&MAX_INSTANCES.to_string()));
}

#[test]
fn v5_emits_selected_ap242_context_and_roundtrips() {
    let model = freeform_cuboid_solid([0., 0., 0.], [2., 3., 4.]).unwrap();
    let (text, certificate, report) = export_step_v5(&model).unwrap();
    assert_eq!(certificate.capability, STEP_INTERCHANGE_V5_CAPABILITY);
    assert!(text.contains("FILE_NAME("));
    assert!(text.contains("SHAPE_DEFINITION_REPRESENTATION("));
    assert!(text.contains("GLOBAL_UNIT_ASSIGNED_CONTEXT"));
    assert!(!text.contains("B_SPLINE_SURFACE_WITH_KNOTS('',1,1"));
    assert!(report.metadata_loss.is_empty());
    let (back, _, import_report) = import_step_v5(&text).unwrap();
    assert_eq!(
        (
            back.vertices.len(),
            back.edges.len(),
            back.faces.len(),
            back.bodies.len()
        ),
        (8, 12, 6, 1)
    );
    assert!(import_report.identity.preserved);

    let no_selection = text.replace(
        "SHAPE_DEFINITION_REPRESENTATION",
        "PRESENTATION_LAYER_ASSIGNMENT",
    );
    assert!(
        import_step_v5(&no_selection)
            .unwrap_err()
            .message
            .contains("selection")
    );
    let orphan_context = text.replace("GLOBAL_UNIT_ASSIGNED_CONTEXT", "ORPHAN_UNIT_CONTEXT");
    assert!(
        import_step_v5(&orphan_context)
            .unwrap_err()
            .message
            .contains("length unit")
    );
    assert!(import_step_v5("ISO-10303-21;DATA;ENDSEC;END-ISO-10303-21;").is_err());
    assert!(
        import_step_v5(&text.replace(
            "AP242_MANAGED_MODEL_BASED_3D_ENGINEERING",
            "AUTOMOTIVE_DESIGN"
        ))
        .unwrap_err()
        .message
        .contains("AP242")
    );
    assert!(
        import_step_v5(&text.replace(
            "AP242_MANAGED_MODEL_BASED_3D_ENGINEERING",
            "AUTOMOTIVE_DESIGN { 2 1 10303 203 1 1 1 }"
        ))
        .unwrap_err()
        .message
        .contains("AP242")
    );
    let whitespace_header = text
        .replace("FILE_DESCRIPTION(", "file_description \n\t(")
        .replace("FILE_NAME(", "file_name \r\n (")
        .replace("FILE_SCHEMA(", "file_schema \t (")
        .replace(
            "'AP242_MANAGED_MODEL_BASED_3D_ENGINEERING'",
            "'ap242_managed_model_based_3d_engineering_mim_lf { 1 0 10303 442 1 1 4 }'",
        );
    assert_eq!(
        import_step_v5(&whitespace_header).unwrap().0.bodies.len(),
        1
    );
    let qualified_base_schema = text.replace(
        "'AP242_MANAGED_MODEL_BASED_3D_ENGINEERING'",
        "'Ap242_Managed_Model_Based_3d_Engineering { 1 0 10303 442 1 1 4 }'",
    );
    assert_eq!(
        import_step_v5(&qualified_base_schema)
            .unwrap()
            .0
            .bodies
            .len(),
        1
    );
    assert!(
        import_step_v5(&text.replacen("DATA;", "DATA;\nDATA;", 1))
            .unwrap_err()
            .message
            .contains("exactly one DATA")
    );
    let comment_spoof = text.replacen("DATA;", "/*\nDATA;\n*/\nNOT_DATA;", 1);
    assert!(
        import_step_v5(&comment_spoof)
            .unwrap_err()
            .message
            .contains("DATA")
    );
    let string_spoof = text.replace("FILE_SCHEMA((", "NOT_SCHEMA((").replace(
        "OpenSCAD Viewer retained AP242 B-rep",
        "FILE_SCHEMA(('AP242_MANAGED_MODEL_BASED_3D_ENGINEERING'))",
    );
    assert!(
        import_step_v5(&string_spoof)
            .unwrap_err()
            .message
            .contains("HEADER requires")
    );

    let mut rows = data_payload(&text)
        .unwrap()
        .lines()
        .filter(|line| line.starts_with('#'))
        .collect::<Vec<_>>();
    rows.reverse();
    let data_start = text.find("DATA;").unwrap() + 5;
    let data_end = text[data_start..].find("ENDSEC;").unwrap() + data_start;
    let reordered = format!(
        "{}\n{}\n{}",
        &text[..data_start],
        rows.join("\n"),
        &text[data_end..]
    );
    assert_eq!(import_step_v5(&reordered).unwrap().0.bodies.len(), 1);
    let encoded = text.replace("'model.step'", "'\\X2\\006D006F00640065006C\\X0\\.step'");
    assert_eq!(import_step_v5(&encoded).unwrap().0.bodies.len(), 1);

    let metre = text.replace("SI_UNIT(.MILLI.,.METRE.)", "SI_UNIT($,.METRE.)");
    let (metre_model, _, _) = import_step_v5(&metre).unwrap();
    assert!(
        metre_model
            .vertices
            .iter()
            .any(|vertex| vertex.point[0] > 1000.)
    );

    let parsed = parse(&text).unwrap();
    let unit = parsed
        .iter()
        .find_map(|(id, entity)| match &entity.value {
            Value::List(parts)
                if parts
                    .iter()
                    .any(|part| matches!(part,Value::Call(name,_)if name=="SI_UNIT")) =>
            {
                Some(*id)
            }
            _ => None,
        })
        .unwrap();
    let inch_rows = "\
#60000=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT($,.METRE.));
#60001=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(0.0254),#60000);
#60002=(CONVERSION_BASED_UNIT('INCH',#60001)LENGTH_UNIT()NAMED_UNIT(*));
";
    let inch = text
        .replace(
            &format!("GLOBAL_UNIT_ASSIGNED_CONTEXT((#{unit}))"),
            "GLOBAL_UNIT_ASSIGNED_CONTEXT((#60002))",
        )
        .replacen(
            "ENDSEC;\nEND-ISO",
            &format!("{inch_rows}ENDSEC;\nEND-ISO"),
            1,
        );
    let (inch_model, _, _) = import_step_v5(&inch).unwrap();
    assert!(
        inch_model
            .vertices
            .iter()
            .any(|vertex| vertex.point[0] > 50. && vertex.point[0] < 51.)
    );
}

#[test]
fn uncertainty_roundtrip_preserves_model_tolerance() {
    let mut model = freeform_cuboid_solid([0., 0., 0.], [2., 3., 4.]).unwrap();
    model.tolerance_mm = 2.5e-4;
    let (text, _, _) = export_step_v6(&model).unwrap();
    let measure = format!(
        "LENGTH_MEASURE({})",
        format!("{:.17e}", model.tolerance_mm).replace('e', "E")
    );
    assert!(text.contains(&measure));
    let (back, _, _) = import_step_v6(&text).unwrap();
    assert_eq!(back.tolerance_mm, model.tolerance_mm);
    let (reexported, _, _) = export_step_v6(&back).unwrap();
    assert!(reexported.contains(&measure));
}

#[test]
fn uncertainty_uses_its_explicit_inch_unit() {
    let model = freeform_cuboid_solid([0., 0., 0.], [2., 3., 4.]).unwrap();
    let (text, _, _) = export_step_v6(&model).unwrap();
    let parsed = parse(&text).unwrap();
    let unit = parsed
        .iter()
        .find_map(|(id, entity)| match &entity.value {
            Value::List(parts)
                if parts
                    .iter()
                    .any(|part| matches!(part,Value::Call(name,_)if name=="SI_UNIT")) =>
            {
                Some(*id)
            }
            _ => None,
        })
        .unwrap();
    let measure = format!(
        "LENGTH_MEASURE({})",
        format!("{:.17e}", model.tolerance_mm).replace('e', "E")
    );
    let inch_rows = "\
#60000=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT($,.METRE.));
#60001=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(0.0254),#60000);
#60002=(CONVERSION_BASED_UNIT('INCH',#60001)LENGTH_UNIT()NAMED_UNIT(*));
";
    let inch = text
        .replace(
            &format!("GLOBAL_UNIT_ASSIGNED_CONTEXT((#{unit}))"),
            "GLOBAL_UNIT_ASSIGNED_CONTEXT((#60002))",
        )
        .replace(
            &format!(",#{unit},'distance_accuracy_value'"),
            ",#60002,'distance_accuracy_value'",
        )
        .replace(&measure, "LENGTH_MEASURE(0.0001)")
        .replacen(
            "ENDSEC;\nEND-ISO",
            &format!("{inch_rows}ENDSEC;\nEND-ISO"),
            1,
        );
    let (inch_model, _, _) = import_step_v6(&inch).unwrap();
    assert!((inch_model.tolerance_mm - 0.00254).abs() < 1e-15);
}

#[test]
fn missing_uncertainty_uses_the_default_tolerance() {
    let mut model = freeform_cuboid_solid([0., 0., 0.], [1., 1., 1.]).unwrap();
    model.tolerance_mm = 2.5e-4;
    let (text, _, _) = export_step_v6(&model).unwrap();
    let parsed = parse(&text).unwrap();
    let uncertainty = parsed
        .iter()
        .find_map(|(id, entity)| match &entity.value {
            Value::Call(name, _) if name == "UNCERTAINTY_MEASURE_WITH_UNIT" => Some(*id),
            _ => None,
        })
        .unwrap();
    let without = text
        .lines()
        .filter(|line| !line.starts_with(&format!("#{uncertainty}=")))
        .collect::<Vec<_>>()
        .join("\n")
        .replace(
            &format!("GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{uncertainty}))"),
            "",
        );
    assert!(!without.contains("UNCERTAINTY_MEASURE_WITH_UNIT"));
    let (back, _, _) = import_step_v6(&without).unwrap();
    assert_eq!(back.tolerance_mm, DEFAULT_STEP_TOLERANCE_MM);
}

#[test]
fn multiple_uncertainties_select_the_tightest_value() {
    let mut model = freeform_cuboid_solid([0., 0., 0.], [1., 1., 1.]).unwrap();
    model.tolerance_mm = 1e-4;
    let (text, _, _) = export_step_v6(&model).unwrap();
    let parsed = parse(&text).unwrap();
    let (uncertainty, unit) = parsed
        .iter()
        .find_map(|(id, entity)| match &entity.value {
            Value::Call(name, args) if name == "UNCERTAINTY_MEASURE_WITH_UNIT" => {
                Some((*id, one_ref(&args[1], "test uncertainty unit").unwrap()))
            }
            _ => None,
        })
        .unwrap();
    let multiple = text
            .replace(
                &format!("GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{uncertainty}))"),
                &format!("GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{uncertainty},#60000))"),
            )
            .replacen(
                "ENDSEC;\nEND-ISO",
                &format!("#60000=UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(0.00005),#{unit},'distance_accuracy_value','');\nENDSEC;\nEND-ISO"),
                1,
            );
    let (back, _, _) = import_step_v6(&multiple).unwrap();
    assert_eq!(back.tolerance_mm, 0.00005);
}

#[test]
fn invalid_uncertainties_have_typed_refusals() {
    let model = freeform_cuboid_solid([0., 0., 0.], [1., 1., 1.]).unwrap();
    let (text, _, _) = export_step_v6(&model).unwrap();
    let measure = format!(
        "LENGTH_MEASURE({})",
        format!("{:.17e}", model.tolerance_mm).replace('e', "E")
    );
    for invalid in ["-1.E-7", "0.0", "1.0", "1.E9999", "NaN"] {
        let bad = text.replace(&measure, &format!("LENGTH_MEASURE({invalid})"));
        let error = import_step_v6(&bad).unwrap_err();
        assert_eq!(error.code, "BREP_STEP_V3_REFUSED", "value: {invalid}");
    }
}

#[test]
fn v5_uses_rational_complexes_and_oriented_void_shells() {
    let rational = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![1., 0.], vec![1., 1.], vec![0., 1.]],
        weights: vec![1., std::f64::consts::FRAC_1_SQRT_2, 1.],
        periodic: false,
    };
    let mut writer = Writer::new();
    emit_curve_v5(&mut writer, &rational);
    let row = writer.rows.last().unwrap();
    assert!(row.contains("RATIONAL_B_SPLINE_CURVE"));
    assert!(row.contains("B_SPLINE_CURVE_WITH_KNOTS(("));

    let mut model = Model::empty(1e-7).unwrap();
    append(
        &mut model,
        freeform_cuboid_solid([0., 0., 0.], [10., 10., 10.]).unwrap(),
    );
    append(
        &mut model,
        freeform_cuboid_solid([2., 2., 2.], [4., 4., 4.]).unwrap(),
    );
    model.0.bodies = vec![Body {
        outer_shell: 0,
        inner_shells: vec![1],
    }];
    model.rebuild_topology_ids();
    model.validate().unwrap();
    let (text, _, _) = export_step_v5(&model).unwrap();
    let text = text
        .lines()
        .map(|line| {
            if let Some(start) = line.find("'OSCAD_TOPO/4|") {
                let end = line[start + 1..].find('\'').unwrap() + start + 1;
                format!("{}''{}", &line[..start], &line[end + 1..])
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("ORIENTED_CLOSED_SHELL('',*,#"));
    let (back, _, _) = import_step_v5(&text).unwrap();
    assert_eq!(back.bodies[0].inner_shells.len(), 1);
}

#[test]
fn v5_orders_distinct_occurrence_transforms_and_refuses_cycle_or_ambiguity() {
    let model = freeform_cuboid_solid([0., 0., 0.], [1., 1., 1.]).unwrap();
    let (text, _, _) = export_step_v5(&model).unwrap();
    let text = text
        .lines()
        .map(|line| {
            if let Some(start) = line.find("'OSCAD_TOPO/4|") {
                let end = line[start + 1..].find('\'').unwrap() + start + 1;
                format!("{}''{}", &line[..start], &line[end + 1..])
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let entities = parse(&text).unwrap();
    let root = entities
        .iter()
        .find_map(|(id, _)| {
            call(&entities, *id)
                .ok()
                .and_then(|(ty, _)| (ty == "ADVANCED_BREP_SHAPE_REPRESENTATION").then_some(*id))
        })
        .unwrap();
    let (_, root_args) = call(&entities, root).unwrap();
    let body = list(&root_args[1], "items")
        .unwrap()
        .iter()
        .find_map(|value| match value {
            Value::Ref(id) => Some(*id),
            _ => None,
        })
        .unwrap();
    let context = one_ref(&root_args[2], "context").unwrap();
    let rows=format!("\
#60000=CARTESIAN_POINT('',(10.,0.,0.));
#60001=DIRECTION('',(1.,0.,0.));
#60002=DIRECTION('',(0.,1.,0.));
#60003=DIRECTION('',(0.,0.,1.));
#60004=CARTESIAN_TRANSFORMATION_OPERATOR_3D('',#60001,#60002,#60000,1.,#60003);
#60005=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#{body}),#{context});
#60006=(REPRESENTATION_RELATIONSHIP('','',#{root},#60005)REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#60004)SHAPE_REPRESENTATION_RELATIONSHIP());
");
    let placed = text.replacen("ENDSEC;\nEND-ISO", &format!("{rows}ENDSEC;\nEND-ISO"), 1);
    let (back, _, _) = import_step_v5(&placed).unwrap();
    assert_eq!(back.bodies.len(), 2);
    let xs = back
        .vertices
        .iter()
        .map(|vertex| vertex.point[0])
        .collect::<Vec<_>>();
    assert!(xs.iter().any(|x| *x < 2.));
    assert!(xs.iter().any(|x| *x >= 10.));

    let cycle=placed.replacen("ENDSEC;\nEND-ISO",&format!(
            "#60007=(REPRESENTATION_RELATIONSHIP('','',#60005,#{root})REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#60004)SHAPE_REPRESENTATION_RELATIONSHIP());\nENDSEC;\nEND-ISO"),1);
    assert!(
        import_step_v5(&cycle)
            .unwrap_err()
            .message
            .contains("Cycle")
    );
    let ambiguous=placed.replacen("ENDSEC;\nEND-ISO",&format!(
            "#60007=(REPRESENTATION_RELATIONSHIP('','',#{root},#60005)REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#60004)SHAPE_REPRESENTATION_RELATIONSHIP());\nENDSEC;\nEND-ISO"),1);
    assert!(
        import_step_v5(&ambiguous)
            .unwrap_err()
            .message
            .contains("Ambiguous")
    );
}

#[test]
fn v5_roundtrips_rational_analytic_bodies_and_sense_combinations() {
    for model in [
        brep_core::cylinder(2., 3.).unwrap(),
        brep_core::frustum(3., 1., 4.).unwrap(),
        brep_core::torus(4., 1.).unwrap(),
    ] {
        let (text, _, _) = export_step_v5(&model).unwrap();
        assert!(text.contains("RATIONAL_B_SPLINE_"));
        let (back, _, _) = import_step_v5(&text).unwrap();
        assert_eq!(back.bodies.len(), 1);
        assert_eq!(back.faces.len(), model.faces.len());
        back.validate().unwrap();
    }
    let model = brep_core::cylinder(2., 3.).unwrap();
    let (text, _, _) = export_step_v5(&model).unwrap();
    let text = text
        .lines()
        .map(|line| {
            if let Some(start) = line.find("'OSCAD_TOPO/4|") {
                let end = line[start + 1..].find('\'').unwrap() + start + 1;
                format!("{}''{}", &line[..start], &line[end + 1..])
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("ORIENTED_EDGE('',*,*,#") && text.contains(",.F.);"));
    assert!(text.contains("ADVANCED_FACE('',("));
}

fn authored_reversed_cuboid() -> Model {
    brep_core::transform::affine(
        &freeform_cuboid_solid([0., 0., 0.], [2., 3., 4.]).unwrap(),
        [
            [-1., 0., 0., 0.],
            [0., 1., 0., 0.],
            [0., 0., 1., 0.],
            [0., 0., 0., 1.],
        ],
    )
    .unwrap()
}

fn assert_exact_chart_model(actual: &Model, expected: &Model) {
    assert_eq!(actual.0, expected.0, "exact geometry and topology");
    assert_eq!(actual.1.vertices, expected.1.vertices);
    assert_eq!(actual.1.edges, expected.1.edges);
    assert_eq!(actual.1.loops, expected.1.loops);
    assert_eq!(actual.1.faces, expected.1.faces);
    assert_eq!(actual.1.shells, expected.1.shells);
    assert_eq!(actual.1.bodies, expected.1.bodies);
    assert_eq!(actual.1.lineage, expected.1.lineage);
    assert_eq!(actual.1.local_tolerances_mm, expected.1.local_tolerances_mm);
    assert_eq!(actual.1.sewed_edges, expected.1.sewed_edges);
}

#[test]
fn v6_versioned_authored_chart_roundtrips_exact_poles_pcurves_and_topology() {
    let model = authored_reversed_cuboid();
    assert!(model.shells[0].faces.iter().any(|usage| usage.reversed));
    let (text, _, _) = export_step_v6(&model).unwrap();
    let entities = parse(&text).unwrap();
    let faces = entities
        .values()
        .filter_map(|entity| match &entity.value {
            Value::Call(ty, args) if ty == "ADVANCED_FACE" => Some(args),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(faces.len(), model.faces.len());
    for args in faces {
        let payload = name(args).unwrap().strip_prefix("OSCAD_TOPO/4|").unwrap();
        let fields = payload.split('|').collect::<Vec<_>>();
        assert_eq!(fields.len(), 4);
        assert_eq!(fields[0], "face");
        assert_eq!(fields[3], STEP_V6_AUTHORED_CHART_MARKER);
    }
    let (back, _, report) = import_step_v6(&text).unwrap();
    assert!(report.identity.preserved);
    back.validate().unwrap();
    assert_exact_chart_model(&back, &model);
}

#[test]
fn v6_unmarked_legacy_transitional_chart_restores_exact_original_model() {
    let model = authored_reversed_cuboid();
    let mut transitional = canonical_face_senses(&model).unwrap();
    assert!(
        transitional.shells[0]
            .faces
            .iter()
            .all(|usage| !usage.reversed)
    );
    for (target, source) in transitional.shells.iter_mut().zip(&model.shells) {
        for (target, source) in target.faces.iter_mut().zip(&source.faces) {
            target.reversed = source.reversed;
        }
    }
    let (legacy, _, _) = export_step_v6(&transitional).unwrap();
    let legacy = legacy.replace(&format!("|{STEP_V6_AUTHORED_CHART_MARKER}"), "");
    assert!(!legacy.contains(STEP_V6_AUTHORED_CHART_MARKER));
    let entities = parse(&legacy).unwrap();
    assert!(entities.values().any(|entity| match &entity.value {
        Value::Call(ty, args) if ty == "ADVANCED_FACE" => {
            name(args).unwrap().starts_with("OSCAD_TOPO/4|")
                && !boolean(&args[3], "same_sense").unwrap()
        }
        _ => false,
    }));
    let (back, _, report) = import_step_v6(&legacy).unwrap();
    assert!(report.identity.preserved);
    back.validate().unwrap();
    assert_exact_chart_model(&back, &model);
}

#[test]
fn v6_authored_chart_marker_does_not_change_v5_v9_or_external_ap242() {
    let model = authored_reversed_cuboid();
    let canonical = canonical_face_senses(&model).unwrap();

    let (v5, _, _) = export_step_v5(&model).unwrap();
    assert!(!v5.contains(STEP_V6_AUTHORED_CHART_MARKER));
    let (v5_back, _, _) = import_step_v5(&v5).unwrap();
    assert_exact_chart_model(&v5_back, &canonical);

    let (v9, _, _) = export_step_v9(&model).unwrap();
    assert!(!v9.contains(STEP_V6_AUTHORED_CHART_MARKER));
    let (v9_back, _, _) = import_step_v9(&v9).unwrap();
    assert_exact_chart_model(&v9_back, &canonical);

    let (authored, _, _) = export_step_v6(&canonical).unwrap();
    let external = authored.replace("OSCAD_TOPO/4|", "EXTERNAL_STEP|");
    let (external_back, _, report) = import_step_v6(&external).unwrap();
    assert!(!report.identity.preserved);
    external_back.validate().unwrap();
    let external_unmarked = external.replace(&format!("|{STEP_V6_AUTHORED_CHART_MARKER}"), "");
    let (external_unmarked_back, _, _) = import_step_v6(&external_unmarked).unwrap();
    assert_exact_chart_model(&external_back, &external_unmarked_back);
    assert_eq!(
        external_back.0, canonical.0,
        "external AP242 canonical chart"
    );
}

#[test]
fn v6_roundtrips_certified_pole_boundaries() {
    for model in [
        brep_core::sphere(2.).unwrap(),
        brep_core::frustum(2., 0., 3.).unwrap(),
    ] {
        let degenerate = model.edges.iter().filter(|edge| edge.degenerate).count();
        if degenerate > 0 {
            assert!(export_step_v5(&model).is_err())
        }
        let (text, certificate, _) = export_step_v6(&model).unwrap();
        assert_eq!(certificate.capability, STEP_INTERCHANGE_V6_CAPABILITY);
        let (back, _, _) = import_step_v6(&text).unwrap();
        assert_eq!(
            back.edges.iter().filter(|edge| edge.degenerate).count(),
            if model.faces.len() == 8 {
                2
            } else {
                degenerate
            }
        );
        back.validate().unwrap();
    }
    for model in [
        brep_core::cylinder(2., 3.).unwrap(),
        brep_core::frustum(2., 1., 3.).unwrap(),
        brep_core::sphere(2.).unwrap(),
        brep_core::torus(4., 1.).unwrap(),
    ] {
        let (text, _, _) = export_step_v6(&model).unwrap();
        assert!(text.contains("SEAM_CURVE("));
        import_step_v6(&text).unwrap().0.validate().unwrap();
    }
    let mut void_model = Model::empty(1e-7).unwrap();
    append(
        &mut void_model,
        freeform_cuboid_solid([0., 0., 0.], [10., 10., 10.]).unwrap(),
    );
    append(
        &mut void_model,
        freeform_cuboid_solid([2., 2., 2.], [4., 4., 4.]).unwrap(),
    );
    // The inner boundary points into the cavity in material coordinates.
    for usage in &mut void_model.0.shells[1].faces {
        usage.reversed = !usage.reversed;
    }
    void_model.0.bodies = vec![Body {
        outer_shell: 0,
        inner_shells: vec![1],
    }];
    void_model.rebuild_topology_ids();
    void_model.validate().unwrap();
    let (void_text, _, _) = export_step_v6(&void_model).unwrap();
    let restored = import_step_v6(&void_text).unwrap().0;
    let properties = brep_core::analysis::mass_properties(&restored, 1e-8, 400_000).unwrap();
    assert!((properties.signed_volume_mm3 - 992.).abs() < 1e-8);
    let same_oriented = void_text
        .lines()
        .map(|line| {
            let line = if let Some(start) = line.find("'OSCAD_TOPO/4|") {
                let end = line[start + 1..].find('\'').unwrap() + start + 1;
                format!("{}''{}", &line[..start], &line[end + 1..])
            } else {
                line.to_string()
            };
            if line.contains("ORIENTED_CLOSED_SHELL(") {
                line.replacen(",.F.)", ",.T.)", 1)
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(
        import_step_v6(&same_oriented).unwrap().0.bodies[0]
            .inner_shells
            .len(),
        1
    );
}

#[test]
fn v7_requires_whole_domain_boundary_identities_for_periodic_carriers() {
    for model in [
        brep_core::cylinder(2., 3.).unwrap(),
        brep_core::frustum(2., 1., 3.).unwrap(),
        brep_core::sphere(2.).unwrap(),
        brep_core::torus(4., 1.).unwrap(),
    ] {
        let (text, _, _) = export_step_v7(&model).unwrap();
        let (back, import_certificate, _) = import_step_v7(&text).unwrap();
        assert!(
            import_certificate
                .notes
                .contains(&"whole_domain_rational_boundary_and_constant_pole_identity")
        );
        back.validate().unwrap();
    }
}

#[test]
fn v8_carries_whole_domain_regularity_in_the_topology_certificate() {
    let expected = [
        (brep_core::cylinder(2., 3.).unwrap(), "cylinder", 0),
        (brep_core::frustum(2., 1., 3.).unwrap(), "cone", 0),
        (brep_core::frustum(2., 0., 3.).unwrap(), "cone", 1),
        (brep_core::sphere(2.).unwrap(), "sphere", 2),
        (brep_core::torus(4., 1.).unwrap(), "torus", 0),
    ];
    for (model, carrier, collapsed) in expected {
        let (text, export_certificate, _) = export_step_v8(&model).unwrap();
        let row = export_certificate
            .regularity
            .iter()
            .find(|row| row.carrier == carrier)
            .unwrap();
        assert!(row.denominator_lower_bound > 0.);
        assert_eq!(row.collapsed_boundaries.len(), collapsed);
        assert!(row.lifted_periods[0] > 0.);
        if carrier == "torus" {
            assert!(row.lifted_periods[1] > 0.)
        }
        let (back, import_certificate, _) = import_step_v8(&text).unwrap();
        assert_eq!(import_certificate.coupled_sense_cases, 128);
        assert_eq!(
            import_certificate
                .regularity
                .iter()
                .find(|row| row.carrier == carrier)
                .unwrap()
                .identity,
            row.identity
        );
        back.validate().unwrap();
    }
}

fn toggle_first_entity_boolean(text: &str, entity: &str) -> String {
    let mut changed = false;
    text.lines()
        .map(|line| {
            if !changed && line.contains(&format!("={entity}")) {
                changed = true;
                if line.contains(",.T.);") {
                    line.replacen(",.T.);", ",.F.);", 1)
                } else {
                    line.replacen(",.F.);", ",.T.);", 1)
                }
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}
fn reverse_first_shell_members(text: &str) -> String {
    let mut changed = false;
    text.lines()
        .map(|line| {
            if changed || !line.contains("=CLOSED_SHELL") {
                return line.to_string();
            }
            let Some(open) = line.find(",(") else {
                return line.to_string();
            };
            let Some(close) = line[open + 2..].find("))").map(|index| index + open + 2) else {
                return line.to_string();
            };
            let mut members = line[open + 2..close].split(',').collect::<Vec<_>>();
            members.reverse();
            changed = true;
            format!(
                "{}{}{}",
                &line[..open + 2],
                members.join(","),
                &line[close..]
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}
fn reverse_first_seam_pcurves(text: &str) -> String {
    let mut changed = false;
    text.lines()
        .map(|line| {
            if changed || !line.contains("=SEAM_CURVE") {
                return line.to_string();
            }
            let Some(open) = line.find(",(#") else {
                return line.to_string();
            };
            let Some(close) = line[open + 2..].find(')').map(|index| index + open + 2) else {
                return line.to_string();
            };
            let mut members = line[open + 2..close].split(',').collect::<Vec<_>>();
            members.reverse();
            changed = true;
            format!(
                "{}{}{}",
                &line[..open + 2],
                members.join(","),
                &line[close..]
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}
fn topology_signature(model: &Model) -> (usize, usize, usize, usize, usize, usize, Vec<[u64; 3]>) {
    let mut vertices = model
        .vertices
        .iter()
        .map(|vertex| vertex.point.map(f64::to_bits))
        .collect::<Vec<_>>();
    vertices.sort();
    (
        model.vertices.len(),
        model.edges.len(),
        model.loops.len(),
        model.faces.len(),
        model.shells.len(),
        model.bodies.len(),
        vertices,
    )
}

#[test]
fn v8_exhausts_all_coupled_sense_masks_with_equivalence_or_refusal() {
    let mut void_model = Model::empty(1e-7).unwrap();
    append(
        &mut void_model,
        freeform_cuboid_solid([0., 0., 0.], [10., 10., 10.]).unwrap(),
    );
    append(
        &mut void_model,
        freeform_cuboid_solid([2., 2., 2.], [4., 4., 4.]).unwrap(),
    );
    void_model.0.bodies = vec![Body {
        outer_shell: 0,
        inner_shells: vec![1],
    }];
    void_model.rebuild_topology_ids();
    void_model.validate().unwrap();
    let fixtures = [
        brep_core::sphere(2.).unwrap(),
        brep_core::torus(4., 1.).unwrap(),
        void_model,
    ];
    let exported = fixtures
        .iter()
        .map(|model| export_step_v8(model).unwrap().0)
        .collect::<Vec<_>>();
    let baselines = exported
        .iter()
        .map(|text| topology_signature(&import_step_v8(text).unwrap().0))
        .collect::<Vec<_>>();
    let mut refusals = 0usize;
    let mut equivalents = 0usize;
    for mask in 0usize..128 {
        for (fixture, text) in exported.iter().enumerate() {
            let mut candidate = text.clone();
            if mask & 1 != 0 {
                candidate = reverse_first_seam_pcurves(&candidate);
            }
            if mask & 2 != 0 {
                candidate = toggle_first_entity_boolean(&candidate, "EDGE_CURVE")
            }
            if mask & 4 != 0 {
                candidate = toggle_first_entity_boolean(&candidate, "ORIENTED_EDGE")
            }
            if mask & 8 != 0 {
                candidate = toggle_first_entity_boolean(&candidate, "FACE_OUTER_BOUND");
            }
            if mask & 16 != 0 {
                candidate = toggle_first_entity_boolean(&candidate, "ADVANCED_FACE")
            }
            if mask & 32 != 0 {
                candidate = reverse_first_shell_members(&candidate)
            }
            if mask & 64 != 0 {
                candidate = toggle_first_entity_boolean(&candidate, "ORIENTED_CLOSED_SHELL");
            }
            match import_step_v8(&candidate) {
                Ok((model, certificate, _)) => {
                    assert!(certificate.complete);
                    assert_eq!(topology_signature(&model), baselines[fixture]);
                    equivalents += 1;
                }
                Err(_) => refusals += 1,
            }
        }
    }
    assert_eq!(equivalents + refusals, 128 * fixtures.len());
    assert!(equivalents > 0 && refusals > 0);
    println!(
        "step-v8-sense-matrix cases={} equivalents={equivalents} refusals={refusals}",
        128 * fixtures.len()
    );
    let same_sense = toggle_first_entity_boolean(&exported[0], "EDGE_CURVE");
    assert!(
        import_step_v8(&same_sense)
            .unwrap_err()
            .message
            .contains("same_sense")
    );
    let wrong_void = toggle_first_entity_boolean(&exported[2], "ORIENTED_CLOSED_SHELL");
    assert!(
        import_step_v8(&wrong_void)
            .unwrap_err()
            .message
            .contains("must oppose")
    );
}

#[test]
fn v6_applies_nonuniform_occurrence_affine_and_refuses_singular() {
    let model = freeform_cuboid_solid([0., 0., 0.], [1., 1., 1.]).unwrap();
    let (text, _, _) = export_step_v5(&model).unwrap();
    let text = text
        .lines()
        .map(|line| {
            if let Some(start) = line.find("'OSCAD_TOPO/4|") {
                let end = line[start + 1..].find('\'').unwrap() + start + 1;
                format!("{}''{}", &line[..start], &line[end + 1..])
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let entities = parse(data_payload(&text).unwrap()).unwrap();
    let root = entities
        .iter()
        .find_map(|(id, _)| {
            call(&entities, *id)
                .ok()
                .and_then(|(ty, _)| (ty == "ADVANCED_BREP_SHAPE_REPRESENTATION").then_some(*id))
        })
        .unwrap();
    let (_, root_args) = call(&entities, root).unwrap();
    let body = list(&root_args[1], "items")
        .unwrap()
        .iter()
        .find_map(|value| match value {
            Value::Ref(id) => Some(*id),
            _ => None,
        })
        .unwrap();
    let context = one_ref(&root_args[2], "context").unwrap();
    let product_definition = entities
        .iter()
        .find_map(|(id, _)| {
            call(&entities, *id)
                .ok()
                .and_then(|(ty, _)| (ty == "PRODUCT_DEFINITION").then_some(*id))
        })
        .unwrap();
    let (_, definition_args) = call(&entities, product_definition).unwrap();
    let formation = one_ref(&definition_args[2], "formation").unwrap();
    let definition_context = one_ref(&definition_args[3], "definition context").unwrap();
    let rows=format!("\
#61000=CARTESIAN_POINT('',(10.,20.,30.));
#61001=DIRECTION('',(1.,0.,0.));
#61002=DIRECTION('',(0.,1.,0.));
#61003=DIRECTION('',(0.,0.,1.));
#61004=(CARTESIAN_TRANSFORMATION_OPERATOR('',#61001,#61002,#61000,2.)CARTESIAN_TRANSFORMATION_OPERATOR_3D(#61003)CARTESIAN_TRANSFORMATION_OPERATOR_3DNON_UNIFORM(3.,4.)GEOMETRIC_REPRESENTATION_ITEM()REPRESENTATION_ITEM(''));
#61005=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#{body}),#{context});
#61006=(REPRESENTATION_RELATIONSHIP('','',#{root},#61005)REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#61004)SHAPE_REPRESENTATION_RELATIONSHIP());
#61007=PRODUCT_DEFINITION('child','',#{formation},#{definition_context});
#61008=NEXT_ASSEMBLY_USAGE_OCCURRENCE('occ-1','child occurrence','',#{product_definition},#61007,$);
");
    let placed = text.replacen("ENDSEC;\nEND-ISO", &format!("{rows}ENDSEC;\nEND-ISO"), 1);
    assert!(import_step_v5(&placed).is_err());
    let (back, _, report) = import_step_v6(&placed).unwrap();
    assert_eq!(back.bodies.len(), 2);
    assert!(
        back.vertices
            .iter()
            .any(|vertex| vertex.point == [12., 23., 34.])
    );
    assert_eq!(report.definition_identities.len(), 1);
    assert_eq!(report.occurrence_identities.len(), 2);
    assert!(
        report
            .product_hierarchy
            .iter()
            .any(|row| row.contains("assembly-use:#61008"))
    );
    let mut rows = data_payload(&placed)
        .unwrap()
        .lines()
        .filter(|line| line.starts_with('#'))
        .collect::<Vec<_>>();
    rows.reverse();
    let data_start = placed.find("DATA;").unwrap() + 5;
    let data_end = placed[data_start..].find("ENDSEC;").unwrap() + data_start;
    let reordered = format!(
        "{}\n{}\n{}",
        &placed[..data_start],
        rows.join("\n"),
        &placed[data_end..]
    );
    let (_, _, reordered_report) = import_step_v6(&reordered).unwrap();
    assert_eq!(
        reordered_report.definition_identities,
        report.definition_identities
    );
    assert_eq!(
        reordered_report.occurrence_identities,
        report.occurrence_identities
    );
    let singular = placed.replace(
        "CARTESIAN_TRANSFORMATION_OPERATOR_3DNON_UNIFORM(3.,4.)",
        "CARTESIAN_TRANSFORMATION_OPERATOR_3DNON_UNIFORM(0.,4.)",
    );
    assert!(
        import_step_v6(&singular)
            .unwrap_err()
            .message
            .contains("positive")
    );
    let skewed = placed.replace(
        "#61002=DIRECTION('',(0.,1.,0.));",
        "#61002=DIRECTION('',(1.,1.,0.));",
    );
    assert!(
        import_step_v6(&skewed)
            .unwrap_err()
            .message
            .contains("non-orthogonal")
    );
    let (sheared, shear_certificate, shear_report) = import_step_v9(&skewed).unwrap();
    assert_eq!(shear_certificate.capability, STEP_INTERCHANGE_V9_CAPABILITY);
    assert_eq!(sheared.bodies.len(), 2);
    assert!(!shear_report.identity.preserved);
    let reflected = placed.replace(
        "#61003=DIRECTION('',(0.,0.,1.));",
        "#61003=DIRECTION('',(0.,0.,-1.));",
    );
    let (reflected, _, _) = import_step_v9(&reflected).unwrap();
    assert!(
        reflected
            .shells
            .iter()
            .flat_map(|shell| &shell.faces)
            .any(|usage| usage.reversed)
    );
    assert!(
        import_step_v9(&singular)
            .unwrap_err()
            .message
            .contains("nonzero")
    );
}

#[test]
fn v6_exact_and_plus_one_resource_boundaries() {
    assert!(lex(&" ".repeat(MAX_BYTES)).is_ok());
    assert!(lex(&" ".repeat(MAX_BYTES + 1)).is_err());
    assert!(enforce_output_limit(&"é".repeat(MAX_OUTPUT_BYTES / 2)).is_ok());
    assert!(enforce_output_limit(&("é".repeat(MAX_OUTPUT_BYTES / 2) + "a")).is_err());
    assert!(
        parse(&format!(
            "#1=PRODUCT('',{});",
            "(".repeat(MAX_PARSE_DEPTH) + &")".repeat(MAX_PARSE_DEPTH)
        ))
        .is_ok()
    );
    assert!(
        parse(&format!(
            "#1=PRODUCT('',{});",
            "(".repeat(MAX_PARSE_DEPTH + 1) + &")".repeat(MAX_PARSE_DEPTH + 1)
        ))
        .is_err()
    );
    let exact = (1..=MAX_INSTANCES)
        .map(|id| format!("#{id}=CARTESIAN_POINT('',(0.,0.,0.));"))
        .collect::<String>();
    assert_eq!(parse(&exact).unwrap().len(), MAX_INSTANCES);
    assert!(
        parse(&(exact + &format!("#{}=CARTESIAN_POINT('',(0.,0.,0.));", MAX_INSTANCES + 1)))
            .is_err()
    );
    let graph = (1..=MAX_GRAPH_DEPTH + 1)
        .map(|id| {
            if id == MAX_GRAPH_DEPTH + 1 {
                format!("#{id}=PRODUCT('end');")
            } else {
                format!("#{id}=PRODUCT('',#{});", id + 1)
            }
        })
        .collect::<String>();
    assert_eq!(
        reachable(&parse(&graph).unwrap(), &[1]).unwrap().len(),
        MAX_GRAPH_DEPTH + 1
    );
    let graph_plus = graph.replace(
        &format!("#{}=PRODUCT('end');", MAX_GRAPH_DEPTH + 1),
        &format!(
            "#{}=PRODUCT('',#{});#{}=PRODUCT('end');",
            MAX_GRAPH_DEPTH + 1,
            MAX_GRAPH_DEPTH + 2,
            MAX_GRAPH_DEPTH + 2
        ),
    );
    assert!(reachable(&parse(&graph_plus).unwrap(), &[1]).is_err());

    let units=(0..8).map(|index|format!("#{}=(CONVERSION_BASED_UNIT('u',#{})LENGTH_UNIT()NAMED_UNIT(*));#{}=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.),#{});",
            100+2*index,101+2*index,101+2*index,if index==7{200}else{102+2*index})).collect::<String>()
            +"#200=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT($,.METRE.));";
    let parsed = parse(&units).unwrap();
    assert_eq!(
        unit_scale(&parsed, 100, 0, &mut BTreeSet::new()).unwrap(),
        1000.
    );
    let unit_plus=units.replace("#200=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT($,.METRE.));",
            "#200=(CONVERSION_BASED_UNIT('u',#201)LENGTH_UNIT()NAMED_UNIT(*));#201=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.),#202);#202=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT($,.METRE.));");
    assert!(unit_scale(&parse(&unit_plus).unwrap(), 100, 0, &mut BTreeSet::new()).is_err());

    let placement_graph = |depth: usize| {
        let mut text="#1=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));#2=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#1))REPRESENTATION_CONTEXT('','3D'));#3=CARTESIAN_POINT('',(0.,0.,0.));#4=CARTESIAN_TRANSFORMATION_OPERATOR_3D('',$,$,#3,1.,$);".to_string();
        for index in 0..=depth {
            let id = 1000 + index;
            text.push_str(&format!(
                "#{id}=ADVANCED_BREP_SHAPE_REPRESENTATION('',{},#2);",
                if index == depth { "(#900)" } else { "()" }
            ));
            if index < depth {
                text.push_str(&format!("#{}=(REPRESENTATION_RELATIONSHIP('','',#{id},#{})REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#4)SHAPE_REPRESENTATION_RELATIONSHIP());",2000+index,id+1))
            }
        }
        text.push_str("#900=MANIFOLD_SOLID_BREP();");
        parse(&text).unwrap()
    };
    assert_eq!(
        representation_occurrences(&placement_graph(32), &[1000], true, false, false)
            .unwrap()
            .len(),
        1
    );
    assert!(representation_occurrences(&placement_graph(33), &[1000], true, false, false).is_err());
    let occurrence_graph = |children: usize| {
        let mut text="#1=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));#2=(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNIT_ASSIGNED_CONTEXT((#1))REPRESENTATION_CONTEXT('','3D'));#3=MANIFOLD_SOLID_BREP();#4=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#3),#2);#5=ADVANCED_BREP_SHAPE_REPRESENTATION('',(#3),#2);".to_string();
        for index in 0..children {
            text.push_str(&format!("#{}=CARTESIAN_POINT('',({index}.,0.,0.));#{}=CARTESIAN_TRANSFORMATION_OPERATOR_3D('',$,$,#{},1.,$);#{}=(REPRESENTATION_RELATIONSHIP('','',#4,#5)REPRESENTATION_RELATIONSHIP_WITH_TRANSFORMATION(#{})SHAPE_REPRESENTATION_RELATIONSHIP());",
                    1000+index*3,1001+index*3,1000+index*3,1002+index*3,1001+index*3));
        }
        parse(&text).unwrap()
    };
    assert_eq!(
        representation_occurrences(
            &occurrence_graph(MAX_OCCURRENCES - 1),
            &[4],
            true,
            false,
            false
        )
        .unwrap()
        .len(),
        MAX_OCCURRENCES
    );
    assert!(
        representation_occurrences(&occurrence_graph(MAX_OCCURRENCES), &[4], true, false, false)
            .is_err()
    );
}

#[test]
fn v6_exhausts_valid_edge_oriented_bound_face_and_void_senses() {
    fn exchange(header: &str, entities: &BTreeMap<usize, Entity>) -> String {
        let start = header.find("DATA;").unwrap() + 5;
        let end = header[start..].find("ENDSEC;").unwrap() + start;
        let rows = entities
            .iter()
            .map(|(id, entity)| format!("#{id}={};", render_entity_value(&entity.value)))
            .collect::<Vec<_>>()
            .join("\n");
        format!("{}\n{}\n{}", &header[..start], rows, &header[end..])
    }
    fn reverse_curve(entities: &mut BTreeMap<usize, Entity>, id: usize) {
        let entity = entities.get_mut(&id).unwrap();
        let reverse_list = |value: &mut Value| {
            if let Value::List(items) = value {
                items.reverse()
            }
        };
        match &mut entity.value {
            Value::Call(name, args) if name == "B_SPLINE_CURVE_WITH_KNOTS" => {
                reverse_list(&mut args[2]);
                reverse_list(&mut args[6]);
                reverse_list(&mut args[7]);
                if let Value::List(knots) = &mut args[7] {
                    let values = knots
                        .iter()
                        .map(|value| number(value, "knot").unwrap())
                        .collect::<Vec<_>>();
                    let sum = values[0] + values[values.len() - 1];
                    for (value, next) in knots.iter_mut().zip(values) {
                        *value = Value::Number(sum - next)
                    }
                }
            }
            Value::List(parts) => {
                for part in parts {
                    if let Value::Call(name, args) = part {
                        if name == "B_SPLINE_CURVE" {
                            reverse_list(&mut args[1])
                        }
                        if name == "B_SPLINE_CURVE_WITH_KNOTS" {
                            reverse_list(&mut args[0]);
                            if let Value::List(knots) = &mut args[1] {
                                let values = knots
                                    .iter()
                                    .map(|value| number(value, "knot").unwrap())
                                    .collect::<Vec<_>>();
                                let sum = values[0] + values[values.len() - 1];
                                knots.reverse();
                                for value in knots {
                                    if let Value::Number(knot) = value {
                                        *knot = sum - *knot
                                    }
                                }
                            }
                        }
                        if name == "RATIONAL_B_SPLINE_CURVE" {
                            reverse_list(&mut args[0])
                        }
                    }
                }
            }
            _ => panic!("unexpected curve entity"),
        }
    }
    fn pcurve_curve(entities: &BTreeMap<usize, Entity>, pcurve: usize) -> usize {
        let reference =
            one_ref(&call(entities, pcurve).unwrap().1[2], "reference_to_curve").unwrap();
        let (ty, args) = call(entities, reference).unwrap();
        if ty == "DEFINITIONAL_REPRESENTATION" {
            one_ref(&list(&args[1], "items").unwrap()[0], "curve").unwrap()
        } else {
            reference
        }
    }
    fn reverse_loop_encoding(
        variant: &mut BTreeMap<usize, Entity>,
        loop_id: usize,
        surface: usize,
    ) {
        let members = {
            let Value::Call(_, args) = &mut variant.get_mut(&loop_id).unwrap().value else {
                unreachable!()
            };
            let Value::List(members) = &mut args[1] else {
                unreachable!()
            };
            members.reverse();
            members
                .iter()
                .map(|value| one_ref(value, "oriented").unwrap())
                .collect::<Vec<_>>()
        };
        for oriented in members {
            let edge = {
                let Value::Call(_, args) = &mut variant.get_mut(&oriented).unwrap().value else {
                    unreachable!()
                };
                args[4] = Value::Enum(
                    if boolean(&args[4], "orientation").unwrap() {
                        "F"
                    } else {
                        "T"
                    }
                    .into(),
                );
                one_ref(&args[3], "edge").unwrap()
            };
            let geometry = one_ref(&call(variant, edge).unwrap().1[3], "geometry").unwrap();
            let pcurve = list(&call(variant, geometry).unwrap().1[2], "pcurves")
                .unwrap()
                .iter()
                .find_map(|value| {
                    let id = one_ref(value, "pcurve").ok()?;
                    let args = call(variant, id).ok()?.1;
                    (one_ref(&args[1], "surface").ok() == Some(surface)).then_some(id)
                })
                .unwrap();
            let curve = pcurve_curve(variant, pcurve);
            reverse_curve(variant, curve);
        }
    }
    let model = freeform_cuboid_solid([0., 0., 0.], [2., 3., 4.]).unwrap();
    let (base, _, _) = export_step_v6(&model).unwrap();
    let base = base
        .lines()
        .map(|line| {
            if let Some(start) = line.find("'OSCAD_TOPO/4|") {
                let end = line[start + 1..].find('\'').unwrap() + start + 1;
                format!("{}''{}", &line[..start], &line[end + 1..])
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let entities = parse(data_payload(&base).unwrap()).unwrap();
    let edge_ids = entities
        .keys()
        .filter_map(|id| {
            call(&entities, *id)
                .ok()
                .and_then(|(ty, _)| (ty == "EDGE_CURVE").then_some(*id))
        })
        .collect::<Vec<_>>();
    for edge_id in edge_ids {
        let mut variant = entities.clone();
        let geometry = {
            let Value::Call(_, args) = &mut variant.get_mut(&edge_id).unwrap().value else {
                unreachable!()
            };
            args[4] = Value::Enum("F".into());
            one_ref(&args[3], "geometry").unwrap()
        };
        let (curve3, pcurves) = {
            let (_, args) = call(&variant, geometry).unwrap();
            (
                one_ref(&args[1], "curve").unwrap(),
                list(&args[2], "pcurves")
                    .unwrap()
                    .iter()
                    .map(|value| one_ref(value, "pcurve").unwrap())
                    .collect::<Vec<_>>(),
            )
        };
        reverse_curve(&mut variant, curve3);
        let mut reversed_pcurves = BTreeSet::new();
        for pcurve in pcurves {
            let curve = pcurve_curve(&variant, pcurve);
            if reversed_pcurves.insert(curve) {
                reverse_curve(&mut variant, curve)
            }
        }
        assert!(
            import_step_v6(&exchange(&base, &variant)).is_ok(),
            "edge #{edge_id}"
        );
    }
    let loop_ids = entities
        .keys()
        .filter_map(|id| {
            call(&entities, *id)
                .ok()
                .and_then(|(ty, _)| (ty == "EDGE_LOOP").then_some(*id))
        })
        .collect::<Vec<_>>();
    for mask in 0..(1usize << loop_ids.len()) {
        let mut variant = entities.clone();
        for (bit, loop_id) in loop_ids.iter().enumerate() {
            if mask & (1 << bit) == 0 {
                continue;
            }
            let bound = variant
                .iter()
                .find_map(|(id, _)| {
                    call(&variant, *id).ok().and_then(|(name, args)| {
                        (matches!(name, "FACE_OUTER_BOUND" | "FACE_BOUND")
                            && one_ref(&args[1], "loop").ok() == Some(*loop_id))
                        .then_some(*id)
                    })
                })
                .unwrap();
            let surface = variant
                .iter()
                .find_map(|(id, _)| {
                    call(&variant, *id).ok().and_then(|(name, args)| {
                        if name != "ADVANCED_FACE" {
                            return None;
                        }
                        list(&args[1], "bounds")
                            .ok()?
                            .iter()
                            .any(|value| one_ref(value, "bound").ok() == Some(bound))
                            .then(|| one_ref(&args[2], "surface").unwrap())
                    })
                })
                .unwrap();
            reverse_loop_encoding(&mut variant, *loop_id, surface);
            let Value::Call(_, args) = &mut variant.get_mut(&bound).unwrap().value else {
                unreachable!()
            };
            args[2] = Value::Enum("F".into());
        }
        if let Err(error) = import_step_v6(&exchange(&base, &variant)) {
            panic!("loop mask {mask}: {}", error.message)
        }
    }
    let face_ids = entities
        .keys()
        .filter_map(|id| {
            call(&entities, *id)
                .ok()
                .and_then(|(ty, _)| (ty == "ADVANCED_FACE").then_some(*id))
        })
        .collect::<Vec<_>>();
    for mask in 0..(1usize << face_ids.len()) {
        let mut variant = entities.clone();
        for (bit, face) in face_ids.iter().enumerate() {
            if mask & (1 << bit) == 0 {
                continue;
            }
            let (_, face_args) = call(&variant, *face).unwrap();
            let surface = one_ref(&face_args[2], "surface").unwrap();
            let loops = list(&face_args[1], "bounds")
                .unwrap()
                .iter()
                .map(|value| {
                    let bound = one_ref(value, "bound").unwrap();
                    one_ref(&call(&variant, bound).unwrap().1[1], "loop").unwrap()
                })
                .collect::<Vec<_>>();
            for loop_id in loops {
                reverse_loop_encoding(&mut variant, loop_id, surface)
            }
            let Value::Call(_, args) = &mut variant.get_mut(face).unwrap().value else {
                unreachable!()
            };
            args[3] = Value::Enum("F".into());
        }
        if let Err(error) = import_step_v6(&exchange(&base, &variant)) {
            panic!("face mask {mask}: {}", error.message)
        }
    }
}

#[test]
fn v9_certifies_interior_point_inverse_and_ambiguity() {
    let curve = Curve {
        degree: 2,
        knots: vec![0., 0., 0., 1., 1., 1.],
        control_points: vec![vec![0., 0., 0.], vec![1., 2., 0.], vec![2., 0., 0.]],
        weights: vec![1., 0.75, 1.],
        periodic: false,
    };
    curve.validate().unwrap();
    let wanted = curve.evaluate(0.37).unwrap().point;
    let parameter = isolate_curve_point(&curve, &wanted).unwrap();
    assert!((parameter - 0.37).abs() < 1e-8);
    assert!(isolate_curve_point(&curve, &[9., 9., 9.]).is_err());
}

#[test]
fn v9_roundtrips_retained_open_shell() {
    let control_points = (0..4)
        .map(|u| {
            (0..4)
                .map(|v| vec![u as f64 / 3., v as f64 / 3., (u * v) as f64 / 90.])
                .collect()
        })
        .collect();
    let surface = Surface {
        degree_u: 3,
        degree_v: 3,
        knots_u: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        knots_v: vec![0., 0., 0., 0., 1., 1., 1., 1.],
        control_points,
        weights: vec![vec![1.; 4]; 4],
        periodic_u: false,
        periodic_v: false,
    };
    let model = crate::bicubic_open_face(surface).unwrap();
    assert!(export_step_v8(&model).is_err());
    let (text, certificate, _) = export_step_v9(&model).unwrap();
    assert_eq!(certificate.capability, STEP_INTERCHANGE_V9_CAPABILITY);
    assert!(text.contains("MANIFOLD_SURFACE_SHAPE_REPRESENTATION"));
    assert!(text.contains("SHELL_BASED_SURFACE_MODEL"));
    let (back, certificate, _) = import_step_v9(&text).unwrap();
    assert_eq!(certificate.capability, STEP_INTERCHANGE_V9_CAPABILITY);
    assert!(back.bodies.is_empty());
    assert_eq!(back.shells.len(), 1);
    assert!(!back.shells[0].closed);
}

#[test]
fn v10_retains_affine_occurrence_graph_and_detects_mutation() {
    let text = include_str!("../../../../tests/fixtures/step-v6/self-authored-ap242-assembly.step");
    let (projection, certificate, document) = import_step_v10(text).unwrap();
    assert_eq!(certificate.capability, STEP_INTERCHANGE_V10_CAPABILITY);
    assert_eq!(projection.bodies.len(), 3);
    assert_eq!(document.definition_identities.len(), 1);
    assert_eq!(document.occurrence_identities.len(), 3);
    assert!(!document.operator_identities.is_empty());
    assert_eq!(export_step_v10(&document).unwrap(), text);
    let mut mutation = document.clone();
    mutation.source = mutation
        .source
        .replacen("2.00000000000000000E0", "2.50000000000000000E0", 1);
    assert!(export_step_v10(&mutation).is_err());
}

#[test]
fn v9_preserves_single_occurrence_topology_metadata() {
    let model = freeform_cuboid_solid([0., 0., 0.], [2., 3., 4.]).unwrap();
    let (text, _, _) = export_step_v9(&model).unwrap();
    let (back, _, report) = import_step_v9(&text).unwrap();
    assert!(report.identity.preserved);
    assert_eq!(report.identity.created_count, 0);
    assert_eq!(report.identity.lost_count, 0);
    let source = value_codec::to_value(&model).unwrap();
    let restored = value_codec::to_value(&back).unwrap();
    for kind in ["vertices", "edges", "loops", "faces", "shells", "bodies"] {
        let mut original_ids = source["topologyIds"][kind]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect::<Vec<_>>();
        let mut restored_ids = restored["topologyIds"][kind]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect::<Vec<_>>();
        original_ids.sort();
        restored_ids.sort();
        assert_eq!(original_ids, restored_ids);
    }
    for (i, id) in source["topologyIds"]["vertices"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        let j = restored["topologyIds"]["vertices"]
            .as_array()
            .unwrap()
            .iter()
            .position(|v| v == id)
            .unwrap();
        assert_eq!(
            source["vertices"][i]["point"],
            restored["vertices"][j]["point"]
        );
    }
}

#[test]
fn actual_ui_step_roundtrip_classifies_oriented_identity_bindings() {
    fn identity_bindings(model: &Model) -> BTreeMap<String, value_codec::Value> {
        let canonical = canonical_face_senses(model).unwrap();
        let value = value_codec::to_value(&canonical).unwrap();
        let mut result = BTreeMap::new();
        for kind in ["vertices", "edges", "loops", "faces", "shells", "bodies"] {
            let ids = value["topologyIds"][kind].as_array().unwrap().clone();
            let mut entities = value[kind].as_array().unwrap().clone();
            let resolve = |kind: &str, index: &value_codec::Value| {
                let i: usize = value_codec::from_value(index.clone()).unwrap();
                value["topologyIds"][kind][i].clone()
            };
            for entity in &mut entities {
                match kind {
                    "edges" => {
                        for index in entity["vertices"].as_array_mut().unwrap() {
                            *index = resolve("vertices", index);
                        }
                    }
                    "loops" => {
                        for usage in entity["coedges"].as_array_mut().unwrap() {
                            usage["edge"] = resolve("edges", &usage["edge"]);
                        }
                    }
                    "faces" => {
                        entity["outer"] = resolve("loops", &entity["outer"]);
                        for index in entity["holes"].as_array_mut().unwrap() {
                            *index = resolve("loops", index);
                        }
                    }
                    "shells" => {
                        for usage in entity["faces"].as_array_mut().unwrap() {
                            usage["face"] = resolve("faces", &usage["face"]);
                        }
                    }
                    "bodies" => {
                        entity["outerShell"] = resolve("shells", &entity["outerShell"]);
                        for index in entity["innerShells"].as_array_mut().unwrap() {
                            *index = resolve("shells", index);
                        }
                    }
                    _ => {}
                }
            }
            assert_eq!(ids.len(), entities.len());
            for (id, entity) in ids.iter().zip(entities) {
                assert!(
                    result
                        .insert(id.as_str().unwrap().to_string(), entity)
                        .is_none()
                );
            }
        }
        result
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/qualification/cad-mixed-ui-step-roundtrip-2026-10-10");
    for name in ["bracket", "flange", "enclosure"] {
        let text =
            std::fs::read_to_string(root.join(format!("{name}-step-roundtrip.json"))).unwrap();
        let doc: value_codec::Value = value_codec::from_str(&text).unwrap();
        let bodies = doc["bodies"].as_array().unwrap();
        let source: Model = value_codec::from_value(
            bodies
                .iter()
                .find(|b| b["id"].as_str() == Some(name))
                .unwrap()["brep"]
                .clone(),
        )
        .unwrap();
        let imported: Model = value_codec::from_value(
            bodies
                .iter()
                .find(|b| b["name"].as_str() == Some("Retained AP242 STEP"))
                .unwrap()["brep"]
                .clone(),
        )
        .unwrap();
        let a = identity_bindings(&source);
        let b = identity_bindings(&imported);
        assert_eq!(
            a.keys().collect::<Vec<_>>(),
            b.keys().collect::<Vec<_>>(),
            "{name}: identity sets"
        );
        let mismatches = a
            .iter()
            .filter(|(id, entity)| **entity != b[*id])
            .map(|(id, _)| id.clone())
            .collect::<Vec<_>>();
        let exact = mismatches.is_empty();
        eprintln!("oriented identity bindings {name}: exact={exact} unsupported={mismatches:?}");
        let source_canonical = canonical_face_senses(&source).unwrap();
        let imported_canonical = canonical_face_senses(&imported).unwrap();
        let mut planar_faces = BTreeSet::new();
        for (id, entity) in &a {
            if entity == &b[id] || !id.starts_with("f:") {
                continue;
            }
            let surface_a: Surface = value_codec::from_value(entity["surface"].clone()).unwrap();
            let surface_b: Surface = value_codec::from_value(b[id]["surface"].clone()).unwrap();
            let (pa, _) = brep_core::material_wall_coverage::plane(&surface_a, 100000);
            let (pb, _) = brep_core::material_wall_coverage::plane(&surface_b, 100000);
            assert!(
                pa.zip(pb)
                    .is_some_and(|(pa, pb)| brep_core::material_wall_coverage::same_plane(pa, pb)),
                "{name}: unmatched nonplanar support {id}"
            );
            assert_eq!(entity["outer"], b[id]["outer"]);
            assert_eq!(entity["holes"], b[id]["holes"]);
            planar_faces.insert(id.clone());
        }
        fn cycle(value: &value_codec::Value) -> Vec<(String, bool)> {
            let mut edges = value["coedges"]
                .as_array()
                .unwrap()
                .iter()
                .map(|c| {
                    (
                        c["edge"].as_str().unwrap().to_string(),
                        c["reversed"].as_bool().unwrap(),
                    )
                })
                .collect::<Vec<_>>();
            let best = (0..edges.len())
                .min_by_key(|&i| {
                    (0..edges.len())
                        .map(|j| edges[(i + j) % edges.len()].clone())
                        .collect::<Vec<_>>()
                })
                .unwrap();
            edges.rotate_left(best);
            edges
        }
        for id in &mismatches {
            if id.starts_with("l:") {
                assert!(
                    planar_faces
                        .iter()
                        .any(|face| a[face]["outer"].as_str() == Some(id.as_str())
                            || a[face]["holes"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .any(|hole| hole.as_str() == Some(id.as_str()))),
                    "loop mismatch outside qualified plane"
                );
                assert_eq!(
                    cycle(&a[id]),
                    cycle(&b[id]),
                    "{name}: oriented edge cycle {id}"
                );
            } else {
                assert!(planar_faces.contains(id), "unqualified binding {id}");
            }
        }
        // Both trim graphs must independently bind their entire pcurves
        // to the same exact 3D edges before planar winding can identify the
        // retained region. This is not a sampled UV comparison.
        certify_step_v8_topology(&source_canonical).unwrap();
        certify_step_v8_topology(&imported_canonical).unwrap();
        if name == "flange" {
            let face_id = planar_faces.iter().next().unwrap();
            let face_index = imported_canonical
                .1
                .faces
                .iter()
                .position(|id| id.to_string() == *face_id)
                .unwrap();
            let surface = &imported_canonical.faces[face_index].surface;
            let mut warped = surface.clone();
            warped.control_points[0][0][2] += 0.25;
            assert!(
                brep_core::material_wall_coverage::plane(&warped, 100000)
                    .0
                    .is_none(),
                "warped support must not inherit a plane proof"
            );
            let mut shifted = surface.clone();
            for row in &mut shifted.control_points {
                for point in row {
                    point[2] += 0.25;
                }
            }
            let (pa, _) = brep_core::material_wall_coverage::plane(surface, 100000);
            let (pb, _) = brep_core::material_wall_coverage::plane(&shifted, 100000);
            assert!(
                !brep_core::material_wall_coverage::same_plane(pa.unwrap(), pb.unwrap()),
                "different planes must refuse"
            );
            let loop_id = a[face_id]["outer"].as_str().unwrap();
            let mut wrong_cycle = b[loop_id].clone();
            let old = wrong_cycle["coedges"][0]["reversed"].as_bool().unwrap();
            wrong_cycle["coedges"][0]["reversed"] = value_codec::json!(!old);
            assert_ne!(
                cycle(&a[loop_id]),
                cycle(&wrong_cycle),
                "same edges with altered winding must refuse"
            );
            let mut wrong_trim = imported_canonical.clone();
            let outer = wrong_trim.faces[face_index].outer;
            wrong_trim.0.loops[outer].coedges[0].pcurve.control_points[0][0] += 0.125;
            assert!(
                certify_step_v8_topology(&wrong_trim).is_err(),
                "altered pcurve must not inherit whole boundary coupling"
            );
        }
        if let Ok(path) = std::env::var("CAD_ORIENTED_IDENTITY_REPORT") {
            let file = std::path::Path::new(&path).join(format!("{name}.json"));
            let report = value_codec::json!({"part":name,"identitySetsPreserved":true,"exactCanonicalBindings":exact,"representationChanges":mismatches,"planarFacesQualified":planar_faces.into_iter().collect::<Vec<_>>(),"orientedBindingsQualified":true,"negativeControls":if name=="flange" {4} else {0},"scope":"exact canonical bindings or exact coplanar supports with identical oriented 3D edge cycles and independently qualified whole pcurve-edge coupling"});
            std::fs::write(file, value_codec::to_string(&report).unwrap()).unwrap();
        }
    }
}

#[test]
fn bspline_surface_five_forms_roundtrip_and_validate() {
    let points = "#2=CARTESIAN_POINT('',(0.,0.,0.));#3=CARTESIAN_POINT('',(0.,1.,0.));#4=CARTESIAN_POINT('',(1.,0.,0.));#5=CARTESIAN_POINT('',(1.,1.,0.));#6=CARTESIAN_POINT('',(2.,0.,1.));#7=CARTESIAN_POINT('',(2.,1.,1.));";
    let net = "((#2,#3),(#4,#5),(#6,#7))";
    let weights = "((1.,2.),(3.,4.),(5.,6.))";
    let explicit = format!(
        "#1=(BOUNDED_SURFACE()B_SPLINE_SURFACE(2,1,{net},.UNSPECIFIED.,.F.,.F.,.F.)B_SPLINE_SURFACE_WITH_KNOTS((3,3),(2,2),(0.,1.),(0.,1.),.UNSPECIFIED.)RATIONAL_B_SPLINE_SURFACE({weights})SURFACE());{points}"
    );
    let implicit = ["UNIFORM_SURFACE", "QUASI_UNIFORM_SURFACE", "BEZIER_SURFACE"].map(|form| {
        format!(
            "#1=(BOUNDED_SURFACE()B_SPLINE_SURFACE(2,1,{net},.UNSPECIFIED.,.F.,.F.,.F.){form}()RATIONAL_B_SPLINE_SURFACE({weights})SURFACE());{points}"
        )
    });
    for (index, text) in std::iter::once(explicit).chain(implicit).enumerate() {
        let entities = parse(&text).unwrap();
        let surface = surface_v5(&entities, 1, 1.).unwrap();
        assert_eq!(
            surface.weights,
            vec![vec![1., 2.], vec![3., 4.], vec![5., 6.]]
        );
        let expected_u: &[f64] = match index {
            0 | 2 | 3 => &[0., 0., 0., 1., 1., 1.],
            1 => &[0., 1., 2., 3., 4., 5.],
            _ => unreachable!(),
        };
        assert_eq!(surface.knots_u, expected_u);
        let expected_v: &[f64] = if index == 1 {
            &[0., 1., 2., 3.]
        } else {
            &[0., 0., 1., 1.]
        };
        assert_eq!(surface.knots_v, expected_v);

        let mut writer = Writer::new();
        let id = emit_surface_source(&mut writer, &surface);
        let canonical = writer
            .rows
            .iter()
            .enumerate()
            .map(|(index, body)| format!("#{}={body};", index + 1))
            .collect::<String>();
        let entities = parse(&canonical).unwrap();
        let roundtrip = surface_v5(&entities, id, 1.).unwrap();
        assert_eq!(roundtrip, surface, "surface form index {index}");
    }
}

#[test]
fn bspline_surface_refuses_bad_bezier_and_knot_budget() {
    let bad_bezier = "#1=(B_SPLINE_SURFACE(1,1,((#2,#3),(#4,#5),(#6,#7)),.UNSPECIFIED.,.F.,.F.,.F.)BEZIER_SURFACE()SURFACE());#2=CARTESIAN_POINT('',(0.,0.,0.));#3=CARTESIAN_POINT('',(0.,1.,0.));#4=CARTESIAN_POINT('',(1.,0.,0.));#5=CARTESIAN_POINT('',(1.,1.,0.));#6=CARTESIAN_POINT('',(2.,0.,0.));#7=CARTESIAN_POINT('',(2.,1.,0.));";
    assert!(
        surface_v5(&parse(bad_bezier).unwrap(), 1, 1.)
            .unwrap_err()
            .message
            .contains("degree+1")
    );
    let oversized = "#1=B_SPLINE_SURFACE_WITH_KNOTS('',1,1,((#2,#3),(#4,#5)),.UNSPECIFIED.,.F.,.F.,.F.,(4097),(2),(0.),(0.,1.),.UNSPECIFIED.);#2=CARTESIAN_POINT('',(0.,0.,0.));#3=CARTESIAN_POINT('',(0.,1.,0.));#4=CARTESIAN_POINT('',(1.,0.,0.));#5=CARTESIAN_POINT('',(1.,1.,0.));";
    assert!(
        surface_v5(&parse(oversized).unwrap(), 1, 1.)
            .unwrap_err()
            .message
            .contains("4096-entry budget")
    );
}

#[test]
fn curve_bounded_surface_requires_face_boundary_agreement() {
    let model = freeform_cuboid_solid([0., 0., 0.], [1., 2., 3.]).unwrap();
    let (text, _, _) = export_step_v5(&model).unwrap();
    let entities = parse(data_payload(&text).unwrap()).unwrap();
    let (face_id, face_args) = entities
        .iter()
        .find_map(|(id, entity)| match &entity.value {
            Value::Call(name, args) if name == "ADVANCED_FACE" => Some((*id, args)),
            _ => None,
        })
        .unwrap();
    let surface_id = one_ref(&face_args[2], "test surface").unwrap();
    let mut boundaries = BTreeSet::new();
    for bound in list(&face_args[1], "test bounds").unwrap() {
        let (_, bound_args) = call(&entities, one_ref(bound, "test bound").unwrap()).unwrap();
        let (_, loop_args) =
            call(&entities, one_ref(&bound_args[1], "test loop").unwrap()).unwrap();
        for oriented in list(&loop_args[1], "test oriented edges").unwrap() {
            let (_, oriented_args) =
                call(&entities, one_ref(oriented, "test oriented").unwrap()).unwrap();
            let (_, edge_args) =
                call(&entities, one_ref(&oriented_args[3], "test edge").unwrap()).unwrap();
            let (_, geometry_args) =
                call(&entities, one_ref(&edge_args[3], "test geometry").unwrap()).unwrap();
            boundaries.insert(one_ref(&geometry_args[1], "test 3D curve").unwrap());
        }
    }
    assert_eq!(boundaries.len(), 4);
    let wrapper_id = entities.keys().max().unwrap() + 1;
    let boundary_refs = boundaries
        .iter()
        .map(|id| format!("#{id}"))
        .collect::<Vec<_>>()
        .join(",");
    let wrapper =
        format!("#{wrapper_id}=CURVE_BOUNDED_SURFACE('',#{surface_id},({boundary_refs}),.T.);\n");
    let wrapped = text
        .lines()
        .map(|line| {
            if line.starts_with(&format!("#{face_id}=ADVANCED_FACE(")) {
                line.replacen(&format!(",#{surface_id},"), &format!(",#{wrapper_id},"), 1)
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        .replace("OSCAD_TOPO/4|", "EXTERNAL_STEP|")
        .replace("ENDSEC;\nEND-ISO", &format!("{wrapper}ENDSEC;\nEND-ISO"));
    let (back, _, _) = import_step_v5(&wrapped).unwrap();
    assert_eq!(back.faces.len(), model.faces.len());
    assert_eq!(back.loops.len(), model.loops.len());

    let reduced_refs = boundaries
        .iter()
        .take(boundaries.len() - 1)
        .map(|id| format!("#{id}"))
        .collect::<Vec<_>>()
        .join(",");
    let mismatched = wrapped.replace(&format!("({boundary_refs})"), &format!("({reduced_refs})"));
    assert!(
        import_step_v5(&mismatched)
            .unwrap_err()
            .message
            .contains("boundaries disagree")
    );
}

fn ap242_direct_line_circle_fixture(model: &Model) -> String {
    let (text, _, _) = export_step_v5(model).unwrap();
    let payload = data_payload(&text).unwrap();
    let mut entities = parse(payload).unwrap();
    let direct_geometry = entities
        .iter()
        .filter_map(|(id, entity)| {
            let Value::Call(name, args) = &entity.value else {
                return None;
            };
            if name != "EDGE_CURVE" {
                return None;
            }
            let Value::Ref(surface_curve) = args[3] else {
                panic!("missing edge geometry")
            };
            let curve = match &entities[&surface_curve].value {
                Value::Call(name, args)
                    if matches!(name.as_str(), "SURFACE_CURVE" | "SEAM_CURVE") =>
                {
                    args[1].clone()
                }
                other => panic!("unexpected surface curve {other:?}"),
            };
            Some((
                *id,
                curve,
                args[1].clone(),
                args[2].clone(),
                args[4].clone(),
            ))
        })
        .collect::<Vec<_>>();
    let converted = direct_geometry.len();
    let mut next = entities.keys().max().unwrap() + 1;
    for (id, curve, start_vertex, end_vertex, sense) in direct_geometry {
        let point_id = |vertex: &Value| {
            let Value::Ref(vertex) = vertex else {
                unreachable!()
            };
            one_ref(&call(&entities, *vertex).unwrap().1[1], "vertex point").unwrap()
        };
        let (start_point, end_point) = if boolean(&sense, "sense").unwrap() {
            (point_id(&start_vertex), point_id(&end_vertex))
        } else {
            (point_id(&end_vertex), point_id(&start_vertex))
        };
        let start = point(&entities, start_point, 3, 1.).unwrap();
        let end = point(&entities, end_point, 3, 1.).unwrap();
        let delta = std::array::from_fn::<_, 3, _>(|axis| end[axis] - start[axis]);
        let length = delta.iter().map(|value| value * value).sum::<f64>().sqrt();
        let direction = next;
        let vector = next + 1;
        next += 2;
        entities.extend(
            parse(&format!(
                "#{direction}=DIRECTION('',({},{},{}));#{vector}=VECTOR('',#{direction},{});",
                delta[0] / length,
                delta[1] / length,
                delta[2] / length,
                length
            ))
            .unwrap(),
        );
        let Value::Ref(curve_id) = curve else {
            unreachable!()
        };
        entities.get_mut(&curve_id).unwrap().value = Value::Call(
            "LINE".into(),
            vec![
                Value::String(String::new()),
                Value::Ref(start_point),
                Value::Ref(vector),
            ],
        );
        let Value::Call(_, args) = &mut entities.get_mut(&id).unwrap().value else {
            unreachable!()
        };
        args[3] = Value::Ref(curve_id);
    }
    assert!(converted > 0);
    entities.retain(|_, entity| !matches!(&entity.value, Value::Call(name, _)
        if matches!(name.as_str(), "SURFACE_CURVE" | "SEAM_CURVE" | "PCURVE" | "DEFINITIONAL_REPRESENTATION")));
    let header = text.split("DATA;").next().unwrap();
    let body = entities
        .iter()
        .map(|(id, entity)| format!("#{id}={};", render_entity_value(&entity.value)))
        .collect::<Vec<_>>()
        .join("\n");
    format!("{header}DATA;\n{body}\nENDSEC;\nEND-ISO-10303-21;")
        .replace("OSCAD_TOPO/4|", "EXTERNAL_STEP|")
}

#[test]
fn v10_ap242_direct_line_circle_uses_vertices_and_certified_pullbacks() {
    let model = freeform_cuboid_solid([0., 0., 0.], [2., 3., 4.]).unwrap();
    let direct = ap242_direct_line_circle_fixture(&model);
    let (back, certificate, _) = import_step_v10(&direct).unwrap();
    back.validate().unwrap();
    assert!(certificate.complete);
    assert_eq!(topology_signature(&back), topology_signature(&model));

    let entities = parse("#1=CARTESIAN_POINT('',(0,0,0));#2=DIRECTION('',(0,0,1));#3=DIRECTION('',(1,0,0));#4=AXIS2_PLACEMENT_3D('',#1,#2,#3);#5=CIRCLE('',#4,1);").unwrap();
    let arc =
        direct_bounded_curve(&entities, 5, &[1., 0., 0.], &[0., 1., 0.], false, true, 1., 0.).unwrap();
    let domain = arc.domain();
    let middle = arc.evaluate((domain[0] + domain[1]) / 2.).unwrap().point;
    assert!((middle[0] - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12);
    assert!((middle[1] - std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12);
    let reverse =
        direct_bounded_curve(&entities, 5, &[1., 0., 0.], &[0., 1., 0.], false, false, 1., 0.).unwrap();
    let reverse_domain = reverse.domain();
    let reverse_middle = reverse
        .evaluate((reverse_domain[0] + reverse_domain[1]) / 2.)
        .unwrap()
        .point;
    assert!((reverse_middle[0] + std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12);
    assert!((reverse_middle[1] + std::f64::consts::FRAC_1_SQRT_2).abs() < 1e-12);
    let full =
        direct_bounded_curve(&entities, 5, &[1., 0., 0.], &[1., 0., 0.], true, true, 1., 0.).unwrap();
    assert_eq!(full.control_points.len(), 9);
    assert!(
        direct_bounded_curve(&entities, 5, &[2., 0., 0.], &[0., 1., 0.], false, true, 1., 0.).is_err()
    );
}

#[test]
fn ap242_direct_edges_refuse_off_curve_vertices_and_non_ap242_route() {
    let model = freeform_cuboid_solid([0., 0., 0.], [2., 3., 4.]).unwrap();
    let direct = ap242_direct_line_circle_fixture(&model);
    assert!(import_step_v3(&direct).is_err());
    let damaged = direct.replacen(
        "(0.00000000000000000E0,0.00000000000000000E0,0.00000000000000000E0)",
        "(99.0000000000000000E0,0.00000000000000000E0,0.00000000000000000E0)",
        1,
    );
    assert!(
        import_step_v10(&damaged)
            .unwrap_err()
            .message
            .contains("not uniquely on LINE")
    );
}

#[test]
fn v10_ap242_direct_line_pullback_moves_closed_seam_seed() {
    let entities = parse("#1=CARTESIAN_POINT('',(-160,45,0));#2=DIRECTION('',(0,0,-1));#3=DIRECTION('',(0.877582561890371,-0.479425538604207,0));#4=AXIS2_PLACEMENT_3D('',#1,#2,#3);#5=CYLINDRICAL_SURFACE('',#4,12.4999999999999);#6=CARTESIAN_POINT('',(-149.03021797637,39.0071807674475,-50));#7=CARTESIAN_POINT('',(-149.03021797637,39.0071807674475,0));#10=DIRECTION('',(0,0,1));#8=VECTOR('',#10,50);#9=LINE('',#6,#8);").unwrap();
    let surface = analytic_surface(
        &entities,
        "CYLINDRICAL_SURFACE",
        &match &entities[&5].value {
            Value::Call(_, a) => a.clone(),
            _ => unreachable!(),
        },
        1.,
    )
    .unwrap();
    let c3 = direct_bounded_curve(
        &entities,
        9,
        &point(&entities, 6, 3, 1.).unwrap(),
        &point(&entities, 7, 3, 1.).unwrap(),
        false,
        true,
        1.,
        0.,
    )
    .unwrap();
    let pcurve = direct_edge_pcurve(&c3, &surface, false, 1e-5).unwrap();
    let midpoint = c3.evaluate(0.5).unwrap().point;
    let uv = pcurve.evaluate(0.5).unwrap().point;
    let lifted = surface.evaluate(uv[0], uv[1]).unwrap().point;
    assert!(
        midpoint
            .iter()
            .zip(lifted)
            .map(|(a, b)| (a - b).abs())
            .fold(0., f64::max)
            < 1e-7
    );
}

/// Shift the first control point of the first B-spline pcurve so that it no
/// longer lies under its 3D edge.
fn corrupt_first_pcurve(text: &str) -> String {
    let entities = parse(data_payload(text).unwrap()).unwrap();
    let call_of = |id: usize| match &entities[&id].value {
        Value::Call(name, args) => (name.clone(), args.clone()),
        _ => panic!("entity #{id} is not a call"),
    };
    let reference = |value: &Value| match value {
        Value::Ref(id) => *id,
        _ => panic!("expected a reference"),
    };
    let point = entities
        .values()
        .find_map(|entity| {
            let Value::Call(name, args) = &entity.value else {
                return None;
            };
            if name != "DEFINITIONAL_REPRESENTATION" {
                return None;
            }
            let Value::List(items) = &args[1] else {
                return None;
            };
            let (curve_type, curve_args) = call_of(reference(&items[0]));
            if curve_type != "B_SPLINE_CURVE_WITH_KNOTS" {
                return None;
            }
            let Value::List(points) = &curve_args[2] else {
                return None;
            };
            Some(reference(&points[0]))
        })
        .expect("fixture has a B-spline pcurve");
    let (_, point_args) = call_of(point);
    let Value::List(coordinates) = &point_args[1] else {
        panic!("pcurve control point has no coordinates");
    };
    let shifted = coordinates
        .iter()
        .map(|value| match value {
            Value::Number(v) => format!("{:?}", v + 0.125),
            Value::Integer(v) => format!("{:?}", *v as f64 + 0.125),
            _ => panic!("non-numeric coordinate"),
        })
        .collect::<Vec<_>>()
        .join(",");
    let marker = format!("#{point}=");
    let start = text.find(&marker).unwrap();
    let end = start + text[start..].find(';').unwrap();
    format!(
        "{}#{point}=CARTESIAN_POINT('',({shifted})){}",
        &text[..start],
        &text[end..]
    )
}

#[test]
fn v10_rebuilds_an_inconsistent_planar_pcurve_from_its_edge_and_v9_still_refuses() {
    let model = freeform_cuboid_solid([0., 0., 0.], [2., 3., 4.]).unwrap();
    let (text, _, _) = export_step_v5(&model).unwrap();
    let (clean, _, _) = import_step_v10(&text).unwrap();
    // External files carry no kernel identity digest over the damaged geometry.
    let text = text.replace("OSCAD_TOPO/4|", "EXTERNAL_STEP|");
    let damaged = corrupt_first_pcurve(&text);
    assert_ne!(damaged, text);
    let error = import_step_v9(&damaged).unwrap_err();
    assert!(error.message.contains("correspondence"), "{}", error.message);
    let (back, certificate, _) = import_step_v10(&damaged).unwrap();
    back.validate().unwrap();
    assert!(certificate.complete);
    assert_eq!(topology_signature(&back), topology_signature(&clean));
    assert_eq!(topology_signature(&back), topology_signature(&model));
}

#[test]
fn planet_gear_step_assembly_retains_one_prototype() {
    let spec = brep_core::GearSpec { teeth: 4, ..Default::default() };
    let assembly = brep_core::gear::planetary_gear_occurrences(&spec, 32, &[0., 180.]).unwrap();
    let text = crate::export_planet_gear_occurrences_step(&assembly).unwrap();
    assert_eq!(text.matches("MANIFOLD_SOLID_BREP(").count(), 1);
    assert_eq!(text.matches("NEXT_ASSEMBLY_USAGE_OCCURRENCE(").count(), 2);
    let (back, _, _) = crate::import_step_v9(&text).unwrap();
    assert_eq!(back.bodies.len(), 2);
    let radius = 18.;
    assert!(back.vertices.iter().any(|vertex| vertex.point[0] > radius));
    assert!(back.vertices.iter().any(|vertex| vertex.point[0] < -radius));
    assert_eq!(back.validate().unwrap().boundary_edge_count, 0);
}

#[test]
fn shared_step_round_trips_explicit_coincident_product_occurrences() {
    let spec = brep_core::GearSpec { teeth: 4, ..Default::default() };
    let planets = brep_core::gear::planetary_gear_occurrences(&spec, 32, &[0., 180.]).unwrap();
    let step = crate::export_planet_gear_occurrences_step(&planets).unwrap();
    let mut assembly = crate::import_step_shared_assembly(&step).unwrap();
    let placement = assembly.occurrences()[0].transform;
    assembly.set_occurrence_placement(1, placement).unwrap();
    let step = crate::export_step_shared_assembly(&assembly).unwrap();
    let back = crate::import_step_shared_assembly(&step).unwrap();
    assert_eq!((back.definitions().len(), back.occurrences().len()), (1, 2));
    assert_eq!(back.occurrences()[0].transform, back.occurrences()[1].transform);
    assert_eq!(back.check_interferences(1).unwrap()[0].1.as_ref().unwrap(), &true);
    let (_, _, report) = crate::import_step_v9(&step).unwrap();
    assert_eq!(report.occurrence_identities.len(), 2);
    assert_ne!(report.occurrence_identities[0], report.occurrence_identities[1]);

    let mut rows = step.lines().filter(|row| row.contains("=CONTEXT_DEPENDENT_SHAPE_REPRESENTATION("));
    let first = rows.next().unwrap();
    let second = rows.next().unwrap();
    let (_, first_shape) = first.split_once(',').unwrap();
    let (second_prefix, _) = second.split_once(',').unwrap();
    let reused = format!("{second_prefix},{first_shape}");
    let invalid = step.replacen(second, &reused, 1);
    assert!(crate::import_step_shared_assembly(&invalid).is_err());
}

fn shared_step_scaled_cube_pair() -> crate::StepSharedAssembly {
    let spec = brep_core::GearSpec { teeth: 4, ..Default::default() };
    let planets = brep_core::gear::planetary_gear_occurrences(&spec, 32, &[0., 180.]).unwrap();
    let step = crate::export_planet_gear_occurrences_step(&planets).unwrap();
    let mut assembly = crate::import_step_shared_assembly(&step).unwrap();
    let solid = brep_core::extrude_polygon(&[[0., 0.], [2., 0.], [2., 2.], [0., 2.]], 0., 2.).unwrap();
    assembly.replace_definition(0, solid).unwrap();
    let identity = [
        [1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ];
    let reflected = [
        [0., -3., 0., 25.], [2., 0., 0., -8.], [0., 0., -4., 40.], [0., 0., 0., 1.],
    ];
    assembly.set_occurrence_placement(0, identity).unwrap();
    assembly.set_occurrence_orthogonal_placement(1, reflected).unwrap();
    let exported = crate::export_step_shared_assembly(&assembly).unwrap();
    crate::import_step_shared_assembly(&exported).unwrap()
}

fn shared_step_admission_policy() -> brep_core::closed_solid::AdmissionPolicy {
    brep_core::closed_solid::AdmissionPolicy {
        tolerance_uv: 1e-8,
        max_linear_cells: 100_000,
        geometry: brep_core::volume_validity::Limits {
            boundary: brep_core::boundary_embedding::Limits {
                exact_work: 1_000_000,
                trim_pairs: 1000,
                trim_cells: 10_000,
                trim_domain_cells: 100_000,
                spans: 100,
                contacts: brep_core::face_contacts::Limits {
                    pairs: 1000,
                    cells: 10_000,
                    domain_cells: 100_000,
                    cells_per_pair: 16,
                    domain_cells_per_pair: 1000,
                },
            },
            nesting_pairs: 100,
            nesting_cells: 10_000,
            nesting_domain_cells: 100_000,
            orientation_cells: 10_000,
            orientation_domain_cells: 100_000,
            orientation_spans: 100,
        },
    }
}

#[test]
fn shared_step_ray_material_multiplicity_detects_overlaps() {
    let mut assembly = shared_step_scaled_cube_pair();
    let placement = |x| [
        [1., 0., 0., x], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ];
    assembly.set_occurrence_placement(1, placement(1.)).unwrap();
    assembly.add_occurrence(0, placement(1.5)).unwrap();
    assembly.add_occurrence(0, placement(10.)).unwrap();
    let policy = shared_step_admission_policy();
    let coverage = |count| assembly.ray_material_coverage_at_least(
        count, [-1., 0.75, 1.25], [1., 0., 0.], 3.75, policy, 100_000, 200_000,
    );
    assert!(coverage(0).is_err());
    for (count, expected) in [(2, [2., 3.75]), (3, [2.5, 3.])] {
        let report = coverage(count).unwrap();
        assert_eq!(report.guaranteed.len(), 1);
        assert_eq!(report.possible.len(), 1);
        let [inner, outer] = [report.guaranteed[0], report.possible[0]];
        assert!(outer[0] <= expected[0] && expected[0] <= inner[0]);
        assert!(inner[1] <= expected[1] && expected[1] <= outer[1]);
        assert!(inner[0] - outer[0] < 1e-6 && outer[1] - inner[1] < 1e-6);
    }
    let beyond = coverage(4).unwrap();
    assert!(beyond.guaranteed.is_empty() && beyond.possible.is_empty());
}

#[test]
fn shared_step_ray_material_coverage_merges_overlapping_placed_solids() {
    let mut assembly = shared_step_scaled_cube_pair();
    let placement = |x| [
        [1., 0., 0., x], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ];
    assembly.set_occurrence_placement(1, placement(1.)).unwrap();
    assembly.add_occurrence(0, placement(5.)).unwrap();
    let policy = shared_step_admission_policy();
    let origin = [-1., 0.75, 1.25];
    let direction = [1., 0., 0.];
    let coverage = assembly.ray_material_coverage(origin, direction, 7., policy, 100_000, 200_000).unwrap();
    assert_eq!(coverage.guaranteed.len(), 2);
    assert_eq!(coverage.possible.len(), 2);
    for ((inner, outer), expected) in coverage.guaranteed.into_iter().zip(coverage.possible)
        .zip([[1., 4.], [6., 7.]])
    {
        assert!(outer[0] <= expected[0] && expected[0] <= inner[0]);
        assert!(inner[1] <= expected[1] && expected[1] <= outer[1]);
        assert!((inner[0] - outer[0]).abs() < 1e-6);
        assert!((outer[1] - inner[1]).abs() < 1e-6);
    }
    let short = assembly.ray_material_coverage(origin, direction, 0.5, policy, 1, 1).unwrap();
    assert!(short.guaranteed.is_empty() && short.possible.is_empty());
    assert!(assembly.ray_material_coverage(origin, direction, 7., policy, 1, 1).is_err());
}

#[test]
fn shared_step_qualifies_placed_occurrence_for_material_queries() {
    let assembly = shared_step_scaled_cube_pair();
    let policy = shared_step_admission_policy();
    assert!(assembly.qualify_occurrence(2, policy).is_err());
    let owned = assembly.qualify_occurrence(1, policy).unwrap();
    let origin = [18., -6., 36.];
    let direction = [1., 0., 0.];
    for (end, expected) in [(3., 2.), (10., 6.)] {
        let [lo, hi] = owned.ray_material_length_mm(origin, direction, end, 100_000, 200_000).unwrap();
        assert!(lo <= expected && expected <= hi);
        assert!(hi - lo < 1e-6);
    }
    owned.reverify().unwrap();
    assert_eq!((assembly.definitions().len(), assembly.occurrences().len()), (1, 2));
}

#[test]
fn shared_step_ray_candidates_filter_diagonal_misses() {
    let mut assembly = shared_step_scaled_cube_pair();
    let identity = assembly.occurrences()[0].transform;
    let mut miss = identity;
    miss[0][3] = 5.;
    miss[1][3] = 10.;
    assembly.set_occurrence_placement(1, miss).unwrap();
    for (origin, direction) in [
        ([-1., -1., 1.], [1., 1., 0.]),
        ([3., 3., 1.], [-1., -1., 0.]),
    ] {
        let candidates = assembly.ray_candidates(origin, direction).unwrap();
        assert_eq!(candidates.len(), 1);
        let (index, [lo, hi]) = candidates[0];
        assert_eq!(index, 0);
        assert!(lo <= 1. && hi >= 3.);
        assert!(1. - lo < 1e-12 && hi - 3. < 1e-12);
    }
    let inside = assembly.ray_candidates([1., 1., 1.], [1., 1., 0.]).unwrap();
    assert_eq!(inside[0].1[0], 0.);
    let corner = assembly.ray_candidates([-1., 1., 1.], [1., 1., 0.]).unwrap();
    assert_eq!(corner.len(), 1);
    assert!(corner[0].1[0] <= 1. && corner[0].1[1] >= 1.);
    assert!(assembly.ray_candidates([0.; 3], [0.; 3]).is_err());
}

#[test]
fn shared_step_nearest_ray_prunes_farther_occurrences_before_budget_exhaustion() {
    let mut assembly = shared_step_scaled_cube_pair();
    let identity = assembly.occurrences()[0].transform;
    let mut farther = identity;
    farther[0][3] = 10.;
    assembly.set_occurrence_placement(0, farther).unwrap();
    assembly.set_occurrence_placement(1, identity).unwrap();
    let origin = [-1., 0.75, 1.25];
    let direction = [1., 0., 0.];
    let near = assembly.extract_occurrences(&[1]).unwrap();
    let baseline = near.ray_crossings(origin, direction, 1e-7, 100_000, 200_000).unwrap();
    let budget = baseline[0].1.as_ref().unwrap();
    let (index, crossing) = assembly.first_ray_crossing(
        origin, direction, 1e-7, budget.cells, budget.domain_cells,
    ).unwrap().unwrap();
    assert_eq!(index, 1);
    assert!(crossing.parameter[0] <= 1. && crossing.parameter[1] >= 1.);
    assembly.add_occurrence(0, identity).unwrap();
    assert!(assembly.first_ray_crossing(
        origin, direction, 1e-7, budget.cells, budget.domain_cells,
    ).is_err());
}

#[test]
fn shared_step_first_ray_crossing_requires_unique_nearest_interval() {
    let mut assembly = shared_step_scaled_cube_pair();
    let identity = assembly.occurrences()[0].transform;
    let mut farther = identity;
    farther[0][3] = 5.;
    assembly.set_occurrence_placement(0, farther).unwrap();
    assembly.set_occurrence_placement(1, identity).unwrap();
    let origin = [-1., 0.75, 1.25];
    let direction = [1., 0., 0.];
    let (index, crossing) = assembly.first_ray_crossing(origin, direction, 1e-7, 100_000, 200_000)
        .unwrap().unwrap();
    assert_eq!(index, 1);
    assert!(crossing.parameter[0] <= 1. && crossing.parameter[1] >= 1.);
    assert!(assembly.first_ray_crossing(origin, direction, 1e-7, 1, 1).is_err());
    assert!(assembly.first_ray_crossing([-1., 3., 1.], direction, 1e-7, 100_000, 200_000)
        .unwrap().is_none());

    assembly.add_occurrence(0, identity).unwrap();
    let error = assembly.first_ray_crossing(origin, direction, 1e-7, 100_000, 200_000).unwrap_err();
    assert!(error.message.contains("ambiguous"));
}

#[test]
fn shared_step_ray_crossings_respect_placements_trims_and_shared_budget() {
    let mut assembly = shared_step_scaled_cube_pair();
    let placement = [
        [0., -3., 0., 25.], [2., 0., 0., 0.], [0., 0., -4., 4.], [0., 0., 0., 1.],
    ];
    assembly.set_occurrence_orthogonal_placement(1, placement).unwrap();
    let distant = [
        [1., 0., 0., 0.], [0., 1., 0., 50.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ];
    assembly.add_occurrence(0, distant).unwrap();
    let origin = [-1., 0.75, 1.25];
    let direction = [1., 0., 0.];
    let reports = assembly.ray_crossings(origin, direction, 1e-7, 100_000, 200_000).unwrap();
    assert_eq!(reports.len(), 2);
    for ((index, report), expected) in reports.iter().zip([[1., 3.], [20., 26.]]) {
        assert!(*index < 2);
        let report = report.as_ref().unwrap();
        assert!(report.unresolved.is_empty(), "{report:?}");
        assert_eq!(report.crossings.len(), 2);
        let mut parameters: Vec<_> = report.crossings.iter().map(|hit| hit.parameter).collect();
        parameters.sort_by(|a, b| a[0].total_cmp(&b[0]));
        for ([lo, hi], expected) in parameters.into_iter().zip(expected) {
            assert!(lo <= expected && expected <= hi, "{lo}..{hi} vs {expected}");
        }
    }

    let limited = assembly.ray_crossings(origin, direction, 1e-7, 1, 1).unwrap();
    assert!(!limited[0].1.as_ref().unwrap().unresolved.is_empty());
    assert!(limited[1].1.is_err());
    assert!(assembly.ray_crossings(origin, [0.; 3], 1e-7, 1, 1).is_err());
}

#[test]
fn shared_step_mass_accounts_for_different_material_densities() {
    let assembly = shared_step_scaled_cube_pair();
    for invalid in [&[0.002][..], &[0.002, f64::NAN], &[0.002, 0.]] {
        assert!(assembly.mass_properties_with_densities(invalid, 1e-8, 100_000).is_err());
    }
    let result = assembly.mass_properties_with_densities(&[0.002, 0.001], 1e-8, 100_000).unwrap();
    let masses = [0.016, 0.192];
    let total = masses[0] + masses[1];
    assert!((result.mass - total).abs() < 1e-12);
    let delta = [21., -7., 35.];
    for (axis, offset) in delta.into_iter().enumerate() {
        assert!((result.centroid[axis] - (1. + masses[1] / total * offset)).abs() < 1e-10);
    }
    let reduced_mass = masses[0] * masses[1] / total;
    let norm_squared: f64 = delta.iter().map(|v| v * v).sum();
    let sides_squared = [36., 16., 64.];
    for i in 0..3 {
        for j in 0..3 {
            let expected = if i == j {
                masses[0] * 8. / 12.
                    + masses[1] * (sides_squared[(i + 1) % 3] + sides_squared[(i + 2) % 3]) / 12.
                    + reduced_mass * (norm_squared - delta[i] * delta[i])
            } else {
                -reduced_mass * delta[i] * delta[j]
            };
            assert!((result.inertia[i][j] - expected).abs() < 1e-9);
        }
    }
}

#[test]
fn shared_step_principal_inertia_recovers_rotated_axes() {
    let mut assembly = shared_step_scaled_cube_pair().extract_occurrences(&[1]).unwrap();
    let placement = [
        [1.2, -2.4, 0., 25.], [1.6, 1.8, 0., -8.], [0., 0., -4., 40.], [0., 0., 0., 1.],
    ];
    assembly.set_occurrence_orthogonal_placement(0, placement).unwrap();
    assert!(assembly.material_principal_inertia(1e-8, 0).is_err());
    let principal = assembly.material_principal_inertia(1e-8, 100_000).unwrap();
    let expected_axes = [[0.6, 0.8, 0.], [-0.8, 0.6, 0.], [0., 0., 1.]];
    for (index, expected) in [1600., 1280., 832.].into_iter().enumerate() {
        assert!((principal.moments_mm5[index] - expected).abs() < 1e-8);
        let dot: f64 = principal.axes[index].iter().zip(expected_axes[index])
            .map(|(a, b)| a * b).sum();
        assert!((dot.abs() - 1.).abs() < 1e-10);
    }
    let [x, y, z] = principal.axes;
    let handedness = (x[1] * y[2] - x[2] * y[1]) * z[0]
        + (x[2] * y[0] - x[0] * y[2]) * z[1]
        + (x[0] * y[1] - x[1] * y[0]) * z[2];
    assert!((handedness - 1.).abs() < 1e-10);
}

#[test]
fn shared_step_material_surface_area_handles_uniform_and_nonuniform_scale() {
    let mut assembly = shared_step_scaled_cube_pair();
    let index = assembly.add_occurrence(0, assembly.occurrences()[0].transform).unwrap();
    let uniform = [
        [2., 0., 0., 100.], [0., 2., 0., 0.], [0., 0., 2., 0.], [0., 0., 0., 1.],
    ];
    assembly.set_occurrence_orthogonal_placement(index, uniform).unwrap();
    assert!(assembly.material_surface_area_mm2(1e-8, 0).is_err());
    let area = assembly.material_surface_area_mm2(1e-8, 100_000).unwrap();
    let expected = 6. * 4. + 2. * (6. * 4. + 6. * 8. + 4. * 8.) + 6. * 16.;
    assert!((area - expected).abs() < 1e-8);
    assert_eq!(assembly.definitions().len(), 1);
}

#[test]
fn shared_step_material_inertia_transforms_second_moments() {
    let assembly = shared_step_scaled_cube_pair();
    assert!(assembly.material_inertia_mm5(1e-8, 0).is_err());
    let inertia = assembly.material_inertia_mm5(1e-8, 100_000).unwrap();
    let delta = [21., -7., 35.];
    let norm_squared: f64 = delta.iter().map(|x| x * x).sum();
    let reduced_volume = 8. * 192. / 200.;
    let local = [6. * 6., 4. * 4., 8. * 8.];
    for i in 0..3 {
        for j in 0..3 {
            let expected = if i == j {
                16. / 3. + 192. / 12. * (local[(i + 1) % 3] + local[(i + 2) % 3])
                    + reduced_volume * (norm_squared - delta[i] * delta[i])
            } else {
                -reduced_volume * delta[i] * delta[j]
            };
            assert!((inertia[i][j] - expected).abs() < 1e-8);
        }
    }
}

#[test]
fn shared_step_material_centroid_weights_reflected_scaled_occurrences() {
    let back = shared_step_scaled_cube_pair();
    assert!(back.material_centroid_mm(1e-8, 0).is_err());
    let center = back.material_centroid_mm(1e-8, 100_000).unwrap();
    let expected = [22., -6., 36.].map(|coordinate| (1. + 24. * coordinate) / 25.);
    for (actual, expected) in center.into_iter().zip(expected) {
        assert!((actual - expected).abs() < 1e-9);
    }
}

#[test]
fn shared_step_material_volume_accounts_for_scale_and_reflection() {
    let spec = brep_core::GearSpec { teeth: 4, ..Default::default() };
    let planets = brep_core::gear::planetary_gear_occurrences(&spec, 32, &[0., 180.]).unwrap();
    let step = crate::export_planet_gear_occurrences_step(&planets).unwrap();
    let mut assembly = crate::import_step_shared_assembly(&step).unwrap();
    let solid = brep_core::extrude_polygon(&[[0., 0.], [2., 0.], [2., 2.], [0., 2.]], 0., 2.).unwrap();
    assembly.replace_definition(0, solid).unwrap();
    let rigid = [
        [1., 0., 0., 4.], [0., 1., 0., -8.], [0., 0., 1., 40.], [0., 0., 0., 1.],
    ];
    let reflected = [
        [0., -3., 0., 4.], [2., 0., 0., -8.], [0., 0., -4., 40.], [0., 0., 0., 1.],
    ];
    assembly.set_occurrence_placement(0, rigid).unwrap();
    assembly.set_occurrence_orthogonal_placement(1, reflected).unwrap();
    let mut overlapping = rigid;
    overlapping[0][3] += 1.;
    assembly.add_occurrence(0, overlapping).unwrap();
    assert!(assembly.material_volume_mm3(1e-8, 0).is_err());
    let exported = crate::export_step_shared_assembly(&assembly).unwrap();
    let back = crate::import_step_shared_assembly(&exported).unwrap();
    assert_eq!(back.definitions().len(), 1);
    assert_eq!(back.occurrences().len(), 3);
    let volume = back.material_volume_mm3(1e-8, 100_000).unwrap();
    assert!((volume - 8. * (1. + 24. + 1.)).abs() < 1e-8);
}

#[test]
fn shared_step_exact_sections_retain_holes_and_exclude_distant_occurrences() {
    let mut assembly = shared_step_scaled_cube_pair().extract_occurrences(&[0]).unwrap();
    let outer = brep_core::cuboid([0.; 3], [4.; 3]).unwrap();
    let inner = brep_core::cuboid([1.; 3], [3.; 3]).unwrap();
    let hollow = brep_core::minkowski3d::curved::certify_enclosed_difference(&outer, &inner, 0)
        .unwrap().into_model();
    assembly.replace_definition(0, hollow).unwrap();
    let mut displaced = assembly.occurrences()[0].transform;
    displaced[2][3] = 10.;
    assembly.add_occurrence(0, displaced).unwrap();
    let policy = shared_step_admission_policy();
    let sections = assembly.exact_polyhedral_sections([0., 0., -1.], -2., policy, 100_000).unwrap();
    assert_eq!(sections.len(), 1);
    assert_eq!(sections[0].0, 0);
    let section = sections[0].1.as_ref().unwrap();
    assert_eq!(section.loops.len(), 2);
    assert!(section.depths.contains(&0) && section.depths.contains(&1));
    assert_eq!(section.area_squared_mm4.to_string(), "144");
    assert!(section.loops.iter().all(|loop_| loop_.points_mm.len() == 4));
    assert!(assembly.exact_polyhedral_sections([0., 0., 1.], 20., policy, 1).unwrap().is_empty());
    assert!(assembly.exact_polyhedral_sections([0.; 3], 0., policy, 1).is_err());
    let limited = assembly.exact_polyhedral_sections([0., 0., 1.], 2., policy, 1).unwrap();
    assert!(limited[0].1.is_err());
}

#[test]
fn shared_step_minimum_clearance_orders_pairs_and_bounds_unchecked_work() {
    let mut assembly = shared_step_scaled_cube_pair();
    let mut shifted = assembly.occurrences()[0].transform;
    shifted[0][3] = 20.;
    assembly.set_occurrence_placement(1, shifted).unwrap();
    shifted[0][3] = 23.;
    assembly.add_occurrence(0, shifted).unwrap();
    let policy = shared_step_admission_policy();
    let limits = brep_core::solid_distance::Limits {
        validity: policy.geometry,
        pairs: 100,
        contact_pairs: 1000,
        cells: 100_000,
        domain_cells: 1_000_000,
    };
    let empty = assembly.extract_occurrences(&[0]).unwrap();
    assert!(empty.minimum_clearance(1e-5, policy.tolerance_uv, limits, 0).unwrap().is_none());
    let unchecked = assembly.minimum_clearance(1e-5, policy.tolerance_uv, limits, 0).unwrap().unwrap();
    assert_eq!(unchecked.checked_pairs, 0);
    assert!(unchecked.upper_bound_mm.is_none() && !unchecked.converged);
    assert!(unchecked.lower_bound_mm <= 1. && 1. - unchecked.lower_bound_mm < 1e-10);

    let checked = assembly.minimum_clearance(1e-5, policy.tolerance_uv, limits, 1).unwrap().unwrap();
    assert_eq!(checked.checked_pairs, 1);
    assert_eq!(checked.upper_bound_pair, Some([1, 2]));
    assert!(checked.lower_bound_mm <= 1. && checked.upper_bound_mm.unwrap() >= 1.);
    assert!(checked.converged && checked.pair_errors.is_empty());
}

#[test]
fn shared_step_batch_clearance_preserves_measurement_and_pair_budget() {
    let mut assembly = shared_step_scaled_cube_pair();
    let mut shifted = assembly.occurrences()[0].transform;
    shifted[0][3] = 5.;
    assembly.set_occurrence_placement(1, shifted).unwrap();
    shifted[0][3] = 50.;
    assembly.add_occurrence(0, shifted).unwrap();
    let policy = shared_step_admission_policy();
    let limits = brep_core::solid_distance::Limits {
        validity: policy.geometry,
        pairs: 100,
        contact_pairs: 1000,
        cells: 100_000,
        domain_cells: 1_000_000,
    };
    let check = |minimum, max_pairs| assembly.check_clearances(
        minimum, 1e-5, policy.tolerance_uv, limits, max_pairs,
    );
    assert!(check(2., 0).unwrap().is_empty());
    assert!(check(4., 0).is_err());
    assert!(check(f64::NAN, 1).is_err());
    let checks = check(4., 1).unwrap();
    assert_eq!(checks.len(), 1);
    assert_eq!(checks[0].0, [0, 1]);
    let report = checks[0].1.as_ref().unwrap();
    assert_eq!(report.status, crate::StepClearanceStatus::BelowMinimum);
    let [lo, hi] = report.measurement.distance_interval_mm.unwrap();
    assert!(lo <= 3. && 3. <= hi);
}

#[test]
fn shared_step_occurrence_clearance_distinguishes_separation_from_containment() {
    let mut assembly = shared_step_scaled_cube_pair();
    let mut shifted = assembly.occurrences()[0].transform;
    shifted[0][3] = 5.;
    assembly.set_occurrence_placement(1, shifted).unwrap();
    let policy = shared_step_admission_policy();
    let limits = brep_core::solid_distance::Limits {
        validity: policy.geometry,
        pairs: 100,
        contact_pairs: 1000,
        cells: 100_000,
        domain_cells: 1_000_000,
    };
    assert!(assembly.occurrence_clearance([0, 2], 1e-5, policy.tolerance_uv, limits).is_err());
    let gap = assembly.occurrence_clearance([0, 1], 1e-5, policy.tolerance_uv, limits).unwrap();
    assert_eq!(gap.material_overlap, Some(false), "{}", gap.reason);
    let [lo, hi] = gap.distance_interval_mm.unwrap();
    assert!(lo <= 3. && 3. <= hi && hi - lo <= 1e-5, "{lo}..{hi}");
    let first = assembly.materialize(0).unwrap();
    let second = assembly.materialize(1).unwrap();
    assert!(gap.separation_witness(&first, &second).is_some());

    let enclosed = [
        [0.5, 0., 0., 0.5], [0., 0.5, 0., 0.5], [0., 0., -0.5, 1.5], [0., 0., 0., 1.],
    ];
    assembly.set_occurrence_orthogonal_placement(1, enclosed).unwrap();
    let contained = assembly.occurrence_clearance([0, 1], 1e-5, policy.tolerance_uv, limits).unwrap();
    assert_eq!(contained.material_overlap, Some(true), "{}", contained.reason);
    assert_eq!(contained.distance_interval_mm, Some([0.; 2]));
}

#[test]
fn shared_step_interference_batch_distinguishes_overlap_and_touching() {
    let spec = brep_core::GearSpec { teeth: 4, ..Default::default() };
    let planets = brep_core::gear::planetary_gear_occurrences(&spec, 32, &[0., 180.]).unwrap();
    let step = crate::export_planet_gear_occurrences_step(&planets).unwrap();
    let mut assembly = crate::import_step_shared_assembly(&step).unwrap();
    let solid = brep_core::extrude_polygon(&[[0., 0.], [2., 0.], [2., 2.], [0., 2.]], 0., 2.).unwrap();
    assembly.replace_definition(0, solid).unwrap();
    let placement = |x| [
        [1., 0., 0., x], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ];
    assembly.set_occurrence_placement(0, placement(0.)).unwrap();
    assembly.set_occurrence_placement(1, placement(1.)).unwrap();
    assembly.add_occurrence(0, placement(3.)).unwrap();
    assembly.add_occurrence(0, placement(10.)).unwrap();

    let error = assembly.check_interferences(1).unwrap_err();
    assert!(error.message.contains("candidate budget"));
    let checked: Vec<_> = assembly.check_interferences(2).unwrap().into_iter()
        .map(|(pair, result)| (pair, result.unwrap())).collect();
    assert_eq!(checked, [([0, 1], true), ([1, 2], false)]);
    assert_eq!((assembly.definitions().len(), assembly.occurrences().len()), (1, 4));
}

#[test]
fn shared_step_intersection_builds_common_material_for_placed_solids() {
    let spec = brep_core::GearSpec { teeth: 4, ..Default::default() };
    let planets = brep_core::gear::planetary_gear_occurrences(&spec, 32, &[0., 180.]).unwrap();
    let step = crate::export_planet_gear_occurrences_step(&planets).unwrap();
    let mut assembly = crate::import_step_shared_assembly(&step).unwrap();
    let solid = brep_core::extrude_polygon(&[[0., 0.], [2., 0.], [2., 2.], [0., 2.]], 0., 2.).unwrap();
    assembly.replace_definition(0, solid).unwrap();
    let placement = |x, y| [
        [1., 0., 0., x], [0., 1., 0., y], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ];
    assembly.set_occurrence_placement(0, placement(0., 0.)).unwrap();
    assembly.set_occurrence_placement(1, placement(1., 0.5)).unwrap();
    assembly.add_occurrence(0, placement(2., 0.)).unwrap();
    assembly.add_occurrence(0, placement(10., 0.)).unwrap();

    let overlap = assembly.intersect_occurrences(0, 1).unwrap();
    assert_eq!(overlap.bodies.len(), 1);
    assert_eq!(overlap.validate().unwrap().boundary_edge_count, 0);
    let mass = brep_core::analysis::mass_properties(&overlap, 1e-8, 100_000).unwrap();
    assert!((mass.signed_volume_mm3 - 3.).abs() < 1e-8);
    for index in [2, 3] {
        assert!(assembly.intersect_occurrences(0, index).unwrap().bodies.is_empty());
    }
    assert!(assembly.intersect_occurrences(0, 4).is_err());
    assert_eq!((assembly.definitions().len(), assembly.occurrences().len()), (1, 4));
}

#[test]
fn shared_step_proximity_candidates_include_touching_and_euclidean_clearance() {
    let spec = brep_core::GearSpec { teeth: 4, ..Default::default() };
    let planets = brep_core::gear::planetary_gear_occurrences(&spec, 32, &[0., 180.]).unwrap();
    let step = crate::export_planet_gear_occurrences_step(&planets).unwrap();
    let mut assembly = crate::import_step_shared_assembly(&step).unwrap();
    let solid = freeform_cuboid_solid([0., 0., 0.], [2., 2., 2.]).unwrap();
    assembly.replace_definition(0, solid).unwrap();
    let placement = |x, y| [
        [1., 0., 0., x], [0., 1., 0., y], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ];
    assembly.set_occurrence_placement(0, placement(0., 0.)).unwrap();
    assembly.set_occurrence_placement(1, placement(2., 0.)).unwrap();
    assembly.add_occurrence(0, placement(5., 3.)).unwrap();
    assembly.add_occurrence(0, placement(100., 0.)).unwrap();
    assert!(assembly.proximity_candidates(f64::NAN).is_err());
    assert!(assembly.proximity_candidates(-1.).is_err());
    assert_eq!(assembly.proximity_candidates(0.).unwrap(), [[0, 1]]);
    assert_eq!(assembly.proximity_candidates(1.1).unwrap(), [[0, 1]]);
    assert_eq!(assembly.proximity_candidates(2_f64.sqrt()).unwrap(), [[0, 1], [1, 2]]);
    assert_eq!(assembly.definitions().len(), 1);
}

#[test]
fn shared_step_bounds_enclose_reflected_solids_and_rational_faces() {
    let spec = brep_core::GearSpec { teeth: 4, ..Default::default() };
    let gears = brep_core::gear::planetary_gear_occurrences(&spec, 32, &[0., 180.]).unwrap();
    let step = crate::export_planet_gear_occurrences_step(&gears).unwrap();
    let mut assembly = crate::import_step_shared_assembly(&step).unwrap();
    let solid = freeform_cuboid_solid([0., 0., 0.], [2., 3., 4.]).unwrap();
    let identity = [
        [1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ];
    let index = assembly.insert_solid(solid, identity).unwrap();
    let placement = [
        [0., -3., 0., 25.], [2., 0., 0., -8.], [0., 0., -4., 40.], [0., 0., 0., 1.],
    ];
    assembly.set_occurrence_orthogonal_placement(index, placement).unwrap();
    let bounds = assembly.occurrence_bounds().unwrap();
    assert_eq!(bounds.len(), 3);
    let expected = [[16., -8., 24.], [25., -4., 40.]];
    for (side, expected) in bounds[index].iter().zip(expected) {
        for (a, b) in side.iter().zip(expected) {
            assert!((a - b).abs() < 1e-10);
        }
    }
    for (index, [lower, upper]) in bounds.into_iter().enumerate() {
        let model = assembly.materialize(index).unwrap();
        assert!(model.vertices.iter().all(|vertex| {
            (0..3).all(|axis| lower[axis] <= vertex.point[axis] && vertex.point[axis] <= upper[axis])
        }));
        for face in &model.faces {
            let surface = &face.surface;
            let u0 = surface.knots_u[surface.degree_u];
            let u1 = surface.knots_u[surface.control_points.len()];
            let v0 = surface.knots_v[surface.degree_v];
            let v1 = surface.knots_v[surface.control_points[0].len()];
            let sample = surface.evaluate((u0 + u1) / 2., (v0 + v1) / 2.).unwrap().point;
            assert!((0..3).all(|axis| lower[axis] - 1e-12 <= sample[axis] && sample[axis] <= upper[axis] + 1e-12));
        }
    }
}

#[test]
fn shared_step_edits_scaled_reflected_placement_without_editing_shared_geometry() {
    let spec = brep_core::GearSpec { teeth: 4, ..Default::default() };
    let gears = brep_core::gear::planetary_gear_occurrences(&spec, 32, &[0., 180.]).unwrap();
    let step = crate::export_planet_gear_occurrences_step(&gears).unwrap();
    let mut assembly = crate::import_step_shared_assembly(&step).unwrap();
    let before = assembly.occurrences().to_vec();
    let placement = [
        [0., -3., 0., 25.],
        [2., 0., 0., -8.],
        [0., 0., -4., 40.],
        [0., 0., 0., 1.],
    ];
    let mut shear = placement;
    shear[1][1] = 1.;
    let mut singular = placement;
    singular[2][2] = 0.;
    for invalid in [shear, singular] {
        assert!(assembly.set_occurrence_orthogonal_placement(1, invalid).is_err());
        assert_eq!(assembly.occurrences()[1].transform, before[1].transform);
    }
    assembly.set_occurrence_orthogonal_placement(1, placement).unwrap();
    let exported = crate::export_step_shared_assembly(&assembly).unwrap();
    let back = crate::import_step_shared_assembly(&exported).unwrap();
    assert_eq!((back.definitions().len(), back.occurrences().len()), (1, 2));
    assert_eq!(back.occurrences()[0].transform, before[0].transform);
    assert_eq!(back.occurrences()[1].transform, placement);
    let model = back.materialize(1).unwrap();
    let [x, y, z] = back.definitions()[0].vertices[0].point;
    for (actual, expected) in model.vertices[0].point.into_iter().zip([25. - 3. * y, 2. * x - 8., 40. - 4. * z]) {
        assert!((actual - expected).abs() < 1e-10);
    }
    assert_eq!(model.validate().unwrap().boundary_edge_count, 0);
}

#[test]
fn shared_step_round_trips_nonuniform_placement() {
    check_shared_step_affine_placement(4.);
}

#[test]
fn shared_step_round_trips_reflected_placement() {
    check_shared_step_affine_placement(-4.);
}

fn check_shared_step_affine_placement(scale_z: f64) {
    let spec = brep_core::GearSpec { teeth: 4, ..Default::default() };
    let gears = brep_core::gear::planetary_gear_occurrences(&spec, 32, &[0., 180.]).unwrap();
    let step = crate::export_planet_gear_occurrences_step(&gears).unwrap();
    let rigid = crate::import_step_shared_assembly(&step).unwrap();
    let mut placements = rigid.occurrences().to_vec();
    for row in &mut placements[0].transform[..3] {
        for (component, scale) in row.iter_mut().zip([2., 3., 4.]) { *component *= scale; }
    }
    let scaled = crate::StepSharedAssembly::from_placed_solids(rigid.definitions().to_vec(), placements).unwrap();
    let affine = crate::export_step_shared_assembly(&scaled).unwrap();
    let fields = affine.split_once("CARTESIAN_TRANSFORMATION_OPERATOR_3DNON_UNIFORM(")
        .unwrap().1.split_once(')').unwrap().0;
    let (sy, sz) = fields.split_once(',').unwrap();
    let signed = if scale_z < 0. { format!("{sy},-{sz}") } else { fields.to_owned() };
    let assembly = crate::import_step_shared_assembly(&affine.replace(
        &format!("3DNON_UNIFORM({fields})"), &format!("3DNON_UNIFORM({signed})"))).unwrap();
    let exported = crate::export_step_shared_assembly(&assembly).unwrap();
    assert_eq!(exported.matches("MANIFOLD_SOLID_BREP(").count(), 1);
    assert_eq!(exported.matches("CARTESIAN_TRANSFORMATION_OPERATOR_3DNON_UNIFORM(").count(), 1);
    let scales = exported.split_once("CARTESIAN_TRANSFORMATION_OPERATOR_3DNON_UNIFORM(")
        .unwrap().1.split_once(')').unwrap().0;
    for scale in scales.split(',') {
        assert!(scale.parse::<f64>().unwrap() > 0.);
    }
    let back = crate::import_step_shared_assembly(&exported).unwrap();
    assert_eq!((back.definitions().len(), back.occurrences().len()), (1, 2));
    for (before, after) in assembly.occurrences().iter().zip(back.occurrences()) {
        assert_eq!(before.definition, after.definition);
        for (expected, actual) in before.transform.iter().flatten().zip(after.transform.iter().flatten()) {
            assert!((expected - actual).abs() < 1e-10);
        }
    }
    let original = rigid.occurrences()[0].transform;
    let model = back.materialize(0).unwrap();
    let [x, y, z] = back.definitions()[0].vertices[0].point;
    let expected = |axis: usize| {
        original[axis][0] * (2. * x) + original[axis][1] * (3. * y)
            + original[axis][2] * (scale_z * z) + original[axis][3]
    };
    for (axis, actual) in model.vertices[0].point.into_iter().enumerate() {
        assert!((actual - expected(axis)).abs() < 1e-10);
    }
    assert_eq!(model.validate().unwrap().boundary_edge_count, 0);
}

#[test]
fn shared_step_round_trips_per_definition_uncertainties() {
    let spec = brep_core::GearSpec { teeth: 4, ..Default::default() };
    let gears = brep_core::gear::planetary_gear_occurrences(&spec, 32, &[0., 180.]).unwrap();
    let step = crate::export_planet_gear_occurrences_step(&gears).unwrap();
    let mut assembly = crate::import_step_shared_assembly(&step).unwrap();
    let mut gear = assembly.definitions()[0].clone();
    gear.tolerance_mm = 2e-6;
    assembly.replace_definition(0, gear).unwrap();
    let mut solid = freeform_cuboid_solid([0., 0., 0.], [2., 3., 4.]).unwrap();
    solid.tolerance_mm = 5e-6;
    let placement = assembly.occurrences()[0].transform;
    assembly.insert_solid(solid, placement).unwrap();
    let step = crate::export_step_shared_assembly(&assembly).unwrap();
    let back = crate::import_step_shared_assembly(&step).unwrap();
    assert_eq!(back.definitions().len(), 2);
    assert_eq!(back.occurrences().len(), 3);
    for (index, tolerance) in [2e-6, 2e-6, 5e-6].into_iter().enumerate() {
        let definition = back.occurrences()[index].definition;
        assert_eq!(back.definitions()[definition].tolerance_mm, tolerance);
        assert_eq!(back.materialize(index).unwrap().tolerance_mm, tolerance);
    }
}

#[test]
fn shared_step_extracts_only_selected_occurrences_and_definitions() {
    let spec = brep_core::GearSpec { teeth: 4, height: 10., ..Default::default() };
    let planets = brep_core::gear::planetary_gear_occurrences(&spec, 32, &[0., 120., 240.]).unwrap();
    let step = crate::export_planet_gear_occurrences_step(&planets).unwrap();
    let mut assembly = crate::import_step_shared_assembly(&step).unwrap();
    let edited = brep_core::gear(&brep_core::GearSpec { height: 12., ..spec }).unwrap();
    assembly.replace_occurrence_geometry(1, edited).unwrap();
    for selection in [&[][..], &[0, 0], &[3]] {
        assert!(assembly.extract_occurrences(selection).is_err());
    }
    let selected = [2, 0];
    let extracted = assembly.extract_occurrences(&selected).unwrap();
    let step = crate::export_step_shared_assembly(&extracted).unwrap();
    assert_eq!(step.matches("MANIFOLD_SOLID_BREP(").count(), 1);
    let back = crate::import_step_shared_assembly(&step).unwrap();
    assert_eq!((back.definitions().len(), back.occurrences().len()), (1, 2));
    for (index, original) in selected.into_iter().enumerate() {
        let occurrence = back.occurrences()[index];
        assert_eq!(occurrence.definition, 0);
        let expected = assembly.occurrences()[original].transform;
        for (actual, expected) in occurrence.transform.iter().flatten().zip(expected.iter().flatten()) {
            assert!((actual - expected).abs() < 1e-10);
        }
        assert_eq!(back.materialize(index).unwrap().validate().unwrap().boundary_edge_count, 0);
    }
    assert_eq!((assembly.definitions().len(), assembly.occurrences().len()), (2, 3));
}

#[test]
fn shared_step_deduplicates_exact_definitions_without_merging_edited_gear() {
    let spec = brep_core::GearSpec { teeth: 4, height: 10., ..Default::default() };
    let planets = brep_core::gear::planetary_gear_occurrences(&spec, 32, &[0., 180.]).unwrap();
    let step = crate::export_planet_gear_occurrences_step(&planets).unwrap();
    let mut assembly = crate::import_step_shared_assembly(&step).unwrap();
    let source = crate::import_step_shared_assembly(&step).unwrap();
    let placement = [
        [1., 0., 0., 0.],
        [0., 1., 0., 0.],
        [0., 0., 1., 40.],
        [0., 0., 0., 1.],
    ];
    assembly.append_assembly(source, placement).unwrap();
    let edited = brep_core::gear(&brep_core::GearSpec { height: 12., ..spec }).unwrap();
    assembly.insert_solid(edited, placement).unwrap();
    let before = assembly.occurrences().to_vec();
    assert_eq!(assembly.deduplicate_definitions(), 1);
    assert_eq!(assembly.deduplicate_definitions(), 0);
    let indices: Vec<_> = assembly.occurrences().iter().map(|item| item.definition).collect();
    assert_eq!(indices, [0, 0, 0, 0, 1]);

    let exported = crate::export_step_shared_assembly(&assembly).unwrap();
    assert_eq!(exported.matches("MANIFOLD_SOLID_BREP(").count(), 2);
    let back = crate::import_step_shared_assembly(&exported).unwrap();
    assert_eq!((back.definitions().len(), back.occurrences().len()), (2, 5));
    for (index, ((after, before), definition)) in back.occurrences().iter()
        .zip(before).zip(indices).enumerate()
    {
        assert_eq!(after.definition, definition);
        for (actual, expected) in after.transform.iter().flatten().zip(before.transform.iter().flatten()) {
            assert!((actual - expected).abs() < 1e-10);
        }
        let model = back.materialize(index).unwrap();
        let top = model.vertices.iter().map(|v| v.point[2]).fold(f64::NEG_INFINITY, f64::max);
        let height = if index == 4 { 12. } else { 10. };
        assert!((top - before.transform[2][3] - height).abs() < 1e-10);
        assert_eq!(model.validate().unwrap().boundary_edge_count, 0);
    }
}

#[test]
fn shared_step_append_assembly_composes_placements_once_per_occurrence() {
    let spec = brep_core::GearSpec { teeth: 4, ..Default::default() };
    let planets = brep_core::gear::planetary_gear_occurrences(&spec, 32, &[0., 180.]).unwrap();
    let step = crate::export_planet_gear_occurrences_step(&planets).unwrap();
    let mut target = crate::import_step_shared_assembly(&step).unwrap();
    let source = crate::import_step_shared_assembly(&step).unwrap();
    let old = source.occurrences().to_vec();
    let placement = [
        [0., -1., 0., 25.],
        [1., 0., 0., -8.],
        [0., 0., 1., 40.],
        [0., 0., 0., 1.],
    ];
    let invalid_source = crate::import_step_shared_assembly(&step).unwrap();
    assert!(target.append_assembly(invalid_source, [[0.; 4]; 4]).is_err());
    assert_eq!((target.definitions().len(), target.occurrences().len()), (1, 2));
    target.append_assembly(source, placement).unwrap();

    let edited = crate::export_step_shared_assembly(&target).unwrap();
    let back = crate::import_step_shared_assembly(&edited).unwrap();
    assert_eq!((back.definitions().len(), back.occurrences().len()), (2, 4));
    for (index, original) in old.into_iter().enumerate() {
        let original_peer = back.occurrences()[index];
        let appended = back.occurrences()[index + 2];
        assert_eq!(original_peer.definition, 0);
        assert_eq!(appended.definition, 1);
        let mut expected = original.transform;
        expected[0] = original.transform[1].map(|value| -value);
        expected[1] = original.transform[0];
        for row in 0..3 {
            expected[row][3] += placement[row][3];
        }
        for (actual, expected) in appended.transform.iter().flatten().zip(expected.iter().flatten()) {
            assert!((actual - expected).abs() < 1e-10);
        }
        for (actual, expected) in original_peer.transform.iter().flatten().zip(original.transform.iter().flatten()) {
            assert!((actual - expected).abs() < 1e-10);
        }
        assert_eq!(back.materialize(index + 2).unwrap().validate().unwrap().boundary_edge_count, 0);
    }
}

#[test]
fn shared_step_insert_solid_preserves_existing_shared_gear() {
    let spec = brep_core::GearSpec { teeth: 4, ..Default::default() };
    let planets = brep_core::gear::planetary_gear_occurrences(&spec, 32, &[0., 180.]).unwrap();
    let step = crate::export_planet_gear_occurrences_step(&planets).unwrap();
    let mut assembly = crate::import_step_shared_assembly(&step).unwrap();
    let solid = freeform_cuboid_solid([0., 0., 0.], [2., 3., 4.]).unwrap();
    let placement = [
        [1., 0., 0., 3.],
        [0., 1., 0., -8.],
        [0., 0., 1., 40.],
        [0., 0., 0., 1.],
    ];
    assert!(assembly.insert_solid(Model::empty(1e-7).unwrap(), placement).is_err());
    assert!(assembly.insert_solid(solid.clone(), [[0.; 4]; 4]).is_err());
    assert_eq!((assembly.definitions().len(), assembly.occurrences().len()), (1, 2));
    assert_eq!(assembly.insert_solid(solid, placement).unwrap(), 2);

    let step = crate::export_step_shared_assembly(&assembly).unwrap();
    let back = crate::import_step_shared_assembly(&step).unwrap();
    assert_eq!((back.definitions().len(), back.occurrences().len()), (2, 3));
    assert_eq!(back.occurrences()[0].definition, back.occurrences()[1].definition);
    assert_ne!(back.occurrences()[0].definition, back.occurrences()[2].definition);
    assert_eq!(back.occurrences()[2].transform, placement);
    let inserted = back.materialize(2).unwrap();
    assert_eq!(inserted.faces.len(), 6);
    assert_eq!(inserted.validate().unwrap().boundary_edge_count, 0);
    let max_z = inserted.vertices.iter().map(|vertex| vertex.point[2]).fold(f64::NEG_INFINITY, f64::max);
    assert!((max_z - 44.).abs() < 1e-10);
}

#[test]
fn shared_step_add_occurrence_reuses_definition_with_bounded_count() {
    let spec = brep_core::GearSpec { teeth: 4, ..Default::default() };
    let planets = brep_core::gear::planetary_gear_occurrences(&spec, 32, &[0., 180.]).unwrap();
    let step = crate::export_planet_gear_occurrences_step(&planets).unwrap();
    let mut assembly = crate::import_step_shared_assembly(&step).unwrap();
    let placement = [
        [0., -1., 0., 25.],
        [1., 0., 0., -8.],
        [0., 0., 1., 4.],
        [0., 0., 0., 1.],
    ];
    let mut invalid = placement;
    invalid[2][2] = 2.;
    assert!(assembly.add_occurrence(1, placement).is_err());
    assert!(assembly.add_occurrence(0, invalid).is_err());
    assert_eq!(assembly.occurrences().len(), 2);
    assert_eq!(assembly.add_occurrence(0, placement).unwrap(), 2);
    let edited = crate::export_step_shared_assembly(&assembly).unwrap();
    assert_eq!(edited.matches("MANIFOLD_SOLID_BREP(").count(), 1);
    let back = crate::import_step_shared_assembly(&edited).unwrap();
    assert_eq!(back.definitions().len(), 1);
    assert_eq!(back.occurrences().len(), 3);
    assert!(back.occurrences().iter().all(|item| item.definition == 0));
    assert_eq!(back.occurrences()[2].transform, placement);
    assert_eq!(back.materialize(2).unwrap().validate().unwrap().boundary_edge_count, 0);

    for index in 3..MAX_OCCURRENCES {
        assert_eq!(assembly.add_occurrence(0, placement).unwrap(), index);
    }
    assert!(assembly.add_occurrence(0, placement).is_err());
    assert_eq!(assembly.occurrences().len(), MAX_OCCURRENCES);
    assert_eq!(assembly.definitions().len(), 1);
}

#[test]
fn shared_step_remove_occurrence_prunes_only_unused_definition() {
    let spec = brep_core::GearSpec { teeth: 4, height: 10., ..Default::default() };
    let planets = brep_core::gear::planetary_gear_occurrences(&spec, 32, &[0., 120., 240.]).unwrap();
    let step = crate::export_planet_gear_occurrences_step(&planets).unwrap();
    let mut assembly = crate::import_step_shared_assembly(&step).unwrap();
    let edited = brep_core::gear(&brep_core::GearSpec { height: 12., ..spec }).unwrap();
    assembly.replace_occurrence_geometry(1, edited).unwrap();
    let edited_transform = assembly.occurrences()[1].transform;
    let surviving_peer = assembly.occurrences()[2].transform;
    assert!(assembly.remove_occurrence(usize::MAX).is_err());

    assembly.remove_occurrence(0).unwrap();
    assert_eq!(assembly.definitions().len(), 2);
    assert_eq!(assembly.occurrences()[1].transform, surviving_peer);
    assert_eq!(assembly.occurrences()[1].definition, 0);
    assembly.remove_occurrence(1).unwrap();
    assert_eq!(assembly.definitions().len(), 1);
    assert_eq!(assembly.occurrences()[0].definition, 0);
    assert!(assembly.remove_occurrence(0).is_err());

    let exported = crate::export_step_shared_assembly(&assembly).unwrap();
    assert_eq!(exported.matches("MANIFOLD_SOLID_BREP(").count(), 1);
    assert_eq!(exported.matches("NEXT_ASSEMBLY_USAGE_OCCURRENCE(").count(), 1);
    let reopened = crate::import_step_shared_assembly(&exported).unwrap();
    let transform = reopened.occurrences()[0].transform;
    for (actual, expected) in transform.iter().flatten().zip(edited_transform.iter().flatten()) {
        assert!((actual - expected).abs() < 1e-10);
    }
    let model = reopened.materialize(0).unwrap();
    let top = model.vertices.iter().map(|vertex| vertex.point[2]).fold(f64::NEG_INFINITY, f64::max);
    assert!((top - 12.).abs() < 1e-10);
    assert_eq!(model.validate().unwrap().boundary_edge_count, 0);
}

#[test]
fn shared_step_placement_edit_preserves_definition_and_peer() {
    let spec = brep_core::GearSpec { teeth: 4, ..Default::default() };
    let planets = brep_core::gear::planetary_gear_occurrences(&spec, 32, &[0., 180.]).unwrap();
    let step = crate::export_planet_gear_occurrences_step(&planets).unwrap();
    let mut assembly = crate::import_step_shared_assembly(&step).unwrap();
    let original = assembly.occurrences()[1].transform;
    let peer = assembly.occurrences()[0].transform;
    let placement = [
        [0., -1., 0., 25.],
        [1., 0., 0., -8.],
        [0., 0., 1., 4.],
        [0., 0., 0., 1.],
    ];
    let mut reflection = placement;
    reflection[2][2] = -1.;
    let mut scale = placement;
    scale[2][2] = 2.;
    let mut invalid = placement;
    invalid[2][3] = f64::NAN;
    for transform in [reflection, scale, invalid] {
        assert!(assembly.set_occurrence_placement(1, transform).is_err());
        assert_eq!(assembly.occurrences()[1].transform, original);
    }
    assert!(assembly.set_occurrence_placement(2, placement).is_err());
    assembly.set_occurrence_placement(1, placement).unwrap();
    let edited = crate::export_step_shared_assembly(&assembly).unwrap();
    assert_eq!(edited.matches("MANIFOLD_SOLID_BREP(").count(), 1);
    let back = crate::import_step_shared_assembly(&edited).unwrap();
    assert_eq!(back.definitions().len(), 1);
    assert_eq!(back.occurrences().len(), 2);
    assert_eq!(back.occurrences()[0].transform, peer);
    assert_eq!(back.occurrences()[1].transform, placement);
    let model = back.materialize(1).unwrap();
    let [x, y, z] = back.definitions()[0].vertices[0].point;
    let expected = [25. - y, x - 8., z + 4.];
    for (actual, expected) in model.vertices[0].point.into_iter().zip(expected) {
        assert!((actual - expected).abs() < 1e-10);
    }
    assert_eq!(model.validate().unwrap().boundary_edge_count, 0);
}

#[test]
fn shared_step_edit_isolates_one_planet_occurrence() {
    let spec = brep_core::GearSpec { teeth: 4, height: 10., ..Default::default() };
    let planets = brep_core::gear::planetary_gear_occurrences(&spec, 32, &[0., 120., 240.]).unwrap();
    let text = crate::export_planet_gear_occurrences_step(&planets).unwrap();
    let mut assembly = crate::import_step_shared_assembly(&text).unwrap();
    let placements: Vec<_> = assembly.occurrences().iter().map(|item| item.transform).collect();
    let local_edit = brep_core::gear(&brep_core::GearSpec { height: 12., ..spec }).unwrap();
    assert!(assembly.replace_occurrence_geometry(usize::MAX, local_edit.clone()).is_err());
    assert_eq!(assembly.definitions().len(), 1);
    for _ in 0..2 {
        assembly.replace_occurrence_geometry(1, local_edit.clone()).unwrap();
        assert_eq!(assembly.definitions().len(), 2);
    }

    let exported = crate::export_step_shared_assembly(&assembly).unwrap();
    assert_eq!(exported.matches("MANIFOLD_SOLID_BREP(").count(), 2);
    let reopened = crate::import_step_shared_assembly(&exported).unwrap();
    let occurrences = reopened.occurrences();
    assert_eq!(occurrences.len(), 3);
    assert_eq!(occurrences[0].definition, occurrences[2].definition);
    assert_ne!(occurrences[0].definition, occurrences[1].definition);
    for (index, expected_height) in [10., 12., 10.].into_iter().enumerate() {
        for (before, after) in placements[index].iter().flatten().zip(occurrences[index].transform.iter().flatten()) {
            assert!((before - after).abs() < 1e-10);
        }
        let model = reopened.materialize(index).unwrap();
        let top = model.vertices.iter().map(|vertex| vertex.point[2]).fold(f64::NEG_INFINITY, f64::max);
        assert!((top - expected_height).abs() < 1e-10);
        assert_eq!(model.validate().unwrap().boundary_edge_count, 0);
    }
}

#[test]
fn planetary_gear_set_step_round_trips_twenty_spur_occurrences() {
    let spec = brep_core::GearSpec {
        module: 1.5, teeth: 4, height: 10., clearance: 0.1, backlash: 0.05, ..Default::default()
    };
    let angles: Vec<_> = (0..18).map(|index| f64::from(index) * 20.).collect();
    let planets = brep_core::gear::planetary_gear_occurrences(&spec, 32, &angles).unwrap();
    let sun = brep_core::gear(&brep_core::GearSpec { teeth: 32, ..spec.clone() }).unwrap();
    let ring = brep_core::gear(&brep_core::GearSpec { teeth: 40, internal: true, ..spec }).unwrap();
    let text = crate::export_planetary_gear_set_step(&sun, &ring, &planets).unwrap();
    assert_eq!(text.matches("MANIFOLD_SOLID_BREP(").count(), 3);
    assert_eq!(text.matches("NEXT_ASSEMBLY_USAGE_OCCURRENCE(").count(), 20);
    let directions: Vec<_> = text.lines().filter_map(|line| {
        let (_, entity) = line.split_once('=')?;
        entity.starts_with("DIRECTION(").then_some(entity)
    }).collect();
    let distinct: std::collections::BTreeSet<_> = directions.iter().collect();
    assert_eq!(directions.len(), distinct.len());
    assert!(directions.len() >= 3 && directions.len() < 2 * 20);
    eprintln!("Spinner STEP shares {} distinct directions across 40 axis references", directions.len());
    if let Some(path) = std::env::var_os("CAD_SPINNER_RIGID_STEP") {
        std::fs::write(path, &text).unwrap();
    }
    assert_eq!(text.matches("ITEM_DEFINED_TRANSFORMATION(").count(), 20);
    let (back, _, _) = crate::import_step_v9(&text).unwrap();
    assert_eq!(back.bodies.len(), 20);
    assert_eq!(back.validate().unwrap().boundary_edge_count, 0);
}

#[test]
fn planetary_gear_set_step_exports_twenty_herringbone_occurrences() {
    let spec = brep_core::GearSpec {
        module: 1.5, teeth: 4, height: 10., helix_angle_deg: 35., herringbone: true, clearance: 0.1, backlash: 0.05, ..Default::default()
    };
    let angles: Vec<_> = (0..18).map(|index| f64::from(index) * 20.).collect();
    let planets = brep_core::gear::planetary_gear_occurrences(&spec, 32, &angles).unwrap();
    let sun = brep_core::gear(&brep_core::GearSpec { teeth: 32, helix_angle_deg: -35., bore: 44., ..spec.clone() }).unwrap();
    let ring = brep_core::gear(&brep_core::GearSpec { teeth: 40, internal: true, rim_width: 32. - (30. + 1.5 + 0.1), ..spec.clone() }).unwrap();
    let text = crate::export_planetary_gear_set_step(&sun, &ring, &planets).unwrap();
    assert_eq!(text.matches("MANIFOLD_SOLID_BREP(").count(), 3);
    assert_eq!(text.matches("NEXT_ASSEMBLY_USAGE_OCCURRENCE(").count(), 20);
    let mut imported = crate::import_step_shared_assembly(&text).unwrap();
    assert_eq!(imported.definitions().len(), 3);
    assert_eq!(imported.occurrences().len(), 20);
    let stored_faces: usize = imported.definitions().iter().map(|body| body.faces.len()).sum();
    let placed_faces: usize = imported.occurrences().iter()
        .map(|item| imported.definitions()[item.definition].faces.len()).sum();
    assert_eq!(stored_faces, sun.faces.len() + ring.faces.len() + planets.prototype().faces.len());
    assert_eq!(placed_faces - stored_faces, 17 * planets.prototype().faces.len());
    eprintln!("Spinner STEP: {} bytes, {stored_faces} stored faces, {placed_faces} placed faces", text.len());
    let named = crate::import_named_step_assembly(&text).unwrap();
    let usage = named.surface_usage().unwrap();
    assert_eq!(usage.len(), 3);
    assert_eq!(usage[0].part.quantity, 18);
    assert_eq!(usage.iter().map(|row| row.stored_faces).sum::<usize>(), stored_faces);
    assert_eq!(usage.iter().map(|row| row.placed_faces).sum::<usize>(), placed_faces);
    let planet_poles: u64 = planets.prototype().faces.iter().map(|face| {
        (face.surface.control_points.len() * face.surface.control_points[0].len()) as u64
    }).sum();
    assert_eq!((usage[0].stored_poles, usage[0].placed_poles), (planet_poles, 18 * planet_poles));
    eprintln!("Shared planet surface poles: {planet_poles} stored, {} placed", usage[0].placed_poles);
    let planet_index = imported.occurrences()[2].definition;
    assert!(imported.occurrences()[2..].iter().all(|item| item.definition == planet_index));
    let first_planet = imported.materialize(2).unwrap();
    assert_eq!(first_planet.faces.len(), planets.prototype().faces.len());
    assert_eq!(first_planet.validate().unwrap().boundary_edge_count, 0);

    let edited = brep_core::gear(&brep_core::GearSpec { height: 12., ..spec.clone() }).unwrap();
    assert!(imported.replace_definition(usize::MAX, edited.clone()).is_err());
    imported.replace_definition(planet_index, edited).unwrap();
    let exported = crate::export_step_shared_assembly(&imported).unwrap();
    assert_eq!(exported.matches("MANIFOLD_SOLID_BREP(").count(), 3);
    let reopened = crate::import_step_shared_assembly(&exported).unwrap();
    assert_eq!(reopened.definitions().len(), 3);
    assert_eq!(reopened.occurrences().len(), 20);
    for (before, after) in imported.occurrences().iter().zip(reopened.occurrences()) {
        assert_eq!(before.definition, after.definition);
        for (before, after) in before.transform.iter().flatten().zip(after.transform.iter().flatten()) {
            assert!((before - after).abs() < 1e-10);
        }
    }
    let maximum_z = |model: &Model| model.vertices.iter()
        .map(|vertex| vertex.point[2]).fold(f64::NEG_INFINITY, f64::max);
    let reopened_planet = reopened.materialize(2).unwrap();
    assert_eq!(reopened_planet.validate().unwrap().boundary_edge_count, 0);
    assert!((maximum_z(&reopened_planet) - maximum_z(&first_planet) - 2.).abs() < 1e-10);
    for index in 0..2 {
        assert!((maximum_z(&reopened.definitions()[index])
            - maximum_z(&imported.definitions()[index])).abs() < 1e-10);
    }
    // Edit the bore and regroup all placements before exporting the complete spinner.
    let edited_sun = brep_core::gear(&brep_core::GearSpec {
        teeth: 32, bore: 42., helix_angle_deg: -35., ..spec
    }).unwrap();
    let sun_definition = imported.occurrences()[0].definition;
    imported.replace_definition(sun_definition, edited_sun.clone()).unwrap();
    let groups: Vec<_> = (0..20).map(|index| Some(usize::from(index >= 2))).collect();
    let grouped = crate::export_grouped_step_assembly(&imported, &["Central gears", "Planets"], &groups).unwrap();
    let result = crate::import_step_shared_assembly(&grouped).unwrap();
    assert_eq!(result.definitions().len(), 3);
    assert_eq!(result.occurrences().len(), 20);
    let sun = &result.definitions()[result.occurrences()[0].definition];
    let bore_radius = sun.vertices.iter().map(|v| v.point[0].hypot(v.point[1])).fold(f64::INFINITY, f64::min);
    assert!((bore_radius - 21.).abs() < 1e-8);
    assert_eq!(sun.edges.len(), edited_sun.edges.len());
    for (edge, original) in sun.edges.iter().zip(&edited_sun.edges) {
        assert_eq!(edge.curve.degree, original.curve.degree);
        assert_eq!(edge.curve.control_points.len(), original.curve.control_points.len());
        assert_eq!(edge.curve.weights.len(), original.curve.weights.len());
        assert_eq!(edge.curve.knots.len(), original.curve.knots.len());
        for (a, b) in edge.curve.weights.iter().chain(&edge.curve.knots)
            .zip(original.curve.weights.iter().chain(&original.curve.knots)) {
            assert!((a-b).abs() < 1e-12);
        }
        for (a, b) in edge.curve.control_points.iter().flatten().zip(original.curve.control_points.iter().flatten()) {
            assert!((a-b).abs() < 1e-10);
        }
    }
    let shared_planet = result.occurrences()[2].definition;
    for (actual, expected) in result.occurrences()[2..].iter().zip(imported.occurrences()[2..].iter()) {
        assert_eq!(actual.definition, shared_planet);
        for (a, b) in actual.transform.iter().flatten().zip(expected.transform.iter().flatten()) {
            assert!((a-b).abs() < 1e-10);
        }
    }

}

#[test]
fn authored_shared_solids_reject_missing_definitions_and_split_local_edits() {
    let solid = freeform_cuboid_solid([0.; 3], [1., 2., 3.]).unwrap();
    let placed = crate::StepAssemblyOccurrence { definition: 0, transform: [
        [0., -1., 0., 8.], [1., 0., 0., 2.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ] };
    let build = crate::StepSharedAssembly::from_placed_solids;
    assert!(build(vec![solid.clone()], vec![placed; MAX_OCCURRENCES + 1]).is_err());
    assert!(build(vec![solid.clone()], vec![crate::StepAssemblyOccurrence { definition: 1, ..placed }]).is_err());
    assert!(build(vec![solid.clone(), solid.clone()], vec![placed; 2]).is_err());
    assert!(build(vec![solid.clone()], vec![crate::StepAssemblyOccurrence { transform: [[0.; 4]; 4], ..placed }]).is_err());
    let mut scene = build(vec![solid], vec![placed; 2]).unwrap();
    scene.replace_occurrence_geometry(1, freeform_cuboid_solid([0.; 3], [2.; 3]).unwrap()).unwrap();
    let back = crate::import_step_shared_assembly(&crate::export_step_shared_assembly(&scene).unwrap()).unwrap();
    assert_eq!(back.definitions().len(), 2);
    assert_ne!(back.occurrences()[0].definition, back.occurrences()[1].definition);
    assert_eq!(back.occurrences()[1].transform, placed.transform);
}

#[test]
fn placed_stock_cut_uses_two_shared_cutters_and_preserves_material_volume() {
    let stock = brep_core::cuboid([0.; 3], [10., 2., 3.]).unwrap();
    let tool = brep_core::cuboid([0., -1., -1.], [1., 3., 4.]).unwrap();
    let placed = |definition, x| crate::StepAssemblyOccurrence { definition, transform: [
        [1., 0., 0., x], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ] };
    let scene = crate::StepSharedAssembly::from_placed_solids(vec![stock, tool],
        vec![placed(0, 17.), placed(1, 19.), placed(1, 24.)]).unwrap();
    let result = scene.cut_stock(0, &[1, 2, 1]).unwrap();
    assert_eq!(result.validate().unwrap().boundary_edge_count, 0);
    assert_eq!(result.bodies.len(), 3);
    let volume = |model: &Model| brep_core::analysis::mass_properties(model, 1e-8, 100_000).unwrap().signed_volume_mm3;
    assert!((volume(&result) - 48.).abs() < 1e-8);
    assert!((volume(&scene.cut_stock(0, &[]).unwrap()) - 60.).abs() < 1e-8);
    assert!(scene.cut_stock(0, &[0]).unwrap().bodies.is_empty());
    assert!(scene.cut_stock(0, &[0, 3]).is_err());
    assert!(scene.cut_stock(3, &[]).is_err());
    assert!(scene.cut_stock(0, &[1; MAX_COMBINED_OCCURRENCES + 1]).is_err());
}

#[test]
fn fusion_counts_overlapping_and_coincident_occurrences_once() {
    let placed = |x| crate::StepAssemblyOccurrence { definition: 0, transform: [
        [1., 0., 0., x], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ] };
    let solid = brep_core::cuboid([0.; 3], [2.; 3]).unwrap();
    let scene = crate::StepSharedAssembly::from_placed_solids(vec![solid],
        vec![placed(10.), placed(11.), placed(11.), placed(20.)]).unwrap();
    let fused = scene.fuse_occurrences(&[1, 2, 0, 3, 0]).unwrap();
    assert_eq!(fused.validate().unwrap().boundary_edge_count, 0);
    assert_eq!(fused.bodies.len(), 2);
    let volume = brep_core::analysis::mass_properties(&fused, 1e-8, 100_000).unwrap().signed_volume_mm3;
    assert!((volume - 20.).abs() < 1e-8);
    assert!(scene.fuse_occurrences(&[]).is_err());
    assert!(scene.fuse_occurrences(&[1, 4]).is_err());
    assert!(scene.fuse_occurrences(&[0; MAX_COMBINED_OCCURRENCES + 1]).is_err());
}

#[test]
fn placed_revision_delta_distinguishes_added_and_removed_stock() {
    let before = brep_core::cuboid([0.; 3], [3., 2., 2.]).unwrap();
    let after = brep_core::cuboid([0.; 3], [4., 2., 2.]).unwrap();
    let placed = |definition, x| crate::StepAssemblyOccurrence { definition, transform: [
        [1., 0., 0., x], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ] };
    let scene = crate::StepSharedAssembly::from_placed_solids(vec![before, after],
        vec![placed(0, 10.), placed(1, 11.), placed(0, 10.)]).unwrap();
    let delta = scene.material_delta(0, 1).unwrap();
    for (part, volume, xmin, xmax) in [(delta.added, 8., 13., 15.), (delta.removed, 4., 10., 11.)] {
        assert_eq!(part.validate().unwrap().boundary_edge_count, 0);
        let mass = brep_core::analysis::mass_properties(&part, 1e-8, 100_000).unwrap();
        assert!((mass.signed_volume_mm3 - volume).abs() < 1e-8);
        let xs = part.vertices.iter().map(|v| v.point[0]);
        assert_eq!(xs.clone().fold(f64::INFINITY, f64::min), xmin);
        assert_eq!(xs.fold(f64::NEG_INFINITY, f64::max), xmax);
    }
    let unchanged = scene.material_delta(0, 2).unwrap();
    assert!(unchanged.added.bodies.is_empty() && unchanged.removed.bodies.is_empty());
    assert!(scene.material_delta(3, 0).is_err());
    assert!(scene.material_delta(0, 3).is_err());
}

#[test]
fn coordinate_split_preserves_placed_material_and_side_order() {
    let solid = brep_core::cuboid([0.; 3], [2., 3., 4.]).unwrap();
    let placement = crate::StepAssemblyOccurrence { definition: 0, transform: [
        [0., -1., 0., 17.], [1., 0., 0., 1.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ] };
    let scene = crate::StepSharedAssembly::from_placed_solids(vec![solid], vec![placement]).unwrap();
    let [low, high] = scene.split_at_coordinate(0, 0, 15.).unwrap();
    for (part, expected) in [(low, 8.), (high, 16.)] {
        assert_eq!(part.validate().unwrap().boundary_edge_count, 0);
        let mass = brep_core::analysis::mass_properties(&part, 1e-8, 100_000).unwrap();
        assert!((mass.signed_volume_mm3 - expected).abs() < 1e-8);
    }
    assert!(scene.split_at_coordinate(0, 0, 14.).unwrap()[0].bodies.is_empty());
    assert!(scene.split_at_coordinate(0, 2, 5.).unwrap()[1].bodies.is_empty());
    assert!(scene.split_at_coordinate(0, 3, 0.).is_err());
    assert!(scene.split_at_coordinate(0, 0, f64::NAN).is_err());
    assert!(scene.split_at_coordinate(1, 0, 0.).is_err());
}

#[test]
fn stock_layout_reports_allowance_and_missing_material_across_part_placements() {
    let stock = brep_core::cuboid([0.; 3], [6., 2., 2.]).unwrap();
    let part = brep_core::cuboid([0.; 3], [3., 2., 2.]).unwrap();
    let placed = |definition, x| crate::StepAssemblyOccurrence { definition, transform: [
        [1., 0., 0., x], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ] };
    let scene = crate::StepSharedAssembly::from_placed_solids(vec![stock, part],
        vec![placed(0, 10.), placed(1, 10.), placed(1, 12.), placed(1, 15.)]).unwrap();
    let volume = |model: &Model| brep_core::analysis::mass_properties(model, 1e-8, 100_000).unwrap().signed_volume_mm3;
    let fits = scene.stock_layout_delta(0, &[1, 2, 1]).unwrap();
    assert!(fits.added.bodies.is_empty());
    assert!((volume(&fits.removed) - 4.).abs() < 1e-8);
    let overhang = scene.stock_layout_delta(0, &[1, 3]).unwrap();
    for model in [overhang.added, overhang.removed] {
        assert_eq!(model.validate().unwrap().boundary_edge_count, 0);
        assert!((volume(&model) - 8.).abs() < 1e-8);
    }
    assert!(scene.stock_layout_delta(0, &[]).is_err());
    assert!(scene.stock_layout_delta(0, &[4]).is_err());
}

#[test]
fn nonuniform_layers_keep_empty_intervals_and_account_for_placed_stock() {
    let stock = brep_core::cuboid([0.; 3], [2., 3., 6.]).unwrap();
    let placed = crate::StepAssemblyOccurrence { definition: 0, transform: [
        [1., 0., 0., 0.], [0., 1., 0., 0.], [0., 0., 1., 10.], [0., 0., 0., 1.],
    ] };
    let scene = crate::StepSharedAssembly::from_placed_solids(vec![stock], vec![placed]).unwrap();
    let layers = scene.coordinate_layers(0, 2, &[8., 11., 14., 17., 18.]).unwrap();
    assert_eq!(layers.len(), 6);
    for (layer, expected) in layers.iter().zip([0., 6., 18., 12., 0., 0.]) {
        if expected == 0. { assert!(layer.bodies.is_empty()); } else {
            assert_eq!(layer.validate().unwrap().boundary_edge_count, 0);
            let mass = brep_core::analysis::mass_properties(layer, 1e-8, 100_000).unwrap();
            assert!((mass.signed_volume_mm3 - expected).abs() < 1e-8);
        }
    }
    assert_eq!(scene.coordinate_layers(0, 2, &[]).unwrap().len(), 1);
    for cuts in [&[2., 1.][..], &[1., 1.], &[f64::NAN], &[0.; 257]] {
        assert!(scene.coordinate_layers(0, 2, cuts).is_err());
    }
}

#[test]
fn inspection_box_reports_clipped_material_with_occurrence_identity() {
    let stock = brep_core::cuboid([0.; 3], [2.; 3]).unwrap();
    let placed = |x| crate::StepAssemblyOccurrence { definition: 0, transform: [
        [1., 0., 0., x], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ] };
    let scene = crate::StepSharedAssembly::from_placed_solids(vec![stock],
        vec![placed(-9.), placed(0.), placed(3.), placed(4.)]).unwrap();
    let min = [-1.; 3];
    let max = [4., 3., 3.];
    let hits = scene.material_in_box(min, max, 3).unwrap();
    assert_eq!(hits.len(), 2);
    for ((index, result), (expected_index, volume)) in hits.into_iter().zip([(1, 8.), (2, 4.)]) {
        assert_eq!(index, expected_index);
        let material = result.unwrap();
        assert_eq!(material.validate().unwrap().boundary_edge_count, 0);
        let mass = brep_core::analysis::mass_properties(&material, 1e-8, 100_000).unwrap();
        assert!((mass.signed_volume_mm3 - volume).abs() < 1e-8);
    }
    assert!(scene.material_in_box(min, max, 1).is_err());
    assert!(scene.material_in_box(max, min, 9).is_err());
    assert!(scene.material_in_box([20.; 3], [21.; 3], 0).unwrap().is_empty());
}

#[test]
fn assembly_free_space_excludes_overlapping_material_and_preserves_empty_box() {
    let block = brep_core::cuboid([0.; 3], [2.; 3]).unwrap();
    let placed = |x| crate::StepAssemblyOccurrence { definition: 0, transform: [
        [1., 0., 0., x], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ] };
    let scene = crate::StepSharedAssembly::from_placed_solids(vec![block],
        vec![placed(0.), placed(1.), placed(20.)]).unwrap();
    let free = scene.free_space_in_box([-1., 0., 0.], [4., 2., 2.], 2).unwrap();
    assert_eq!(free.validate().unwrap().boundary_edge_count, 0);
    assert_eq!(free.bodies.len(), 2);
    let volume = |model: &Model| brep_core::analysis::mass_properties(model, 1e-8, 100_000).unwrap().signed_volume_mm3;
    assert!((volume(&free) - 8.).abs() < 1e-8);
    assert!(scene.free_space_in_box([0.5; 3], [1.; 3], 2).unwrap().bodies.is_empty());
    assert!((volume(&scene.free_space_in_box([6.; 3], [7.; 3], 0).unwrap()) - 1.).abs() < 1e-8);
    assert!(scene.free_space_in_box([0.; 3], [4.; 3], 1).is_err());
    assert!(scene.free_space_in_box([1.; 3], [0.; 3], 2).is_err());
}

#[test]
fn interference_regions_report_closed_geometry_and_volumes_for_each_colliding_pair() {
    let block = brep_core::cuboid([0.; 3], [2.; 3]).unwrap();
    let placed = |x| crate::StepAssemblyOccurrence { definition: 0, transform: [
        [1., 0., 0., x], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ] };
    let scene = crate::StepSharedAssembly::from_placed_solids(vec![block],
        vec![placed(0.), placed(1.), placed(2.5), placed(4.5)]).unwrap();
    let regions = scene.interference_regions(3, 1e-8, 100_000).unwrap();
    assert_eq!(regions.len(), 2);
    for ((pair, region), (expected, volume)) in regions.into_iter().zip([([0, 1], 4.), ([1, 2], 2.)]) {
        assert_eq!(pair, expected);
        let (solid, properties) = region.unwrap();
        assert_eq!(solid.validate().unwrap().boundary_edge_count, 0);
        assert!((properties.signed_volume_mm3 - volume).abs() < 1e-8);
    }
    assert!(scene.interference_regions(2, 1e-8, 100_000).is_err());
    assert!(scene.interference_regions(3, f64::NAN, 100_000).is_err());
}

#[test]
fn combined_interference_counts_triple_overlap_only_once() {
    let block = brep_core::cuboid([0.; 3], [3., 2., 2.]).unwrap();
    let placed = |x| crate::StepAssemblyOccurrence { definition: 0, transform: [
        [1., 0., 0., x], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ] };
    let scene = crate::StepSharedAssembly::from_placed_solids(vec![block],
        vec![placed(0.), placed(1.), placed(2.), placed(10.)]).unwrap();
    let combined = scene.interference_material(3).unwrap();
    assert_eq!(combined.bodies.len(), 1);
    assert_eq!(combined.validate().unwrap().boundary_edge_count, 0);
    let props = brep_core::analysis::mass_properties(&combined, 1e-8, 100_000).unwrap();
    assert!((props.signed_volume_mm3 - 12.).abs() < 1e-8);
    assert!(scene.interference_material(2).is_err());
    let separate = scene.extract_occurrences(&[0, 3]).unwrap();
    assert!(separate.interference_material(0).unwrap().bodies.is_empty());
}

#[test]
fn interference_groups_connect_chains_but_exclude_touch_and_isolated_parts() {
    let block = brep_core::cuboid([0.; 3], [2.; 3]).unwrap();
    let placed = |x| crate::StepAssemblyOccurrence { definition: 0, transform: [
        [1., 0., 0., x], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ] };
    let scene = crate::StepSharedAssembly::from_placed_solids(vec![block],
        [0., 10., 3., 11., 1.5, 5., 20.].into_iter().map(placed).collect()).unwrap();
    assert_eq!(scene.interference_groups(4).unwrap(), [vec![0, 2, 4], vec![1, 3]]);
    assert!(scene.interference_groups(3).is_err());
    assert!(scene.extract_occurrences(&[0, 6]).unwrap().interference_groups(0).unwrap().is_empty());
}

#[test]
fn cross_group_interference_limits_work_to_selected_interfaces() {
    let block = brep_core::cuboid([0.; 3], [2.; 3]).unwrap();
    let placed = |x| crate::StepAssemblyOccurrence { definition: 0, transform: [
        [1., 0., 0., x], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ] };
    let scene = crate::StepSharedAssembly::from_placed_solids(vec![block],
        [0., 1., 2.5, 10., 11.].into_iter().map(placed).collect()).unwrap();
    let mut regions = scene.interferences_between(&[2, 4, 3], &[0, 1], 1).unwrap();
    assert_eq!(regions.len(), 1);
    let (indices, common) = regions.pop().unwrap();
    assert_eq!(indices, [2, 1]);
    let volume = brep_core::analysis::mass_properties(&common.unwrap(), 1e-8, 100_000).unwrap().signed_volume_mm3;
    assert!((volume - 2.).abs() < 1e-8);
    assert!(scene.interferences_between(&[2], &[1], 0).is_err());
    assert!(scene.interferences_between(&[0], &[3], 0).unwrap().is_empty());
    for invalid in [&[0, 0][..], &[1], &[5], &[]] {
        assert!(scene.interferences_between(invalid, &[1], 9).is_err());
    }
}

#[test]
fn interface_clearances_exclude_internal_pairs_and_retain_world_distance() {
    let block = brep_core::cuboid([0.; 3], [2.; 3]).unwrap();
    let placed = |x| crate::StepAssemblyOccurrence { definition: 0, transform: [
        [1., 0., 0., x], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ] };
    let scene = crate::StepSharedAssembly::from_placed_solids(vec![block],
        [0., 1., 5., 50.].into_iter().map(placed).collect()).unwrap();
    let policy = shared_step_admission_policy();
    let limits = brep_core::solid_distance::Limits {
        validity: policy.geometry, pairs: 100, contact_pairs: 1000, cells: 100_000, domain_cells: 1_000_000,
    };
    let check = |minimum, budget| scene.clearances_between(&[2, 3], &[0, 1], minimum,
        1e-5, policy.tolerance_uv, limits, budget);
    let rows = check(2.5, 1).unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].0, [2, 1]);
    let report = rows[0].1.as_ref().unwrap();
    assert_eq!(report.status, crate::StepClearanceStatus::BelowMinimum);
    let [lo, hi] = report.measurement.distance_interval_mm.unwrap();
    assert!(lo <= 2. && hi >= 2.);
    assert!(check(1.5, 0).unwrap().is_empty());
    assert!(check(2.5, 0).is_err());
    assert!(check(f64::NAN, 1).is_err());
}

#[test]
fn closest_interface_pair_preserves_orientation_and_budget_bounds() {
    let solid = brep_core::cuboid([0.; 3], [2.; 3]).unwrap();
    let placed = |x| crate::StepAssemblyOccurrence { definition: 0, transform: [
        [1., 0., 0., x], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ] };
    let scene = crate::StepSharedAssembly::from_placed_solids(vec![solid],
        [0., 1., 7., 40.].into_iter().map(placed).collect()).unwrap();
    let policy = shared_step_admission_policy();
    let limits = brep_core::solid_distance::Limits { validity: policy.geometry, pairs: 100,
        contact_pairs: 1000, cells: 100_000, domain_cells: 1_000_000 };
    let check = |budget| scene.minimum_clearance_between(&[2, 3], &[0, 1],
        1e-5, policy.tolerance_uv, limits, budget);
    let result = check(1).unwrap();
    assert!(result.converged);
    assert_eq!(result.upper_bound_pair, Some([2, 1]));
    assert!(result.lower_bound_mm <= 4. && result.upper_bound_mm.unwrap() >= 4.);
    let bounded = check(0).unwrap();
    assert!(bounded.lower_bound_mm > 3.99 && bounded.lower_bound_mm <= 4.);
    assert!(bounded.upper_bound_mm.is_none());
    assert!(scene.minimum_clearance_between(&[0], &[0], 1e-5, policy.tolerance_uv, limits, 1).is_err());
}

#[test]
fn group_move_round_trips_scaled_shared_placements_and_rejects_partial_changes() {
    let block = brep_core::cuboid([0.; 3], [1.; 3]).unwrap();
    let placed = |x, scale| crate::StepAssemblyOccurrence { definition: 0, transform: [
        [scale, 0., 0., x], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ] };
    let mut scene = crate::StepSharedAssembly::from_placed_solids(vec![block],
        vec![placed(1., 1.), placed(4., -2.), placed(8., 1.)]).unwrap();
    let motion = [[0., -1., 0., 3.], [1., 0., 0., 5.], [0., 0., 1., 0.], [0., 0., 0., 1.]];
    assert!(scene.move_occurrences(&[0, 3], motion).is_err());
    assert!(scene.move_occurrences(&[0, 0], motion).is_err());
    assert!(scene.move_occurrences(&[0], [[0.; 4]; 4]).is_err());
    assert_eq!(scene.occurrences()[0].transform, placed(1., 1.).transform);
    scene.move_occurrences(&[1, 0], motion).unwrap();
    let back = crate::import_step_shared_assembly(&crate::export_step_shared_assembly(&scene).unwrap()).unwrap();
    assert_eq!(back.definitions().len(), 1);
    assert_eq!(back.occurrences()[2].transform, placed(8., 1.).transform);
    for (index, y, scale) in [(0, 6., 1.), (1, 9., -2.)] {
        let transform = back.occurrences()[index].transform;
        assert_eq!(transform[0], [0., -1., 0., 3.]);
        assert_eq!(transform[1], [scale, 0., 0., y]);
    }
}

#[test]
fn copied_subassembly_keeps_original_definition_links_and_selection_order() {
    let solid = brep_core::cuboid([0.; 3], [1.; 3]).unwrap();
    let placed = |x| crate::StepAssemblyOccurrence { definition: 0, transform: [
        [1., 0., 0., x], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ] };
    let mut scene = crate::StepSharedAssembly::from_placed_solids(vec![solid], vec![placed(2.), placed(5.)]).unwrap();
    let motion = placed(10.).transform;
    assert!(scene.copy_occurrences(&[1, 1], motion).is_err());
    assert!(scene.copy_occurrences(&[0, 2], motion).is_err());
    assert!(scene.copy_occurrences(&[0; MAX_OCCURRENCES - 1], motion).is_err());
    assert_eq!(scene.copy_occurrences(&[1, 0], motion).unwrap(), 2..4);
    let back = crate::import_step_shared_assembly(&crate::export_step_shared_assembly(&scene).unwrap()).unwrap();
    assert_eq!(back.definitions().len(), 1);
    let positions: Vec<_> = back.occurrences().iter().map(|o| o.transform[0][3]).collect();
    assert_eq!(positions, [2., 5., 15., 12.]);
}

#[test]
fn subset_variant_stays_shared_after_edit_and_step_round_trip() {
    let block = |height| brep_core::cuboid([0.; 3], [1., 1., height]).unwrap();
    let placed = |x| crate::StepAssemblyOccurrence { definition: 0, transform: [
        [1., 0., 0., x], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.],
    ] };
    let mut scene = crate::StepSharedAssembly::from_placed_solids(vec![block(1.)],
        [0., 3., 6.].into_iter().map(placed).collect()).unwrap();
    assert!(scene.replace_variant(&[1, 1], block(2.)).is_err());
    assert_eq!(scene.replace_variant(&[2, 1], block(2.)).unwrap(), 1);
    assert!(scene.replace_variant(&[0, 1], block(3.)).is_err());
    assert_eq!(scene.replace_variant(&[1, 2], block(4.)).unwrap(), 1);
    let back = crate::import_step_shared_assembly(&crate::export_step_shared_assembly(&scene).unwrap()).unwrap();
    assert_eq!(back.definitions().len(), 2);
    assert_eq!(back.occurrences()[1].definition, back.occurrences()[2].definition);
    for (i, expected) in [1., 4., 4.].into_iter().enumerate() {
        let mass = brep_core::analysis::mass_properties(&back.materialize(i).unwrap(), 1e-8, 100_000).unwrap();
        assert!((mass.signed_volume_mm3 - expected).abs() < 1e-8);
    }
}

#[test]
fn extrusion_keeps_cubic_rim_and_signed_ruling_parameter() {
    let entities = parse("
        #1=SURFACE_OF_LINEAR_EXTRUSION('',#2,#7);
        #2=B_SPLINE_CURVE_WITH_KNOTS('',3,(#3,#4,#5,#6),.UNSPECIFIED.,.F.,.F.,(4,4),(0.,1.),.PIECEWISE_BEZIER_KNOTS.);
        #3=CARTESIAN_POINT('',(0.,0.,0.));
        #4=CARTESIAN_POINT('',(12.,-2.,0.));
        #5=CARTESIAN_POINT('',(34.,-1.,0.));
        #6=CARTESIAN_POINT('',(46.,0.,0.));
        #7=VECTOR('',#8,1.);
        #8=DIRECTION('',(0.,0.,-1.));").unwrap();
    let surface = surface_v5(&entities, 1, 1.).unwrap();
    for (u, x, y) in [(0., 0., 0.), (0.5, 23., -1.125), (1., 46., 0.)] {
        for v in [-26., 0., 3.] {
            let point = surface.evaluate(u, v).unwrap().point;
            for (actual, expected) in point.iter().zip([x, y, -v]) {
                assert!((actual - expected).abs() < 1e-8);
            }
        }
    }
}

#[test]
fn linear_edge_vertices_can_extend_past_both_vector_ends() {
    let entities = parse("
        #1=LINE('',#2,#3);
        #2=CARTESIAN_POINT('',(0.,0.,0.));
        #3=VECTOR('',#4,1.);
        #4=DIRECTION('',(0.,0.,1.));").unwrap();
    let a = [0., 0., -3.];
    let b = [0., 0., 26.];
    for (from, to, sense) in [(a, b, true), (b, a, false)] {
        let edge = direct_bounded_curve(&entities, 1, &from, &to, false, sense, 1., 0.).unwrap();
        assert_eq!(edge.control_points, vec![from.to_vec(), to.to_vec()]);
        assert!(direct_bounded_curve(&entities, 1, &from, &to, false, !sense, 1., 0.).is_err());
    }
    assert!(direct_bounded_curve(&entities, 1, &a, &[0.1, 0., 26.], false, true, 1., 0.).is_err());
}

#[test]
fn curved_bracket_import_has_one_cubic_rim_shared_by_two_faces() {
    let text = include_str!("../../tests/fixtures/curved-bracket-ap242.step");
    let (model, _, _) = import_step_v10(text).unwrap();
    assert_eq!(model.bodies.len(), 1);
    let shell = &model.shells[model.bodies[0].outer_shell];
    assert!(shell.closed);
    assert_eq!(shell.faces.len(), 8);
    let mut rims = model.edges.iter().enumerate().filter(|(_, edge)| {
        edge.curve.degree == 3 && edge.curve.control_points == [
            vec![0., 0., 26.], vec![12., -2., 26.], vec![34., -1., 26.], vec![46., 0., 26.]
        ]
    });
    let (rim, _) = rims.next().unwrap();
    assert!(rims.next().is_none());
    let mut uses = Vec::new();
    for face_use in &shell.faces {
        let face = &model.faces[face_use.face];
        for coedge in &model.loops[face.outer].coedges {
            if coedge.edge == rim {
                uses.push((face_use.face, coedge.reversed ^ face_use.reversed));
            }
        }
    }
    assert_eq!(uses.len(), 2);
    assert_ne!(uses[0].0, uses[1].0);
    assert_ne!(uses[0].1, uses[1].1);
}

#[test]
fn cubic_rim_frame_follows_shell_orientation_after_face_reordering() {
    let text = include_str!("../../tests/fixtures/curved-bracket-ap242.step");
    let (mut model, _, _) = import_step_v10(text).unwrap();
    let rim = model.edges.iter().position(|edge| edge.curve.degree == 3
        && edge.curve.control_points.iter().all(|p| p[2] == 26.)).unwrap();
    let frame = brep_core::region_replacement::open_rim_frame;
    let before = frame(&model, rim, 1.).unwrap();
    assert_eq!(before.supports.map(|s| s.direction), [[0., 0., -1.], [0., 1., 0.]]);
    assert!(frame(&model, rim, 5.).is_err());
    let last = model.faces.len() - 1;
    model.0.faces.reverse();
    for shell in &mut model.0.shells {
        for usage in &mut shell.faces {
            usage.face = last - usage.face;
        }
    }
    model.rebuild_topology_ids();
    let after = frame(&model, rim, 1.).unwrap();
    assert_eq!(before.end_faces.map(|i| last-i), after.end_faces);
    for (a, b) in before.supports.iter().zip(after.supports) {
        assert_eq!((last-a.face, a.direction, a.uv_per_mm), (b.face, b.direction, b.uv_per_mm));
    }
}
