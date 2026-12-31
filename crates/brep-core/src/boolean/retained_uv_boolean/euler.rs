//! Geometry-aware MEF/KEF. The outer arcs and the hole curves are retained,
//! so cancellation of the opposite cuts conserves the entire oriented rim.
use super::*;
use crate::{face_domain::active_coedge_pcurves, profile_certificate as profile};
use nurbs_core::{curve_partition_agreement::concatenate, surface_injectivity as chart};

mod across;
pub use across::split_face_along_cuts;

fn chart_boundary(model: &Model, face: usize) -> Result<Vec<Vec<Curve>>> {
    let f = model
        .faces
        .get(face)
        .ok_or_else(|| refused("Choose an existing face"))?;
    sole_face_use(model, face)?;
    if !chart::certify_chart(&f.surface, 100_000)?.proven {
        return Err(refused(
            "Face split or join needs an injective support chart",
        ));
    }
    let mut rings = vec![];
    for wire in std::iter::once(&f.outer).chain(&f.holes) {
        let mut curves = vec![];
        for c in &model.loops[*wire].coedges {
            curves.extend(active_coedge_pcurves(&f.surface, c)?);
        }
        rings.push(curves);
    }
    let proof = profile::certify(&rings, 1e-10)?;
    if proof
        .nesting_depth
        .iter()
        .enumerate()
        .any(|(i, &d)| d != usize::from(i != 0))
    {
        return Err(refused(
            "Expected a simple outer loop and separate interior holes",
        ));
    }
    Ok(rings)
}

fn start(curve: &Curve) -> Result<[f64; 2]> {
    if curve.knots[0] != curve.domain()[0] {
        return Err(refused("A UV endpoint needs a clamped owner span"));
    }
    curve.control_points[0]
        .as_slice()
        .try_into()
        .map_err(|_| refused("Expected a UV point"))
}

fn position(m: &Model, f: &Face, vertex: usize) -> Result<(usize, [f64; 2])> {
    let mut matches = m.loops[f.outer]
        .coedges
        .iter()
        .enumerate()
        .filter(|(_, c)| m.edges[c.edge].vertices[usize::from(c.reversed)] == vertex);
    let Some((i, coedge)) = matches.next().filter(|_| matches.next().is_none()) else {
        return Err(refused(
            "Each vertex must occur exactly once on the selected outer loop",
        ));
    };
    let curves = active_coedge_pcurves(&f.surface, coedge)?;
    Ok((
        i,
        start(
            curves
                .first()
                .ok_or_else(|| refused("Empty owner interval"))?,
        )?,
    ))
}

fn cut(s: &Surface, a: [f64; 2], b: [f64; 2], tolerance: f64) -> Result<(Curve, [Curve; 2])> {
    if a == b {
        return Err(refused("A split needs two different boundary vertices"));
    }
    let (world, uv) = if chart::ExactAffineChart::new(s).is_some() {
        let world = crate::line(
            s.evaluate(a[0], a[1])?.point.to_vec(),
            s.evaluate(b[0], b[1])?.point.to_vec(),
        );
        (world, crate::line(a.to_vec(), b.to_vec()))
    } else {
        // Both clocks spend one unit per Bezier cell. Concatenating only
        // the world spans would silently change the pcurve correspondence.
        let patches = nurbs_core::surface_edit::decompose(s)?;
        let spans = segment_pieces(s, &patches, a, b, 64)?;
        let parts = spans
            .iter()
            .map(|p| concatenate::Input {
                curve: &p.curve,
                reversed: false,
            })
            .collect::<Vec<_>>();
        let world = match parts.as_slice() {
            [p] => p.curve.clone(),
            _ => concatenate::concatenate(&parts, false, tolerance, 100_000)?
                .curve()
                .clone(),
        };
        let uv = Curve::from_polyline(
            std::iter::once(a.to_vec())
                .chain(spans.iter().map(|p| p.b.to_vec()))
                .collect(),
        )?;
        (world, uv)
    };
    let back = uv.reverse()?;
    Ok((world, [uv, back]))
}

