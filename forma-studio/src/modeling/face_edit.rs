//! Apply the web Solid planar editor to the selected Forma document body.
#[cfg(feature = "web-window")]
use super::*;
use serde_json::{json, Value};

pub(crate) enum PlanarError {
    RetainedShell,
    Other(String),
}
impl From<PlanarError> for String {
    fn from(error: PlanarError) -> Self {
        match error {
            PlanarError::RetainedShell => "Mesh shell cannot be claimed as analytic-shell for B-rep bodies; refuse faceted fallback (openscad-viewer/brep-1 quarantine)".into(),
            PlanarError::Other(reason)=>reason,
        }
    }
}

pub(crate) fn edit_body(
    action: &str,
    body: Value,
    faces: &[usize],
    amount: f64,
) -> Result<Value, PlanarError> {
    if body.get("instance").is_some_and(|v| !v.is_null()) {
        return Err(PlanarError::Other(format!(
            "Edit the source or detach the instance: {}",
            body["name"].as_str().unwrap_or("")
        )));
    }
    if action == "shell" && body.get("brep").is_some() {
        return Err(PlanarError::RetainedShell);
    }
    crate::sweep_body::geometry(
        json!({"op":"cad_planar_edit","body":body,"action":action,"faces":faces,"amount":amount}),
    )
    .map_err(PlanarError::Other)
}

#[derive(Clone, Copy)]
pub(crate) enum EdgeFeature {
    Chamfer,
    Constant,
    Variable(f64),
    Corner,
    OpenRim(f64),
    RoundedRim,
    RoundedPreview,
}

pub(crate) fn edit_edge_body(
    body: Value,
    edges: &[usize],
    size: f64,
    feature: EdgeFeature,
    segments: usize,
) -> Result<Value, String> {
    if body.get("instance").is_some_and(|v| !v.is_null()) {
        return Err(format!(
            "Edit the source or detach the instance: {}",
            body["name"].as_str().unwrap_or_default()
        ));
    }
    let Some(brep) = body.get("brep").filter(|v| !v.is_null()) else {
        if matches!(
            feature,
            EdgeFeature::OpenRim(_) | EdgeFeature::RoundedRim | EdgeFeature::RoundedPreview
        ) {
            return Err("Select a B-rep rim edge.".into());
        }
        return crate::sweep_body::geometry(
            json!({"op":"cad_edge_edit","body":body,"kind":if matches!(feature,EdgeFeature::Chamfer) {"chamfer"} else {"fillet"},"edges":edges,"size":size,"segments":segments}),
        );
    };
    let registry = FILLET_CAPABILITIES.get_or_init(|| {
        serde_json::from_str(project_json!("modeling/fillet-capabilities.json")).unwrap()
    });
    let (cap, request) = match feature {
        EdgeFeature::OpenRim(_) | EdgeFeature::RoundedRim | EdgeFeature::RoundedPreview => {
            let &[edge] = edges else {
                return Err("Select one B-rep rim edge.".into());
            };
            let request = match feature {
                EdgeFeature::OpenRim(end) => {
                    json!({"op":"brep_nurbs_open_rim_g2_body","model":brep,"edge":edge,"setbacks":[size,end]})
                }
                EdgeFeature::RoundedRim => {
                    json!({"op":"brep_rounded_rim_g2_body","model":brep,"edge":edge})
                }
                _ => json!({"op":"brep_rounded_rim_g2_candidate","model":brep,"edge":edge}),
            };
            return replace_brep(body, crate::sweep_body::geometry(request)?);
        }
        EdgeFeature::Variable(end) => (
            &registry["variable"],
            json!({"op":"brep_nurbs_exact_variable_radius_fillet","model":brep,"edges":edges,"radii":[[size,end]]}),
        ),
        EdgeFeature::Corner => (
            &registry["corner"],
            json!({"op":"brep_nurbs_exact_valence3_corner_blend","model":brep,"edges":edges,"radius":size}),
        ),
        EdgeFeature::Constant => {
            let family = crate::sweep_body::geometry(
                json!({"op":"brep_nurbs_constant_fillet_family","model":brep,"edges":edges}),
            )?;
            let family = family.as_str().ok_or("Missing constant fillet family")?;
            let op = match family {
                "simple" => "brep_nurbs_exact_simple_prism_fillet",
                "annular" => "brep_nurbs_exact_annular_fillet",
                "layered" => "brep_nurbs_exact_layered_prism_fillet",
                _ => return Err("Unknown constant fillet family".into()),
            };
            (
                &registry[family],
                json!({"op":op,"model":brep,"edges":edges,"radius":size}),
            )
        }
        EdgeFeature::Chamfer => {
            let cap = CHAMFER_CAPABILITY.get_or_init(|| {
                serde_json::from_str(project_json!("modeling/chamfer-capability.json")).unwrap()
            });
            (
                cap,
                json!({"op":"brep_nurbs_exact_convex_chamfer","model":brep,"edges":edges,"distance":size}),
            )
        }
    };
    let mut general = json!({"op":"brep_nurbs_general_edge_finish","model":brep,"edges":edges,"kind":"fillet","size":size});
    match feature {
        EdgeFeature::Constant => {}
        EdgeFeature::Chamfer => general["kind"] = json!("chamfer"),
        // One radius stays with the constant rounds, and other bodies take one edge at a time.
        EdgeFeature::Variable(end) if edges.len() == 1 && end != size => {
            general["endSize"] = json!(end);
        }
        _ => return replace_brep(body, audited(cap, request)?),
    }
    // The constructors of single families come first: saved histories repeat their results.
    let model = audited(cap, request).or_else(|error| {
        // A stopped command does not start again in another way.
        if error.ends_with("was cancelled") {
            return Err(error);
        }
        audited(&registry["general"], general)
    })?;
    replace_brep(body, model)
}

