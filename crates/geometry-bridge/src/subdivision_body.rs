//! A closed mesh as the control cage of a smooth body.
use crate::*;
use subdivision_core::Cage;

pub(crate) fn from_mesh(v: &Value) -> Result<Value> {
    let mesh = field(v, "mesh")?;
    // Only checked: parts that touch at a corner or an edge keep vertices of their own.
    reconstruction::valid_source(&mesh, 50_000)?;
    let points: Vec<[f64; 3]> = mesh.positions.as_chunks::<3>().0.to_vec();
    let triangles: Vec<[usize; 3]> = mesh.indices.as_chunks::<3>().0.to_vec();
    let found = Cage::from_triangles(&points, &triangles, field(v, "sharpDegrees")?)?;
    Ok(json!({
        "cage": encode(found.cage)?, "sharpEdges": found.steep, "keptGroups": found.kept_groups,
    }))
}
