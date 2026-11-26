//! Split the original trimmed walls at every transverse section port.
use super::*;

impl QualifiedClosedSolid {
    /// Open wall patches and the ordered section cycles needed to cap them.
    /// Port and section indices refer to arcs flattened in cycle order.
    pub fn ruled_plane_wall_fragments(
        &self,
        plane: &Surface,
        above: bool,
        tolerance: f64,
        max_cells: usize,
    ) -> Result<Option<(Topology, Vec<PlaneSectionCycle>)>> {
        let Some(cycles) = self.ruled_plane_section_cycles(plane, tolerance, max_cells)? else {
            return Ok(None);
        };
        let Some(axis) = (0..3).find(|&k| {
            plane
                .control_points
                .iter()
                .flatten()
                .all(|p| p[k] == plane.control_points[0][0][k])
        }) else {
            return Ok(None);
        };
        let level = plane.control_points[0][0][axis];
        let range = if above {
            [level, f64::INFINITY]
        } else {
            [f64::NEG_INFINITY, level]
        };
        Ok(self
            .section_wall_fragments(&[(axis, range)], &cycles)?
            .map(|walls| (walls, cycles)))
    }

    pub(super) fn section_wall_fragments(
        &self,
        cuts: &[(usize, [f64; 2])],
        cycles: &[PlaneSectionCycle],
    ) -> Result<Option<Topology>> {
        let retained = |p: &[f64]| cuts.iter().all(|&(k, [lo, hi])| lo < p[k] && p[k] < hi);
        let m = self.model();
        if m.shells.len() != 1 || m.bodies.len() != 1 {
            return Ok(None);
        }
        let mut out = Topology {
            vertices: vec![],
            edges: vec![],
            loops: vec![],
            faces: vec![],
            shells: vec![],
            bodies: vec![],
            tolerance_mm: m.tolerance_mm,
        };
        let mut original = vec![None; m.vertices.len()];
        for (i, v) in m.vertices.iter().enumerate() {
            if cuts.iter().any(|&(k, range)| range.contains(&v.point[k])) {
                return Ok(None);
            }
            if retained(&v.point) {
                original[i] = Some(out.vertices.len());
                out.vertices.push(topo::Vertex {
                    point: PlaneCutVertex::Original(i),
                });
            }
        }
        if cycles.is_empty() || m.edges.iter().any(|e| e.degenerate) {
            return Ok(None);
        }
        let first = out.vertices.len();
        let arcs: Vec<_> = cycles.iter().flat_map(|c| &c.arcs).collect();
        let mut roots = vec![Vec::new(); m.edges.len()];
        for (id, arc) in arcs.iter().enumerate() {
            roots[arc.start.edge].push((first + id, &arc.start));
            out.vertices.push(topo::Vertex {
                point: PlaneCutVertex::Port(id),
            });
        }
        let Some(pieces) = split_source_edges(m, &original, &mut roots, &mut out)? else {
            return Ok(None);
        };
        let mut face_arcs = vec![Vec::new(); m.faces.len()];
        let mut base = 0;
        for cycle in cycles {
            for (i, arc) in cycle.arcs.iter().enumerate() {
                let id = base + i;
                face_arcs[arc.face].push((id, out.edges.len()));
                out.edges.push(topo::Edge {
                    vertices: [first + id, first + base + (i + 1) % cycle.arcs.len()],
                    degenerate: false,
                    curve: PlaneCutEdge::Section(id),
                });
            }
            base += cycle.arcs.len();
        }
        let mut uses = Vec::new();
        for usage in &m.shells[0].faces {
            let f = &m.faces[usage.face];
            if !f.holes.is_empty() {
                let controls = || f.surface.control_points.iter().flatten();
                if cuts.iter().any(|&(k, [lo, hi])| {
                    controls().all(|p| p[k] < lo) || controls().all(|p| p[k] > hi)
                }) {
                    continue;
                }
                if !controls().all(|p| retained(p)) || !face_arcs[usage.face].is_empty() {
                    return Ok(None);
                }
                let outer = out.loops.len();
                for &wire in std::iter::once(&f.outer).chain(&f.holes) {
                    let mut coedges = Vec::new();
                    for (i, c) in m.loops[wire].coedges.iter().enumerate() {
                        let [edge] = pieces[c.edge].as_slice() else {
                            return Ok(None);
                        };
                        coedges.push(topo::Coedge::new(
                            *edge,
                            c.reversed,
                            PlaneCutPcurve::Original { wire, usage: i },
                        ));
                    }
                    out.loops.push(topo::Loop { coedges });
                }
                uses.push(topo::FaceUse {
                    face: out.faces.len(),
                    reversed: usage.reversed,
                });
                out.faces.push(topo::Face {
                    surface: f.surface.clone(),
                    outer,
                    holes: (outer + 1..out.loops.len()).collect(),
                });
                continue;
            }
            let mut wire = Vec::new();
            for (i, c) in m.loops[f.outer].coedges.iter().enumerate() {
                if c.trim().is_some() {
                    return Ok(None);
                }
                for &edge in &pieces[c.edge] {
                    wire.push(topo::Coedge::new(
                        edge,
                        c.reversed,
                        PlaneCutPcurve::Original {
                            wire: f.outer,
                            usage: i,
                        },
                    ));
                }
            }
            for &(arc, edge) in &face_arcs[usage.face] {
                let end_on_wall = |v| wire.iter().any(|c| ports(&out.edges, c)[1] == v);
                let [a, b] = out.edges[edge].vertices.map(end_on_wall);
                if a == b {
                    return Ok(None);
                }
                wire.push(topo::Coedge::new(
                    edge,
                    b,
                    PlaneCutPcurve::Wall { arc, reversed: b },
                ));
            }
            while let Some(start) = wire.pop() {
                let [first, mut end] = ports(&out.edges, &start);
                let mut boundary = vec![start];
                while end != first {
                    let mut matches = wire
                        .iter()
                        .enumerate()
                        .filter(|(_, c)| ports(&out.edges, c)[0] == end);
                    let Some((j, _)) = matches.next() else {
                        return Ok(None);
                    };
                    if matches.next().is_some() {
                        return Ok(None);
                    }
                    let c = wire.swap_remove(j);
                    end = ports(&out.edges, &c)[1];
                    boundary.push(c);
                }
                uses.push(topo::FaceUse {
                    face: out.faces.len(),
                    reversed: usage.reversed,
                });
                out.faces.push(topo::Face {
                    surface: f.surface.clone(),
                    outer: out.loops.len(),
                    holes: vec![],
                });
                out.loops.push(topo::Loop { coedges: boundary });
            }
        }
        // The section edges have only one incident wall until caps are attached.
        group_shells(&mut out, &uses, false);
        out.validate_topology_with_vertices(|_| Ok(()))?;
        Ok(Some(out))
    }
}

