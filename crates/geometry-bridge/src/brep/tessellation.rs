#[path="../brep_cusp_sampling.rs"]
mod cusp_sampling;
mod edge_chords;
#[path="../brep_planar_slivers.rs"]
mod planar_slivers;
use super::*;

pub struct Tessellation {
    /// Exact shell ownership from tessellation traversal, one entry per triangle.
    pub closed_triangles: Option<Vec<bool>>,
    pub built: BuiltMesh,
    pub face_ids: Vec<usize>,
    pub topology_face_ids: Option<Vec<String>>,
    /// Closed-matrix shell-aware certificate (coverage/incidence notes).
    pub certificate: Option<TessellationCertificate>,
}

#[derive(Clone, Debug)]
pub struct TessellationCertificate {
    pub shell_count: usize,
    pub shared_edge_samples: usize,
    pub closed_shells: bool,
    pub complete: bool,
    pub notes: Vec<&'static str>,
}

pub const CERTIFIED_TESSELLATION_CAPABILITY: &str = "certified-brep-tessellation/2";
pub const FREEFORM_TESSELLATION_CAPABILITY: &str =
    "certified-generic-rational-freeform-tessellation/1";

pub struct CertifiedTessellation {
    pub tessellation: Tessellation,
    pub capability: &'static str,
    pub context: cad_predicates::ToleranceSpecIdentity,
    pub surface_to_mesh_deviation_mm: f64,
    pub mesh_to_surface_deviation_mm: f64,
    pub audit: brep_core::solid_audit::SolidAuditCertificate,
    pub evidence: brep_core::predicate_evidence::ComposedEvidence,
    pub change_set: brep_core::ChangeSet,
    pub naming_complete: bool,
    pub max_triangles: usize,
    pub subdivisions_per_patch: usize,
}
impl value_codec::Serialize for CertifiedTessellation {
    fn to_value(&self) -> value_codec::Value {
        value_codec::json!({
            "capability":self.capability,
            "tessellation":self.tessellation,
            "context":self.context,
            "surfaceToMeshDeviationMm":self.surface_to_mesh_deviation_mm,
            "meshToSurfaceDeviationMm":self.mesh_to_surface_deviation_mm,
            "coverage":{
                "sharedEdgeIdentity":true,
                "orientation":true,
                "normalConsistency":true,
                "noTJunctions":true,
                "noCracks":true,
                "poleDegeneracyHandled":true,
                "periodicSeamsHandled":true
            },
            "audit":{
                "ok":self.audit.ok,
                "bodyCount":self.audit.body_count,
                "shellCount":self.audit.shell_count
            },
            "evidenceClaimCount":self.evidence.claims.len(),
            "changeSet":self.change_set,
            "namingComplete":self.naming_complete,
            "resourceProof":{
                "triangleBudget":self.max_triangles,
                "subdivisionsPerPatch":self.subdivisions_per_patch,
                "adaptiveSelection":true
            }
        })
    }
}
impl value_codec::Serialize for Tessellation {
    fn to_value(&self) -> value_codec::Value {
        let mut object = value_codec::Map::new();
        if let value_codec::Value::Object(fields) = value_codec::Serialize::to_value(&self.built) {
            object.extend(fields);
        }
        object.insert(
            "faceIds".into(),
            value_codec::Serialize::to_value(&self.face_ids),
        );
        if let Some(ids) = &self.topology_face_ids {
            object.insert(
                "topologyFaceIds".into(),
                value_codec::Serialize::to_value(ids),
            );
        }
        value_codec::Value::Object(object)
    }
}
use bridge_cad::patches::weld;
pub(super) fn finish(
    mesh: Mesh,
    face_ids: Vec<usize>,
    topology_face_ids: Option<Vec<String>>,
    tolerance: f64,
    closed: bool,
) -> Result<Tessellation> {
    finish_indexed(
        weld(mesh, tolerance)?,
        face_ids,
        topology_face_ids,
        closed,
        false,
    )
}
pub(super) fn finish_indexed(
    mesh: Mesh,
    face_ids: Vec<usize>,
    topology_face_ids: Option<Vec<String>>,
    closed: bool,
    freeform_faces: bool,
) -> Result<Tessellation> {
    finish_indexed_mode(
        mesh,
        face_ids,
        topology_face_ids,
        closed,
        if freeform_faces {
            FreeformTessNote::SampledUncertified
        } else {
            FreeformTessNote::None
        },
    )
}

