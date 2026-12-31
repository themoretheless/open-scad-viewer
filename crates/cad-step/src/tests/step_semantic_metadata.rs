use super::*;
use crate::step_interchange_v3::step_xde::{
    StepValidationKind, StepValidationProperties, decode_step_string, encode_step_string,
};
use std::collections::BTreeMap;

fn colour(red: f64, green: f64, blue: f64) -> StepPresentationStyle {
    StepPresentationStyle {
        colour: Some(StepColour::new(red, green, blue).unwrap()),
        ..StepPresentationStyle::default()
    }
}

#[test]
fn transparency_round_trips_and_resolves_independently_of_colour() {
    let model = brep_core::cuboid([0.; 3], [2., 3., 4.]).unwrap();
    let mut semantic = StepSemanticMetadata::empty(&model);
    semantic.presentation.body_styles[0] =
        Some(StepPresentationStyle { transparency: Some(0.25), ..colour(0.2, 0.4, 0.6) });
    // Face 1 overrides only transparency, so it inherits the body colour.
    semantic.presentation.face_styles[1] =
        Some(StepPresentationStyle { transparency: Some(0.75), ..StepPresentationStyle::default() });
    semantic.presentation.face_styles[2] = Some(colour(1., 0., 0.));

    let (step, _, _) = export_step_v9_with_metadata(&model, &semantic).unwrap();
    assert!(step.contains("SURFACE_STYLE_TRANSPARENT(2.5"));
    assert!(step.contains("SURFACE_STYLE_RENDERING_WITH_PROPERTIES(.NORMAL_SHADING."));
    assert!(step.contains("SURFACE_STYLE_USAGE(.BOTH."));

    let (_, _, _, imported) = import_step_v9_with_metadata(&step).unwrap();
    let p = &imported.presentation;
    let body = StepColour::new(0.2, 0.4, 0.6).unwrap();
    assert_eq!(p.face_style(0, 0).unwrap().colour, Some(body));
    assert_eq!(p.face_style(0, 0).unwrap().transparency, Some(0.25));
    assert_eq!(p.face_style(1, 0).unwrap().colour, Some(body));
    assert_eq!(p.face_style(1, 0).unwrap().transparency, Some(0.75));
    assert_eq!(p.face_style(2, 0).unwrap().colour, Some(StepColour::new(1., 0., 0.).unwrap()));
    assert_eq!(p.face_style(2, 0).unwrap().transparency, Some(0.25));
    assert!(p.unsupported.is_empty(), "{:?}", p.unsupported);
}

#[test]
fn opencascade_style_rendering_transparency_is_read() {
    // Shape of the AP242 styling OpenCascade's STEPCAFControl writer emits for
    // a transparent coloured solid.
    let model = brep_core::cuboid([0.; 3], [1., 1., 1.]).unwrap();
    let mut semantic = StepSemanticMetadata::empty(&model);
    semantic.presentation.body_styles[0] = Some(colour(0.5, 0.5, 0.5));
    let (step, _, _) = export_step_v9_with_metadata(&model, &semantic).unwrap();
    let fill = step
        .lines()
        .find(|line| line.contains("SURFACE_STYLE_FILL_AREA("))
        .unwrap()
        .split('=')
        .next()
        .unwrap()
        .trim()
        .to_owned();
    let colour_ref = step
        .lines()
        .find(|line| line.contains("COLOUR_RGB("))
        .unwrap()
        .split('=')
        .next()
        .unwrap()
        .trim()
        .to_owned();
    let occt = step
        .replacen(
            "DATA;\n",
            &format!(
                "DATA;\n#900001=SURFACE_STYLE_TRANSPARENT(0.4);\n#900002=SURFACE_STYLE_RENDERING_WITH_PROPERTIES(.NORMAL_SHADING.,{colour_ref},(#900001));\n"
            ),
            1,
        )
        .replace(
            &format!("SURFACE_SIDE_STYLE('',({fill}))"),
            &format!("SURFACE_SIDE_STYLE('',({fill},#900002))"),
        );
    assert_ne!(occt, step);
    let (_, _, _, imported) = import_step_v9_with_metadata(&occt).unwrap();
    let style = imported.presentation.face_style(0, 0).unwrap();
    assert_eq!(style.transparency, Some(0.4));
    assert_eq!(style.colour, Some(StepColour::new(0.5, 0.5, 0.5).unwrap()));
}

