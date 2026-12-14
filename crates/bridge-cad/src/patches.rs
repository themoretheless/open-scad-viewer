//! Weld positions for mesh topology but retain each original chart UV
//! index per corner on request. Face IDs need not be unique across patches.
use bridge_codec::{Result, Value, encode, field, input, json};
use math_core::{norm, sub};
use nurbs_core::surface::Surface;
use polygon_core::{BuiltMesh, Mesh};
mod adapter;
mod orientation;
mod resolution;
use resolution::Resolution;
mod weld;
pub use adapter::{NurbsSurfaceAdapter, tessellate_nurbs};
pub use weld::weld;

pub(super) fn request(v: &Value) -> Result<Value> {
    super::spline_keys::only(v, &["op", "patches", "segments", "charts"])?;
    let set = &v["patches"];
    let include = if v.get("charts").is_some() {
        field::<bool>(v, "charts")?
    } else {
        false
    };
    let patches: Vec<Surface> = field(set, "patches")?;
    let ids: Vec<usize> = field(set, "faceIds")?;
    let mut charts = Vec::new();
    let (built, face_ids) = sample(
        &patches,
        &ids,
        Resolution::decode(v)?,
        include.then_some(&mut charts),
    )?;
    let mut out = encode(built)?;
    let fields = out
        .as_object_mut()
        .ok_or_else(|| input("Invalid patch mesh"))?;
    fields.insert("faceIds".into(), encode(face_ids)?);
    if include {
        fields.insert("charts".into(), Value::Array(charts));
    }
    Ok(out)
}

pub fn tessellate_set(
    patches: &[Surface],
    face_ids: &[usize],
    segments: usize,
    charts: Option<&mut Vec<Value>>,
) -> Result<(BuiltMesh, Vec<usize>)> {
    sample(patches, face_ids, Resolution::Uniform(segments), charts)
}

fn sample(
    patches: &[Surface],
    face_ids: &[usize],
    resolution: Resolution,
    mut charts: Option<&mut Vec<Value>>,
) -> Result<(BuiltMesh, Vec<usize>)> {
    if patches.is_empty() || patches.len() > 2048 || face_ids.len() != patches.len() {
        return Err(input("NURBS patch tessellation budget exceeded"));
    }
    let settings = resolution.plan(patches)?;
    let mut mesh = Mesh {
        positions: vec![],
        indices: vec![],
        uv: None,
    };
    let mut ids = Vec::new();
    let mut ends = Vec::with_capacity(patches.len());
    for (i, s) in patches.iter().enumerate() {
        let built = polygon_core::solid::tessellation::tessellate_tensor(
            &NurbsSurfaceAdapter::new(s)?,
            settings[i],
            20_000 - ids.len(),
        )?;
        if built.mesh.indices.is_empty() {
            return Err(input(
                "A NURBS patch has no display triangles at the chosen resolution",
            ));
        }
        ends.push(mesh.indices.len() + built.mesh.indices.len());
        if let Some(items) = &mut charts {
            let uv = built
                .mesh
                .uv
                .as_ref()
                .ok_or_else(|| input("Lost patch UV correspondence"))?;
            items.push(json!({"segments":settings[i],"indices":built.mesh.indices,"uv":uv,"seams":built.report.parameter_seams_welded}));
        }
        let offset = mesh.positions.len() / 3;
        ids.resize(ids.len() + built.mesh.indices.len() / 3, face_ids[i]);
        mesh.indices
            .extend(built.mesh.indices.iter().map(|j| j + offset));
        mesh.positions.extend(built.mesh.positions);
    }
    let mut lo = [f64::INFINITY; 3];
    let mut hi = [f64::NEG_INFINITY; 3];
    let mut magnitude: f64 = 1.;
    for p in mesh.positions.as_chunks::<3>().0 {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
            magnitude = magnitude.max(p[k].abs());
        }
    }
    let tolerance = norm(sub(hi, lo)) * 1e-10 + magnitude * f64::EPSILON * 32.;
    let mut mesh = weld(mesh, tolerance)?;
    let mut report = mesh.inspect()?;
    // A scalar retains the original UV winding contract. In both new modes
    // choose a consistent material side for a single watertight component.
    if !matches!(resolution, Resolution::Uniform(_)) {
        orientation::orient_shell(&mut mesh, &mut report, &ends, charts)?;
    }
    Ok((BuiltMesh { mesh, report }, ids))
}
