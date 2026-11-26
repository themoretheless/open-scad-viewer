//! Store the regions of one bounded carrier as an open mixed BRep shell.
use super::*;
use crate::face_cut::{MixedRimNode, OrientedPathBoundaryUse, OrientedPathDaughter, OrientedPathFaceContours};
use brep_topology::{Coedge, Edge, Face, FaceUse, Loop, Shell, Vertex};
use std::collections::BTreeMap;

pub(crate) fn store_path_patch(
    cut: &OrientedPathFaceContours<'_>,
    faces: &[OrientedPathDaughter],
    oval_edges: &[ss::OriginalSsRootEdge],
    shell: Option<usize>,
) -> Result<MixedBrep> {
    let rim = cut.rim();
    let port = &rim.ports[0];
    let support = port.support;
    let source = rim.model;
    let original_face = &source.faces[cut.source_face()];
    let neighbours = shell.map(|s| rim.neighbouring_rims(s)).transpose()?;
    let mut t = if shell.is_some() {
        MixedBrep::from_legacy(source)?.topology
    } else {
        MixedTopology {
            vertices: vec![],
            edges: vec![],
            loops: vec![],
            faces: vec![],
            shells: vec![],
            bodies: vec![],
            tolerance_mm: source.tolerance_mm,
        }
    };
    let mut root_vertices: Vec<(Arc<ss::OriginalSsRootPoint>, usize)> = Vec::new();
    let mut append_root = |edge: &ss::OriginalSsRootEdge| {
        let vertices = [edge.start(), edge.end()].map(|p| {
            if let Some((_, id)) = root_vertices
                .iter()
                .find(|(q, _)| q.same_selector(p.point()))
            {
                return *id;
            }
            let id = t.vertices.len();
            t.vertices.push(Vertex {
                point: MixedVertex::Root(p.point().clone()),
            });
            root_vertices.push((p.point().clone(), id));
            id
        });
        let id = t.edges.len();
        t.edges.push(Edge {
            vertices,
            degenerate: false,
            curve: MixedEdge::Root(edge.clone()),
        });
        id
    };
    let path: Vec<_> = cut.path_edges().iter().map(&mut append_root).collect();
    let oval: Vec<_> = oval_edges.iter().map(append_root).collect();
    let ports = [
        t.edges[path[0]].vertices[0],
        t.edges[*path.last().unwrap()].vertices[1],
    ];
    let mut original_vertices = BTreeMap::new();
    let mut replaced = std::collections::BTreeSet::new();
    let mut rim_uses = [vec![], vec![]];
    for (walk, fragments) in rim.walks.iter().enumerate() {
        for (i, part) in fragments.iter().enumerate() {
            let mut vertices = part.ends.map(|node| match node {
                MixedRimNode::Port(k) => ports[k],
                MixedRimNode::Vertex(v) if shell.is_some() => v,
                MixedRimNode::Vertex(v) => *original_vertices.entry(v).or_insert_with(|| {
                    let id = t.vertices.len();
                    t.vertices.push(Vertex {
                        point: MixedVertex::Rational(source.vertices[v].point),
                    });
                    id
                }),
            });
            let mut clocks = rim.fragment_edge_parameters(walk, i)?;
            if part.reversed {
                vertices.reverse();
                clocks.reverse();
            }
            let edge = &source.edges[part.edge];
            let use_ = &source.loops[port.wire].coedges[part.coedge];
            let (curve, pcurve) = if part
                .ends
                .iter()
                .all(|end| matches!(end, MixedRimNode::Vertex(_)))
            {
                (
                    MixedEdge::Rational(edge.curve.clone()),
                    MixedPcurve::Rational(use_.pcurve.clone()),
                )
            } else {
                let restricted = Arc::new(RestrictedRimEdge {
                    incident_selectors: [None, None],
                    carrier: edge.curve.clone(),
                    source_edge: part.edge,
                    clocks,
                    ends: vertices.map(|v| t.vertices[v].point.clone()),
                });
                let projection = restricted_projection(&restricted, use_, &original_face.surface)?;
                (MixedEdge::RestrictedRim(restricted), projection)
            };
            let new_edge = Edge {
                vertices,
                degenerate: false,
                curve,
            };
            let id = if shell.is_some() && replaced.insert(part.edge) {
                t.edges[part.edge] = new_edge;
                part.edge
            } else {
                let id = t.edges.len();
                t.edges.push(new_edge);
                id
            };
            rim_uses[walk].push(Coedge::new(id, part.reversed, pcurve));
        }
    }
    let mut append_loop = |uses: &[OrientedPathBoundaryUse], replace: Option<usize>| {
        let coedges = uses
            .iter()
            .map(|usage| {
                let (id, reversed) = match *usage {
                    OrientedPathBoundaryUse::Rim { walk, fragment } => {
                        return rim_uses[walk][fragment].clone();
                    }
                    OrientedPathBoundaryUse::Path { edge, reversed } => (path[edge], reversed),
                    OrientedPathBoundaryUse::Oval { edge, reversed } => (oval[edge], reversed),
                };
                Coedge::new(
                    id,
                    reversed,
                    MixedPcurve::Root(crate::root_model::RootPcurve {
                        world_edge: id,
                        support,
                        reversed,
                    }),
                )
            })
            .collect();
        if let Some(id) = replace {
            t.loops[id] = Loop { coedges };
            return id;
        }
        let id = t.loops.len();
        t.loops.push(Loop { coedges });
        id
    };
    let mut face_ids = Vec::new();
    for (index, daughter) in faces.iter().enumerate() {
        let first = shell.is_some() && index == 0;
        let face = Face {
            surface: original_face.surface.clone(),
            outer: append_loop(&daughter.outer, first.then_some(port.wire)),
            holes: daughter
                .holes
                .iter()
                .map(|h| append_loop(h, None))
                .collect(),
        };
        if first {
            t.faces[cut.source_face()] = face;
            face_ids.push(cut.source_face());
        } else {
            face_ids.push(t.faces.len());
            t.faces.push(face);
        }
    }
    if let Some(shell) = shell {
        let parent = t.shells[shell]
            .faces
            .iter()
            .find(|u| u.face == cut.source_face())
            .ok_or_else(|| unproved("Missing parent use"))?
            .reversed;
        t.shells[shell]
            .faces
            .extend(face_ids[1..].iter().map(|&face| FaceUse {
                face,
                reversed: parent,
            }));
    } else {
        t.shells.push(Shell {
            closed: false,
            faces: face_ids
                .iter()
                .map(|&face| FaceUse {
                    face,
                    reversed: false,
                })
                .collect(),
        });
    }
    // On a single regular carrier the oriented area integral is additive.
    // Check the stored chain: interior uses cancel, and the remaining uses
    // traverse each original rim coedge once, in its original direction.
    let mut counts = vec![[0usize; 2]; t.edges.len()];
    for &id in &face_ids {
        let face = &t.faces[id];
        for wire in std::iter::once(face.outer).chain(face.holes.iter().copied()) {
            for c in &t.loops[wire].coedges {
                counts[c.edge][usize::from(c.reversed)] += 1;
            }
        }
    }
    for id in path.into_iter().chain(oval) {
        if counts[id] != [1, 1] {
            return Err(unproved(
                "Interior trim does not cancel in the daughter boundary",
            ));
        }
    }
    let source_loop = &source.loops[port.wire];
    let mut spans = vec![Vec::new(); source_loop.coedges.len()];
    for (walk, fragments) in rim.walks.iter().enumerate() {
        for (i, part) in fragments.iter().enumerate() {
            let coedge = &rim_uses[walk][i];
            let expected = source_loop.coedges[part.coedge].reversed;
            let n = counts[coedge.edge];
            if n[usize::from(expected)] != 1 || n[usize::from(!expected)] != 0 {
                return Err(unproved("Daughter rim changed its original directed use"));
            }
            let mut clocks = rim.fragment_edge_parameters(walk, i)?;
            if expected {
                clocks.reverse();
            }
            spans[part.coedge].push((clocks, t.edges[coedge.edge].vertices));
        }
    }
    for (parts, use_) in spans.iter_mut().zip(&source_loop.coedges) {
        parts.sort_by(|a, b| a.0[0][0].cmp(&b.0[0][0]));
        let domain = source.edges[use_.edge]
            .curve
            .domain()
            .map(|x| Q::from_float(x).unwrap());
        if parts.is_empty()
            || parts[0].0[0] != [domain[0].clone(), domain[0].clone()]
            || parts.last().unwrap().0[1] != [domain[1].clone(), domain[1].clone()]
            || !parts
                .windows(2)
                .all(|p| p[0].1[1] == p[1].1[0] && p[0].0[1] == p[1].0[0])
        {
            return Err(unproved(
                "Daughter rim does not cover the full original coedge",
            ));
        }
    }
    if let Some(mut neighbours) = neighbours {
        // Apply edits right-to-left so indices still address original coedges.
        neighbours.sort_by_key(|n| (n.wire, std::cmp::Reverse(n.coedge)));
        for n in neighbours {
            let original = &source.loops[n.wire].coedges[n.coedge];
            let mut uses = Vec::new();
            for (walk, fragment) in n.fragments {
                let id = rim_uses[walk][fragment].edge;
                let projection = match &t.edges[id].curve {
                    MixedEdge::RestrictedRim(edge) => {
                        restricted_projection(edge, original, &source.faces[n.face].surface)?
                    }
                    MixedEdge::Rational(_) => MixedPcurve::Rational(original.pcurve.clone()),
                    MixedEdge::Root(_) => return Err(unproved("Expected an inherited rim edge")),
                };
                uses.push(Coedge::new(id, original.reversed, projection));
            }
            t.loops[n.wire].coedges.splice(n.coedge..=n.coedge, uses);
        }
    }
    MixedBrep::from_topology(t)
}

