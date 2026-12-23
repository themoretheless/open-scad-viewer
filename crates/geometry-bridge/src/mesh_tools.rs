//! One request for the mesh tools of `manifold-ops` and the full `manifold-core` repair.
//!
//! `{"op": "mesh_tool", "tool": <name>, "mesh": {positions, indices}, ...options}`. Options have the
//! names of the Rust fields in camelCase; an option that is left out keeps its Rust default.
use crate::{Error, Result, Value, encode, field, input, json};
use manifold_core::{HoleFillLimits, RepairBudget, RepairMode, RepairOptions, VertexAttributes};
use manifold_ops::{decimate, hull, inspect, offset, section, split, transform};
use polygon_core::Mesh;
use value_codec::Deserialize;

/// Most triangles one request may send; the response can hold four times as many.
const MAX_TRIANGLES: usize = 1_000_000;

fn optional<T: for<'a> Deserialize<'a>>(v: &Value, key: &str) -> Result<Option<T>> {
    v.get(key).filter(|x| !x.is_null()).map(|_| field(v, key)).transpose()
}

fn mesh(v: &Value, key: &str) -> Result<Mesh> {
    let mesh: Mesh = field(v, key)?;
    if mesh.indices.len() / 3 > MAX_TRIANGLES {
        return Err(Error::new("GEOMETRY_RESOURCE_LIMIT", format!("At most {MAX_TRIANGLES} triangles")));
    }
    manifold_core::validate_indexed_mesh(&mesh.positions, &mesh.indices).map_err(|e| input(e.to_string()))?;
    Ok(mesh)
}

fn buffers(positions: &[f64], indices: &[usize]) -> Value {
    json!({"positions": positions, "indices": indices})
}

pub(crate) fn dispatch(v: Value) -> Result<Value> {
    let tool: String = field(&v, "tool")?;
    if tool == "compare" {
        return compare(&mesh(&v, "a")?, &mesh(&v, "b")?);
    }
    if tool == "split" {
        return split_by_mesh(&mesh(&v, "a")?, &mesh(&v, "b")?);
    }
    let Mesh { positions: p, indices: t, .. } = mesh(&v, "mesh")?;
    match tool.as_str() {
        "quality" => quality(&p, &t),
        "sharpEdges" => {
            let edges = inspect::sharp_edges(&p, &t, field(&v, "minAngleRadians")?).map_err(refused)?;
            Ok(Value::Array(
                edges
                    .iter()
                    .map(|e| {
                        json!({"vertices": e.vertices, "triangles": e.triangles, "angleRadians": e.angle_radians, "convex": e.convex})
                    })
                    .collect(),
            ))
        }
        "flatRegions" => {
            let tolerance =
                inspect::FlatTolerance { angle_radians: field(&v, "angleRadians")?, distance: field(&v, "distance")? };
            let regions = inspect::flat_regions(&p, &t, tolerance).map_err(refused)?;
            Ok(Value::Array(
                regions
                    .iter()
                    .map(|r| json!({"triangles": r.triangles, "area": r.area, "origin": r.origin, "normal": r.normal}))
                    .collect(),
            ))
        }
        "orientedBox" => {
            let b = inspect::oriented_bounds(&p, &t).map_err(refused)?;
            Ok(json!({"center": b.center, "axes": b.axes, "size": b.size, "volume": b.volume}))
        }
        "hull" => {
            let out = hull::hull_points(&referenced(&p, &t), hull::HullOptions::default()).map_err(refused)?;
            Ok(buffers(&out.positions, &out.indices))
        }
        "decimate" => simplify_to(&v, &p, &t),
        "simplifyCoplanar" => {
            let (p, t) = section::simplify_coplanar(&p, &t).map_err(refused)?;
            Ok(buffers(&p, &t))
        }
        "section" => {
            let out = section::plane_section(&p, &t, field(&v, "origin")?, field(&v, "normal")?).map_err(refused)?;
            Ok(section_value(&out))
        }
        "cut" => {
            let cut = section::cut_by_plane(&p, &t, field(&v, "origin")?, field(&v, "normal")?).map_err(refused)?;
            Ok(json!({
                "positive": buffers(&cut.positive.0, &cut.positive.1),
                "negative": buffers(&cut.negative.0, &cut.negative.1),
                "section": section_value(&cut.section),
            }))
        }
        "projection" => {
            encode(section::project_to_plane(&p, &t, field(&v, "origin")?, field(&v, "normal")?).map_err(refused)?)
        }
        "offset" => Ok(buffers(&offset::offset(&p, &t, field(&v, "distance")?).map_err(refused)?, &t)),
        "shell" => {
            let (p, t) = offset::shell(&p, &t, field(&v, "thickness")?, field(&v, "inward")?).map_err(refused)?;
            Ok(buffers(&p, &t))
        }
        "transform" => {
            let out = transform::transform(&p, &t, field(&v, "matrix")?).map_err(refused)?;
            Ok(buffers(&out.positions, &out.indices))
        }
        "refine" => refine(&v, &p, &t),
        "repair" => repair(&v, &p, &t),
        _ => Err(input("Unknown mesh tool")),
    }
}