#[test]
fn out_of_range_transparency_is_refused_on_export() {
    let model = brep_core::cuboid([0.; 3], [1., 1., 1.]).unwrap();
    let mut semantic = StepSemanticMetadata::empty(&model);
    semantic.presentation.body_styles[0] =
        Some(StepPresentationStyle { transparency: Some(1.5), ..StepPresentationStyle::default() });
    assert!(export_step_v9_with_metadata(&model, &semantic).is_err());
}

#[test]
fn presentation_priority_is_face_then_body_then_product() {
    let model = brep_core::cuboid([0.; 3], [2., 3., 4.]).unwrap();
    let mut semantic = StepSemanticMetadata::empty(&model);
    semantic.presentation.product_styles.insert(7, colour(0., 0., 1.));
    semantic.presentation.body_products[0] = Some(7);
    assert_eq!(
        semantic.presentation.face_style(0, 0).unwrap().colour,
        semantic.presentation.product_styles[&7].colour
    );
    semantic.presentation.body_styles[0] = Some(colour(0., 1., 0.));
    assert_eq!(
        semantic.presentation.face_style(0, 0).unwrap().colour,
        semantic.presentation.body_styles[0].as_ref().unwrap().colour
    );
    semantic.presentation.face_styles[0] = Some(colour(1., 0., 0.));
    assert_eq!(
        semantic.presentation.face_style(0, 0).unwrap().colour,
        Some(StepColour::new(1., 0., 0.).unwrap())
    );
    assert_eq!(
        semantic.presentation.face_style(1, 0).unwrap().colour,
        Some(StepColour::new(0., 1., 0.).unwrap())
    );
}

#[test]
fn presentation_xde_round_trip_and_validation_diagnostics() {
    let model = brep_core::cuboid([0.; 3], [2., 3., 4.]).unwrap();
    let mut semantic = StepSemanticMetadata::empty(&model);
    semantic.xde.products.insert(42, StepProductMetadata {
        entity: 42,
        id: "part-42".into(),
        name: "Корпус δ".into(),
        description: "validation fixture".into(),
        shape_name: Some("Основная форма".into()),
        material: Some("Сталь 09Г2С".into()),
        density_kg_per_m3: Some(7850.),
        validation: StepValidationProperties {
            centroid_mm: None,
            volume_mm3: Some(24.),
            surface_area_mm2: Some(52.),
        },
        ..StepProductMetadata::default()
    });
    semantic.xde.body_products[0] = Some(42);
    semantic.presentation.body_products[0] = Some(42);
    semantic.presentation.product_styles.insert(42, StepPresentationStyle {
        layers: vec!["Product layer".into()],
        ..colour(0., 0., 1.)
    });
    semantic.presentation.body_styles[0] = Some(StepPresentationStyle {
        layers: vec!["Body layer".into()],
        ..colour(0., 1., 0.)
    });
    semantic.presentation.face_styles[0] = Some(StepPresentationStyle {
        layers: vec!["Face layer".into()],
        ..colour(1., 0., 0.)
    });

    let (step, _, _) = export_step_v9_with_metadata(&model, &semantic).unwrap();
    assert!(step.contains("STYLED_ITEM"));
    assert!(step.contains("PRESENTATION_LAYER_ASSIGNMENT"));
    assert!(step.contains("FILL_AREA_STYLE_COLOUR"));
    assert!(step.contains("SHAPE_DEFINITION_REPRESENTATION"));
    assert!(step.contains("MATERIAL_DESIGNATION"));
    assert!(step.contains("DENSITY_MEASURE"));
    assert!(step.contains("VOLUME_MEASURE"));

    let (_, _, _, imported) = import_step_v9_with_metadata(&step).unwrap();
    let product = imported.xde.products.values().next().unwrap();
    assert_eq!(product.id, "part-42");
    assert_eq!(product.name, "Корпус δ");
    assert_eq!(product.shape_name.as_deref(), Some("Основная форма"));
    assert_eq!(product.material.as_deref(), Some("Сталь 09Г2С"));
    assert!((product.density_kg_per_m3.unwrap() - 7850.).abs() < 1e-8);
    assert!((product.validation.volume_mm3.unwrap() - 24.).abs() < 1e-7);
    assert!((product.validation.surface_area_mm2.unwrap() - 52.).abs() < 1e-7);
    assert_eq!(
        imported.presentation.face_style(0, 0).unwrap().colour,
        Some(StepColour::new(1., 0., 0.).unwrap())
    );
    assert_eq!(
        imported.presentation.face_style(1, 0).unwrap().colour,
        Some(StepColour::new(0., 1., 0.).unwrap())
    );
    assert_eq!(
        imported.presentation.face_style(0, 0).unwrap().layers,
        vec!["Face layer"]
    );
    assert!(imported
        .xde
        .validation_diagnostics(&model, 1e-7, 1e-6)
        .unwrap()
        .is_empty());

    let (_, _, _, mut mismatch) = import_step_v9_with_metadata(&step).unwrap();
    let product = mismatch.xde.products.values_mut().next().unwrap();
    product.validation.volume_mm3 = Some(25.);
    product.validation.surface_area_mm2 = Some(50.);
    let diagnostics = mismatch
        .xde
        .validation_diagnostics(&model, 1e-7, 1e-6)
        .unwrap();
    assert_eq!(diagnostics.len(), 2);
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.property == StepValidationKind::Volume
            && (diagnostic.absolute_error - 1.).abs() < 1e-6
    }));
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.property == StepValidationKind::SurfaceArea
            && (diagnostic.absolute_error - 2.).abs() < 1e-6
    }));

    let (second, _, _) = export_step_v9_with_metadata(&model, &imported).unwrap();
    let (_, _, _, second) = import_step_v9_with_metadata(&second).unwrap();
    assert_eq!(second.xde.products.values().next().unwrap().name, "Корпус δ");
    assert_eq!(
        second.xde.products.values().next().unwrap().density_kg_per_m3,
        Some(7850.)
    );
}

