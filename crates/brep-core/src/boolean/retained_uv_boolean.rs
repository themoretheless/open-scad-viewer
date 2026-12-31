//! Retained 3D B-rep construction for certified linear UV arrangements.
//!
//! UV segments are lifted by exact rational Bezier composition on every
//! carrier knot cell. No sampled polyline or chord is substituted for a curved
//! boundary. Construction is staged and becomes visible only after structural
//! and full-interval boundary validation succeeds.
mod cancellation;
mod cuts;
mod euler;
mod grid;
pub use grid::{GridJoin, GridJoinReport, merge_surface_grid_faces};
mod merge;
mod partition;
use crate::boolean_robustness::{BooleanOperandKind, classify_boolean_operand, surface_uv_domains};
use crate::same_surface_uv_boolean::{
    SameSurfaceUvBooleanCertificate, SameSurfaceUvLimits, UvBooleanOperation, UvOperand, UvRegion,
    boolean_same_surface_uv_with_limits,
};
use crate::{
    Coedge, Edge, Face, FaceUse, Loop, Model, Shell, TopoId, TopologyIds, TopologyLineageRecord,
    Vertex,
};
pub(crate) use cancellation::cancel_seams;
pub(crate) use euler::split_passing_patch;
pub use euler::{join_faces_at_edge, split_face_along_cuts, split_face_at_vertices};
pub use merge::merge_same_surface_uv_faces_with_limits;
pub(crate) use merge::{align_chart, compact_edges, record_face_merge};
use nurbs_core::{Error, Result, curve::Curve, surface::Surface};
pub use partition::partition_face;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq)]
pub struct RetainedUvBooleanCertificate {
    pub version: u32,
    pub source_faces: [TopoId; 2],
    pub result_faces: Vec<TopoId>,
    pub same_sense: bool,
    pub uv: SameSurfaceUvBooleanCertificate,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RetainedUvBoolean {
    model: Model,
    certificate: RetainedUvBooleanCertificate,
}

impl RetainedUvBoolean {
    pub fn model(&self) -> &Model {
        &self.model
    }
    pub fn certificate(&self) -> &RetainedUvBooleanCertificate {
        &self.certificate
    }
    pub fn into_model(self) -> Model {
        self.model
    }
}

fn refused(message: impl Into<String>) -> Error {
    Error::new("BREP_RETAINED_UV_UNPROVEN", message)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct EdgeKey {
    vertices: [(i64, i64); 2],
    a: (i64, i64),
    b: (i64, i64),
}

fn wrapped(surface: &Surface, mut uv: [f64; 2]) -> [f64; 2] {
    let domains = surface_uv_domains(surface);
    for axis in 0..2 {
        if [surface.periodic_u, surface.periodic_v][axis] {
            let period = domains[axis][1] - domains[axis][0];
            uv[axis] = domains[axis][0] + (uv[axis] - domains[axis][0]).rem_euclid(period);
        }
    }
    uv
}

fn key(uv: [f64; 2], tolerance: f64) -> Result<(i64, i64)> {
    if !tolerance.is_finite() || tolerance <= 0. || uv.iter().any(|v| !v.is_finite()) {
        return Err(refused(
            "Retained UV key needs finite coordinates and tolerance",
        ));
    }
    // Do not identify different UV vertices just because they fall in
    // the same tolerance grid cell. Signed zeros denote the same endpoint.
    let [u, v] = uv.map(|x| if x == 0. { 0 } else { x.to_bits() as i64 });
    Ok((u, v))
}

fn binomial(n: usize, k: usize) -> f64 {
    let k = k.min(n - k);
    (1..=k).fold(1., |value, i| value * (n - k + i) as f64 / i as f64)
}

/// Coefficients of B_i^n((1-t) a + t b) in the Bernstein basis of t.
/// Row k is the coefficient vector in z of
/// (1-a+a z)^(n-k) (1-b+b z)^k. All products stay nonnegative inside
/// the span, including on reversed segments and constant iso lines.
fn restricted_basis(n: usize, a: f64, b: f64) -> Vec<Vec<f64>> {
    (0..=n)
        .map(|k| {
            let mut row = vec![0.; n + 1];
            row[0] = 1.;
            for r in 0..n {
                let x = if r < k { b } else { a };
                for i in (1..=r + 1).rev() {
                    row[i] = (1. - x) * row[i] + x * row[i - 1];
                }
                row[0] *= 1. - x;
            }
            row
        })
        .collect()
}

/// Compose a straight global-UV segment with one clamped rational Bezier patch.
fn compose_segment(patch: &Surface, a: [f64; 2], b: [f64; 2]) -> Result<Curve> {
    let domain = surface_uv_domains(patch);
    let [du, dv] = [patch.degree_u, patch.degree_v];
    let degree = du
        .checked_add(dv)
        .ok_or_else(|| Error::new("BREP_RESOURCE_LIMIT", "Composition degree overflow"))?;
    if degree > 64 {
        return Err(Error::new(
            "BREP_RESOURCE_LIMIT",
            "Retained UV composition exceeds degree 64",
        ));
    }
    let basis = |axis: usize, n: usize| -> Result<Vec<Vec<f64>>> {
        let [lo, hi] = domain[axis];
        let [x, y] = [a, b].map(|p| (p[axis] - lo) / (hi - lo));
        let slack = 64. * f64::EPSILON;
        if [x, y].iter().any(|t| !(-slack..=1. + slack).contains(t)) {
            return Err(refused("UV segment crosses the selected Bezier cell"));
        }
        Ok(restricted_basis(n, x.clamp(0., 1.), y.clamp(0., 1.)))
    };
    let us = basis(0, du)?;
    let vs = basis(1, dv)?;
    let mut numerator = vec![[0.; 4]; degree + 1];
    for (k, u) in us.iter().enumerate() {
        for (l, v) in vs.iter().enumerate() {
            let factor = binomial(du, k) * binomial(dv, l) / binomial(degree, k + l);
            for (i, &x) in u.iter().enumerate().filter(|(_, x)| **x != 0.) {
                for (j, &y) in v.iter().enumerate().filter(|(_, y)| **y != 0.) {
                    let w = factor * x * y * patch.weights[i][j];
                    for axis in 0..3 {
                        numerator[k + l][axis] += w * patch.control_points[i][j][axis];
                    }
                    numerator[k + l][3] += w;
                }
            }
        }
    }
    if numerator.iter().flatten().any(|v| !v.is_finite()) {
        return Err(refused("Non-finite rational UV composition"));
    }
    let weights = numerator.iter().map(|p| p[3]).collect::<Vec<_>>();
    if weights.iter().any(|w| *w <= 0.) {
        return Err(refused(
            "Rational UV composition has a non-positive pole weight",
        ));
    }
    let control_points = numerator
        .iter()
        .zip(&weights)
        .map(|(p, w)| vec![p[0] / w, p[1] / w, p[2] / w])
        .collect();
    let mut knots = vec![0.; degree + 1];
    knots.extend(vec![1.; degree + 1]);
    let curve = Curve {
        degree,
        knots,
        control_points,
        weights,
        periodic: false,
    };
    curve.validate()?;
    Ok(curve)
}

struct Piece {
    a: [f64; 2],
    b: [f64; 2],
    curve: Curve,
}

fn segment_pieces(
    surface: &Surface,
    patches: &[Surface],
    a: [f64; 2],
    b: [f64; 2],
    max_segments: usize,
) -> Result<Vec<Piece>> {
    let cuts = cuts::vertices(surface, a, b, max_segments)?;
    let mut out = Vec::with_capacity(cuts.len() - 1);
    for pair in cuts.windows(2) {
        let (raw_a, raw_b) = (pair[0], pair[1]);
        let mut p = raw_a;
        let mut q = raw_b;
        let mid = [(p[0] + q[0]) / 2., (p[1] + q[1]) / 2.];
        let wrapped_mid = wrapped(surface, mid);
        for axis in 0..2 {
            let shift = wrapped_mid[axis] - mid[axis];
            p[axis] += shift;
            q[axis] += shift;
        }
        let patch = patches
            .iter()
            .find(|patch| {
                let domain = surface_uv_domains(patch);
                (0..2).all(|axis| {
                    let [lo, hi] = domain[axis];
                    if [surface.periodic_u, surface.periodic_v][axis] {
                        let slack = 64. * f64::EPSILON * (hi - lo);
                        p[axis].min(q[axis]) >= lo - slack && p[axis].max(q[axis]) <= hi + slack
                    } else {
                        p[axis].min(q[axis]) >= lo && p[axis].max(q[axis]) <= hi
                    }
                })
            })
            .ok_or_else(|| refused("UV segment midpoint has no carrier Bezier cell"))?;
        out.push(Piece {
            a: raw_a,
            b: raw_b,
            curve: compose_segment(patch, p, q)?,
        });
    }
    Ok(out)
}

fn validate_staged(model: &Model) -> Result<()> {
    model.validate()?;
    model.validate_continuous(1_000_000)?;
    Ok(())
}

/// Build one open sheet from disjoint certified UV regions. Shared UV edges
/// are retained once and referenced by opposite coedge uses.
pub fn build_uv_region_sheet(
    surface: &Surface,
    regions: &[UvRegion],
    reversed: bool,
    tolerance_mm: f64,
    limits: SameSurfaceUvLimits,
) -> Result<Model> {
    surface.validate()?;
    if regions.is_empty() {
        return Model::empty(tolerance_mm);
    }
    let patches = nurbs_core::surface_edit::decompose(surface)?;
    let mut model = Model(
        brep_topology::Model {
            vertices: vec![],
            edges: vec![],
            loops: vec![],
            faces: vec![],
            shells: vec![Shell {
                faces: vec![],
                closed: false,
            }],
            bodies: vec![],
            tolerance_mm,
        },
        TopologyIds::default(),
    );
    let mut vertices = BTreeMap::<(i64, i64), usize>::new();
    let mut edges = BTreeMap::<EdgeKey, usize>::new();
    let mut segment_count = 0_usize;
    for region in regions {
        let mut wires = Vec::new();
        for points in std::iter::once(&region.outer).chain(&region.holes) {
            if points.len() < 3 {
                return Err(refused("Retained UV loop has fewer than three vertices"));
            }
            let mut coedges = Vec::new();
            for i in 0..points.len() {
                for piece in segment_pieces(
                    surface,
                    &patches,
                    points[i],
                    points[(i + 1) % points.len()],
                    limits.max_segments.saturating_sub(segment_count),
                )? {
                    segment_count += 1;
                    if segment_count > limits.max_segments {
                        return Err(Error::new(
                            "BREP_RESOURCE_LIMIT",
                            "Retained UV edge budget exhausted",
                        ));
                    }
                    let wrapped_a = wrapped(surface, piece.a);
                    let wrapped_b = wrapped(surface, piece.b);
                    let vertex = |uv: [f64; 2],
                                  model: &mut Model,
                                  vertices: &mut BTreeMap<_, _>|
                     -> Result<usize> {
                        let k = key(uv, limits.tolerance_uv)?;
                        if let Some(&id) = vertices.get(&k) {
                            return Ok(id);
                        }
                        let point = surface.evaluate(uv[0], uv[1])?.point;
                        let point = <[f64; 3]>::try_from(point)
                            .map_err(|_| refused("Surface point is not three-dimensional"))?;
                        let id = model.vertices.len();
                        model.vertices.push(Vertex { point });
                        vertices.insert(k, id);
                        Ok(id)
                    };
                    let va = vertex(wrapped_a, &mut model, &mut vertices)?;
                    let vb = vertex(wrapped_b, &mut model, &mut vertices)?;
                    if va == vb {
                        return Err(refused("Retained UV segment collapses to one vertex"));
                    }
                    let ka = key(wrapped_a, limits.tolerance_uv)?;
                    let kb = key(wrapped_b, limits.tolerance_uv)?;
                    let ra = key(piece.a, limits.tolerance_uv)?;
                    let rb = key(piece.b, limits.tolerance_uv)?;
                    let forward = (ka, ra) <= (kb, rb);
                    let edge_key = if forward {
                        EdgeKey {
                            vertices: [ka, kb],
                            a: ra,
                            b: rb,
                        }
                    } else {
                        EdgeKey {
                            vertices: [kb, ka],
                            a: rb,
                            b: ra,
                        }
                    };
                    let edge = if let Some(&edge) = edges.get(&edge_key) {
                        edge
                    } else {
                        let mut curve = piece.curve;
                        if !forward {
                            curve = curve.reverse()?;
                        }
                        let id = model.edges.len();
                        model.edges.push(Edge {
                            degenerate: false,
                            vertices: if forward { [va, vb] } else { [vb, va] },
                            curve,
                        });
                        edges.insert(edge_key, id);
                        id
                    };
                    coedges.push(Coedge::new(
                        edge,
                        !forward,
                        crate::line(piece.a.to_vec(), piece.b.to_vec()),
                    ));
                }
            }
            wires.push(model.loops.len());
            model.loops.push(Loop { coedges });
        }
        let face = model.faces.len();
        model.faces.push(Face {
            surface: surface.clone(),
            outer: wires[0],
            holes: wires[1..].to_vec(),
        });
        model.shells[0].faces.push(FaceUse { face, reversed });
    }
    split_shell_components(&mut model);
    model.rebuild_topology_ids();
    validate_staged(&model)?;
    Ok(model)
}

/// Regions that share no edge are separate sheets: like UV islands of a cap,
/// each connected group of faces owns its own open shell, since a shell must
/// be connected. Groups keep first-face order.
fn split_shell_components(model: &mut Model) {
    let mut parent: Vec<usize> = (0..model.faces.len()).collect();
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    let mut owner = vec![usize::MAX; model.edges.len()];
    for (face, f) in model.faces.iter().enumerate() {
        for &wire in std::iter::once(&f.outer).chain(&f.holes) {
            for coedge in &model.loops[wire].coedges {
                if owner[coedge.edge] == usize::MAX {
                    owner[coedge.edge] = face;
                } else {
                    let (x, y) = (
                        root(&mut parent, owner[coedge.edge]),
                        root(&mut parent, face),
                    );
                    parent[x] = y;
                }
            }
        }
    }
    let uses = std::mem::take(&mut model.shells[0].faces);
    let mut groups: Vec<(usize, Vec<FaceUse>)> = Vec::new();
    for face_use in uses {
        let r = root(&mut parent, face_use.face);
        match groups.iter_mut().find(|(g, _)| *g == r) {
            Some((_, list)) => list.push(face_use),
            None => groups.push((r, vec![face_use])),
        }
    }
    if !groups.is_empty() {
        model.shells = groups
            .into_iter()
            .map(|(_, faces)| Shell {
                faces,
                closed: false,
            })
            .collect();
    }
}

/// Face lineage records with the cardinality of their change kind, over
/// distinct parents (an operand combined with itself is one parent): one
/// face into one persists, one into several splits, several merge into each
/// result face separately, since a merge has exactly one child.
fn face_lineage(
    mut parents: Vec<crate::TopoId>,
    children: Vec<crate::TopoId>,
) -> Vec<TopologyLineageRecord> {
    parents.sort();
    parents.dedup();
    let record = |operation: &str, parents: Vec<crate::TopoId>, children: Vec<crate::TopoId>| {
        TopologyLineageRecord {
            operation: operation.into(),
            entity_kind: "face".into(),
            parents,
            children,
        }
    };
    match (parents.len(), children.len()) {
        (_, 0) => vec![],
        (1, 1) => vec![record("persist", parents, children)],
        (1, _) => vec![record("split", parents, children)],
        _ => children
            .into_iter()
            .map(|child| record("merge", parents.clone(), vec![child]))
            .collect(),
    }
}

fn sole_face_use(model: &Model, face: usize) -> Result<FaceUse> {
    let uses = model
        .shells
        .iter()
        .flat_map(|s| &s.faces)
        .filter(|u| u.face == face)
        .collect::<Vec<_>>();
    match uses.as_slice() {
        [u] => Ok((*u).clone()),
        _ => Err(refused("Selected face must have exactly one shell use")),
    }
}

/// Execute a certified same-carrier operation on two single-face open sheets.
/// The result remains an open sheet; no body or closed shell is authored.
pub fn boolean_same_surface_uv_retained_with_limits(
    a: &Model,
    face_a: usize,
    b: &Model,
    face_b: usize,
    equivalence: Option<crate::boolean_robustness::UvEquivalence>,
    operation: UvBooleanOperation,
    limits: SameSurfaceUvLimits,
) -> Result<RetainedUvBoolean> {
    a.validate()?;
    b.validate()?;
    if classify_boolean_operand(a)? != BooleanOperandKind::Sheet
        || classify_boolean_operand(b)? != BooleanOperandKind::Sheet
        || a.faces.len() != 1
        || b.faces.len() != 1
        || face_a != 0
        || face_b != 0
    {
        return Err(refused(
            "Retained face-pair Boolean currently admits two single-face open sheets",
        ));
    }
    let ua = sole_face_use(a, face_a)?;
    let ub = sole_face_use(b, face_b)?;
    if (ua.reversed != ub.reversed) != equivalence.is_some_and(|map| map.opposite_normals) {
        return Err(refused(
            "Sheet Boolean needs a common certified material side",
        ));
    }
    let uv = boolean_same_surface_uv_with_limits(
        UvOperand {
            surface: &a.faces[face_a].surface,
            model: a,
            face: face_a,
        },
        UvOperand {
            surface: &b.faces[face_b].surface,
            model: b,
            face: face_b,
        },
        equivalence,
        operation,
        limits,
    )?;
    let mut model = build_uv_region_sheet(
        &a.faces[face_a].surface,
        uv.regions(),
        ua.reversed,
        a.tolerance_mm.max(b.tolerance_mm),
        limits,
    )?;
    model.inherit_topology_ids(&[a, b]);
    let result_faces = model.1.faces.clone();
    if !result_faces.is_empty() {
        let parents = vec![a.1.faces[face_a], b.1.faces[face_b]];
        model
            .1
            .lineage
            .extend(face_lineage(parents, result_faces.clone()));
        model.refresh_change_set(&[a, b]);
    }
    validate_staged(&model)?;
    let certificate = RetainedUvBooleanCertificate {
        version: 1,
        source_faces: [a.1.faces[face_a], b.1.faces[face_b]],
        result_faces,
        same_sense: ua.reversed,
        uv: uv.certificate().clone(),
    };
    Ok(RetainedUvBoolean { model, certificate })
}

pub fn boolean_same_surface_uv_retained(
    a: &Model,
    face_a: usize,
    b: &Model,
    face_b: usize,
    equivalence: Option<crate::boolean_robustness::UvEquivalence>,
    operation: UvBooleanOperation,
) -> Result<RetainedUvBoolean> {
    boolean_same_surface_uv_retained_with_limits(
        a,
        face_a,
        b,
        face_b,
        equivalence,
        operation,
        SameSurfaceUvLimits::default(),
    )
}

pub fn verify_same_surface_uv_retained(
    a: &Model,
    face_a: usize,
    b: &Model,
    face_b: usize,
    result: &RetainedUvBoolean,
) -> Result<()> {
    if result.certificate.version != 1 {
        return Err(refused("Retained UV certificate version mismatch"));
    }
    let fresh = boolean_same_surface_uv_retained_with_limits(
        a,
        face_a,
        b,
        face_b,
        result.certificate.uv.equivalence,
        result.certificate.uv.operation,
        result.certificate.uv.limits,
    )?;
    if fresh != *result {
        return Err(refused("Retained UV replay differs from its certificate"));
    }
    Ok(())
}

fn replace_faces(
    source: &Model,
    selected: &[usize],
    shell: usize,
    reversed: bool,
    sheet: Model,
) -> Result<Model> {
    let chosen = selected.iter().copied().collect::<BTreeSet<_>>();
    let mut model = source.clone();
    model.faces.clear();
    model.loops.clear();
    let mut retained_faces = vec![None; source.faces.len()];
    for (i, face) in source.faces.iter().enumerate() {
        if chosen.contains(&i) {
            continue;
        }
        let mut face = face.clone();
        // Read the source loop before the face is renumbered.
        let outer = source.loops[face.outer].clone();
        face.outer = model.loops.len();
        model.loops.push(outer);
        face.holes.clear();
        for &wire in &source.faces[i].holes {
            face.holes.push(model.loops.len());
            model.loops.push(source.loops[wire].clone());
        }
        retained_faces[i] = Some(model.faces.len());
        model.faces.push(face);
    }
    let edge_offset = model.edges.len();
    let vertex_offset = model.vertices.len();
    model
        .edges
        .extend(sheet.edges.iter().cloned().map(|mut edge| {
            edge.vertices.iter_mut().for_each(|v| *v += vertex_offset);
            edge
        }));
    model.vertices.extend(sheet.vertices.iter().cloned());
    let loop_offset = model.loops.len();
    model
        .loops
        .extend(sheet.loops.iter().cloned().map(|mut wire| {
            wire.coedges.iter_mut().for_each(|c| c.edge += edge_offset);
            wire
        }));
    let new_face = model.faces.len();
    for face in &sheet.faces {
        let mut face = face.clone();
        face.outer += loop_offset;
        face.holes.iter_mut().for_each(|wire| *wire += loop_offset);
        model.faces.push(face);
    }
    for usage in model.shells.iter_mut().flat_map(|s| &mut s.faces) {
        if chosen.contains(&usage.face) {
            usage.face = usize::MAX;
        } else {
            usage.face = retained_faces
                .get(usage.face)
                .copied()
                .flatten()
                .ok_or_else(|| refused("Shell references a missing retained face"))?;
        }
    }
    model
        .shells
        .iter_mut()
        .for_each(|s| s.faces.retain(|u| u.face != usize::MAX));
    for i in 0..sheet.faces.len() {
        model.shells[shell].faces.push(FaceUse {
            face: new_face + i,
            reversed,
        });
    }
    crate::retained_uv_rim::subdivide_and_sew_linear_rims(
        &mut model,
        edge_offset,
        edge_offset..edge_offset + sheet.edges.len(),
        vertex_offset,
    )?;
    merge::compact_edges(&mut model)?;
    model.inherit_topology_ids(&[source]);
    let children = model.1.faces[new_face..].to_vec();
    let parents: Vec<_> = selected.iter().map(|&face| source.1.faces[face]).collect();
    model.1.lineage.extend(face_lineage(parents, children));
    model.refresh_change_set(&[source]);
    validate_staged(&model)?;
    Ok(model)
}

/// Replace one retained face by a certified UV partition. The source is never
/// mutated; a failed lift, shell incidence or boundary proof returns no model.
pub fn replace_face_with_uv_regions(
    source: &Model,
    face: usize,
    regions: &[UvRegion],
    limits: SameSurfaceUvLimits,
) -> Result<Model> {
    source.validate()?;
    let usage = sole_face_use(source, face)?;
    let shell = source
        .shells
        .iter()
        .position(|s| s.faces.iter().any(|u| u.face == face))
        .ok_or_else(|| refused("Selected face has no shell"))?;
    let sheet = build_uv_region_sheet(
        &source.faces[face].surface,
        regions,
        usage.reversed,
        source.tolerance_mm,
        limits,
    )?;
    replace_faces(source, &[face], shell, usage.reversed, sheet)
}

pub fn merge_same_surface_uv_faces(source: &Model, selected: &[usize]) -> Result<Model> {
    merge_same_surface_uv_faces_with_limits(source, selected, SameSurfaceUvLimits::default())
}