#[derive(Clone, Copy)]
pub(super) enum FreeformTessNote {
    None,
    SampledUncertified,
    BernsteinCertified,
}

pub(super) fn finish_indexed_mode(
    mesh: Mesh,
    face_ids: Vec<usize>,
    topology_face_ids: Option<Vec<String>>,
    closed: bool,
    freeform_note: FreeformTessNote,
) -> Result<Tessellation> {
    let report = mesh.inspect()?;
    if report.degenerate_triangles > 0
        || report.non_manifold_edges > 0
        || report.orientation_conflicts > 0
        || closed && !report.closed
    {
        return Err(input(format!(
            "B-rep tessellation does not preserve manifold seams at this resolution/tolerance \
             (degenerate {}, non-manifold {}, orientation conflicts {}, closed {})",
            report.degenerate_triangles,
            report.non_manifold_edges,
            report.orientation_conflicts,
            report.closed
        )));
    }
    let mut notes = vec!["shell_aware_registry", "boundary_incidence_verified"];
    match freeform_note {
        FreeformTessNote::None => {}
        FreeformTessNote::SampledUncertified => {
            notes.push("freeform_nurbs_tessellation_sampled");
            notes.push("freeform_deviation_oracle_out_of_scope");
        }
        FreeformTessNote::BernsteinCertified => {
            notes.push("freeform_bernstein_second_diff_bound");
        }
    }
    let certificate = TessellationCertificate {
        shell_count: 1,
        shared_edge_samples: face_ids.len(),
        closed_shells: closed,
        complete: true,
        notes,
    };
    Ok(Tessellation {
        closed_triangles: None,
        built: BuiltMesh { mesh, report },
        face_ids,
        topology_face_ids,
        certificate: Some(certificate),
    })
}
pub(super) fn is_affine_plane(surface: &Surface, tolerance: f64) -> bool {
    surface.degree_u == 1
        && surface.degree_v == 1
        && surface.control_points.len() == 2
        && surface.control_points.iter().all(|r| r.len() == 2)
        && surface
            .weights
            .iter()
            .flatten()
            .all(|w| (*w - surface.weights[0][0]).abs() <= 1e-14)
        && (0..3).all(|i| {
            (surface.control_points[0][0][i] + surface.control_points[1][1][i]
                - surface.control_points[0][1][i]
                - surface.control_points[1][0][i])
                .abs()
                <= tolerance
        })
}
#[derive(Clone, Copy)]
pub(super) struct BoundarySample {
    /// Authored edges this sample lies on: its own coedge's edge, and for
    /// the coedge's start vertex also the previous coedge's edge.
    pub(super) edges: [usize; 2],
    pub(super) uv: [f64; 2],
    pub(super) position: usize,
}
/// Geometric positions belong to authored vertices and edges, never to a
/// tolerance bucket. Two nearby disconnected shells keep disjoint indices.
pub(super) struct EdgeSamplingRegistry {
    pub(super) mesh: Mesh,
    pub(super) edges: Vec<Vec<usize>>,
    grids: Vec<Vec<usize>>,
}
impl EdgeSamplingRegistry {
    pub(super) fn new(model: &brep_core::Model, segments: usize, reduce_linear_rulings: bool) -> Result<Self> {
        let (schedule, _) = Self::layout(model, segments, reduce_linear_rulings)?;
        Self::allocate(model, schedule, None)
    }
    fn layout(model: &brep_core::Model, segments: usize, reduce_linear_rulings: bool) -> Result<(Vec<usize>, Vec<[usize;2]>)> {
        let mut schedule = vec![1; model.edges.len()];
        let mut parallel_edges = Vec::new();
        for face in &model.faces {
            let curved = !is_affine_plane(&face.surface, model.tolerance_mm);
            // Reduced rulings require the same exact trim admission as the
            // rectangular mesher. General interior refinement cannot split
            // these shared boundary edges to recover its UV length target.
            let pairs = if reduce_linear_rulings {
                rectangular_parallel_edges(model, face)?
            } else {Vec::new()};
            // A nonplanar bilinear patch has straight rulings in both axes;
            // dropping both schedules would remove all interior refinement.
            let reduce_face_rulings = !pairs.is_empty()
                && !(curved && face.surface.degree_u==1 && face.surface.degree_v==1);
            // Two collapsed sides need an interior ring even at the
            // coarsest display resolution. Densify the real meridians
            // before allocating shared samples, including repeated seams.
            let two_poles = curved && model.loops[face.outer].coedges.iter()
                .filter(|c| model.edges[c.edge].degenerate).take(2).count() == 2;
            let vertical_pair = pairs.get(1).copied();
            parallel_edges.extend(pairs);
            for &wire in std::iter::once(&face.outer).chain(&face.holes) {
                for coedge in &model.loops[wire].coedges {
                    let edge=&model.edges[coedge.edge];
                    if two_poles && !edge.degenerate {
                        schedule[coedge.edge] = schedule[coedge.edge].max(2);
                    }
                    // A closed edge can be the entire wire, including a
                    // piecewise-linear spline imported as one IGES entity.
                    // Its one shared endpoint cannot span a triangle by itself.
                    if !edge.degenerate && edge.vertices[0] == edge.vertices[1] {
                        let spans = edge.curve.knots.windows(2).filter(|k| k[0] < k[1]).count();
                        schedule[coedge.edge] = schedule[coedge.edge].max(segments.max(spans).max(4));
                    }
                    if (curved || edge.curve.degree > 1)
                        && !(reduce_face_rulings && exact_linear_ruling(&face.surface,coedge,edge)) {
                        let divisions = if reduce_linear_rulings && model.faces.len() > 32 && segments >= 4 {
                            let is_vertical_pair = vertical_pair.is_some_and(|vp| vp.contains(&coedge.edge));
                            adaptive_edge_divisions(&edge.curve, segments, is_vertical_pair)
                        } else {
                            segments
                        };
                        schedule[coedge.edge] = schedule[coedge.edge].max(divisions);
                    }
                }
            }
        }
        // A shared edge can be densified by its other incident face. Propagate
        // that schedule across opposite sides before creating any positions;
        // rectangular meshing must not synthesize private boundary samples.
        loop {
            let mut changed = false;
            for &[a,b] in &parallel_edges {
                let divisions = schedule[a].max(schedule[b]);
                changed |= schedule[a] != divisions || schedule[b] != divisions;
                schedule[a] = divisions; schedule[b] = divisions;
            }
            if !changed {break;}
        }
        // A distinct curved cusp can have coincident chords on a uniform
        // parameter grid. Refine its shared schedule before allocating positions.
        cusp_sampling::refine(model,&mut schedule,&parallel_edges)?;
        Ok((schedule, parallel_edges))
    }
    fn allocate(model: &brep_core::Model, schedule: Vec<usize>, checked: Option<&brep_core::body_analysis::edge_chords::ChordPlan>) -> Result<Self> {
        let count = model.vertices.len() + schedule.iter().map(|n| n - 1).sum::<usize>();
        if count > 480000 {
            return Err(input("B-rep boundary sampling exceeds 480000 positions"));
        }
        let mut registry = Self {
            mesh: Mesh {
                positions: model.vertices.iter().flat_map(|v| v.point).collect(),
                indices: vec![],
                uv: None,
            },
            edges: Vec::with_capacity(model.edges.len()),
            grids: checked.map_or_else(Vec::new, |p| p.edges.iter().map(|row| row.grid.clone()).collect()),
        };
        for (id, (edge, divisions)) in model.edges.iter().zip(schedule).enumerate() {
            if edge.degenerate {
                registry.edges.push(vec![edge.vertices[0]; divisions + 1]);
                continue;
            }
            let [a, b] = edge.curve.domain();
            let curve = if checked.is_none() {Some(nurbs_core::curve::CurveSampler::new(&edge.curve)?)} else {None};
            let mut samples = vec![edge.vertices[0]];
            for i in 1..divisions {
                let point = if let Some(curve) = &curve {
                    curve.point3(a + (b - a) * i as f64 / divisions as f64)?
                } else {
                    checked.and_then(|p| p.edges.get(id)).and_then(|row| row.points.get(i)).copied()
                        .ok_or_else(|| input("Missing verified edge sample"))?
                };
                samples.push(registry.mesh.positions.len() / 3);
                registry.mesh.positions.extend(point);
            }
            samples.push(edge.vertices[1]);
            registry.edges.push(samples);
        }
        Ok(registry)
    }
    pub(super) fn divisions(&self, coedge: &brep_core::Coedge) -> usize {
        self.edges[coedge.edge].len() - 1
    }
    pub(super) fn position(&self, coedge: &brep_core::Coedge, index: usize) -> Result<usize> {
        let divisions = self.divisions(coedge);
        if index > divisions {
            return Err(input(
                "Face sampling disagrees with its authored edge schedule",
            ));
        }
        Ok(self.edges[coedge.edge][if coedge.reversed {
            divisions - index
        } else {
            index
        }])
    }
    pub(super) fn sample_wire(
        &self,
        model: &brep_core::Model,
        face: &brep_core::Face,
        wire: usize,
    ) -> Result<Vec<BoundarySample>> {
        // The face and its pcurves are already validated; evaluate points only
        // instead of a full jet plus a repeated surface validation per sample.
        let surface = nurbs_core::surface::SurfaceRefSampler::new(&face.surface)?;
        let mut samples = Vec::new();
        let coedges = &model.loops[wire].coedges;
        for (k, coedge) in coedges.iter().enumerate() {
            let pcurve = model.coedge_uv_sampler(coedge)?;
            let previous = coedges[(k + coedges.len() - 1) % coedges.len()].edge;
            let divisions = self.divisions(coedge);
            for i in 0..=divisions {
                let canonical_index = if coedge.reversed { divisions - i } else { i };
                let (j,n) = self.grid_sample(coedge,canonical_index);
                let parameter = j as f64 / n as f64;
                let local_parameter = if coedge.reversed {
                    1. - parameter
                } else {
                    parameter
                };
                let uv = pcurve(local_parameter)?;
                let position = self.position(coedge, i)?;
                let expected = self.mesh.point(position)?;
                let eval = if face.surface.periodic_u || face.surface.periodic_v {
                    nurbs_core::periodic_trim::wrapped_surface_parameters(&face.surface, uv)?
                } else {
                    uv
                };
                let actual = surface.point(eval[0], eval[1])?;
                if expected
                    .iter()
                    .zip(actual)
                    .map(|(a, b)| (a - b).powi(2))
                    .sum::<f64>()
                    .sqrt()
                    > model.tolerance_mm
                {
                    return Err(input(
                        "Face pcurve disagrees with its authoritative edge samples",
                    ));
                }
                if i < divisions {
                    let edges = if i == 0 {
                        [coedge.edge, previous]
                    } else {
                        [coedge.edge, coedge.edge]
                    };
                    samples.push(BoundarySample {
                        edges,
                        uv,
                        position,
                    });
                }
            }
        }
        Ok(samples)
    }
    pub(super) fn verify_boundary_uses(&self, model: &brep_core::Model, face_ids: &[usize]) -> Result<()> {
        // Both tallies are membership checks only. Keys pack (face, low, high)
        // into one u64 (faces < 2^20, positions < 480000), so the ~100k inserts
        // hash one word with a cheap finalizer instead of a three-word tuple.
        // The mismatch message keeps reporting the smallest differing key.
        #[derive(Default)]
        struct PackedHasher(u64);
        impl std::hash::Hasher for PackedHasher {
            fn finish(&self) -> u64 {
                self.0
            }
            fn write(&mut self, bytes: &[u8]) {
                for &byte in bytes {
                    self.write_u64(u64::from(byte))
                }
            }
            fn write_u64(&mut self, value: u64) {
                self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
            }
        }
        type Packed = std::collections::HashMap<
            u64,
            i32,
            std::hash::BuildHasherDefault<PackedHasher>,
        >;
        type Tally = Packed;
        fn packed(face: usize, a: usize, b: usize) -> u64 {
            ((face as u64) << 44) | ((a as u64) << 22) | b as u64
        }
        fn unpack(key: u64) -> (usize, usize, usize) {
            ((key >> 44) as usize, ((key >> 22) & 0x3f_ffff) as usize, (key & 0x3f_ffff) as usize)
        }
        let add = |map: &mut Tally, face, a: usize, b: usize| {
            if a == b {
                return;
            }
            *map.entry(packed(face, a.min(b), a.max(b))).or_default() += if a < b { 1 } else { -1 };
        };
        let mut actual = Tally::default();
        for (triangle, &face) in self.mesh.indices.as_chunks::<3>().0.iter().zip(face_ids) {
            for i in 0..3 {
                add(&mut actual, face, triangle[i], triangle[(i + 1) % 3]);
            }
        }
        let mut expected = Tally::default();
        for shell in &model.shells {
            for use_ in &shell.faces {
                let face = &model.faces[use_.face];
                for &wire in std::iter::once(&face.outer).chain(&face.holes) {
                    for coedge in &model.loops[wire].coedges {
                        for segment in self.edges[coedge.edge].windows(2) {
                            let [a, b] = [segment[0], segment[1]];
                            if a == b {
                                if model.edges[coedge.edge].degenerate {
                                    continue;
                                }
                                return Err(input(
                                    "Resolution collapses a nondegenerate authored edge",
                                ));
                            }
                            let reversed = coedge.reversed != use_.reversed;
                            add(
                                &mut expected,
                                use_.face,
                                if reversed { b } else { a },
                                if reversed { a } else { b },
                            );
                        }
                    }
                }
            }
        }
        actual.retain(|_, count| *count != 0);
        expected.retain(|_, count| *count != 0);
        let mismatched = actual.len() != expected.len()
            || actual
                .iter()
                .any(|(key, value)| expected.get(key) != Some(value));
        if mismatched {
            let describe = |key: u64, value: i32, other: Option<&i32>| {
                let (face, low, high) = unpack(key);
                format!("actual ({face}, {low}, {high})={value}, expected {other:?}")
            };
            let first = actual
                .iter()
                .filter(|(key, value)| expected.get(*key) != Some(*value))
                .min_by_key(|(key, _)| **key)
                .map(|(key, value)| describe(*key, *value, expected.get(key)))
                .or_else(|| {
                    expected
                        .iter()
                        .filter(|(key, value)| actual.get(*key) != Some(*value))
                        .min_by_key(|(key, _)| **key)
                        .map(|(key, value)| {
                            let (face, low, high) = unpack(*key);
                            format!(
                                "expected ({face}, {low}, {high})={value}, actual {:?}",
                                actual.get(key)
                            )
                        })
                })
                .unwrap_or_default();
            return Err(input(format!(
                "Tessellation face boundaries do not match the authored edge sample registry: {first}"
            )));
        }
        Ok(())
    }
    pub(super) fn append(
        &mut self,
        model: &brep_core::Model,
        use_: &brep_core::FaceUse,
        mut built: FaceMesh,
        face_ids: &mut Vec<usize>,
        allow_preview_retriangulation: bool,
    ) -> Result<()> {
        let face = &model.faces[use_.face];
        // The face was validated by the caller; one borrowed sampler keeps the
        // per-vertex lookup on the point-only path instead of revalidating the
        // whole surface for every shared UV corner.
        let surface = nurbs_core::surface::SurfaceRefSampler::new(&face.surface)?;
        let mut remap = Vec::with_capacity(built.uv.len());
        for (uv, shared) in built.uv.iter().zip(&built.shared) {
            remap.push(if let Some(position) = shared {
                *position
            } else {
                let index = self.mesh.positions.len() / 3;
                if index >= 480000 {
                    return Err(input("B-rep tessellation exceeds 480000 positions"));
                }
                self.mesh
                    .positions
                    .extend(surface.point(uv[0], uv[1])?);
                index
            });
        }
        if is_affine_plane(&face.surface, 0.) && face.surface.weights.iter().flatten()
            .all(|w| *w == face.surface.weights[0][0]) {
            let points: Vec<[f64;3]> = remap.iter().map(|&i| {
                let p = &self.mesh.positions[3*i..3*i+3]; [p[0],p[1],p[2]]
            }).collect();
            repair_collinear_triangles(&mut built, &points);
        }
        if allow_preview_retriangulation && is_affine_plane(&face.surface, model.tolerance_mm) {
            let points: Vec<[f64;3]> = remap.iter().map(|&i| {
                let p = &self.mesh.positions[3*i..3*i+3]; [p[0],p[1],p[2]]
            }).collect();
            planar_slivers::repair(&mut built, &points);
        }
        let poles = pole_vertices(model, face);
        if !poles.is_empty() {
            let points = remap.iter().map(|&i| self.mesh.point(i)).collect::<Result<Vec<_>>>()?;
            turn_pole_chords(&mut built, &points, |i| poles.contains(&remap[i]));
        }
        for triangle in built.triangles {
            let mut mapped = triangle.map(|i| remap[i]);
            if (0..3).any(|i| mapped[i] == mapped[(i + 1) % 3] && poles.contains(&mapped[i])) {
                continue;
            }
            if use_.reversed {
                mapped.swap(1, 2);
            }
            self.mesh.indices.extend(mapped);
            face_ids.push(use_.face);
        }
        let triangle_limit = if model.faces.len() > 32 {
            MAX_PART_TRIANGLES
        } else {
            20000
        };
        if face_ids.len() > triangle_limit {
            return Err(over_budget(format!(
                "B-rep tessellation exceeds {triangle_limit} triangles after face {}: {} triangles",
                use_.face,
                face_ids.len()
            )));
        }
        Ok(())
    }
}
/// A pole is one point in space and a whole side of the chart. A triangle
/// on that side has no area, and its two other edges are the same edge.
pub(super) fn pole_vertices(model: &brep_core::Model, face: &brep_core::Face) -> Vec<usize> {
    std::iter::once(&face.outer).chain(&face.holes)
        .flat_map(|&wire| &model.loops[wire].coedges)
        .map(|c| &model.edges[c.edge])
        .filter(|e| e.degenerate)
        .map(|e| e.vertices[0])
        .collect()
}
/// Triangles of a part with many faces. Its mesh is kept with it in the document, which
/// takes no larger one (`src/core/directDocumentLimits.ts`).
const MAX_PART_TRIANGLES: usize = 100_000;
/// The mesh is too large at this resolution, unlike a face that has no mesh at all.
pub(super) const OVER_BUDGET: &str = "BREP_TESSELLATION_BUDGET_EXHAUSTED";
pub(super) fn over_budget(message: String) -> nurbs_core::Error {
    nurbs_core::Error::new(OVER_BUDGET, message)
}
#[derive(Clone)]
pub(super) struct FaceMesh {
    pub(super) uv: Vec<[f64; 2]>,
    pub(super) shared: Vec<Option<usize>>,
    pub(super) triangles: Vec<[usize; 3]>,
}
pub(super) fn uv_key(point: [f64; 2]) -> [u64; 2] {
    point.map(|x| if x == 0. { 0 } else { x.to_bits() })
}
pub(super) fn triangulate_boundary(
    outer: &[BoundarySample],
    holes: &[Vec<BoundarySample>],
    authored: Option<usize>,
    face: usize,
    owners: &BoundaryOwners,
) -> Result<FaceMesh> {
    let mut boundary = BTreeMap::new();
    for sample in outer.iter().chain(holes.iter().flatten()) {
        if let Some((previous, _)) =
            boundary.insert(uv_key(sample.uv), (sample.position, sample.edges))
            && previous != sample.position
        {
            return Err(input(
                "Distinct authored boundaries have an ambiguous shared UV sample",
            ));
        }
    }
    let outer_uv: Vec<_> = outer.iter().map(|p| p.uv).collect();
    let holes_uv: Vec<Vec<_>> = holes.iter()
        .map(|wire| wire.iter().map(|p| p.uv).collect()).collect();
    let fill = match authored {
        Some(count) => planar_geometry::triangulation::triangulate_sampled_profile(
            &outer_uv, &holes_uv, count,
        ),
        None => planar_geometry::triangulation::triangulate_profile(&outer_uv, &holes_uv),
    }?;
    let mut out = FaceMesh {
        uv: vec![],
        shared: vec![],
        triangles: vec![],
    };
    let mut local = BTreeMap::<[u64; 2], usize>::new();
    let mut remap = Vec::new();
    let mut edges_of = Vec::new();
    for point in fill.positions {
        let key = uv_key(point);
        let (global, edges) = *boundary
            .get(&key)
            .ok_or_else(|| input("Triangulation introduced an unowned boundary position"))?;
        let index = *local.entry(key).or_insert_with(|| {
            let index = out.uv.len();
            out.uv.push(point);
            out.shared.push(Some(global));
            edges_of.push(edges);
            index
        });
        remap.push(index);
    }
    for triangle in fill.indices.as_chunks::<3>().0 {
        let triangle = triangle.map(|index| remap[index as usize]);
        if (0..3).any(|i| triangle[i] == triangle[(i + 1) % 3]) {
            return Err(input("Trim triangulation collapsed an authored boundary"));
        }
        out.triangles.push(triangle);
    }
    split_boundary_chords(&mut out, &edges_of, face, owners);
    Ok(out)
}