/// The model of an edge feature that passed its audit.
fn audited(cap: &Value, request: Value) -> Result<Value, String> {
    if matches!(
        cap["maturity"].as_str(),
        Some("Unavailable" | "ResearchOnly")
    ) || cap["permitsTopologyChange"] != true
    {
        return Err("The edge feature capability does not permit topology change.".into());
    }
    let result = crate::sweep_body::geometry(request)?;
    if result["certificate"]["capability"] != cap["id"]
        || result["certificate"]["complete"] != true
        || result["audit"]["ok"] != true
        || result["namingComplete"] != true
    {
        return Err("The exact edge feature did not pass its geometry and identity audit.".into());
    }
    Ok(result["model"].clone())
}

pub(crate) fn open_rim_strip(
    body: &Value,
    edges: &[usize],
    setback: f64,
    id: &str,
) -> Result<Value, String> {
    let &[edge] = edges else {
        return Err("Select one open B-rep edge for the G2 preview.".into());
    };
    if id.is_empty() || body["brep"].is_null() || !body["instance"].is_null() {
        return Err("Select an editable B-rep edge for the G2 preview.".into());
    }
    let surface = crate::sweep_body::geometry(
        json!({"op":"brep_nurbs_open_rim_g2_strip","model":body["brep"],"edge":edge,"setback":setback}),
    )?;
    Ok(json!({"id":id,"name":"G2","surface":surface,"segmentsU":12,"segmentsV":32}))
}

pub(crate) fn partial_annular_preview(
    body: Value,
    edges: &[usize],
    radius: f64,
) -> Result<Value, String> {
    let &[edge] = edges else {
        return Err("Select one outer quarter-circle of an annular body.".into());
    };
    if body["brep"].is_null() {
        return Err("Select a B-rep body for a circular edge preview.".into());
    }
    let evidence = crate::sweep_body::geometry(
        json!({"op":"brep_nurbs_partial_annular_preview","model":body["brep"],"edge":edge,"radius":radius}),
    )?;
    if evidence["qualification"]["status"] != "preview-only"
        || evidence["qualification"]["commitAllowed"] != false
    {
        return Err(
            "The partial circular preview returned an unexpected qualification status.".into(),
        );
    }
    Ok(json!({"body":replace_brep(body,evidence["model"].clone())?,"evidence":evidence}))
}