#[test]
fn part21_name_escapes_are_symmetric() {
    let name = "Корпус δ 'A'";
    let encoded = encode_step_string(name);
    assert!(encoded.contains("\\X2\\"));
    assert_eq!(decode_step_string(&encoded).unwrap(), name);
    assert_eq!(decode_step_string("A\\X2\\03B4\\X0\\B").unwrap(), "AδB");
}

#[test]
fn semantic_export_rejects_unscoped_multi_product_metadata() {
    let model = brep_core::cuboid([0.; 3], [1., 1., 1.]).unwrap();
    let mut semantic = StepSemanticMetadata::empty(&model);
    for id in [1, 2] {
        semantic.xde.products.insert(id, StepProductMetadata {
            entity: id,
            name: format!("part {id}"),
            ..StepProductMetadata::default()
        });
    }
    let error = export_step_v9_with_metadata(&model, &semantic).unwrap_err();
    assert_eq!(error.code, "BREP_STEP_V3_REFUSED");
    assert!(error.message.contains("one XDE product"));
}

#[test]
fn product_style_is_inherited_from_assembly_parent() {
    let model = brep_core::cuboid([0.; 3], [1., 1., 1.]).unwrap();
    let mut presentation = StepPresentation::empty(&model);
    presentation.body_products[0] = Some(2);
    presentation.product_parents.insert(2, 1);
    presentation.product_styles.insert(1, colour(0.25, 0.5, 0.75));
    assert_eq!(
        presentation.face_style(0, 0).unwrap().colour,
        Some(StepColour::new(0.25, 0.5, 0.75).unwrap())
    );
}

#[test]
fn empty_metadata_has_no_hidden_product_defaults() {
    let semantic = StepSemanticMetadata::default();
    assert!(semantic.xde.products.is_empty());
    assert_eq!(semantic.presentation.product_styles, BTreeMap::new());
}