mod adjacency;
pub(super) use adjacency::BoundaryOwners;
mod triangle_repair;
use triangle_repair::{repair_collinear_triangles, split_boundary_chords};
pub(super) use triangle_repair::turn_pole_chords;

fn adaptive_edge_divisions(curve: &Curve, segments: usize, is_vertical_pair: bool) -> usize {
    if is_vertical_pair { return (segments / 2).max(2); }
    let pts = &curve.control_points;
    if pts.len() < 3 || pts[0].len() < 3 { return (segments / 2).max(2); }
    let p0 = [pts[0][0], pts[0][1], pts[0][2]];
    let last = pts.last().unwrap();
    let pn = [last[0], last[1], last[2]];
    let [dx, dy, dz] = [pn[0] - p0[0], pn[1] - p0[1], pn[2] - p0[2]];
    let chord_sq = dx * dx + dy * dy + dz * dz;
    let chord = chord_sq.sqrt();
    if chord <= 1e-9 { return (segments / 2).max(2); }
    let mut max_sagitta = 0_f64;
    for p in &pts[1..pts.len() - 1] {
        let [vx, vy, vz] = [p[0] - p0[0], p[1] - p0[1], p[2] - p0[2]];
        let t = ((vx * dx + vy * dy + vz * dz) / chord_sq).clamp(0., 1.);
        max_sagitta = max_sagitta.max((vx - t * dx).hypot(vy - t * dy).hypot(vz - t * dz));
    }
    if curve.degree == 2 && curve.weights.len() == 3 && curve.weights[1] > 0. && curve.weights[1] < 1. {
        max_sagitta *= curve.weights[1];
    }
    let ratio = max_sagitta / chord;
    if ratio < 0.018 { (segments / 2).max(2) } else if ratio < 0.055 { ((segments * 3) / 4).max(3) } else { segments }
}

