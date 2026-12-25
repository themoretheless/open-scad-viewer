#![cfg_attr(
    all(target_arch = "wasm32", not(feature = "web-window")),
    allow(dead_code)
)]
// Studio passes a fresh snapshot to each preview process. Standalone builds
// keep using the embedded files, including when no project directory exists.
macro_rules! project_json {
    ($path:literal) => {{
        let embedded = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/project/", $path));
        #[cfg(feature = "native")]
        let embedded = crate::project::PREVIEW_FILES
            .get()
            .and_then(|files| files.get(concat!("project/", $path)))
            .map_or(embedded, String::as_str);
        embedded
    }};
}

#[path = "modeling/body_edges.rs"]
mod body_edges;
#[cfg(not(feature = "web-window"))]
#[path = "modeling/face_edit.rs"]
mod face_edit;
#[path = "surfaces/surface_match.rs"]
mod surface_match;
#[path = "surfaces/sweep_body.rs"]
mod sweep_body;

#[cfg(feature = "web-window")]
#[path = "selection/body_pick.rs"]
mod body_pick;
#[cfg(not(target_arch = "wasm32"))]
#[path = "integration/bridge.rs"]
mod bridge;
#[cfg(feature = "web-window")]
#[path = "commands/command_panel.rs"]
mod command_panel;
#[cfg(feature = "web-window")]
#[path = "surfaces/curve_match.rs"]
mod curve_match;
#[cfg(feature = "web-window")]
#[path = "shell/dock.rs"]
mod dock;
#[cfg(feature = "web-window")]
#[path = "selection/edge_selection.rs"]
mod edge_selection;
#[cfg(feature = "web-window")]
#[path = "export/export.rs"]
mod export;
#[cfg(feature = "web-window")]
#[path = "export/export_dialog.rs"]
mod export_dialog;
#[cfg(feature = "web-window")]
#[path = "generator/cup_generator.rs"]
mod cup_generator;
#[cfg(feature = "web-window")]
#[path = "generator/generator_dialog.rs"]
mod generator_dialog;
#[cfg(feature = "web-window")]
#[path = "generator/generator_state.rs"]
mod generator_state;
#[cfg(feature = "web-window")]
#[path = "modeling/extrusion.rs"]
mod extrusion;
#[cfg(feature = "web-window")]
#[path = "viewport/floor_grid.rs"]
mod floor_grid;
#[cfg(feature = "web-window")]
#[path = "modeling/split_plane.rs"]
mod split_plane;
#[cfg(feature = "web-window")]
#[path = "selection/subtract_selection.rs"]
mod subtract_selection;
#[cfg(feature = "web-window")]
#[path = "viewport/view_fit.rs"]
mod view_fit;
#[cfg(feature = "native")]
use polygon_core::orbit_projection;
#[cfg(feature = "native")]
#[path = "viewport/gpu_viewport.rs"]
mod gpu_viewport;
#[cfg(feature = "web-window")]
#[path = "scene/group_edit.rs"]
mod group_edit;
#[cfg(feature = "web-window")]
#[path = "state/history.rs"]
mod history;
#[cfg(feature = "web-window")]
#[path = "state/history_timeline.rs"]
mod history_timeline;
#[cfg(feature = "web-window")]
#[path = "surfaces/loft.rs"]
mod loft;
#[cfg(feature = "web-window")]
#[path = "scene/material.rs"]
mod material;
#[cfg(feature = "web-window")]
#[path = "state/model.rs"]
mod model;
#[cfg(feature = "web-window")]
#[path = "surfaces/nurbs.rs"]
mod nurbs;
#[cfg(feature = "web-window")]
#[path = "commands/palette.rs"]
mod palette;
#[cfg(feature = "web-window")]
#[path = "commands/palette_search.rs"]
mod palette_search;
#[cfg(feature = "web-window")]
#[path = "shell/project.rs"]
mod project;
#[cfg(feature = "web-window")]
#[path = "modeling/revolution.rs"]
mod revolution;
#[cfg(feature = "web-window")]
#[path = "scene/scene_bodies.rs"]
mod scene_bodies;
#[cfg(feature = "web-window")]
#[path = "scene/scene_groups.rs"]
mod scene_groups;
#[cfg(feature = "web-window")]
#[path = "surfaces/section_order.rs"]
mod section_order;
#[cfg(feature = "web-window")]
#[path = "sketch/sketch_canvas.rs"]
mod sketch_canvas;
#[cfg(feature = "web-window")]
#[path = "sketch/sketch_document.rs"]
mod sketch_document;
#[cfg(feature = "web-window")]
#[path = "sketch/sketch_outline.rs"]
mod sketch_outline;
#[cfg(feature = "web-window")]
#[path = "sketch/sketch_pick.rs"]
mod sketch_pick;
#[cfg(feature = "web-window")]
#[path = "sketch/slot.rs"]
mod slot;
#[cfg(feature = "web-window")]
#[path = "sketch/slot_draft.rs"]
mod slot_draft;
#[cfg(feature = "web-window")]
#[path = "surfaces/sweep.rs"]
mod sweep;
#[cfg(feature = "web-window")]
#[path = "surfaces/sweep_frames.rs"]
mod sweep_frames;
#[cfg(feature = "web-window")]
#[path = "viewport/viewport.rs"]
mod viewport;
#[cfg(feature = "native")]
#[path = "shell/window.rs"]
mod window;
#[cfg(feature = "web-window")]
#[path = "shell/workbench.rs"]
mod workbench;
#[cfg(feature = "web-window")]
use model::Model;
#[cfg(not(target_arch = "wasm32"))]
use model::ACTIONS;
#[cfg(not(target_arch = "wasm32"))]
use serde_json::{json, Value};
#[cfg(not(target_arch = "wasm32"))]
use std::{error::Error, fs};

