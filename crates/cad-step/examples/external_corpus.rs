//! Reads every STEP file under a folder, writes what the kernel understood back to STEP
//! and records its measurements for `scripts/verify-external-step-corpus.py`.
//!
//! external_corpus <input folder> <new output folder>
use std::path::{Path, PathBuf};
use std::{env, fs, time::Instant};

use value_codec::{Value, json};

fn collect(folder: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).expect("read the corpus folder") {
        let path = entry.expect("read a corpus entry").path();
        if path.is_dir() {
            collect(&path, files);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "stp" | "step"))
        {
            files.push(path);
        }
    }
}

fn check(text: &str, copy: &Path) -> Value {
    let imported = match cad_step::step_interchange_v3::import_step_geometry(text) {
        Ok(imported) => imported,
        Err(e) => return json!({ "stage": "import", "code": e.code, "message": e.message }),
    };
    let model = &imported.model;
    let mass = match brep_core::analysis::mass_properties(model, 1e-6, 200_000) {
        Ok(m) => json!({ "volume": m.signed_volume_mm3, "area": m.surface_area_mm2 }),
        Err(e) => json!({ "code": e.code, "message": e.message }),
    };
    let base = |stage: &str| {
        json!({
            "stage": stage, "protocol": imported.protocol, "bodies": model.bodies.len(),
            "faces": model.faces.len(), "mass": mass.clone(),
        })
    };
    match cad_step::export_step_v9(model) {
        Ok((text, ..)) => {
            fs::write(copy, text).expect("write the copy");
            base("copied")
        }
        Err(e) => {
            let mut report = base("export");
            report["code"] = json!(e.code);
            report["message"] = json!(e.message);
            report
        }
    }
}

fn main() {
    let mut args = env::args().skip(1).map(PathBuf::from);
    let (Some(input), Some(output)) = (args.next(), args.next()) else {
        panic!("usage: external_corpus <input folder> <new output folder>");
    };
    fs::create_dir(&output).expect("the output folder must not exist yet");
    let mut files = Vec::new();
    collect(&input, &mut files);
    files.sort();
    let mut reports = Vec::new();
    for (i, path) in files.iter().enumerate() {
        let name = path.strip_prefix(&input).expect("inside the corpus").display().to_string();
        let copy = format!("{i:03}.step");
        let started = Instant::now();
        let text = String::from_utf8_lossy(&fs::read(path).expect("read a corpus file")).into_owned();
        let mut report = check(&text, &output.join(&copy));
        report["file"] = json!(name);
        report["copy"] = json!(copy);
        report["elapsedMs"] = json!(started.elapsed().as_millis() as u64);
        println!("{}", value_codec::to_string(&report).expect("encode a report"));
        reports.push(report);
    }
    let text = value_codec::to_string(&json!({ "files": reports })).expect("encode the reports");
    fs::write(output.join("kernel.json"), text).expect("write the reports");
}
