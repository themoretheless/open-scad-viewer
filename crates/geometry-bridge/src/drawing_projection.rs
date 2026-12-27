//! Orthographic retained edges with bounded trimmed NURBS-surface occlusion
//! and an explicitly selected mesh hidden-line mode.
use crate::{Error, Result, field, input};
use nurbs_core::{curve::Curve, numerics::progress::Stage};
use polygon_core::Mesh;
use std::fmt::Write;
use value_codec::{Value, json};
/// What whoever watches a view being drawn is told.
const STAGE: &str = "drawing";
/// The bodies are fine, but there is too much to draw. The host may ask for something simpler.
fn resource(message: impl Into<String>) -> Error {
    Error::new("GEOMETRY_RESOURCE_LIMIT", message)
}
#[inline(always)]
fn project(p: &[f64], view: &str) -> [f64; 3] {
    match view {
        "top" => [p[0], -p[1], p[2]],
        "front" => [p[0], -p[2], -p[1]],
        _ => [p[1], -p[2], p[0]],
    }
}
fn curve_path(c: &Curve) -> Result<String> {
    let p = &c.control_points;
    let a = &p[0];
    let b = p.last().unwrap();
    let mut d = String::with_capacity(64);
    let _ = write!(d, "M{} {} ", a[0], a[1]);
    if c.degree == 1 {
        let _ = write!(d, "L{} {}", b[0], b[1]);
    } else if c.degree == 3 && c.weights.iter().all(|w| *w == c.weights[0]) {
        let _ = write!(
            d,
            "C{} {} {} {} {} {}",
            p[1][0], p[1][1], p[2][0], p[2][1], b[0], b[1]
        );
    } else if c.degree == 2 && p.len() == 3 {
        let w = c.weights[1] / (c.weights[0] * c.weights[2]).sqrt();
        if w == 1. {
            let _ = write!(d, "Q{} {} {} {}", p[1][0], p[1][1], b[0], b[1]);
        } else if w > 0. && w < 1. {
            let w2 = w * w;
            let one_minus_w2 = 1. - w2;
            let center = [
                ((a[0] + b[0]) * 0.5 - w2 * p[1][0]) / one_minus_w2,
                ((a[1] + b[1]) * 0.5 - w2 * p[1][1]) / one_minus_w2,
            ];
            let u = [w * (p[1][0] - center[0]), w * (p[1][1] - center[1])];
            let denom = 2. * one_minus_w2.sqrt();
            let v = [(b[0] - a[0]) / denom, (b[1] - a[1]) / denom];
            let m = [
                u[0] * u[0] + v[0] * v[0],
                u[0] * u[1] + v[0] * v[1],
                u[1] * u[1] + v[1] * v[1],
            ];
            let dm = m[0] - m[2];
            let radius = (dm * dm + 4. * m[1] * m[1]).sqrt();
            let rx = ((m[0] + m[2] + radius) * 0.5).sqrt();
            // det avoids subtracting nearly equal eigenvalues for edge-on ellipses.
            let det = u[0] * v[1] - u[1] * v[0];
            let ry = if rx > 0. { det.abs() / rx } else { 0. };
            if ry > 1e-10 * rx.max(1.) {
                let angle = 0.5 * (2. * m[1]).atan2(m[0] - m[2]);
                let _ = write!(
                    d,
                    "A{rx} {ry} {} 0 {} {} {}",
                    angle.to_degrees(),
                    if det > 0. { 1 } else { 0 },
                    b[0],
                    b[1]
                );
            } else {
                let axis = if u[0].abs() + v[0].abs() > u[1].abs() + v[1].abs() {
                    0
                } else {
                    1
                };
                let end = w.acos();
                let phase = v[axis].atan2(u[axis]);
                let mut angles = [-end, end, 0., 0., 0., 0., 0.];
                let mut len = 2usize;
                for k in -2..=2 {
                    let t = phase + f64::from(k) * std::f64::consts::PI;
                    if -end < t && t < end {
                        angles[len] = t;
                        len += 1;
                    }
                }
                angles[..len].sort_unstable_by(f64::total_cmp);
                for &t in &angles[1..len] {
                    let (sin_t, cos_t) = t.sin_cos();
                    let _ = write!(
                        d,
                        "L{} {} ",
                        center[0] + u[0] * cos_t + v[0] * sin_t,
                        center[1] + u[1] * cos_t + v[1] * sin_t
                    );
                }
            }
        } else {
            return Err(input("Projected conic is not an admitted ellipse"));
        }
    } else {
        return Err(input("Projected curve degree/weights are unsupported"));
    }
    Ok(d)
}
fn topology_signature(model: &brep_core::Model) -> String {
    format!(
        "{}:{:?}:{:?}",
        model.vertices.len(),
        model.edges.iter().map(|e| e.vertices).collect::<Vec<_>>(),
        model
            .loops
            .iter()
            .map(|l| l
                .coedges
                .iter()
                .map(|c| (c.edge, c.reversed))
                .collect::<Vec<_>>())
            .collect::<Vec<_>>()
    )
}
fn linked_dimensions(v: &Value, bodies: &[Value], view: &str) -> Result<Vec<Value>> {
    let Some(requests) = v.get("dimensions").and_then(Value::as_array) else {
        return Ok(Vec::new());
    };
    if requests.len() > 64 {
        return Err(input("Drawing exceeds 64 linked dimensions"));
    }
    let mut result = Vec::new();
    let mut prepared = std::collections::BTreeMap::new();
    for request in requests {
        let id: String = field(request, "bodyId")?;
        let indices: [usize; 2] = field(request, "vertices")?;
        let signature: String = field(request, "topologySignature")?;
        let axis: String = field(request, "axis")?;
        if !prepared.contains_key(&id) {
            let matches: Vec<_> = bodies
                .iter()
                .filter(|b| b["id"].as_str() == Some(&id))
                .collect();
            if matches.len() != 1 {
                return Err(input("Linked dimension body is missing or ambiguous"));
            }
            let model: brep_core::Model = field(matches[0], "brep")?;
            let index = brep_core::topology_reference::VertexReferenceIndex::new(&model)?;
            prepared.insert(id.clone(), (model, index));
        }
        let (model, index) = prepared.get(&id).unwrap();
        let mut indices = indices;
        let mut status = ["legacy-index"; 2];
        if request.get("vertexIds").is_some() {
            let ids: [String; 2] = field(request, "vertexIds")?;
            for endpoint in 0..2 {
                let target = brep_core::TopoId::parse(&ids[endpoint])
                    .map_err(|_| input("Invalid dimension vertex identity"))?;
                use brep_core::topology_reference::VertexResolution;
                match index.resolve(target, 100000)? {
                    VertexResolution::Persistent(i) => {
                        indices[endpoint] = i;
                        status[endpoint] = "persistent";
                    }
                    VertexResolution::Followed(i) => {
                        indices[endpoint] = i;
                        status[endpoint] = "followed";
                    }
                    VertexResolution::Missing => {
                        return Err(input(
                            "Linked dimension vertex was deleted or its history is unavailable; reattach that dimension",
                        ));
                    }
                    VertexResolution::Ambiguous(candidates) => {
                        return Err(input(format!(
                            "Linked dimension endpoint {} has {} surviving vertices after a split; choose a new attachment",
                            endpoint + 1,
                            candidates.len()
                        )));
                    }
                }
            }
        } else if topology_signature(model) != signature {
            return Err(input(
                "Linked dimension topology changed; reattach its vertices",
            ));
        }
        let a = model
            .vertices
            .get(indices[0])
            .ok_or_else(|| input("Missing dimension vertex"))?
            .point;
        let b = model
            .vertices
            .get(indices[1])
            .ok_or_else(|| input("Missing dimension vertex"))?
            .point;
        let p = project(&a, view);
        let q = project(&b, view);
        let value = match axis.as_str() {
            "horizontal" => (q[0] - p[0]).abs(),
            "vertical" => (q[1] - p[1]).abs(),
            _ => return Err(input("Dimension axis must be horizontal or vertical")),
        };
        if value <= 1e-7 {
            return Err(input("Linked dimension collapses in this projection"));
        }
        result.push(json!({"a":[p[0],p[1]],"b":[q[0],q[1]],"valueMm":value,"axis":axis,"bodyId":id,"vertices":indices,"vertexIds":[model.1.vertices[indices[0]],model.1.vertices[indices[1]]],"referenceStatus":status}));
    }
    Ok(result)
}

