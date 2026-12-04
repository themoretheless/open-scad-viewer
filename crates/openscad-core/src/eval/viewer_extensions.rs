use super::*;

const VORONOI_PATTERNS: &[&str] = &[
    "trabecular",
    "voronoi",
    "web",
    "honeycomb",
    "isogrid",
    "triangles",
    "grid",
];

const GRADIENT_MODES: &[&str] = &["none", "vertical", "radial"];

const VORONOI_NAMED_ARGS: &[&str] = &[
    "min",
    "max",
    "pattern",
    "seed",
    "jitter",
    "overhang",
    "gradient",
    "gradient_mode",
    "radius",
    "slope",
    "frame",
    "max_sites",
    "seam_offset",
    "seam_dir",
    "perimeter",
    "open_left",
    "open_right",
    "open_bottom",
    "fold_span",
    "keep_out",
    "clip_out",
    "notches",
    "couple_walls",
];

impl<'a> Evaluator<'a> {
    pub(super) fn eval_viewer_bend(
        &self,
        node: &'a CallNode,
        ctx: Ctx<'a>,
    ) -> EvalResult<Vec<ShapeDescriptor>> {
        if self.is_stable() && !self.allow_viewer_extensions {
            return Err(self.error(
                node.p,
                "viewer_bend is a viewer mesh extension, not standard OpenSCAD",
            ));
        }
        let values = self.bind_stable_module(
            node,
            &ctx,
            &["radius", "center", "step", "reverse"],
            &[],
        )?;
        let num = |name: &str, fallback: f64, label: &str| -> EvalResult<f64> {
            match values.get(name) {
                None | Some(Value::Undef) => Ok(fallback),
                Some(v) => self.finite_number(v, node.p, label),
            }
        };
        let radius = num("radius", 0.0, "bend radius")?;
        let center = num("center", 0.0, "bend center")?;
        let step = num("step", 5.0, "bend mesh step")?;
        if radius <= 0.0 || step <= 0.0 {
            return Err(self.error(node.p, "Bend radius and mesh step must be positive"));
        }
        let reverse = matches!(values.get("reverse"), Some(Value::Bool(true)));
        let mut shapes = self.eval_nodes(&node.children, &ctx, true)?;
        for shape in &mut shapes {
            if shape.dimension != 3 {
                return Err(self.error(node.p, "viewer_bend requires a 3D solid"));
            }
            if self.record_geometry {
                let input = shape
                    .geometry
                    .ok_or_else(|| self.error(node.p, "Unsupported native geometry input"))?;
                shape.geometry = Some(self.store_geometry(
                    geometry_ops::solid_program::Node::Bend {
                        input,
                        radius,
                        center,
                        step,
                        reverse,
                    },
                    node.p,
                )?);
            }
        }
        Ok(shapes)
    }

    fn parse_voronoi_vec2(
        &self,
        value: &Value<'a>,
        p: usize,
        label: &str,
    ) -> EvalResult<[f64; 2]> {
        let vec = self.vector_value(value, p, label)?;
        if vec.len() < 2 {
            return Err(self.error(p, format!("{label} must have at least two coordinates")));
        }
        Ok([vec[0], vec[1]])
    }

    fn parse_voronoi_flag(
        &self,
        values: &HashMap<String, Value<'a>>,
        name: &str,
        p: usize,
    ) -> EvalResult<bool> {
        match values.get(name) {
            None | Some(Value::Undef) => Ok(false),
            Some(Value::Bool(flag)) => Ok(*flag),
            Some(v) => Ok(self.finite_number(v, p, &format!("viewer_voronoi {name}"))? > 0.0),
        }
    }

    fn parse_voronoi_rects(
        &self,
        values: &HashMap<String, Value<'a>>,
        name: &str,
        p: usize,
    ) -> EvalResult<Vec<[f64; 4]>> {
        let Some(raw) = values.get(name).filter(|v| !v.is_undef()) else {
            return Ok(Vec::new());
        };
        let Some(items) = raw.as_vector() else {
            return Err(self.error(p, format!("viewer_voronoi {name} must be a list of rectangles")));
        };
        let mut out = Vec::with_capacity(items.len());
        for rect in items.iter() {
            let v = self.vector_value(rect, p, &format!("viewer_voronoi {name} entry"))?;
            if v.len() < 4 {
                return Err(self.error(p, format!("Each {name} rectangle needs [x0, y0, x1, y1]")));
            }
            if (v[2] - v[0]).abs() > 1e-6 && (v[3] - v[1]).abs() > 1e-6 {
                out.push([v[0], v[1], v[2], v[3]]);
            }
        }
        Ok(out)
    }

    fn parse_voronoi_notches(
        &self,
        values: &HashMap<String, Value<'a>>,
        p: usize,
    ) -> EvalResult<Vec<[f64; 5]>> {
        let Some(raw) = values.get("notches").filter(|v| !v.is_undef()) else {
            return Ok(Vec::new());
        };
        let Some(items) = raw.as_vector() else {
            return Err(self.error(p, "viewer_voronoi notches must be a list of notches"));
        };
        let mut out = Vec::with_capacity(items.len());
        for entry in items.iter() {
            let v = self.vector_value(entry, p, "viewer_voronoi notches entry")?;
            if v.len() < 5 {
                return Err(self.error(
                    p,
                    "Each notches notch needs [uCenter, topY, nw, nd, pad]",
                ));
            }
            if v[2] > 1e-6 && v[3] > 1e-6 && v[4] >= 0.0 {
                out.push([v[0], v[1], v[2], v[3], v[4]]);
            }
        }
        Ok(out)
    }

