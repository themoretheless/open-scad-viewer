use super::*;

/// Independent admission of a sewn candidate against the immutable source:
/// index bookkeeping, unmoved surviving vertices, the authorized bound on
/// every merged vertex and chain vertex, the rewritten use (order, senses,
/// pcurve pieces against the original pcurve, each kept curve lifted through
/// its piece onto the original support surface), opposite traversal of every
/// sewn edge, shell and body ownership, and full validation of the result.
pub fn verify_sewn_chain(source: &Model, chain: &SewnChain, candidate: &Model) -> Result<()> {
    verify_with_cap(source, chain, candidate, f64::INFINITY).map(|_| ())
}

pub(super) fn verify_with_cap(
    source: &Model,
    chain: &SewnChain,
    candidate: &Model,
    cap_mm: f64,
) -> Result<SewProof> {
    source.validate().map_err(wrap)?;
    let SewnChain {
        dropped,
        links,
        cuts,
    } = chain;
    let dropped = *dropped;
    structure(dropped, links, source.edges.len())?;
    let count = links.len();
    if cuts.len() + 1 != count {
        return Err(refuse("Sewn chain needs one cut per interior vertex"));
    }
    let table = use_table(source)?;
    if !sewable(source, &table, dropped) || !links.iter().all(|&link| sewable(source, &table, link))
    {
        return Err(refuse(
            "Sewing needs regular, open, nonperiodic edges with exactly one face use",
        ));
    }
    let edge = &source.edges[dropped];
    let own = table[dropped][0];
    let old = &source.loops[own.wire].coedges[own.slot];
    if old.trim().is_some() || old.pcurve.periodic {
        return Err(refuse(
            "A trimmed or periodic use of the dropped edge is not sewn",
        ));
    }
    let mut touched = links.clone();
    touched.push(dropped);
    let tolerance = sew_tolerance(source, &touched)?.min(cap_mm);
    let [lo, hi] = edge.curve.domain();
    let mut nodes = vec![lo];
    nodes.extend(cuts);
    nodes.push(hi);
    if nodes.iter().any(|node| !node.is_finite()) || nodes.windows(2).any(|pair| pair[0] >= pair[1])
    {
        return Err(refuse(
            "Sewn chain cuts must be strictly increasing interior parameters",
        ));
    }

    let forward = link_orientations(source, chain, &nodes, tolerance)?;
    let start = |index: usize| source.edges[links[index]].vertices[usize::from(!forward[index])];
    let end = |index: usize| source.edges[links[index]].vertices[usize::from(forward[index])];
    if (1..count).any(|index| end(index - 1) != start(index)) {
        return Err(refuse("Chain links are not connected vertex to vertex"));
    }

    let merges = verify_survivors(
        source,
        candidate,
        chain,
        [start(0), end(count - 1)],
        tolerance,
    )?;
    let mut cells = verify_loops(source, candidate, chain, &table, &forward, tolerance)?;
    verify_shells(source, candidate, own, links, &table)?;
    // Each edge may have been within tolerance of a different support. Check
    // the actual spatial displacement directly, also for reversed clocks.
    let mut curve_upper_mm = 0_f64;
    for (index, &link) in links.iter().enumerate() {
        let other = &source.edges[link].curve;
        let mut domain = other.domain();
        if !forward[index] {
            domain.reverse();
        }
        let mapped = curve_partition_agreement::mapped::verify(
            &edge.curve,
            other,
            [nodes[index], nodes[index + 1]],
            domain,
            tolerance,
            remaining(cells)?,
        )
        .map_err(wrap)?;
        if !mapped.accepted || !mapped.error_upper.is_finite() {
            return Err(refuse(
                "Could not prove agreement of the original and kept spatial curves",
            ));
        }
        curve_upper_mm = curve_upper_mm.max(mapped.error_upper);
        cells += mapped.cells;
    }
    Ok(SewProof {
        merges,
        curve_upper_mm,
        cells,
        tolerance_mm: tolerance,
    })
}

