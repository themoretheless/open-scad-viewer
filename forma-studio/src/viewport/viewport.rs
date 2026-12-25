use crate::{model::Model, workbench};
use base64::{engine::general_purpose::STANDARD, Engine};
use forma::{
    form_document::{Document, Image, SceneIr},
    Runtime,
};
use serde_json::{json, Value};

fn sketch_bar_height(height: u32) -> f64 {
    46_f64.min(f64::from(height) / 2.)
}

fn sketch_toolbar(model: &Model, width: f64, height: f64) -> Result<Document, String> {
    use std::{cell::RefCell, collections::HashMap};
    thread_local! {
        static FILES_BY_TOOL: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
    }
    let project = workbench::project();
    let active_tool = model.state["sketchTool"].as_str().unwrap_or_default();
    let files_str = FILES_BY_TOOL.with(|cache| -> Result<String, String> {
        if let Some(hit) = cache.borrow().get(active_tool) {
            return Ok(hit.clone());
        }
        let mut files = json!({"SketchTools.ui":include_str!("../../project/sketch/SketchTools.ui"),
            "SketchIcon.component.ui":include_str!("../../project/shared/SketchIcon.component.ui"),"ToolButton.component.ui":include_str!("../../project/shared/ToolButton.component.ui")});
        for (id, _) in project["sketchTools"]
            .as_object()
            .ok_or("Missing sketch tools")?
        {
            let path = project["icons"][id].as_str().ok_or("Missing sketch icon")?;
            let color = if active_tool == id.as_str() { "#d69a58" } else { "#b7b5b1" };
            let source = format!("icons/{id}.svg");
            files[&source] = json!(format!(
                r#"<svg viewBox="0 0 24 24"><path d="{path}" fill="none" stroke="{color}" stroke-width="1.8"/></svg>"#
            ));
        }
        let built = files.to_string();
        cache.borrow_mut().insert(active_tool.to_owned(), built.clone());
        Ok(built)
    })?;
    let mut tools = Vec::new();
    for (id, labels) in project["sketchTools"]
        .as_object()
        .ok_or("Missing sketch tools")?
    {
        let path = project["icons"][id].as_str().ok_or("Missing sketch icon")?;
        let active = active_tool == id.as_str();
        let source = format!("icons/{id}.svg");
        tools.push(json!({"id":id,"source":source,"path":path,"label":labels["ru"],"active":active,"disabled":false,"tab":if active{0}else{-1}}));
    }
    let state = json!({"barWidth":width,"barHeight":height,"buttonWidth":(width/tools.len() as f64).min(36.),"tools":tools});
    crate::project::document(&files_str, "SketchTools.ui", &state)
}

pub fn planar_panel_height(model: &Model) -> u32 {
    let exact_fillet = model.dialog == "edge-fillet" && model.selected_nurbs.is_some();
    let mode = model.state["filletMode"].as_str().unwrap_or("constant");
    let brep_hint = matches!(model.dialog.as_str(), "chamfer" | "edge-fillet")
        && model.selected_nurbs.is_some()
        && (!exact_fillet || matches!(mode, "constant" | "variable" | "corner"));
    let hint_inner = if brep_hint { 76 } else { 36 };
    let mut h = 36 + (hint_inner + 10);
    if model.state["faceDistanceError"].is_string() {
        h += 34;
    }
    if exact_fillet {
        h += 124;
        if matches!(mode, "variable" | "open-rim-g2-body") {
            h += 34;
        }
    }
    if !model.radius_free_rim() {
        h += 34;
    }
    if model.dialog == "split"
        || (model.dialog == "edge-fillet" && model.selected_nurbs.is_none())
    {
        h += 34;
    }
    if model.dialog == "shell" {
        h += 24;
    }
    h += 8 + 38 + 4;
    h
}

pub fn isometric_camera() -> [f64; 3] {
    [std::f64::consts::FRAC_PI_4, (1. / 2f64.sqrt()).atan(), 1.]
}

pub(crate) struct ColoredMesh<'a> {
    pub mesh: &'a polygon_core::Mesh,
    pub selected: bool,
    pub material: Option<&'a crate::material::Material>,
    pub part_rgba: [f32; 4],
}

pub(crate) fn visible_meshes_colored(model: &Model) -> Vec<ColoredMesh<'_>> {
    let editor = model.state["editorOpen"] == true;
    let isolated = model.state["isolated"] == true;
    let planar_preview = model.face_preview.as_ref().filter(|_| {
        !editor
            && matches!(
                model.dialog.as_str(),
                "pushPull" | "shell" | "split" | "chamfer" | "edge-fillet"
            )
    });
    let mut out = Vec::new();
    if !model.part_meshes.is_empty() {
        let mut previewed_body = None;
        for (p, part_mesh) in model.part_meshes.iter().enumerate() {
            let body_idx = model
                .part_body_index
                .get(p)
                .copied()
                .unwrap_or(0)
                .min(model.scene_meshes.len().saturating_sub(1));
            if isolated && model.selected != Some(body_idx) {
                continue;
            }
            let selected = !editor && model.body_highlighted(body_idx);
            let material = if editor {
                None
            } else {
                model
                    .groups
                    .materials
                    .get(body_idx)
                    .and_then(Option::as_ref)
            };
            let part_rgba = model
                .part_colors
                .get(p)
                .copied()
                .unwrap_or(crate::model::AUTO_PALETTE[p % crate::model::AUTO_PALETTE.len()]);
            if selected {
                if let Some(prev) = planar_preview {
                    if previewed_body != Some(body_idx) {
                        previewed_body = Some(body_idx);
                        out.push(ColoredMesh {
                            mesh: prev,
                            selected: true,
                            material,
                            part_rgba,
                        });
                    }
                    continue;
                }
            }
            out.push(ColoredMesh {
                mesh: part_mesh,
                selected,
                material,
                part_rgba,
            });
        }
    } else {
        let meshes = if editor {
            &model.meshes
        } else {
            &model.scene_meshes
        };
        for (i, mesh) in meshes.iter().enumerate() {
            if isolated && model.selected != Some(i) {
                continue;
            }
            let selected = !editor && model.body_highlighted(i);
            let material = if editor {
                None
            } else {
                model.groups.materials.get(i).and_then(Option::as_ref)
            };
            let mesh = planar_preview.filter(|_| selected).unwrap_or(mesh);
            out.push(ColoredMesh {
                mesh,
                selected,
                material,
                part_rgba: crate::model::AUTO_PALETTE[i % crate::model::AUTO_PALETTE.len()],
            });
        }
    }
    let base_idx = model.part_meshes.len();
    let preview = model
        .loft
        .preview(&model.groups)
        .filter(|_| matches!(model.dialog.as_str(), "loft" | "sweep"));
    let combined = model
        .loft
        .sweep
        .as_ref()
        .filter(|s| preview.is_some() && s.combines());
    let matched = model
        .curve_match
        .preview(&model.groups)
        .filter(|_| matches!(model.dialog.as_str(), "surfaceMatch" | "surfacePreparation"));
    if !editor && !isolated {
        for (i, (_, item)) in model.groups.nurbs.iter().enumerate() {
            let matched_cur = matched.filter(|(index, _)| *index == i).or_else(|| {
                model
                    .curve_match
                    .reference_preview(&model.groups)
                    .filter(|(index, _)| *index == i && model.dialog == "surfacePreparation")
            });
            let replacement = combined.and_then(|s| {
                s.replacements
                    .iter()
                    .find(|(id, _)| item.definition["id"] == id.as_str())
            });
            let object = match replacement {
                Some((_, Some(candidate))) => candidate.as_ref(),
                Some((_, None)) => continue,
                None => matched_cur.map_or(item.as_ref(), |(_, o)| o),
            };
            if let crate::nurbs::Display::Surface(mesh) | crate::nurbs::Display::Body(mesh) =
                &object.display
            {
                out.push(ColoredMesh {
                    mesh: planar_preview
                        .filter(|_| model.selected_nurbs == Some(i))
                        .unwrap_or(mesh),
                    selected: replacement.is_some()
                        || matched_cur.is_some()
                        || model.nurbs_highlighted(i),
                    material: None,
                    part_rgba: crate::model::AUTO_PALETTE
                        [(base_idx + i) % crate::model::AUTO_PALETTE.len()],
                });
            }
        }
    }
    if let Some(o) = preview.filter(|_| combined.is_none()) {
        if let crate::nurbs::Display::Surface(mesh) | crate::nurbs::Display::Body(mesh) = &o.display
        {
            out.push(ColoredMesh {
                mesh,
                selected: true,
                material: None,
                part_rgba: crate::model::AUTO_PALETTE[0],
            });
        }
    }
    if !editor && (model.dialog == "split" || model.rim_mode() == "open-rim-g2-preview") {
        if let Some(m) = &model.split_preview {
            out.push(ColoredMesh {
                mesh: m,
                selected: false,
                material: None,
                part_rgba: crate::model::AUTO_PALETTE[1],
            });
        }
    }
    out
}

pub(crate) fn visible_meshes(
    model: &Model,
) -> impl Iterator<
    Item = (
        &polygon_core::Mesh,
        bool,
        Option<&crate::material::Material>,
    ),
> {
    let meshes = if model.state["editorOpen"] == true {
        &model.meshes
    } else {
        &model.scene_meshes
    };
    let editor = model.state["editorOpen"] == true;
    let isolated = model.state["isolated"] == true;
    let planar_preview = model.face_preview.as_ref().filter(|_| {
        !editor
            && matches!(
                model.dialog.as_str(),
                "pushPull" | "shell" | "split" | "chamfer" | "edge-fillet"
            )
    });
    let bodies = meshes.iter().enumerate().filter_map(move |(i, mesh)| {
        let selected = model.body_highlighted(i);
        if isolated && model.selected != Some(i) {
            return None;
        }
        let material = if editor {
            None
        } else {
            model.groups.materials[i].as_ref()
        };
        let mesh = planar_preview.filter(|_| selected).unwrap_or(mesh);
        Some((mesh, selected, material))
    });
    let objects = model
        .groups
        .nurbs
        .iter()
        .enumerate()
        .filter(move |_| !editor && !isolated);
    let preview = model
        .loft
        .preview(&model.groups)
        .filter(|_| matches!(model.dialog.as_str(), "loft" | "sweep"));
    let combined = model
        .loft
        .sweep
        .as_ref()
        .filter(|s| preview.is_some() && s.combines());
    let matched = model
        .curve_match
        .preview(&model.groups)
        .filter(|_| matches!(model.dialog.as_str(), "surfaceMatch" | "surfacePreparation"));
    let surfaces = objects.filter_map(move |(i, (_, item))| {
        let matched = matched.filter(|(index, _)| *index == i).or_else(|| {
            model
                .curve_match
                .reference_preview(&model.groups)
                .filter(|(index, _)| *index == i && model.dialog == "surfacePreparation")
        });
        let replacement = combined.and_then(|s| {
            s.replacements
                .iter()
                .find(|(id, _)| item.definition["id"] == id.as_str())
        });
        let object = match replacement {
            Some((_, candidate)) => candidate.as_deref()?,
            None => matched
                .filter(|(index, _)| *index == i)
                .map_or(item.as_ref(), |(_, o)| o),
        };
        match &object.display {
            crate::nurbs::Display::Surface(mesh) | crate::nurbs::Display::Body(mesh) => Some((
                planar_preview
                    .filter(|_| model.selected_nurbs == Some(i))
                    .unwrap_or(mesh),
                replacement.is_some()
                    || matched.is_some_and(|(index, _)| index == i)
                    || model.nurbs_highlighted(i),
                None,
            )),
            _ => None,
        }
    });
    let preview = preview
        .filter(|_| combined.is_none())
        .and_then(|o| match &o.display {
            crate::nurbs::Display::Surface(mesh) | crate::nurbs::Display::Body(mesh) => {
                Some((mesh, true, None))
            }
            _ => None,
        });
    let half = model
        .split_preview
        .iter()
        .filter(move |_| {
            !editor && (model.dialog == "split" || model.rim_mode() == "open-rim-g2-preview")
        })
        .map(|m| (m, false, None));
    bodies.chain(surfaces).chain(preview).chain(half)
}

fn cutting_plane(model: &Model) -> Option<(usize, f64, &polygon_core::Mesh)> {
    if model.dialog != "split" {
        return None;
    }
    let mesh = model
        .selected
        .and_then(|i| model.scene_meshes.get(i))
        .or_else(
            || match &model.groups.nurbs.get(model.selected_nurbs?)?.1.display {
                crate::nurbs::Display::Body(mesh) => Some(mesh),
                _ => None,
            },
        )?;
    let axis = match model.state["splitAxis"].as_str()? {
        "x" => 0,
        "y" => 1,
        "z" => 2,
        _ => return None,
    };
    let distance =
        geometry_ops::cad_quantity::parse(model.state["faceDistanceInput"].as_str()?, "length")
            .ok()?;
    Some((axis, distance, mesh))
}

fn plane_center(axis: usize, distance: f64, mesh: &polygon_core::Mesh) -> Option<[f64; 3]> {
    let (min, max) =
        polygon_core::scene_flatten::bounds(std::slice::from_ref(&mesh.positions)).ok()?;
    let mut center = std::array::from_fn(|i| (min[i] + max[i]) * 0.5);
    center[axis] = distance;
    Some(center)
}

fn default_shade_palette_rgba(selected: bool) -> &'static [[u8; 3]; 1025] {
    static BASE: std::sync::OnceLock<[[u8; 3]; 1025]> = std::sync::OnceLock::new();
    static SELECTED: std::sync::OnceLock<[[u8; 3]; 1025]> = std::sync::OnceLock::new();
    let hue: f64 = if selected { 266. } else { 220. };
    let build = || {
        std::array::from_fn(|step| {
            let lightness = step as f64 / 1024.;
            let chroma = 0.45 * lightness.min(1. - lightness);
            [0., 8., 4.].map(|n| {
                let k = (n + hue / 30.) % 12.;
                let channel = lightness - chroma * (k - 3.).min(9. - k).clamp(-1., 1.);
                (255. * channel).round() as u8
            })
        })
    };
    if selected {
        SELECTED.get_or_init(build)
    } else {
        BASE.get_or_init(build)
    }
}

fn default_shade_palette(selected: bool) -> &'static [String; 1025] {
    static BASE: std::sync::OnceLock<[String; 1025]> = std::sync::OnceLock::new();
    static SELECTED: std::sync::OnceLock<[String; 1025]> = std::sync::OnceLock::new();
    let rgba = default_shade_palette_rgba(selected);
    let build = || {
        std::array::from_fn(|step| {
            let [r, g, b] = rgba[step];
            let color = u32::from_be_bytes([0, r, g, b]);
            format!("#{color:06x}")
        })
    };
    if selected {
        SELECTED.get_or_init(build)
    } else {
        BASE.get_or_init(build)
    }
}

