//! Transport and composition of mesh and BRep feature targets.
use super::{Result, Value, encode, field, input};
use geometry_ops::keypoints::{Geometry, Target};
use polygon_core::Mesh;
use value_codec::json;
pub fn geometry(v: Value) -> Result<Value> {
    let mesh: Mesh = field(&v, "mesh")?;
    mesh.validate()?;
    let brep = v
        .get("brep")
        .filter(|v| !v.is_null())
        .map(|_| field::<brep_core::Model>(&v, "brep"))
        .transpose()?;
    let geometry = if let Some(model) = brep {
        let mut out = brep_core::keypoints::geometry(&model)?;
        out.bounds_center(&mesh_topology::keypoints::points(mesh.view()));
        out
    } else {
        let topology =
            mesh_topology::planar::topology(mesh.view()).map_err(|e| input(e.message))?;
        mesh_topology::keypoints::geometry(mesh.view(), &topology).map_err(|e| input(e.message))?
    };
    let curves: Vec<_> = geometry
        .curves
        .iter()
        .map(|c| json!({"edge": c.index, "breaks": c.breaks}))
        .collect();
    let lines = encode(&geometry.lines)?;
    Ok(json!({"points": points(&geometry), "lines": lines, "curves": curves}))
}

pub(crate) fn points(geometry: &Geometry) -> Vec<Value> {
    let named = |target: &Target| json!({"point": target.point, "kind": target.kind.name()});
    geometry.points.iter().map(named).collect()
}