fn verify_survivors(
    source: &Model,
    candidate: &Model,
    chain: &SewnChain,
    endpoints: [usize; 2],
    tolerance: f64,
) -> Result<Vec<VertexMerge>> {
    let dropped = chain.dropped;
    let edge = &source.edges[dropped];
    let links = &chain.links;
    // Vertex bookkeeping: nothing moves; a distinct end vertex of the dropped
    // edge merges into the chain vertex only within the authorized bound.
    let total = source.vertices.len();
    let mut target: Vec<usize> = (0..total).collect();
    let mut merges = Vec::new();
    for (own_vertex, kept) in [
        (edge.vertices[0], endpoints[0]),
        (edge.vertices[1], endpoints[1]),
    ] {
        if own_vertex == kept {
            continue;
        }
        if edge.vertices.contains(&kept) {
            return Err(refuse("Chain ends are crossed against the dropped edge"));
        }
        match distance_upper(
            &source.vertices[own_vertex].point,
            &source.vertices[kept].point,
        ) {
            Some(gap) if gap <= tolerance => {
                target[own_vertex] = kept;
                merges.push(VertexMerge {
                    removed: source.1.vertices[own_vertex],
                    kept: source.1.vertices[kept],
                    upper_mm: if source.vertices[own_vertex].point == source.vertices[kept].point {
                        0.
                    } else {
                        gap
                    },
                });
            }
            _ => {
                return Err(refuse(
                    "Merged vertices are not within the authorized sewing tolerance",
                ));
            }
        }
    }
    let mut index_of = vec![usize::MAX; total];
    let mut survivors = 0;
    for vertex in 0..total {
        if target[vertex] == vertex {
            index_of[vertex] = survivors;
            survivors += 1;
        }
    }
    let vertex_map = |vertex: usize| index_of[target[vertex]];
    if candidate.vertices.len() != survivors || candidate.1.vertices.len() != survivors {
        return Err(refuse("Sewn candidate has an unexpected vertex count"));
    }
    for vertex in 0..total {
        if target[vertex] == vertex
            && (candidate.vertices[index_of[vertex]] != source.vertices[vertex]
                || candidate.1.vertices[index_of[vertex]] != source.1.vertices[vertex])
        {
            return Err(refuse("Sewn candidate moved or renamed a surviving vertex"));
        }
    }
    let edge_map = |index: usize| index - usize::from(index > dropped);
    if candidate.edges.len() + 1 != source.edges.len()
        || candidate.1.edges.len() != candidate.edges.len()
    {
        return Err(refuse("Sewn candidate must drop exactly one edge"));
    }
    for (index, old_edge) in source.edges.iter().enumerate() {
        if index == dropped {
            continue;
        }
        let new_edge = &candidate.edges[edge_map(index)];
        if new_edge.degenerate != old_edge.degenerate
            || new_edge.curve != old_edge.curve
            || new_edge.vertices != old_edge.vertices.map(vertex_map)
            || candidate.1.edges[edge_map(index)] != source.1.edges[index]
        {
            return Err(refuse("Sewn candidate modified a surviving edge"));
        }
    }
    if candidate.faces != source.faces
        || candidate.loops.len() != source.loops.len()
        || candidate.tolerance_mm != source.tolerance_mm
        || candidate.1.loops != source.1.loops
        || candidate.1.faces != source.1.faces
    {
        return Err(refuse(
            "Sewn candidate changed faces, loop ownership or the model tolerance",
        ));
    }
    if candidate.1.local_tolerances_mm != inherited_limits(source, chain, &target) {
        return Err(refuse("Sewn candidate changed a local tolerance"));
    }
    let mut sewed = source.1.sewed_edges.clone();
    sewed.remove(&source.1.edges[dropped]);
    sewed.extend(links.iter().map(|&link| source.1.edges[link]));
    if candidate.1.sewed_edges != sewed {
        return Err(refuse("Sewn candidate carries wrong sewed-edge markers"));
    }

    Ok(merges)
}

fn link_orientations(
    source: &Model,
    chain: &SewnChain,
    nodes: &[f64],
    tolerance: f64,
) -> Result<Vec<bool>> {
    let edge = &source.edges[chain.dropped];
    let links = &chain.links;
    // Chain geometry: every link end is bounded to the dropped curve at its
    // node, in exactly one direction.
    let bounded = |vertex: usize, parameter: f64| -> Result<bool> {
        let at = edge.curve.evaluate(parameter).map_err(wrap)?.point;
        Ok(matches!(
            distance_upper(&at, &source.vertices[vertex].point),
            Some(distance) if distance <= tolerance
        ))
    };
    let mut forward = Vec::with_capacity(links.len());
    for (index, &link) in links.iter().enumerate() {
        let [first, second] = source.edges[link].vertices;
        let ahead = bounded(first, nodes[index])? && bounded(second, nodes[index + 1])?;
        let back = bounded(second, nodes[index])? && bounded(first, nodes[index + 1])?;
        if ahead == back {
            return Err(refuse(
                "Chain link ends are not bounded to the dropped curve in exactly one direction",
            ));
        }
        forward.push(ahead);
    }
    Ok(forward)
}

