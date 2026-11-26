use super::*;
use brep_topology::{Coedge, Edge, Face, FaceUse, Loop, Shell, Vertex};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub enum TargetVertex {
    Original { vertex: usize, point: [f64; 3] },
    Section { shell: usize, node: SectionNode },
}
#[derive(Clone, Debug)]
pub enum TargetEdge {
    Original {
        edge: usize,
        curve: nurbs_core::curve::Curve,
    },
    Section {
        shell: usize,
        curve: SectionCurve,
    },
}
#[derive(Clone, Debug)]
pub enum TargetProjection {
    Rim(nurbs_core::curve::Curve),
    Section { edge: usize, support: usize },
}
pub type TargetTopology =
    brep_topology::Model<TargetEdge, crate::Surface, TargetProjection, TargetVertex>;

fn inherit_rim(edge: usize, source: &crate::Coedge) -> Result<Coedge<TargetProjection>> {
    let projected = Coedge::new(edge, source.reversed, TargetProjection::Rim(source.pcurve.clone()));
    match source.trim() {
        Some(trim) if source.edge_interval().is_some() => projected.with_edge_interval(trim),
        Some(trim) => projected.with_trim(trim),
        None => Ok(projected),
    }
}

pub(super) fn store(
    source: &Model,
    face: usize,
    sections: &[PlacedSection],
) -> Result<TargetTopology> {
    let carrier = &source.faces[face];
    let mut t = TargetTopology {
        vertices: vec![],
        edges: vec![],
        loops: vec![],
        faces: vec![],
        shells: vec![],
        bodies: vec![],
        tolerance_mm: source.tolerance_mm,
    };
    let mut rim_nodes = BTreeMap::new();
    let mut rim = Vec::new();
    for c in &source.loops[carrier.outer].coedges {
        let e = &source.edges[c.edge];
        let vertices = e.vertices.map(|v| {
            *rim_nodes.entry(v).or_insert_with(|| {
                let id = t.vertices.len();
                t.vertices.push(Vertex {
                    point: TargetVertex::Original {
                        vertex: v,
                        point: source.vertices[v].point,
                    },
                });
                id
            })
        });
        let id = t.edges.len();
        t.edges.push(Edge {
            vertices,
            degenerate: e.degenerate,
            curve: TargetEdge::Original {
                edge: c.edge,
                curve: e.curve.clone(),
            },
        });
        rim.push(inherit_rim(id, c)?);
    }
    t.loops.push(Loop { coedges: rim });
    t.faces.push(Face {
        outer: 0,
        holes: vec![],
        surface: carrier.surface.clone(),
    });
    for placed in sections {
        let shell = placed.source_shell;
        let base_edge = t.edges.len();
        let base_wire = t.loops.len();
        let mut nodes = BTreeMap::new();
        for e in &placed.network.edges {
            let vertices = e.ends.map(|node| {
                *nodes.entry(node).or_insert_with(|| {
                    let id = t.vertices.len();
                    t.vertices.push(Vertex {
                        point: TargetVertex::Section { shell, node },
                    });
                    id
                })
            });
            t.edges.push(Edge {
                vertices,
                degenerate: false,
                curve: TargetEdge::Section {
                    shell,
                    curve: e.curve,
                },
            });
        }
        for w in &placed.network.walks {
            let coedges = w
                .iter()
                .map(|u| {
                    let edge = base_edge + u.edge;
                    Coedge::new(
                        edge,
                        u.reversed,
                        TargetProjection::Section { edge, support: 1 },
                    )
                })
                .collect();
            t.loops.push(Loop { coedges });
        }
        t.faces[0].holes.push(base_wire + placed.exterior);
        for walk in 0..placed.network.walks.len() {
            if walk == placed.exterior || placed.holes.iter().any(|&(_, h)| h == walk) {
                continue;
            }
            let holes = placed
                .holes
                .iter()
                .filter_map(|&(p, h)| (p == walk).then_some(base_wire + h))
                .collect();
            t.faces.push(Face {
                outer: base_wire + walk,
                holes,
                surface: carrier.surface.clone(),
            });
        }
    }
    t.shells.push(Shell {
        closed: false,
        faces: (0..t.faces.len())
            .map(|face| FaceUse {
                face,
                reversed: false,
            })
            .collect(),
    });
    t.validate_topology_with_vertices(|_| Ok(()))?;
    Ok(t)
}