fn outer_arc(m: &Model, f: &Face, i: usize, j: usize, last: Curve) -> Result<Vec<Curve>> {
    let wire = &m.loops[f.outer].coedges;
    let mut path = vec![];
    let mut index = i;
    while index != j {
        path.extend(active_coedge_pcurves(&f.surface, &wire[index])?);
        index = (index + 1) % wire.len();
    }
    path.push(last);
    Ok(path)
}

fn retain_metadata(m: &mut Model, source: &Model) {
    m.1.vertices.clone_from(&source.1.vertices);
    m.1.shells.clone_from(&source.1.shells);
    m.1.bodies.clone_from(&source.1.bodies);
    m.1.lineage.clone_from(&source.1.lineage);
    m.1.local_tolerances_mm
        .clone_from(&source.1.local_tolerances_mm);
    m.1.sewed_edges.clone_from(&source.1.sewed_edges);
}

fn occurrence(source: &Model, face: usize, signature: TopoId, role: &str) -> TopoId {
    TopoId::derive(
        signature.kind(),
        "split-face",
        &source.1.faces[face].to_string(),
        role,
        signature.to_string().as_bytes(),
    )
}

/// Insert a straight UV cut between two existing outer vertices. Curved
/// boundaries and holes are classified on their rational source curves.
/// The second face, its outer loop and the common edge are appended.
pub fn split_face_at_vertices(source: &Model, face: usize, vertices: [usize; 2]) -> Result<Model> {
    validate_staged(source)?;
    let rings = chart_boundary(source, face)?;
    split_between(source, face, vertices, Some(&rings))
}

/// The same cut across a patch that goes away again, without a proof of its boundary.
pub(crate) fn split_passing_patch(
    source: &Model,
    face: usize,
    vertices: [usize; 2],
) -> Result<Model> {
    if !source.faces[face].holes.is_empty() {
        return Err(refused("Only a patch without holes is cut without a proof"));
    }
    split_between(source, face, vertices, None)
}

fn split_between(
    source: &Model,
    face: usize,
    vertices: [usize; 2],
    rings: Option<&[Vec<Curve>]>,
) -> Result<Model> {
    let f = &source.faces[face];
    let (i, a) = position(source, f, vertices[0])?;
    let (j, b) = position(source, f, vertices[1])?;
    let (curve, pcurves) = cut(&f.surface, a, b, source.tolerance_mm)?;
    if let Some(rings) = rings {
        profile::check_open_cut(rings, &pcurves[0])?;
    }
    let arcs = [
        outer_arc(source, f, i, j, pcurves[1].clone())?,
        outer_arc(source, f, j, i, pcurves[0].clone())?,
    ];
    let mut second = vec![];
    for (&hole, ring) in f.holes.iter().zip(rings.iter().flat_map(|r| &r[1..])) {
        let p = start(ring.first().ok_or_else(|| refused("Empty hole"))?)?;
        match profile::certify_point_winding(&arcs, p)?
            .windings
            .as_slice()
        {
            [1, 0] => {}
            [0, 1] => second.push(hole),
            _ => {
                return Err(refused(
                    "A hole cannot be assigned uniquely to a split region",
                ));
            }
        }
    }
    let topology = source
        .0
        .make_edge_face_with_holes(face, [i, j], curve, pcurves, &second)?;
    let mut m = Model(topology, TopologyIds::default());
    let other = source.faces.len();
    // A single point only proposes ownership. The complete original loop
    // must then be strictly contained and disjoint from every other curve.
    if rings.is_some() {
        chart_boundary(&m, face)?;
        chart_boundary(&m, other)?;
    }
    m.rebuild_topology_ids();
    retain_metadata(&mut m, source);
    m.1.edges[..source.edges.len()].copy_from_slice(&source.1.edges);
    m.1.edges[source.edges.len()] = occurrence(source, face, m.1.edges[source.edges.len()], "cut");
    for (k, &old) in source.1.loops.iter().enumerate() {
        if k != f.outer {
            m.1.loops[k] = old;
        }
    }
    for (k, &old) in source.1.faces.iter().enumerate() {
        if k != face {
            m.1.faces[k] = old;
        }
    }
    for k in [face, other] {
        m.1.faces[k] = occurrence(source, face, m.1.faces[k], "face");
    }
    let parents = vec![source.1.faces[face]];
    let children = vec![m.1.faces[face], m.1.faces[other]];
    m.1.lineage
        .extend(face_lineage(parents.clone(), children.clone()));
    m.refresh_change_set(&[source]);
    if !m.1.change_set.changes.iter().any(|c| {
        c.kind == crate::ChangeKind::Split && c.parents == parents && c.children == children
    }) {
        return Err(refused("Split faces require an acyclic ownership relation"));
    }
    validate_staged(&m)?;
    Ok(m)
}

