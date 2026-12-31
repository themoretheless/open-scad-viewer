//! What is read from every STEP file under a folder and written back, by requirement of the
//! CAx-IF recommended practices. `scripts/step-exchange-report.mjs` adds the file hashes and
//! makes the table.
//!
//! exchange_report <input folder> <new output folder>
use std::path::{Path, PathBuf};
use std::{env, fs};

use cad_step::step_interchange_v3::{
    StepSemanticMetadata, import_step_shared_scene, step_xde::StepValidationProperties,
};
use cad_step::step_pmi::{GeometricToleranceKind, PmiDiagnosticKind};
use value_codec::{Value, json};

fn collect(folder: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).expect("read the folder") {
        let path = entry.expect("read an entry").path();
        let step = path.extension().is_some_and(|e| {
            e.eq_ignore_ascii_case("stp") || e.eq_ignore_ascii_case("step")
        });
        if path.is_dir() {
            collect(&path, files);
        } else if step {
            files.push(path);
        }
    }
}

/// How many instances of the file have a record of this name.
fn instances(text: &str, wanted: impl Fn(&str) -> bool) -> usize {
    let mut quoted = false;
    let mut name = String::new();
    let mut found = 0;
    for c in text.chars() {
        match c {
            '\'' => quoted = !quoted,
            _ if quoted => {}
            'A'..='Z' | '0'..='9' | '_' => {
                name.push(c);
                continue;
            }
            '(' if wanted(&name) => found += 1,
            // A line may be broken between the name and its bracket.
            ' ' | '\r' | '\n' if !name.is_empty() => continue,
            _ => {}
        }
        name.clear();
    }
    found
}

fn stated(p: &StepValidationProperties) -> Value {
    json!({ "volumeMm3": p.volume_mm3, "areaMm2": p.surface_area_mm2, "centroidMm": p.centroid_mm })
}

/// The stated values beside those of the read body.
fn compared(scene: &StepSemanticMetadata, model: &brep_core::Model) -> Value {
    let Some(product) = scene.xde.validated_product() else {
        return json!(null);
    };
    let properties = &scene.xde.products[&product].validation;
    let errors = match scene.xde.validation_diagnostics(model, 0., 0.) {
        Ok(rows) => json!(
            rows.iter()
                .map(|row| json!({
                    "property": format!("{:?}", row.property), "relativeError": row.relative_error
                }))
                .collect::<Vec<_>>()
        ),
        Err(e) => json!({ "refused": e.message }),
    };
    json!({ "stated": stated(properties), "errors": errors })
}

fn colours(scene: &StepSemanticMetadata) -> usize {
    let p = &scene.presentation;
    let own = p.face_styles.iter().chain(&p.body_styles).flatten();
    own.chain(p.product_styles.values()).filter(|style| style.colour.is_some()).count()
}

fn report(text: &str) -> Value {
    let held = json!({
        "validationProperties": instances(text, |n| n == "PROPERTY_DEFINITION")
            .min(text.to_ascii_lowercase().matches("geometric validation property").count()),
        "styledItems": instances(text, |n| n.ends_with("STYLED_ITEM")),
        "tolerances": instances(text, |n| GeometricToleranceKind::from_step(n).is_some()),
        "datums": instances(text, |n| n == "DATUM"),
        "dimensions": instances(text, |n| n.starts_with("DIMENSIONAL_SIZE")
            || n.starts_with("DIMENSIONAL_LOCATION") || matches!(n, "ANGULAR_LOCATION" | "ANGULAR_SIZE")
            || n == "DIRECTED_DIMENSIONAL_LOCATION"),
        "annotations": instances(text, |n| n.starts_with("DRAUGHTING_CALLOUT")),
        "persistentIds": instances(text, |n| n.contains("UUID")),
        "tessellated": instances(text, |n| n.starts_with("TESSELLATED_") || n.ends_with("TRIANGULATED_FACE")),
    });
    let (geometry, scene, pmi) = match import_step_shared_scene(text) {
        Ok(read) => read,
        Err(e) => return json!({ "stage": "import", "held": held, "message": e.message }),
    };
    let model = &geometry.model;
    let mut row = json!({
        "stage": "read", "held": held, "protocol": geometry.protocol,
        "bodies": model.bodies.len(), "faces": model.faces.len(),
        "repairs": geometry.report.trim_repairs.len(),
        "loss": geometry.report.metadata_loss,
    });
    row["pmi"] = match pmi {
        Ok(pmi) => json!({
            "tolerances": pmi.tolerances.len(), "datums": pmi.datum_features.len(),
            "dimensions": pmi.dimensions.len(), "limited": pmi.dimensions.iter()
                .filter(|d| d.limits.is_some() || d.fit.is_some()).count(),
            "polylines": pmi.presentation_polylines.len(),
            "skipped": pmi.diagnostics.iter().filter(|d| d.kind == PmiDiagnosticKind::Skipped)
                .map(|d| json!({ "entity": d.entity, "why": d.message })).collect::<Vec<_>>(),
        }),
        Err(e) => json!({ "refused": format!("{e:?}") }),
    };
    let scene = match scene {
        Ok(scene) => scene,
        Err(e) => {
            row["scene"] = json!({ "refused": e.message });
            return row;
        }
    };
    row["scene"] = json!({
        "products": scene.xde.products.values().map(|p| p.name.clone()).collect::<Vec<_>>(),
        "colours": colours(&scene), "validation": compared(&scene, model),
    });
    // What we write ourselves, read again.
    let written = cad_step::export_step_v9_measured(model, cad_step::StepLengthUnit::Millimetre, &[])
        .and_then(|(copy, ..)| import_step_shared_scene(&copy))
        .and_then(|(copy, scene, _)| Ok((copy.model, scene?)));
    row["copy"] = match written {
        Ok((copy, scene)) => json!({
            "bodies": copy.bodies.len(), "faces": copy.faces.len(),
            "validation": compared(&scene, model),
        }),
        Err(e) => json!({ "refused": e.message }),
    };
    row
}

fn main() {
    let mut args = env::args().skip(1).map(PathBuf::from);
    let (Some(input), Some(output)) = (args.next(), args.next()) else {
        panic!("usage: exchange_report <input folder> <new output folder>");
    };
    fs::create_dir(&output).expect("the output folder must not exist yet");
    let mut files = Vec::new();
    collect(&input, &mut files);
    files.sort();
    let mut rows = Vec::new();
    for path in &files {
        let bytes = fs::read(path).expect("read a file");
        let mut row = report(&String::from_utf8_lossy(&bytes));
        let name = path.strip_prefix(&input).expect("inside the folder").display().to_string();
        eprintln!("{name}: {}", row["stage"].as_str().unwrap_or_default());
        row["file"] = json!(name);
        rows.push(row);
    }
    let text = value_codec::to_string(&json!({ "files": rows })).expect("encode the report");
    fs::write(output.join("read.json"), text).expect("write the report");
}