fn replace_brep(mut body: Value, brep: Value) -> Result<Value, String> {
    body["mesh"] = crate::sweep_body::geometry(
        json!({"op":"brep_nurbs_tessellate","model":brep,"segments":12}),
    )?;
    body["brep"] = brep;
    Ok(body)
}
static FILLET_CAPABILITIES: std::sync::OnceLock<Value> = std::sync::OnceLock::new();
static CHAMFER_CAPABILITY: std::sync::OnceLock<Value> = std::sync::OnceLock::new();

pub(crate) fn split_body(body: Value, axis: &str, distance: f64) -> Result<[Value; 2], String> {
    if body.get("instance").is_some_and(|v| !v.is_null()) {
        return Err(format!(
            "Edit the source or detach the instance: {}",
            body["name"].as_str().unwrap_or_default()
        ));
    }
    let normal = match axis {
        "x" => [1, 0, 0],
        "y" => [0, 1, 0],
        "z" => [0, 0, 1],
        _ => return Err("Выберите ось разреза".into()),
    };
    let name = body["name"].as_str().unwrap_or("Тело").to_owned();
    let result = crate::sweep_body::geometry(
        json!({"op":"cad_split_body","body":body,"normal":normal,"offset":distance}),
    )?;
    let mut parts: [Value; 2] = serde_json::from_value(result).map_err(|e| e.to_string())?;
    for (part, suffix) in parts.iter_mut().zip([" · +", " · −"]) {
        let mut name = format!("{name}{suffix}");
        while name.encode_utf16().count() > 100 {
            name.pop();
        }
        part["name"] = json!(name);
    }
    Ok(parts)
}

#[cfg(feature = "web-window")]
fn mesh_from_body(body: &Value) -> Result<Mesh, String> {
    value_codec::from_str(&body["mesh"].to_string()).map_err(|e| e.to_string())
}

#[cfg(feature = "web-window")]
pub(super) fn mesh_call(body: &Value) -> Result<String, String> {
    let mesh = mesh_from_body(body)?;
    mesh.validate().map_err(|e| e.message)?;
    // OpenSCAD expects clockwise faces viewed from outside.
    let faces: Vec<_> = mesh
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[a, b, c]| [c, b, a])
        .collect();
    Ok(format!(
        "polyhedron(points={},faces={});",
        json!(mesh.positions.as_chunks::<3>().0),
        json!(faces)
    ))
}

#[cfg(feature = "web-window")]
impl Model {
    pub(super) fn set_shell_openings(&mut self, mut faces: Vec<usize>) -> Result<(), String> {
        let mesh = self
            .selected
            .and_then(|i| self.scene_meshes.get(i))
            .ok_or("Выберите тело")?;
        let topology = mesh_topology::planar::topology(mesh.view()).map_err(|e| e.message)?;
        faces.sort_unstable();
        faces.dedup();
        let mut triangles = Vec::new();
        for &i in &faces {
            let face = topology.faces.get(i).ok_or("Неизвестная грань")?;
            triangles.extend_from_slice(&face.triangles);
        }
        self.state["shellOpenings"] = json!(faces);
        self.state["shellTriangles"] = json!(triangles);
        self.refresh_face_preview();
        Ok(())
    }

    fn selected_solid(&self) -> Result<Value, String> {
        if self.dirty {
            return Err("Сначала соберите модель".into());
        }
        let (mesh, mut body) = if let Some(i) = self.selected_nurbs {
            let object = &self.groups.nurbs[i].1;
            let crate::nurbs::Display::Body(mesh) = &object.display else {
                return Err("Выберите грань твёрдого тела".into());
            };
            (mesh, object.definition.clone())
        } else {
            let i = self.selected.ok_or("Выберите тело")?;
            (&self.scene_meshes[i], json!({}))
        };
        body["mesh"] = json!({"positions":mesh.positions,"indices":mesh.indices});
        Ok(body)
    }

