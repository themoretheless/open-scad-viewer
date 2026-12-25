//! Import every NIST AP203 original through the protocol-independent geometry
//! route and print one JSON record per file (name, hash, outcome).
//!
//! Usage: cargo run -p cad-step --example ap203_corpus -- <NIST-PMI-STEP-Files>
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

fn files(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(|entry| entry.ok().map(|entry| entry.path()))
                .filter(|path| path.extension().is_some_and(|ext| ext == "stp"))
                .collect()
        })
        .unwrap_or_default();
    out.sort();
    out
}

fn main() {
    let root = std::env::args()
        .nth(1)
        .expect("usage: ap203_corpus <NIST-PMI-STEP-Files>");
    let root = PathBuf::from(root);
    let mut records = Vec::new();
    for family in ["AP203 geometry only", "AP203 with PMI"] {
        for path in files(&root.join(family)) {
            let name = path
                .strip_prefix(&root)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let text = std::fs::read_to_string(&path).expect("read STEP file");
            let sha256: String = Sha256::digest(text.as_bytes())
                .iter()
                .map(|byte| format!("{byte:02x}"))
                .collect();
            let record = match cad_step::import_step_geometry(&text) {
                Ok(imported) => format!(
                    "{{\"file\":\"{name}\",\"sha256\":\"{sha256}\",\"bytes\":{},\"status\":\"ok\",\"protocol\":\"{}\",\"faces\":{},\"edges\":{},\"shells\":{},\"bodies\":{},\"vertices\":{},\"tolerance_mm\":{}}}",
                    text.len(),
                    imported.protocol,
                    imported.model.faces.len(),
                    imported.model.edges.len(),
                    imported.model.shells.len(),
                    imported.model.bodies.len(),
                    imported.model.vertices.len(),
                    imported.model.tolerance_mm,
                ),
                Err(error) => {
                    let message = error.message.replace('\\', "\\\\").replace('"', "\\\"");
                    format!(
                        "{{\"file\":\"{name}\",\"sha256\":\"{sha256}\",\"bytes\":{},\"status\":\"error\",\"code\":\"{}\",\"message\":\"{message}\"}}",
                        text.len(),
                        error.code,
                    )
                }
            };
            records.push(record);
        }
    }
    println!("[");
    println!("  {}", records.join(",\n  "));
    println!("]");
}