#[cfg(not(target_arch = "wasm32"))]
struct Studio {
    model: Model,
}
#[cfg(not(target_arch = "wasm32"))]
impl Studio {
    fn request(&mut self, request: &Value) -> Result<Value, String> {
        let name = request["action"].as_str().ok_or("Expected action")?;
        let args = request["args"].as_array().ok_or("Expected args")?;
        self.invoke(name, args)
    }

    fn invoke(&mut self, name: &str, args: &[Value]) -> Result<Value, String> {
        match name {
            "pickOpenFile" => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("CAD / 3D Models", &["r", "scad", "stl", "obj", "ply", "off"])
                    .add_filter("Rush / OpenSCAD", &["r", "scad"])
                    .add_filter("Mesh (STL, OBJ, PLY, OFF)", &["stl", "obj", "ply", "off"])
                    .pick_file()
                {
                    let ext = path
                        .extension()
                        .and_then(|s| s.to_str())
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    let file_name = path
                        .file_name()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned();
                    if matches!(ext.as_str(), "stl" | "obj" | "ply" | "off") {
                        let bytes = fs::read(&path).map_err(|e| e.to_string())?;
                        let raw = match ext.as_str() {
                            "stl" => mesh_io::import::stl(&bytes),
                            "obj" => mesh_io::import::obj(&bytes),
                            "ply" => mesh_io::import::ply(&bytes),
                            _ => mesh_io::import::off(&bytes),
                        }
                        .map_err(|e| e.message)?;
                        let imported = mesh_io::import::finalize(raw, mesh_io::Weld::DisplayExact)
                            .map_err(|e| e.message)?;
                        let mesh = polygon_core::Mesh {
                            positions: imported.mesh.positions,
                            indices: imported.mesh.indices,
                            uv: None,
                        };
                        self.model.dialog.clear();
                        self.model.load_imported_mesh(file_name, mesh)?;
                    } else {
                        let text = fs::read_to_string(&path).map_err(|e| e.to_string())?;
                        self.model.dialog.clear();
                        self.model.dispatch("setSource", &[json!(text)])?;
                        self.model.name = file_name;
                        self.model.dispatch("renderFull", &[])?;
                        let _ = self.model.dispatch("fitView", &[]);
                    }
                }
            }
            "convertMesh" => {
                if let Some(src_path) = rfd::FileDialog::new()
                    .add_filter("Mesh (STL, OBJ, PLY, OFF)", &["stl", "obj", "ply", "off"])
                    .pick_file()
                {
                    let ext = src_path
                        .extension()
                        .and_then(|s| s.to_str())
                        .unwrap_or_default()
                        .to_ascii_lowercase();
                    let bytes = fs::read(&src_path).map_err(|e| e.to_string())?;
                    let raw = match ext.as_str() {
                        "stl" => mesh_io::import::stl(&bytes),
                        "obj" => mesh_io::import::obj(&bytes),
                        "ply" => mesh_io::import::ply(&bytes),
                        "off" => mesh_io::import::off(&bytes),
                        _ => return Err("Поддерживаются STL, OBJ, PLY и OFF".into()),
                    }
                    .map_err(|e| e.message)?;
                    let imported = mesh_io::import::finalize(raw, mesh_io::Weld::DisplayExact)
                        .map_err(|e| e.message)?;
                    let fmt = self.model.state["exportFormat"].as_str().unwrap_or("stl");
                    let out_ext = if fmt == "stl_binary" { "stl" } else { fmt };
                    let stem = src_path
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .unwrap_or("converted");
                    let view =
                        mesh_io::MeshView::new(&imported.mesh.positions, &imported.mesh.indices);
                    let encoded = if fmt == "3mf" {
                        mesh_io::export_print_mesh(&view, fmt)
                    } else {
                        mesh_io::export(&view, fmt)
                    }
                    .map_err(|e| e.message)?;
                    if let Some(dst_path) = rfd::FileDialog::new()
                        .set_file_name(format!("{stem}.{out_ext}"))
                        .add_filter(out_ext, &[out_ext])
                        .save_file()
                    {
                        fs::write(dst_path, encoded).map_err(|e| e.to_string())?;
                        self.model.dialog.clear();
                    }
                }
            }
            "pickSaveFile" => {
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name(&self.model.name)
                    .save_file()
                {
                    fs::write(path, &self.model.source).map_err(|e| e.to_string())?;
                }
            }
            "saveMesh" => {
                let mut files = export::artifacts(&self.model)?;
                if files.len() == 1 {
                    let file = files.pop().unwrap();
                    if let Some(path) = rfd::FileDialog::new()
                        .set_file_name(&file.name)
                        .add_filter(&file.extension, &[file.extension.as_str()])
                        .save_file()
                    {
                        fs::write(path, file.data).map_err(|e| e.to_string())?;
                        self.model.dialog.clear();
                    }
                } else if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                    export::save_group_files(&folder, files)?;
                    self.model.dialog.clear();
                }
            }
            "saveStl" => {
                let data = self.model.dispatch("exportStl", &[])?;
                if let Some(path) = rfd::FileDialog::new()
                    .set_file_name("model.stl")
                    .save_file()
                {
                    fs::write(path, data["stl"].as_str().unwrap()).map_err(|e| e.to_string())?;
                    self.model.dialog.clear();
                }
            }
            _ => return self.model.dispatch(name, args),
        }
        self.model.dispatch("inspect", &[])
    }
}
#[cfg(not(target_arch = "wasm32"))]
pub fn run() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    #[cfg(feature = "native")]
    if args.is_empty() || args.as_slice() == ["native"] {
        return window::run().map_err(Into::into);
    }
    #[cfg(feature = "native")]
    if matches!(
        args.first().map(String::as_str),
        Some("studio-preview" | "studio-states")
    ) {
        let overrides = serde_json::from_reader(std::io::stdin().lock())?;
        project::PREVIEW_FILES
            .set(overrides)
            .map_err(|_| "Preview already initialized")?;
        if args[0] == "studio-states" {
            println!("{}", preview::catalog()?);
            return Ok(());
        }
        let model = preview::model(args.get(1).map_or("default", String::as_str))?;
        let (width, height) = (1280, 800);
        let scene = viewport::window_scene(&model, [width, height])?;
        let runtime = forma::Runtime::from_scene_ir(&scene.ir)?;
        let mut pixels = vec![0; (width * height * 4) as usize];
        runtime.paint_rgba(&mut pixels, width, height, 1., true)?;
        let mut encoder = png::Encoder::new(std::io::stdout().lock(), width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(&pixels)?;
        return Ok(());
    }
    if args.as_slice() == ["serve-actions"] {
        let mut studio = Studio {
            model: Model::new(),
        };
        return bridge::listen()?
            .serve(|request| studio.request(&request))
            .map_err(Into::into);
    }
    if let Some(name) = args.first() {
        if name == "actions" {
            println!("{}", json!(ACTIONS));
            return Ok(());
        }
        let values = args
            .get(1)
            .map(|a| serde_json::from_str::<Vec<Value>>(a))
            .transpose()?
            .unwrap_or_default();
        let reply = bridge::call(&json!({"action":name,"args":values}))?;
        if let Some(err) = reply["error"].as_str() {
            return Err(err.into());
        }
        println!("{}", reply["result"]);
        return Ok(());
    }

    Err("Usage: openscad-forma-studio native | serve-actions | actions | ACTION '[ARGS]'".into())
}