/// Intersection parity relative to the external target region. Every regular
/// section edge changes parity. Include holes when collecting incident faces.
pub(super) fn crossing_parity(t: &TargetTopology) -> Result<Vec<bool>> {
    let mut incidence = vec![[None; 2]; t.edges.len()];
    for (face, f) in t.faces.iter().enumerate() {
        for w in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
            for c in &t.loops[w].coedges {
                if incidence[c.edge][usize::from(c.reversed)]
                    .replace(face)
                    .is_some()
                {
                    return Err(unproven("Repeated directed target edge use"));
                }
            }
        }
    }
    let mut neighbours = vec![Vec::new(); t.faces.len()];
    for (edge, sides) in t.edges.iter().zip(incidence) {
        match &edge.curve {
            TargetEdge::Original { .. }
                if sides.into_iter().flatten().collect::<Vec<_>>() == [0] =>
            {
                ()
            }
            TargetEdge::Section { .. } => {
                let [Some(a), Some(b)] = sides else {
                    return Err(unproven("Incomplete target material boundary"));
                };
                neighbours[a].push(b);
                neighbours[b].push(a);
            }
            _ => {
                return Err(unproven(
                    "Target rim does not belong to the external region",
                ));
            }
        }
    }
    let mut parity = vec![None; t.faces.len()];
    parity[0] = Some(false);
    let mut pending = vec![0];
    while let Some(a) = pending.pop() {
        let expected = !parity[a].unwrap();
        for &b in &neighbours[a] {
            match parity[b] {
                None => {
                    parity[b] = Some(expected);
                    pending.push(b);
                }
                Some(p) if p == expected => (),
                _ => return Err(unproven("Inconsistent target crossing parity")),
            }
        }
    }
    parity
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| unproven("Disconnected target material graph"))
}

/// Replace a face whose boundary remained intact. All adjoining coedges keep
/// using the same inherited world edges. Original shell/body indices survive.
pub(super) fn install(
    source: &Model,
    parent: usize,
    patch: &TargetTopology,
) -> Result<TargetTopology> {
    let mut t = patch.clone();
    let mut vertex_ids = BTreeMap::new();
    let mut edge_ids = BTreeMap::new();
    for (i, v) in t.vertices.iter().enumerate() {
        if let TargetVertex::Original { vertex, .. } = v.point {
            vertex_ids.insert(vertex, i);
        }
    }
    for (i, e) in t.edges.iter().enumerate() {
        if let TargetEdge::Original { edge, .. } = e.curve {
            edge_ids.insert(edge, i);
        }
    }
    let daughters = t.faces.len();
    let mut face_ids = BTreeMap::new();
    for (i, f) in source.faces.iter().enumerate() {
        if i == parent {
            continue;
        }
        let mut wires = Vec::new();
        for wire in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
            let mut coedges = Vec::new();
            for c in &source.loops[wire].coedges {
                let edge = *edge_ids.entry(c.edge).or_insert_with(|| {
                    let original = &source.edges[c.edge];
                    let vertices = original.vertices.map(|old| {
                        *vertex_ids.entry(old).or_insert_with(|| {
                            let id = t.vertices.len();
                            t.vertices.push(Vertex {
                                point: TargetVertex::Original {
                                    vertex: old,
                                    point: source.vertices[old].point,
                                },
                            });
                            id
                        })
                    });
                    let id = t.edges.len();
                    t.edges.push(Edge {
                        vertices,
                        degenerate: original.degenerate,
                        curve: TargetEdge::Original {
                            edge: c.edge,
                            curve: original.curve.clone(),
                        },
                    });
                    id
                });
                coedges.push(inherit_rim(edge, c)?);
            }
            wires.push(t.loops.len());
            t.loops.push(Loop { coedges });
        }
        face_ids.insert(i, t.faces.len());
        t.faces.push(Face {
            surface: f.surface.clone(),
            outer: wires[0],
            holes: wires[1..].to_vec(),
        });
    }
    t.shells.clear();
    for shell in &source.shells {
        let mut faces = Vec::new();
        for u in &shell.faces {
            if u.face == parent {
                faces.extend((0..daughters).map(|face| FaceUse {
                    face,
                    reversed: u.reversed,
                }));
            } else {
                faces.push(FaceUse {
                    face: face_ids[&u.face],
                    reversed: u.reversed,
                });
            }
        }
        t.shells.push(Shell {
            faces,
            closed: shell.closed,
        });
    }
    t.bodies = source.bodies.clone();
    t.validate_topology_with_vertices(|_| Ok(()))?;
    Ok(t)
}

#[cfg(test)]
mod rim_trim_tests {
    use super::*;

    #[test]
    fn target_layout_preserves_the_carrier_rim_interval() {
        let mut model = crate::cuboid([0.; 3], [1.; 3]).unwrap();
        let wire = model.faces[0].outer;
        let original = &mut model.0.loops[wire].coedges[0];
        let [a, b] = original.pcurve.domain();
        let p = original.pcurve.control_points[0].clone();
        let q = original.pcurve.control_points[1].clone();
        for k in 0..2 {
            let delta = q[k] - p[k];
            original.pcurve.control_points[0][k] -= delta;
            original.pcurve.control_points[1][k] += delta;
        }
        // Enlarge the clock and carrier together: the active interval still
        // traces exactly the original face edge.
        original.pcurve.knots = vec![a-(b-a), a-(b-a), b+(b-a), b+(b-a)];
        let trim = brep_topology::CoedgeTrim {
            curve_parameter: model.0.edges[original.edge].curve.domain(),
            pcurve_parameter: [a,b],
            periodic_lift: [[0; 2]; 2],
        };
        *original = original.clone().with_trim(trim).unwrap();
        let topology = store(&model, 0, &[]).unwrap();
        let stored = &topology.loops[topology.faces[0].outer].coedges[0];
        assert_eq!(stored.trim(), Some(trim));
        assert_eq!(stored.edge_interval(), None);
    }
}
