//! Practical, bounded B-rep diagnostics and explicitly scoped healing plans.
//!
//! These APIs deliberately distinguish topological facts, sampled geometric
//! evidence and certified edits. A sampled residual is not a global geometric
//! validity proof, and a repair plan never authorizes an unsafe model edit.

use crate::{ray_parity, Model, Result};
use nurbs_core::{curve::Curve, Error};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};

mod spatial;
use spatial::{
    aabb_min_distance_sq, collect_upper_cell_neighbors, control_points_aabb_3d,
    edge_sample_residual_bounded, index_vertices_by_cell, single_coedge_residual,
    spatial_grid_cell, surface_domain, surface_sample_residual_bounded, DisjointSet,
};

const INVALID: &str = "BREP_PRACTICAL_DIAGNOSTIC_INVALID";
const UNSAFE_WELD: &str = "BREP_PRACTICAL_WELD_UNSAFE";
const FAILED_WELD: &str = "BREP_PRACTICAL_WELD_POSTCONDITION";

fn error(code: &'static str, message: impl Into<String>) -> Error {
    Error::new(code, message)
}

fn checked(condition: bool, message: impl Into<String>) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(error(INVALID, message))
    }
}

fn nonnegative(value: f64, name: &str) -> Result<()> {
    checked(
        value.is_finite() && value >= 0.,
        format!("{name} must be finite and nonnegative"),
    )
}

fn point_distance(a: &[f64], b: &[f64]) -> Result<f64> {
    checked(
        a.len() == 3 && b.len() == 3,
        "Expected two three-dimensional points",
    )?;
    let value = crate::distance(a, b);
    checked(value.is_finite(), "Point distance is not finite")?;
    Ok(value)
}