fn mesh_layer(model: &Model, width: f64, height: f64) -> Result<Option<Image>, String> {
    let mut faces: Vec<(f64, (Vec<[f64; 2]>, String))> = Vec::new();
    let [yaw, pitch, zoom] = model.camera;
    let scale = width.min(height) * zoom / 160.;
    let half_w = width * 0.5 - model.view_center[0] * scale;
    let half_h = height * 0.5 - model.view_center[1] * scale;
    let objects = model
        .groups
        .nurbs
        .iter()
        .enumerate()
        .filter(|_| model.state["editorOpen"] != true && model.state["isolated"] != true);
    let highlights = if model.dialog == "shell" {
        &model.state["shellTriangles"]
    } else {
        &model.state["selectedFace"]["triangles"]
    };
    let selected_triangles: std::collections::HashSet<_> = highlights
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_u64())
        .collect();
    let face_mesh = model
        .selected
        .and_then(|i| model.scene_meshes.get(i))
        .or_else(|| {
            let (_, object) = model.groups.nurbs.get(model.selected_nurbs?)?;
            match &object.display {
                crate::nurbs::Display::Surface(m) | crate::nurbs::Display::Body(m) => Some(m),
                _ => None,
            }
        });
    if !yaw.is_finite() || !pitch.is_finite() {
        return Err("Invalid projection.".into());
    }
    let projection = polygon_core::orbit_projection::OrbitProjection::new(yaw, pitch);
    let mut projected_verts: Vec<[f64; 3]> = Vec::new();
    let mut screen_verts: Vec<[f64; 2]> = Vec::new();
    let total_raw_tris: usize = visible_meshes(model)
        .map(|(m, _, _)| m.indices.len() / 3)
        .sum();
    let cpu_tri_stride = total_raw_tris.div_ceil(3500).max(1);
    for (mesh, selected, material) in visible_meshes(model) {
        mesh.validate().map_err(|e| e.message)?;
        let show_face =
            face_mesh.is_some_and(|m| std::ptr::eq(m, mesh)) && !selected_triangles.is_empty();
        let custom = material
            .filter(|_| !selected)
            .and_then(|m| crate::material::rgb(&m.color));
        let alpha = (material.and_then(|m| m.opacity).unwrap_or(1.) * 255.).round() as u8;
        let palette = default_shade_palette(selected);
        let raw_pos = mesh.positions.as_chunks::<3>().0;
        projected_verts.clear();
        projected_verts.reserve(raw_pos.len());
        screen_verts.clear();
        screen_verts.reserve(raw_pos.len());
        for &pos in raw_pos {
            let p = projection.point(pos);
            projected_verts.push(p);
            screen_verts.push([half_w + p[0] * scale, half_h + p[1] * scale]);
        }
        let tris = mesh.indices.as_chunks::<3>().0;
        faces.reserve(tris.len());
        for (triangle, &[i0, i1, i2]) in tris.iter().enumerate() {
            if cpu_tri_stride > 1 && triangle % cpu_tri_stride != 0 {
                continue;
            }
            let p0 = projected_verts[i0];
            let p1 = projected_verts[i1];
            let p2 = projected_verts[i2];
            let ax = p1[0] - p0[0];
            let ay = p1[1] - p0[1];
            let az = p1[2] - p0[2];
            let bx = p2[0] - p0[0];
            let by = p2[1] - p0[1];
            let bz = p2[2] - p0[2];
            let nx = ay * bz - az * by;
            let ny = az * bx - ax * bz;
            let nz = ax * by - ay * bx;
            let len_sq = nx * nx + ny * ny + nz * nz;
            if len_sq == 0. {
                continue;
            }
            let inv_len = 1. / len_sq.sqrt();
            let sign = if nz < 0. { -inv_len } else { inv_len };
            let shade =
                polygon_core::orbit_projection::face_shade([nx * sign, ny * sign, nz * sign]);
            let fill = if show_face && selected_triangles.contains(&(triangle as u64)) {
                if alpha == 255 {
                    "#ffaa42".to_owned()
                } else {
                    format!("#ffaa42{alpha:02x}")
                }
            } else if let Some(color) = custom {
                let shaded = crate::material::material_shade(color, shade);
                if alpha == 255 {
                    format!("#{shaded:06x}")
                } else {
                    format!("#{shaded:06x}{alpha:02x}")
                }
            } else if alpha == 255 {
                let idx = ((shade / 100.) * 1024.).round() as usize;
                palette[idx.min(1024)].clone()
            } else {
                let lightness = shade / 100.;
                let hue: f64 = if selected { 266. } else { 220. };
                let chroma = 0.45 * lightness.min(1. - lightness);
                let rgb = [0., 8., 4.].map(|n| {
                    let k = (n + hue / 30.) % 12.;
                    let channel = lightness - chroma * (k - 3.).min(9. - k).clamp(-1., 1.);
                    (255. * channel).round() as u8
                });
                let color = u32::from_be_bytes([0, rgb[0], rgb[1], rgb[2]]);
                format!("#{color:06x}{alpha:02x}")
            };
            let polygon = vec![screen_verts[i0], screen_verts[i1], screen_verts[i2]];
            let depth = (p0[2] + p1[2] + p2[2]) * (1. / 3.);
            faces.push((depth, (polygon, fill)));
        }
    }
    let candidate = model
        .curve_match
        .preview(&model.groups)
        .filter(|_| model.dialog == "curveMatch");
    for (i, (_, original)) in objects {
        let item = candidate
            .filter(|(target, _)| *target == i)
            .map_or(original.as_ref(), |(_, curve)| curve);
        let crate::nurbs::Display::Curve(points) = &item.display else {
            continue;
        };
        let color = if candidate.is_some_and(|(target, _)| target == i) {
            "#77eac5"
        } else if model.selected_nurbs == Some(i) {
            "#ffc977"
        } else {
            "#77eac5"
        };
        for pair in points.windows(2) {
            let screen = |p| {
                let [x, y, z] = projection.point(p);
                [
                    width / 2. + (x - model.view_center[0]) * scale,
                    height / 2. + (y - model.view_center[1]) * scale,
                    z,
                ]
            };
            let [x, y, z] = screen(pair[0]);
            let [u, v, w] = screen(pair[1]);
            let length = (u - x).hypot(v - y);
            if length <= f64::EPSILON {
                continue;
            }
            let dx = (y - v) / length;
            let dy = (u - x) / length;
            faces.push((
                (z + w) / 2.,
                (
                    vec![
                        [x + dx, y + dy],
                        [u + dx, v + dy],
                        [u - dx, v - dy],
                        [x - dx, y - dy],
                    ],
                    color.to_owned(),
                ),
            ));
        }
    }
    if faces.is_empty() {
        return Ok(None);
    }
    let mut order: Vec<(f64, usize)> = faces
        .iter()
        .enumerate()
        .map(|(idx, (depth, _))| (*depth, idx))
        .collect();
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut face_slots: Vec<Option<(Vec<[f64; 2]>, String)>> =
        faces.into_iter().map(|(_, poly)| Some(poly)).collect();
    let mut shapes: Vec<_> = order
        .into_iter()
        .filter_map(|(_, idx)| face_slots[idx].take())
        .collect();
    if model.state["pickMode"] == "edge"
        && (model.dialog.is_empty() || matches!(model.dialog.as_str(), "chamfer" | "edge-fillet"))
        && model.state["editorOpen"] != true
    {
        for edge in model.selected_edges()? {
            let picked = model.state["selectedEdges"]
                .as_array()
                .is_some_and(|ids| ids.contains(&json!(edge.index)));
            let width_px = if picked { 2. } else { 1. };
            let screen = |p| {
                let [x, y, _] = projection.point(p);
                [
                    width * 0.5 + (x - model.view_center[0]) * scale,
                    height * 0.5 + (y - model.view_center[1]) * scale,
                ]
            };
            for pair in edge.points.windows(2) {
                let [x, y] = screen(pair[0]);
                let [u, v] = screen(pair[1]);
                let length = (u - x).hypot(v - y);
                if length < 1e-8 {
                    continue;
                }
                let (dx, dy) = (width_px * (y - v) / length, width_px * (u - x) / length);
                shapes.push((
                    vec![
                        [x + dx, y + dy],
                        [u + dx, v + dy],
                        [u - dx, v - dy],
                        [x - dx, y - dy],
                    ],
                    if picked { "#ffc977" } else { "#89baff" }.into(),
                ));
            }
        }
    }
    if let Some((axis, distance, mesh)) = cutting_plane(model) {
        let screen = |point| {
            let [x, y, _] = projection.point(point);
            [
                width * 0.5 + (x - model.view_center[0]) * scale,
                height * 0.5 + (y - model.view_center[1]) * scale,
            ]
        };
        let r = crate::split_plane::radius(mesh.positions.as_chunks::<3>().0);
        if let Some(center) = plane_center(axis, distance, mesh) {
            crate::split_plane::draw_outline(
                &mut shapes,
                crate::split_plane::corners(axis, distance, r).map(screen),
                screen(center),
                width,
                height,
            );
        }
    }
    Ok(Some(Image {
        width,
        height,
        shapes,
    }))
}

#[cfg(feature = "native")]
#[derive(Clone, Copy)]
enum ProjectedPrim {
    Tri([[f64; 2]; 3], [u8; 4]),
    Seg([[f64; 2]; 2], [u8; 4]),
}

#[cfg(feature = "native")]
fn projected_scene_signature(
    model: &Model,
    yaw: f64,
    pitch: f64,
    selected_triangles: &std::collections::HashSet<u64>,
) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    yaw.to_bits().hash(&mut h);
    pitch.to_bits().hash(&mut h);
    model.dialog.hash(&mut h);
    model.selected.hash(&mut h);
    model.selected_nurbs.hash(&mut h);
    (model.state["editorOpen"] == true).hash(&mut h);
    (model.state["isolated"] == true).hash(&mut h);
    selected_triangles.len().hash(&mut h);
    let mut xor_tris = 0_u64;
    for &t in selected_triangles {
        xor_tris ^= t.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    }
    xor_tris.hash(&mut h);
    for (mesh, selected, material) in visible_meshes(model) {
        (mesh.positions.as_ptr() as usize).hash(&mut h);
        mesh.positions.len().hash(&mut h);
        (mesh.indices.as_ptr() as usize).hash(&mut h);
        mesh.indices.len().hash(&mut h);
        if let Some(&first) = mesh.positions.first() {
            first.to_bits().hash(&mut h);
        }
        if let Some(&last) = mesh.positions.last() {
            last.to_bits().hash(&mut h);
        }
        selected.hash(&mut h);
        if let Some(m) = material {
            m.color.hash(&mut h);
            m.opacity.map(f64::to_bits).hash(&mut h);
        } else {
            0_u8.hash(&mut h);
        }
    }
    let candidate = model
        .curve_match
        .preview(&model.groups)
        .filter(|_| model.dialog == "curveMatch");
    for (i, (_, original)) in model
        .groups
        .nurbs
        .iter()
        .enumerate()
        .filter(|_| model.state["editorOpen"] != true && model.state["isolated"] != true)
    {
        let item = candidate
            .filter(|(target, _)| *target == i)
            .map_or(original.as_ref(), |(_, curve)| curve);
        if let crate::nurbs::Display::Curve(points) = &item.display {
            i.hash(&mut h);
            (points.as_ptr() as usize).hash(&mut h);
            points.len().hash(&mut h);
            candidate
                .is_some_and(|(target, _)| target == i)
                .hash(&mut h);
        }
    }
    h.finish()
}

#[cfg(feature = "native")]
pub fn body_shapes_f32(
    model: &Model,
    width: f64,
    height: f64,
) -> Result<Vec<(Vec<[f32; 2]>, [u8; 4])>, String> {
    use std::cell::RefCell;
    thread_local! {
        static PROJ_CACHE: RefCell<Option<(u64, Vec<ProjectedPrim>)>> = const { RefCell::new(None) };
    }
    let mut out = crate::floor_grid::shapes_f32(
        width,
        height,
        model.camera,
        model.view_center,
        model.state["gridVisible"] == true,
    );
    let [yaw, pitch, zoom] = model.camera;
    if !yaw.is_finite() || !pitch.is_finite() {
        return Err("Invalid projection.".into());
    }
    let highlights = if model.dialog == "shell" {
        &model.state["shellTriangles"]
    } else {
        &model.state["selectedFace"]["triangles"]
    };
    let selected_triangles: std::collections::HashSet<u64> = highlights
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| v.as_u64())
        .collect();
    let sig = projected_scene_signature(model, yaw, pitch, &selected_triangles);
    let projection = polygon_core::orbit_projection::OrbitProjection::new(yaw, pitch);
    let scale = width.min(height) * zoom / 160.;
    let half_w = width * 0.5 - model.view_center[0] * scale;
    let half_h = height * 0.5 - model.view_center[1] * scale;

    PROJ_CACHE.with(|cache| -> Result<(), String> {
        let hit = cache
            .borrow()
            .as_ref()
            .is_some_and(|(cached_sig, _)| *cached_sig == sig);
        if !hit {
            let face_mesh = model
                .selected
                .and_then(|i| model.scene_meshes.get(i))
                .or_else(|| {
                    let (_, object) = model.groups.nurbs.get(model.selected_nurbs?)?;
                    match &object.display {
                        crate::nurbs::Display::Surface(m) | crate::nurbs::Display::Body(m) => {
                            Some(m)
                        }
                        _ => None,
                    }
                });
            let mut items: Vec<(f64, ProjectedPrim)> = Vec::new();
            let mut projected_verts: Vec<[f64; 3]> = Vec::new();
            let total_raw_tris: usize = visible_meshes(model)
                .map(|(m, _, _)| m.indices.len() / 3)
                .sum();
            let cpu_tri_stride = total_raw_tris.div_ceil(3500).max(1);
            for (mesh, selected, material) in visible_meshes(model) {
                mesh.validate().map_err(|e| e.message)?;
                let show_face = face_mesh.is_some_and(|m| std::ptr::eq(m, mesh))
                    && !selected_triangles.is_empty();
                let custom = material
                    .filter(|_| !selected)
                    .and_then(|m| crate::material::rgb(&m.color));
                let alpha = (material.and_then(|m| m.opacity).unwrap_or(1.) * 255.).round() as u8;
                let palette = default_shade_palette_rgba(selected);
                let raw_pos = mesh.positions.as_chunks::<3>().0;
                projected_verts.clear();
                projected_verts.reserve(raw_pos.len());
                for &pos in raw_pos {
                    projected_verts.push(projection.point(pos));
                }
                let tris = mesh.indices.as_chunks::<3>().0;
                items.reserve(tris.len());
                for (triangle, &[i0, i1, i2]) in tris.iter().enumerate() {
                    if cpu_tri_stride > 1 && triangle % cpu_tri_stride != 0 {
                        continue;
                    }
                    let p0 = projected_verts[i0];
                    let p1 = projected_verts[i1];
                    let p2 = projected_verts[i2];
                    let (ax, ay, az) = (p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]);
                    let (bx, by, bz) = (p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]);
                    let (nx, ny, nz) = (ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx);
                    let len_sq = nx * nx + ny * ny + nz * nz;
                    if len_sq == 0. {
                        continue;
                    }
                    let inv_len = 1. / len_sq.sqrt();
                    let sign = if nz < 0. { -inv_len } else { inv_len };
                    let shade = polygon_core::orbit_projection::face_shade([
                        nx * sign,
                        ny * sign,
                        nz * sign,
                    ]);
                    let rgba = if show_face && selected_triangles.contains(&(triangle as u64)) {
                        [0xff, 0xaa, 0x42, alpha]
                    } else if let Some(color) = custom {
                        let shaded = crate::material::material_shade(color, shade);
                        let [_, r, g, b] = shaded.to_be_bytes();
                        [r, g, b, alpha]
                    } else {
                        let idx = ((shade / 100.) * 1024.).round() as usize;
                        let [r, g, b] = palette[idx.min(1024)];
                        [r, g, b, alpha]
                    };
                    let depth = (p0[2] + p1[2] + p2[2]) * (1. / 3.);
                    items.push((
                        depth,
                        ProjectedPrim::Tri([[p0[0], p0[1]], [p1[0], p1[1]], [p2[0], p2[1]]], rgba),
                    ));
                }
            }
            let candidate = model
                .curve_match
                .preview(&model.groups)
                .filter(|_| model.dialog == "curveMatch");
            for (i, (_, original)) in
                model.groups.nurbs.iter().enumerate().filter(|_| {
                    model.state["editorOpen"] != true && model.state["isolated"] != true
                })
            {
                let item = candidate
                    .filter(|(target, _)| *target == i)
                    .map_or(original.as_ref(), |(_, curve)| curve);
                let crate::nurbs::Display::Curve(points) = &item.display else {
                    continue;
                };
                let rgba = if candidate.is_some_and(|(target, _)| target == i) {
                    [0x77, 0xea, 0xc5, 255]
                } else if model.selected_nurbs == Some(i) {
                    [0xff, 0xc9, 0x77, 255]
                } else {
                    [0x77, 0xea, 0xc5, 255]
                };
                for pair in points.windows(2) {
                    let [x0, y0, z0] = projection.point(pair[0]);
                    let [x1, y1, z1] = projection.point(pair[1]);
                    items.push((
                        (z0 + z1) * 0.5,
                        ProjectedPrim::Seg([[x0, y0], [x1, y1]], rgba),
                    ));
                }
            }
            items.sort_by(|a, b| a.0.total_cmp(&b.0));
            let sorted = items.into_iter().map(|(_, prim)| prim).collect();
            *cache.borrow_mut() = Some((sig, sorted));
        }
        let borrow = cache.borrow();
        let prims = &borrow.as_ref().unwrap().1;
        out.reserve(prims.len());
        for prim in prims {
            match *prim {
                ProjectedPrim::Tri([[x0, y0], [x1, y1], [x2, y2]], rgba) => {
                    out.push((
                        vec![
                            [(half_w + x0 * scale) as f32, (half_h + y0 * scale) as f32],
                            [(half_w + x1 * scale) as f32, (half_h + y1 * scale) as f32],
                            [(half_w + x2 * scale) as f32, (half_h + y2 * scale) as f32],
                        ],
                        rgba,
                    ));
                }
                ProjectedPrim::Seg([[x0, y0], [x1, y1]], rgba) => {
                    let (x, y) = (half_w + x0 * scale, half_h + y0 * scale);
                    let (u, v) = (half_w + x1 * scale, half_h + y1 * scale);
                    let length = (u - x).hypot(v - y);
                    if length <= f64::EPSILON {
                        continue;
                    }
                    let (dx, dy) = ((y - v) / length, (u - x) / length);
                    out.push((
                        vec![
                            [(x + dx) as f32, (y + dy) as f32],
                            [(u + dx) as f32, (v + dy) as f32],
                            [(u - dx) as f32, (v - dy) as f32],
                            [(x - dx) as f32, (y - dy) as f32],
                        ],
                        rgba,
                    ));
                }
            }
        }
        Ok(())
    })?;

    if model.state["pickMode"] == "edge"
        && (model.dialog.is_empty() || matches!(model.dialog.as_str(), "chamfer" | "edge-fillet"))
        && model.state["editorOpen"] != true
    {
        for edge in model.selected_edges()? {
            let picked = model.state["selectedEdges"]
                .as_array()
                .is_some_and(|ids| ids.contains(&json!(edge.index)));
            let width_px = if picked { 2. } else { 1. };
            let rgba = if picked {
                [0xff, 0xc9, 0x77, 255]
            } else {
                [0x89, 0xba, 0xff, 255]
            };
            let screen = |p| {
                let [x, y, _] = projection.point(p);
                [half_w + x * scale, half_h + y * scale]
            };
            for pair in edge.points.windows(2) {
                crate::sketch_canvas::stroke_f32(
                    &mut out,
                    screen(pair[0]),
                    screen(pair[1]),
                    width_px * 2.,
                    rgba,
                );
            }
        }
    }
    if let Some((axis, distance, mesh)) = cutting_plane(model) {
        let screen = |point| {
            let [x, y, _] = projection.point(point);
            [half_w + x * scale, half_h + y * scale]
        };
        let r = crate::split_plane::radius(mesh.positions.as_chunks::<3>().0);
        if let Some(center) = plane_center(axis, distance, mesh) {
            let mut raw = Vec::new();
            crate::split_plane::draw_outline(
                &mut raw,
                crate::split_plane::corners(axis, distance, r).map(screen),
                screen(center),
                width,
                height,
            );
            for (pts, hex) in raw {
                let rgba = if hex.len() == 9 {
                    [0xff, 0xc9, 0x77, 0x1f]
                } else {
                    [0xff, 0xc9, 0x77, 255]
                };
                out.push((
                    pts.into_iter().map(|[x, y]| [x as f32, y as f32]).collect(),
                    rgba,
                ));
            }
        }
    }
    Ok(out)
}

pub struct Workspace {
    width: u32,
    height: u32,
    sketch: f64,
    sketch_zoom: f64,
    sketch_center: [f64; 2],
    dock: f64,
    viewport: f64,
    splitter: f64,
    command: f64,
    stacked_dock: bool,
    numeric_card: bool,
}

