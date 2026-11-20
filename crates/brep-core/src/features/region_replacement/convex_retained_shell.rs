//! Open shell obtained by installing certified convex-corner cuts in the source faces.
use super::trihedral_rim::PartitionedConvexStops;
use crate::{Coedge, Edge, Face, FaceUse, Loop, Model, Result, Shell, TopoId, Vertex};
use std::collections::BTreeMap;

pub struct ConvexRetainedShell {
    pub model: Model,
    /// Indices in the new model, ordered as the five original cut segments.
    pub cut_edges: Vec<[usize; 5]>,
}

impl PartitionedConvexStops {
    pub fn retained_shell(
        &self,
        shell: usize,
        tolerance_uv: f64,
        max_work: usize,
    ) -> Result<ConvexRetainedShell> {
        let fail = |s| crate::Error::new("BREP_CONVEX_RETAINED_SHELL_UNPROVEN", s);
        let source = &self.model;
        let shell = source
            .shells
            .get(shell)
            .ok_or_else(|| fail("Missing source shell"))?;
        let mut out = Model::empty(source.tolerance_mm)?;
        let mut source_vertices = BTreeMap::new();
        let mut source_edges = BTreeMap::new();
        let mut source_faces = BTreeMap::new();
        let mut faces = Vec::new();
        let mut cut_edges = vec![None; self.face_paths.len()];
        for use_ in &shell.faces {
            let f = &source.faces[use_.face];
            let id = source.1.faces[use_.face];
            let face_index = out.faces.len();
            let outer = out.loops.len();
            if let Some((i, path)) = self
                .face_paths
                .iter()
                .enumerate()
                .find(|(_, p)| p.partitioned_face == id)
            {
                let boundary = self.retained_boundary(i, tolerance_uv, max_work)?;
                if boundary.audit.valid != Some(true) || path.segments.len() != 5 {
                    return Err(fail("Unqualified source-face boundary"));
                }
                let mut edges = [0; 5];
                let mut at = copy_vertex(
                    source,
                    &mut out,
                    &mut source_vertices,
                    path.stop_vertices[0],
                );
                for (j, (curve, _)) in path.segments.iter().enumerate() {
                    let next = if j == 4 {
                        copy_vertex(
                            source,
                            &mut out,
                            &mut source_vertices,
                            path.stop_vertices[1],
                        )
                    } else {
                        let p = curve
                            .control_points
                            .last()
                            .ok_or_else(|| fail("Empty cut curve"))?;
                        let index = out.vertices.len();
                        out.vertices.push(Vertex {
                            point: [p[0], p[1], p[2]],
                        });
                        index
                    };
                    edges[j] = out.edges.len();
                    out.edges.push(Edge {
                        vertices: [at, next],
                        curve: curve.clone(),
                        degenerate: false,
                    });
                    at = next;
                }
                let mut coedges = Vec::new();
                for j in 0..5 {
                    let slot = if boundary.cut_reversed { 4 - j } else { j };
                    coedges.push(Coedge::new(
                        edges[slot],
                        boundary.cut_reversed,
                        boundary.uv[j].clone(),
                    ));
                }
                for co in boundary.original_coedges {
                    coedges.push(copy_use(
                        source,
                        &mut out,
                        &mut source_vertices,
                        &mut source_edges,
                        co,
                    ));
                }
                out.loops.push(Loop { coedges });
                cut_edges[i] = Some(edges);
            } else {
                copy_loop(
                    source,
                    &mut out,
                    &mut source_vertices,
                    &mut source_edges,
                    f.outer,
                );
                source_faces.insert(use_.face, face_index);
            }
            let mut holes = Vec::new();
            for &wire in &f.holes {
                holes.push(out.loops.len());
                copy_loop(
                    source,
                    &mut out,
                    &mut source_vertices,
                    &mut source_edges,
                    wire,
                );
            }
            out.faces.push(Face {
                surface: f.surface.clone(),
                outer,
                holes,
            });
            faces.push(FaceUse {
                face: face_index,
                reversed: use_.reversed,
            });
        }
        let cut_edges = cut_edges
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| fail("Corner paths belong to a different shell"))?;
        out.shells.push(Shell {
            faces,
            closed: false,
        });
        out.rebuild_topology_ids();
        preserve(&source_vertices, &source.1.vertices, &mut out.1.vertices);
        preserve(&source_edges, &source.1.edges, &mut out.1.edges);
        preserve(&source_faces, &source.1.faces, &mut out.1.faces);
        out.validate()?;
        Ok(ConvexRetainedShell {
            model: out,
            cut_edges,
        })
    }
}

