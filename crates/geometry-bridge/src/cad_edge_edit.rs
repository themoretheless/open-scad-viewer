//! Native retained-body edge editing. Fillets remain explicitly faceted.
use super::{brep, cad_face_selection, cad_mesh_topology, encode, field, input, Result, Value};
pub fn edit(v: Value) -> Result<Value> {
    let body: Value = field(&v, "body")?;
    if body.get("brep").is_none() {
        return super::cad_mesh_planes::edge(v);
    }
    let model: brep_core::Model = field(&body, "brep")?;
    let kind: String = field(&v, "kind")?;
    let size: f64 = field(&v, "size")?;
    let segments: usize = field(&v, "segments")?;
    let selected: Vec<usize> = field(&v, "edges")?;
    if selected.is_empty() {
        return Err(input("Select an edge."));
    }
    let topology = cad_mesh_topology::topology(value_codec::json!({"mesh":body["mesh"].clone()}))?;
    let displayed: Vec<Value> = field(&topology, "edges")?;
    let mut edges = Vec::new();
    for index in selected {
        let edge = displayed
            .get(index)
            .ok_or_else(|| input("Select an edge."))?;
        let a: usize = field(edge, "a")?;
        let b: usize = field(edge, "b")?;
        let id =
            cad_face_selection::edge(value_codec::json!({"body":body.clone(),"vertices":[a,b]}))?;
        let id: usize = value_codec::from_value(id).map_err(|e| input(e.to_string()))?;
        edges.push(id);
    }
    let next = match kind.as_str() {
        "chamfer" => brep_core::chamfer_edges(&model, &edges, size)?,
        "fillet" => brep_core::fillet_edges(&model, &edges, size, segments)?,
        _ => return Err(input("Invalid edge operation.")),
    };
    let mesh = brep::nurbs(&next, 1)?.built.mesh;
    let mut result = body
        .as_object()
        .ok_or_else(|| input("Expected body record"))?
        .clone();
    result.insert("brep".into(), encode(next)?);
    result.insert("mesh".into(), encode(mesh)?);
    Ok(Value::Object(result))
}

/// Exact trimmed roof panels, for preview. Applying a solid edit additionally
/// requires the sewn walls and floor in the document's body representation.
pub fn six_arm_panels(v: Value) -> Result<Value> {
    let model: brep_core::Model = field(&v, "model")?;
    let arms = v["arms"]
        .as_array()
        .filter(|a| a.len() == 6)
        .ok_or_else(|| input("Select six corner edges and supply their radii."))?;
    let mut selections = Vec::with_capacity(6);
    for arm in arms {
        let key: String = field(arm, "edgeId")?;
        let id = brep_core::TopoId::parse(&key).map_err(input)?;
        selections.push((id, field(arm, "radiusMm")?));
    }
    if v["sewnBody"].as_bool() == Some(true) {
        let body = brep_core::region_replacement::six_edge_selected_body(&model, &selections)?;
        let layout = brep_core::region_replacement::six_arm_seam_layout(&body)?;
        let seams: Vec<_> = layout.seams.iter().map(|(&edge, faces)| {
            value_codec::json!({"edgeId":body.1.edges[edge].to_string(),
                "faceIds":faces.map(|i|body.1.faces[i].to_string())})
        }).collect();
        let mesh = brep::nurbs(&body, 4)?.built.mesh;
        let mut lines = Vec::with_capacity(body.edges.len());
        for edge in &body.edges {
            let curve = &edge.curve;
            let start = curve.knots[curve.degree];
            let end = curve.knots[curve.control_points.len()];
            let mut line = Vec::with_capacity(17);
            for i in 0..=16 {
                line.push(curve.evaluate(start + (end-start)*f64::from(i)/16.)?.point);
            }
            lines.push(line);
        }
        return Ok(value_codec::json!({"schema":"six-arm-sewn-body/1","arms":arms,
            "model":body,"mesh":mesh,"lines":lines,"roofSeams":seams}));
    }
    let built =
        brep_core::region_replacement::six_edge_selected_radius_panels(&model, &selections)?;
    let panels: Vec<_> = built.panels.into_iter().map(|panel| {
        let heights: Vec<Vec<String>> = panel.heights_mm.iter()
            .map(|row|row.iter().map(ToString::to_string).collect()).collect();
        value_codec::json!({"polygon":panel.polygon,"bounds":panel.chart_bounds,"heightsMm":heights})
    }).collect();
    Ok(
        value_codec::json!({"schema":"six-arm-exact-panels/1","xyScaleMm":"17325/32768",
        "arms":arms,"panels":panels,"handles":built.handles,"midlineRadiusIntervalsMm":built.midline_radius_intervals_mm}),
    )
}

pub fn six_arm_seam_check(v: Value) -> Result<Value> {
    let model: brep_core::Model = field(&v, "model")?;
    let checks = brep_core::region_replacement::six_arm_chart::inspect_six_arm_seams(&model)
        .map_err(|e|input(e.to_string()))?;
    let rows:Vec<_>=checks.into_iter().map(|r|value_codec::json!({
        "edgeId":r.edge_id.to_string(), "positionPassed":r.position_passed,
        "normalPassed":r.normal_passed, "curvaturePassed":r.curvature_passed,
        "positionMm":r.position_mm, "normal":r.normal, "curvaturePerMm":r.curvature_per_mm
    })).collect();
    Ok(value_codec::json!({"seams":rows}))
}