impl Workspace {
    pub fn new(model: &Model, input: &Value) -> Result<Self, String> {
        let size = |key: &str| {
            input[key]
                .as_u64()
                .filter(|x| (1..=4096).contains(x))
                .ok_or_else(|| format!("Invalid {key}"))
        };
        let width = size("width")? as u32;
        let height = size("height")? as u32;
        Self::for_size(model, width, height)
    }

    pub fn for_size(model: &Model, width: u32, height: u32) -> Result<Self, String> {
        let sketch_open =
            model.state["workspaceMode"] != "mesh" && model.state["sketchPaneOpen"] == true;
        let layout = workbench::from_json(
            &json!({"width":width,"height":height,"split":model.state["splitPercent"],
        "dockOpen":model.state["dockOpen"]==true,"sketchPane":sketch_open,"commandActive":model.profile_command()}),
        )?;
        let sketch = layout["sketch"].as_f64().unwrap();
        let dock = layout["dock"].as_f64().unwrap();
        let viewport = layout["viewport"].as_f64().unwrap();
        let command = layout["command"].as_f64().unwrap();
        let splitter = (width as f64 - dock - sketch - viewport - command).max(0.);
        Ok(Self {
            width,
            height,
            sketch,
            sketch_zoom: model.sketch_zoom,
            sketch_center: model.sketch_center,
            dock,
            viewport,
            splitter,
            command,
            stacked_dock: layout["stacked"] == true,
            numeric_card: matches!(
                model.state["sketchTool"].as_str(),
                Some("rectangle" | "slot")
            ) && sketch > 0.,
        })
    }

    #[cfg(feature = "native")]
    pub fn split_handle(&self, model: &Model) -> Option<([f64; 2], [f64; 2], f64)> {
        let (axis, distance, mesh) = cutting_plane(model)?;
        let center = plane_center(axis, distance, mesh)?;
        let projection =
            polygon_core::orbit_projection::OrbitProjection::new(model.camera[0], model.camera[1]);
        let scale = self.viewport.min(f64::from(self.height)) * model.camera[2] / 160.;
        let p = projection.point(center);
        let unit = projection.point(std::array::from_fn(|i| if i == axis { 1. } else { 0. }));
        Some((
            [
                self.sketch
                    + self.splitter
                    + self.viewport * 0.5
                    + (p[0] - model.view_center[0]) * scale,
                f64::from(self.height) * 0.5 + (p[1] - model.view_center[1]) * scale,
            ],
            [unit[0] * scale, unit[1] * scale],
            distance,
        ))
    }
    #[cfg(feature = "native")]
    pub fn body_pick_radius(&self, model: &Model) -> f64 {
        5. * 160. / (self.viewport.min(f64::from(self.height)) * model.camera[2])
    }
    #[cfg(feature = "native")]
    pub fn body_point(&self, model: &Model, p: [f64; 2]) -> Option<[f64; 2]> {
        if !self.in_body_view(p) {
            return None;
        }
        let scale = self.viewport.min(f64::from(self.height)) * model.camera[2] / 160.;
        Some([
            model.view_center[0]
                + (p[0] - self.sketch - self.splitter - self.viewport * 0.5) / scale,
            model.view_center[1] + (p[1] - f64::from(self.height) * 0.5) / scale,
        ])
    }

    pub fn subtract_panel(&self, ready: bool) -> [f64; 3] {
        let width = self.viewport.min(312.).max(180.).min(f64::from(self.width));
        let left = (self.sketch + self.splitter + self.viewport - width - 8.).max(0.);
        let footer_h = crate::command_panel::native_actions_height(ready, "Заполните оба поля");
        let h = 36. + 8. + 100. + 38. + 4. + footer_h + 4.;
        [left, width, h]
    }

    pub fn floating_card_local_rect(&self, model: &Model) -> Option<[f64; 4]> {
        let max_h = (f64::from(self.height) - 36.).max(140.);
        match model.dialog.as_str() {
            "subtract" => {
                let ready = model.state["subtractGroups"]
                    .as_array()
                    .is_some_and(|gs| gs.iter().all(|g| g.as_array().is_some_and(|a| !a.is_empty())));
                let [left, w, h] = self.subtract_panel(ready);
                Some([left, 6., w, h.min(max_h)])
            }
            "pushPull" | "shell" | "split" | "chamfer" | "edge-fillet" => {
                let w = self.viewport.min(312.).max(180.).min(f64::from(self.width));
                let left = (self.sketch + self.splitter + self.viewport - w - 8.).max(0.);
                let h = f64::from(planar_panel_height(model)).min(max_h);
                Some([left, 6., w, h])
            }
            "loft" | "sweep" => {
                let w = self.viewport.min(324.).max(180.).min(f64::from(self.width));
                let left = (self.sketch + self.splitter + self.viewport - w - 8.).max(0.);
                let h = crate::loft::panel_height(model, max_h);
                Some([left, 6., w, h])
            }
            "curveMatch" | "surfaceMatch" | "surfacePreparation" => {
                let w = self.viewport.min(324.).max(180.).min(f64::from(self.width));
                let left = (self.sketch + self.splitter + self.viewport - w - 8.).max(0.);
                let h = crate::curve_match::panel_height(model, max_h);
                Some([left, 6., w, h])
            }
            _ => None,
        }
    }

    pub fn in_floating_card(&self, model: &Model, [x, y]: [f64; 2]) -> bool {
        let Some([left, top, w, h]) = self.floating_card_local_rect(model) else {
            return false;
        };
        (left..left + w).contains(&x) && (top..top + h).contains(&y)
    }

    #[cfg(feature = "native")]
    pub fn in_body_view(&self, [x, y]: [f64; 2]) -> bool {
        let left = self.sketch + self.splitter;
        (left..left + self.viewport).contains(&x) && (0.0..f64::from(self.height)).contains(&y)
    }

    #[cfg(feature = "native")]
    pub fn on_splitter(&self, x: f64, y: f64) -> bool {
        self.sketch > 0.
            && (self.sketch..self.sketch + self.splitter).contains(&x)
            && (0.0..f64::from(self.height)).contains(&y)
    }

    pub fn split_at(&self, x: f64) -> Result<f64, String> {
        let area = f64::from(self.width) - self.dock;
        if self.sketch <= 0. || area <= 0. {
            return Err("Sketch divider is hidden".into());
        }
        Ok(workbench::split_at(x, area))
    }

    fn sketch_size(&self) -> [f64; 2] {
        let height = f64::from(self.height) - sketch_bar_height(self.height);
        if !self.numeric_card {
            return [self.sketch, height];
        }
        if self.sketch >= 400. {
            [self.sketch - 245., height]
        } else {
            [self.sketch, height - (height * 0.55).min(300.)]
        }
    }

    #[cfg(feature = "native")]
    pub fn pick_radius(&self) -> f64 {
        let [w, h] = self.sketch_size();
        6. / (crate::sketch_canvas::scale(w, h) * self.sketch_zoom)
    }

    pub fn sketch_point(&self, [x, y]: [f64; 2]) -> Result<[f64; 2], String> {
        let y = y - sketch_bar_height(self.height);
        let [w, h] = self.sketch_size();
        if !(0.0..w).contains(&x) || !(0.0..h).contains(&y) {
            return Err("Pointer outside the sketch canvas".into());
        }
        let scale = crate::sketch_canvas::scale(w, h) * self.sketch_zoom;
        Ok([
            self.sketch_center[0] + (x - w / 2.) / scale,
            self.sketch_center[1] + (h / 2. - y) / scale,
        ])
    }

    #[cfg(feature = "native")]
    pub fn zoom_body_at(&self, model: &mut Model, [x, y]: [f64; 2], factor: f64) -> bool {
        if !self.in_body_view([x, y]) || !factor.is_finite() || factor <= 0. {
            return false;
        }
        let base = self.viewport.min(f64::from(self.height)) / 160.;
        if base <= 0. {
            return false;
        }
        let old_zoom = model.camera[2];
        let new_zoom = (old_zoom * factor).clamp(0.02, 200.);
        let old_scale = base * old_zoom;
        let new_scale = base * new_zoom;
        let ox = x - self.sketch - self.splitter - self.viewport * 0.5;
        let oy = y - f64::from(self.height) * 0.5;
        model.camera[2] = new_zoom;
        model.view_center[0] += ox * (1. / old_scale - 1. / new_scale);
        model.view_center[1] += oy * (1. / old_scale - 1. / new_scale);
        true
    }

    #[cfg(feature = "native")]
    pub fn zoom_sketch_at(&self, model: &mut Model, [x, y]: [f64; 2], factor: f64) -> bool {
        let sy = y - sketch_bar_height(self.height);
        let [w, h] = self.sketch_size();
        if self.sketch <= 0.
            || !(0.0..w).contains(&x)
            || !(0.0..h).contains(&sy)
            || !factor.is_finite()
            || factor <= 0.
        {
            return false;
        }
        let base = crate::sketch_canvas::scale(w, h);
        if base <= 0. {
            return false;
        }
        let old_zoom = model.sketch_zoom;
        let new_zoom = (old_zoom * factor).clamp(0.02, 200.);
        let old_scale = base * old_zoom;
        let new_scale = base * new_zoom;
        let ox = x - w * 0.5;
        let oy = h * 0.5 - sy;
        model.sketch_zoom = new_zoom;
        model.sketch_center[0] += ox * (1. / old_scale - 1. / new_scale);
        model.sketch_center[1] += oy * (1. / old_scale - 1. / new_scale);
        true
    }

    #[cfg(feature = "native")]
    pub fn in_sketch_view(&self, [x, y]: [f64; 2]) -> bool {
        let sy = y - sketch_bar_height(self.height);
        let [w, h] = self.sketch_size();
        self.sketch > 0. && (0.0..w).contains(&x) && (0.0..h).contains(&sy)
    }

    #[cfg(feature = "native")]
    pub fn body_layer_size(&self) -> Option<[f64; 2]> {
        (self.viewport > 0. && self.height > 0).then_some([self.viewport, f64::from(self.height)])
    }

    #[cfg(feature = "native")]
    pub fn body_viewport_rect(&self) -> Option<[f64; 3]> {
        (self.viewport > 0. && self.height > 0).then_some([
            self.sketch + self.splitter,
            self.viewport,
            f64::from(self.height),
        ])
    }

    #[cfg(feature = "native")]
    pub fn sketch_layer_size(&self) -> Option<[f64; 2]> {
        if self.sketch <= 0. {
            return None;
        }
        let [w, h] = self.sketch_size();
        (w > 0. && h > 0.).then_some([w, h])
    }

    #[cfg(feature = "native")]
    pub fn sketch_numeric_card(&self) -> bool {
        self.numeric_card
    }

    #[cfg(feature = "native")]
    pub fn pan_body_from(&self, model: &mut Model, origin_center: [f64; 2], dx: f64, dy: f64) {
        let scale = self.viewport.min(f64::from(self.height)) * model.camera[2] / 160.;
        if scale > 0. && dx.is_finite() && dy.is_finite() {
            model.view_center = [origin_center[0] - dx / scale, origin_center[1] - dy / scale];
        }
    }

    #[cfg(feature = "native")]
    pub fn pan_sketch_from(&self, model: &mut Model, origin_center: [f64; 2], dx: f64, dy: f64) {
        let [w, h] = self.sketch_size();
        let scale = crate::sketch_canvas::scale(w, h) * model.sketch_zoom;
        if scale > 0. && dx.is_finite() && dy.is_finite() {
            model.sketch_center = [origin_center[0] - dx / scale, origin_center[1] + dy / scale];
        }
    }
}

pub struct WorkspaceScene {
    pub ir: SceneIr,
    pub triangles: usize,
}

fn scene_panel(model: &Model, width: f64, height: f64) -> Result<Document, String> {
    static FILES: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let files = FILES.get_or_init(|| {
        json!({
            "NativeTransformInspector.ui": include_str!("../../project/scene/NativeTransformInspector.ui"),
            "NativeScenePanel.ui": include_str!("../../project/scene/NativeScenePanel.ui"),
            "NativeSceneObjects.ui": include_str!("../../project/scene/NativeSceneObjects.ui"),
            "NativeGroupParent.ui": include_str!("../../project/scene/NativeGroupParent.ui"),
            "LeftText.component.ui": include_str!("../../project/shared/LeftText.component.ui"),
            "SurfaceBox.component.ui": include_str!("../../project/shared/SurfaceBox.component.ui"),
            "SolidButton.component.ui": include_str!("../../project/shared/SolidButton.component.ui"),
            "Button.component.ui": forma::BUTTON_COMPONENT,
            "CommandText.component.ui": include_str!("../../project/shared/CommandText.component.ui"),
        })
        .to_string()
    });
    let inner_w = (width - 24.).max(20.);
    let card_w = (width - 16.).max(20.);
    let name_w = (card_w - 36.).max(20.);
    let total = model.sketches().len() + model.scene_meshes.len() + model.groups.nurbs.len();
    let grouped = !model.groups.names.is_empty();
    let mut rows = crate::group_edit::tree(&model.groups.parents, 0);
    if grouped
        && (model.groups.sketches.contains(&0)
            || model.groups.bodies.contains(&0)
            || model.groups.nurbs.iter().any(|(id, _)| *id == 0))
    {
        rows.insert(0, [0, 0]);
    }
    let mut mounts = Vec::new();
    let header_count = rows.len();
    let mut tree_items = Vec::new();
    let rgba_hex = |rgba: [f32; 4]| {
        let r = (rgba[0].clamp(0., 1.) * 255.).round() as u8;
        let g = (rgba[1].clamp(0., 1.) * 255.).round() as u8;
        let b = (rgba[2].clamp(0., 1.) * 255.).round() as u8;
        format!("#{r:02x}{g:02x}{b:02x}")
    };
    let objects = |body: bool, group: Option<u32>| {
        let (members, kind, object_name, selected) = if body {
            (&model.groups.bodies, "body", "Тело", model.selected)
        } else {
            (
                &model.groups.sketches,
                "sketch",
                "Эскиз",
                model.selected_sketch(),
            )
        };
        members
            .iter()
            .enumerate()
            .filter(|(_, id)| group.is_none_or(|g| g == **id))
            .map(|(i, _)| {
                let id = format!("{kind}-{i}");
                let name = format!("{object_name} {}", i + 1);
                let marked = if body {
                    model.body_highlighted(i)
                } else {
                    selected == Some(i)
                };
                let swatch = if body {
                    model
                        .groups
                        .materials
                        .get(i)
                        .and_then(Option::as_ref)
                        .and_then(|m| crate::material::rgb(&m.color))
                        .map(|c| format!("#{:06x}", c & 0x00ff_ffff))
                        .unwrap_or_else(|| {
                            let c = model
                                .part_body_index
                                .iter()
                                .position(|&b| b == i)
                                .and_then(|p| model.part_colors.get(p).copied())
                                .unwrap_or(
                                    crate::model::AUTO_PALETTE
                                        [i % crate::model::AUTO_PALETTE.len()],
                                );
                            rgba_hex(c)
                        })
                } else {
                    "#e29a5a".into()
                };
                let text_c = if marked { "#f7efe6" } else { "#e8e6e3" };
                json!({
                    "header": false,
                    "key": format!("scene-{id}"),
                    "id": id,
                    "selected": marked,
                    "disabled": body && model.dirty,
                    "swatch": swatch,
                    "nameRuns": [{"text": name, "color": text_c}],
                })
            })
            .collect::<Vec<_>>()
    };
    let nurbs_rows = |group: Option<u32>| {
        model
            .groups
            .nurbs
            .iter()
            .enumerate()
            .filter(|(_, (id, _))| group.is_none_or(|g| g == *id))
            .map(|(i, (_, item))| {
                let id = format!("nurbs-{i}");
                let selected = model.nurbs_highlighted(i);
                let text_c = if selected { "#f7efe6" } else { "#e8e6e3" };
                json!({
                    "header": false,
                    "key": format!("scene-{id}"),
                    "id": id,
                    "selected": selected,
                    "disabled": false,
                    "swatch": "#77eac5",
                    "nameRuns": [{"text": item.name(), "color": text_c}],
                })
            })
            .collect::<Vec<_>>()
    };
    for [id, depth] in rows {
        let name = model.groups.name(id);
        let title = if id == 0 { "Без группы" } else { name };
        let active = model.active_group == id;
        let label = format!("{}{title}", "  ".repeat(depth.min(8) as usize));
        tree_items.push(json!({
            "header": true,
            "key": format!("tree-group-{id}"),
            "id": name,
            "selected": active,
            "nameRuns": [{"text": label, "color": if active { "#f0b98a" } else { "#b7b5b1" }}],
        }));
        tree_items.extend(objects(false, Some(id)));
        tree_items.extend(objects(true, Some(id)));
        tree_items.extend(nurbs_rows(Some(id)));
    }
    if grouped {
        mounts.push(("tree".to_owned(), tree_items));
    } else {
        mounts.push(("nurbs".to_owned(), nurbs_rows(None)));
        mounts.push(("sketches".to_owned(), objects(false, None)));
        mounts.push(("bodies".to_owned(), objects(true, None)));
    }
    let has_sketches = !grouped && !model.sketches().is_empty();
    let has_bodies = !grouped && !model.scene_meshes.is_empty();
    let list_height = (total * 32
        + header_count * 28
        + (usize::from(has_sketches) + usize::from(has_bodies)) * 24)
        .max(52);
    let state = json!({
        "width": width,
        "innerWidth": inner_w,
        "listHeight": (list_height as f64).min((height * 0.48).max(80.)),
        "empty": !grouped && total == 0,
        "emptyRuns": [{"text": "Сцена пуста. Добавьте примитив или нарисуйте эскиз.", "color": "#8c877f"}],
        "headingRuns": [
            {"text": "СЦЕНА", "color": "#ece9e4"},
            {"text": format!("   {total}"), "color": "#8c877f"},
        ],
        "sketchesRuns": [{"text": "ЭСКИЗЫ", "color": "#8c877f"}],
        "bodiesRuns": [{"text": "ТЕЛА", "color": "#8c877f"}],
        "hasSketches": has_sketches,
        "hasBodies": has_bodies,
    });
    let mut doc = crate::project::document(files, "NativeScenePanel.ui", &state)?;
    for (key, items) in mounts {
        if !items.is_empty() {
            let state = json!({
                "width": width,
                "innerWidth": inner_w,
                "cardWidth": card_w,
                "nameWidth": name_w,
                "items": items,
            });
            crate::project::mount(
                &mut doc,
                &key,
                crate::project::document(files, "NativeSceneObjects.ui", &state)?,
            )?;
        }
    }
    if model.active_group != 0 {
        let parent = model
            .groups
            .name(model.groups.parents[model.active_group as usize - 1]);
        let button_w = (inner_w * 0.48).clamp(84., 136.);
        let label_w = (inner_w - button_w - 8.).max(30.);
        let state = json!({
            "width": width,
            "labelWidth": label_w,
            "buttonWidth": button_w,
            "label": "Родительская группа",
            "labelRuns": [{"text": "Родительская", "color": "#b7b5b1"}],
            "parentLabel": if parent.is_empty() { "Корень сцены" } else { parent },
        });
        crate::project::mount(
            &mut doc,
            "hierarchy",
            crate::project::document(files, "NativeGroupParent.ui", &state)?,
        )?;
        let mut fields = crate::model::transform_fields().to_vec();
        for field in &mut fields {
            let id = field["id"].as_str().unwrap().to_owned();
            let caption = match id.as_str() {
                "dx" => "Смещение X, мм",
                "dy" => "Смещение Y, мм",
                "dz" => "Смещение Z, мм",
                "angle" => "Поворот Z, °",
                "scale" => "Масштаб",
                _ => id.as_str(),
            };
            field["caption"] = json!(caption);
            field["labelRuns"] = json!([{"text": caption, "color": "#b7b5b1"}]);
            field["inputKey"] = json!(format!("group-motion-{id}-{}", model.active_group));
        }
        let input_w = (inner_w * 0.42).clamp(64., 112.);
        let label_w = (inner_w - input_w - 8.).max(30.);
        let error = model.state["groupTransformError"].as_str().unwrap_or("");
        let state = json!({
            "groupTransform": true,
            "width": width,
            "innerWidth": inner_w,
            "labelWidth": label_w,
            "inputWidth": input_w,
            "inputInnerWidth": (input_w - 12.).max(20.),
            "sectionRuns": [{"text": "ПРЕОБРАЗОВАНИЕ ГРУППЫ", "color": "#8c877f"}],
            "fields": fields,
            "disabled": model.dirty,
            "applyLabel": "Преобразовать группу",
            "errorRuns": [{"text": error, "color": "#ebb067"}],
            "hasError": !error.is_empty(),
        });
        crate::project::mount(
            &mut doc,
            "group-motion",
            crate::project::document(files, "NativeTransformInspector.ui", &state)?,
        )?;
    }
    Ok(doc)
}