fn preserve(mapping: &BTreeMap<usize, usize>, original: &[TopoId], new: &mut [TopoId]) {
    for (&old, &index) in mapping {
        new[index] = original[old];
    }
}

fn copy_vertex(
    source: &Model,
    out: &mut Model,
    map: &mut BTreeMap<usize, usize>,
    id: usize,
) -> usize {
    *map.entry(id).or_insert_with(|| {
        let index = out.vertices.len();
        out.vertices.push(source.vertices[id].clone());
        index
    })
}

fn copy_use(
    source: &Model,
    out: &mut Model,
    vertices: &mut BTreeMap<usize, usize>,
    edges: &mut BTreeMap<usize, usize>,
    mut co: Coedge,
) -> Coedge {
    co.edge = *edges.entry(co.edge).or_insert_with(|| {
        let mut edge = source.edges[co.edge].clone();
        edge.vertices = edge.vertices.map(|v| copy_vertex(source, out, vertices, v));
        let index = out.edges.len();
        out.edges.push(edge);
        index
    });
    co
}

fn copy_loop(
    source: &Model,
    out: &mut Model,
    vertices: &mut BTreeMap<usize, usize>,
    edges: &mut BTreeMap<usize, usize>,
    wire: usize,
) {
    let coedges = source.loops[wire]
        .coedges
        .iter()
        .map(|c| copy_use(source, out, vertices, edges, c.clone()))
        .collect();
    out.loops.push(Loop { coedges });
}

use nurbs_core::{
    curve::Curve,
    curve_surface_agreement,
    surface::{Axis, Surface},
};

fn sew_error(message: &str) -> crate::Error {
    crate::Error::new("BREP_CONVEX_CORNER_SEW_UNPROVEN", message)
}

impl PartitionedConvexStops {
    /// Assemble one topologically closed candidate. Global embedding, material
    /// volume, smoothness and curvature remain separate qualification gates.
    pub fn sew_corner_candidate(
        &self,
        shell: usize,
        panels: &[Surface],
        tolerance_uv: f64,
        max_work: usize,
    ) -> Result<Model> {
        if self.bindings.is_empty() || panels.len() != 2 * self.bindings.len() {
            return Err(sew_error("Missing incident center panels"));
        }
        let sheet = self.retained_shell(shell, tolerance_uv, max_work)?;
        let mut model = sheet.model;
        let old_ids = model.1.clone();
        let mut pool: Vec<usize> = sheet.cut_edges.into_iter().flatten().collect();
        let mut remaining = max_work;
        for binding in &self.bindings {
            append_patch(
                &mut model,
                &mut pool,
                &binding.strip.surface,
                &mut remaining,
            )?;
            append_planar_stop(
                &mut model,
                &mut pool,
                &binding.strip.end_cap,
                &mut remaining,
            )?;
        }
        for patch in panels {
            append_patch(&mut model, &mut pool, patch, &mut remaining)?;
        }
        let mut incidence = vec![Vec::new(); model.edges.len()];
        for used in &model.shells[0].faces {
            let face = &model.faces[used.face];
            for wire in std::iter::once(&face.outer).chain(&face.holes) {
                for co in &model.loops[*wire].coedges {
                    incidence[co.edge].push((used.face, co.reversed ^ used.reversed));
                }
            }
        }
        for (edge, uses) in model.edges.iter().zip(incidence) {
            let valid = if edge.degenerate {
                uses.len() == 1
            } else {
                uses.len() == 2 && uses[0].0 != uses[1].0 && uses[0].1 != uses[1].1
            };
            if !valid {
                return Err(sew_error("Incomplete or inconsistent shell incidence"));
            }
        }
        model.shells[0].closed = true;
        model.bodies.push(crate::Body {
            outer_shell: 0,
            inner_shells: Vec::new(),
        });
        model.rebuild_topology_ids();
        model.1.vertices[..old_ids.vertices.len()].copy_from_slice(&old_ids.vertices);
        model.1.edges[..old_ids.edges.len()].copy_from_slice(&old_ids.edges);
        model.1.faces[..old_ids.faces.len()].copy_from_slice(&old_ids.faces);
        model.validate()?;
        Ok(model)
    }
}

