//! Handle-based application boundary for our Rust CAD algorithms.
pub(crate) use crate::mesh_render::RenderMesh;
use crate::{Result, encode, field, input};
use planar_geometry::rings::{self as planar, Rings};
use polygon_core::Mesh;
use polygon_core::solid::{boolean::Operation, modeling, primitives as solid};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use value_codec::{Value, json};
#[derive(Clone, Copy)]
pub(crate) struct ZRigidProvenance {
    pub(crate) origin_id: u32,
    ///Orthonormal 2x2 XY rotation [r00, r01, r10, r11] with det = +1.
    pub(crate) rot_xy: [f64; 4],
    ///Translation [tx, ty, tz] from the root solid's local frame.
    pub(crate) trans: [f64; 3],
}
#[derive(Clone)]
enum Shape {
    Solid(Mesh, Option<ZRigidProvenance>),
    Profile(Rings),
}
#[derive(Default)]
struct Store {
    next: u32,
    values: HashMap<u32, Rc<Shape>>,
}
thread_local! {static STORE:RefCell<Store>=RefCell::new(Store::default());}
fn put(shape: Shape) -> Result<Value> {
    STORE.with(|s| {
        let mut s = s.borrow_mut();
        if s.values.len() >= 20000 {
            return Err(input("CAD handle budget exceeded"));
        }
        s.next = s
            .next
            .checked_add(1)
            .ok_or_else(|| input("CAD handle ID exhausted"))?;
        let id = s.next;
        let shape = match shape {
            Shape::Solid(m, None) => Shape::Solid(
                m,
                Some(ZRigidProvenance {
                    origin_id: id,
                    rot_xy: [1., 0., 0., 1.],
                    trans: [0., 0., 0.],
                }),
            ),
            other => other,
        };
        s.values.insert(id, Rc::new(shape));
        Ok(json!(id))
    })
}
fn put_solid(mesh: Mesh) -> Result<Value> {
    put(Shape::Solid(mesh, None))
}
fn get(id: u32) -> Result<Rc<Shape>> {
    STORE.with(|s| {
        s.borrow()
            .values
            .get(&id)
            .cloned()
            .ok_or_else(|| input("Unknown or deleted own CAD handle"))
    })
}
fn solid(s: &Shape) -> Result<&Mesh> {
    match s {
        Shape::Solid(m, _) => Ok(m),
        _ => Err(input("Expected solid")),
    }
}
pub(crate) fn solid_z_rigid_provenance(id: u32) -> Result<Option<ZRigidProvenance>> {
    let shape = get(id)?;
    match &*shape {
        Shape::Solid(_, prov) => Ok(*prov),
        _ => Err(input("Expected solid")),
    }
}
fn profile(s: &Shape) -> Result<&Rings> {
    match s {
        Shape::Profile(r) => Ok(r),
        _ => Err(input("Expected profile")),
    }
}
pub fn dispatch(v: Value) -> Result<Value> {
    let action = v["action"].as_str().unwrap_or("");
    if action == "delete" {
        let ids: Vec<u32> = field(&v, "ids")?;
        STORE.with(|s| {
            let mut s = s.borrow_mut();
            for id in ids {
                s.values.remove(&id);
            }
        });
        return Ok(Value::Null);
    }
    if action == "minkowski_profiles" {
        let ids: Vec<u32> = field(&v, "ids")?;
        let shapes = ids.into_iter().map(get).collect::<Result<Vec<_>>>()?;
        let profiles = shapes
            .iter()
            .map(|shape| profile(shape))
            .collect::<Result<Vec<_>>>()?;
        return put(Shape::Profile(planar::minkowski(&profiles)?));
    }
    if action == "cube" {
        return put_solid(solid::cube(
            field(&v, "size")?,
            field(&v, "center")?,
        )?);
    }
    if action == "sphere" {
        return put_solid(solid::sphere(
            field(&v, "radius")?,
            field(&v, "segments")?,
        )?);
    }
    if action == "cylinder" {
        return put_solid(solid::cylinder(
            field(&v, "height")?,
            field(&v, "bottom")?,
            field(&v, "top")?,
            field(&v, "segments")?,
            field(&v, "center")?,
        )?);
    }
    if action == "mesh" {
        return put_solid(solid::clean(field(&v, "mesh")?)?);
    }
    if action == "square" || action == "circle" {
        let rings = if action == "square" {
            planar_geometry::primitives::rectangle(field(&v, "size")?, field(&v, "center")?)?
        } else {
            planar_geometry::primitives::circle(field(&v, "radius")?, field(&v, "segments")?)?
        };
        return put(Shape::Profile(planar::planar(&rings, &vec![], "union")?));
    }
    if action == "profile" {
        let mut rings: Rings = field(&v, "rings")?;
        rings.retain(|r| r.len() >= 3);
        if v["fill"] == "EvenOdd" {
            let copy = rings.clone();
            for (i, r) in rings.iter_mut().enumerate() {
                let p = r.first().copied().ok_or_else(|| input("Empty polygon"))?;
                let mut depth = 0;
                for (j, other) in copy.iter().enumerate() {
                    if i == j {
                        continue;
                    }
                    let mut yes = false;
                    for k in 0..other.len() {
                        let a = other[k];
                        let b = other[(k + 1) % other.len()];
                        if (a[1] > p[1]) != (b[1] > p[1])
                            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
                        {
                            yes = !yes
                        }
                    }
                    if yes {
                        depth += 1
                    }
                }
                if (planar::area(r) > 0.) != (depth % 2 == 0) {
                    r.reverse()
                }
            }
        }
        return put(Shape::Profile(if v["fill"] == "NonZero" {
            planar::nonzero(&rings)?
        } else {
            planar::planar(&rings, &vec![], "union")?
        }));
    }
    if action == "combine" || action == "hull" {
        let ids: Vec<u32> = field(&v, "ids")?;
        let shapes: Vec<_> = ids.into_iter().map(get).collect::<Result<_>>()?;
        let dim = v["dimension"].as_u64().unwrap_or(3);
        let op = v["operation"].as_str().unwrap_or("union");
        if dim == 2 {
            let mut rings = vec![];
            if action == "hull" {
                let points = shapes
                    .iter()
                    .map(|s| profile(s))
                    .collect::<Result<Vec<_>>>()?
                    .into_iter()
                    .flatten()
                    .flatten()
                    .copied()
                    .collect();
                let r = planar::hull2(points);
                if r.len() >= 3 {
                    rings.push(r)
                }
            } else {
                let planar_op = match op {
                    "xor" | "exclude" => "xor",
                    "intersection" => "intersection",
                    "difference" | "subtract" => "difference",
                    _ => "union",
                };
                let regions = shapes.iter().map(|s| profile(s)).collect::<Result<Vec<_>>>()?;
                rings = planar::planar_many(&regions, planar_op)?;
            }
            return put(Shape::Profile(rings));
        }
        let solids = shapes
            .iter()
            .map(|s| solid(s))
            .collect::<Result<Vec<_>>>()?;
        let m = if action == "hull" {
            solid::hull3_refs(&solids)?
        } else if op == "compose" {
            solid::join_refs(&solids)?
        } else {
            let operation = match op {
                "difference" => Operation::Difference,
                "intersection" => Operation::Intersection,
                _ => Operation::Union,
            };
            combine_solids(&solids, operation)?
        };
        return put_solid(m);
    }
    if matches!(
        action,
        "divide"
            | "crop"
            | "trim"
            | "minus_front"
            | "minus_back"
            | "shape_builder_extract"
            | "shape_builder_delete"
            | "make_compound"
    ) {
        let ids: Vec<u32> = field(&v, "ids")?;
        let shapes: Vec<_> = ids.into_iter().map(get).collect::<Result<_>>()?;
        let rings: Vec<Rings> = shapes
            .iter()
            .map(|s| profile(s).cloned())
            .collect::<Result<_>>()?;
        use planar_geometry::pathfinder;
        return match action {
            "divide" => put(Shape::Profile(pathfinder::divide(&rings)?)),
            "crop" => {
                let pieces = pathfinder::crop_to_front(&rings)?;
                let mut ids = vec![];
                for p in pieces {
                    ids.push(put(Shape::Profile(p))?);
                }
                Ok(json!(ids))
            }
            "trim" => {
                let pieces = pathfinder::trim_by_zorder(&rings)?;
                let mut ids = vec![];
                for p in pieces.into_iter().flatten() {
                    ids.push(put(Shape::Profile(p))?);
                }
                Ok(json!(ids))
            }
            "minus_front" => put(Shape::Profile(pathfinder::minus_front(&rings)?)),
            "minus_back" => put(Shape::Profile(pathfinder::minus_back(&rings)?)),
            "shape_builder_extract" => {
                let point: [f64; 2] = field(&v, "point")?;
                put(Shape::Profile(pathfinder::shape_builder_extract(
                    &rings, point,
                )?))
            }
            "shape_builder_delete" => {
                let point: [f64; 2] = field(&v, "point")?;
                put(Shape::Profile(pathfinder::shape_builder_delete(
                    &rings, point,
                )?))
            }
            "make_compound" => {
                let compounds = pathfinder::make_compound(&rings)?;
                let mut ids = vec![];
                for c in compounds {
                    ids.push(put(Shape::Profile(c.rings()))?);
                }
                Ok(json!(ids))
            }
            _ => unreachable!(),
        };
    }
    let shape = get(field(&v, "id")?)?;
    match action {
        "copy" => put((*shape).clone()),
        "split" => {
            let mesh = solid(&shape)?;
            let cutter = solid::halfspace(mesh, field(&v, "normal")?, field(&v, "offset")?)?;
            let left = combine_solids(&[mesh, &cutter], Operation::Intersection)?;
            let right = combine_solids(&[mesh, &cutter], Operation::Difference)?;
            let a = put_solid(left)?;
            let b = put_solid(right)?;
            Ok(json!([a, b]))
        }
        "decompose" => {
            let mut ids = vec![];
            for region in planar::regions(profile(&shape)?) {
                let mut piece = vec![region.outer.clone()];
                piece.extend(region.holes.into_iter().cloned());
                ids.push(put(Shape::Profile(piece))?)
            }
            Ok(json!(ids))
        }
        "transform" => {
            let m: [[f64; 4]; 4] = match v["operation"].as_str() {
                Some("translate") => math_core::affine::translation(field(&v, "offset")?),
                Some("scale") => math_core::affine::scaling(field(&v, "factors")?),
                Some("solid_matrix") => math_core::affine::solid_column_major(field(&v, "values")?),
                Some("planar_matrix") => {
                    math_core::affine::planar_column_major(field(&v, "values")?)
                }
                Some("solid_matrix_projective") => {
                    math_core::affine::solid_column_major(field(&v, "values")?)
                }
                Some("rotate") => math_core::affine::euler_degrees(field(&v, "angles")?),
                Some("mirror") => match math_core::affine::reflection(field(&v, "normal")?) {
                    Some(matrix) => matrix,
                    None => {
                        return match &*shape {
                            Shape::Solid(_, _) => put_solid(Mesh {
                                positions: vec![],
                                indices: vec![],
                                uv: None,
                            }),
                            Shape::Profile(_) => put(Shape::Profile(vec![])),
                        };
                    }
                },
                None => field(&v, "matrix")?,
                Some(_) => return Err(input("Unknown affine operation")),
            };
            if m.iter().flatten().any(|v| !v.is_finite()) {
                return Err(input("Invalid affine matrix"));
            }
            match &*shape {
                Shape::Solid(s, prov) => {
                    if v["operation"].as_str() == Some("solid_matrix_projective") {
                        return put_solid(s.transform_projective(m)?);
                    }
                    // The pinned Manifold transform contract consumes only the
                    // affine 3x4 portion and ignores the authored fourth row.
                    if m.iter().flatten().any(|v| !v.is_finite()) {
                        return Err(input("Invalid affine matrix"));
                    }
                    let mut out = s.clone();
                    for p in out.positions.as_chunks_mut::<3>().0 {
                        let q = std::array::from_fn::<_, 3, _>(|i| {
                            m[i][0] * p[0] + m[i][1] * p[1] + m[i][2] * p[2] + m[i][3]
                        });
                        p.copy_from_slice(&q)
                    }
                    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1])
                        - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
                        + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
                    if det < 0. {
                        out.reverse_winding()
                    }
                    let is_z_rigid = m[2][0].abs() <= 1e-12
                        && m[2][1].abs() <= 1e-12
                        && m[0][2].abs() <= 1e-12
                        && m[1][2].abs() <= 1e-12
                        && (m[2][2] - 1.).abs() <= 1e-12
                        && (m[0][0] * m[0][0] + m[1][0] * m[1][0] - 1.).abs() <= 1e-10
                        && (m[0][1] * m[0][1] + m[1][1] * m[1][1] - 1.).abs() <= 1e-10
                        && (m[0][0] * m[0][1] + m[1][0] * m[1][1]).abs() <= 1e-10
                        && (m[0][0] * m[1][1] - m[0][1] * m[1][0] - 1.).abs() <= 1e-10;
                    let next_prov = if is_z_rigid {
                        prov.map(|p| ZRigidProvenance {
                            origin_id: p.origin_id,
                            rot_xy: [
                                m[0][0] * p.rot_xy[0] + m[0][1] * p.rot_xy[2],
                                m[0][0] * p.rot_xy[1] + m[0][1] * p.rot_xy[3],
                                m[1][0] * p.rot_xy[0] + m[1][1] * p.rot_xy[2],
                                m[1][0] * p.rot_xy[1] + m[1][1] * p.rot_xy[3],
                            ],
                            trans: [
                                m[0][0] * p.trans[0] + m[0][1] * p.trans[1] + m[0][3],
                                m[1][0] * p.trans[0] + m[1][1] * p.trans[1] + m[1][3],
                                p.trans[2] + m[2][3],
                            ],
                        })
                    } else {
                        None
                    };
                    put(Shape::Solid(out, next_prov))
                }
                Shape::Profile(r) => {
                    let mut r = r.clone();
                    for p in r.iter_mut().flatten() {
                        *p = [
                            m[0][0] * p[0] + m[0][1] * p[1] + m[0][3],
                            m[1][0] * p[0] + m[1][1] * p[1] + m[1][3],
                        ]
                    }
                    if m[0][0] * m[1][1] - m[0][1] * m[1][0] < 0. {
                        for ring in &mut r {
                            ring.reverse()
                        }
                    }
                    put(Shape::Profile(r))
                }
            }
        }
        "offset" => put(Shape::Profile(planar::offset_join(
            profile(&shape)?,
            field(&v, "distance")?,
            v["join"].as_str().unwrap_or("Round"),
            field(&v, "segments")?,
        )?)),
        "extrude" => put_solid(modeling::extrude_rings(
            profile(&shape)?,
            field(&v, "height")?,
            field(&v, "slices")?,
            field(&v, "twist")?,
            field(&v, "scale")?,
            field(&v, "center")?,
        )?),
        "revolve" => {
            let (angle, segments) = (field(&v, "angle")?, field(&v, "segments")?);
            put_solid(match &profile(&shape)?[..] {
                [] => solid::empty(),
                [ring] => modeling::revolve(ring, angle, segments, true)?.mesh,
                _ => modeling::revolve_rings(profile(&shape)?, angle, segments)?,
            })
        }
        "project" => put(Shape::Profile(
            mesh_section::project(&solid(&shape)?.view()).map_err(crate::legacy_mesh_error)?,
        )),
        "slice" => put(Shape::Profile(
            mesh_section::slice(&solid(&shape)?.view(), field(&v, "height")?)
                .map_err(crate::legacy_mesh_error)?,
        )),
        "minkowski" => {
            let b = get(field(&v, "other")?)?;
            put_solid(minkowski(solid(&shape)?, solid(&b)?)?)
        }
        "polygons" => encode(profile(&shape)?),
        "inspect" => match &*shape {
            Shape::Solid(m, _) => {
                let report = m.inspect()?;
                let mut area = 0.;
                for t in m.indices.as_chunks::<3>().0 {
                    let a = m.point(t[0])?;
                    let b = m.point(t[1])?;
                    let c = m.point(t[2])?;
                    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                    let w = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                    area += (u[1] * w[2] - u[2] * w[1])
                        .hypot(u[2] * w[0] - u[0] * w[2])
                        .hypot(u[0] * w[1] - u[1] * w[0])
                        / 2.;
                }
                let mut min = [f64::INFINITY; 3];
                let mut max = [f64::NEG_INFINITY; 3];
                for p in m.positions.as_chunks::<3>().0 {
                    for k in 0..3 {
                        min[k] = min[k].min(p[k]);
                        max[k] = max[k].max(p[k])
                    }
                }
                Ok(
                    json!({"empty":m.indices.is_empty(),"volume":report.signed_volume_mm3,"area":area,"min":min,"max":max,"report":report}),
                )
            }
            Shape::Profile(r) => {
                let mut min = [f64::INFINITY; 2];
                let mut max = [f64::NEG_INFINITY; 2];
                for p in r.iter().flatten() {
                    for k in 0..2 {
                        min[k] = min[k].min(p[k]);
                        max[k] = max[k].max(p[k])
                    }
                }
                Ok(
                    json!({"empty":r.is_empty(),"area":r.iter().map(|r|planar::area(r)).sum::<f64>(),"min":min,"max":max}),
                )
            }
        },
        "mesh" => encode(solid(&shape)?),
        "export_mesh" => encode(export_buffers(field(&v, "id")?)?),
        _ => Err(input(format!(
            "Own Rust CAD operation not implemented: {action}"
        ))),
    }
}

