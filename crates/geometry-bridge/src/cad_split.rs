//! Atomic plane split for retained planar B-rep and polygon bodies.
use super::{Result, Value, brep, encode, field, input};
pub fn split(v: Value) -> Result<Value> {
    let body: Value = field(&v, "body")?;
    let normal: [f64; 3] = field(&v, "normal")?;
    let offset: f64 = field(&v, "offset")?;
    if !normal.iter().chain([&offset]).all(|x| x.is_finite()) {
        return Err(input("Invalid split plane."));
    }
    let magnitude = normal.iter().map(|x| x.abs()).fold(0., f64::max);
    if magnitude == 0. {
        return Err(input("Zero direction"));
    }
    let normal = normal.map(|x| x / magnitude);
    let length = normal[0].hypot(normal[1]).hypot(normal[2]);
    let normal = normal.map(|x| x / length);
    if body.get("brep").is_none() {
        return split_mesh(body, normal, offset);
    }
    let model: brep_core::Model = field(&body, "brep")?;
    // The editor offset is signed distance along a normalized direction.
    // The core equation API instead scales both normal and offset.
    let (parts, segments) = match brep_core::operations::split_planar(&model, normal, offset) {
        Ok([negative, positive]) => ([positive, negative], 1),
        // Only convex bodies with flat faces are cut by their planes alone.
        Err(_) => (split_by_block(&model, normal, offset)?, 4),
    };
    let mut result = Vec::with_capacity(2);
    for part in parts {
        let mesh = brep::nurbs(&part, segments)?.built.mesh;
        let mut next = body
            .as_object()
            .ok_or_else(|| input("Expected body record"))?
            .clone();
        next.insert("brep".into(), encode(part)?);
        next.insert("mesh".into(), encode(mesh)?);
        result.push(Value::Object(next));
    }
    encode(result)
}

type V3 = [f64; 3];

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Placement of a block that stands on the plane, over `origin`.
fn standing(n: V3, origin: V3) -> [[f64; 4]; 4] {
    let cross = |a: V3, b: V3| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let side = if n[0].abs() < 0.8 {
        [1., 0., 0.]
    } else {
        [0., 1., 0.]
    };
    let u = cross(n, side);
    let length = u[0].hypot(u[1]).hypot(u[2]);
    let u = u.map(|x| x / length);
    let w = cross(n, u);
    std::array::from_fn(|i| {
        if i == 3 {
            [0., 0., 0., 1.]
        } else {
            [u[i], w[i], n[i], origin[i]]
        }
    })
}

/// The parts of any solid above and below the plane.
fn split_by_block(model: &brep_core::Model, n: V3, offset: f64) -> Result<[brep_core::Model; 2]> {
    // Surfaces lie within their control points.
    let points = || {
        (model.faces.iter())
            .flat_map(|f| f.surface.control_points.iter().flatten())
            .filter_map(|p| p.first_chunk::<3>().copied())
    };
    let ends = |k: usize| {
        points().fold([f64::INFINITY, f64::NEG_INFINITY], |[a, b], p| {
            [a.min(p[k]), b.max(p[k])]
        })
    };
    let middle: V3 = std::array::from_fn(|k| ends(k).iter().sum::<f64>() / 2.);
    let away = offset - dot(n, middle);
    let origin: V3 = std::array::from_fn(|k| middle[k] + n[k] * away);
    let reach = points()
        .map(|p| {
            (p[0] - origin[0])
                .hypot(p[1] - origin[1])
                .hypot(p[2] - origin[2])
        })
        .fold(0., f64::max);
    let outside = || input("The plane must intersect the body.");
    // A plane that only touches the body leaves nothing on its other side.
    let near = (10. * model.tolerance_mm).max(1e-6);
    let sides = brep_core::extent::sides_of_plane(model, n, offset, near)?;
    if !reach.is_finite() || reach == 0. || sides != [true; 2] {
        return Err(outside());
    }
    // Wider than the body, so that only its foot meets it.
    let size = reach * 1.1 + 1.;
    let block = brep_core::cuboid([-size, -size, 0.], [size; 3])?;
    let block = brep_core::transform::affine(&block, standing(n, origin))?;
    // A plane that touches a hole from outside leaves a part that hangs together
    // along a line there.
    let part = |operation: &str| {
        crate::curved_boolean(model, &block, operation).map_err(|error| {
            if error.message.contains("hold together along a line") {
                input("The plane touches a hole or a hollow along a line; move it a little.")
            } else {
                error
            }
        })
    };
    let above = part("intersection")?;
    let below = part("difference")?;
    if above.bodies.is_empty() || below.bodies.is_empty() {
        return Err(outside());
    }
    Ok([above, below])
}

fn split_mesh(body: Value, n: [f64; 3], offset: f64) -> Result<Value> {
    use polygon_core::{
        Mesh,
        solid::{
            boolean::{Operation, Options, boolean},
            modeling::{Profile, extrude},
        },
    };
    let mesh: Mesh = field(&body, "mesh")?;
    mesh.validate()?;
    let origin = n.map(|x| x * offset);
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    let mut radius = 0_f64;
    for p in mesh.positions.as_chunks::<3>().0 {
        let projection = dot(n, [p[0], p[1], p[2]]);
        let distance = (p[0] - origin[0])
            .hypot(p[1] - origin[1])
            .hypot(p[2] - origin[2]);
        if !projection.is_finite() || !distance.is_finite() {
            return Err(input("Split geometry exceeds finite numeric range."));
        }
        min = min.min(projection);
        max = max.max(projection);
        radius = radius.max(distance);
    }
    if offset <= min + 1e-6 || offset >= max - 1e-6 {
        return Err(input("The plane must intersect the body."));
    }
    let size = radius * 2. + 1.;
    if !size.is_finite() {
        return Err(input("Split cutter exceeds finite numeric range."));
    }
    let cutter = extrude(
        &Profile {
            outer: vec![[-size, -size], [size, -size], [size, size], [-size, size]],
            holes: vec![],
        },
        [0., 0., size],
    )?
    .mesh
    .transform(standing(n, origin))?;
    let mut result = Vec::with_capacity(2);
    for operation in [Operation::Intersection, Operation::Difference] {
        let built = boolean(&mesh, &cutter, operation, &Options::default())?;
        if !built.report.closed || built.mesh.indices.is_empty() {
            return Err(input("Could not create two closed halves."));
        }
        let mut next = body
            .as_object()
            .ok_or_else(|| input("Expected body record"))?
            .clone();
        next.insert("mesh".into(), encode(built.mesh)?);
        result.push(Value::Object(next));
    }
    encode(result)
}
