//! Turn the text values of one node field into plain numbers in kernel units.
use super::*;
use super::operations::OpTraits;

fn field(
    v: &J,
    dimension: [i8; 2],
    params: &BTreeMap<String, Numeric>,
    path: &str,
) -> Result<J> {
    if let Some(a) = v.as_array() {
        return a
            .iter()
            .enumerate()
            .map(|(i, v)| field(v, dimension, params, &format!("{path}/{i}")))
            .collect::<Result<Vec<_>>>()
            .map(J::Array);
    }
    Ok(json!(
        units::field(scalar(v, params, path, 0)?, dimension, path, false)
            .map_err(|error| text_error(path, &error.message))?
    ))
}
// In nested arrays the frontend keeps a quoted literal as {text}.
// Unwrap only an actual literal, never a general expression object.
fn unwrap_text(token:&mut J){
    if token.as_object().is_some_and(|v|v.len()==1)
        && let Some(text)=token.get("text").and_then(J::as_str) {
        *token=J::String(text.to_owned());
    }
}

/// Fields of the direct-editing operations, which share one set of names and units.
pub(super) fn lower_direct_field(
    key: &str,
    value: &mut J,
    params: &BTreeMap<String, Numeric>,
) -> Result<()> {
    let dimension=match key{
        "id"|"op"|"input"|"target_geometry"|"support_kind"|"delete_strategy"|"feature_kind"|
        "pattern"|"cut_axis"|"transpose_axes"|"require_exact_uv"|"simplify_planes"|"simplify_cylinders"|"simplify_cones"|
        "move_scope"|"offset_scope"|"remove_holes"|"remove_pockets"|"remove_fillets"|"dry_run"|"suppressed"=>return Ok(()),
        "angle_deg"=>ANGLE,
        "cell_mm"|"rib_mm"|"rim_mm"|"bottom_mm"|"top_mm"|"line_width_mm"|
        "vector_mm"|"origin_mm"|"dimensions_mm"|"radius_mm"|"distance_mm"|"tolerance_mm"=>LENGTH,
        "finishes"=>{
            for (k,row) in value.as_array_mut().ok_or_else(||text_error(key,"Expected edge finishes"))?
                .iter_mut().enumerate() {
                let row=row.as_array_mut().ok_or_else(||text_error(key,"Expected a finish row"))?;
                for token in row.iter_mut().take(3) { unwrap_text(token); }
                let start=match row.first().and_then(J::as_str) {
                    Some("round") if row.len()==3=>2,
                    Some("chamfer"|"g2"|"g3") if row.len()==5=>3,
                    _=>return Err(text_error(key,"Expected a round with a radius law or two setback laws with a support")),
                };
                for (i,x) in row.iter_mut().enumerate().skip(1) {
                    let path=format!("{key}/{k}/{i}");
                    if i>=start { *x=field(x,LENGTH,params,&path)?; }
                    else if !x.is_string(){ *x=field(x,SCALAR,params,&path)?; }
                }
            }
            return Ok(());
        }
        "vertices"|"members"=>{
            for item in value.as_array_mut().ok_or_else(||text_error(key,"Expected topology references"))? {
                unwrap_text(item);
                if !item.is_string(){ *item=field(item,SCALAR,params,key)?; }
            }
            return Ok(());
        }
        "face"|"edge"|"vertex" if value.is_string()=>return Ok(()),
        _=>SCALAR,
    };
    *value=field(value,dimension,params,key)?;
    Ok(())
}

/// Patch counts, where `auto` stays text; `true` when handled.
pub(super) fn lower_patch_count(
    key: &str,
    value: &mut J,
) -> Result<bool> {
    if key == "segments" {
        unwrap_text(value);
        if value.as_str() == Some("auto") {
            return Ok(true);
        }
        if value.is_string() {
            return Err(text_error(key,"Expected a count, [u,v] or auto for NURBS patches"));
        }
    }
    Ok(false)
}