fn verify_loops(
    source: &Model,
    candidate: &Model,
    chain: &SewnChain,
    table: &[Vec<Use>],
    forward: &[bool],
    tolerance: f64,
) -> Result<usize> {
    let dropped = chain.dropped;
    let links = &chain.links;
    let count = links.len();
    let own = table[dropped][0];
    let old = &source.loops[own.wire].coedges[own.slot];
    let edge_map = |index: usize| index - usize::from(index > dropped);
    // Loops: everything but the rewritten use is literally unchanged.
    let surface = &source.faces[own.face].surface;
    let [p0, p1] = old.pcurve.domain();
    let mut cells = 0;
    for (wire, old_loop) in source.loops.iter().enumerate() {
        let new_loop = &candidate.loops[wire];
        let mut next = 0;
        for (slot, coedge) in old_loop.coedges.iter().enumerate() {
            if (wire, slot) != (own.wire, own.slot) {
                let mut expected = coedge.clone();
                expected.edge = edge_map(coedge.edge);
                if new_loop.coedges.get(next) != Some(&expected) {
                    return Err(refuse("Sewn candidate modified an unrelated coedge"));
                }
                next += 1;
                continue;
            }
            let Some(children) = new_loop.coedges.get(next..next + count) else {
                return Err(refuse("Sewn use lost one of its chain coedges"));
            };
            let mut at = p0;
            for (order, child) in children.iter().enumerate() {
                let index = if old.reversed {
                    count - 1 - order
                } else {
                    order
                };
                let link = links[index];
                let other = table[link][0];
                if other.wire == own.wire {
                    return Err(refuse(
                        "Sewing two uses of one loop needs explicit seam ownership",
                    ));
                }
                let reversed = old.reversed ^ !forward[index];
                if child.edge != edge_map(link)
                    || child.reversed != reversed
                    || child.trim().is_some()
                    || child.pcurve.periodic
                {
                    return Err(refuse(
                        "Sewn use coedges are misordered, misoriented or carry a window",
                    ));
                }
                let [low, high] = child.pcurve.domain();
                if low != at || !(high > low) {
                    return Err(refuse(
                        "Sewn pcurve pieces do not tile the original pcurve clock",
                    ));
                }
                at = high;
                if count == 1 {
                    if child.pcurve != old.pcurve {
                        return Err(refuse("Sewn use changed its original pcurve"));
                    }
                } else {
                    let uv = curve_partition_agreement::certify(
                        &old.pcurve,
                        &child.pcurve,
                        PCURVE_PIECE_UV,
                        remaining(cells)?,
                    )
                    .map_err(wrap)?;
                    cells += uv.visited;
                    if !uv.agreement_proven {
                        return Err(refuse(
                            "Sewn pcurve piece does not reproduce the original pcurve",
                        ));
                    }
                }
                let lifted = lift::verify(
                    &source.edges[link].curve,
                    &child.pcurve,
                    surface,
                    reversed,
                    tolerance,
                    remaining(cells)?,
                )
                .map_err(wrap)?;
                cells += lifted.cells;
                if lifted.status != lift::Status::WithinTolerance {
                    return Err(refuse(
                        "Kept edge does not lift through the sewn use onto its support surface",
                    ));
                }
                let other_coedge = &source.loops[other.wire].coedges[other.slot];
                if (reversed ^ own.face_reversed) == (other_coedge.reversed ^ other.face_reversed) {
                    return Err(refuse(
                        "Both free uses traverse the sewn edge in the same direction; the faces are oriented against each other",
                    ));
                }
            }
            if at != p1 {
                return Err(refuse(
                    "Sewn pcurve pieces do not tile the original pcurve clock",
                ));
            }
            next += count;
        }
        if next != new_loop.coedges.len() {
            return Err(refuse("Sewn candidate added an unrelated coedge"));
        }
    }

    Ok(cells)
}

fn verify_shells(
    source: &Model,
    candidate: &Model,
    own: Use,
    links: &[usize],
    table: &[Vec<Use>],
) -> Result<()> {
    // Shells and bodies: at most the two open shells of the pair are merged,
    // and only a shell left without boundary edges may be flagged closed.
    let kept_shell = table[links[0]][0].shell;
    if links.iter().any(|&link| table[link][0].shell != kept_shell) {
        return Err(refuse("Chain links belong to different shells"));
    }
    let mut shells = source.shells.clone();
    let mut shell_ids = source.1.shells.clone();
    let mut bodies = source.bodies.clone();
    let mut merged = own.shell;
    if own.shell != kept_shell {
        let (keep, gone) = (own.shell.min(kept_shell), own.shell.max(kept_shell));
        if source.bodies.iter().any(|body| {
            std::iter::once(&body.outer_shell)
                .chain(&body.inner_shells)
                .any(|&index| index == keep || index == gone)
        }) {
            return Err(refuse("A shell owned by a body is not merged by sewing"));
        }
        let moved = shells.remove(gone);
        shells[keep].faces.extend(moved.faces);
        shell_ids.remove(gone);
        for body in &mut bodies {
            for index in std::iter::once(&mut body.outer_shell).chain(&mut body.inner_shells) {
                if *index > gone {
                    *index -= 1;
                }
            }
        }
        merged = keep;
    }
    if candidate.shells.len() != shells.len()
        || candidate.1.shells != shell_ids
        || candidate.bodies != bodies
        || candidate.1.bodies != source.1.bodies
    {
        return Err(refuse("Sewn candidate changed shell or body ownership"));
    }
    for (index, expected) in shells.iter().enumerate() {
        let actual = &candidate.shells[index];
        let closed_here = actual.closed
            && !expected.closed
            && index == merged
            && !has_boundary(candidate, index)?;
        if actual.faces != expected.faces || (actual.closed != expected.closed && !closed_here) {
            return Err(refuse(
                "Sewn candidate changed a shell beyond the sewn pair",
            ));
        }
    }
    candidate.validate().map_err(wrap)?;
    if source.persistent_naming_complete() && !candidate.persistent_naming_complete() {
        return Err(refuse(
            "Sewn candidate lost complete persistent topology identities",
        ));
    }
    Ok(())
}