/// Frame generation uses native geometry and deterministic painter ordering;
/// browser timing/GPU capture never determines which timeline frames exist.
pub fn frame(v: &Value) -> Result<Value> {
    let bodies: Vec<Value> = field(v, "bodies")?;
    let yaw: f64 = field(v, "yaw")?;
    let pitch: f64 = field(v, "pitch")?;
    if !yaw.is_finite() || !pitch.is_finite() || bodies.len() > 200 {
        return Err(input("Invalid animation frame camera"));
    }
    let mut faces = Vec::new();
    let mut bounds = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for body in bodies {
        let mesh: Mesh = field(&body, "mesh")?;
        let color = body["material"]["color"].as_str().unwrap_or("#7094ba");
        if color.len() != 7
            || !color.starts_with('#')
            || !color[1..].bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err(input("Invalid animation frame color"));
        }
        for (p, _, depth) in polygon_core::mesh_editor::project_faces(&mesh, yaw, pitch, 0.)? {
            for q in p {
                for k in 0..2 {
                    bounds[k] = bounds[k].min(q[k]);
                    bounds[k + 2] = bounds[k + 2].max(q[k]);
                }
            }
            faces.push((p, depth, color.to_owned()));
            if faces.len() > 50000 {
                return Err(input("Animation frame exceeds 50000 mesh triangles"));
            }
        }
    }
    if faces.is_empty() {
        return Err(input("Animation frame has no geometry"));
    }
    faces.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut paths = String::new();
    for (p, _, color) in faces {
        let _ = writeln!(
            paths,
            "<path d=\"M{} {} L{} {} L{} {} Z\" fill=\"{color}\"/>",
            p[0][0], p[0][1], p[1][0], p[1][1], p[2][0], p[2][1]
        );
    }
    Ok(json!({"paths":paths,"bounds":bounds}))
}
#[cfg(test)]
#[path = "drawing_projection/tests/tests_integration.rs"]
mod tests;
#[cfg(test)]
#[path = "drawing_projection/tests/silhouettes.rs"]
mod silhouette_tests;

#[path = "drawing_projection/drawing_layout.rs"]
mod drawing_layout;
pub use drawing_layout::drawing;
#[path = "drawing_projection/cubics.rs"]
mod cubics;
#[path = "drawing_projection/faces.rs"]
mod faces;
#[path = "drawing_projection/grid.rs"]
mod grid;
#[path = "drawing_projection/meshes.rs"]
mod meshes;
#[path = "drawing_projection/thread_marks.rs"]
mod thread_marks;
#[path = "drawing_projection/seams.rs"]
mod seams;
#[path = "drawing_projection/segments.rs"]
mod segments;
#[path = "drawing_projection/silhouettes.rs"]
mod silhouettes;
