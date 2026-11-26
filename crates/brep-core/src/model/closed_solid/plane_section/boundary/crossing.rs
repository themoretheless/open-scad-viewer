//! Sew clipped source-wall arcs and both uses of a cap/cap material edge.
use super::super::{SectionLineNetwork as Network, SectionTraceVertex as V, SectionWireEdge as W};
use super::*;

impl QualifiedClosedSolid {
    /// Closed shells and their defining algebraic traces and common-line endpoints.
    pub fn crossed_plane_boundary(
        &self,
        planes: [&Surface; 2],
        above: [bool; 2],
        tolerance: f64,
        cells: usize,
    ) -> Result<Option<(Topology, Network)>> {
        let Some(net) = self.section_line_network(planes, tolerance, cells)? else {
            return Ok(None);
        };
        if net.segments.is_empty() {
            return Ok(None);
        }
        let Some(w) = net.trimmed_cap_wires(above) else {
            return Ok(None);
        };
        let m = self.model();
        if m.bodies.len() != 1
            || m.shells.len() != 1
            || m.faces.iter().any(|f| !f.holes.is_empty())
            || m.edges.iter().any(|e| e.degenerate)
        {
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
        let mut originals = vec![None; m.vertices.len()];
        let axes = net.coordinate_axes();
        let levels = net.coordinate_levels();
        for (id, v) in m.vertices.iter().enumerate() {
            if (0..2).any(|i| v.point[axes[i]] == levels[i]) {
                return Ok(None);
            }
            if (0..2).all(|i| (v.point[axes[i]] > levels[i]) == above[i]) {
                originals[id] = Some(out.vertices.len());
                out.vertices.push(topo::Vertex {
                    point: PlaneCutVertex::Original(id),
                });
            }
        }
        let mut roots = vec![Vec::new(); m.edges.len()];
        let mut vertices = BTreeMap::new();
        let mut arc_ids = BTreeMap::new();
        for (plane, group) in net.cycles.iter().enumerate() {
            for (cycle, c) in group.iter().enumerate() {
                for (port, a) in c.arcs.iter().enumerate() {
                    arc_ids.insert((plane, cycle, port), arc_ids.len());
                    let [lo, hi] = a.start.root.position_bounds[axes[1 - plane]];
                    if lo <= levels[1 - plane] && levels[1 - plane] <= hi {
                        return Ok(None);
                    }
                    if (lo > levels[1 - plane]) != above[1 - plane] {
                        continue;
                    }
                    let id = out.vertices.len();
                    roots[a.start.edge].push((id, &a.start));
                    vertices.insert(V::SourcePort { plane, cycle, port }, id);
                    out.vertices.push(topo::Vertex {
                        point: PlaneCutVertex::Port(arc_ids[&(plane, cycle, port)]),
                    });
                }
            }
        }
        for segment in 0..net.segments.len() {
            for end in 0..2 {
                vertices.insert(V::CommonLine { segment, end }, out.vertices.len());
                out.vertices.push(topo::Vertex {
                    point: PlaneCutVertex::LineEnd { segment, end },
                });
            }
        }
        let Some(pieces) = walls::split_source_edges(m, &originals, &mut roots, &mut out)? else {
            return Ok(None);
        };
        let first_trace = out.edges.len();
        let mut source_uses = vec![Vec::new(); m.faces.len()];
        for t in &w.traces {
            let arc = arc_ids[&(t.plane, t.cycle, t.arc)];
            let [Some(a), Some(b)] = t.vertices.map(|v| vertices.get(&v).copied()) else {
                return Ok(None);
            };
            source_uses[net.cycles[t.plane][t.cycle].arcs[t.arc].face].push(out.edges.len());
            out.edges.push(topo::Edge {
                vertices: [a, b],
                curve: PlaneCutEdge::Section(arc),
                degenerate: false,
            });
        }
        let first_line = out.edges.len();
        for segment in 0..net.segments.len() {
            out.edges.push(topo::Edge {
                vertices: [0, 1].map(|end| vertices[&V::CommonLine { segment, end }]),
                curve: PlaneCutEdge::CommonLine(segment),
                degenerate: false,
            });
        }
        let mut faces = Vec::new();
        let mut wall_orientation = BTreeMap::new();
        for u in &m.shells[0].faces {
            let f = &m.faces[u.face];
            let mut original = BTreeMap::new();
            let mut edges = source_uses[u.face].clone();
            for (usage, c) in m.loops[f.outer].coedges.iter().enumerate() {
                if c.trim().is_some() {
                    return Ok(None);
                }
                for &edge in &pieces[c.edge] {
                    original.insert(edge, (usage, c.reversed));
                    edges.push(edge);
                }
            }
            let mut incident = BTreeMap::<usize, Vec<usize>>::new();
            for &e in &edges {
                for v in out.edges[e].vertices {
                    incident.entry(v).or_default().push(e);
                }
            }
            if incident.values().any(|v| v.len() != 2) {
                return Ok(None);
            }
            let mut used = BTreeSet::new();
            for &start in &edges {
                if used.contains(&start) {
                    continue;
                }
                let mut wire = Vec::new();
                let mut edge = start;
                let first = out.edges[start].vertices[0];
                let mut at = first;
                let mut flip = None;
                loop {
                    if !used.insert(edge) {
                        return Ok(None);
                    }
                    let [a, b] = out.edges[edge].vertices;
                    let rev = at != a;
                    if let Some(&(_, r)) = original.get(&edge) {
                        if flip.replace(r ^ rev).is_some_and(|old| old != (r ^ rev)) {
                            return Ok(None);
                        }
                    }
                    wire.push((edge, rev));
                    at = if rev { a } else { b };
                    if at == first {
                        break;
                    }
                    let n = &incident[&at];
                    edge = if n[0] == edge { n[1] } else { n[0] };
                }
                let Some(flip) = flip else { return Ok(None) };
                if flip {
                    wire.reverse();
                }
                let mut coedges = Vec::new();
                for (edge, r) in wire {
                    let rev = r ^ flip;
                    let pc = if let Some(&(usage, _)) = original.get(&edge) {
                        PlaneCutPcurve::Original {
                            wire: f.outer,
                            usage,
                        }
                    } else if let PlaneCutEdge::Section(arc) = out.edges[edge].curve {
                        wall_orientation.insert(edge, rev ^ u.reversed);
                        PlaneCutPcurve::Wall { arc, reversed: rev }
                    } else {
                        return Ok(None);
                    };
                    coedges.push(topo::Coedge::new(edge, rev, pc));
                }
                faces.push(topo::FaceUse {
                    face: out.faces.len(),
                    reversed: u.reversed,
                });
                out.faces.push(topo::Face {
                    surface: f.surface.clone(),
                    outer: out.loops.len(),
                    holes: vec![],
                });
                out.loops.push(topo::Loop { coedges });
            }
        }
        for (i, group) in w.wires.iter().enumerate() {
            let s = planes[i];
            let p = &s.control_points[0][0];
            let u = &s.control_points.last().unwrap()[0];
            let v = s.control_points[0].last().unwrap();
            let (j, k) = ((axes[i] + 1) % 3, (axes[i] + 2) % 3);
            let positive = if u[j] != p[j] && v[k] != p[k] {
                (u[j] > p[j]) == (v[k] > p[k])
            } else if u[k] != p[k] && v[j] != p[j] {
                (u[k] > p[k]) != (v[j] > p[j])
            } else {
                return Ok(None);
            };
            let reversed = positive == above[i];
            let mut ports = Vec::new();
            let mut bounds = Vec::new();
            let mut loops = Vec::new();
            for candidate in group {
                let mut corners = Vec::new();
                let mut spans = Vec::new();
                for &(e, r) in candidate {
                    let (v, b) = match e {
                        W::Trace(t) => {
                            let tr = &w.traces[t];
                            let a = &net.cycles[i][tr.cycle].arcs[tr.arc];
                            (tr.vertices[usize::from(r)], caps::arc_bounds(self, a)?)
                        }
                        W::CommonLine(segment) => {
                            let [a, b] = net.segments[segment].each_ref().map(|p| p.endpoint.world);
                            (
                                V::CommonLine {
                                    segment,
                                    end: usize::from(r),
                                },
                                std::array::from_fn(|k| {
                                    [a[k][0].min(b[k][0]), a[k][1].max(b[k][1])]
                                }),
                            )
                        }
                    };
                    corners.push(match v {
                        V::SourcePort { plane, cycle, port } => {
                            net.cycles[plane][cycle].arcs[port]
                                .start
                                .root
                                .position_bounds
                        }
                        V::CommonLine { segment, end } => net.segments[segment][end].endpoint.world,
                    });
                    spans.push(b);
                }
                ports.push(corners);
                bounds.push(spans);
                let mut wire = candidate.clone();
                let mut flip = None;
                for &(edge, r) in &wire {
                    if let W::Trace(t) = edge {
                        let Some(wall) = wall_orientation.get(&(first_trace + t)) else {
                            return Ok(None);
                        };
                        let invert = !(*wall ^ r ^ reversed);
                        if flip.replace(invert).is_some_and(|old| old != invert) {
                            return Ok(None);
                        }
                    }
                }
                let Some(flip) = flip else { return Ok(None) };
                if flip {
                    wire.reverse();
                }
                let mut coedges = Vec::new();
                for (e, r) in wire {
                    let rev = r ^ flip;
                    let (edge, pc) = match e {
                        W::Trace(t) => {
                            let edge = first_trace + t;
                            let PlaneCutEdge::Section(arc) = out.edges[edge].curve else {
                                return Ok(None);
                            };
                            (edge, PlaneCutPcurve::Cap { arc, reversed: rev })
                        }
                        W::CommonLine(segment) => (
                            first_line + segment,
                            PlaneCutPcurve::Line {
                                segment,
                                reversed: rev,
                            },
                        ),
                    };
                    coedges.push(topo::Coedge::new(edge, rev, pc));
                }
                loops.push(out.loops.len());
                out.loops.push(topo::Loop { coedges });
            }
            let Some(parents) = caps::loop_nesting(&ports, &bounds, j, k, cells) else {
                return Ok(None);
            };
            for (id, outer) in loops.iter().enumerate() {
                if parents[id].len() % 2 != 0 {
                    continue;
                }
                let holes = (0..loops.len())
                    .filter(|&n| {
                        parents[n].len() == parents[id].len() + 1 && parents[n].contains(&id)
                    })
                    .map(|n| loops[n])
                    .collect();
                faces.push(topo::FaceUse {
                    face: out.faces.len(),
                    reversed,
                });
                out.faces.push(topo::Face {
                    surface: s.clone(),
                    outer: *outer,
                    holes,
                });
            }
        }
        walls::group_shells(&mut out, &faces, true);
        for outer_shell in 0..out.shells.len() {
            out.bodies.push(topo::Body {
                outer_shell,
                inner_shells: vec![],
            });
        }
        out.validate_topology_with_vertices(|_| Ok(()))?;
        Ok(Some((out, net)))
    }
}