    fn parse_voronoi_couple_walls(
        &self,
        values: &HashMap<String, Value<'a>>,
        p: usize,
    ) -> EvalResult<Option<Vec<f64>>> {
        let Some(raw) = values.get("couple_walls").filter(|v| !v.is_undef()) else {
            return Ok(None);
        };
        let Some(items) = raw.as_vector() else {
            return Err(self.error(p, "viewer_voronoi couple_walls must be a list"));
        };
        if items.is_empty() {
            return Ok(None);
        }
        let v = self.vector_value(raw, p, "viewer_voronoi couple_walls")?;
        if v.len() < 14 || v[0] <= 0.0 {
            return Ok(None);
        }
        Ok(Some(v))
    }

    pub(super) fn eval_viewer_voronoi(
        &self,
        node: &'a CallNode,
        ctx: Ctx<'a>,
    ) -> EvalResult<Vec<ShapeDescriptor>> {
        if self.is_stable() && !self.allow_viewer_extensions {
            return Err(self.error(
                node.p,
                "viewer_voronoi is a viewer mesh extension, not standard OpenSCAD",
            ));
        }
        let values = self.bind_stable_module(
            node,
            &ctx,
            &["size", "cell", "rib"],
            VORONOI_NAMED_ARGS,
        )?;
        self.warn_ignored_primitive_children(node);
        let min_pt = match values.get("min").filter(|v| !v.is_undef()) {
            Some(v) => self.parse_voronoi_vec2(v, node.p, "viewer_voronoi min")?,
            None => [0.0, 0.0],
        };
        let max_pt = if let Some(v) = values.get("max").filter(|v| !v.is_undef()) {
            self.parse_voronoi_vec2(v, node.p, "viewer_voronoi max")?
        } else if let Some(v) = values.get("size").filter(|v| !v.is_undef()) {
            let s = self.parse_voronoi_vec2(v, node.p, "viewer_voronoi size")?;
            [min_pt[0] + s[0], min_pt[1] + s[1]]
        } else {
            return Err(self.error(node.p, "viewer_voronoi requires size or min/max bounds"));
        };
        let num = |name: &str, fallback: f64| -> EvalResult<f64> {
            match values.get(name) {
                None | Some(Value::Undef) => Ok(fallback),
                Some(v) => self.finite_number(v, node.p, &format!("viewer_voronoi {name}")),
            }
        };
        let cell = num("cell", 16.0)?;
        let rib = num("rib", 2.4)?;
        let pattern = match values.get("pattern") {
            None | Some(Value::Undef) => "voronoi".to_string(),
            Some(Value::Str(s)) if VORONOI_PATTERNS.contains(&&**s) => s.to_string(),
            _ => {
                return Err(self.error(
                    node.p,
                    "viewer_voronoi pattern must be trabecular, voronoi, honeycomb, isogrid, triangles or grid",
                ));
            }
        };
        let seed = num("seed", 1.0)?;
        let jitter = num("jitter", 0.7)?;
        let overhang = num("overhang", 0.0)?;
        if overhang < 0.0 {
            return Err(self.error(node.p, "viewer_voronoi overhang must be non-negative"));
        }
        let gradient = num("gradient", 0.0)?;
        let gradient_mode = match values.get("gradient_mode") {
            None | Some(Value::Undef) => "none".to_string(),
            Some(Value::Str(s)) if GRADIENT_MODES.contains(&&**s) => s.to_string(),
            _ => {
                return Err(self.error(
                    node.p,
                    "viewer_voronoi gradient_mode must be none, vertical or radial",
                ));
            }
        };
        let radius = num("radius", 0.0)?;
        let slope = num("slope", 0.0)?;
        let frame = num("frame", 0.0)?;
        let max_sites = num("max_sites", 400.0)?.round().max(1.0) as usize;
        let seam_offset = num("seam_offset", 0.0)?;
        let seam_dir = if num("seam_dir", 1.0)? < 0.0 { -1.0 } else { 1.0 };
        let perimeter = num("perimeter", 0.0)?;
        let open_left = self.parse_voronoi_flag(&values, "open_left", node.p)?;
        let open_right = self.parse_voronoi_flag(&values, "open_right", node.p)?;
        let open_bottom = self.parse_voronoi_flag(&values, "open_bottom", node.p)?;
        let _ = num("fold_span", 0.0)?;
        let keep_out = self.parse_voronoi_rects(&values, "keep_out", node.p)?;
        let clip_out = self.parse_voronoi_rects(&values, "clip_out", node.p)?;
        let notches = self.parse_voronoi_notches(&values, node.p)?;
        let couple_walls = self.parse_voronoi_couple_walls(&values, node.p)?;

        if !self.record_geometry {
            return Ok(vec![descriptor("viewer_voronoi", 2)]);
        }
        let Some(cb) = self.external_voronoi else {
            return Err(self.error(
                node.p,
                "Unsupported geometry operation viewer_voronoi()",
            ));
        };
        let call = VoronoiCall {
            min: min_pt,
            max: max_pt,
            pattern,
            cell,
            rib,
            seed,
            jitter,
            overhang,
            gradient,
            gradient_mode,
            radius,
            slope,
            frame,
            max_sites,
            seam_offset,
            seam_dir,
            perimeter,
            open_left,
            open_right,
            open_bottom,
            keep_out,
            clip_out,
            notches,
            couple_walls,
        };
        let rings = cb(&call).map_err(|msg| self.error(node.p, msg))?;
        self.emit_profile(
            "viewer_voronoi",
            if rings.is_empty() {
                geometry_ops::profile_program::Node::Empty
            } else {
                geometry_ops::profile_program::Node::Rings(rings)
            },
            node.p,
        )
    }
}
