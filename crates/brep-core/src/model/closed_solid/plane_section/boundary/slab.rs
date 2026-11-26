//! Restrict the original edges to the interval between two parallel caps.
//! Build the retained face loops from their oriented source and section uses.
use super::*;

pub(super) fn join(
    mut lower: PlaneCutBoundary,
    upper: PlaneCutBoundary,
) -> Result<Option<PlaneCutBoundary>> {
    let m = lower.source.model();
    let k = lower.axis;
    let cuts = [&lower, &upper];
    let n = lower.cycle.arcs.len();
    let mut t = Topology {
        vertices: vec![],
        edges: vec![],
        loops: vec![],
        faces: vec![],
        shells: vec![],
        bodies: vec![],
        tolerance_mm: m.tolerance_mm,
    };
    let mut walls = BTreeMap::<usize, Vec<topo::Coedge<PlaneCutPcurve>>>::new();
    let mut ends = BTreeMap::<usize, Vec<usize>>::new();
    let mut uses = Vec::new();
    for (side, cut) in cuts.iter().enumerate() {
        let cap = cut.topology.faces.last().unwrap();
        let cap_use = cut.topology.shells[0].faces.last().unwrap();
        let mut wire = Vec::new();
        for c in &cut.topology.loops[cap.outer].coedges {
            let PlaneCutPcurve::Cap { arc, reversed } = c.pcurve else {
                return Ok(None);
            };
            let arc = arc + side * n;
            wire.push(topo::Coedge::new(
                arc,
                reversed,
                PlaneCutPcurve::Cap { arc, reversed },
            ));
        }
        for (i, arc) in cut.cycle.arcs.iter().enumerate() {
            let id = side * n + i;
            ends.entry(arc.start.edge).or_default().push(id);
            t.vertices.push(topo::Vertex {
                point: PlaneCutVertex::Port(id),
            });
            t.edges.push(topo::Edge {
                vertices: [id, side * n + (i + 1) % cut.cycle.arcs.len()],
                degenerate: false,
                curve: PlaneCutEdge::Section(id),
            });
            let Some(c) = wire.iter().find(|c| c.edge == id) else {
                return Ok(None);
            };
            let Some(original) = m.shells[0].faces.iter().find(|u| u.face == arc.face) else {
                return Ok(None);
            };
            let reversed = !(c.reversed ^ cap_use.reversed ^ original.reversed);
            walls.entry(arc.face).or_default().push(topo::Coedge::new(
                id,
                reversed,
                PlaneCutPcurve::Wall { arc: id, reversed },
            ));
        }
        uses.push(topo::FaceUse {
            face: t.faces.len(),
            reversed: cap_use.reversed,
        });
        t.faces.push(topo::Face {
            surface: cap.surface.clone(),
            outer: t.loops.len(),
            holes: vec![],
        });
        t.loops.push(topo::Loop { coedges: wire });
    }
    let mut vertices = vec![None; m.vertices.len()];
    for (i, v) in m.vertices.iter().enumerate() {
        if lower.level < v.point[k] && v.point[k] < upper.level {
            vertices[i] = Some(t.vertices.len());
            t.vertices.push(topo::Vertex {
                point: PlaneCutVertex::Original(i),
            });
        }
    }
    let mut connectors = BTreeMap::new();
    for (edge, e) in m.edges.iter().enumerate() {
        let [start, end] = e.vertices.map(|v| vertices[v]);
        let mut retained = Vec::new();
        retained.extend(start);
        if let Some(ids) = ends.get(&edge) {
            match ids.as_slice() {
                &[a, b] => {
                    let interval = |id: usize| {
                        let arc = if id < n {
                            &lower.cycle.arcs[id]
                        } else {
                            &upper.cycle.arcs[id - n]
                        };
                        arc.start.clock.isolating_interval()
                    };
                    let first = interval(a);
                    let second = interval(b);
                    if first[1] < second[0] {
                        retained.extend([a, b]);
                    } else if second[1] < first[0] {
                        retained.extend([b, a]);
                    } else {
                        return Ok(None);
                    }
                }
                &[a] => retained.push(a),
                _ => return Ok(None),
            }
        }
        retained.extend(end);
        if retained.is_empty() {
            continue;
        }
        let Ok(vertices) = retained.try_into() else {
            return Ok(None);
        };
        connectors.insert(edge, t.edges.len());
        t.edges.push(topo::Edge {
            vertices,
            degenerate: e.degenerate,
            curve: PlaneCutEdge::Original(edge),
        });
    }
    for original in &m.shells[0].faces {
        let face = original.face;
        let mut boundary = walls.remove(&face).unwrap_or_default();
        let f = &m.faces[face];
        for (usage, c) in m.loops[f.outer].coedges.iter().enumerate() {
            if let Some(&edge) = connectors.get(&c.edge) {
                boundary.push(topo::Coedge::new(
                    edge,
                    c.reversed,
                    PlaneCutPcurve::Original {
                        wire: f.outer,
                        usage,
                    },
                ));
            }
        }
        if boundary.is_empty() {
            continue;
        }
        for i in 1..boundary.len() {
            let end = ports(&t.edges, &boundary[i - 1])[1];
            let Some((j, _)) = boundary[i..]
                .iter()
                .enumerate()
                .filter(|(_, c)| ports(&t.edges, c)[0] == end)
                .min_by_key(|(_, c)| !t.edges[c.edge].degenerate)
            else {
                return Ok(None);
            };
            boundary.swap(i, i + j);
        }
        if ports(&t.edges, boundary.last().unwrap())[1] != ports(&t.edges, &boundary[0])[0] {
            return Ok(None);
        }
        uses.push(topo::FaceUse {
            face: t.faces.len(),
            reversed: original.reversed,
        });
        t.faces.push(topo::Face {
            surface: f.surface.clone(),
            outer: t.loops.len(),
            holes: vec![],
        });
        t.loops.push(topo::Loop { coedges: boundary });
    }
    t.shells.push(topo::Shell {
        faces: uses,
        closed: true,
    });
    t.bodies.push(topo::Body {
        outer_shell: 0,
        inner_shells: vec![],
    });
    t.validate_topology_with_vertices(|_| Ok(()))?;
    lower.topology = t;
    lower.upper = Some((upper.level, upper.cycle));
    Ok(Some(lower))
}