pub(super) fn lower_field(
    key: &str,
    value: &mut J,
    op: &OpTraits,
    params: &BTreeMap<String, Numeric>,
) -> Result<()> {
    if lower_special_field(key, value, op, params)? || lower_nested_field(key, value, params)? {
        return Ok(());
    }
    if key == "expressions" {
        let groups=value.as_array().ok_or_else(||text_error(key,"Expected three formula token lists"))?;
        *value=J::Array(groups.iter().enumerate().map(|(axis,group)| {
            if let Some(text)=group.as_str().or_else(||group.get("text").and_then(J::as_str)){return Ok(J::String(text.to_owned()));}
            let tokens=group.as_array().ok_or_else(||text_error(key,"Expected formula text or a token list"))?;
            tokens.iter().enumerate().map(|(i,token)| {
                if let Some(text)=token.as_str().or_else(||token.get("text").and_then(J::as_str)) {Ok(J::String(text.to_owned()))}
                else {field(token,SCALAR,params,&format!("{key}/{axis}/{i}"))}
            }).collect::<Result<Vec<_>>>().map(J::Array)
        }).collect::<Result<Vec<_>>>()?);
    } else if key == "matrix" {
        let rows = value
            .as_array()
            .ok_or_else(|| text_error(key, "Expected a matrix"))?;
        let mut matrix = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            let row = row
                .as_array()
                .ok_or_else(|| text_error(key, "Expected a matrix"))?;
            matrix.push(J::Array(
                row.iter()
                    .enumerate()
                    .map(|(j, v)| {
                        field(
                            v,
                            if i < 3 && j == 3 { LENGTH } else { SCALAR },
                            params,
                            &format!("{key}/{i}/{j}"),
                        )
                    })
                    .collect::<Result<_>>()?,
            ))
        }
        *value = J::Array(matrix)
    } else if op.progressive_sweep && ["axis_scale","center_law","frame_axis","frame_normal"].contains(&key) {
        let law=value.as_object_mut().ok_or_else(||text_error(key,"Sweep vector law must be an object"))?;
        for (component,entry) in law {
            *entry=field(entry,if key=="center_law" && component=="values" {LENGTH} else {SCALAR},params,&format!("{key}/{component}"))?;
        }
    } else if key == "twist" && op.progressive_sweep {
        let law=value.as_object_mut().ok_or_else(||text_error(key,"Sweep twist must be an object"))?;
        for (component,entry) in law {
            *entry=field(entry,if component=="values" {ANGLE} else {SCALAR},params,&format!("twist/{component}"))?;
        }
    } else if key == "scale" && op.scaled_sweep {
        let law=value.as_object_mut().ok_or_else(||text_error(key,"Sweep scale must be an object"))?;
        for (component,entry) in law {
            *entry=field(entry,SCALAR,params,&format!("scale/{component}"))?;
        }
    } else {
        *value = field(value, op.dimension(key), params, key)?;
    }
    Ok(())
}

/// Fields whose meaning the operation overrides, and names that stay text; `true` when handled.
fn lower_special_field(
    key: &str,
    value: &mut J,
    op: &OpTraits,
    params: &BTreeMap<String, Numeric>,
) -> Result<bool> {
    if op.edge_sampling && key == "edge_tolerance_mm" {
        *value = field(value, LENGTH, params, key)?;
        return Ok(true);
    }
    if op.retained_solid {
        match key {
            "outer" | "holes" | "center_uv" | "axis_u_uv" | "axis_v_uv" => {
                *value = field(value, SCALAR, params, key)?;
                return Ok(true);
            }
            "shell_direction" | "bottom_end" | "top_end" | "trim_to_walls" | "part" | "side" => return Ok(true),
            "minimum_mm" | "apex" | "rim" | "base_z_mm" | "radii_mm" | "transition_mm" | "crown_radius_mm" |
            "bore_radius_mm" | "bottom_sizes_mm" | "top_sizes_mm" | "channel_mm" | "cut_height_mm" | "floor_mm" | "thickness_mm" | "normal_tolerance_mm" | "analytic_tolerance_mm" | "tolerance_mm" => {
                *value = field(value, LENGTH, params, key)?;
                return Ok(true);
            }
            _ => {}
        }
    }
    if op.exact_primitive && key == "axes" && op.exact_frustum {
        for (i, axis) in value.as_array_mut().ok_or_else(|| text_error(key,"Expected three axes"))?.iter_mut().enumerate() {
            *axis = field(axis, if i == 2 { LENGTH } else { SCALAR }, params, key)?;
        }
        return Ok(true);
    }
    if op.needs_direction && matches!(key, "direction" | "target_direction") {
        let axis = value.as_str().or_else(|| value.get("text").and_then(J::as_str));
        if !matches!(axis, Some("u" | "v")) {
            return Err(text_error(key, "Expected parameter direction u or v"));
        }
        *value = json!(axis);
        return Ok(true);
    }
    if ["reverse", "reverse_u", "reverse_target_u", "reverse_v"].contains(&key) {
        return Ok(true);
    }
    if ["insert_knots", "insert_knots_u", "insert_knots_v"].contains(&key) {
        for knot in value.as_array_mut().ok_or_else(|| text_error(key, "Expected knot list"))? {
            let entry = knot.as_object_mut().ok_or_else(|| text_error(key, "Expected knot record"))?;
            for field_name in ["value", "count"] {
                let item = entry.get_mut(field_name).ok_or_else(|| text_error(key, "Expected knot value and count"))?;
                *item = field(item, SCALAR, params, key)?;
            }
        }
        return Ok(true);
    }
    if matches!(key, "blade_stations" | "wing_stations") {
        let dimensions = if key == "blade_stations" {
            &[LENGTH,LENGTH,LENGTH,LENGTH,LENGTH,ANGLE][..]
        } else {
            &[LENGTH,ANGLE,ANGLE,ANGLE,SCALAR][..]
        };
        for station in value.as_array_mut().ok_or_else(|| text_error(key, "Expected a list of stations"))? {
            let row = station.as_array_mut().filter(|row| row.len() == dimensions.len())
                .ok_or_else(|| text_error(key, "Station has the wrong number of entries"))?;
            for (item, dimension) in row.iter_mut().zip(dimensions) {
                *item = field(item, *dimension, params, key)?;
            }
        }
        return Ok(true);
    }
    if matches!(key, "wing_tip" | "wrapped_axes") { return Ok(true); }
    if op.fillet_surface && key == "radius_stations" {
        for entry in value.as_array_mut().ok_or_else(|| text_error(key, "Expected radius station list"))? {
            let pair = entry.as_array_mut().filter(|items| items.len() == 2)
                .ok_or_else(|| text_error(key, "A radius station requires parameter and radius"))?;
            pair[0] = field(&pair[0], SCALAR, params, key)?;
            pair[1] = field(&pair[1], LENGTH, params, key)?;
        }
        return Ok(true);
    }
    if op.loft_refs && ["sections","guides","start_reference","end_reference","start","end","sides","start_boundary","end_boundary","start_reverse","end_reverse","cap_surfaces","cap_trims"].contains(&key){return Ok(true);}
    if matches!(key,"step_text"|"iges_text"|"product_name"|"material_name"|"layer_name") && value.is_string() { return Ok(true); }
    if ["id", "op", "clocks", "isolate", "primitive_kind", "boolean_mode", "orientation", "spacing", "continuity_class", "source_edge", "target_edge", "source_end", "target_end", "query_side", "u_side", "v_side", "target_geometry", "width_law", "radius_law", "orientation_guide", "input", "inputs", "u_curves", "v_curves", "guides", "operation", "loops", "group_names", "product_path","style_names","part_names", "laws", "clockwise", "even_odd", "left_handed", "verified_profile", "return_field", "inspect_spans", "herringbone", "internal", "positive_side", "use_pcurve", "edge_id", "exact_parameter", "range_start", "range_end", "principal_axes", "static_unbalance", "couple_unbalance", "radius_of_gyration", "lower", "closed", "periodic", "periodic_u", "periodic_v", "construction", "cap_correction_authored_frame"].contains(&key) {
        return Ok(true);
    }
    Ok(false)
}