fn append_patch(
    model: &mut Model,
    pool: &mut Vec<usize>,
    s: &Surface,
    remaining: &mut usize,
) -> Result<()> {
    s.validate()?;
    if s.periodic_u
        || s.periodic_v
        || s.control_points[0][0].len() != 3
        || s.knots_u[s.degree_u] != 0.
        || s.knots_v[s.degree_v] != 0.
        || s.knots_u[s.control_points.len()] != 1.
        || s.knots_v[s.control_points[0].len()] != 1.
    {
        return Err(sew_error("Expected a unit-domain corner patch"));
    }
    let corners = [[0., 0.], [1., 0.], [1., 1.], [0., 1.]];
    let sides = [
        (Axis::V, 0., false),
        (Axis::U, 1., false),
        (Axis::V, 1., true),
        (Axis::U, 0., true),
    ];
    let mut wire = Vec::new();
    let mut orientation = None;
    for (j, (axis, t, reverse)) in sides.into_iter().enumerate() {
        let iso = s.iso(axis, t)?;
        let curve = if reverse { iso.reverse()? } else { iso };
        let pc = Curve::from_polyline(vec![corners[j].to_vec(), corners[(j + 1) % 4].to_vec()])?;
        let endpoints = [
            &curve.control_points[0],
            curve.control_points.last().unwrap(),
        ];
        let mut ends = [0; 2];
        for (slot, p) in endpoints.iter().enumerate() {
            let point = [p[0], p[1], p[2]];
            let mut found = None;
            for &e in pool.iter() {
                for v in model.edges[e].vertices {
                    let q = model.vertices[v].point;
                    if (q[0] - p[0]).hypot(q[1] - p[1]).hypot(q[2] - p[2]) <= model.tolerance_mm {
                        if found.is_some_and(|prior| prior != v) {
                            return Err(sew_error("Ambiguous corner vertex"));
                        }
                        found = Some(v);
                    }
                }
            }
            ends[slot] = if slot == 1 && endpoints[0] == endpoints[1] {
                ends[0]
            } else {
                found.unwrap_or_else(|| {
                    let v = model.vertices.len();
                    model.vertices.push(Vertex { point });
                    v
                })
            };
        }
        let degenerate = ends[0] == ends[1];
        if degenerate && curve.control_points.iter().any(|p| p != endpoints[0]) {
            return Err(sew_error("Unproven collapsed patch boundary"));
        }
        let mut found = None;
        if !degenerate {
            for &e in pool.iter() {
                let v = model.edges[e].vertices;
                if v == ends || v == [ends[1], ends[0]] {
                    if found.is_some() {
                        return Err(sew_error("Ambiguous patch boundary"));
                    }
                    found = Some((e, v != ends));
                }
            }
        }
        let (e, rev) = if let Some((e, rev)) = found {
            let mut neighbor = None;
            for used in &model.shells[0].faces {
                for co in &model.loops[model.faces[used.face].outer].coedges {
                    if co.edge == e && neighbor.replace(used.reversed ^ co.reversed).is_some() {
                        return Err(sew_error("Patch edge already has two owners"));
                    }
                }
            }
            let expected = !neighbor.ok_or_else(|| sew_error("Missing adjacent face"))? ^ rev;
            if orientation
                .replace(expected)
                .is_some_and(|old| old != expected)
            {
                return Err(sew_error("Patch orientation conflicts with its neighbors"));
            }
            (e, rev)
        } else {
            let e = model.edges.len();
            model.edges.push(Edge {
                curve,
                vertices: ends,
                degenerate,
            });
            pool.push(e);
            (e, false)
        };
        if *remaining == 0 {
            return Err(sew_error("Patch binding work exhausted"));
        }
        let proof = curve_surface_agreement::verify(
            &model.edges[e].curve,
            &pc,
            s,
            rev,
            model.tolerance_mm,
            (*remaining).min(100000),
        )?;
        *remaining -= proof.cells;
        if proof.status != curve_surface_agreement::Status::WithinTolerance {
            return Err(sew_error(
                "Patch boundary does not follow its shared 3D edge",
            ));
        }
        wire.push(Coedge::new(e, rev, pc));
    }
    let outer = model.loops.len();
    model.loops.push(Loop { coedges: wire });
    let face = model.faces.len();
    model.faces.push(Face {
        surface: s.clone(),
        outer,
        holes: Vec::new(),
    });
    model.shells[0].faces.push(FaceUse {
        face,
        reversed: orientation.ok_or_else(|| sew_error("Disconnected patch"))?,
    });
    Ok(())
}

