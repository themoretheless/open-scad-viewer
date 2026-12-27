use super::*;

pub(super) const POSITIONAL_AND_BOOLEAN_OPS: &[&str] = &[
    "surface_sweep",
    "surface_loft",
    "ruled_surface",
    "triangular_patch",
    "coons_patch",
    "curve_compose",
    "sdf_union",
    "sdf_intersection",
    "sdf_difference",
    "sdf_smooth_union",
    "mesh_union",
    "brep_ruled_trim",
    "brep_ruled_punch",
    "brep_ruled_between",
    "brep_ruled_between_above",
    "brep_ruled_between_below",
    "brep_ruled_solid",
    "brep_ruled_below",
    "brep_ruled_above",
    "brep_ruled_inside",
    "brep_ruled_outside",
    "brep_ruled_union",
    "brep_ruled_intersection",
    "brep_ruled_subtract",
    "brep_ruled_xor",
    "brep_require_clearance",
    "brep_measure_distance",
    "brep_assemble_solids",
    "brep_move_with_clearance",
    "brep_turn_with_clearance",
    "brep_union",
    "brep_subtract",
    "brep_intersection",
    "brep_xor",
    "mesh_intersection",
    "mesh_subtract",
    "union",
    "intersection",
    "subtract",
    "hull",
];

const CLEARANCE_OPS: &[&str] = &[
    "brep_require_clearance",
    "brep_measure_distance",
    "brep_assemble_solids",
    "brep_move_with_clearance",
    "brep_turn_with_clearance",
];

impl Compiler {
    fn clearance_operation(&mut self, name: &str, input: Option<String>, mut args: Vec<(Option<String>, V)>) -> R<V> {
        if matches!(name, "brep_measure_distance" | "brep_turn_with_clearance") {
            let keys: &[&str] = if name == "brep_measure_distance" {
                &["tolerance_mm", "max_cells"]
            } else {
                &["origin_mm", "axis", "angle_deg", "shift_mm", "minimum_mm", "max_work"]
            };
            let options = keys.iter().map(|&key| (key, take_optional(&mut args, key))).collect::<Vec<_>>();
            let inputs = self.collect_positional_geometry(input, args, "Provide the two placed solids")?;
            if inputs.len() != 2 {
                return Err(crate::error("The operation needs exactly two solids"));
            }
            let mut node = json!({"op":name,"inputs":inputs});
            for (key, value) in options {
                if let Some(value) = value {
                    node[key] = raw(value)?;
                }
            }
            return self.add(node);
        }
        let limit=take_optional(&mut args,"max_work");
        let minimum=take_optional(&mut args,"minimum_mm")
            .ok_or_else(||crate::error("Expected minimum_mm for the required clearance"))?;
        let inputs=self.collect_positional_geometry(input,args,"Provide the placed solid operands")?;
        if name=="brep_require_clearance" && inputs.len()!=2 {return Err(crate::error("A clearance check requires exactly two solids"));}
        if name=="brep_move_with_clearance" && inputs.len()!=3 {return Err(crate::error("Provide a moving solid, a fixed solid and a 3D path"));}
        if !(2..=32).contains(&inputs.len()) {return Err(crate::error("Provide 2..32 solid parts for the assembly"));}
        let mut node=json!({"op":name,"inputs":inputs,"minimum_mm":raw(minimum)?});
        if let Some(v)=limit {node["max_work"]=raw(v)?;}
        self.add(node)
    }