/// Only an exhausted budget is about resources; every other refusal is about the mesh or an option.
fn refused(error: impl std::error::Error + 'static) -> Error {
    let any: &(dyn std::error::Error + 'static) = &error;
    let budget = matches!(any.downcast_ref(), Some(hull::HullError::BudgetExceeded { .. }))
        || matches!(any.downcast_ref(), Some(offset::OffsetError::BudgetExceeded))
        || matches!(any.downcast_ref(), Some(inspect::InspectError::Hull(hull::HullError::BudgetExceeded { .. })));
    Error::new(if budget { "GEOMETRY_RESOURCE_LIMIT" } else { "GEOMETRY_INVALID_INPUT" }, error.to_string())
}

fn referenced(p: &[f64], t: &[usize]) -> Vec<f64> {
    manifold_core::remove_isolated_vertices(p, t).positions
}

fn quality(p: &[f64], t: &[usize]) -> Result<Value> {
    let q = inspect::triangle_quality(p, t).map_err(refused)?;
    Ok(json!({
        "triangleCount": q.triangle_count,
        "degenerateCount": q.degenerate_count,
        "minQuality": q.min_quality,
        "meanQuality": q.mean_quality,
        "worstTriangle": q.worst_triangle,
        "histogram": q.histogram,
        "minAngleRadians": q.min_angle_radians,
        "maxAngleRadians": q.max_angle_radians,
        "minEdge": q.min_edge,
        "maxEdge": q.max_edge,
    }))
}

fn compare(a: &Mesh, b: &Mesh) -> Result<Value> {
    let c = inspect::compare((&a.positions, &a.indices), (&b.positions, &b.indices)).map_err(refused)?;
    let d = c.distance;
    Ok(json!({
        "minDistance": d.min_mm,
        "maxDistance": d.max_mm,
        "meanDistance": d.mean_mm,
        "rmsDistance": d.rms_mm,
        "sampleCount": d.sample_count,
        "areaDelta": c.area_delta,
        "volumeDelta": c.volume_delta,
    }))
}

fn split_by_mesh(a: &Mesh, b: &Mesh) -> Result<Value> {
    use manifold_ops::{BooleanError, BooleanOptions};
    let out = split::split_manifold((&a.positions, &a.indices), (&b.positions, &b.indices), BooleanOptions::default())
        .map_err(|error| match error {
            BooleanError::Kernel(error) => error,
            other => input(other.to_string()),
        })?;
    Ok(json!({
        "outside": buffers(&out.outside.positions, &out.outside.indices),
        "inside": buffers(&out.inside.positions, &out.inside.indices),
        "volume": out.volume,
        "outsideVolume": out.outside.volume(),
        "insideVolume": out.inside.volume(),
        "volumeLoss": out.volume_loss(),
    }))
}

fn simplify_to(v: &Value, p: &[f64], t: &[usize]) -> Result<Value> {
    let defaults = decimate::DecimateOptions::default();
    let options = decimate::DecimateOptions {
        target_triangles: optional(v, "targetTriangles")?.unwrap_or(defaults.target_triangles),
        max_error: optional(v, "maxError")?.unwrap_or(defaults.max_error),
        measure_deviation: optional(v, "measureDeviation")?.unwrap_or(defaults.measure_deviation),
    };
    let out = decimate::decimate(p, t, options).map_err(refused)?;
    let r = out.report;
    Ok(json!({
        "positions": out.positions,
        "indices": out.indices,
        "collapses": r.collapses,
        "rejectedCollapses": r.rejected_collapses,
        "maxQuadricError": r.max_quadric_error,
        "targetReached": r.target_reached,
        "sampledMaxDeviation": r.sampled_max_deviation,
        "sampledRmsDeviation": r.sampled_rms_deviation,
    }))
}

fn section_value(out: &section::PlaneSection) -> Value {
    let (area, perimeter) = out.area_and_perimeter();
    let nesting = out.nesting();
    let contours: Vec<Value> = out
        .polylines
        .iter()
        .zip(&nesting)
        .map(|(points, node)| {
            json!({"points": points, "parent": node.parent, "depth": node.depth, "hole": node.is_hole()})
        })
        .collect();
    json!({"contours": contours, "area": area, "perimeter": perimeter})
}

fn refine(v: &Value, p: &[f64], t: &[usize]) -> Result<Value> {
    let levels: usize = field(v, "levels")?;
    if levels > 6 || (t.len() / 3) << (2 * levels) > 4 * MAX_TRIANGLES {
        return Err(Error::new("GEOMETRY_RESOURCE_LIMIT", "Too many triangles after refinement"));
    }
    let scheme: String = field(v, "scheme")?;
    let (positions, indices) = match scheme.as_str() {
        "midpoint" => transform::refine_midpoint(p, t, levels),
        "loop" => transform::refine_loop(p, t, levels),
        _ => return Err(input("Refinement scheme must be midpoint or loop")),
    }
    .map_err(refused)?;
    let attributes = match optional::<Vec<f64>>(v, "cornerAttributes")? {
        Some(values) => {
            let stride: usize = field(v, "stride")?;
            if stride.checked_mul(t.len()) != Some(values.len()) {
                return Err(input("Corner attributes must hold one record per triangle corner"));
            }
            Some(transform::refine_corner_attributes(&values, stride, levels).map_err(refused)?)
        }
        None => None,
    };
    Ok(json!({"positions": positions, "indices": indices, "cornerAttributes": attributes}))
}

fn repair_options(v: &Value) -> Result<RepairOptions> {
    let defaults = RepairOptions::default();
    Ok(RepairOptions {
        mode: if optional(v, "full")?.unwrap_or(false) { RepairMode::Full } else { RepairMode::Conservative },
        epsilon: optional(v, "epsilon")?.unwrap_or(defaults.epsilon),
        budget: RepairBudget {
            max_work: optional(v, "maxWork")?,
            max_split_vertices: optional(v, "maxSplitVertices")?,
            max_filled_triangles: optional(v, "maxFilledTriangles")?,
        },
        hole_limits: HoleFillLimits {
            max_loop_vertices: optional(v, "maxHoleVertices")?,
            max_area: optional(v, "maxHoleArea")?,
            max_plane_deviation: optional(v, "maxHolePlaneDeviation")?,
        },
        stitch_non_simple_loops: optional(v, "stitchNonSimpleLoops")?.unwrap_or(defaults.stitch_non_simple_loops),
        remove_duplicate_faces: optional(v, "removeDuplicateFaces")?.unwrap_or(defaults.remove_duplicate_faces),
        orient_outward: optional(v, "orientOutward")?.unwrap_or(defaults.orient_outward),
        max_iterations: optional::<usize>(v, "maxIterations")?.unwrap_or(defaults.max_iterations).min(16),
        remove_isolated_vertices: optional(v, "removeIsolated")?.unwrap_or(defaults.remove_isolated_vertices),
    })
}

fn repair(v: &Value, p: &[f64], t: &[usize]) -> Result<Value> {
    let options = repair_options(v)?;
    if !options.epsilon.is_finite() {
        return Err(input("Invalid weld epsilon"));
    }
    let (out, exhausted) = match manifold_core::repair_with_options(p, t, &options) {
        Ok(out) => (out, None),
        // The partial mesh is valid and the same on every run, so the caller may keep it.
        Err(e) => (*e.partial, Some(format!("{:?}", e.kind))),
    };
    let attributed = match optional::<Vec<f64>>(v, "attributes")? {
        Some(values) => {
            let fill: Vec<f64> = field(v, "attributeFill")?;
            let attributes = VertexAttributes {
                values: &values,
                fill: &fill,
                normal_at: optional(v, "normalAt")?,
                tolerance: optional(v, "attributeTolerance")?.unwrap_or(0.0),
            };
            let mesh = out.carry_attributes(t, attributes).map_err(refused)?;
            Some(json!({
                "positions": mesh.positions,
                "indices": mesh.indices,
                "attributes": mesh.attributes,
                "weldedVertices": mesh.welded_vertices,
            }))
        }
        None => None,
    };
    let face_ids = match optional::<Vec<u32>>(v, "faceIds")? {
        Some(ids) => Some(out.carry_face_ids(&ids, optional(v, "faceIdFill")?.unwrap_or(u32::MAX)).map_err(refused)?),
        None => None,
    };
    let r = &out.report;
    Ok(json!({
        "positions": out.positions,
        "indices": out.indices,
        "sourceTriangles": out.source_triangles,
        "vertexRemap": out.vertex_remap,
        "faceIds": face_ids,
        "attributed": attributed,
        "budgetExhausted": exhausted,
        "isManifold": out.is_manifold(),
        "weldedVertices": r.welded_vertices,
        "removedDegenerateTriangles": r.removed_degenerate_triangles,
        "removedDuplicateTriangles": r.removed_duplicate_triangles,
        "flippedTriangles": r.flipped_triangles,
        "invertedComponents": r.inverted_components,
        "splitVertices": r.split_vertices,
        "filledHoles": r.filled_holes,
        "filledTriangles": r.filled_triangles,
        "refusedHoles": r.refused_holes,
        "removedIsolatedVertices": r.removed_isolated_vertices,
        "iterations": r.iterations,
        "converged": r.converged,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube() -> Value {
        json!({
            "positions": [0., 0., 0., 2., 0., 0., 2., 2., 0., 0., 2., 0., 0., 0., 2., 2., 0., 2., 2., 2., 2., 0., 2., 2.],
            "indices": [0, 2, 1, 0, 3, 2, 4, 5, 6, 4, 6, 7, 0, 1, 5, 0, 5, 4, 2, 3, 7, 2, 7, 6, 1, 2, 6, 1, 6, 5, 3, 0, 4, 3, 4, 7],
        })
    }
    fn run(tool: &str, options: Value) -> Result<Value> {
        let mut request = json!({"op": "mesh_tool", "tool": tool, "mesh": cube()});
        let fields = request.as_object_mut().unwrap();
        for (key, value) in options.as_object().unwrap().iter() {
            fields.insert(key.clone(), value.clone());
        }
        crate::dispatch(request)
    }
    fn count(v: &Value) -> usize {
        v.as_array().unwrap().len()
    }
    fn near(v: &Value, expected: f64) {
        let v = v.as_f64().unwrap();
        assert!((v - expected).abs() < 1e-9, "{v} is not {expected}");
    }

    #[test]
    fn inspection_tools_describe_a_cube() {
        assert_eq!(run("quality", json!({})).unwrap()["triangleCount"].as_u64(), Some(12));
        assert_eq!(count(&run("sharpEdges", json!({"minAngleRadians": 0.5})).unwrap()), 12);
        assert_eq!(count(&run("flatRegions", json!({"angleRadians": 0.01, "distance": 0.01})).unwrap()), 6);
        near(&run("orientedBox", json!({})).unwrap()["volume"], 8.);
        let same = run("compare", json!({"a": cube(), "b": cube()})).unwrap();
        near(&same["maxDistance"], 0.);
        near(&same["volumeDelta"], 0.);
    }

    #[test]
    fn shape_tools_return_meshes() {
        let plane = json!({"origin": [1., 1., 1.], "normal": [0., 0., 1.]});
        assert_eq!(count(&run("hull", json!({})).unwrap()["indices"]), 36);
        assert_eq!(count(&run("simplifyCoplanar", json!({})).unwrap()["indices"]), 36);
        let section = run("section", plane.clone()).unwrap();
        near(&section["perimeter"], 8.);
        assert_eq!(section["contours"][0]["hole"].as_bool(), Some(false));
        assert!(count(&run("cut", plane.clone()).unwrap()["positive"]["indices"]) >= 36);
        assert_eq!(count(&run("projection", plane).unwrap()), 1);
        assert_eq!(count(&run("offset", json!({"distance": 0.1})).unwrap()["positions"]), 24);
        assert_eq!(count(&run("shell", json!({"thickness": 0.1, "inward": true})).unwrap()["indices"]), 72);
        let shift = json!([[1., 0., 0., 5.], [0., 1., 0., 0.], [0., 0., 1., 0.], [0., 0., 0., 1.]]);
        near(&run("transform", json!({"matrix": shift})).unwrap()["positions"][0], 5.);
        let fine = run("refine", json!({"scheme": "midpoint", "levels": 1, "stride": 1, "cornerAttributes": vec![1.; 36]}));
        let fine = fine.unwrap();
        assert_eq!((count(&fine["indices"]), count(&fine["cornerAttributes"])), (144, 144));
        let coarse = run("decimate", json!({"mesh": fine, "targetTriangles": 12, "maxError": 1e-9})).unwrap();
        assert!(count(&coarse["indices"]) < 144);
    }

    #[test]
    fn repair_returns_sources_attributes_and_the_reason_it_stopped() {
        let out = run("repair", json!({"attributes": vec![7.; 8], "attributeFill": [0.], "faceIds": vec![3; 12]})).unwrap();
        assert_eq!(out["isManifold"].as_bool(), Some(true));
        assert_eq!((count(&out["sourceTriangles"]), count(&out["faceIds"])), (12, 12));
        assert_eq!(count(&out["attributed"]["attributes"]), 8);
        assert!(out["budgetExhausted"].is_null());
        assert_eq!(run("repair", json!({"maxWork": 1})).unwrap()["budgetExhausted"].as_str(), Some("Work"));
    }

    #[test]
    fn bad_requests_are_refused() {
        for (tool, options) in [
            ("nothing", json!({})),
            ("sharpEdges", json!({"minAngleRadians": 9.})),
            ("refine", json!({"scheme": "round", "levels": 1})),
            ("refine", json!({"scheme": "loop", "levels": 1, "stride": 2, "cornerAttributes": vec![1.; 36]})),
            ("quality", json!({"mesh": {"positions": [0., 0., 0.], "indices": [0, 1, 2]}})),
            ("cut", json!({"origin": [0., 0., 9.], "normal": [0., 0., 1.]})),
            ("hull", json!({"mesh": {"positions": [0., 0., 0., 1., 0., 0., 0., 1., 0.], "indices": [0, 1, 2]}})),
            ("offset", json!({"distance": -5.})),
            ("section", json!({"origin": [0., 0., 0.], "normal": [0., 0., 0.]})),
        ] {
            let error = run(tool, options).unwrap_err();
            assert_eq!(error.code, "GEOMETRY_INVALID_INPUT", "{tool}");
            assert!(error.message.contains(' '), "{} is not a sentence", error.message);
        }
        assert_eq!(run("refine", json!({"scheme": "loop", "levels": 60})).unwrap_err().code, "GEOMETRY_RESOURCE_LIMIT");
    }
}