    fn planar_candidate(&self, shell: bool, distance: f64) -> Result<Value, String> {
        let face = self.state["selectedFace"]["index"]
            .as_u64()
            .ok_or("Выберите грань")?;
        let body = self.selected_solid()?;
        let faces = if shell && self.dialog == "shell" {
            serde_json::from_value(self.state["shellOpenings"].clone())
                .map_err(|e| e.to_string())?
        } else {
            vec![face as usize]
        };
        Ok(edit_body(
            if shell { "shell" } else { "push" },
            body,
            &faces,
            distance,
        )?)
    }

    pub(crate) fn rim_mode(&self) -> &str {
        if self.dialog == "edge-fillet" && self.selected_nurbs.is_some() {
            self.state["filletMode"].as_str().unwrap_or("constant")
        } else {
            ""
        }
    }
    pub(crate) fn radius_free_rim(&self) -> bool {
        matches!(
            self.rim_mode(),
            "rounded-rim-g2-body" | "rounded-rim-g2-preview"
        )
    }
    pub(crate) fn preview_only_rim(&self) -> bool {
        self.selected_nurbs.is_some()
            && matches!(
                self.state["filletMode"].as_str().unwrap_or_default(),
                "rounded-rim-g2-preview" | "open-rim-g2-preview" | "partial-preview"
            )
    }

    pub(super) fn refresh_face_preview(&mut self) {
        let amount = if self.radius_free_rim() {
            Ok(0.)
        } else {
            geometry_ops::cad_quantity::parse(
                self.state["faceDistanceInput"].as_str().unwrap_or_default(),
                "length",
            )
            .map_err(|_| "Введите расстояние".to_string())
        };
        let result = amount.and_then(|amount| self.preview_for_distance(amount));
        self.state["faceDistanceError"] = json!(result.as_ref().err());
        (self.face_preview, self.split_preview) = match result {
            Ok((first, second)) => (Some(first), second),
            Err(_) => (None, None),
        };
    }

    fn preview_for_distance(&self, amount: f64) -> Result<(Mesh, Option<Mesh>), String> {
        match self.rim_mode() {
            "partial-preview" => {
                let result = partial_annular_preview(
                    self.selected_solid()?,
                    &self.selected_edge_indices(),
                    amount,
                )?;
                return Ok((mesh_from_body(&result["body"])?, None));
            }
            "open-rim-g2-preview" => {
                let body = self.selected_solid()?;
                let strip =
                    open_rim_strip(&body, &self.selected_edge_indices(), amount, "preview")?;
                let mesh = crate::sweep_body::geometry(
                    json!({"op":"surface_tessellate","surface":strip["surface"],"options":{"segmentsU":12,"segmentsV":32}}),
                )?;
                return Ok((
                    mesh_from_body(&body)?,
                    Some(mesh_from_body(&json!({"mesh":mesh}))?),
                ));
            }
            _ => {}
        }
        if self.dialog == "split" {
            let [a, b] = self.split_candidate(amount)?;
            return Ok((mesh_from_body(&a)?, Some(mesh_from_body(&b)?)));
        }
        let body = if matches!(self.dialog.as_str(), "chamfer" | "edge-fillet") {
            self.edge_candidate(amount, self.dialog == "edge-fillet")?
        } else {
            self.planar_candidate(self.dialog == "shell", amount)?
        };
        Ok((mesh_from_body(&body)?, None))
    }