pub fn body_overlay_shapes_f32(
    model: &Model,
    width: f64,
    height: f64,
) -> Result<Vec<(Vec<[f32; 2]>, [u8; 4])>, String> {
    let [yaw, pitch, zoom] = model.camera;
    if !yaw.is_finite() || !pitch.is_finite() {
        return Err("Invalid projection.".into());
    }
    let projection = polygon_core::orbit_projection::OrbitProjection::new(yaw, pitch);
    let scale = width.min(height) * zoom / 160.;
    let half_w = width * 0.5 - model.view_center[0] * scale;
    let half_h = height * 0.5 - model.view_center[1] * scale;
    let mut out = Vec::new();
    let candidate = model
        .curve_match
        .preview(&model.groups)
        .filter(|_| model.dialog == "curveMatch");
    for (i, (_, original)) in model
        .groups
        .nurbs
        .iter()
        .enumerate()
        .filter(|_| model.state["editorOpen"] != true && model.state["isolated"] != true)
    {
        let item = candidate
            .filter(|(target, _)| *target == i)
            .map_or(original.as_ref(), |(_, curve)| curve);
        let crate::nurbs::Display::Curve(points) = &item.display else {
            continue;
        };
        let rgba = if candidate.is_some_and(|(target, _)| target == i) {
            [0x77, 0xea, 0xc5, 255]
        } else if model.selected_nurbs == Some(i) {
            [0xff, 0xc9, 0x77, 255]
        } else {
            [0x77, 0xea, 0xc5, 255]
        };
        for pair in points.windows(2) {
            let [x0, y0, _] = projection.point(pair[0]);
            let [x1, y1, _] = projection.point(pair[1]);
            crate::sketch_canvas::stroke_f32(
                &mut out,
                [half_w + x0 * scale, half_h + y0 * scale],
                [half_w + x1 * scale, half_h + y1 * scale],
                2.,
                rgba,
            );
        }
    }
    if model.state["pickMode"] == "edge"
        && (model.dialog.is_empty() || matches!(model.dialog.as_str(), "chamfer" | "edge-fillet"))
        && model.state["editorOpen"] != true
    {
        for edge in model.selected_edges()? {
            let picked = model.state["selectedEdges"]
                .as_array()
                .is_some_and(|ids| ids.contains(&json!(edge.index)));
            let width_px = if picked { 2. } else { 1. };
            let rgba = if picked {
                [0xff, 0xc9, 0x77, 255]
            } else {
                [0x89, 0xba, 0xff, 255]
            };
            let screen = |p| {
                let [x, y, _] = projection.point(p);
                [half_w + x * scale, half_h + y * scale]
            };
            for pair in edge.points.windows(2) {
                crate::sketch_canvas::stroke_f32(
                    &mut out,
                    screen(pair[0]),
                    screen(pair[1]),
                    width_px * 2.,
                    rgba,
                );
            }
        }
    }
    if let Some((axis, distance, mesh)) = cutting_plane(model) {
        let screen = |point| {
            let [x, y, _] = projection.point(point);
            [half_w + x * scale, half_h + y * scale]
        };
        let r = crate::split_plane::radius(mesh.positions.as_chunks::<3>().0);
        if let Some(center) = plane_center(axis, distance, mesh) {
            let mut raw = Vec::new();
            crate::split_plane::draw_outline(
                &mut raw,
                crate::split_plane::corners(axis, distance, r).map(screen),
                screen(center),
                width,
                height,
            );
            for (pts, hex) in raw {
                let rgba = if hex.len() == 9 {
                    [0xff, 0xc9, 0x77, 0x1f]
                } else {
                    [0xff, 0xc9, 0x77, 255]
                };
                out.push((
                    pts.into_iter().map(|[x, y]| [x as f32, y as f32]).collect(),
                    rgba,
                ));
            }
        }
    }
    Ok(out)
}

fn body_overlay_image(model: &Model, width: f64, height: f64) -> Result<Image, String> {
    let raw = body_overlay_shapes_f32(model, width, height)?;
    let shapes = raw
        .into_iter()
        .map(|(pts, [r, g, b, a])| {
            let hex = if a == 255 {
                format!("#{r:02x}{g:02x}{b:02x}")
            } else {
                format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
            };
            (
                pts.into_iter()
                    .map(|[x, y]| [f64::from(x), f64::from(y)])
                    .collect(),
                hex,
            )
        })
        .collect();
    Ok(Image {
        width,
        height,
        shapes,
    })
}