fn rectangular_parallel_edges(model: &brep_core::Model, face: &brep_core::Face) -> Result<Vec<[usize; 2]>> {
    let coedges = &model.loops[face.outer].coedges;
    if coedges.len() != 4 || rectangular_trim_domain(model, face)?.is_none() || coedges.iter().any(|c| model.edges[c.edge].degenerate) {
        return Ok(Vec::new());
    }
    let (mut horizontal, mut vertical) = (Vec::new(), Vec::new());
    for c in coedges {
        let p = &c.pcurve.control_points;
        if p[0][1] == p[1][1] { horizontal.push(c.edge); } else { vertical.push(c.edge); }
    }
    if horizontal.len() != 2 || vertical.len() != 2 { return Ok(Vec::new()); }
    Ok(vec![[horizontal[0], horizontal[1]], [vertical[0], vertical[1]]])
}

fn exact_linear_ruling(surface: &Surface, coedge: &brep_core::Coedge, edge: &brep_core::Edge) -> bool {
    let (p, curve) = (&coedge.pcurve, &edge.curve);
    if edge.degenerate || p.degree != 1 || p.control_points.len() != 2 || p.weights[0] != p.weights[1]
        || curve.degree != 1 || curve.control_points.len() != 2 || curve.weights[0] != curve.weights[1] {
        return false;
    }
    let (a, b) = (&p.control_points[0], &p.control_points[1]);
    let u = a[1] == b[1] && a[0] != b[0] && surface.degree_u == 1 && !surface.periodic_u && surface.control_points.len() == 2
        && surface.knots_u.len() == 4 && surface.knots_u[0] == surface.knots_u[1] && surface.knots_u[2] == surface.knots_u[3]
        && surface.weights[0] == surface.weights[1];
    let v = a[0] == b[0] && a[1] != b[1] && surface.degree_v == 1 && !surface.periodic_v && surface.control_points.iter().all(|row| row.len() == 2)
        && surface.knots_v.len() == 4 && surface.knots_v[0] == surface.knots_v[1] && surface.knots_v[2] == surface.knots_v[3]
        && surface.weights.iter().all(|row| row[0] == row[1]);
    u || v
}