    pub(super) fn boolean_or_patch_operation(
        &mut self,
        name: &str,
        input: Option<String>,
        mut args: Vec<(Option<String>, V)>,
    ) -> R<V> {
        if CLEARANCE_OPS.contains(&name) {
            return self.clearance_operation(name, input, args);
        }
        if let Some(op) = name.strip_prefix("brep_ruled_") {
            if matches!(op, "trim" | "punch") {
                let budget = take_optional(&mut args, "max_work");
                let boundary = if let Some(center) = take_optional(&mut args, "center") {
                    let axes = ["axis_u", "axis_v"].map(|k| take_optional(&mut args, k));
                    let [Some(u), Some(v)] = axes else {
                        return Err(crate::error(
                            "An ellipse requires center, axis_u and axis_v in native UV",
                        ));
                    };
                    json!({"op":"brep_ruled_ellipse","center_uv":raw(center)?,"axis_u_uv":raw(u)?,"axis_v_uv":raw(v)?})
                } else {
                    let outer = take_optional(&mut args, "outer").ok_or_else(|| {
                        crate::error("Give outer or center, axis_u and axis_v in native UV")
                    })?;
                    let mut trim = json!({"op":"brep_ruled_trim","outer":raw(outer)?});
                    if let Some(v) = take_optional(&mut args, "holes") {
                        trim["holes"] = raw(v)?;
                    }
                    trim
                };
                let inputs = self.collect_positional_geometry(
                    input,
                    args,
                    "Give a solid, a reference surface, one UV boundary and optional max_work",
                )?;
                if inputs.len() != 2 {
                    return Err(crate::error("A trim needs a solid and a reference surface"));
                }
                let part = if op == "trim" { "keep" } else { "remove" };
                let mut node = boundary;
                node["inputs"] = json!(inputs);
                node["part"] = json!(part);
                if let Some(v) = budget {
                    node["max_work"] = raw(v)?;
                }
                return self.add(node);
            }
            if matches!(op, "between" | "between_above" | "between_below") {
                let budget = take_optional(&mut args, "max_work");
                let tolerance = take_optional(&mut args, "tolerance_mm");
                let inputs = self.collect_positional_geometry(
                    input,
                    args,
                    "Give two surfaces and optional tolerance_mm and max_work",
                )?;
                if inputs.len() != 2 {
                    return Err(crate::error("A material region needs two surfaces"));
                }
                let side = op.strip_prefix("between_").unwrap_or("both");
                let mut node = json!({"op":"brep_ruled_between","inputs":inputs,"side":side});
                if let Some(v) = budget {
                    node["max_work"] = raw(v)?;
                }
                if let Some(v) = tolerance {
                    node["tolerance_mm"] = raw(v)?;
                }
                return self.add(node);
            }
            if matches!(op, "below" | "above" | "inside" | "outside") {
                let budget = take_optional(&mut args, "max_work");
                let inputs = self.collect_positional_geometry(
                    input,
                    args,
                    "Give a solid followed by a cutting surface and optional max_work",
                )?;
                if inputs.len() != 2 {
                    return Err(crate::error(
                        "A freeform slice requires a solid and a cutter surface",
                    ));
                }
                let mut node = json!({"op":"brep_ruled_slice","inputs":inputs,"part":op});
                if let Some(v) = budget {
                    node["max_work"] = raw(v)?;
                }
                return self.add(node);
            }
            let budget = take_optional(&mut args, "max_cells");
            let tolerance = if op == "solid" {
                take_optional(&mut args, "tolerance_mm")
            } else {
                None
            };
            let inputs = self.collect_positional_geometry(
                input,
                args,
                "Give the ruled inputs positionally and the budget by name",
            )?;
            let mut node = if op == "solid" {
                if inputs.len() != 2 {
                    return Err(crate::error("A ruled solid requires two surfaces"));
                }
                json!({"op":"brep_ruled_solid","inputs":inputs})
            } else {
                if !(2..=16).contains(&inputs.len()) {
                    return Err(crate::error("Ruled Boolean requires 2..16 solids"));
                }
                let operation = match op {
                    "subtract" => "difference",
                    "intersection" | "union" | "xor" => op,
                    _ => return Err(crate::error("Unknown ruled Boolean")),
                };
                json!({"op":"brep_ruled_boolean","inputs":inputs,"operation":operation})
            };
            if let Some(v) = budget {
                node["max_cells"] = raw(v)?;
            }
            if let Some(v) = tolerance {
                node["tolerance_mm"] = raw(v)?;
            }
            return self.add(node);
        }
        let smooth = name == "sdf_smooth_union";
        let radius = if smooth {
            take_optional(&mut args, "radius")
        } else {
            None
        };
        let err_msg = if name.starts_with("sdf_") {
            "SDF operands are positional; smooth radius is named"
        } else {
            "Boolean arguments are positional"
        };
        let inputs = self.collect_positional_geometry(input, args, err_msg)?;
        if name.starts_with("sdf_") && (inputs.len() != 2 || smooth && radius.is_none()) {
            return Err(crate::error(
                "SDF operation requires two fields; smooth union also requires radius",
            ));
        }
        if name.starts_with("brep_") {
            if inputs.len() != 2 {
                return Err(crate::error("B-rep Boolean requires exactly two bodies"));
            }
            let op = match name {
                "brep_union" => "union",
                "brep_intersection" => "intersection",
                "brep_xor" => "xor",
                _ => "difference",
            };
            return self.add(json!({"op":"brep_boolean","inputs":inputs,"operation":op}));
        }
        if name.starts_with("mesh_") {
            if inputs.len() != 2 {
                return Err(crate::error(
                    "Mesh Boolean operation requires exactly two meshes",
                ));
            }
            let op = match name {
                "mesh_union" => "union",
                "mesh_intersection" => "intersection",
                _ => "difference",
            };
            return self.add(json!({"op":"mesh_boolean","inputs":inputs,"operation":op}));
        }
        if inputs.is_empty() && ["union", "intersection", "subtract", "hull"].contains(&name) {
            return Err(crate::error("Boolean operation needs geometry"));
        }
        let mut node = if name == "subtract" {
            json!({"op":"difference","base":&inputs[0],"subtract":&inputs[1..]})
        } else {
            json!({"op":name,"inputs":inputs})
        };
        if let Some(v) = radius {
            node["radius"] = raw(v)?;
        }
        self.add(node)
    }
}