mod combine;
pub(crate) use combine::{JobOp, combine_solids, shape_job};
mod minkowski;
use minkowski::minkowski;

// Planar face ids of the most recently exported/rendered solid. Export,
// render and analysis of one retained solid share a single computation; the
// weak pointer proves the cached entry still describes the same shape.
type FaceIdEntry = (u32, std::rc::Weak<Shape>, Rc<Vec<u32>>);
thread_local! {
    static FACE_IDS: RefCell<Option<FaceIdEntry>> = const { RefCell::new(None) };
}
#[cfg(test)]
thread_local! {
    pub(crate) static FACE_ID_COMPUTATIONS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
fn cached_face_ids(id: u32, shape: &Rc<Shape>) -> Result<Rc<Vec<u32>>> {
    let hit = FACE_IDS.with(|slot| {
        slot.borrow().as_ref().and_then(|(cached_id, weak, ids)| {
            (*cached_id == id && std::ptr::eq(weak.as_ptr(), Rc::as_ptr(shape))).then(|| ids.clone())
        })
    });
    if let Some(ids) = hit {
        return Ok(ids);
    }
    let ids = Rc::new(face_ids(solid(shape)?)?);
    FACE_IDS.with(|slot| *slot.borrow_mut() = Some((id, Rc::downgrade(shape), ids.clone())));
    Ok(ids)
}
fn face_ids(m: &Mesh) -> Result<Vec<u32>> {
    #[cfg(test)]
    FACE_ID_COMPUTATIONS.with(|c| c.set(c.get() + 1));
    let mut groups = std::collections::BTreeMap::new();
    let mut ids = Vec::with_capacity(m.indices.len() / 3);
    let scale = m.positions.iter().fold(1_f64, |a, b| a.max(b.abs()));
    for t in m.indices.as_chunks::<3>().0 {
        let [a, b, c] = [m.point(t[0])?, m.point(t[1])?, m.point(t[2])?];
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let length = n[0].hypot(n[1]).hypot(n[2]);
        let n = n.map(|x| x / length);
        let d = n[0] * a[0] + n[1] * a[1] + n[2] * a[2];
        let key = [
            (n[0] * 1e7).round() as i64, (n[1] * 1e7).round() as i64,
            (n[2] * 1e7).round() as i64, (d / scale * 1e7).round() as i64,
        ];
        let next = groups.len() as u32;
        ids.push(*groups.entry(key).or_insert(next));
    }
    Ok(ids)
}

/// A detached export snapshot. Its vectors remain valid until the JS lease is freed.
/// Commands may delete the source solid without invalidating this snapshot.
pub(crate) fn export_buffers(id: u32) -> Result<crate::CadMeshBuffer> {
    let shape = get(id)?;
    let m = solid(&shape)?;
    let scale = m.positions.iter().fold(1_f64, |a, b| a.max(b.abs()));
    Ok(crate::CadMeshBuffer {
        positions: m.positions.iter().map(|&v| if v.abs() < scale * 1e-14 { 0. } else { v }).collect(),
        indices: m.indices.iter().map(|&v| v as u32).collect(),
        face_ids: (*cached_face_ids(id, &shape)?).clone(),
    })
}
/// Admission before display-buffer allocation for a resumable analysis.
pub(crate) fn check_analysis_triangle_budget(id: u32, limit: usize) -> Result<()> {
    let shape = get(id)?;
    if solid(&shape)?.indices.len() / 3 > limit {
        return Err(input("Solid analysis triangle budget exceeded"));
    }
    Ok(())
}
/// Detach the registry-owned solid before preparing its display buffers.
pub(crate) fn render_buffers(id: u32, crease_cosine: f64) -> Result<RenderMesh> {
    let shape = get(id)?;
    let m = solid(&shape)?;
    let ids = (*cached_face_ids(id, &shape)?).clone();
    Ok(crate::mesh_render::render_parts(&m.positions, &m.indices, ids, crease_cosine))
}
/// Cooperative counterpart of [`render_buffers`]: owns the source shape, so
/// deleting the solid mid-job cannot invalidate it, and yields between
/// bounded batches. Bit-identical to the one-shot path.
pub(crate) fn render_buffers_job(
    id: u32,
    crease_cosine: f64,
) -> Result<impl std::future::Future<Output = Result<RenderMesh>> + 'static> {
    let shape = get(id)?;
    solid(&shape)?;
    Ok(async move {
        let ids = (*cached_face_ids(id, &shape)?).clone();
        crate::mesh_render::yield_once().await;
        let m = solid(&shape)?;
        Ok(crate::mesh_render::render_parts_cooperative(&m.positions, &m.indices, ids, crease_cosine).await)
    })
}
/// Numeric contract: positions arrive as f64 (legacy f32 uploads are widened
/// by the ABI before this call), so authored coordinates enter the kernel
/// without an f32 round-trip.
pub(crate) fn import_buffers(stride: usize, vertices: &[f64], indices: &[u32]) -> Result<u32> {
    if !(3..=64).contains(&stride) || !vertices.len().is_multiple_of(stride) {
        return Err(input("Invalid mesh vertex stride"));
    }
    let mesh = Mesh {
        positions: vertices.chunks_exact(stride).flat_map(|p| p[..3].iter().copied()).collect(),
        indices: indices.iter().map(|&i| i as usize).collect(),
        uv: None,
    };
    let id = put_solid(solid::clean(mesh)?)?;
    Ok(id.as_u64().expect("put() returns the numeric registry id") as u32)
}
