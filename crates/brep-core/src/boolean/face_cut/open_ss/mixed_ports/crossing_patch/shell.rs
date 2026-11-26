use super::*;
use std::collections::BTreeMap;

/// Install this subdivision into the source topology. Original shell and body
/// indices are retained; the four daughter faces occupy indices zero to three.
pub(super) fn install(
    rim: &MixedRimPartition<'_, ss::AxialConicSection>,
    patch: &CrossingTopology,
    source_face: usize,
    shell: usize,
) -> Result<CrossingTopology> {
    let source = rim.model;
    let adjacent = rim.neighbouring_rims(shell)?;
    let mut t = patch.clone();
    let mut vertex_ids = BTreeMap::new();
    for (id, v) in t.vertices.iter().enumerate() {
        if let CrossingVertex::Source { id: old, .. } = v.point {
            vertex_ids.insert(old, id);
        }
    }
    let mut edge_ids = BTreeMap::<usize, Vec<usize>>::new();
    for (id, e) in t.edges.iter().enumerate() {
        if let CrossingEdge::Rim { edge, .. } = &e.curve {
            edge_ids.entry(*edge).or_default().push(id);
        }
    }
    let clock = |e: &Edge<CrossingEdge>| match &e.curve {
        CrossingEdge::Rim { clocks, .. } => clocks[0][0].clone(),
        _ => unreachable!(),
    };
    for ids in edge_ids.values_mut() {
        ids.sort_by_key(|&id| clock(&t.edges[id]));
    }
    let inherited = |domain: [f64; 2]| {
        domain.map(|x| {
            let t = Q::from_float(x).unwrap();
            [t.clone(), t]
        })
    };
    let mut face_ids = BTreeMap::new();
    for (i, f) in source.faces.iter().enumerate() {
        if i == source_face {
            continue;
        }
        let mut loops = Vec::new();
        for wire in std::iter::once(f.outer).chain(f.holes.iter().copied()) {
            let mut coedges = Vec::new();
            for (ci, c) in source.loops[wire].coedges.iter().enumerate() {
                let original = &source.edges[c.edge];
                let ids = edge_ids.entry(c.edge).or_insert_with(|| {
                    let vertices = original.vertices.map(|old| {
                        *vertex_ids.entry(old).or_insert_with(|| {
                            let id = t.vertices.len();
                            t.vertices.push(Vertex {
                                point: CrossingVertex::Source {
                                    id: old,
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
                        curve: CrossingEdge::Rim {
                            edge: c.edge,
                            curve: original.curve.clone(),
                            clocks: inherited(original.curve.domain()),
                        },
                    });
                    vec![id]
                });
                if ids.len() > 1
                    && !adjacent
                        .iter()
                        .any(|n| n.face == i && n.wire == wire && n.coedge == ci)
                {
                    return Err(unproven("Split rim also belongs to a foreign face use"));
                }
                for index in 0..ids.len() {
                    let id = ids[if c.reversed {
                        ids.len() - 1 - index
                    } else {
                        index
                    }];
                    let clocks = if ids.len() == 1 {
                        let mut clocks = inherited(
                            c.trim()
                                .map_or_else(|| c.pcurve.domain(), |t| t.pcurve_parameter),
                        );
                        if c.reversed {
                            clocks.reverse();
                        }
                        clocks
                    } else {
                        let CrossingEdge::Rim { clocks, .. } = &t.edges[id].curve else {
                            unreachable!()
                        };
                        crate::mixed_root_model::restricted_uv_clocks(
                            &original.curve,
                            clocks,
                            c,
                            &f.surface,
                        )?
                    };
                    let mut use_ = Coedge::new(
                        id,
                        c.reversed,
                        CrossingProjection::Source {
                            pcurve: c.pcurve.clone(),
                            clocks,
                        },
                    );
                    if let Some(trim) = c.trim() {
                        use_ = if c.edge_interval().is_some() {
                            use_.with_edge_interval(trim)?
                        } else {
                            use_.with_trim(trim)?
                        };
                    }
                    coedges.push(use_);
                }
            }
            loops.push(t.loops.len());
            t.loops.push(Loop { coedges });
        }
        face_ids.insert(i, t.faces.len());
        t.faces.push(Face {
            surface: f.surface.clone(),
            outer: loops[0],
            holes: loops[1..].to_vec(),
        });
    }
    t.shells.clear();
    for (i, s) in source.shells.iter().enumerate() {
        let mut faces = Vec::new();
        for f in &s.faces {
            if f.face == source_face {
                if i != shell {
                    return Err(unproven("Crossing face is shared by multiple shells"));
                }
                faces.extend((0..4).map(|face| FaceUse {
                    face,
                    reversed: f.reversed,
                }));
            } else {
                faces.push(FaceUse {
                    face: face_ids[&f.face],
                    reversed: f.reversed,
                });
            }
        }
        t.shells.push(Shell {
            faces,
            closed: s.closed,
        });
    }
    t.bodies = source.bodies.clone();
    t.validate_topology_with_vertices(|_| Ok(()))?;
    Ok(t)
}