/// The two faces of an edge when removing that edge alone would leave a
/// wire that runs along another common edge twice, or a face in a hole.
fn shared_across_wires(source: &Model, edge: usize) -> Vec<usize> {
    let wires = |f: &Face| -> Vec<BTreeSet<usize>> {
        std::iter::once(&f.outer)
            .chain(&f.holes)
            .map(|&w| source.loops[w].coedges.iter().map(|c| c.edge).collect())
            .collect()
    };
    let sides: Vec<_> = (source.faces.iter().enumerate())
        .map(|(i, f)| (i, wires(f)))
        .filter(|(_, w)| w.iter().any(|w| w.contains(&edge)))
        .collect();
    let [(a, first), (b, second)] = sides.as_slice() else {
        return vec![];
    };
    let common = (first.iter().flatten())
        .filter(|&e| second.iter().any(|w| w.contains(e)))
        .count();
    let outer = first[0].contains(&edge) && second[0].contains(&edge);
    if common > 1 || !outer {
        vec![*a, *b]
    } else {
        vec![]
    }
}

/// Remove a common edge of two equally oriented faces on the same support.
/// KEF preserves all other edge, vertex, hole, face and solid identities.
pub fn join_faces_at_edge(source: &Model, edge: usize) -> Result<Model> {
    validate_staged(source)?;
    let selected = source
        .faces
        .iter()
        .enumerate()
        .filter_map(|(i, f)| {
            source.loops[f.outer]
                .coedges
                .iter()
                .any(|c| c.edge == edge)
                .then_some(i)
        })
        .collect::<Vec<_>>();
    // A face inside a hole, or one that shares several edges with its
    // neighbour, joins it along the whole common boundary.
    let across = shared_across_wires(source, edge);
    if across.len() == 2 {
        return merge_same_surface_uv_faces(source, &across);
    }
    let &[keep, remove] = selected.as_slice() else {
        return Err(refused(
            "Join needs an edge shared by exactly two outer loops",
        ));
    };
    if source.faces[keep].surface != source.faces[remove].surface {
        return Err(refused("Join needs a shared UV chart"));
    }
    chart_boundary(source, keep)?;
    chart_boundary(source, remove)?;
    let topology = source.0.kill_edge_face_with_holes(edge)?;
    let mut m = Model(topology, TopologyIds::default());
    chart_boundary(&m, keep)?;
    m.rebuild_topology_ids();
    retain_metadata(&mut m, source);
    let removed_id = source.1.edges[edge];
    m.1.local_tolerances_mm.remove(&removed_id);
    m.1.sewed_edges.remove(&removed_id);
    m.1.edges.clone_from(&source.1.edges);
    m.1.edges.remove(edge);
    let removed_wire = source.faces[remove].outer;
    for (k, id) in m.1.loops.iter_mut().enumerate() {
        let old = k + usize::from(k >= removed_wire);
        if old != source.faces[keep].outer {
            *id = source.1.loops[old];
        }
    }
    for (k, id) in m.1.faces.iter_mut().enumerate() {
        if k != keep {
            *id = source.1.faces[k + usize::from(k >= remove)];
        }
    }
    record_face_merge(source, &mut m, &selected, keep)?;
    validate_staged(&m)?;
    Ok(m)
}
