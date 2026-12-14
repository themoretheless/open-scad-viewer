use super::*;

/// Shared region layout of one face whose cut contours cross.
///
/// Two contours that cross have no parent forest: each is partly inside the other. Their
/// joint arrangement instead yields one region per exhaustive inside/outside pair, and
/// every region boundary is an arc chain that mixes both contours. Each chain is emitted
/// as a loop of literal root fragments, so the subdivided face keeps the exact selector
/// of every source edge and vertex it inherited. A repeat contour that meets one of these
/// fragment boundaries still needs its edges rewritten, so that case stays a refusal.
pub fn append_crossed_face_contours(
    t: &mut MixedTopology,
    face: usize,
    cuts: &[(&ClosedCutCandidate, usize)],
    limits: CensusArrangementLimits,
    report: ss::WireCrossingReport,
) -> Result<FaceRegions> {
    if cuts.len() != 2 {
        return Err(unproved(
            "Joint face arrangement supports one crossing contour pair",
        ));
    }
    let support = cuts[0].1;
    let overlay = report
        .split()
        .map_err(|error| unproved(&format!("Crossed face contour census: {}", error.message)))?;
    let arrangement = ss::CrossedFaceArrangement::certify(&overlay, limits.sectors)
        .map_err(|error| unproved(&format!("Crossed face arrangement: {}", error.message)))?;
    let mut vertices = vec![0usize; arrangement.node_count()];
    for (id, node) in arrangement.nodes().iter().enumerate() {
        vertices[id] = root_vertex(t, node.point());
    }
    let mut fragments = std::collections::BTreeMap::new();
    for arc in arrangement.arcs() {
        if arc.reversed() {
            continue;
        }
        let key = (arc.contour(), arc.group(), arc.piece());
        if fragments.contains_key(&key) {
            return Err(unproved("Crossed arrangement fragment appears twice"));
        }
        let edge = arrangement.edge(arc);
        let at = t.edges.len();
        t.edges.push(brep_topology::Edge {
            degenerate: false,
            vertices: [vertices[arc.from()], vertices[arc.to()]],
            curve: MixedEdge::Root(edge.clone()),
        });
        fragments.insert(key, at);
    }
    let chain = |cell: &ss::ArrangementCell| -> Result<Vec<(usize, bool)>> {
        cell.arcs()
            .iter()
            .map(|arc| {
                fragments
                    .get(&(arc.contour(), arc.group(), arc.piece()))
                    .map(|&edge| (edge, arc.reversed()))
                    .ok_or_else(|| unproved("Crossed arrangement arc lost its topology edge"))
            })
            .collect()
    };
    let exterior = arrangement
        .cell_for_signature(&[false, false])
        .ok_or_else(|| unproved("Crossed face arrangement lost its exterior region"))?;
    let surface = t.faces[face].surface.clone();
    let old_holes = t.faces[face].holes.clone();
    let mut faces = vec![face];
    let mut signatures: Vec<Vec<bool>> = vec![vec![false; 2]];
    let mut regions = vec![0usize; arrangement.cells().len()];
    t.faces[face].holes.clear();
    let hole = append_arc_loop(t, &chain(&arrangement.cells()[exterior])?, support);
    t.faces[face].holes.push(hole);
    for (cell_id, cell) in arrangement.cells().iter().enumerate() {
        if cell_id == exterior {
            continue;
        }
        let outer = append_arc_loop(t, &chain(cell)?, support);
        let id = t.faces.len();
        t.faces.push(brep_topology::Face {
            surface: surface.clone(),
            outer,
            holes: Vec::new(),
        });
        faces.push(id);
        signatures.push(cell.signature().to_vec());
        regions[cell_id] = faces.len() - 1;
    }
    for hole in old_holes {
        let signature: Vec<_> = cuts
            .iter()
            .map(|(cut, _)| cut.inherited_holes.contains(&hole))
            .collect();
        let cell = arrangement
            .cell_for_signature(&signature)
            .ok_or_else(|| unproved("Original hole has no crossed contour region"))?;
        t.faces[faces[regions[cell]]].holes.push(hole);
    }
    for shell in &mut t.shells {
        if let Some(use_) = shell.faces.iter().find(|u| u.face == face).cloned() {
            for &face in &faces[1..] {
                shell.faces.push(brep_topology::FaceUse {
                    face,
                    reversed: use_.reversed,
                });
            }
        }
    }
    Ok(FaceRegions {
        parents: vec![None; faces.len()],
        faces,
        signatures,
        crossed: true,
    })
}

/// Literal topology vertex of one exact arrangement point, shared by every arc there.
fn root_vertex(t: &mut MixedTopology, point: &std::sync::Arc<ss::OriginalSsRootPoint>) -> usize {
    if let Some(id) = t
        .vertices
        .iter()
        .position(|v| matches!(&v.point, MixedVertex::Root(held) if held.same_selector(point)))
    {
        return id;
    }
    let id = t.vertices.len();
    t.vertices.push(brep_topology::Vertex {
        point: MixedVertex::Root(point.clone()),
    });
    id
}

/// Loop of one arrangement region, where every coedge carries its own fragment sense.
fn append_arc_loop(t: &mut MixedTopology, coedges: &[(usize, bool)], support: usize) -> usize {
    let id = t.loops.len();
    t.loops.push(brep_topology::Loop {
        coedges: coedges
            .iter()
            .map(|&(edge, reversed)| {
                brep_topology::Coedge::new(
                    edge,
                    reversed,
                    MixedPcurve::Root(crate::root_model::RootPcurve {
                        world_edge: edge,
                        support,
                        reversed,
                    }),
                )
            })
            .collect(),
    });
    id
}