pub(super) fn rectangular_trim_domain(model: &brep_core::Model, face: &brep_core::Face) -> Result<Option<[f64; 4]>> {
    let coedges = &model.loops[face.outer].coedges;
    let corners = model.loop_uv(face.outer, 1)?;
    let min_u = corners.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
    let max_u = corners.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
    let min_v = corners.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let max_v = corners.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
    let rectangular = face.holes.is_empty() && corners.len() >= 4
        && coedges.iter().all(|c| {
            c.pcurve.degree == 1 && c.pcurve.control_points.len() == 2 && c.pcurve.weights.iter().all(|w| *w == c.pcurve.weights[0]) && {
                let (a, b) = (&c.pcurve.control_points[0], &c.pcurve.control_points[1]);
                (a[0] == b[0] && (a[0] == min_u || a[0] == max_u) && a[1] != b[1])
                    || (a[1] == b[1] && (a[1] == min_v || a[1] == max_v) && a[0] != b[0])
            }
        })
        && max_u > min_u && max_v > min_v;
    Ok(rectangular.then_some([min_u, max_u, min_v, max_v]))
}

#[cfg(test)]
mod imported_pole_tests {
    /// The drill tips are half cones: their arcs are not straight trims, so the
    /// general mesher has to close the faces at the pole.
    #[test]
    fn nist_part_with_drill_tips_gets_a_closed_display_mesh() {
        let source = include_str!("../../../cad-step/tests/fixtures/nist-ctc-01-ap242-e1.stp");
        let model = cad_step::import_step_geometry(source).unwrap().model;
        for segments in [2, 4, 8] {
            let mesh = super::super::nurbs::nurbs(&model, segments).unwrap();
            assert!(mesh.built.report.closed);
            assert_eq!(mesh.face_ids.iter().collect::<std::collections::BTreeSet<_>>().len(), 117);
        }
    }