pub(super) fn split_source_edges(
    m: &Model,
    original: &[Option<usize>],
    roots: &mut [Vec<(usize, &PlaneSectionPort)>],
    out: &mut Topology,
) -> Result<Option<Vec<Vec<usize>>>> {
    let mut pieces = vec![Vec::new(); m.edges.len()];
    for (i, e) in m.edges.iter().enumerate() {
        let ids = &mut roots[i];
        ids.sort_by(|a, b| {
            a.1.clock.isolating_interval()[0].cmp(&b.1.clock.isolating_interval()[0])
        });
        if ids
            .windows(2)
            .any(|p| p[0].1.clock.isolating_interval()[1] >= p[1].1.clock.isolating_interval()[0])
        {
            return Ok(None);
        }
        if !ids.is_empty() {
            let start = &m.vertices[e.vertices[0]].point;
            if e.curve.control_points[0].as_slice() != start {
                if e.curve.control_points.last().unwrap().as_slice() != start {
                    return Ok(None);
                }
                ids.reverse();
            }
        }
        let [mut previous, last] = e.vertices.map(|v| original[v]);
        let mut inside = previous.is_some();
        for next in ids.iter().map(|&(id, _)| Some(id)).chain([last]) {
            if inside {
                let (Some(a), Some(b)) = (previous, next) else {
                    return Ok(None);
                };
                pieces[i].push(out.edges.len());
                out.edges.push(topo::Edge {
                    vertices: [a, b],
                    degenerate: e.degenerate,
                    curve: PlaneCutEdge::Original(i),
                });
            }
            previous = next;
            inside = !inside;
        }
        if inside == last.is_some() {
            return Ok(None);
        }
    }
    Ok(Some(pieces))
}

pub(super) fn group_shells(out: &mut Topology, uses: &[topo::FaceUse], closed: bool) {
    let mut incident = vec![Vec::new(); out.edges.len()];
    let face_edges = |id: usize| {
        let f = &out.faces[id];
        std::iter::once(&f.outer)
            .chain(&f.holes)
            .flat_map(|&wire| &out.loops[wire].coedges)
    };
    for u in uses {
        for c in face_edges(u.face) {
            incident[c.edge].push(u.face);
        }
    }
    let mut visited = vec![false; uses.len()];
    for i in 0..uses.len() {
        if visited[i] {
            continue;
        }
        visited[i] = true;
        let mut stack = vec![i];
        let mut faces = Vec::new();
        while let Some(id) = stack.pop() {
            faces.push(uses[id].clone());
            for c in face_edges(id) {
                for &adjacent in &incident[c.edge] {
                    if !visited[adjacent] {
                        visited[adjacent] = true;
                        stack.push(adjacent);
                    }
                }
            }
        }
        out.shells.push(topo::Shell { faces, closed });
    }
}