/// The properties as CATIA, NX, Creo and others write them: named in the name or in the
/// description, in one representation or in three, in derived units of any length.
#[test]
fn stated_volume_area_and_centroid_of_other_writers() {
    let model = brep_core::cuboid([0.; 3], [25.4, 50.8, 76.2]).unwrap();
    let step = crate::export_step_v9(&model).unwrap().0;
    let shape = step.lines().find(|l| l.contains("=PRODUCT_DEFINITION_SHAPE(")).unwrap();
    let shape: usize = shape[1..].split('=').next().unwrap().parse().unwrap();
    let context = step.lines().find(|l| l.contains("GLOBAL_UNIT_ASSIGNED_CONTEXT")).unwrap();
    let context: usize = context[1..].split('=').next().unwrap().parse().unwrap();
    let inch = "#90001=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));\n\
        #90002=LENGTH_MEASURE_WITH_UNIT(LENGTH_MEASURE(25.4),#90001);\n\
        #90003=(CONVERSION_BASED_UNIT('INCH',#90002)LENGTH_UNIT()NAMED_UNIT(*));\n\
        #90004=DERIVED_UNIT_ELEMENT(#90003,3.);\n#90005=DERIVED_UNIT_ELEMENT(#90003,2.);\n\
        #90006=DERIVED_UNIT((#90004));\n#90007=AREA_UNIT((#90005));\n";
    let one = format!("{inch}#90010=MEASURE_REPRESENTATION_ITEM('volume measure',VOLUME_MEASURE(6.),#90006);\n\
        #90011=MEASURE_REPRESENTATION_ITEM('wetted area measure',AREA_MEASURE(22.),#90007);\n\
        #90012=CARTESIAN_POINT('centre point',(12.7,25.4,38.1));\n\
        #90013=MEASURE_REPRESENTATION_ITEM('independent surface area measure',AREA_MEASURE(5.),#90007);\n\
        #90014=REPRESENTATION('',(#90010,#90011,#90012,#90013),#{context});\n\
        #90015=PROPERTY_DEFINITION('geometric validation property','volume of a box',#{shape});\n\
        #90016=PROPERTY_DEFINITION_REPRESENTATION(#90015,#90014);\n");
    // The whole counts a lone sheet of 5 square inches, the solid itself does not.
    let three = format!("{inch}#90010=MEASURE_REPRESENTATION_ITEM('volume measure',VOLUME_MEASURE(6.),#90006);\n\
        #90011=MEASURE_REPRESENTATION_ITEM('surface area measure',AREA_MEASURE(27.),#90007);\n\
        #90012=MEASURE_REPRESENTATION_ITEM('surface area measure',AREA_MEASURE(22.),#90007);\n\
        #90013=CARTESIAN_POINT('centre point',(12.7,25.4,38.1));\n\
        #90020=SHAPE_ASPECT('','solid',#{shape},.F.);\n")
        + &[(shape, 90010), (shape, 90011), (90020, 90010), (90020, 90012), (90020, 90013)]
            .iter().enumerate().map(|(i, (target, item))| {
                let [r, p, l] = [0, 1, 2].map(|k| 90030 + 3 * i + k);
                format!("#{r}=REPRESENTATION('x',(#{item}),#{context});\n\
                    #{p}=PROPERTY_DEFINITION('area of #7','geometric validation property',#{target});\n\
                    #{l}=PROPERTY_DEFINITION_REPRESENTATION(#{p},#{r});\n")
            }).collect::<String>();
    let end = step.rfind("ENDSEC;").unwrap();
    for rows in [&one, &three] {
        let text = format!("{}{rows}{}", &step[..end], &step[end..]);
        let (read, _, _, semantic) = import_step_v9_with_metadata(&text).unwrap();
        let product = semantic.xde.validated_product().unwrap();
        let stated = &semantic.xde.products[&product].validation;
        assert!((stated.volume_mm3.unwrap() - 6. * 25.4f64.powi(3)).abs() < 1e-6, "{stated:?}");
        assert!((stated.surface_area_mm2.unwrap() - 22. * 25.4f64.powi(2)).abs() < 1e-6, "{stated:?}");
        assert_eq!(stated.centroid_mm, Some([12.7, 25.4, 38.1]));
        assert!(semantic.xde.validation_diagnostics(&read, 1e-7, 1e-9).unwrap().is_empty());
    }
    // A wrong unit and a moved body are found.
    for (from, to, kind) in [
        ("DERIVED_UNIT((#90004))", "DERIVED_UNIT((#90005))", None),
        ("VOLUME_MEASURE(6.)", "VOLUME_MEASURE(6.01)", Some(StepValidationKind::Volume)),
        ("AREA_MEASURE(22.)", "AREA_MEASURE(22.1)", Some(StepValidationKind::SurfaceArea)),
        ("(12.7,25.4,38.1)", "(12.7,25.4,38.2)", Some(StepValidationKind::Centroid)),
    ] {
        let text = format!("{}{}{}", &step[..end], one.replace(from, to), &step[end..]);
        let (read, _, _, semantic) = import_step_v9_with_metadata(&text).unwrap();
        let found = semantic.xde.validation_diagnostics(&read, 1e-7, 1e-4).unwrap();
        assert_eq!(found.first().map(|d| d.property), kind, "{to}");
        assert_eq!(kind.is_none(), semantic.xde.unsupported.iter().any(|u| u.code == "STEP_XDE_UNIT_UNSUPPORTED"));
    }
}