/// Nested coordinates, maps, limits and edge queries; `true` when handled.
fn lower_nested_field(
    key: &str,
    value: &mut J,
    params: &BTreeMap<String, Numeric>,
) -> Result<bool> {
    if matches!(key, "query_point_mm" | "other_sweep_mm" | "cut_normal" | "cut_offset" | "samples_mm" | "sweep_mm" | "query_path_mm" | "other_holes_mm" | "holes_mm" | "other_path_mm" | "deviation_mm" | "query_radius_mm") {
        fn coordinates(value: &J, params: &BTreeMap<String, Numeric>, path: &str) -> Result<J> {
            if value.as_str().is_some() { return Ok(value.clone()); }
            if let Some(items) = value.as_array() {
                return items.iter().enumerate().map(|(i,item)|coordinates(item,params,&format!("{path}/{i}")))
                    .collect::<Result<Vec<_>>>().map(J::Array);
            }
            field(value,LENGTH,params,path)
        }
        *value = coordinates(value,params,key)?;
        return Ok(true);
    }
    if key=="section_mappings" {
        fn maps(value:&J,params:&BTreeMap<String,Numeric>,path:&str)->Result<J> {
            if value.is_null() {return Ok(J::Null);}
            if let Some(items)=value.as_array() {return Ok(J::Array(items.iter().enumerate().map(|(i,v)|maps(v,params,&format!("{path}/{i}"))).collect::<Result<_>>()?));}
            if let Some(object)=value.as_object()
                && (object.contains_key("pieces") || object.contains_key("composition") || object.contains_key("controlValues")) {
                    return Ok(J::Object(object.iter().map(|(k,v)|Ok((k.clone(),maps(v,params,&format!("{path}/{k}"))?))).collect::<Result<_>>()?));
                }
            field(value,SCALAR,params,path)
        }
        *value=maps(value,params,key)?;
        return Ok(true);
    }
    if key=="embedding_limits" {
        for (name,limit) in value.as_object_mut().ok_or_else(||text_error(key,"Expected embedding limits"))? {
            *limit=field(limit,SCALAR,params,&format!("{key}/{name}"))?;
        }
        return Ok(true);
    }
    if key == "edges" && value.is_object() {
        // B-rep edge query: names and enum text stay; lengths are mm, the rest scalar.
        fn query(value: &J, params: &BTreeMap<String, Numeric>, path: &str) -> Result<J> {
            let object = value
                .as_object()
                .ok_or_else(|| text_error(path, "Expected an edge or face query"))?;
            let mut out = value_codec::Map::new();
            for (name, v) in object {
                let at = format!("{path}/{name}");
                let lowered = match name.as_str() {
                    "face" => query(v, params, &at)?,
                    "convexity" | "type" => v
                        .as_str()
                        .or_else(|| v.get("text").and_then(J::as_str))
                        .map(|t| J::String(t.to_owned()))
                        .ok_or_else(|| text_error(&at, "Expected text"))?,
                    "min_length" | "max_length" => field(v, LENGTH, params, &at)?,
                    _ => field(v, SCALAR, params, &at)?,
                };
                out.insert(name.clone(), lowered);
            }
            Ok(J::Object(out))
        }
        *value = query(value, params, key)?;
        return Ok(true);
    }
    Ok(false)
}