#[cfg(target_arch = "wasm32")]
mod web {
    #[cfg(feature = "web-window")]
    use super::Model;
    #[cfg(not(feature = "web-window"))]
    use crate::face_edit;
    #[cfg(feature = "web-window")]
    use crate::model::face_edit;
    use serde_json::Value;
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(js_name = partialAnnularPreview)]
    pub fn partial_annular_preview(
        input: &str,
        edge: usize,
        radius: f64,
    ) -> Result<String, JsError> {
        let result =
            face_edit::partial_annular_preview(serde_json::from_str(input)?, &[edge], radius)
                .map_err(|e| JsError::new(&e))?;
        Ok(serde_json::to_string(&result)?)
    }

    #[wasm_bindgen(js_name = connectedEdgeChain)]
    pub fn connected_edge_chain(edges: &str, seeds: &str) -> Result<String, JsError> {
        let edges: Vec<[usize; 2]> = serde_json::from_str(edges)?;
        let seeds: Vec<Value> = serde_json::from_str(seeds)?;
        let seeds = seeds
            .iter()
            .filter_map(|v| v.as_u64().and_then(|n| usize::try_from(n).ok()))
            .collect::<Vec<_>>();
        Ok(serde_json::to_string(&crate::body_edges::connected_chain(
            &edges, &seeds,
        ))?)
    }

    #[wasm_bindgen(js_name = solidBodyEdges)]
    pub fn solid_body_edges(input: &str) -> Result<String, JsError> {
        let body: Value = serde_json::from_str(input)?;
        let mesh = value_codec::from_str(&body["mesh"].to_string())
            .map_err(|e| JsError::new(&e.to_string()))?;
        let edges = crate::body_edges::edges(
            body["id"]
                .as_str()
                .ok_or_else(|| JsError::new("Missing body id"))?,
            &mesh,
            body.get("brep").filter(|v| !v.is_null()),
        )
        .map_err(|e| JsError::new(&e))?;
        Ok(serde_json::to_string(&edges)?)
    }

    #[wasm_bindgen(js_name = planarBodyEdit)]
    pub fn planar_body_edit(input: &str, options: &str) -> Result<String, JsValue> {
        let mut document: Value = serde_json::from_str(input).map_err(JsError::from)?;
        let options: Value = serde_json::from_str(options).map_err(JsError::from)?;
        let id = options["id"]
            .as_str()
            .ok_or_else(|| JsError::new("Select an existing body."))?;
        let bodies = document["bodies"]
            .as_array_mut()
            .ok_or_else(|| JsError::new("Missing bodies"))?;
        let body = bodies
            .iter_mut()
            .find(|b| b["id"] == id)
            .ok_or_else(|| JsError::new("Select an existing body."))?;
        if matches!(
            options["operation"].as_str(),
            Some("chamfer" | "edge-fillet")
        ) {
            use face_edit::EdgeFeature;
            if options["operation"] == "edge-fillet"
                && options["filletMode"] == "open-rim-g2-preview"
            {
                let edges: Vec<usize> =
                    serde_json::from_value(options["edges"].clone()).map_err(JsError::from)?;
                let strip = face_edit::open_rim_strip(
                    body,
                    &edges,
                    options["radius"]
                        .as_f64()
                        .ok_or_else(|| JsError::new("Enter the setback"))?,
                    options["previewSurfaceId"].as_str().unwrap_or(""),
                )
                .map_err(|e| JsError::new(&e))?;
                if document["surfaces"].is_null() {
                    document["surfaces"] = serde_json::json!([]);
                }
                document["surfaces"]
                    .as_array_mut()
                    .ok_or_else(|| JsError::new("Invalid surfaces"))?
                    .push(strip);
                return serde_json::to_string(&document).map_err(|e| JsError::from(e).into());
            }
            let feature = if options["operation"] == "chamfer" {
                EdgeFeature::Chamfer
            } else {
                match options["filletMode"].as_str() {
                    Some("constant") => EdgeFeature::Constant,
                    Some("variable") => EdgeFeature::Variable(
                        options["endRadius"]
                            .as_f64()
                            .ok_or_else(|| JsError::new("Enter radius B"))?,
                    ),
                    Some("corner") => EdgeFeature::Corner,
                    Some("rounded-rim-g2-body") => EdgeFeature::RoundedRim,
                    Some("rounded-rim-g2-preview") => EdgeFeature::RoundedPreview,
                    Some("open-rim-g2-body") => EdgeFeature::OpenRim(
                        options["endRadius"]
                            .as_f64()
                            .ok_or_else(|| JsError::new("Enter setback B"))?,
                    ),
                    _ => return Err(JsError::new("Unsupported fillet mode").into()),
                }
            };
            let edges: Vec<usize> =
                serde_json::from_value(options["edges"].clone()).map_err(JsError::from)?;
            let size = options["radius"]
                .as_f64()
                .ok_or_else(|| JsError::new("Invalid edge feature size"))?;
            *body = face_edit::edit_edge_body(
                body.take(),
                &edges,
                size,
                feature,
                options["segments"].as_u64().unwrap_or(12) as usize,
            )
            .map_err(|e| JsError::new(&e))?;
            return Ok(serde_json::to_string(&document).map_err(JsError::from)?);
        }
        let amount = options["distance"]
            .as_f64()
            .ok_or_else(|| JsError::new("Enter a finite distance."))?;
        if options["operation"] == "split" {
            let axis = options["axis"]
                .as_str()
                .ok_or_else(|| JsError::new("Choose a split axis."))?;
            let [positive, mut negative] =
                face_edit::split_body(body.take(), axis, amount).map_err(|e| JsError::new(&e))?;
            *body = positive;
            negative["id"] = Value::from("preview-split");
            bodies.push(negative);
            return Ok(serde_json::to_string(&document).map_err(JsError::from)?);
        }
        let (action, faces) = match options["operation"].as_str() {
            Some("push") => (
                "push",
                vec![serde_json::from_value(options["face"].clone()).map_err(JsError::from)?],
            ),
            Some("shell") => (
                "shell",
                serde_json::from_value(options["openings"].clone()).map_err(JsError::from)?,
            ),
            _ => return Err(JsError::new("Unsupported planar edit.").into()),
        };
        *body = face_edit::edit_body(action, body.take(), &faces, amount).map_err(|e| {
            let retained = matches!(e, face_edit::PlanarError::RetainedShell);
            let error = js_sys::Error::new(&String::from(e));
            if retained {
                error.set_name("DirectSolidCapabilityError");
                if let Err(e) = js_sys::Reflect::set(
                    &error,
                    &"code".into(),
                    &"BREP_ANALYTIC_SHELL_REFUSED".into(),
                ) {
                    return e;
                }
            }
            JsValue::from(error)
        })?;
        Ok(serde_json::to_string(&document).map_err(JsError::from)?)
    }

    #[wasm_bindgen(js_name = surfaceEdit)]
    pub fn surface_edit(
        prepare: bool,
        input: &str,
        reference: &str,
        edited: &str,
        options: &str,
    ) -> Result<String, JsError> {
        let surfaces: Vec<Value> = serde_json::from_str(input)?;
        let edit = crate::surface_match::web_edit(
            prepare,
            &surfaces,
            [reference, edited],
            &serde_json::from_str(options)?,
        )
        .map_err(|e| JsError::new(&e))?;
        Ok(serde_json::to_string(&edit)?)
    }

    fn parse_vc(input: &str) -> Result<value_codec::Value, JsError> {
        value_codec::from_str(input).map_err(|e| JsError::new(&e.to_string()))
    }

    #[wasm_bindgen(js_name = skadisVoronoiDefaultsJson)]
    pub fn skadis_voronoi_defaults_json() -> String {
        mechanical_core::generators::skadis_schema::SkadisVoronoiBoxParams::default()
            .to_value()
            .to_string()
    }

    #[wasm_bindgen(js_name = legacyBoxDefaultsJson)]
    pub fn legacy_box_defaults_json() -> String {
        mechanical_core::generators::skadis_schema::LegacyBoxParams::default()
            .to_value()
            .to_string()
    }

    #[wasm_bindgen(js_name = skadisVoronoiPresetsJson)]
    pub fn skadis_voronoi_presets_json() -> String {
        mechanical_core::generators::skadis_presets::skadis_voronoi_presets_json().to_string()
    }

    #[wasm_bindgen(js_name = parseSkadisVoronoiBoxJson)]
    pub fn parse_skadis_voronoi_box_json(input: &str) -> Result<String, JsError> {
        let v = parse_vc(input)?;
        let p = mechanical_core::generators::skadis_validation::parse_skadis_voronoi_box_value(&v)
            .map_err(|e| JsError::new(&e))?;
        Ok(p.to_value().to_string())
    }

    #[wasm_bindgen(js_name = parseLegacyBoxJson)]
    pub fn parse_legacy_box_json(input: &str) -> Result<String, JsError> {
        let v = parse_vc(input)?;
        let (legacy, unified) =
            mechanical_core::generators::skadis_validation::parse_legacy_box_value(&v)
                .map_err(|e| JsError::new(&e))?;
        Ok(value_codec::json!({
            "legacy": legacy.to_value(),
            "unified": unified.to_value(),
        })
        .to_string())
    }

    #[wasm_bindgen(js_name = computeSkadisLayoutJson)]
    pub fn compute_skadis_layout_json(input: &str) -> Result<String, JsError> {
        let v = parse_vc(input)?;
        let p = mechanical_core::generators::skadis_validation::coerce_skadis_voronoi_box_value(&v)
            .map_err(|e| JsError::new(&e))?;
        Ok(mechanical_core::generators::skadis_layout::compute_skadis_layout(&p)
            .to_value()
            .to_string())
    }

    #[wasm_bindgen(js_name = summarizeSkadisBox)]
    pub fn summarize_skadis_box_wasm(input: &str, locale: &str) -> Result<String, JsError> {
        let v = parse_vc(input)?;
        let p = mechanical_core::generators::skadis_validation::coerce_skadis_voronoi_box_value(&v)
            .map_err(|e| JsError::new(&e))?;
        Ok(mechanical_core::generators::skadis_layout::summarize_skadis_box(&p, locale))
    }

    #[wasm_bindgen(js_name = generateSkadisVoronoiBox)]
    pub fn generate_skadis_voronoi_box_wasm(input: &str, locale: &str) -> Result<String, JsError> {
        let v = parse_vc(input)?;
        mechanical_core::generators::skadis_scad::generate_skadis_voronoi_box_value(&v, locale)
            .map_err(|e| JsError::new(&e))
    }

    #[wasm_bindgen(js_name = generateLegacyBox)]
    pub fn generate_legacy_box_wasm(input: &str) -> Result<String, JsError> {
        let v = parse_vc(input)?;
        mechanical_core::generators::legacy_box::generate_legacy_box_value(&v)
            .map_err(|e| JsError::new(&e))
    }

    #[wasm_bindgen(js_name = generateBushing)]
    pub fn generate_bushing_wasm(input: &str) -> Result<String, JsError> {
        let v = parse_vc(input)?;
        mechanical_core::generators::bushing::generate_bushing_value(&v)
            .map_err(|e| JsError::new(&e))
    }

    #[wasm_bindgen(js_name = computeBushingSuggestionsJson)]
    pub fn compute_bushing_suggestions_json(changed_key: &str, input: &str) -> Result<String, JsError> {
        let v = parse_vc(input)?;
        Ok(mechanical_core::generators::bushing::compute_bushing_suggestions_value(changed_key, &v).to_string())
    }

    #[wasm_bindgen(js_name = standardMetricPitch)]
    pub fn standard_metric_pitch_wasm(diameter: f64) -> f64 {
        mechanical_core::generators::bushing::standard_metric_pitch(diameter)
    }

    #[wasm_bindgen(js_name = fdmRadialClearance)]
    pub fn fdm_radial_clearance_wasm(diameter: f64) -> f64 {
        mechanical_core::generators::bushing::fdm_radial_clearance(diameter)
    }

    #[wasm_bindgen(js_name = generateSpinner)]
    pub fn generate_spinner_wasm(input: &str) -> Result<String, JsError> {
        let v = parse_vc(input)?;
        mechanical_core::generators::spinner::generate_spinner_value(&v)
            .map_err(|e| JsError::new(&e))
    }

    #[wasm_bindgen(js_name = generateSpinnerSafe)]
    pub fn generate_spinner_safe_wasm(input: &str) -> Result<String, JsError> {
        let v = parse_vc(input)?;
        mechanical_core::generators::spinner::generate_spinner_safe_value(&v)
            .map_err(|e| JsError::new(&e))
    }

    #[wasm_bindgen(js_name = computeSpinnerSuggestionsJson)]
    pub fn compute_spinner_suggestions_json(changed_name: &str, input: &str) -> Result<String, JsError> {
        let v = parse_vc(input)?;
        Ok(mechanical_core::generators::spinner::compute_spinner_suggestions_value(changed_name, &v).to_string())
    }

    #[wasm_bindgen(js_name = createMechanicalDocumentJson)]
    pub fn create_mechanical_document_json(input: &str) -> Result<String, JsError> {
        let v = parse_vc(input)?;
        mechanical_core::generators::spinner::create_mechanical_document_value(&v)
            .map(|v| v.to_string())
            .map_err(|e| JsError::new(&e))
    }

    #[cfg(feature = "web-window")]
    #[wasm_bindgen]
    pub struct Solid {
        model: Model,
    }

    #[cfg(feature = "web-window")]
    #[wasm_bindgen]
    impl Solid {
        #[wasm_bindgen(constructor)]
        pub fn new() -> Self {
            Self {
                model: Model::new(),
            }
        }

        pub fn window(&self, width: u32, height: u32) -> Result<forma::Runtime, JsError> {
            if width == 0 || height == 0 || width > 4096 || height > 4096 {
                return Err(JsError::new("Invalid window dimensions"));
            }
            let scene = crate::viewport::window_scene(&self.model, [width, height])
                .map_err(|e| JsError::new(&e))?;
            forma::Runtime::from_scene_ir(&scene.ir).map_err(|e| JsError::new(&e))
        }
        pub fn dispatch(&mut self, action: &str, arguments: &str) -> Result<String, JsError> {
            let args: Vec<Value> = serde_json::from_str(arguments)?;
            let result = self
                .model
                .dispatch(action, &args)
                .map_err(|e| JsError::new(&e))?;
            Ok(serde_json::to_string(&result)?)
        }
    }
}

#[cfg(feature = "native")]
#[path = "shell/preview.rs"]
mod preview;