/// Store the stop on a common dyadic plane. Independent rounding of world
/// coordinates makes even a tiny out-of-plane displacement produce unbounded
/// curvature at a collapsed pole. Integer combinations of two quantized
/// generators retain exact coplanarity; binding still checks each shared edge.
fn append_planar_stop(
    model: &mut Model,
    pool: &mut Vec<usize>,
    cap: &Surface,
    remaining: &mut usize,
) -> Result<()> {
    let apex = &cap.control_points[0][1];
    let rows = &cap.control_points;
    if rows.len() != 6 || rows.iter().any(|row| row.len() != 2 || &row[1] != apex) {
        return Err(sew_error("Expected a quintic collapsed stop"));
    }
    let directions: [[f64; 3]; 2] =
        [0, 5].map(|i| std::array::from_fn(|k| rows[i][0][k] - apex[k]));
    let dot = |a: [f64; 3], b: [f64; 3]| (0..3).map(|k| a[k] * b[k]).sum::<f64>();
    let scale = directions
        .iter()
        .flatten()
        .fold(0.0_f64, |m, x| m.max(x.abs()));
    if !scale.is_finite() || scale == 0. {
        return Err(sew_error("Invalid stop span"));
    }
    let unit = 2.0_f64.powi((scale.log2().floor() as i32).saturating_sub(23).max(-1022));
    let denominator = 67108864.; // 26 coefficient bits
    let basis = directions.map(|dir| dir.map(|x| (x / unit).round() * unit));
    let mut stop = cap.clone();
    let mut coefficients = [0.; 6];
    for (i, row) in stop.control_points.iter_mut().enumerate() {
        let side = usize::from(i >= 3);
        let d = directions[side];
        let displacement = std::array::from_fn(|k| row[0][k] - apex[k]);
        let t = ((dot(displacement, d) / dot(d, d)) * denominator).round() / denominator;
        coefficients[i] = t;
        // Separate the two interior poles from the side ray by one and
        // two coefficient units. This avoids a microscopic fold when the
        // original apex has a coordinate close to a floating-point zero.
        let inset = i.min(5 - i) as f64 / denominator;
        for k in 0..3 {
            row[0][k] = apex[k] + (t * basis[side][k] + inset * basis[1 - side][k]);
            row[1][k] = apex[k];
        }
    }
    if !(coefficients[0] >= coefficients[1]
        && coefficients[1] >= coefficients[2]
        && coefficients[2] > 0.
        && coefficients[3] > 0.
        && coefficients[3] <= coefficients[4]
        && coefficients[4] <= coefficients[5])
        || crate::material_wall_coverage::plane(&stop, 12).0.is_none()
        || !stop_angles_increase(&stop)
    {
        return Err(sew_error(
            "Exact planar stop could not be represented within the available precision",
        ));
    }
    append_patch(model, pool, &stop, remaining)
}

/// On a planar cone D(u) = A(u)*left + B(u)*right. Monotone Bernstein
/// coordinates from (1,0) to (0,1) give A*B'-A'*B > 0 on the open span.
fn stop_angles_increase(stop: &Surface) -> bool {
    use num_rational::BigRational;
    let points = &stop.control_points;
    let apex = &points[0][1];
    for (x, y) in [(0, 1), (1, 2), (2, 0)] {
        let delta = |row: usize, k: usize| {
            BigRational::from_float(points[row][0][k]).unwrap()
                - BigRational::from_float(apex[k]).unwrap()
        };
        let left = [delta(0, x), delta(0, y)];
        let right = [delta(5, x), delta(5, y)];
        let det = |a: &[BigRational; 2], b: &[BigRational; 2]| &a[0] * &b[1] - &a[1] * &b[0];
        let area = det(&left, &right);
        if area == BigRational::from_integer(0.into()) {
            continue;
        }
        let coefficients: Vec<_> = (0..6)
            .map(|i| {
                let p = [delta(i, x), delta(i, y)];
                (det(&p, &right) / &area, det(&left, &p) / &area)
            })
            .collect();
        return coefficients
            .windows(2)
            .all(|ab| ab[0].0 >= ab[1].0 && ab[0].1 <= ab[1].1);
    }
    false
}