/// Transfer clocks only after the original pcurve proves the same directed
/// isoparametric trace on this particular face.
pub(super) fn restricted_projection(
    edge: &Arc<RestrictedRimEdge>,
    use_: &crate::Coedge,
    surface: &Surface,
) -> Result<MixedPcurve> {
    let clocks = restricted_uv_clocks(&edge.carrier, &edge.clocks, use_, surface)?;
    let p = &use_.pcurve;
    Ok(MixedPcurve::RestrictedRim(RestrictedRimPcurve {
        edge: edge.clone(),
        carrier: p.clone(),
        clocks,
        surface: surface.clone(),
        source_trim: use_.trim(),
        reversed: use_.reversed,
    }))
}

pub(crate) fn restricted_uv_clocks(
    carrier: &Curve,
    ranges: &[[Q; 2]; 2],
    use_: &crate::Coedge,
    surface: &Surface,
) -> Result<[[Q; 2]; 2]> {
    use nurbs_core::surface::Axis;
    let p = &use_.pcurve;
    if p.degree != 1
        || p.periodic
        || p.control_points.len() != 2
        || p.weights[0] != p.weights[1]
        || use_.trim().is_some()
    {
        return Err(unproved("Restricted rim requires a full affine UV use"));
    }
    let a = &p.control_points[0];
    let b = &p.control_points[1];
    let fixed = (0..2)
        .find(|&k| a[k] == b[k] && a[1 - k] != b[1 - k])
        .ok_or_else(|| unproved("Restricted rim lacks an isoparametric trace"))?;
    let iso = surface.iso([Axis::U, Axis::V][fixed], a[fixed])?;
    let mut native = [a[1 - fixed], b[1 - fixed]];
    if use_.reversed {
        native.reverse();
    }
    let direct = native == iso.domain();
    let mut reverse = iso.domain();
    reverse.reverse();
    if (!direct && native != reverse) || (if direct { iso } else { iso.reverse()? }) != *carrier {
        return Err(unproved(
            "Restricted rim projection differs from the world edge in its native clock",
        ));
    }
    let mut world = carrier.domain().map(|v| Q::from_float(v).unwrap());
    if use_.reversed {
        world.reverse();
    }
    let uv = p.domain().map(|v| Q::from_float(v).unwrap());
    let clocks = ranges.each_ref().map(|range| {
        let mut mapped = range
            .each_ref()
            .map(|v| &uv[0] + (v - &world[0]) * (&uv[1] - &uv[0]) / (&world[1] - &world[0]));
        mapped.sort();
        mapped
    });
    Ok(clocks)
}
