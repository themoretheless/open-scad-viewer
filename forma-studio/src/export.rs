use crate::model::Model;
use geometry_ops::solid_program::Node;
use polygon_core::Mesh;
use serde_json::Value;
use std::{
    borrow::Cow,
    io::{Cursor, Write},
    path::Path,
    sync::LazyLock,
};

pub fn presets() -> &'static Value {
    static PRESETS: LazyLock<Value> = LazyLock::new(|| {
        serde_json::from_str(include_str!("../project/export-quality.json")).unwrap()
    });
    &PRESETS
}

pub struct Artifact {
    pub name: String,
    pub extension: String,
    pub data: Vec<u8>,
}

fn rebuild(model: &Model, quality: &str, split: bool) -> Result<Vec<Mesh>, String> {
    let mut program = model
        .build_program
        .clone()
        .ok_or("Нет собранной геометрии")?;
    if split {
        program.roots.clone_from(&model.scene_part_roots);
    }
    let boost = presets()[quality]["boost"]
        .as_f64()
        .ok_or("Unknown quality")?;
    if boost != 1. {
        for node in &mut program.nodes {
            match node {
                Node::Sphere { segments, .. }
                | Node::Cylinder { segments, .. }
                | Node::RevolveProfile { segments, .. } => {
                    *segments = ((*segments as f64 * boost).round() as usize).min(256);
                }
                _ => {}
            }
        }
    }
    match polygon_core::solid::program::execute(&program, 1_000_000) {
        Ok(m) => Ok(m),
        Err(err) if err.message.contains("Boolean") && model.scene_part_roots.len() > 1 => {
            program.roots.clone_from(&model.scene_part_roots);
            polygon_core::solid::program::execute(&program, 1_000_000).map_err(|e| e.message)
        }
        Err(err) => Err(err.message),
    }
}

fn encode(meshes: &[Mesh], format: &str) -> Result<Vec<u8>, String> {
    let mut positions = Vec::new();
    let mut indices = Vec::new();
    for mesh in meshes {
        let offset = positions.len() / 3;
        positions.extend_from_slice(&mesh.positions);
        indices.extend(mesh.indices.iter().map(|i| i + offset));
    }
    let view = mesh_io::MeshView::new(&positions, &indices);
    if format == "3mf" {
        mesh_io::export_print_mesh(&view, format)
    } else {
        mesh_io::export(&view, format)
    }
    .map_err(|e| e.message)
}

fn encode_files(model: &Model, meshes: &[Mesh]) -> Result<Vec<Artifact>, String> {
    let format = model.state["exportFormat"].as_str().ok_or("Нет формата")?;
    let ext = if format == "stl_binary" {
        "stl"
    } else {
        format
    };
    let stem = Path::new(&model.name)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("model");
    let make = |name, group: &[Mesh]| -> Result<Artifact, String> {
        Ok(Artifact {
            name,
            extension: ext.into(),
            data: encode(group, format)?,
        })
    };
    if meshes.len() == 1 || model.state["exportSplit"] != true {
        return Ok(vec![make(format!("{stem}.{ext}"), meshes)?]);
    }
    let mut files = Vec::new();
    let mut bytes = 0;
    for (index, mesh) in meshes.iter().enumerate() {
        let file = make(
            format!("{stem}-{}.{ext}", index + 1),
            std::slice::from_ref(mesh),
        )?;
        bytes += file.data.len();
        if bytes > 20 * 1024 * 1024 {
            return Err("Экспорт превышает 20 МиБ".into());
        }
        files.push(file);
    }
    if model.state["exportZip"] != true {
        return Ok(files);
    }
    let mut archive = zip::ZipWriter::new(Cursor::new(Vec::new()));
    for file in files {
        archive
            .start_file(
                file.name,
                zip::write::SimpleFileOptions::default()
                    .compression_method(zip::CompressionMethod::Stored),
            )
            .map_err(|e| e.to_string())?;
        archive.write_all(&file.data).map_err(|e| e.to_string())?;
    }
    Ok(vec![Artifact {
        name: format!("{stem}.zip"),
        extension: "zip".into(),
        data: archive.finish().map_err(|e| e.to_string())?.into_inner(),
    }])
}

pub fn artifacts(model: &Model) -> Result<Vec<Artifact>, String> {
    if !model.can_export() {
        return Err("Для экспорта нужна собранная модель".into());
    }
    let quality = model.state["exportQuality"].as_str().unwrap_or("viewport");
    let candidates: &[&str] = match quality {
        "ultra" => &["ultra", "high", "viewport"],
        "high" => &["high", "viewport"],
        _ => &["viewport"],
    };
    let split = model.state["exportSplit"] == true && model.scene_part_roots.len() > 1;
    for q in candidates {
        let mut meshes = if model.meshes.is_empty() || (*q == "viewport" && !split) {
            Cow::Borrowed(&model.meshes)
        } else {
            match rebuild(model, q, split) {
                Ok(meshes)
                    if !meshes.is_empty() && (split || meshes.len() == model.meshes.len()) =>
                {
                    Cow::Owned(meshes)
                }
                Err(reason) if *q == "viewport" => return Err(reason),
                _ => continue,
            }
        };
        let segments = (24. * presets()[q]["boost"].as_f64().unwrap_or(1.)) as usize;
        let mut body_error = None;
        for (brep, display) in model.brep_bodies() {
            let mesh = if *q == "viewport" {
                Ok(display.clone())
            } else {
                crate::nurbs::body_mesh(brep, segments)
            };
            match mesh {
                Ok(mesh) => meshes.to_mut().push(mesh),
                Err(error) => {
                    body_error = Some(error);
                    break;
                }
            }
        }
        if let Some(error) = body_error {
            if *q == "viewport" {
                return Err(error);
            }
            continue;
        }
        let files = encode_files(model, &meshes);
        if files.is_ok() || *q == "viewport" {
            return files;
        }
    }
    Err("Нет геометрии".into())
}

#[cfg(feature = "native")]
pub fn save_group_files(folder: &Path, files: Vec<Artifact>) -> Result<(), String> {
    use std::fs;
    let mut created = Vec::new();
    for artifact in files {
        let path = folder.join(artifact.name);
        let write = fs::File::create_new(&path).and_then(|mut file| {
            created.push(path);
            file.write_all(&artifact.data)
        });
        if let Err(error) = write {
            for path in created {
                let _ = fs::remove_file(path);
            }
            return Err(error.to_string());
        }
    }
    Ok(())
}
