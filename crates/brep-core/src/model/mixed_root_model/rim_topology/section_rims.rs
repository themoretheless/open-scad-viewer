//! Materialize the shared rim of independent face cuts in the original shell.
use super::*;
use crate::face_cut::{PlacedSection, ShellPathGeometry};
use brep_topology::{Coedge, Edge, Vertex};
use std::collections::BTreeMap;

pub(crate) fn store_section_rims(
    source: &crate::closed_solid::QualifiedClosedSolid,
    sections: &[PlacedSection],
    cut_walls: bool,
    cut_ovals: bool,
) -> Result<(MixedBrep, crate::face_cut::source_partition::SectionChains)> {
    use crate::face_cut::SectionCurve;
    let mut chains = BTreeMap::new();
    let model = source.model();
    let mut t = MixedBrep::from_closed_solid(source)?.topology;
    let mut walls = Vec::new();
    let mut split = BTreeMap::new();
    for placed in sections {
        let section = &placed.section;
        let mut roots = BTreeMap::new();
        for (path_id,path) in section.paths.iter().enumerate() {
            if let ShellPathGeometry::Charts(charts) = &path.path {
                let edges = charts.root_edges(Default::default())?;
                let first = edges
                    .first()
                    .ok_or_else(|| unproved("Empty section path"))?;
                let last = edges.last().unwrap();
                for (rim, point) in path.rim_edges.into_iter().zip([first.start(), last.end()]) {
                    roots
                        .entry(rim)
                        .or_insert_with(Vec::new)
                        .push(point.point().clone());
                }
                let mut ovals = section
                    .interior_wires
                    .iter()
                    .enumerate().filter(|(_, (f, _))| *f == path.face);
                let oval = ovals.next();
                if cut_walls && (oval.is_none() || cut_ovals) {
                    if ovals.next().is_some() {
                        return Err(unproved("Several interior loops require a nesting proof"));
                    }
                    if section.paths.iter().filter(|p| p.face == path.face).count() != 1 {
                        return Err(unproved("Wall requires a multi-path partition"));
                    }
                    let hole = if let Some((wire_id, (_, wire))) = oval {
                        let (walk, reverse) = section.oval_placement(model, path, charts, wire)?;
                        Some((wire_id, wire, walk, reverse))
                    } else {
                        None
                    };
                    walls.push((placed.source_shell, path_id, path.face, edges, path.rim_edges, hole));
                }
            }
        }
        for (&rim, clock) in &section.rim_vertices {
            let original = &model.edges[rim];
            let selectors = roots
                .remove(&rim)
                .ok_or_else(|| unproved("Shared rim needs a native root selector"))?;
            let root = selectors[0].clone();
            let alias = selectors.get(1).cloned();
            let vertex = t.vertices.len();
            t.vertices.push(Vertex {
                point: MixedVertex::Root(root),
            });
            let domain = original.curve.domain().map(|x| Q::from_float(x).unwrap());
            let cuts = [
                [domain[0].clone(), domain[0].clone()],
                clock.clone(),
                [domain[1].clone(), domain[1].clone()],
            ];
            let ids = [rim, t.edges.len()];
            let vertices = [original.vertices[0], vertex, original.vertices[1]];
            for k in 0..2 {
                let ends = [vertices[k], vertices[k + 1]];
                let curve = RestrictedRimEdge {
                    incident_selectors: if k == 0 {
                        [None, alias.clone()]
                    } else {
                        [alias.clone(), None]
                    },
                    carrier: original.curve.clone(),
                    source_edge: rim,
                    clocks: [cuts[k].clone(), cuts[k + 1].clone()],
                    ends: ends.map(|i| t.vertices[i].point.clone()),
                };
                let edge = Edge {
                    vertices: ends,
                    curve: MixedEdge::RestrictedRim(Arc::new(curve)),
                    degenerate: false,
                };
                if k == 0 {
                    t.edges[rim] = edge;
                } else {
                    t.edges.push(edge);
                }
            }
            if split.insert(rim, ids).is_some() {
                return Err(unproved("Source shells share a split rim"));
            }
        }
    }
    for face in &model.faces {
        for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
            let mut uses = Vec::new();
            for (i, c) in model.loops[wire].coedges.iter().enumerate() {
                let Some(mut ids) = split.get(&c.edge).copied() else {
                    uses.push(t.loops[wire].coedges[i].clone());
                    continue;
                };
                if c.reversed {
                    ids.reverse();
                }
                for id in ids {
                    let MixedEdge::RestrictedRim(edge) = &t.edges[id].curve else {
                        return Err(unproved("Missing shared rim fragment"));
                    };
                    let uv = super::path_patch::restricted_projection(edge, c, &face.surface)?;
                    uses.push(Coedge::new(id, c.reversed, uv));
                }
            }
            t.loops[wire].coedges = uses;
        }
    }
    for (shell, path, face, arcs, rims, hole) in walls {
        let other = t.faces.len();
        let arcs = insert_wall(&mut t, model, shell, face, arcs, rims)?;
        chains.insert((shell,SectionCurve::Path(path)),arcs);
        if let Some((wire, oval, walk, reverse)) = hole {
            let start = t.edges.len();
            insert_oval(&mut t, shell, [face, other][walk], oval, reverse)?;
            for (edge, id) in (start..t.edges.len()).enumerate() {
                chains.insert((shell,SectionCurve::InteriorEdge {wire, edge}),vec![id]);
            }
        }
    }
    Ok((MixedBrep::from_topology(t)?,chains))
}

