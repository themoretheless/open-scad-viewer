//! Faces and edges of a mesh for a report, with the lines to draw them.
use crate::*;
use mesh_topology::regions::{Bend, Edge, Face, Line, Shape, regions};

/// A report needs no more digits than a hundred thousandth of a millimetre.
fn short(value: f64) -> f64 {
    let short = (value * 1e5).round() / 1e5;
    if short == 0. { 0. } else { short }
}

fn point(p: [f64; 3]) -> [f64; 3] {
    p.map(short)
}

fn shape(shape: Shape) -> Value {
    match shape {
        Shape::Plane { normal } => json!({"kind": "plane", "normal": point(normal)}),
        Shape::Cylinder {
            origin,
            axis,
            radius,
            length,
            sweep_degrees,
            inner,
        } => json!({
            "kind": "cylinder", "origin": point(origin), "axis": point(axis),
            "radius_mm": short(radius), "length_mm": short(length),
            "sweep_degrees": short(sweep_degrees), "inner": inner,
        }),
        Shape::Cone {
            apex,
            axis,
            half_angle_degrees,
            radii,
            sweep_degrees,
            inner,
        } => json!({
            "kind": "cone", "apex": point(apex), "axis": point(axis),
            "half_angle_degrees": short(half_angle_degrees), "radii_mm": radii.map(short),
            "sweep_degrees": short(sweep_degrees), "inner": inner,
        }),
        Shape::Sphere {
            center,
            radius,
            inner,
        } => json!({
            "kind": "sphere", "center": point(center), "radius_mm": short(radius), "inner": inner,
        }),
        Shape::Curved => json!({"kind": "curved"}),
    }
}

fn line(line: Line) -> Value {
    match line {
        Line::Straight => json!({"kind": "straight"}),
        Line::Arc {
            center,
            axis,
            radius,
            sweep_degrees,
        } => json!({
            "kind": "arc", "center": point(center), "axis": point(axis),
            "radius_mm": short(radius), "sweep_degrees": short(sweep_degrees),
        }),
        Line::Curve => json!({"kind": "curve"}),
    }
}

fn face(face: &Face) -> Value {
    json!({
        "shape": shape(face.shape), "area_mm2": short(face.area), "center": point(face.center),
        "min": point(face.min), "max": point(face.max), "triangles": face.triangles,
    })
}

fn edge(edge: &Edge) -> Value {
    let bend = match edge.bend {
        Bend::Convex => "convex",
        Bend::Concave => "concave",
        Bend::Smooth => "smooth",
        Bend::Border => "border",
        Bend::Crossing => "crossing",
    };
    json!({
        "faces": edge.faces, "bend": bend, "angle_degrees": short(edge.angle_degrees),
        "length_mm": short(edge.length), "closed": edge.closed, "line": line(edge.line),
        "min": point(edge.min), "max": point(edge.max),
    })
}

/// The first `limit` faces and edges are described, all of them can be drawn.
pub(super) fn dispatch(v: &Value) -> Result<Value> {
    let mesh: Mesh = field(v, "mesh")?;
    let limit: usize = field(v, "limit")?;
    let found = regions(&mesh.view(), field(v, "creaseDegrees")?)?;
    let count: usize = found.edges.iter().map(|e| e.segments.len()).sum();
    let mut segments: Vec<f64> = Vec::with_capacity(6 * count);
    let mut edge_of = Vec::with_capacity(count);
    for (i, edge) in found.edges.iter().enumerate() {
        for [a, b] in &edge.segments {
            segments.extend(a.iter().chain(b));
            edge_of.push(i as u32);
        }
    }
    Ok(json!({
        "faceCount": found.faces.len(),
        "edgeCount": found.edges.len(),
        "faces": found.faces.iter().take(limit).map(face).collect::<Vec<_>>(),
        "edges": found.edges.iter().take(limit).map(edge).collect::<Vec<_>>(),
        "faceOf": found.face_of,
        "segments": segments,
        "edgeOf": edge_of,
    }))
}