/// What the export states can be compared by a reader, in every length unit.
#[test]
fn a_solid_is_written_with_its_volume_area_and_centroid() {
    let model = brep_core::tube(5., 3., 10.).unwrap();
    for unit in [crate::StepLengthUnit::Millimetre, crate::StepLengthUnit::Metre, crate::StepLengthUnit::Inch] {
        let step = crate::export_step_v9_measured(&model, unit, &[]).unwrap().0;
        let (read, _, _, semantic) = import_step_v9_with_metadata(&step).unwrap();
        let product = semantic.xde.validated_product().unwrap();
        let stated = &semantic.xde.products[&product].validation;
        assert!((stated.volume_mm3.unwrap() - 160. * std::f64::consts::PI).abs() < 1e-6, "{stated:?}");
        assert!(stated.centroid_mm.is_some() && stated.surface_area_mm2.is_some());
        assert!(semantic.xde.validation_diagnostics(&read, 1e-7, 1e-6).unwrap().is_empty());
    }
}

/// `NULL_STYLE` is a value, not a reference, and must not hide names and colours.
#[test]
fn a_null_style_does_not_hide_the_product() {
    let model = brep_core::cuboid([0.; 3], [2., 3., 4.]).unwrap();
    let mut semantic = StepSemanticMetadata::empty(&model);
    semantic.presentation.face_styles[0] = Some(colour(1., 0., 0.));
    let step = export_step_v9_with_metadata(&model, &semantic).unwrap().0;
    let styled = step.lines().find(|l| l.contains("=STYLED_ITEM(")).unwrap();
    let own = styled.split(['(', ')']).nth(2).unwrap();
    let null = format!("#95001=PRESENTATION_STYLE_ASSIGNMENT((NULL_STYLE(.NULL.),{own}));\n")
        + &styled.replacen(own, "#95001", 1);
    let (_, _, _, read) = import_step_v9_with_metadata(&step.replace(styled, &null)).unwrap();
    assert_eq!(read.xde.products.len(), 1);
    assert_eq!(read.presentation.face_style(0, 0).unwrap().colour, Some(StepColour::new(1., 0., 0.).unwrap()));
}

/// The description of a product is optional and must not cost its name and colours.
#[test]
fn a_product_without_a_description_keeps_its_name() {
    let step = crate::export_step_v9(&brep_core::cuboid([0.; 3], [2., 3., 4.]).unwrap()).unwrap().0;
    let product = step.lines().find(|l| l.contains("=PRODUCT(")).unwrap();
    let bare = product.replace("'model','model',''", "'p-1','Bracket',$");
    assert_ne!(product, bare);
    let (_, _, _, read) = import_step_v9_with_metadata(&step.replace(product, &bare)).unwrap();
    let product = read.xde.products.values().next().unwrap();
    assert_eq!((product.name.as_str(), product.description.as_str()), ("Bracket", ""));
}
