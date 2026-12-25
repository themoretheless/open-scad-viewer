//! Meshes every STEP file under a folder the way the editor shows it and prints the volume
//! of each closed mesh, to compare with an independent reader.
//!
//! external_corpus_display <input folder> [segments]
use std::{env, fs, path::PathBuf, time::Instant};

fn main() {
    let mut args = env::args().skip(1);
    let input = PathBuf::from(args.next().expect("usage: external_corpus_display <folder> [segments]"));
    let segments = args.next().map_or(8, |s| s.parse().expect("segments"));
    let mut folders = vec![input];
    let mut files = Vec::new();
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).expect("read the corpus folder") {
            let path = entry.expect("read a corpus entry").path();
            let kind = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
            if path.is_dir() {
                folders.push(path);
            } else if matches!(kind.as_deref(), Some("stp" | "step")) {
                files.push(path);
            }
        }
    }
    files.sort();
    for path in files {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let text = String::from_utf8_lossy(&fs::read(&path).expect("read a corpus file")).into_owned();
        let imported = match cad_step::import_step_geometry(&text) {
            Ok(imported) => imported,
            Err(e) => {
                println!("{name}\timport\t{}", e.message);
                continue;
            }
        };
        let started = Instant::now();
        match geometry_bridge::brep::nurbs_structural(&imported.model, segments) {
            Ok(mesh) => {
                let point = |i: usize| {
                    let at = i * 3;
                    [0, 1, 2].map(|k| mesh.built.mesh.positions[at + k])
                };
                let volume: f64 = mesh
                    .built
                    .mesh
                    .indices
                    .as_chunks::<3>().0.iter()
                    .map(|t| {
                        let [a, b, c] = [t[0], t[1], t[2]].map(point);
                        (a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2])
                            + a[2] * (b[0] * c[1] - b[1] * c[0]))
                            / 6.
                    })
                    .sum();
                println!(
                    "{name}\tmeshed\t{volume}\t{}\t{}",
                    mesh.built.mesh.indices.len() / 3,
                    started.elapsed().as_millis()
                );
            }
            Err(e) => println!("{name}\trefused\t{} {}", e.code, e.message),
        }
    }
}