fn workspace_document(
    model: &Model,
    workspace: Workspace,
    gpu_underlay: bool,
) -> Result<(Document, usize), String> {
    let [canvas_width, sketch_height] = workspace.sketch_size();
    let floating_card_w = workspace
        .floating_card_local_rect(model)
        .map(|[_, _, w, _]| w + 16.)
        .unwrap_or(0.);
    let Workspace {
        width,
        height,
        sketch,
        dock,
        viewport,
        splitter,
        command,
        numeric_card,
        stacked_dock,
        ..
    } = workspace;
    let (image, triangles) = if viewport <= 0. {
        (None, 0)
    } else if gpu_underlay {
        let tris: usize = visible_meshes(model)
            .map(|(m, _, _)| m.indices.len() / 3)
            .sum();
        (
            Some(body_overlay_image(model, viewport, f64::from(height))?),
            tris,
        )
    } else {
        let mesh = mesh_layer(model, viewport, height as f64)?;
        let tris = mesh.as_ref().map_or(0, |i| i.shapes.len());
        let mut floor = crate::floor_grid::layer(
            viewport,
            f64::from(height),
            model.camera,
            model.view_center,
            model.state["gridVisible"] == true,
        );
        if let Some(mesh) = mesh {
            floor.shapes.extend(mesh.shapes);
        }
        (Some(floor), tris)
    };
    static SOLID_WORKSPACE_FILES: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let files = SOLID_WORKSPACE_FILES.get_or_init(|| {
        json!({"SolidWorkspace.ui":include_str!("../../project/viewport/SolidWorkspace.ui"),
            "SurfaceBox.component.ui":include_str!("../../project/shared/SurfaceBox.component.ui"),
            "SolidCanvasLayer.component.ui":include_str!("../../project/shared/SolidCanvasLayer.component.ui")})
        .to_string()
    });
    let bar = sketch_bar_height(height);
    let stacked = numeric_card && sketch < 400.;
    let card_width = if stacked {
        sketch
    } else {
        sketch - canvas_width
    };

    let empty_sketch =
        sketch > 0. && model.sketches().is_empty() && model.draft.is_empty() && !numeric_card;
    let empty_scene = viewport > 0.
        && model.scene_meshes.is_empty()
        && model.groups.nurbs.is_empty()
        && !model.profile_command()
        && model.dialog.is_empty();
    let hint_width = |w: f64| w.min(320.);
    let hint_columns = |w: f64| json!(["*", hint_width(w), "*"]);
    let rail_width = dock.min(
        workbench::project()["dimensions"]["dockRail"]
            .as_f64()
            .unwrap(),
    );
    let avail_framing_w = (viewport - floating_card_w).max(0.);
    let show_framing = avail_framing_w >= 124. && height >= 50;
    let show_pick_modes = show_framing && avail_framing_w >= 240.;
    let show_gizmo_modes = show_pick_modes && avail_framing_w >= 640.;
    let show_view_tail = show_gizmo_modes;
    let show_pick_divider = show_pick_modes && !show_gizmo_modes;
    let has_dock_rail = rail_width > 0.;
    let has_dock_body = dock > rail_width && model.state["dockOpen"] == true;
    let sketch_pill = bar >= 40. && sketch >= 60.;
    let show_sketch_extras = sketch_pill && sketch >= 390.;
    let sketch_tools_w = if show_sketch_extras {
        (sketch - 26. - 170.).clamp(196., 7. * 30.)
    } else if sketch_pill {
        (sketch - 26.).min(7. * 34.)
    } else {
        sketch.max(1.)
    };
    let sketch_pill_inner = sketch_tools_w + if show_sketch_extras { 170. } else { 0. };
    let sketch_pill_inner_columns = if show_sketch_extras {
        json!([3., sketch_tools_w, 170., 3.])
    } else {
        json!([3., sketch_tools_w, 3.])
    };
    let sketch_pill_height = if sketch_pill { 34. } else { bar };
    let sketch_pad_top = if sketch_pill {
        ((bar - sketch_pill_height) / 2.).floor()
    } else {
        0.
    };
    let sketch_bar_rows = if sketch_pill {
        json!([
            sketch_pad_top,
            sketch_pill_height,
            bar - sketch_pad_top - sketch_pill_height
        ])
    } else {
        json!([0., bar, 0.])
    };
    let sketch_pill_width = if sketch_pill {
        sketch_pill_inner + 6.
    } else {
        sketch
    };
    let sketch_bar_columns = if sketch_pill {
        json!([10., sketch_pill_width, "*"])
    } else {
        json!([0., sketch, "*"])
    };
    let (framing_inner_columns, framing_pill_width, framing_col, tail_col) = if show_gizmo_modes {
        (json!([3., 68., 34., 228., 108., 178., 3.]), 622., 5, 6)
    } else if show_pick_modes {
        (json!([3., 68., 34., 9., 108., 3.]), 225., 5, 6)
    } else {
        (json!([3., 108., 3.]), 114., 2, 3)
    };
    let show_sketch_hud =
        sketch > 0. && canvas_width >= 310. && sketch_height >= 220. && !numeric_card;
    let show_viewport_hud =
        viewport >= 340. && height >= 260 && !(command == 0. && model.profile_command());
    let mut state = json!({"showPickModes":show_pick_modes,"showGizmoModes":show_gizmo_modes,"showViewTail":show_view_tail,"showPickDivider":show_pick_divider,"viewTailColumn":tail_col,"framingPillWidth":framing_pill_width,"framingInnerColumn":framing_col,"framingInnerColumns":framing_inner_columns,"showFraming":show_framing,"framingRows":[6,34,"*"],"framingColumns":[10.,framing_pill_width,"*"],"hasDockRail":has_dock_rail,"hasDockBody":has_dock_body,"railWidth":rail_width.max(1.),"dockBodyWidth":(dock - rail_width).max(1.),"splitterWidth":splitter.max(1.),"dockTracks":[rail_width,"*"],"emptySketch":empty_sketch,"emptyScene":empty_scene,"sketchHintRows":["*",54,"*"],"sceneHintRows":["*",54,"*"],"sketchHintColumns":hint_columns(canvas_width),"sceneHintColumns":hint_columns(viewport)});
    if let Some(obj) = state.as_object_mut() {
        obj.extend(
            json!({"showSketchExtras":show_sketch_extras,"sketchPillInnerColumns":sketch_pill_inner_columns,"showSketchHud":show_sketch_hud,"showViewportHud":show_viewport_hud,"hudBottomPad":34.,"numericCard":numeric_card,"sketchColumns":if numeric_card && !stacked {json!([canvas_width,card_width])}else{json!(["*"])},"canvasRows":if stacked{json!([sketch_height,"*"])}else{json!(["*"])},"cardSketchColumn":if stacked{1}else{2},"cardSketchRow":if stacked{2}else{1},"sketchTracks":[bar,"*"],"sketchPillWidth":sketch_pill_width,"sketchPillHeight":sketch_pill_height,"sketchBarRows":sketch_bar_rows,"sketchBarColumns":sketch_bar_columns,"sketchHeight":sketch_height,"workspaceWidth":width,"workspaceHeight":height,"workspaceTracks":["*",dock],
                "commandTracks":if command>0.{json!(["*",command])}else{json!(["*"])}, "commandRows":if command==0. && model.profile_command(){json!(["*",180])}else{json!(["*"])},
                "hasCommand":model.profile_command(),"cardColumn":if command>0.{2}else{1},"cardRow":if command>0.{1}else{2},
                "hasSketchCanvas":sketch>0.,"sketchWidth":canvas_width,"paneTracks":[sketch,splitter,"*"],"hasSceneMesh":image.is_some(),"meshWidth":viewport})
                .as_object()
                .unwrap()
                .clone(),
        );
    }
    let mut doc = crate::project::document(files, "SolidWorkspace.ui", &state)?;
    if show_pick_modes {
        let pick_color = |mode: &str| {
            if model.state["pickMode"] == mode {
                "#e29a5a"
            } else {
                "#b7b5b1"
            }
        };
        let body_c = pick_color("body");
        let face_c = pick_color("face");
        let edge_c = pick_color("edge");
        let files = json!({
            "EdgePickMode.ui":include_str!("../../project/selection/EdgePickMode.ui"),
            "icons/pick-edge.svg":format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M4 7l8-4 8 4-8 4zM4 7v10l8 4 8-4V7M12 11v10" fill="none" stroke="{edge_c}" stroke-width="1.6" stroke-linejoin="round"/><path d="M12 11v10" fill="none" stroke="{edge_c}" stroke-width="3.2"/></svg>"#),
            "MeshPickModes.ui":include_str!("../../project/selection/MeshPickModes.ui"),
            "PickIcon.component.ui":include_str!("../../project/shared/PickIcon.component.ui"),"ToolButton.component.ui":include_str!("../../project/shared/ToolButton.component.ui"),
            "icons/pick-body.svg":format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M4 7l8-4 8 4v10l-8 4-8-4z" fill="{body_c}" fill-opacity="0.28"/><path d="M4 7l8-4 8 4-8 4zM4 7v10l8 4 8-4V7M12 11v10" fill="none" stroke="{body_c}" stroke-width="1.8" stroke-linejoin="round"/></svg>"#),
            "icons/pick-face.svg":format!(r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M4 7l8-4 8 4-8 4z" fill="{face_c}" fill-opacity="0.42"/><path d="M4 7l8-4 8 4-8 4zM4 7v10l8 4 8-4V7M12 11v10" fill="none" stroke="{face_c}" stroke-width="1.8" stroke-linejoin="round"/></svg>"#)
        })
        .to_string();
        let state = json!({"pickMode":model.state["pickMode"],"bodyLabel":"Тела","faceLabel":"Грани","edgeLabel":"Рёбра"});
        crate::project::mount(
            &mut doc,
            "edge-pick",
            crate::project::document(&files, "EdgePickMode.ui", &state)?,
        )?;
        crate::project::mount(
            &mut doc,
            "mesh-pick",
            crate::project::document(&files, "MeshPickModes.ui", &state)?,
        )?;
    }
    if show_framing {
        let config = &workbench::project()["framing"];
        let mut files = json!({"ViewFraming.ui":include_str!("../../project/viewport/ViewFraming.ui"),"SketchIcon.component.ui":include_str!("../../project/shared/SketchIcon.component.ui"),"ToolButton.component.ui":include_str!("../../project/shared/ToolButton.component.ui"),"SolidButton.component.ui":include_str!("../../project/shared/SolidButton.component.ui"),"Button.component.ui":forma::BUTTON_COMPONENT});
        for key in ["fit", "split"] {
            let color = if key == "split" && model.state["sketchPaneOpen"] == true {
                "#e29a5a"
            } else {
                "#b7b5b1"
            };
            files[format!("icons/{key}.svg")] = json!(format!(
                r##"<svg viewBox="0 0 24 24"><path d="{}" fill="none" stroke="{color}" stroke-width="1.8"/></svg>"##,
                config[key]["path"].as_str().unwrap()
            ));
        }
        let state = json!({"fitLabel":config["fit"]["ru"],"fitTitle":"Вписать · F","isoTitle":config["iso"]["ru"],"splitLabel":config["split"]["ru"],"fitPath":config["fit"]["path"],"splitPath":config["split"]["path"],"sketchOpen":model.state["sketchPaneOpen"]});
        crate::project::mount(
            &mut doc,
            "view-framing",
            crate::project::document(&files.to_string(), "ViewFraming.ui", &state)?,
        )?;
    }
    if show_gizmo_modes {
        let icons = &workbench::project()["icons"];
        let active_c = |on: bool| if on { "#e29a5a" } else { "#b7b5b1" };
        let svg = |path: &str, on: bool| {
            let c = active_c(on);
            format!(
                r#"<svg viewBox="0 0 24 24"><path d="{path}" fill="none" stroke="{c}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#
            )
        };
        let vertex_c = active_c(model.state["pickMode"] == "vertex");
        let files = json!({
            "GizmoModes.ui":include_str!("../../project/viewport/GizmoModes.ui"),
            "SketchIcon.component.ui":include_str!("../../project/shared/SketchIcon.component.ui"),"ToolButton.component.ui":include_str!("../../project/shared/ToolButton.component.ui"),
            "SurfaceBox.component.ui":include_str!("../../project/shared/SurfaceBox.component.ui"),
            "icons/pick-vertex.svg":format!(r#"<svg viewBox="0 0 24 24"><path d="M4 7l8-4 8 4-8 4zM4 7v10l8 4 8-4V7" fill="none" stroke="{vertex_c}" stroke-width="1.5"/><circle cx="4" cy="7" r="2.2" fill="{vertex_c}"/><circle cx="20" cy="7" r="2.2" fill="{vertex_c}"/><circle cx="12" cy="11" r="2.2" fill="{vertex_c}"/></svg>"#),
            "icons/box.svg":svg(icons["box"].as_str().unwrap(), model.state["boxSelect"] == true),
            "icons/gizmo-move.svg":svg(icons["move"].as_str().unwrap(), model.state["gizmoMode"] == "move"),
            "icons/gizmo-rotate.svg":svg(icons["rotate"].as_str().unwrap(), model.state["gizmoMode"] == "rotate"),
            "icons/gizmo-scale.svg":svg(icons["scale"].as_str().unwrap(), model.state["gizmoMode"] == "scale"),
            "icons/nav-orbit.svg":svg(icons["orbit"].as_str().unwrap(), model.state["navigationMode"] == "orbit"),
            "icons/nav-grip.svg":svg(icons["grip"].as_str().unwrap(), model.state["navigationMode"] == "grip"),
        });
        let state = json!({
            "width":228.,
            "pickMode":model.state["pickMode"],
            "boxSelect":model.state["boxSelect"] == true,
            "gizmoMode":model.state["gizmoMode"],
            "navigationMode":model.state["navigationMode"],
            "boxPath":icons["box"],
            "movePath":icons["move"],
            "rotatePath":icons["rotate"],
            "scalePath":icons["scale"],
            "orbitPath":icons["orbit"],
            "gripPath":icons["grip"],
        });
        crate::project::mount(
            &mut doc,
            "gizmo-modes",
            crate::project::document(&files.to_string(), "GizmoModes.ui", &state)?,
        )?;
    }
    if show_view_tail {
        let icons = &workbench::project()["icons"];
        let active_c = |on: bool| if on { "#e29a5a" } else { "#b7b5b1" };
        let smooth_c = active_c(model.state["smoothDisplay"] == true);
        let grid_c = active_c(model.state["gridVisible"] == true);
        let dl_c = if !model.scene_meshes.is_empty() {
            "#b7b5b1"
        } else {
            "#5c5852"
        };
        let files = json!({
            "ViewTailTools.ui":include_str!("../../project/viewport/ViewTailTools.ui"),
            "SketchIcon.component.ui":include_str!("../../project/shared/SketchIcon.component.ui"),"ToolButton.component.ui":include_str!("../../project/shared/ToolButton.component.ui"),
            "SolidButton.component.ui":include_str!("../../project/shared/SolidButton.component.ui"),
            "Button.component.ui":forma::BUTTON_COMPONENT,
            "icons/smooth.svg":format!(r#"<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9" fill="none" stroke="{smooth_c}" stroke-width="1.8"/><path d="M8 9c1 3 2 3 4 3s3 0 4-3" fill="none" stroke="{smooth_c}" stroke-width="1.5" stroke-opacity="0.65"/></svg>"#),
            "icons/grid.svg":format!(r#"<svg viewBox="0 0 24 24"><path d="{}" fill="none" stroke="{grid_c}" stroke-width="1.8"/></svg>"#, icons["grid"].as_str().unwrap()),
            "icons/chevron.svg":r##"<svg viewBox="0 0 24 24"><path d="m6 9 6 6 6-6" fill="none" stroke="#8c877f" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##,
            "icons/download.svg":format!(r#"<svg viewBox="0 0 24 24"><path d="{}" fill="none" stroke="{dl_c}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#, icons["download"].as_str().unwrap()),
        });
        let fmt_label = crate::export_dialog::format_label(
            model.state["exportFormat"].as_str().unwrap_or("stl"),
        );
        let state = json!({
            "smoothDisplay":model.state["smoothDisplay"] == true,
            "gridVisible":model.state["gridVisible"] == true,
            "hasBody":!model.scene_meshes.is_empty(),
            "exportFormatLabel":fmt_label,
            "gridPath":icons["grid"],
            "downloadPath":icons["download"],
        });
        crate::project::mount(
            &mut doc,
            "view-tail",
            crate::project::document(&files.to_string(), "ViewTailTools.ui", &state)?,
        )?;
    }
    if show_sketch_hud || show_viewport_hud {
        static HUD_FILES: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        let hud_files = HUD_FILES.get_or_init(|| {
            json!({
                "CanvasHud.ui":include_str!("../../project/viewport/CanvasHud.ui"),
                "SurfaceBox.component.ui":include_str!("../../project/shared/SurfaceBox.component.ui"),
                "CommandText.component.ui":include_str!("../../project/shared/CommandText.component.ui"),
                "SolidButton.component.ui":include_str!("../../project/shared/SolidButton.component.ui"),
                "Button.component.ui":forma::BUTTON_COMPONENT,
            })
            .to_string()
        });
        let snap_on = model.state["snapEnabled"] != false;
        let snap_text = if snap_on {
            "✓ Привязки"
        } else {
            "Привязки"
        };
        if show_sketch_hud {
            let state = json!({
                "width":canvas_width,
                "snapEnabled":snap_on,
                "snapText":snap_text,
                "snapItems":[{"key":"hud-snap-2d"}],
                "zoomButtons":[
                    {"key":"zoom-in-2d","label":"+","title":"Приблизить","dir":"in"},
                    {"key":"zoom-out-2d","label":"−","title":"Отдалить","dir":"out"}
                ]
            });
            crate::project::mount(
                &mut doc,
                "sketch-hud",
                crate::project::document(hud_files, "CanvasHud.ui", &state)?,
            )?;
        }
        if show_viewport_hud {
            let state = json!({
                "width":viewport,
                "snapEnabled":snap_on,
                "snapText":snap_text,
                "snapItems":[{"key":"hud-snap-3d"}],
                "zoomButtons":[
                    {"key":"zoom-in-3d","label":"+","title":"Приблизить","dir":"in"},
                    {"key":"zoom-out-3d","label":"−","title":"Отдалить","dir":"out"}
                ]
            });
            crate::project::mount(
                &mut doc,
                "viewport-hud",
                crate::project::document(hud_files, "CanvasHud.ui", &state)?,
            )?;
        }
    }
    static HINT_FILES: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let hint_files = HINT_FILES.get_or_init(|| {
        json!({"EmptyPane.ui":include_str!("../../project/shell/EmptyPane.ui"),"CommandText.component.ui":include_str!("../../project/shared/CommandText.component.ui")})
            .to_string()
    });
    for (visible, key, pane, w) in [
        (empty_sketch, "sketch-hint", "2d", canvas_width),
        (empty_scene, "scene-hint", "3d", viewport),
    ] {
        if visible {
            let labels = &workbench::project()["hints"][pane]["ru"];
            let state = json!({"width":hint_width(w),"title":labels[0],"detail":labels[1]});
            crate::project::mount(
                &mut doc,
                key,
                crate::project::document(hint_files, "EmptyPane.ui", &state)?,
            )?;
        }
    }
    if has_dock_rail {
        crate::project::mount(
            &mut doc,
            "dock-rail",
            crate::dock::rail(model, (rail_width - 1.).max(1.), height.into())?,
        )?;
    }
    if has_dock_body {
        let dock = (dock - rail_width - 1.).max(1.);
        let inner_w = (dock - 24.).max(20.);
        let is_props_tab = model.state["dockTab"] == "props";
        let props = stacked_dock || is_props_tab;
        let scene = !is_props_tab && (stacked_dock || model.state["dockTab"] == "scene");
        static DOCK_BODY_FILES: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        let files = DOCK_BODY_FILES.get_or_init(|| {
            json!({
                "NativeDockBody.ui": include_str!("../../project/dock/NativeDockBody.ui"),
                "LeftText.component.ui": include_str!("../../project/shared/LeftText.component.ui"),
                "SurfaceBox.component.ui": include_str!("../../project/shared/SurfaceBox.component.ui"),
            })
            .to_string()
        });
        let heading = model
            .selected_sketch()
            .map(|i| format!("ЭСКИЗ {}", i + 1))
            .or_else(|| model.selected.map(|i| format!("ТЕЛО {}", i + 1)))
            .unwrap_or_else(|| "ИНСПЕКТОР".into());
        let geom_val_w = (inner_w * 0.48).clamp(72., 128.);
        let geom_lbl_w = (inner_w - geom_val_w - 8.).max(30.);
        let meshes_str = model.state["meshesValue"].as_u64().unwrap_or(0).to_string();
        let tris_str = model.state["trianglesValue"]
            .as_u64()
            .unwrap_or(0)
            .to_string();
        let vol_str = model.state["volumeValue"].as_str().unwrap_or("—");
        let area_str = model.state["areaValue"].as_str().unwrap_or("—");
        let show_geom = is_props_tab
            || (props && model.selected.is_none() && model.selected_sketch().is_none());
        let state = json!({
            "width": dock,
            "height": f64::from(height),
            "innerWidth": inner_w,
            "showScene": scene,
            "showProperties": props,
            "headingRuns": [{"text": heading, "color": "#ece9e4"}],
            "showGeometry": show_geom,
            "geomSectionRuns": [{"text": "ГЕОМЕТРИЯ СЦЕНЫ", "color": "#8c877f"}],
            "geomLabelWidth": geom_lbl_w,
            "geomValueWidth": geom_val_w,
            "geomRows": [
                {"id": "g-bodies", "labelRuns": [{"text": "Тел", "color": "#9b968e"}], "valueRuns": [{"text": meshes_str, "color": "#ece9e4"}]},
                {"id": "g-tris", "labelRuns": [{"text": "Треугольников", "color": "#9b968e"}], "valueRuns": [{"text": tris_str, "color": "#ece9e4"}]},
                {"id": "g-vol", "labelRuns": [{"text": "Объём", "color": "#9b968e"}], "valueRuns": [{"text": vol_str, "color": "#ece9e4"}]},
                {"id": "g-area", "labelRuns": [{"text": "Площадь", "color": "#9b968e"}], "valueRuns": [{"text": area_str, "color": "#ece9e4"}]},
            ],
        });
        let mut panel = crate::project::document(files, "NativeDockBody.ui", &state)?;
        if scene {
            let scene_h =
                if props && (model.selected.is_some() || model.selected_sketch().is_some()) {
                    (f64::from(height) * 0.42).max(160.)
                } else {
                    (f64::from(height) - 180.).max(160.)
                };
            crate::project::mount(
                &mut panel,
                "scene",
                scene_panel(model, dock, scene_h * 2.0)?,
            )?;
        }
        if props && (model.selected.is_some() || model.selected_sketch().is_some()) {
            static TRANSFORM_FILES: std::sync::OnceLock<String> = std::sync::OnceLock::new();
            let files = TRANSFORM_FILES.get_or_init(|| {
                json!({
                    "NativeTransformInspector.ui": include_str!("../../project/scene/NativeTransformInspector.ui"),
                    "LeftText.component.ui": include_str!("../../project/shared/LeftText.component.ui"),
                    "SurfaceBox.component.ui": include_str!("../../project/shared/SurfaceBox.component.ui"),
                    "SolidButton.component.ui": include_str!("../../project/shared/SolidButton.component.ui"),
                    "Button.component.ui": forma::BUTTON_COMPONENT,
                })
                .to_string()
            });
            let mut fields = crate::model::transform_fields().to_vec();
            fields.retain(|f| f["bodyOnly"] != true || model.selected.is_some());
            let revision = model.state["transformRevision"].as_u64().unwrap_or(0);
            let selection = if let Some(i) = model.selected {
                format!("body-{i}")
            } else {
                format!("sketch-{}", model.selected_sketch().unwrap())
            };
            for field in &mut fields {
                let id = field["id"].as_str().unwrap().to_owned();
                let caption = match id.as_str() {
                    "dx" => "Смещение X, мм",
                    "dy" => "Смещение Y, мм",
                    "dz" => "Смещение Z, мм",
                    "angle" => "Поворот Z, °",
                    "scale" => "Масштаб",
                    _ => id.as_str(),
                };
                field["caption"] = json!(caption);
                field["labelRuns"] = json!([{"text": caption, "color": "#b7b5b1"}]);
                field["inputKey"] = json!(format!("transform-{id}-{selection}-{revision}"));
            }
            let input_w = (inner_w * 0.42).clamp(64., 112.);
            let label_w = (inner_w - input_w - 8.).max(30.);
            let err_str = model.state["transformError"].as_str().unwrap_or("");
            let state = json!({
                "groupTransform": false,
                "width": dock,
                "innerWidth": inner_w,
                "labelWidth": label_w,
                "inputWidth": input_w,
                "inputInnerWidth": (input_w - 12.).max(20.),
                "sectionRuns": [{"text": "ТРАНСФОРМАЦИЯ", "color": "#8c877f"}],
                "fields": fields,
                "applyLabel": "Применить",
                "disabled": model.dirty && model.selected.is_some(),
                "errorRuns": [{"text": err_str, "color": "#ebb067"}],
                "hasError": !err_str.is_empty(),
            });
            crate::project::mount(
                &mut panel,
                "transform",
                crate::project::document(files, "NativeTransformInspector.ui", &state)?,
            )?;
        }
        if let Some(i) = model.selected.filter(|_| props) {
            let material = &model.groups.materials[i];
            let mut fields = crate::material::inspector_fields(i, material.as_ref());
            for field in &mut fields {
                let lbl = field["label"].as_str().unwrap_or("").to_owned();
                field["labelRuns"] = json!([{"text": lbl, "color": "#b7b5b1"}]);
            }
            static MATERIAL_FILES: std::sync::OnceLock<String> = std::sync::OnceLock::new();
            let files = MATERIAL_FILES.get_or_init(|| {
                json!({
                    "NativeMaterialInspector.ui": include_str!("../../project/scene/NativeMaterialInspector.ui"),
                    "LeftText.component.ui": include_str!("../../project/shared/LeftText.component.ui"),
                    "SurfaceBox.component.ui": include_str!("../../project/shared/SurfaceBox.component.ui"),
                    "SolidButton.component.ui": include_str!("../../project/shared/SolidButton.component.ui"),
                    "Button.component.ui": forma::BUTTON_COMPONENT,
                })
                .to_string()
            });
            let input_w = (inner_w * 0.42).clamp(64., 112.);
            let label_w = (inner_w - input_w - 8.).max(30.);
            let error = model.state["materialError"].as_str().unwrap_or("");
            let state = json!({
                "width": dock,
                "innerWidth": inner_w,
                "labelWidth": label_w,
                "inputWidth": input_w,
                "inputInnerWidth": (input_w - 12.).max(20.),
                "sectionRuns": [{"text": "МАТЕРИАЛ", "color": "#8c877f"}],
                "fields": fields,
                "hasMaterial": material.is_some(),
                "resetLabel": "Сбросить материал",
                "showNote": true,
                "noteRuns": [{"text": "Поддерживаются цвет (#RRGGBB), металл, шероховатость и прозрачность.", "color": "#7c776f"}],
                "hasError": !error.is_empty(),
                "errorRuns": [{"text": error, "color": "#ebb067"}],
            });
            crate::project::mount(
                &mut panel,
                "material",
                crate::project::document(files, "NativeMaterialInspector.ui", &state)?,
            )?;
        }
        if let Some(slot) = model
            .selected_sketch()
            .filter(|_| props)
            .and_then(|i| model.sketches()[i].slot)
        {
            static SLOT_FILES: std::sync::OnceLock<String> = std::sync::OnceLock::new();
            let files = SLOT_FILES.get_or_init(|| {
                json!({
                    "NativeSlotDimensions.ui": include_str!("../../project/sketch/NativeSlotDimensions.ui"),
                    "LeftText.component.ui": include_str!("../../project/shared/LeftText.component.ui"),
                    "SurfaceBox.component.ui": include_str!("../../project/shared/SurfaceBox.component.ui"),
                })
                .to_string()
            });
            let distance = slot.center_distance().ok_or("Invalid slot dimensions")?;
            let input_w = (inner_w * 0.42).clamp(64., 112.);
            let label_w = (inner_w - input_w - 8.).max(30.);
            let err_str = model.state["slotEditError"].as_str().unwrap_or("");
            let state = json!({
                "width": dock,
                "innerWidth": inner_w,
                "labelWidth": label_w,
                "inputWidth": input_w,
                "inputInnerWidth": (input_w - 12.).max(20.),
                "sectionRuns": [{"text": "РАЗМЕРЫ ПАЗА", "color": "#8c877f"}],
                "lengthLabel": "Длина паза, мм",
                "widthLabel": "Ширина паза, мм",
                "lengthRuns": [{"text": "Длина, мм", "color": "#b7b5b1"}],
                "widthRuns": [{"text": "Ширина, мм", "color": "#b7b5b1"}],
                "lengthText": (distance + slot.width).to_string(),
                "widthText": slot.width.to_string(),
                "errorRuns": [{"text": err_str, "color": "#ebb067"}],
                "showError": !err_str.is_empty(),
            });
            let dimensions = crate::project::document(files, "NativeSlotDimensions.ui", &state)?;
            crate::project::mount(&mut panel, "dimensions", dimensions)?;
        }
        crate::project::mount(&mut doc, "dock-body", panel)?;
    }
    if model.profile_command() {
        let op_width = if command > 0. { command } else { viewport };
        let op_height = if command > 0. {
            f64::from(height)
        } else {
            180.
        };
        crate::project::mount(
            &mut doc,
            "operation",
            crate::command_panel::extrusion(model, op_width, op_height, command == 0.)?,
        )?;
    }
    if numeric_card {
        static AUTHORING_FILES: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        static RECT_FIELDS: std::sync::OnceLock<Vec<Value>> = std::sync::OnceLock::new();
        let files = AUTHORING_FILES.get_or_init(|| {
            json!({
                "NativeSketchAuthoring.ui": include_str!("../../project/sketch/NativeSketchAuthoring.ui"),
                "LeftText.component.ui": include_str!("../../project/shared/LeftText.component.ui"),
                "SurfaceBox.component.ui": include_str!("../../project/shared/SurfaceBox.component.ui"),
                "SolidButton.component.ui": include_str!("../../project/shared/SolidButton.component.ui"),
                "Button.component.ui": forma::BUTTON_COMPONENT,
            })
            .to_string()
        });
        let is_slot = model.state["sketchTool"] == "slot";
        let mut fields = if is_slot {
            model.slot_draft.fields()
        } else {
            RECT_FIELDS
                .get_or_init(|| {
                    let mut base: Vec<Value> =
                        serde_json::from_str(project_json!("sketch/rectangle-fields.json"))
                            .unwrap();
                    for field in &mut base {
                        field["label"] = field["ru"].clone();
                        field["inputKey"] =
                            json!(format!("rectangle-{}", field["id"].as_str().unwrap()));
                    }
                    base
                })
                .clone()
        };
        for field in &mut fields {
            let lbl = field["label"].as_str().unwrap_or("").to_owned();
            field["labelRuns"] = json!([{"text": lbl, "color": "#b7b5b1"}]);
        }
        let inner_w = (card_width - 24.).max(80.);
        let input_w = (inner_w * 0.44).clamp(64., 112.);
        let label_w = (inner_w - input_w - 8.).max(30.);
        let card_h = if stacked {
            (f64::from(height) - bar - sketch_height).max(160.)
        } else {
            sketch_height.max(160.)
        };
        let (title, hint, apply_label, err_str, disabled) = if is_slot {
            let err = model.slot_draft.slot().err().unwrap_or_default();
            (
                "Паз — центры и ширина",
                "Два центра торцов и полная ширина, мм.",
                "Создать паз",
                err.clone(),
                !err.is_empty(),
            )
        } else {
            let err = model.state["rectangleError"].as_str().unwrap_or("").to_owned();
            (
                "Прямоугольник — размеры",
                "Начальная точка и положительные размеры, мм.",
                "Создать прямоугольник",
                err,
                false,
            )
        };
        let hint_inner = if is_slot { 18. } else { 30. };
        let state = json!({
            "slot": is_slot,
            "stacked": stacked,
            "width": card_width,
            "cardHeight": card_h,
            "borderHeight": (card_h - 1.).max(1.),
            "borderWidth": (card_width - 1.).max(1.),
            "innerWidth": inner_w,
            "labelWidth": label_w,
            "inputWidth": input_w,
            "inputInnerWidth": (input_w - 12.).max(20.),
            "fields": fields,
            "titleRuns": [{"text": title, "color": "#ece9e4"}],
            "hintInnerHeight": hint_inner,
            "hintBoxHeight": hint_inner + 6.,
            "hintRuns": [{"text": hint, "color": "#8c877f"}],
            "applyLabel": apply_label,
            "invalid": !err_str.is_empty(),
            "disabled": disabled,
            "errorRuns": [{"text": err_str, "color": "#ebb067"}],
        });
        crate::project::mount(
            &mut doc,
            "numeric-sketch",
            crate::project::document(files, "NativeSketchAuthoring.ui", &state)?,
        )?;
    }
    if sketch > 0. {
        crate::project::mount(
            &mut doc,
            "sketch-tools",
            sketch_toolbar(model, sketch_tools_w, sketch_pill_height)?,
        )?;
        if show_sketch_extras {
            let project = workbench::project();
            let box_c = if model.state["boxSelect"] == true {
                "#e29a5a"
            } else {
                "#b7b5b1"
            };
            let box_path = project["icons"]["box"].as_str().unwrap();
            let fit_path = project["framing"]["fit"]["path"].as_str().unwrap();
            let files = json!({
                "SketchExtraTools.ui":include_str!("../../project/sketch/SketchExtraTools.ui"),
                "SketchIcon.component.ui":include_str!("../../project/shared/SketchIcon.component.ui"),"ToolButton.component.ui":include_str!("../../project/shared/ToolButton.component.ui"),
                "SolidButton.component.ui":include_str!("../../project/shared/SolidButton.component.ui"),
                "Button.component.ui":forma::BUTTON_COMPONENT,
                "icons/box.svg":format!(r#"<svg viewBox="0 0 24 24"><path d="{box_path}" fill="none" stroke="{box_c}" stroke-width="1.8" stroke-linecap="round"/></svg>"#),
                "icons/fit.svg":format!(r##"<svg viewBox="0 0 24 24"><path d="{fit_path}" fill="none" stroke="#b7b5b1" stroke-width="1.8"/></svg>"##),
                "icons/close.svg":r##"<svg viewBox="0 0 24 24"><path d="M6 6l12 12M18 6 6 18" fill="none" stroke="#b7b5b1" stroke-width="1.8" stroke-linecap="round"/></svg>"##,
            });
            let state = json!({
                "boxSelect":model.state["boxSelect"] == true,
                "hasSelectedSketch":model.selected_sketch().is_some(),
                "boxPath":box_path,
                "fitPath":fit_path,
                "boxLabel":"Рамка",
                "xyTitle":"Вернуться к плоскости XY",
                "fitTitle":"Вписать · F",
                "fitLabel":"Вписать",
                "dimsLabel":"Размеры",
                "closeLabel":"Скрыть панель эскизов",
            });
            crate::project::mount(
                &mut doc,
                "sketch-extras",
                crate::project::document(&files.to_string(), "SketchExtraTools.ui", &state)?,
            )?;
        }
        doc.images.insert(
            "scene/sketch.svg".into(),
            crate::sketch_canvas::layer(model, canvas_width, sketch_height),
        );
    }
    if let Some(image) = image {
        doc.images.insert("scene/solid.svg".into(), image);
    }
    Ok((doc, triangles))
}

pub fn render(model: &Model, workspace: Workspace) -> Result<WorkspaceScene, String> {
    let (width, height) = (workspace.width, workspace.height);
    let (doc, triangles) = workspace_document(model, workspace, false)?;
    finish_scene(model, doc, triangles, width, height, 0)
}

fn show_edge_selection(model: &Model) -> bool {
    model.state["editorOpen"] != true
        && model.state["pickMode"] == "edge"
        && (model.selected.is_some()
            || model
                .selected_nurbs
                .is_some_and(|i| model.groups.nurbs[i].1.definition.get("brep").is_some()))
}
#[cfg(feature = "native")]
pub fn viewport_rect_3d(model: &Model, [width, height]: [u32; 2]) -> Option<[f64; 4]> {
    if width == 0 || height == 0 {
        return None;
    }
    let bar = shell_height(model, height);
    if height <= bar {
        return None;
    }
    let ws_h = height - bar;
    if model.state["editorOpen"] == true {
        let w = f64::from(width);
        let panel_w = 520_f64.min(w * 0.7);
        let vw = w - panel_w;
        return (vw > 1.0).then_some([panel_w, f64::from(bar), vw, f64::from(ws_h)]);
    }
    let ws = Workspace::for_size(model, width, ws_h).ok()?;
    let [vx, vw, vh] = ws.body_viewport_rect()?;
    Some([vx, f64::from(bar), vw, vh])
}

pub fn shell_height(model: &Model, height: u32) -> u32 {
    let solid_bars = model.state["editorOpen"] != true && model.state["workspaceMode"] != "mesh";
    let mut h = if solid_bars { 76 } else { 40 };
    if solid_bars && model.state["createOpen"] == true {
        h += 38;
    }
    if show_edge_selection(model) {
        h += 36;
    }
    h.min(height / 2)
}

fn source_workspace(
    model: &Model,
    width: u32,
    height: u32,
    gpu_underlay: bool,
) -> Result<(Document, usize), String> {
    let width = f64::from(width);
    let height = f64::from(height);
    let panel_width = 520_f64.min(width * 0.7);
    let viewport_width = width - panel_width;
    let (image, triangles) = if gpu_underlay {
        let tris: usize = visible_meshes_colored(model)
            .iter()
            .map(|c| c.mesh.indices.len() / 3)
            .sum();
        (None, tris)
    } else {
        let mesh = mesh_layer(model, viewport_width, height)?;
        let tris = mesh.as_ref().map_or(0, |i| i.shapes.len());
        let mut floor = crate::floor_grid::layer(
            viewport_width,
            height,
            model.camera,
            model.view_center,
            model.state["gridVisible"] == true,
        );
        if let Some(mesh) = mesh {
            floor.shapes.extend(mesh.shapes);
        }
        (Some(floor), tris)
    };
    static FILES: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let files = FILES.get_or_init(|| {
        json!({
            "SourceWorkspace.ui": include_str!("../../project/editor/SourceWorkspace.ui"),
            "LeftText.component.ui": include_str!("../../project/shared/LeftText.component.ui"),
            "SurfaceBox.component.ui": include_str!("../../project/shared/SurfaceBox.component.ui"),
            "SolidCanvasLayer.component.ui": include_str!("../../project/shared/SolidCanvasLayer.component.ui"),
            "SolidButton.component.ui": include_str!("../../project/shared/SolidButton.component.ui"),
            "Button.component.ui": forma::BUTTON_COMPONENT,
        })
        .to_string()
    });
    let bottom_reserve = if width >= 640. && height >= 220. {
        24.0
    } else {
        0.0
    };
    let text_h = (height - 40.0 - 30.0 - bottom_reserve).max(40.0);
    let auto_on = model.state["autoRender"] == true;
    let parts = model.state["meshesValue"].as_u64().unwrap_or(0);
    let tris_val = model.state["trianglesValue"].as_u64().unwrap_or(0);
    let stats_str = if parts > 0 {
        format!("{parts} тел · {tris_val} тр.")
    } else {
        String::new()
    };
    let stats_w = (panel_width - 196.0).clamp(1.0, 210.0);
    let status_str = model.state["statusSummary"].as_str().unwrap_or("");
    let status_color = if model.dirty { "#d9b084" } else { "#9b968e" };
    let state = json!({
        "width": width,
        "height": height,
        "panelWidth": panel_width,
        "columns": [panel_width, "*"],
        "viewportWidth": viewport_width,
        "hasMesh": image.is_some(),
        "textHeight": text_h,
        "bottomReserve": bottom_reserve,
        "editorInnerWidth": (panel_width - 2.0).max(40.0),
        "editorInnerHeight": (text_h - 6.0).max(20.0),
        "source": model.source,
        "sourceLabel": model.state["sourceLabel"],
        "renderLabel": model.state["renderLabel"],
        "autoRender": auto_on,
        "autoLabel": if auto_on { "✓ Авто" } else { "Авто" },
        "statsWidth": stats_w,
        "statsRuns": [{"text": stats_str, "color": "#8c877f"}],
        "statusTextWidth": (panel_width - 24.0).max(40.0),
        "statusRuns": [{"text": status_str, "color": status_color}],
    });
    let mut root = crate::project::document(files, "SourceWorkspace.ui", &state)?;
    if let Some(mesh) = image {
        root.images.insert("scene/solid.svg".into(), mesh);
    }
    Ok((root, triangles))
}

pub fn window_scene(model: &Model, size: [u32; 2]) -> Result<WorkspaceScene, String> {
    window_scene_with_gpu(model, size, false)
}

pub fn window_scene_with_gpu(
    model: &Model,
    [width, height]: [u32; 2],
    gpu_underlay: bool,
) -> Result<WorkspaceScene, String> {
    let bar = shell_height(model, height);
    let (workspace, triangles) = if model.state["editorOpen"] == true {
        source_workspace(model, width, height - bar, gpu_underlay)?
    } else {
        workspace_document(
            model,
            Workspace::for_size(model, width, height - bar)?,
            gpu_underlay,
        )?
    };
    let can_undo = model.state["canUndo"] == true;
    let can_redo = model.state["canRedo"] == true;
    static SHELL_FILES: std::sync::OnceLock<[String; 4]> = std::sync::OnceLock::new();
    let files = &SHELL_FILES.get_or_init(|| {
        std::array::from_fn(|mask| {
            let undo_color = if (mask & 1) != 0 { "#c8c4bd" } else { "#5c5852" };
            let redo_color = if (mask & 2) != 0 { "#c8c4bd" } else { "#5c5852" };
            json!({
                "NativeEdgeSelection.ui":include_str!("../../project/selection/NativeEdgeSelection.ui"),
                "NativeMenuChoices.ui":include_str!("../../project/commands/NativeMenuChoices.ui"),
                "GroupTools.ui":include_str!("../../project/scene/GroupTools.ui"),
                "SolidWorkspaceBar.ui":include_str!("../../project/viewport/SolidWorkspaceBar.ui"),
                "PrimitiveBar.ui":include_str!("../../project/modeling/PrimitiveBar.ui"),
                "HistoryTools.ui":include_str!("../../project/shell/HistoryTools.ui"),
                "WorkbenchShell.ui":include_str!("../../project/shell/WorkbenchShell.ui"),
                "ShellActions.ui":include_str!("../../project/shell/ShellActions.ui"),
                "LeftText.component.ui":include_str!("../../project/shared/LeftText.component.ui"),
                "SketchIcon.component.ui":include_str!("../../project/shared/SketchIcon.component.ui"),"ToolButton.component.ui":include_str!("../../project/shared/ToolButton.component.ui"),
                "SurfaceBox.component.ui":include_str!("../../project/shared/SurfaceBox.component.ui"),
                "CommandText.component.ui":include_str!("../../project/shared/CommandText.component.ui"),
                "SolidButton.component.ui":include_str!("../../project/shared/SolidButton.component.ui"),"Button.component.ui":forma::BUTTON_COMPONENT,
                "icons/undo.svg":format!(r#"<svg viewBox="0 0 24 24"><path d="M9 14 4 9l5-5M4 9h10.5a5.5 5.5 0 0 1 0 11H11" fill="none" stroke="{undo_color}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#),
                "icons/redo.svg":format!(r#"<svg viewBox="0 0 24 24"><path d="m15 14 5-5-5-5M20 9H9.5a5.5 5.5 0 0 0 0 11H13" fill="none" stroke="{redo_color}" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"/></svg>"#),
                "icons/chevron.svg":r##"<svg viewBox="0 0 24 24"><path d="m6 9 6 6 6-6" fill="none" stroke="#8c877f" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"/></svg>"##,
                "icons/search.svg":r##"<svg viewBox="0 0 24 24"><circle cx="11" cy="11" r="7" fill="none" stroke="#8c877f" stroke-width="2"/><path d="m20 20-3.5-3.5" fill="none" stroke="#8c877f" stroke-width="2" stroke-linecap="round"/></svg>"##,
                "icons/prim-cube.svg":r##"<svg viewBox="0 0 24 24"><path d="M4 7l8-4 8 4v10l-8 4-8-4zM4 7l8 4 8-4M12 11v10" fill="none" stroke="#c8c4bd" stroke-width="1.7" stroke-linejoin="round"/></svg>"##,
                "icons/prim-cylinder.svg":r##"<svg viewBox="0 0 24 24"><path d="M5 7c0-1.7 3.1-3 7-3s7 1.3 7 3-3.1 3-7 3-7-1.3-7-3zM5 7v10c0 1.7 3.1 3 7 3s7-1.3 7-3V7" fill="none" stroke="#c8c4bd" stroke-width="1.7"/></svg>"##,
                "icons/prim-sphere.svg":r##"<svg viewBox="0 0 24 24"><circle cx="12" cy="12" r="9" fill="none" stroke="#c8c4bd" stroke-width="1.7"/><path d="M3.6 9h16.8M3.6 15h16.8" fill="none" stroke="#c8c4bd" stroke-width="1.4"/></svg>"##,
                "icons/prim-curve.svg":r##"<svg viewBox="0 0 24 24"><path d="M4 18C7 6 17 18 20 6" fill="none" stroke="#77eac5" stroke-width="1.8" stroke-linecap="round"/></svg>"##,
                "icons/prim-surface.svg":r##"<svg viewBox="0 0 24 24"><path d="M3 16c4-4 8 2 12-2l6-6c-4 4-8-2-12 2z" fill="none" stroke="#77eac5" stroke-width="1.7" stroke-linejoin="round"/></svg>"##})
            .to_string()
        })
    })[usize::from(can_undo) | (usize::from(can_redo) << 1)];
    let w_px = f64::from(width);
    let show_edges = show_edge_selection(model);
    let header = 40.min(bar);
    let control_height = 28_f64.min(f64::from(header));
    let pad_top = ((f64::from(header) - 1. - control_height) / 2.)
        .max(0.)
        .floor();
    let pad_bottom = (f64::from(header) - 1. - control_height - pad_top).max(0.);
    let header_rows = if header >= 32 {
        json!([pad_top, control_height, pad_bottom, 1.])
    } else {
        json!([0., header, 0., 0.])
    };
    let right_pad = if w_px >= 520. { 8. } else { 0. };
    let left_pad = if cfg!(target_os = "macos") && model.state["fullscreen"] != true && w_px >= 520.
    {
        78.
    } else {
        right_pad
    };
    let compact_actions = w_px < 640.;
    let source_width = if !compact_actions { 36. } else { w_px.min(44.) };
    let command_width = if !compact_actions {
        154.
    } else {
        (w_px - source_width).clamp(0., 132.) * 0.6
    };
    let generators_width = if !compact_actions { 92. } else { 0. };
    let export_width = if !compact_actions {
        78.
    } else {
        (w_px - source_width).clamp(0., 132.) * 0.4
    };
    let show_native_settings = !compact_actions && w_px >= 760.;
    let settings_width = if show_native_settings { 34. } else { 0. };
    let actions_total = source_width
        + command_width
        + generators_width
        + export_width
        + settings_width
        + if !compact_actions { 18. } else { 0. };
    let pad_sum = left_pad + right_pad;
    let file_width = (w_px - actions_total - pad_sum).clamp(1., 128.);
    let gap1 = if file_width > 0. && w_px >= 520. {
        6.
    } else {
        0.
    };
    let history_width = (w_px - actions_total - file_width - gap1 - pad_sum).clamp(2., 64.);
    let gap2 = if history_width > 0. && w_px >= 520. {
        10.
    } else {
        0.
    };
    let show_badge = w_px >= 960.;
    let badge_width = if show_badge { 110. } else { 0. };
    let gap_badge = if show_badge { 8. } else { 0. };
    let mid_gap = if w_px >= 520. { 8. } else { 0. };
    let show_mode_switch = w_px >= 760.;
    let left_used = left_pad + file_width + gap1 + history_width + gap2;
    let right_used = mid_gap + badge_width + gap_badge + actions_total + right_pad;
    let avail_star = (w_px - left_used - right_used).max(0.);
    let mode_columns = if show_mode_switch && avail_star >= 118. {
        let mode_left = ((w_px - 118.) * 0.5 - left_used).clamp(0., avail_star - 118.);
        json!([mode_left, 118., "*"])
    } else {
        json!(["*", 118., "*"])
    };
    let show_workspace_bar = model.state["editorOpen"] != true
        && model.state["workspaceMode"] != "mesh"
        && bar >= header + 36;
    let show_create_bar =
        show_workspace_bar && model.state["createOpen"] == true && bar >= header + 36 + 38;
    let mut rows = vec![json!(header)];
    if show_workspace_bar {
        rows.push(json!(36));
    }
    let create_row = rows.len() + 1;
    if show_create_bar {
        rows.push(json!(38));
    }
    let edge_row = rows.len() + 1;
    if show_edges && bar > rows.iter().filter_map(|v| v.as_u64()).sum::<u64>() as u32 {
        let used: u32 = rows.iter().filter_map(|v| v.as_u64()).sum::<u64>() as u32;
        rows.push(json!(bar - used));
    }
    let workspace_row = rows.len() + 1;
    rows.push(json!("*"));
    let bar_inner_w = (w_px - 20.).max(1.);
    let ws_prefix_w = 48. + 4. + 92. + 4. + 68. + 8. + 1. + 8.;
    let group_avail = (bar_inner_w - ws_prefix_w).max(0.);
    let show_label = group_avail >= 430.;
    let show_statusbar = height >= 260 && w_px >= 640.;
    let selected_count = usize::from(model.selected.is_some())
        + usize::from(model.selected_sketch().is_some())
        + usize::from(model.selected_nurbs.is_some());
    let show_status_hint = w_px >= 1120.;
    let status_hint_width = if show_status_hint { 430. } else { 0. };
    let status_hint = if show_status_hint {
        if model.state["workspaceMode"] == "mesh" || model.state["editorOpen"] == true {
            "3D · ЛКМ/ПКМ: вращение · СКМ или Shift: перенос · Колесо: масштаб"
        } else {
            "2D · ЛКМ: рисовать / выбор · СКМ или Shift: перенос · Колесо: масштаб"
        }
    } else {
        ""
    };
    let mut shell_state = json!({"windowFill":if gpu_underlay{"#00000000"}else{"#1e1d1b"},"showEdges":show_edges,"showWorkspaceBar":show_workspace_bar,"showCreateBar":show_create_bar,"createRow":create_row,"edgeRow":edge_row,"workspaceRow":workspace_row,"showModeSwitch":show_mode_switch,"workspaceMode":model.state["workspaceMode"],"width":width,"height":height,"headerHeight":header,"controlHeight":control_height,"headerRows":header_rows});
    if let Some(obj) = shell_state.as_object_mut() {
        obj.extend(
            json!({"modeColumns":mode_columns,"showChevron":file_width>=96.,"showBadge":show_badge,"showStatusbar":show_statusbar,"showStatusHint":show_status_hint,"statusSummary":format!("Плоскость: XY   Выбрано: {selected_count}"),"statusHint":status_hint,"statusHintWidth":status_hint_width,"rows":rows,"columns":[left_pad,file_width,gap1,history_width,gap2,"*",mid_gap,badge_width,gap_badge,actions_total,right_pad],"fileName":model.name,"fileWidth":file_width})
                .as_object()
                .unwrap()
                .clone(),
        );
    }
    let mut shell = crate::project::document(files, "WorkbenchShell.ui", &shell_state)?;
    if show_edges {
        let count = model.state["selectedEdges"].as_array().map_or(0, Vec::len);
        let label = |key: &str| {
            model.state[key]
                .as_u64()
                .map(|i| (i + 1).to_string())
                .unwrap_or_else(|| "—".into())
        };
        let state = json!({
            "width": bar_inner_w,
            "hasSelection": count > 0,
            "countLabel": format!("Рёбра: {count}"),
            "primaryLabel": format!("Ребро {}", label("selectedEdge")),
            "additionalLabel": format!("+ Ребро {}", label("additionalEdge")),
            "addLabel": "Добавить ребро",
            "addDisabled": model.state["additionalEdge"].is_null(),
        });
        crate::project::mount(
            &mut shell,
            "edge-selection",
            crate::project::document(files, "NativeEdgeSelection.ui", &state)?,
        )?;
    }
    if show_workspace_bar {
        let spaced = group_avail >= 350.;
        let picker_width = if spaced {
            122.
        } else {
            (group_avail * 0.34).max(1.)
        };
        let picker_total = picker_width + if show_label { 76. } else { 0. };
        let move_width = if spaced {
            118.
        } else {
            (group_avail * 0.33).max(1.)
        };
        let add_width = if spaced {
            104.
        } else {
            (group_avail * 0.33).max(1.)
        };
        let group_total_w = if spaced {
            picker_total + move_width + add_width + 12.
        } else {
            group_avail.max(1.)
        };
        let show_groups = group_avail >= 90.;
        let show_extras = group_avail >= group_total_w + 230.;
        let snap_on = model.state["snapEnabled"] != false;
        let ws_state = json!({
            "width":bar_inner_w,
            "inputLabel":"Мышь",
            "toolsOpen":model.state["toolsOpen"] != false,
            "toolsLabel":"Инструменты",
            "createOpen":model.state["createOpen"] == true,
            "createLabel":"Создать",
            "showGroups":show_groups,
            "groupWidth":group_total_w,
            "showExtras":show_extras,
            "snapEnabled":snap_on,
            "snapLabel":if snap_on { "Привязки: вкл" } else { "Привязки: выкл" },
            "isolated":model.state["isolated"] == true,
            "isolateDisabled":model.selected.is_none() && model.state["isolated"] != true,
            "isolateLabel":if model.state["isolated"] == true { "Выйти из изоляции" } else { "Изолировать тела" },
        });
        let mut ws_bar = crate::project::document(files, "SolidWorkspaceBar.ui", &ws_state)?;
        if show_groups {
            let current = model.groups.name(model.active_group);
            let current_label = if current.is_empty() {
                "Без группы".to_owned()
            } else {
                current.to_owned()
            };
            let state = json!({"width":group_total_w,"height":26.,"spaced":spaced,"showLabel":show_label,"pickerTotalWidth":picker_total,"pickerWidth":picker_width,"moveWidth":move_width,"addWidth":add_width,
                "current":current_label,"createIn":"Создавать в",
                "moveLabel":"Перенести выбор","addLabel":"Новая группа","moveDisabled":!model.can_edit_selection() && model.selected_nurbs.is_none(),"busy":false});
            crate::project::mount(
                &mut ws_bar,
                "group-tools",
                crate::project::document(files, "GroupTools.ui", &state)?,
            )?;
        }
        crate::project::mount(&mut shell, "workspace-bar", ws_bar)?;
    }
    if show_create_bar {
        let can_extrude = model
            .selected_sketch()
            .and_then(|i| model.sketches().get(i))
            .is_some_and(|s| s.closed);
        let state = json!({"width":bar_inner_w,"title":"Примитивы","canExtrude":can_extrude});
        crate::project::mount(
            &mut shell,
            "create-bar",
            crate::project::document(files, "PrimitiveBar.ui", &state)?,
        )?;
    }
    let history = json!({"width":history_width,"buttonWidth":history_width/2.,"height":control_height,"undoTitle":"Отменить · Ctrl/⌘ Z","redoTitle":"Повторить · Ctrl/⌘ Shift Z","canUndo":model.state["canUndo"],"canRedo":model.state["canRedo"]});
    crate::project::mount(
        &mut shell,
        "history",
        crate::project::document(files, "HistoryTools.ui", &history)?,
    )?;
    let state = json!({"showGenerators":true,"compactActions":compact_actions,"showNativeSettings":show_native_settings,"height":control_height,"width":actions_total,"sourceWidth":source_width,"sourceLabel":model.state["sourceLabel"],"editorOpen":model.state["editorOpen"],"commandWidth":command_width,"commandTextWidth":if !compact_actions {(command_width - 62.).max(24.)} else {(command_width - 28.).max(16.)},"generatorsWidth":generators_width,"generatorsLabel":model.state["generatorsLabel"],"generatorsTitle":"Генераторы: коробка SKÅDIS + Вороной (с вкладышем), втулки, шестерни","exportWidth":export_width,
        "commandsLabel":model.state["commandsLabel"],"exportLabel":model.state["exportLabel"],"commandHelp":"Палитра команд","exportTitle":"Экспорт модели"});
    crate::project::mount(
        &mut shell,
        "shell-actions",
        crate::project::document(files, "ShellActions.ui", &state)?,
    )?;
    crate::project::mount(&mut shell, "workspace", workspace)?;
    if matches!(model.dialog.as_str(), "chooseGroup" | "chooseGroupParent") {
        let choosing_parent = model.dialog == "chooseGroupParent";
        let active = if choosing_parent {
            model.groups.parents[model.active_group as usize - 1]
        } else {
            model.active_group
        };
        let mut rows = crate::group_edit::tree(&model.groups.parents, 0);
        rows.insert(0, [0, 0]);
        let items = rows
            .into_iter()
            .filter_map(|[i, depth]| {
                if choosing_parent
                    && !crate::group_edit::change_parent(
                        &mut model.groups.parents.clone(),
                        model.active_group,
                        i,
                    )
                {
                    return None;
                }
                let name = model.groups.name(i);
                let label = if name.is_empty() {
                    if choosing_parent {
                        "Корень сцены"
                    } else {
                        "Без группы"
                    }
                } else {
                    name
                };
                let indent = "  ".repeat(depth.min(8) as usize);
                let text = format!("{indent}{label}");
                let active_row = i == active;
                Some(json!({
                    "id": i,
                    "key": format!("group-choice-{i}"),
                    "name": name,
                    "active": active_row,
                    "runs": [{"text": text, "color": if active_row { "#f7efe6" } else { "#e8e6e3" }}],
                }))
            })
            .collect::<Vec<_>>();
        let w = 208_f64.min(width.into());
        let menu_top = if choosing_parent {
            f64::from(bar) + 42.
        } else if show_workspace_bar {
            f64::from(header + 36)
        } else {
            f64::from(bar)
        };
        let h = (8. + 30. * items.len() as f64).min((f64::from(height) - menu_top).max(40.));
        let item_w = (w - 8.).max(32.);
        let state = json!({
            "width": w,
            "height": h,
            "itemWidth": item_w,
            "textWidth": (item_w - 20.).max(20.),
            "isFileMenu": false,
            "isEdgeMenu": false,
            "isGroupMenu": true,
            "isSettingsMenu": false,
            "items": items,
        });
        let choices = crate::project::document(files, "NativeMenuChoices.ui", &state)?;
        let picker_left = if choosing_parent {
            (f64::from(width) - 46. - w - 12.).max(0.)
        } else {
            10. + ws_prefix_w + if show_label { 76. } else { 0. }
        };
        shell = crate::project::dropdown(
            shell,
            choices,
            [width, height],
            [w, h],
            [
                picker_left.clamp(0., (f64::from(width) - w).max(0.)),
                menu_top,
            ],
        )?;
    }
    if matches!(model.dialog.as_str(), "chooseEdge" | "chooseAdditionalEdge") {
        let additional = model.dialog == "chooseAdditionalEdge";
        let selected = &model.state[if additional {
            "additionalEdge"
        } else {
            "selectedEdge"
        }];
        let items = model
            .selected_edges()?
            .iter()
            .map(|e| {
                let active_row = selected.as_u64() == Some(e.index as u64);
                let text = format!("Ребро {}", e.index + 1);
                json!({
                    "id": e.index.to_string(),
                    "key": format!("edge-choice-{}", e.index),
                    "active": active_row,
                    "runs": [{"text": text, "color": if active_row { "#f7efe6" } else { "#e8e6e3" }}],
                })
            })
            .collect::<Vec<_>>();
        let w = f64::from(width).min(176.);
        let h = (8. + 30. * (items.len() + 1) as f64).min((height - bar).into());
        let item_w = (w - 8.).max(32.);
        let state = json!({
            "width": w,
            "height": h,
            "itemWidth": item_w,
            "textWidth": (item_w - 20.).max(20.),
            "isFileMenu": false,
            "isEdgeMenu": true,
            "isGroupMenu": false,
            "isSettingsMenu": false,
            "noneRuns": [{"text": "Сбросить выбор", "color": "#9b968e"}],
            "items": items,
        });
        let choices = crate::project::document(files, "NativeMenuChoices.ui", &state)?;
        let count = model.state["selectedEdges"].as_array().map_or(0, Vec::len);
        let additional_offset = 114.0_f64 + 8. + if count > 0 { 64. + 8. } else { 0. };
        let left = (10.0_f64 + if additional { additional_offset } else { 0. })
            .clamp(0., (f64::from(width) - w).max(0.));
        shell =
            crate::project::dropdown(shell, choices, [width, height], [w, h], [left, bar.into()])?;
    }
    if model.dialog == "openFileMenu" {
        let width_panel = 200_f64.min(f64::from(width));
        let item_w = (width_panel - 8.).max(32.);
        let state = json!({
            "width": width_panel,
            "height": 68.,
            "itemWidth": item_w,
            "textWidth": (item_w - 20.).max(20.),
            "isFileMenu": true,
            "isEdgeMenu": false,
            "isGroupMenu": false,
            "isSettingsMenu": false,
            "openTitle": "Открыть файл",
            "saveTitle": "Сохранить файл",
            "openRuns": [{"text": "Открыть...", "color": "#e8e6e3"}],
            "saveRuns": [{"text": "Сохранить...", "color": "#e8e6e3"}],
        });
        let panel = crate::project::document(files, "NativeMenuChoices.ui", &state)?;
        shell = crate::project::dropdown(
            shell,
            panel,
            [width, height],
            [width_panel, 68.],
            [
                left_pad.min((f64::from(width) - width_panel).max(0.)),
                header.into(),
            ],
        )?;
    }
    if model.dialog == "openSettingsMenu" {
        let current_aa = model.state["antiAliasing"].as_str().unwrap_or("msaa4");
        let modes = [
            ("off", "Выкл (1×)"),
            ("msaa2", "MSAA 2×"),
            ("msaa4", "MSAA 4×"),
            ("fxaa", "FXAA"),
            ("msaa4_fxaa", "MSAA 4× + FXAA"),
        ];
        let items: Vec<_> = modes
            .iter()
            .map(|&(id, label)| {
                let active_row = current_aa == id;
                let text = if active_row {
                    format!("✓ {label}")
                } else {
                    format!("   {label}")
                };
                json!({
                    "id": id,
                    "key": format!("aa-choice-{id}"),
                    "active": active_row,
                    "runs": [{"text": text, "color": if active_row { "#f7efe6" } else { "#e8e6e3" }}],
                })
            })
            .collect();
        let width_panel = 216_f64.min(f64::from(width));
        let height_panel = 8. + 22. + 30. * items.len() as f64;
        let item_w = (width_panel - 8.).max(32.);
        let state = json!({
            "width": width_panel,
            "height": height_panel,
            "itemWidth": item_w,
            "textWidth": (item_w - 20.).max(20.),
            "isFileMenu": false,
            "isEdgeMenu": false,
            "isGroupMenu": false,
            "isSettingsMenu": true,
            "headerRuns": [{"text": "Сглаживание 3D", "color": "#9b968e"}],
            "items": items,
        });
        let panel = crate::project::document(files, "NativeMenuChoices.ui", &state)?;
        let left = (f64::from(width) - right_pad - width_panel).max(0.);
        shell = crate::project::dropdown(
            shell,
            panel,
            [width, height],
            [width_panel, height_panel],
            [left, header.into()],
        )?;
    }
    finish_scene(model, shell, triangles, width, height, bar)
}

fn finish_scene(
    model: &Model,
    mut doc: Document,
    triangles: usize,
    width: u32,
    height: u32,
    bar: u32,
) -> Result<WorkspaceScene, String> {
    let ws_h = height.saturating_sub(bar).max(1);
    let card_rect = Workspace::for_size(model, width, ws_h)?
        .floating_card_local_rect(model)
        .map(|[left, local_top, w, h]| [left, f64::from(bar) + local_top, w, h]);
    if matches!(
        model.dialog.as_str(),
        "curveMatch" | "surfaceMatch" | "surfacePreparation"
    ) {
        let rect = card_rect.unwrap_or([(f64::from(width) - 320.).max(0.), f64::from(bar) + 6., 320., 340.]);
        doc = crate::curve_match::panel(model, doc, [width, height], rect)?;
    } else if matches!(model.dialog.as_str(), "loft" | "sweep") {
        let rect = card_rect.unwrap_or([(f64::from(width) - 320.).max(0.), f64::from(bar) + 6., 320., 340.]);
        doc = crate::loft::panel(model, doc, [width, height], rect)?;
    } else if matches!(
        model.dialog.as_str(),
        "pushPull" | "shell" | "split" | "chamfer" | "edge-fillet"
    ) {
        let [left, top, panel_width, panel_height] = card_rect.unwrap_or([
            (f64::from(width) - 312.).max(0.),
            f64::from(bar) + 6.,
            312.,
            f64::from(planar_panel_height(model)),
        ]);
        static PLANAR_FILES: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        let files = PLANAR_FILES.get_or_init(|| {
            json!({
                "NativePlanarEdit.ui":include_str!("../../project/modeling/NativePlanarEdit.ui"),
                "LeftText.component.ui":include_str!("../../project/shared/LeftText.component.ui"),
                "SurfaceBox.component.ui":include_str!("../../project/shared/SurfaceBox.component.ui"),
                "CommandText.component.ui":include_str!("../../project/shared/CommandText.component.ui"),
                "SolidButton.component.ui":include_str!("../../project/shared/SolidButton.component.ui"),
                "Button.component.ui":forma::BUTTON_COMPONENT
            })
            .to_string()
        });
        let shell = model.dialog == "shell";
        let openings = model.state["shellOpenings"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| v.as_u64())
            .map(|n| (n + 1).to_string())
            .collect::<Vec<_>>()
            .join(", ");
        let language = &workbench::project()["planarEdits"][if model.dialog == "edge-fillet" {
            "fillet"
        } else if model.dialog == "chamfer" {
            "chamfer"
        } else if model.dialog == "split" {
            "split"
        } else if shell {
            "shell"
        } else {
            "push"
        }]["ru"];
        let exact_fillet = model.dialog == "edge-fillet" && model.selected_nurbs.is_some();
        let mode = model.state["filletMode"].as_str().unwrap_or("constant");
        let inner_w = (panel_width - 24.).max(80.);
        let half_w = ((inner_w - 4.) / 2.).max(32.);
        let col3_c = 54_f64.min(inner_w * 0.24);
        let col3_rem = (inner_w - col3_c - 8.).max(40.);
        let col3_a = (col3_rem * 0.5).floor();
        let col3_b = (col3_rem - col3_a).max(20.);
        let col2_a = (inner_w * 0.45).floor();
        let col2_b = (inner_w - col2_a - 4.).max(20.);
        let input_w = (inner_w * 0.42).clamp(72., 116.);
        let label_w = (inner_w - input_w - 8.).max(30.);
        let title_str = language["title"].as_str().unwrap_or("Операция");
        let brep_hint = matches!(model.dialog.as_str(), "chamfer" | "edge-fillet")
            && model.selected_nurbs.is_some()
            && (!exact_fillet || matches!(mode, "constant" | "variable" | "corner"));
        let mut hint_str = language[if brep_hint { "brepHint" } else { "hint" }]
            .as_str()
            .unwrap_or("")
            .to_owned();
        if exact_fillet {
            if model.preview_only_rim() {
                hint_str = match mode {
                    "rounded-rim-g2-preview" => {
                        "Выберите дугу существующего обода. Esc закрывает просмотр."
                    }
                    "open-rim-g2-preview" => {
                        "Выберите открытое ребро и задайте отступ. Esc закрывает просмотр."
                    }
                    _ => "Выберите внешнюю дугу кольца. Esc закрывает просмотр.",
                }
                .into();
            } else if mode == "open-rim-g2-body" {
                hint_str = "Выберите открытое ребро и задайте отступы A и B.".into();
            } else if mode == "rounded-rim-g2-body" {
                hint_str = "Выберите дугу существующего обода.".into();
            }
        }
        let hint_inner = if brep_hint { 76. } else { 36. };
        let dist_label = if exact_fillet && mode == "open-rim-g2-body" {
            "Отступ A, мм"
        } else if exact_fillet && mode == "open-rim-g2-preview" {
            "Отступ, мм"
        } else if exact_fillet && mode == "variable" {
            "Радиус A, мм"
        } else {
            language["label"].as_str().unwrap_or("Размер, мм")
        };
        let end_label = if mode == "open-rim-g2-body" {
            "Отступ B, мм"
        } else {
            "Радиус B, мм"
        };
        let err_str = model.state["faceDistanceError"].as_str().unwrap_or("");
        let seg_lbl = language["segments"].as_str().unwrap_or("Сегменты");
        let openings_str = format!(
            "{} {}",
            language["openings"].as_str().unwrap_or_default(),
            if openings.is_empty() { "—" } else { &openings }
        );
        let ready = model.face_preview.is_some() && !(exact_fillet && model.preview_only_rim());
        let mut state = json!({
            "width": panel_width,
            "panelHeight": panel_height,
            "innerWidth": inner_w,
            "halfWidth": half_w,
            "col3A": col3_a,
            "col3B": col3_b,
            "col3C": col3_c,
            "col2A": col2_a,
            "col2B": col2_b,
            "labelWidth": label_w,
            "inputWidth": input_w,
            "inputInnerWidth": (input_w - 12.).max(20.),
            "splitLabelWidth": (inner_w - (42. * 3. + 8.) - 8.).max(28.),
            "segLabelWidth": (inner_w - (28. + 36. + 28.) - 8.).max(36.),
            "titleRuns": [{"text": title_str, "color": "#ece9e4"}],
            "hintInnerHeight": hint_inner,
            "hintBoxHeight": hint_inner + 10.,
            "hintRuns": [{"text": hint_str, "color": "#8c877f"}],
            "hasError": !err_str.is_empty(),
            "errorRuns": [{"text": err_str, "color": "#ebb067"}],
            "exactFillet": exact_fillet,
            "hideRadius": model.radius_free_rim(),
            "secondRadius": matches!(mode, "variable" | "open-rim-g2-body"),
            "endLabelRuns": [{"text": end_label, "color": "#b7b5b1"}],
            "endRadius": model.state["filletEndRadius"].as_str().unwrap_or("3"),
            "mode": mode,
            "meshFillet": model.dialog == "edge-fillet" && model.selected_nurbs.is_none(),
            "minSegments": model.state["filletSegments"] == 2,
            "maxSegments": model.state["filletSegments"] == 32,
            "segRuns": [{"text": seg_lbl, "color": "#b7b5b1"}],
            "segments": model.state["filletSegments"].as_u64().unwrap_or(12).to_string(),
            "shell": shell,
            "split": model.dialog == "split",
            "axis": model.state["splitAxis"],
            "axisRuns": [{"text": "Плоскость", "color": "#b7b5b1"}],
            "openingsRuns": [{"text": openings_str, "color": "#9b968e"}],
            "labelRuns": [{"text": dist_label, "color": "#b7b5b1"}],
            "value": model.state["faceDistanceInput"],
        });
        if exact_fillet {
            if let Some(modes) = workbench::project()["filletModes"].as_array() {
                for (index, option) in modes.iter().enumerate() {
                    let ru = option["ru"]
                        .as_str()
                        .unwrap_or("")
                        .replace("→", "..");
                    state[format!("modeTitle{index}")] = json!(ru);
                }
            }
        }
        let mut panel = crate::project::document(files, "NativePlanarEdit.ui", &state)?;
        crate::project::mount(
            &mut panel,
            "buttons",
            crate::command_panel::native_actions(
                panel_width,
                12.,
                ready,
                "",
                "Применить · Enter",
                "Отмена",
            )?,
        )?;
        doc = crate::project::floating(
            doc,
            panel,
            [width, height],
            [panel_width, panel_height],
            [left, top],
        )?;
    } else if model.dialog == "subtract" {
        let groups: [Vec<usize>; 2] = serde_json::from_value(model.state["subtractGroups"].clone())
            .map_err(|e| e.to_string())?;
        let ready = groups.iter().all(|g| !g.is_empty());
        let [left, top, w, h] = card_rect.unwrap_or([
            (f64::from(width) - 312.).max(0.),
            f64::from(bar) + 6.,
            312.,
            250.,
        ]);
        static SUBTRACT_FILES: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        let files = SUBTRACT_FILES.get_or_init(|| {
            json!({
                "NativeSubtractPanel.ui":include_str!("../../project/modeling/NativeSubtractPanel.ui"),
                "LeftText.component.ui":include_str!("../../project/shared/LeftText.component.ui"),
                "SurfaceBox.component.ui":include_str!("../../project/shared/SurfaceBox.component.ui"),
                "SolidButton.component.ui":include_str!("../../project/shared/SolidButton.component.ui"),
                "Button.component.ui":forma::BUTTON_COMPONENT
            })
            .to_string()
        });
        let labels = &workbench::project()["subtract"]["ru"];
        let inner_w = (w - 24.).max(80.);
        let fields = ["a", "b"]
            .into_iter()
            .enumerate()
            .map(|(i, side)| {
                let active = model.state["subtractField"] == side;
                let caption = labels[side].as_str().unwrap_or_default();
                let empty = groups[i].is_empty();
                let names = if empty {
                    "Не выбрано — кликните по телу".into()
                } else {
                    groups[i]
                        .iter()
                        .map(|&v| model.subtract_operand_name(v))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                let id = if i == 0 { "booleanA" } else { "booleanB" };
                json!({
                    "side": side,
                    "id": id,
                    "key": id,
                    "active": active,
                    "captionRuns": [{"text": caption, "color": if active { "#f5cfa6" } else { "#c8c4bd" }}],
                    "namesRuns": [{"text": names, "color": if empty { "#7c776f" } else { "#ece9e4" }}],
                })
            })
            .collect::<Vec<_>>();
        let state = json!({
            "width": w,
            "panelHeight": h,
            "innerWidth": inner_w,
            "fieldTextWidth": (inner_w - 36.).max(30.),
            "titleRuns": [{"text": labels["title"], "color": "#ece9e4"}],
            "fields": fields,
            "hintRuns": [{"text": labels["hint"], "color": "#8c877f"}],
        });
        let mut panel = crate::project::document(files, "NativeSubtractPanel.ui", &state)?;
        crate::project::mount(
            &mut panel,
            "buttons",
            crate::command_panel::native_actions(
                w,
                12.,
                ready,
                "Заполните оба поля",
                "Готово · Enter",
                "Отмена",
            )?,
        )?;
        doc = crate::project::floating(doc, panel, [width, height], [w, h], [left, top])?;
    } else if model.dialog == "openCommandPalette" {
        doc = crate::palette::overlay(model, doc, width, height)?;
    } else if model.dialog == "openGeneratorDialog" {
        doc = crate::generator_dialog::overlay(model, doc, width, height)?;
    } else if model.dialog == "openExportDialog" {
        doc = crate::export_dialog::overlay(model, doc, width, height)?;
    }
    Ok(WorkspaceScene {
        ir: doc.render_scene_ir()?,
        triangles,
    })
}

pub fn snapshot(model: &Model, input: &Value) -> Result<Value, String> {
    snapshot_scene(render(model, Workspace::new(model, input)?)?)
}

pub fn window_snapshot(model: &Model, input: &Value) -> Result<Value, String> {
    let view = Workspace::new(model, input)?;
    #[cfg(feature = "native")]
    if let Some((pixels, triangles)) =
        crate::gpu_viewport::render_window_rgba(model, view.width, view.height)
    {
        return encode_png_snapshot(&pixels, view.width, view.height, triangles);
    }
    snapshot_scene(window_scene(model, [view.width, view.height])?)
}

fn encode_png_snapshot(
    pixels: &[u8],
    width: u32,
    height: u32,
    triangles: usize,
) -> Result<Value, String> {
    let mut data = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut data, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(pixels).map_err(|e| e.to_string())?;
    }
    Ok(
        json!({"mimeType":"image/png","data":STANDARD.encode(data),"triangles":triangles,"width":width,"height":height}),
    )
}

fn snapshot_scene(WorkspaceScene { ir, triangles }: WorkspaceScene) -> Result<Value, String> {
    let runtime = Runtime::from_scene_ir(&ir)?;
    let width = runtime.width() as u32;
    let height = runtime.height() as u32;
    let pixels = runtime.pixels(width, height, 1.);
    encode_png_snapshot(&pixels, width, height, triangles)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn pixels(image: &Value) -> Vec<u8> {
        let bytes = STANDARD.decode(image["data"].as_str().unwrap()).unwrap();
        let mut decoder = png::Decoder::new(Cursor::new(bytes)).read_info().unwrap();
        let mut rgba = vec![0; decoder.output_buffer_size()];
        decoder.next_frame(&mut rgba).unwrap();
        rgba
    }

    #[test]
    fn palette_nurbs_render_and_follow_selection_history() {
        let mut model = Model::new();
        model
            .dispatch("executeCommand", &[json!("add-curve")])
            .unwrap();
        assert_eq!(
            mesh_layer(&model, 400., 300.)
                .unwrap()
                .unwrap()
                .shapes
                .len(),
            48
        );
        model
            .dispatch("executeCommand", &[json!("add-surface")])
            .unwrap();
        assert_eq!(model.selected_nurbs, Some(1));
        let combined = mesh_layer(&model, 400., 300.)
            .unwrap()
            .unwrap()
            .shapes
            .len();
        let surface_triangles = 16 * 16 * 4;
        assert_eq!(combined, 48 + surface_triangles);
        model
            .dispatch("selectSceneObject", &[json!("nurbs-0")])
            .unwrap();
        model
            .dispatch("executeCommand", &[json!("delete")])
            .unwrap();
        assert_eq!(
            mesh_layer(&model, 400., 300.)
                .unwrap()
                .unwrap()
                .shapes
                .len(),
            surface_triangles
        );
        model.dispatch("undo", &[]).unwrap();
        assert_eq!(model.selected_nurbs, Some(0));
        model.dispatch("redo", &[]).unwrap();
        assert_eq!(model.groups.nurbs.len(), 1);
    }

    #[test]
    fn drawing_on_the_shared_canvas_edits_the_profile_used_for_extrusion() {
        let mut model = Model::new();
        model.dispatch("closeDock", &[]).unwrap();
        assert_eq!(model.state["sketchPaneOpen"], false);
        model.dispatch("toggleSketchPane", &[]).unwrap();
        let view = json!({"width":1280,"height":500});
        let before = pixels(&snapshot(&model, &view).unwrap());
        model
            .dispatch("beginSketch", &[json!("rectangle")])
            .unwrap();
        let workspace = Workspace::new(&model, &view).unwrap();
        let [w, h] = workspace.sketch_size();
        let cx = w / 2.;
        let cy = sketch_bar_height(workspace.height) + h / 2.;
        let scale = crate::sketch_canvas::scale(w, h);
        let gesture =
            json!({"width":1280,"height":500,"points":[[cx,cy],[cx+20.*scale,cy-10.*scale]]});
        model.dispatch("drawSketchOnCanvas", &[gesture]).unwrap();
        let points = &model.sketches()[0].points;
        assert!((points[2][0] - 20.).abs() < 1e-10 && (points[2][1] - 10.).abs() < 1e-10);
        let after = pixels(&snapshot(&model, &view).unwrap());
        let changed: Vec<_> = before
            .chunks_exact(4)
            .zip(after.chunks_exact(4))
            .enumerate()
            .filter_map(|(i, (a, b))| (a != b).then_some(i % 1280))
            .collect();
        assert!(changed.len() > 100);
        assert!(changed.iter().all(|&x| (x as f64) < workspace.sketch));
        model.dispatch("extrude", &[json!(5.)]).unwrap();
        assert_eq!(model.state["volumeValue"], "1000.00 мм³");
        model.dispatch("toggleSketchPane", &[]).unwrap();
        assert!(Workspace::new(&model, &view)
            .unwrap()
            .sketch_point([cx, cy])
            .is_err());
    }

    #[test]
    fn material_color_and_opacity_reach_rendered_faces() {
        let mut model = Model::new();
        model.dispatch("insertPrimitive", &[json!("cube")]).unwrap();
        model.dispatch("selectMesh", &[json!(0)]).unwrap();
        model
            .dispatch(
                "setBodyMaterial",
                &[json!({"name":"Glass","color":"#00ff00","opacity":0.5})],
            )
            .unwrap();
        model.dispatch("clearSelection", &[]).unwrap();
        let image = mesh_layer(&model, 640., 480.).unwrap().unwrap();
        assert!(!image.shapes.is_empty());
        assert!(image
            .shapes
            .iter()
            .all(|(_, color)| color.starts_with("#00")
                && color.ends_with("0080")
                && &color[3..5] != "00"));
    }

    #[test]
    fn orbit_changes_rendered_body_inside_the_workbench_viewport() {
        let mut model = Model::new();
        model.dispatch("closeDock", &[]).unwrap();
        let size = json!({"width":1280,"height":500});
        let empty = pixels(&snapshot(&model, &size).unwrap());
        model.dispatch("insertPrimitive", &[json!("cube")]).unwrap();
        let initial = snapshot(&model, &size).unwrap();
        assert_eq!(initial["triangles"], 12);
        let body = pixels(&initial);
        let painted: Vec<_> = empty
            .chunks_exact(4)
            .zip(body.chunks_exact(4))
            .enumerate()
            .filter_map(|(i, (a, b))| (a != b).then_some(i % 1280))
            .collect();
        assert!(painted.len() > 250);
        let layout=workbench::from_json(&json!({"width":1280,"height":500,"split":34,"dockOpen":false,"sketchPane":true,"commandActive":model.profile_command()})).unwrap();
        let left = layout["sketch"].as_f64().unwrap() as usize;
        let right = 1280 - layout["dock"].as_f64().unwrap() as usize;
        assert!(painted.iter().all(|x| *x >= left && *x < right));
        model.dispatch("orbitView", &[json!([55, 20])]).unwrap();
        assert_ne!(initial["data"], snapshot(&model, &size).unwrap()["data"]);
        model.dispatch("previousView", &[]).unwrap();
        assert_eq!(initial["data"], snapshot(&model, &size).unwrap()["data"]);
    }
}