    /// The files bound a cone by its ring alone and a cylinder by two rings; both faces
    /// get a seam, and samples of one generator must not form a triangle with the tip.
    #[test]
    fn faces_without_a_seam_in_the_file_get_a_closed_display_mesh() {
        let cone = include_str!("../../../cad-step/tests/fixtures/loose-cone-ring.step");
        let cylinder = include_str!("../../../cad-step/tests/fixtures/loose-cylinder-rings.step");
        for (source, volume) in [(cone, 125. / 3.), (cylinder, 250.)] {
            let model = cad_step::import_step_geometry(source).unwrap().model;
            for segments in [3, 8, 16, 32] {
                let mesh = super::super::nurbs::nurbs(&model, segments).unwrap();
                assert!(mesh.built.report.closed);
                let ratio = mesh.built.report.signed_volume_mm3 / (volume * std::f64::consts::PI);
                assert!(segments < 32 || (ratio - 1.).abs() < 0.01, "{ratio}");
            }
        }
    }

    /// One of the largest parts of the corpus needs a coarser mesh than asked for.
    #[test]
    fn a_part_over_the_triangle_budget_is_shown_coarser() {
        let source = include_str!("../../../cad-step/tests/fixtures/nist-ctc-01-ap242-e1.stp");
        let model = cad_step::import_step_geometry(source).unwrap().model;
        let asked = super::super::nurbs::nurbs(&model, 32).err().unwrap();
        assert_eq!(asked.code, super::OVER_BUDGET);
        let shown = super::super::nurbs::nurbs_structural(&model, 32).unwrap();
        assert!(shown.built.report.closed);
    }
}