fn insert_wall(
    t: &mut MixedTopology,
    source: &crate::Model,
    shell: usize,
    face: usize,
    arcs: Vec<ss::OriginalSsRootEdge>,
    rims: [usize; 2],
) -> Result<Vec<usize>> {
    use brep_topology::{Face, FaceUse, Loop};
    let parent = &source.faces[face];
    let rim = &t.loops[parent.outer].coedges;
    // The first fragment retains the original edge ID in native direction.
    let ends = rims.map(|e| t.edges[e].vertices[1]);
    let mut starts = [0; 2];
    for (i, vertex) in ends.iter().enumerate() {
        starts[i] = rim
            .iter()
            .position(|c| t.edges[c.edge].vertices[usize::from(c.reversed)] == *vertex)
            .ok_or_else(|| unproved("Wall section endpoint absent from shared rim"))?;
    }
    if arcs.is_empty() || starts[0] == starts[1] || !parent.holes.is_empty() {
        return Err(unproved("Expected a spanning cut on a simple wall"));
    }
    let mut paths = Vec::new();
    let mut start = ends[0];
    let count = arcs.len();
    for (i, arc) in arcs.into_iter().enumerate() {
        let end = if i + 1 == count {
            ends[1]
        } else {
            let id = t.vertices.len();
            t.vertices.push(Vertex {
                point: MixedVertex::Root(arc.end().point().clone()),
            });
            id
        };
        paths.push(t.edges.len());
        t.edges.push(Edge {
            vertices: [start, end],
            curve: MixedEdge::Root(arc),
            degenerate: false,
        });
        start = end;
    }
    let loops = [0, 1].map(|side| {
        let mut coedges = Vec::new();
        let mut i = starts[side];
        while i != starts[1 - side] {
            coedges.push(rim[i].clone());
            i = (i + 1) % rim.len();
        }
        let reversed = side == 0;
        for j in 0..count {
            let edge = paths[if reversed { count - 1 - j } else { j }];
            coedges.push(Coedge::new(
                edge,
                reversed,
                MixedPcurve::Root(crate::root_model::RootPcurve {
                    world_edge: edge,
                    support: 0,
                    reversed,
                }),
            ));
        }
        Loop { coedges }
    });
    let [first, second] = loops;
    t.loops[parent.outer] = first;
    let outer = t.loops.len();
    t.loops.push(second);
    let reversed = t.shells[shell]
        .faces
        .iter()
        .find(|u| u.face == face)
        .ok_or_else(|| unproved("Wall missing from original shell"))?
        .reversed;
    t.shells[shell].faces.push(FaceUse {
        face: t.faces.len(),
        reversed,
    });
    t.faces.push(Face {
        surface: parent.surface.clone(),
        outer,
        holes: vec![],
    });
    Ok(paths)
}

fn insert_oval(
    t: &mut MixedTopology,
    shell: usize,
    parent: usize,
    oval: &ss::OriginalSsRootWire,
    hole_reversed: bool,
) -> Result<()> {
    use brep_topology::{Face, FaceUse, Loop};
    let arcs = oval.edges();
    if arcs.is_empty() {
        return Err(unproved("Empty interior wire"));
    }
    let base_vertex = t.vertices.len();
    let base_edge = t.edges.len();
    for (i, arc) in arcs.iter().enumerate() {
        t.vertices.push(Vertex {
            point: MixedVertex::Root(arc.start().point().clone()),
        });
        t.edges.push(Edge {
            vertices: [base_vertex + i, base_vertex + (i + 1) % arcs.len()],
            curve: MixedEdge::Root(arc.clone()),
            degenerate: false,
        });
    }
    let hole = t.loops.len();
    for reversed in [hole_reversed, !hole_reversed] {
        let coedges = (0..arcs.len())
            .map(|i| {
                let edge = base_edge + if reversed { arcs.len() - 1 - i } else { i };
                Coedge::new(
                    edge,
                    reversed,
                    MixedPcurve::Root(crate::root_model::RootPcurve {
                        world_edge: edge,
                        support: 0,
                        reversed,
                    }),
                )
            })
            .collect();
        t.loops.push(Loop { coedges });
    }
    let reversed = t.shells[shell]
        .faces
        .iter()
        .find(|u| u.face == parent)
        .ok_or_else(|| unproved("Missing parent for interior loop"))?
        .reversed;
    t.faces[parent].holes.push(hole);
    t.shells[shell].faces.push(FaceUse {
        face: t.faces.len(),
        reversed,
    });
    t.faces.push(Face {
        surface: t.faces[parent].surface.clone(),
        outer: hole + 1,
        holes: vec![],
    });
    Ok(())
}