    fn edge_candidate(&self, size: f64, fillet: bool) -> Result<Value, String> {
        let edges: Vec<usize> = serde_json::from_value(self.state["selectedEdges"].clone())
            .map_err(|e| e.to_string())?;
        edit_edge_body(
            self.selected_solid()?,
            &edges,
            size,
            if !fillet {
                EdgeFeature::Chamfer
            } else {
                match self.state["filletMode"].as_str() {
                    Some("rounded-rim-g2-body") if self.selected_nurbs.is_some() => {
                        EdgeFeature::RoundedRim
                    }
                    Some("rounded-rim-g2-preview") if self.selected_nurbs.is_some() => {
                        EdgeFeature::RoundedPreview
                    }
                    Some(mode @ ("variable" | "open-rim-g2-body"))
                        if self.selected_nurbs.is_some() =>
                    {
                        let end = geometry_ops::cad_quantity::parse(
                            self.state["filletEndRadius"].as_str().unwrap_or("3"),
                            "length",
                        )
                        .map_err(|_| "Введите радиус B")?;
                        if mode == "variable" {
                            EdgeFeature::Variable(end)
                        } else {
                            EdgeFeature::OpenRim(end)
                        }
                    }
                    Some("corner") if self.selected_nurbs.is_some() => EdgeFeature::Corner,
                    _ => EdgeFeature::Constant,
                }
            },
            self.state["filletSegments"].as_u64().unwrap_or(12) as usize,
        )
    }

    pub(super) fn edit_selected_edges(&mut self, fillet: bool, size: f64) -> Result<(), String> {
        if fillet && self.preview_only_rim() {
            return Err("Этот режим доступен только для просмотра".into());
        }
        let candidate = self.edge_candidate(size, fillet)?;
        self.replace_planar_result(candidate, None)
    }

    fn split_candidate(&self, distance: f64) -> Result<[Value; 2], String> {
        split_body(
            self.selected_solid()?,
            self.state["splitAxis"].as_str().unwrap_or("z"),
            distance,
        )
    }

    pub(super) fn split_selected(&mut self, distance: f64) -> Result<(), String> {
        let [positive, negative] = self.split_candidate(distance)?;
        self.replace_planar_result(positive, Some(negative))
    }

    pub(super) fn edit_selected_faces(&mut self, shell: bool, distance: f64) -> Result<(), String> {
        let result = self.planar_candidate(shell, distance)?;
        self.replace_planar_result(result, None)
    }

    fn replace_planar_result(
        &mut self,
        result: Value,
        second: Option<Value>,
    ) -> Result<(), String> {
        if let Some(i) = self.selected_nurbs {
            let next = |body: &Value, other: bool| -> Result<_, String> {
                let mut definition = self.groups.nurbs[i].1.definition.clone();
                definition["brep"] = body["brep"].clone();
                if second.is_some() {
                    definition["name"] = body["name"].clone();
                }
                if other {
                    definition["id"] = json!(uuid::Uuid::new_v4().to_string());
                }
                crate::nurbs::Object::from_definition("brep", definition)
            };
            let updated = next(&result, false)?;
            let extra = second.as_ref().map(|b| next(b, true)).transpose()?;
            self.record(self.history_entry(Change::Groups));
            let groups = Arc::make_mut(&mut self.groups);
            groups.nurbs[i].1 = Arc::new(updated);
            if let Some(extra) = extra {
                groups.nurbs.push((groups.nurbs[i].0, Arc::new(extra)));
            }
            self.select_nurbs(i)?;
        } else {
            let i = self.selected.ok_or("Выберите тело")?;
            let span = self
                .body_sources
                .get(i)
                .ok_or("Нет вызова для выбранного тела")?
                .clone();
            let mut units: Vec<_> = self.source.encode_utf16().collect();
            units.splice(span, mesh_call(&result)?.encode_utf16());
            let mut next = String::from_utf16(&units).map_err(|e| e.to_string())?;
            let mut groups = self.groups.clone();
            if let Some(extra) = second {
                next.push('\n');
                next.push_str(&mesh_call(&extra)?);
                let groups = Arc::make_mut(&mut groups);
                groups.bodies.push(groups.bodies[i]);
                groups.materials.push(groups.materials[i].clone());
            }
            self.replace_and_build_count(next, Some(groups.bodies.len()))?;
            self.groups = groups;
            self.select(Some(i));
        }
        Ok(())
    }
}