/// Reject dangling indices without requiring geometric admission. This lets the
/// census APIs inspect open and non-manifold topology while still returning a
/// typed error for malformed references.
fn check_indices(model: &Model) -> Result<()> {
    for (edge_id, edge) in model.edges.iter().enumerate() {
        for vertex in edge.vertices {
            checked(
                vertex < model.vertices.len(),
                format!("Edge {edge_id} has dangling vertex {vertex}"),
            )?;
        }
    }
    for (face_id, face) in model.faces.iter().enumerate() {
        for &wire in std::iter::once(&face.outer).chain(&face.holes) {
            let loop_ = model.loops.get(wire).ok_or_else(|| {
                error(INVALID, format!("Face {face_id} has dangling loop {wire}"))
            })?;
            for coedge in &loop_.coedges {
                checked(
                    coedge.edge < model.edges.len(),
                    format!("Loop {wire} has dangling edge {}", coedge.edge),
                )?;
            }
        }
    }
    for (shell_id, shell) in model.shells.iter().enumerate() {
        for face in &shell.faces {
            checked(
                face.face < model.faces.len(),
                format!("Shell {shell_id} has dangling face {}", face.face),
            )?;
        }
    }
    for (body_id, body) in model.bodies.iter().enumerate() {
        checked(
            body.outer_shell < model.shells.len(),
            format!("Body {body_id} has dangling outer shell"),
        )?;
        for &shell in &body.inner_shells {
            checked(
                shell < model.shells.len(),
                format!("Body {body_id} has dangling inner shell {shell}"),
            )?;
        }
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CoedgeAddress {
    pub shell: usize,
    pub face: usize,
    pub loop_id: usize,
    pub coedge: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoopRole {
    Outer,
    Hole(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct IdentityChain {
    pub address: CoedgeAddress,
    pub edge: usize,
    pub vertices: [usize; 2],
    pub loop_role: LoopRole,
    pub coedge_reversed: bool,
    pub face_reversed: bool,
    pub effective_reversed: bool,
}

/// 1. Resolve a complete shell/face/loop/coedge address to stable indexed
/// identities and effective orientation, rejecting every dangling component.
pub fn trace_identity_chain(model: &Model, address: CoedgeAddress) -> Result<IdentityChain> {
    check_indices(model)?;
    let face_use = model
        .shells
        .get(address.shell)
        .ok_or_else(|| error(INVALID, "Shell index is out of range"))?
        .faces
        .iter()
        .find(|u| u.face == address.face)
        .ok_or_else(|| error(INVALID, "Face is not used by the addressed shell"))?;
    let face = &model.faces[address.face];
    let role = if face.outer == address.loop_id {
        LoopRole::Outer
    } else if let Some(hole) = face.holes.iter().position(|&wire| wire == address.loop_id) {
        LoopRole::Hole(hole)
    } else {
        return Err(error(INVALID, "Loop does not belong to the addressed face"));
    };
    let coedge = model.loops[address.loop_id]
        .coedges
        .get(address.coedge)
        .ok_or_else(|| error(INVALID, "Coedge index is out of range"))?;
    let edge = &model.edges[coedge.edge];
    Ok(IdentityChain {
        address,
        edge: coedge.edge,
        vertices: edge.vertices,
        loop_role: role,
        coedge_reversed: coedge.reversed,
        face_reversed: face_use.reversed,
        effective_reversed: coedge.reversed ^ face_use.reversed,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct VertexLinkUse {
    pub address: CoedgeAddress,
    pub edge: usize,
    pub other_vertex: usize,
    pub outgoing: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VertexLinkReport {
    pub vertex: usize,
    pub uses: Vec<VertexLinkUse>,
    pub incident_edges: Vec<usize>,
    pub isolated: bool,
}

/// 2. Build the oriented vertex link from actual coedge uses, including the
/// opposite endpoint and full source address rather than only edge indices.
pub fn vertex_link_report(model: &Model, vertex: usize) -> Result<VertexLinkReport> {
    check_indices(model)?;
    checked(
        vertex < model.vertices.len(),
        "Vertex index is out of range",
    )?;
    let mut uses = Vec::new();
    for record in all_uses(model)? {
        let edge = &model.edges[record.edge];
        for end in 0..2 {
            if edge.vertices[end] == vertex {
                uses.push(VertexLinkUse {
                    address: record.address,
                    edge: record.edge,
                    other_vertex: edge.vertices[1 - end],
                    outgoing: (end == 0) != record.effective_reversed,
                });
            }
        }
    }
    let incident_edges = uses
        .iter()
        .map(|u| u.edge)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    Ok(VertexLinkReport {
        vertex,
        isolated: uses.is_empty(),
        uses,
        incident_edges,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct FaceEdgeUse {
    pub address: CoedgeAddress,
    pub edge: usize,
    pub effective_reversed: bool,
    pub loop_role: LoopRole,
}

/// 3. Enumerate every oriented edge use of a face in every owning shell,
/// retaining duplicate uses and outer/hole provenance.
pub fn face_edge_use_report(model: &Model, face: usize) -> Result<Vec<FaceEdgeUse>> {
    check_indices(model)?;
    checked(face < model.faces.len(), "Face index is out of range")?;
    let definition = &model.faces[face];
    let mut result = Vec::new();
    for record in all_uses(model)?
        .into_iter()
        .filter(|r| r.address.face == face)
    {
        let role = if definition.outer == record.address.loop_id {
            LoopRole::Outer
        } else {
            LoopRole::Hole(
                definition
                    .holes
                    .iter()
                    .position(|&l| l == record.address.loop_id)
                    .ok_or_else(|| error(INVALID, "Face loop role is inconsistent"))?,
            )
        };
        result.push(FaceEdgeUse {
            address: record.address,
            edge: record.edge,
            effective_reversed: record.effective_reversed,
            loop_role: role,
        });
    }
    Ok(result)
}

#[derive(Clone, Debug, PartialEq)]
pub struct LoopGap {
    pub coedge: usize,
    pub expected_vertex: usize,
    pub actual_vertex: usize,
    pub geometric_gap_mm: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LoopContinuityReport {
    pub loop_id: usize,
    pub topological_gaps: Vec<LoopGap>,
    pub closure_gap_mm: f64,
    pub empty: bool,
}

/// 4. Audit oriented loop traversal and closure using both topological vertex
/// identity and measured endpoint gaps, including the last-to-first junction.
pub fn loop_continuity_audit(model: &Model, loop_id: usize) -> Result<LoopContinuityReport> {
    check_indices(model)?;
    let wire = model
        .loops
        .get(loop_id)
        .ok_or_else(|| error(INVALID, "Loop index is out of range"))?;
    if wire.coedges.is_empty() {
        return Ok(LoopContinuityReport {
            loop_id,
            topological_gaps: vec![],
            closure_gap_mm: 0.,
            empty: true,
        });
    }
    let oriented_vertices = |index: usize| -> Result<[usize; 2]> {
        let coedge = &wire.coedges[index];
        let vertices = model.edges[coedge.edge].vertices;
        Ok(if coedge.reversed {
            [vertices[1], vertices[0]]
        } else {
            vertices
        })
    };
    let mut gaps = Vec::new();
    let mut closure_gap_mm = 0.;
    for i in 0..wire.coedges.len() {
        let current = oriented_vertices(i)?;
        let next = oriented_vertices((i + 1) % wire.coedges.len())?;
        let gap = point_distance(
            &model.vertices[current[1]].point,
            &model.vertices[next[0]].point,
        )?;
        if i + 1 == wire.coedges.len() {
            closure_gap_mm = gap;
        }
        if current[1] != next[0] || gap > 0. {
            gaps.push(LoopGap {
                coedge: i,
                expected_vertex: current[1],
                actual_vertex: next[0],
                geometric_gap_mm: gap,
            });
        }
    }
    Ok(LoopContinuityReport {
        loop_id,
        topological_gaps: gaps,
        closure_gap_mm,
        empty: false,
    })
}

#[derive(Clone, Debug, PartialEq)]
struct EdgeUseRecord {
    address: CoedgeAddress,
    edge: usize,
    effective_reversed: bool,
}

fn all_uses(model: &Model) -> Result<Vec<EdgeUseRecord>> {
    check_indices(model)?;
    let mut records = Vec::new();
    for (shell_id, shell) in model.shells.iter().enumerate() {
        for face_use in &shell.faces {
            let face = &model.faces[face_use.face];
            for &loop_id in std::iter::once(&face.outer).chain(&face.holes) {
                for (coedge_id, coedge) in model.loops[loop_id].coedges.iter().enumerate() {
                    records.push(EdgeUseRecord {
                        address: CoedgeAddress {
                            shell: shell_id,
                            face: face_use.face,
                            loop_id,
                            coedge: coedge_id,
                        },
                        edge: coedge.edge,
                        effective_reversed: coedge.reversed ^ face_use.reversed,
                    });
                }
            }
        }
    }
    Ok(records)
}

#[derive(Clone, Debug, PartialEq)]
pub struct OrientationConflict {
    pub edge: usize,
    pub uses: [CoedgeAddress; 2],
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShellOrientationReport {
    pub shell: usize,
    pub conflicts: Vec<OrientationConflict>,
    pub free_edges: Vec<usize>,
    pub nonmanifold_edges: Vec<usize>,
    pub closure_flag_matches_incidence: bool,
}

/// 5. Audit every two-use edge in one shell for opposite effective traversal,
/// and independently compare the declared closure flag with edge incidence.
pub fn shell_orientation_audit(model: &Model, shell: usize) -> Result<ShellOrientationReport> {
    check_indices(model)?;
    checked(shell < model.shells.len(), "Shell index is out of range")?;
    let mut by_edge: BTreeMap<usize, Vec<EdgeUseRecord>> = BTreeMap::new();
    for record in all_uses(model)?
        .into_iter()
        .filter(|r| r.address.shell == shell && !model.edges[r.edge].degenerate)
    {
        by_edge.entry(record.edge).or_default().push(record);
    }
    let mut conflicts = Vec::new();
    let mut free_edges = Vec::new();
    let mut nonmanifold_edges = Vec::new();
    for (edge, uses) in by_edge {
        match uses.len() {
            1 => free_edges.push(edge),
            2 => {
                if uses[0].effective_reversed == uses[1].effective_reversed {
                    conflicts.push(OrientationConflict {
                        edge,
                        uses: [uses[0].address, uses[1].address],
                    });
                }
            }
            _ => nonmanifold_edges.push(edge),
        }
    }
    let closure_flag_matches_incidence =
        model.shells[shell].closed == (free_edges.is_empty() && nonmanifold_edges.is_empty());
    Ok(ShellOrientationReport {
        shell,
        conflicts,
        free_edges,
        nonmanifold_edges,
        closure_flag_matches_incidence,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EdgeManifoldClass {
    Unreferenced,
    Degenerate,
    Free,
    Manifold,
    Nonmanifold,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EdgeUseClass {
    pub edge: usize,
    pub use_count: usize,
    pub distinct_faces: usize,
    pub class: EdgeManifoldClass,
}

/// 6. Census all edges, including unreferenced and degenerate edges, with both
/// coedge use count and distinct incident face count.
pub fn edge_manifold_census(model: &Model) -> Result<Vec<EdgeUseClass>> {
    check_indices(model)?;
    let records = all_uses(model)?;
    let mut by_edge: Vec<Vec<&EdgeUseRecord>> = vec![Vec::new(); model.edges.len()];
    for record in &records {
        by_edge[record.edge].push(record);
    }
    Ok((0..model.edges.len())
        .map(|edge| {
            let uses = &by_edge[edge];
            let faces = uses
                .iter()
                .map(|r| r.address.face)
                .collect::<BTreeSet<_>>()
                .len();
            let class = if model.edges[edge].degenerate {
                EdgeManifoldClass::Degenerate
            } else {
                match uses.len() {
                    0 => EdgeManifoldClass::Unreferenced,
                    1 => EdgeManifoldClass::Free,
                    2 => EdgeManifoldClass::Manifold,
                    _ => EdgeManifoldClass::Nonmanifold,
                }
            };
            EdgeUseClass {
                edge,
                use_count: uses.len(),
                distinct_faces: faces,
                class,
            }
        })
        .collect())
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShellEulerReport {
    pub shell: usize,
    pub vertices: usize,
    pub edges: usize,
    pub faces: usize,
    pub hole_loops: usize,
    pub euler_characteristic: i64,
    pub connected_components: usize,
    pub boundary_edges: usize,
    pub genus: Option<i64>,
}

/// 7. Report the actual per-shell Euler inputs and return a genus only for a
/// connected, closed, two-use, hole-free shell; open/nonmanifold cases stay `None`.
pub fn shell_euler_genus_report(model: &Model, shell: usize) -> Result<ShellEulerReport> {
    check_indices(model)?;
    checked(shell < model.shells.len(), "Shell index is out of range")?;
    let shell_def = &model.shells[shell];
    let face_ids: BTreeSet<usize> = shell_def.faces.iter().map(|f| f.face).collect();
    let mut vertices = BTreeSet::new();
    let mut edges = BTreeSet::new();
    let mut holes = 0;
    for &face_id in &face_ids {
        let face = &model.faces[face_id];
        holes += face.holes.len();
        for &wire in std::iter::once(&face.outer).chain(&face.holes) {
            for coedge in &model.loops[wire].coedges {
                if !model.edges[coedge.edge].degenerate {
                    edges.insert(coedge.edge);
                    vertices.extend(model.edges[coedge.edge].vertices);
                }
            }
        }
    }
    let adjacency = adjacency_for_faces(model, &face_ids)?;
    let components = component_count(&face_ids, &adjacency);
    let uses = all_uses(model)?;
    let mut shell_edge_uses = vec![0usize; model.edges.len()];
    for r in &uses {
        if r.address.shell == shell {
            shell_edge_uses[r.edge] += 1;
        }
    }
    let boundary_edges = edges
        .iter()
        .filter(|&&edge| shell_edge_uses[edge] != 2)
        .count();
    let chi = vertices.len() as i64 - edges.len() as i64 + face_ids.len() as i64 - holes as i64;
    let genus = (shell_def.closed
        && boundary_edges == 0
        && components == 1
        && holes == 0
        && (2 - chi) % 2 == 0)
        .then_some((2 - chi) / 2);
    Ok(ShellEulerReport {
        shell,
        vertices: vertices.len(),
        edges: edges.len(),
        faces: face_ids.len(),
        hole_loops: holes,
        euler_characteristic: chi,
        connected_components: components,
        boundary_edges,
        genus,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShortEdgeDiagnostic {
    pub edge: usize,
    pub sampled_length_mm: f64,
    pub chord_mm: f64,
    pub samples: usize,
}

/// 8. Detect short edges by bounded arc-length sampling, retaining the chord,
/// sample budget and estimate so callers do not confuse it with an exact length.
pub fn short_edge_diagnostics(
    model: &Model,
    threshold_mm: f64,
    samples: usize,
) -> Result<Vec<ShortEdgeDiagnostic>> {
    check_indices(model)?;
    nonnegative(threshold_mm, "Short-edge threshold")?;
    checked(
        (2..=4096).contains(&samples),
        "Short-edge samples must be in 2..=4096",
    )?;
    let mut result = Vec::new();
    for (edge_id, edge) in model.edges.iter().enumerate() {
        edge.curve.validate()?;
        let length = sampled_curve_length(&edge.curve, samples)?;
        if length <= threshold_mm {
            result.push(ShortEdgeDiagnostic {
                edge: edge_id,
                sampled_length_mm: length,
                chord_mm: point_distance(
                    &model.vertices[edge.vertices[0]].point,
                    &model.vertices[edge.vertices[1]].point,
                )?,
                samples,
            });
        }
    }
    Ok(result)
}

fn sampled_curve_length(curve: &Curve, samples: usize) -> Result<f64> {
    let domain = curve.domain();
    let mut previous = curve.evaluate(domain[0])?.point;
    let mut length = 0.;
    for i in 1..samples {
        let t = (domain[0] + (domain[1] - domain[0]) * i as f64 / (samples - 1) as f64).min(domain[1]);
        let next = curve.evaluate(t)?.point;
        length += point_distance(&previous, &next)?;
        previous = next;
    }
    Ok(length)
}

#[derive(Clone, Debug, PartialEq)]
pub struct UvSliverFace {
    pub face: usize,
    pub signed_outer_area: f64,
    pub absolute_area: f64,
    pub perimeter: f64,
    pub thinness: f64,
    pub reason: &'static str,
}

/// 9. Detect tiny or needle-like UV trims using signed sampled loop area and
/// isoperimetric thinness. The result concerns UV geometry, not certified 3D area.
pub fn uv_sliver_face_diagnostics(
    model: &Model,
    min_area: f64,
    min_thinness: f64,
    samples_per_edge: usize,
) -> Result<Vec<UvSliverFace>> {
    check_indices(model)?;
    nonnegative(min_area, "Minimum UV area")?;
    nonnegative(min_thinness, "Minimum UV thinness")?;
    checked(
        (2..=256).contains(&samples_per_edge),
        "UV samples per edge must be in 2..=256",
    )?;
    let mut result = Vec::new();
    for (face_id, face) in model.faces.iter().enumerate() {
        let outer = uv_loop_polygon(model, face.outer, samples_per_edge)?;
        let area = polygon_area(&outer);
        let perimeter = polygon_perimeter(&outer)?;
        let absolute_area = area.abs();
        let thinness = if perimeter > 0. {
            4. * std::f64::consts::PI * absolute_area / perimeter.powi(2)
        } else {
            0.
        };
        let reason = if absolute_area <= min_area {
            Some("tiny_uv_area")
        } else if thinness < min_thinness {
            Some("sliver_uv_shape")
        } else {
            None
        };
        if let Some(reason) = reason {
            result.push(UvSliverFace {
                face: face_id,
                signed_outer_area: area,
                absolute_area,
                perimeter,
                thinness,
                reason,
            });
        }
    }
    Ok(result)
}

fn uv_loop_polygon(model: &Model, loop_id: usize, samples: usize) -> Result<Vec<[f64; 2]>> {
    let mut points = Vec::new();
    for coedge in &model.loops[loop_id].coedges {
        coedge.pcurve.validate()?;
        checked(
            coedge
                .pcurve
                .control_points
                .first()
                .is_some_and(|p| p.len() == 2),
            "Pcurve must be two-dimensional",
        )?;
        let domain = coedge.pcurve.domain();
        for i in 0..samples {
            let t = (domain[0] + (domain[1] - domain[0]) * i as f64 / (samples - 1) as f64).min(domain[1]);
            let point = coedge.pcurve.evaluate(t)?.point;
            points.push([point[0], point[1]]);
        }
    }
    Ok(points)
}

fn polygon_area(points: &[[f64; 2]]) -> f64 {
    if points.len() < 3 {
        return 0.;
    }
    points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .take(points.len())
        .map(|(a, b)| a[0] * b[1] - b[0] * a[1])
        .sum::<f64>()
        * 0.5
}

fn polygon_perimeter(points: &[[f64; 2]]) -> Result<f64> {
    if points.len() < 2 {
        return Ok(0.);
    }
    points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .take(points.len())
        .try_fold(0., |sum, (a, b)| {
            Ok(sum + ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt())
        })
}

#[derive(Clone, Debug, PartialEq)]
pub struct FreeEdgeGap {
    pub edges: [usize; 2],
    pub endpoint_map: [[usize; 2]; 2],
    pub maximum_gap_mm: f64,
}

/// 10. Pair geometrically close endpoints of distinct free edges. Existing shared
/// vertex identities and zero-gap contacts are excluded from gap candidates.
pub fn free_edge_gap_candidates(
    model: &Model,
    maximum_gap_mm: f64,
    max_candidates: usize,
) -> Result<Vec<FreeEdgeGap>> {
    check_indices(model)?;
    nonnegative(maximum_gap_mm, "Maximum gap")?;
    checked(max_candidates <= 4096, "Gap candidate budget exceeds 4096")?;
    let free: Vec<usize> = edge_manifold_census(model)?
        .into_iter()
        .filter(|e| e.class == EdgeManifoldClass::Free)
        .map(|e| e.edge)
        .collect();
    for v in &model.vertices {
        checked(v.point.iter().all(|c| c.is_finite()), "Point distance is not finite")?;
    }
    if maximum_gap_mm == 0. || free.len() < 2 {
        return Ok(Vec::new());
    }
    let inv_cell = 1. / maximum_gap_mm;
    let mut grid: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    let mut use_grid = free.len() >= 64 && inv_cell.is_finite() && inv_cell > 0.;
    if use_grid {
        for (idx, &edge_id) in free.iter().enumerate() {
            let ea = model.edges[edge_id].vertices;
            let (Some(c0), Some(c1)) = (
                spatial_grid_cell(&model.vertices[ea[0]].point, inv_cell),
                spatial_grid_cell(&model.vertices[ea[1]].point, inv_cell),
            ) else {
                use_grid = false;
                break;
            };
            grid.entry(c0).or_default().push(idx);
            if c1 != c0 {
                grid.entry(c1).or_default().push(idx);
            }
        }
    }
    let mut result = Vec::new();
    let mut candidate_js = Vec::new();
    for (i, &a) in free.iter().enumerate() {
        let ea = model.edges[a].vertices;
        let candidates: Vec<usize> = if use_grid {
            if let Some(base) = spatial_grid_cell(&model.vertices[ea[0]].point, inv_cell) {
                collect_upper_cell_neighbors(&grid, base, i, &mut candidate_js);
            } else {
                candidate_js.clear();
            }
            candidate_js.iter().map(|&j| free[j]).collect()
        } else {
            free[i + 1..].to_vec()
        };
        for b in candidates {
            let eb = model.edges[b].vertices;
            let direct = [
                point_distance(&model.vertices[ea[0]].point, &model.vertices[eb[0]].point)?,
                point_distance(&model.vertices[ea[1]].point, &model.vertices[eb[1]].point)?,
            ];
            let reverse = [
                point_distance(&model.vertices[ea[0]].point, &model.vertices[eb[1]].point)?,
                point_distance(&model.vertices[ea[1]].point, &model.vertices[eb[0]].point)?,
            ];
            let (map, gaps) = if direct.into_iter().sum::<f64>() <= reverse.into_iter().sum() {
                ([[ea[0], eb[0]], [ea[1], eb[1]]], direct)
            } else {
                ([[ea[0], eb[1]], [ea[1], eb[0]]], reverse)
            };
            let maximum = gaps.into_iter().fold(0., f64::max);
            if maximum > 0. && maximum <= maximum_gap_mm && map.iter().all(|pair| pair[0] != pair[1]) {
                result.push(FreeEdgeGap { edges: [a, b], endpoint_map: map, maximum_gap_mm: maximum });
                checked(result.len() <= max_candidates, "Gap candidate budget exhausted")?;
            }
        }
    }
    Ok(result)
}

#[derive(Clone, Debug, PartialEq)]
pub struct CoincidentEdgePair {
    pub edges: [usize; 2],
    pub reversed: bool,
    pub maximum_sample_residual_mm: f64,
    pub samples: usize,
}

/// 11. Detect coincident or overlapping edge geometry under the same normalized
/// parameterization, testing both orientations and retaining the worst residual.
pub fn coincident_edge_candidates(
    model: &Model,
    tolerance_mm: f64,
    samples: usize,
) -> Result<Vec<CoincidentEdgePair>> {
    check_indices(model)?;
    nonnegative(tolerance_mm, "Coincident-edge tolerance")?;
    checked(
        (2..=1024).contains(&samples),
        "Coincident-edge samples must be in 2..=1024",
    )?;
    let non_degenerate_count = model.edges.iter().filter(|e| !e.degenerate).count();
    let mut edge_bounds: Vec<Option<[[f64; 3]; 2]>> = vec![None; model.edges.len()];
    if non_degenerate_count >= 2 {
        for (idx, edge) in model.edges.iter().enumerate() {
            if !edge.degenerate {
                edge.curve.validate()?;
                edge_bounds[idx] =
                    Some(control_points_aabb_3d(edge.curve.control_points.iter())?);
            }
        }
    }
    let tol_sq = tolerance_mm * tolerance_mm;
    let mut result = Vec::new();
    for a in 0..model.edges.len() {
        let Some(box_a) = edge_bounds[a].as_ref() else {
            continue;
        };
        for b in a + 1..model.edges.len() {
            let Some(box_b) = edge_bounds[b].as_ref() else {
                continue;
            };
            if aabb_min_distance_sq(box_a, box_b) > tol_sq {
                continue;
            }
            for reversed in [false, true] {
                if let Some(residual) = edge_sample_residual_bounded(
                    &model.edges[a].curve,
                    &model.edges[b].curve,
                    reversed,
                    samples,
                    tolerance_mm,
                )? {
                    result.push(CoincidentEdgePair {
                        edges: [a, b],
                        reversed,
                        maximum_sample_residual_mm: residual,
                        samples,
                    });
                    break;
                }
            }
        }
    }
    Ok(result)
}

#[derive(Clone, Debug, PartialEq)]
pub struct SeamDiagnostic {
    pub edge: usize,
    pub face: usize,
    pub uses: [CoedgeAddress; 2],
    pub opposite_oriented: bool,
    pub maximum_pcurve_residual_mm: f64,
}

/// 12. Audit same-face seam pairs for opposite effective traversal and compare
/// both independently authored UV lifts against the common 3D edge.
pub fn same_face_seam_diagnostics(
    model: &Model,
    tolerance_mm: f64,
    samples: usize,
) -> Result<Vec<SeamDiagnostic>> {
    check_indices(model)?;
    nonnegative(tolerance_mm, "Seam tolerance")?;
    checked(
        (2..=257).contains(&samples),
        "Seam samples must be in 2..=257",
    )?;
    let uses = all_uses(model)?;
    let mut by_edge: Vec<Vec<&EdgeUseRecord>> = vec![Vec::new(); model.edges.len()];
    for record in &uses {
        by_edge[record.edge].push(record);
    }
    let mut result = Vec::new();
    for (edge_id, edge_uses) in by_edge.iter().enumerate() {
        if edge_uses.len() < 2 {
            continue;
        }
        for i in 0..edge_uses.len() {
            for j in i + 1..edge_uses.len() {
                let a = edge_uses[i];
                let b = edge_uses[j];
                if a.address.face != b.address.face {
                    continue;
                }
                let ra = single_coedge_residual(model, a, tolerance_mm, samples)?;
                let rb = single_coedge_residual(model, b, tolerance_mm, samples)?;
                let maximum = ra.maximum_residual_mm.max(rb.maximum_residual_mm);
                result.push(SeamDiagnostic {
                    edge: edge_id,
                    face: a.address.face,
                    uses: [a.address, b.address],
                    opposite_oriented: a.effective_reversed != b.effective_reversed,
                    maximum_pcurve_residual_mm: maximum,
                });
            }
        }
    }
    Ok(result)
}

#[derive(Clone, Debug, PartialEq)]
pub struct VertexWeldLimits {
    pub maximum_distance_mm: f64,
    pub maximum_cluster_size: usize,
    pub maximum_pairs: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VertexWeldCluster {
    pub representative: usize,
    pub members: Vec<usize>,
    pub diameter_mm: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VertexWeldPlan {
    pub clusters: Vec<VertexWeldCluster>,
    pub candidate_pairs: usize,
    pub execution: &'static str,
}

/// 13. Produce a deterministic, transitively closed, diameter- and size-bounded
/// vertex weld plan. No geometry or identity is changed by planning.
pub fn bounded_vertex_weld_plan(model: &Model, limits: VertexWeldLimits) -> Result<VertexWeldPlan> {
    check_indices(model)?;
    nonnegative(limits.maximum_distance_mm, "Weld distance")?;
    checked(
        limits.maximum_cluster_size >= 2 && limits.maximum_cluster_size <= 64,
        "Weld cluster size must be in 2..=64",
    )?;
    checked(
        limits.maximum_pairs <= 4096,
        "Weld pair budget exceeds 4096",
    )?;
    let mut dsu = DisjointSet::new(model.vertices.len());
    let mut candidate_pairs = 0;
    for v in &model.vertices {
        checked(v.point.iter().all(|c| c.is_finite()), "Point distance is not finite")?;
    }
    let mut record_pair = |a: usize, b: usize| -> Result<()> {
        candidate_pairs += 1;
        checked(candidate_pairs <= limits.maximum_pairs, "Weld pair budget exhausted")?;
        dsu.union(a, b);
        Ok(())
    };
    let n_verts = model.vertices.len();
    if n_verts >= 64 && limits.maximum_distance_mm == 0. {
        let canon = |x: f64| if x == 0. { 0u64 } else { x.to_bits() };
        let mut exact_buckets: HashMap<[u64; 3], Vec<usize>> = HashMap::new();
        for (idx, v) in model.vertices.iter().enumerate() {
            exact_buckets.entry(v.point.map(canon)).or_default().push(idx);
        }
        for bucket in exact_buckets.values().filter(|b| b.len() >= 2) {
            for (i, &a) in bucket.iter().enumerate() {
                for &b in &bucket[i + 1..] {
                    record_pair(a, b)?;
                }
            }
        }
    } else if n_verts >= 64
        && limits.maximum_distance_mm > 0.
        && let Some(grid) = index_vertices_by_cell(
            model.vertices.iter().map(|v| v.point),
            1. / limits.maximum_distance_mm,
        )
    {
        let inv_cell = 1. / limits.maximum_distance_mm;
        let mut neighbors = Vec::new();
        for a in 0..n_verts {
            let cell = spatial_grid_cell(&model.vertices[a].point, inv_cell).unwrap_or([0; 3]);
            collect_upper_cell_neighbors(&grid, cell, a, &mut neighbors);
            for &b in &neighbors {
                if point_distance(&model.vertices[a].point, &model.vertices[b].point)?
                    <= limits.maximum_distance_mm
                {
                    record_pair(a, b)?;
                }
            }
        }
    } else {
        for a in 0..n_verts {
            for b in a + 1..n_verts {
                if point_distance(&model.vertices[a].point, &model.vertices[b].point)?
                    <= limits.maximum_distance_mm
                {
                    record_pair(a, b)?;
                }
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for vertex in 0..model.vertices.len() {
        groups.entry(dsu.find(vertex)).or_default().push(vertex);
    }
    let mut clusters = Vec::new();
    for members in groups.into_values().filter(|g| g.len() > 1) {
        checked(
            members.len() <= limits.maximum_cluster_size,
            "Weld cluster size limit exceeded",
        )?;
        let mut diameter = 0_f64;
        for (i, &a) in members.iter().enumerate() {
            for &b in &members[i + 1..] {
                diameter = diameter.max(point_distance(
                    &model.vertices[a].point,
                    &model.vertices[b].point,
                )?);
            }
        }
        checked(
            diameter <= limits.maximum_distance_mm,
            "Transitive weld cluster exceeds the diameter bound",
        )?;
        clusters.push(VertexWeldCluster {
            representative: members[0],
            members,
            diameter_mm: diameter,
        });
    }
    Ok(VertexWeldPlan {
        clusters,
        candidate_pairs,
        execution: "plan_only; exact-coincident clusters may use apply_verified_vertex_weld",
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct EdgeMergeProposal {
    pub representative: usize,
    pub merged: usize,
    pub reversed: bool,
    pub maximum_residual_mm: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EdgeMergePlan {
    pub proposals: Vec<EdgeMergeProposal>,
    pub rejected: Vec<([usize; 2], &'static str)>,
    pub execution: &'static str,
}

/// 14. Plan edge merges only when coincident curve evidence and endpoint mapping
/// agree under a supplied vertex-weld plan; high-valence or incompatible pairs
/// are explicitly rejected and no edit is performed.
pub fn bounded_edge_merge_plan(
    model: &Model,
    welds: &VertexWeldPlan,
    tolerance_mm: f64,
    samples: usize,
    max_proposals: usize,
) -> Result<EdgeMergePlan> {
    checked(max_proposals <= 1024, "Edge merge budget exceeds 1024")?;
    let mut vertex_map: BTreeMap<usize, usize> = BTreeMap::new();
    for cluster in &welds.clusters {
        for &member in &cluster.members {
            vertex_map.insert(member, cluster.representative);
        }
    }
    let map = |v: usize| vertex_map.get(&v).copied().unwrap_or(v);
    let mut proposals = Vec::new();
    let mut rejected = Vec::new();
    let candidates = coincident_edge_candidates(model, tolerance_mm, samples)?;
    let mut edge_use_counts = vec![0usize; model.edges.len()];
    if !candidates.is_empty() {
        for r in all_uses(model)? {
            edge_use_counts[r.edge] += 1;
        }
    }
    for pair in candidates {
        let a = model.edges[pair.edges[0]].vertices;
        let b = model.edges[pair.edges[1]].vertices;
        let expected = if pair.reversed {
            [map(a[0]), map(a[1])] == [map(b[1]), map(b[0])]
        } else {
            [map(a[0]), map(a[1])] == [map(b[0]), map(b[1])]
        };
        let count = edge_use_counts[pair.edges[0]] + edge_use_counts[pair.edges[1]];
        if !expected {
            rejected.push((pair.edges, "endpoint_identity_mismatch"));
        } else if count > 2 {
            rejected.push((pair.edges, "merge_would_create_nonmanifold_valence"));
        } else {
            proposals.push(EdgeMergeProposal {
                representative: pair.edges[0],
                merged: pair.edges[1],
                reversed: pair.reversed,
                maximum_residual_mm: pair.maximum_sample_residual_mm,
            });
            checked(
                proposals.len() <= max_proposals,
                "Edge merge proposal budget exhausted",
            )?;
        }
    }
    Ok(EdgeMergePlan {
        proposals,
        rejected,
        execution: "plan_only; curve/pcurve rebinding requires a separate certified operation",
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct FaceAdjacency {
    pub face: usize,
    pub neighbor: usize,
    pub shared_edges: Vec<usize>,
}

/// 15. Return an edge-labelled, deduplicated face adjacency graph rather than a
/// bare neighbor list; isolated faces are represented by an empty adjacency set.
pub fn face_adjacency_graph(model: &Model) -> Result<Vec<Vec<FaceAdjacency>>> {
    check_indices(model)?;
    let all: BTreeSet<usize> = (0..model.faces.len()).collect();
    let shared = adjacency_for_faces(model, &all)?;
    Ok(shared
        .into_iter()
        .enumerate()
        .map(|(face, neighbors)| {
            neighbors
                .into_iter()
                .map(|(neighbor, shared_edges)| FaceAdjacency {
                    face,
                    neighbor,
                    shared_edges,
                })
                .collect()
        })
        .collect())
}

fn adjacency_for_faces(
    model: &Model,
    selected: &BTreeSet<usize>,
) -> Result<Vec<BTreeMap<usize, Vec<usize>>>> {
    let mut edge_faces: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for &face_id in selected {
        let face = &model.faces[face_id];
        for &wire in std::iter::once(&face.outer).chain(&face.holes) {
            for coedge in &model.loops[wire].coedges {
                if !model.edges[coedge.edge].degenerate {
                    edge_faces.entry(coedge.edge).or_default().insert(face_id);
                }
            }
        }
    }
    let mut result = vec![BTreeMap::<usize, Vec<usize>>::new(); model.faces.len()];
    for (edge, faces) in edge_faces {
        for &a in &faces {
            for &b in &faces {
                if a != b {
                    result[a].entry(b).or_default().push(edge);
                }
            }
        }
    }
    for neighbors in &mut result {
        for edges in neighbors.values_mut() {
            edges.sort_unstable();
            edges.dedup();
        }
    }
    Ok(result)
}

#[derive(Clone, Debug, PartialEq)]
pub struct FaceComponentReport {
    pub components: Vec<Vec<usize>>,
    pub isolated_faces: Vec<usize>,
}

/// 16. Return the full membership of connected face components and explicitly
/// list isolated faces, using deterministic ascending component order.
pub fn face_component_report(model: &Model) -> Result<FaceComponentReport> {
    check_indices(model)?;
    let all: BTreeSet<usize> = (0..model.faces.len()).collect();
    let adjacency = adjacency_for_faces(model, &all)?;
    let components = graph_components(model.faces.len(), &adjacency);
    let isolated_faces = components
        .iter()
        .filter(|c| c.len() == 1)
        .flatten()
        .copied()
        .collect();
    Ok(FaceComponentReport {
        components,
        isolated_faces,
    })
}

fn graph_components(n: usize, adjacency: &[BTreeMap<usize, Vec<usize>>]) -> Vec<Vec<usize>> {
    let mut visited = vec![false; n];
    let mut result = Vec::new();
    for start in 0..n {
        if visited[start] {
            continue;
        }
        let mut queue = VecDeque::from([start]);
        visited[start] = true;
        let mut component = Vec::new();
        while let Some(face) = queue.pop_front() {
            component.push(face);
            for &next in adjacency[face].keys() {
                if !visited[next] {
                    visited[next] = true;
                    queue.push_back(next);
                }
            }
        }
        component.sort_unstable();
        result.push(component);
    }
    result
}

fn component_count(selected: &BTreeSet<usize>, adjacency: &[BTreeMap<usize, Vec<usize>>]) -> usize {
    let mut unvisited = selected.clone();
    let mut components = 0;
    while let Some(&start) = unvisited.iter().next() {
        components += 1;
        unvisited.remove(&start);
        let mut queue = VecDeque::from([start]);
        while let Some(face) = queue.pop_front() {
            for &next in adjacency[face].keys() {
                if unvisited.remove(&next) {
                    queue.push_back(next);
                }
            }
        }
    }
    components
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShellConnectivityReport {
    pub components: Vec<Vec<usize>>,
    pub shared_shell_pairs: Vec<[usize; 2]>,
    pub body_shell_ownership: Vec<Vec<usize>>,
}

/// 17. Connect shells when their faces share non-degenerate edges, while also
/// reporting body ownership separately so connectivity and material roles differ.
pub fn shell_connectivity_report(model: &Model) -> Result<ShellConnectivityReport> {
    check_indices(model)?;
    let mut edge_shells: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for record in all_uses(model)?
        .into_iter()
        .filter(|r| !model.edges[r.edge].degenerate)
    {
        edge_shells
            .entry(record.edge)
            .or_default()
            .insert(record.address.shell);
    }
    let mut adjacency = vec![BTreeMap::new(); model.shells.len()];
    let mut pairs = BTreeSet::new();
    for shells in edge_shells.values() {
        for &a in shells {
            for &b in shells {
                if a < b {
                    adjacency[a].insert(b, vec![]);
                    adjacency[b].insert(a, vec![]);
                    pairs.insert([a, b]);
                }
            }
        }
    }
    let body_shell_ownership = model
        .bodies
        .iter()
        .map(|b| {
            std::iter::once(b.outer_shell)
                .chain(b.inner_shells.iter().copied())
                .collect()
        })
        .collect();
    Ok(ShellConnectivityReport {
        components: graph_components(model.shells.len(), &adjacency),
        shared_shell_pairs: pairs.into_iter().collect(),
        body_shell_ownership,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub enum BoundaryChain {
    Cycle {
        vertices: Vec<usize>,
        edges: Vec<usize>,
    },
    Open {
        vertices: Vec<usize>,
        edges: Vec<usize>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct BoundaryCycleReport {
    pub chains: Vec<BoundaryChain>,
    pub branch_vertices: Vec<usize>,
}

/// 18. Trace free-edge cycles and open chains. Branching is reported explicitly;
/// no arbitrary traversal through a nonmanifold boundary vertex is presented as a cycle.
pub fn boundary_cycle_report(model: &Model) -> Result<BoundaryCycleReport> {
    let census = edge_manifold_census(model)?;
    let free: BTreeSet<usize> = census
        .into_iter()
        .filter(|e| e.class == EdgeManifoldClass::Free)
        .map(|e| e.edge)
        .collect();
    let mut vertex_edges: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for &edge in &free {
        for &vertex in &model.edges[edge].vertices {
            vertex_edges.entry(vertex).or_default().push(edge);
        }
    }
    let branch_vertices = vertex_edges
        .iter()
        .filter(|(_, edges)| edges.len() > 2)
        .map(|(&v, _)| v)
        .collect();
    let mut visited = BTreeSet::new();
    let mut chains = Vec::new();
    for &start_edge in &free {
        if visited.contains(&start_edge) {
            continue;
        }
        let start_vertex = model.edges[start_edge].vertices[0];
        let mut vertices = vec![start_vertex];
        let mut edges = Vec::new();
        let mut current_vertex = start_vertex;
        let mut current_edge = start_edge;
        let cycle;
        loop {
            if !visited.insert(current_edge) {
                cycle = true;
                break;
            }
            edges.push(current_edge);
            let ends = model.edges[current_edge].vertices;
            let next_vertex = if ends[0] == current_vertex {
                ends[1]
            } else {
                ends[0]
            };
            vertices.push(next_vertex);
            if next_vertex == start_vertex {
                cycle = true;
                break;
            }
            let incident = &vertex_edges[&next_vertex];
            if incident.len() != 2 {
                cycle = false;
                break;
            }
            current_edge = if incident[0] == current_edge {
                incident[1]
            } else {
                incident[0]
            };
            if visited.contains(&current_edge) {
                cycle = false;
                break;
            }
            current_vertex = next_vertex;
        }
        chains.push(if cycle {
            BoundaryChain::Cycle { vertices, edges }
        } else {
            BoundaryChain::Open { vertices, edges }
        });
    }
    Ok(BoundaryCycleReport {
        chains,
        branch_vertices,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct CoincidentFaceSupport {
    pub faces: [usize; 2],
    pub maximum_sample_residual_mm: f64,
    pub samples_per_axis: usize,
    pub same_parameter_domain: bool,
}

/// 19. Detect coincident face *supports* on a bounded common normalized UV grid.
/// Matching supports does not assert equal trims or permission to remove a face.
pub fn coincident_face_support_candidates(
    model: &Model,
    tolerance_mm: f64,
    samples_per_axis: usize,
) -> Result<Vec<CoincidentFaceSupport>> {
    check_indices(model)?;
    nonnegative(tolerance_mm, "Face support tolerance")?;
    checked(
        (2..=64).contains(&samples_per_axis),
        "Face support samples must be in 2..=64",
    )?;
    if model.faces.len() < 2 {
        return Ok(Vec::new());
    }
    let mut domains = Vec::with_capacity(model.faces.len());
    let mut bounds = Vec::with_capacity(model.faces.len());
    for face in &model.faces {
        domains.push(surface_domain(&face.surface)?);
        bounds.push(control_points_aabb_3d(
            face.surface.control_points.iter().flatten(),
        )?);
    }
    let tol_sq = tolerance_mm * tolerance_mm;
    let mut result = Vec::new();
    for a in 0..model.faces.len() {
        for b in a + 1..model.faces.len() {
            if aabb_min_distance_sq(&bounds[a], &bounds[b]) > tol_sq {
                continue;
            }
            if let Some(residual) = surface_sample_residual_bounded(
                &model.faces[a].surface,
                domains[a],
                &model.faces[b].surface,
                domains[b],
                samples_per_axis,
                tolerance_mm,
            )? {
                result.push(CoincidentFaceSupport {
                    faces: [a, b],
                    maximum_sample_residual_mm: residual,
                    samples_per_axis,
                    same_parameter_domain: true,
                });
            }
        }
    }
    Ok(result)
}

#[derive(Clone, Debug, PartialEq)]
pub struct UvTrimViolation {
    pub face: usize,
    pub loop_id: usize,
    pub coedge: usize,
    pub parameter: f64,
    pub uv: [f64; 2],
    pub excursion: [f64; 2],
}

/// 20. Sample pcurves against the actual NURBS domain. Nonperiodic out-of-domain
/// excursions are violations; periodic axes are wrapped before classification.
pub fn uv_trim_validity_diagnostics(
    model: &Model,
    samples_per_edge: usize,
) -> Result<Vec<UvTrimViolation>> {
    check_indices(model)?;
    checked(
        (2..=1024).contains(&samples_per_edge),
        "UV trim samples must be in 2..=1024",
    )?;
    let mut result = Vec::new();
    for (face_id, face) in model.faces.iter().enumerate() {
        let domain = surface_domain(&face.surface)?;
        for &loop_id in std::iter::once(&face.outer).chain(&face.holes) {
            for (coedge_id, coedge) in model.loops[loop_id].coedges.iter().enumerate() {
                coedge.pcurve.validate()?;
                let pd = coedge.pcurve.domain();
                for i in 0..samples_per_edge {
                    let parameter =
                        pd[0] + (pd[1] - pd[0]) * i as f64 / (samples_per_edge - 1) as f64;
                    let uv = coedge.pcurve.evaluate(parameter)?.point;
                    checked(uv.len() == 2, "Pcurve must be two-dimensional")?;
                    let mut excursion = [0.; 2];
                    for axis in 0..2 {
                        let periodic = if axis == 0 {
                            face.surface.periodic_u
                        } else {
                            face.surface.periodic_v
                        };
                        if !periodic && uv[axis] < domain[axis][0] {
                            excursion[axis] = uv[axis] - domain[axis][0];
                        }
                        if !periodic && uv[axis] > domain[axis][1] {
                            excursion[axis] = uv[axis] - domain[axis][1];
                        }
                    }
                    if excursion != [0.; 2] {
                        result.push(UvTrimViolation {
                            face: face_id,
                            loop_id,
                            coedge: coedge_id,
                            parameter,
                            uv: [uv[0], uv[1]],
                            excursion,
                        });
                    }
                }
            }
        }
    }
    Ok(result)
}

#[derive(Clone, Debug, PartialEq)]
pub struct CoedgeResidual {
    pub address: CoedgeAddress,
    pub maximum_residual_mm: f64,
    pub worst_sample: usize,
    pub within_tolerance: bool,
}

/// 21. Measure independent pcurve/surface versus 3D edge residuals, honoring
/// stored independent trim clocks, coedge reversal and periodic UV lifts.
pub fn coedge_geometry_residuals(
    model: &Model,
    tolerance_mm: f64,
    samples: usize,
) -> Result<Vec<CoedgeResidual>> {
    check_indices(model)?;
    nonnegative(tolerance_mm, "Coedge residual tolerance")?;
    checked(
        (2..=1024).contains(&samples),
        "Coedge residual samples must be in 2..=1024",
    )?;
    let uses = all_uses(model)?;
    let mut result = Vec::with_capacity(uses.len());
    for record in &uses {
        result.push(single_coedge_residual(model, record, tolerance_mm, samples)?);
    }
    Ok(result)
}

#[derive(Clone, Debug, PartialEq)]
pub struct SliverRepairPlan {
    pub face: usize,
    pub incident_loops: Vec<usize>,
    pub action: &'static str,
    pub unsafe_reason: &'static str,
}

/// 22. Turn UV sliver evidence into an explicit local review plan. Face removal,
/// hole rebinding and solid role changes are intentionally never applied here.
pub fn plan_uv_sliver_repairs(
    model: &Model,
    min_area: f64,
    min_thinness: f64,
    samples_per_edge: usize,
) -> Result<Vec<SliverRepairPlan>> {
    Ok(uv_sliver_face_diagnostics(model, min_area, min_thinness, samples_per_edge)?.into_iter().map(|sliver| {
        let face = &model.faces[sliver.face];
        SliverRepairPlan { face: sliver.face, incident_loops: std::iter::once(face.outer).chain(face.holes.iter().copied()).collect(),
            action: "review_or_reparameterize_trim_then_revalidate_all_incident_shells",
            unsafe_reason: "sliver evidence alone cannot authorize face deletion, edge collapse, or material-role changes" }
    }).collect())
}

#[derive(Clone, Debug, PartialEq)]
pub struct VerifiedVertexWeld {
    pub model: Model,
    pub welded_clusters: usize,
    pub removed_vertices: usize,
    pub maximum_vertex_motion_mm: f64,
}

/// 23. Apply only exact-coincident clusters from a plan, compact vertex indices,
/// rebuild persistent IDs, and run full model validation before publishing.
/// Positive-motion or geometrically unsafe plans return a typed error unchanged.
pub fn apply_verified_vertex_weld(
    model: &Model,
    plan: &VertexWeldPlan,
) -> Result<VerifiedVertexWeld> {
    check_indices(model)?;
    let mut replacement: BTreeMap<usize, usize> = BTreeMap::new();
    for cluster in &plan.clusters {
        for &member in &cluster.members {
            checked(
                member < model.vertices.len() && cluster.representative < model.vertices.len(),
                "Weld plan vertex is out of range",
            )?;
            if model.vertices[member].point != model.vertices[cluster.representative].point {
                return Err(error(
                    UNSAFE_WELD,
                    "Verified welding currently accepts only exact-coincident vertices",
                ));
            }
            replacement.insert(member, cluster.representative);
        }
    }
    let removed: BTreeSet<usize> = plan
        .clusters
        .iter()
        .flat_map(|c| c.members.iter().copied())
        .filter(|v| !plan.clusters.iter().any(|c| c.representative == *v))
        .collect();
    let mut compact = BTreeMap::new();
    let mut next = 0;
    for old in 0..model.vertices.len() {
        if !removed.contains(&old) {
            compact.insert(old, next);
            next += 1;
        }
    }
    let map = |old: usize| -> Result<usize> {
        let representative = replacement.get(&old).copied().unwrap_or(old);
        compact
            .get(&representative)
            .copied()
            .ok_or_else(|| error(INVALID, "Weld compaction lost a representative"))
    };
    let mut output = model.clone();
    output.vertices = model
        .vertices
        .iter()
        .enumerate()
        .filter(|(i, _)| !removed.contains(i))
        .map(|(_, v)| v.clone())
        .collect();
    for edge in &mut output.edges {
        edge.vertices = [map(edge.vertices[0])?, map(edge.vertices[1])?];
    }
    output.rebuild_topology_ids();
    output.validate().map_err(|e| {
        error(
            FAILED_WELD,
            format!("Welded model failed validation: {}", e.message),
        )
    })?;
    Ok(VerifiedVertexWeld {
        model: output,
        welded_clusters: plan.clusters.len(),
        removed_vertices: removed.len(),
        maximum_vertex_motion_mm: 0.,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct AdaptiveCurveMeasure {
    pub length_mm: f64,
    pub estimated_error_mm: f64,
    pub segments: usize,
    pub refinements: usize,
    pub converged: bool,
}

/// 24. Estimate curve length by nested dyadic polyline refinement. The reported
/// error is the latest Richardson-style refinement difference, not an exact bound.
pub fn adaptive_curve_length(
    curve: &Curve,
    tolerance_mm: f64,
    initial_segments: usize,
    max_refinements: usize,
) -> Result<AdaptiveCurveMeasure> {
    curve.validate()?;
    nonnegative(tolerance_mm, "Length tolerance")?;
    checked(
        initial_segments >= 1 && initial_segments <= 1024,
        "Initial segments must be in 1..=1024",
    )?;
    checked(
        max_refinements <= 12,
        "At most 12 length refinements are supported",
    )?;
    let mut segments = initial_segments;
    let mut previous = sampled_curve_length(curve, segments + 1)?;
    let mut latest_error = f64::INFINITY;
    for refinement in 0..=max_refinements {
        segments = segments
            .checked_mul(2)
            .ok_or_else(|| error(INVALID, "Length segment count overflow"))?;
        let current = sampled_curve_length(curve, segments + 1)?;
        let estimated_error = (current - previous).abs();
        if estimated_error <= tolerance_mm {
            return Ok(AdaptiveCurveMeasure {
                length_mm: current,
                estimated_error_mm: estimated_error,
                segments,
                refinements: refinement,
                converged: true,
            });
        }
        previous = current;
        latest_error = estimated_error;
    }
    Ok(AdaptiveCurveMeasure {
        length_mm: previous,
        estimated_error_mm: latest_error,
        segments,
        refinements: max_refinements,
        converged: false,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointMembershipDiagnostic {
    BoundaryVertex { vertex: usize },
    Inside,
    Outside,
    Unresolved,
}

#[derive(Debug)]
pub struct PointMembershipReport {
    pub classification: PointMembershipDiagnostic,
    pub minimum_vertex_distance_mm: f64,
    pub parity: ray_parity::PointReport,
}

/// 25. Combine explicit boundary-vertex evidence with bounded multi-ray parity.
/// Unresolved rays never become `Outside`; non-vertex boundary contact remains unresolved.
pub fn point_membership_diagnostics(
    model: &Model,
    point: [f64; 3],
    directions: &[[f64; 3]],
    boundary_tolerance_mm: f64,
    tolerance_uv: f64,
    max_cells: usize,
    max_domain_cells: usize,
) -> Result<PointMembershipReport> {
    check_indices(model)?;
    nonnegative(boundary_tolerance_mm, "Boundary tolerance")?;
    let mut nearest = (f64::INFINITY, None);
    for (vertex, value) in model.vertices.iter().enumerate() {
        let distance = point_distance(&value.point, &point)?;
        if distance < nearest.0 {
            nearest = (distance, Some(vertex));
        }
    }
    let boundary = nearest.1.filter(|_| nearest.0 <= boundary_tolerance_mm);
    let parity = ray_parity::classify_point(
        model,
        point,
        directions,
        tolerance_uv,
        max_cells,
        max_domain_cells,
    )?;
    let classification = if let Some(vertex) = boundary {
        PointMembershipDiagnostic::BoundaryVertex { vertex }
    } else {
        match parity.parity {
            Some(true) => PointMembershipDiagnostic::Inside,
            Some(false) => PointMembershipDiagnostic::Outside,
            None => PointMembershipDiagnostic::Unresolved,
        }
    };
    Ok(PointMembershipReport {
        classification,
        minimum_vertex_distance_mm: nearest.0,
        parity,
    })
}
