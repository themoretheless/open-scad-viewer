use super::*;

/// Append a copy of vertex `v` to `positions`; returns the new vertex id.
fn duplicate_vertex(positions: &mut Vec<f64>, v: usize) -> usize {
    let point = [positions[v * 3], positions[v * 3 + 1], positions[v * 3 + 2]];
    positions.extend_from_slice(&point);
    positions.len() / 3 - 1
}

/// Group the triangles incident to a non-manifold edge (3+ uses) into
/// manifold shells: triangles connected through any *other* shared edge
/// belong to the same shell. Every shell beyond the first receives its own
/// copies of the edge endpoints. Returns the number of duplicated vertices.
/// Stops (atomically per shell) when the budget runs out.
pub(super) fn split_non_manifold_edges(
    positions: &mut Vec<f64>,
    triangles: &mut [[usize; 3]],
    budget: &mut Budget,
) -> usize {
    if !budget.charge(triangles.len() as u64) {
        return 0;
    }
    // Ordered traversal keeps shell ownership and new vertex IDs stable.
    // Only 3+-use edges matter, so keep just those from the sorted corners.
    let corners = sorted_corner_edges(triangles);
    let edge_tris: Vec<(EdgeKey, Vec<usize>)> = corners
        .chunk_by(|x, y| x.0 == y.0)
        .filter(|group| group.len() > 2)
        .map(|group| (group[0].0, group.iter().map(|c| c.1 / 3).collect()))
        .collect();
    drop(corners);
    let mut duplicated = 0usize;
    for (edge, tris) in &edge_tris {
        let edge = *edge;
        if !budget.charge(tris.len() as u64) {
            return duplicated;
        }
        // Union-find over incident triangles, joined by shared edges other
        // than `edge` itself.
        let mut parent: BTreeMap<usize, usize> = tris.iter().map(|&t| (t, t)).collect();
        fn find(parent: &mut BTreeMap<usize, usize>, x: usize) -> usize {
            let mut r = x;
            while parent[&r] != r {
                r = parent[&r];
            }
            let mut c = x;
            while parent[&c] != r {
                let n = parent[&c];
                parent.insert(c, r);
                c = n;
            }
            r
        }
        let tri_set: BTreeSet<usize> = tris.iter().copied().collect();
        let mut link_owner: BTreeMap<EdgeKey, usize> = BTreeMap::new();
        for &ti in &tri_set {
            for i in 0..3 {
                let key = edge_key(triangles[ti][i], triangles[ti][(i + 1) % 3]);
                if key == edge {
                    continue;
                }
                if let Some(&other) = link_owner.get(&key) {
                    if tri_set.contains(&other) {
                        let (ra, rb) = (find(&mut parent, other), find(&mut parent, ti));
                        if ra != rb {
                            parent.insert(ra, rb);
                        }
                    }
                } else {
                    link_owner.insert(key, ti);
                }
            }
        }
        // Group triangle ids by shell root, preserving first-shell-wins order.
        let mut shells: Vec<(usize, Vec<usize>)> = Vec::new();
        for &ti in tris {
            let root = find(&mut parent, ti);
            match shells.iter_mut().find(|(r, _)| *r == root) {
                Some((_, group)) => group.push(ti),
                None => shells.push((root, vec![ti])),
            }
        }
        // Shells beyond the first get private copies of both endpoints.
        for (_, group) in shells.iter().skip(1) {
            if !budget.take_split(2) {
                return duplicated;
            }
            let (new_a, new_b) = (
                duplicate_vertex(positions, edge.0),
                duplicate_vertex(positions, edge.1),
            );
            duplicated += 2;
            for &ti in group {
                for corner in triangles[ti].iter_mut() {
                    if *corner == edge.0 {
                        *corner = new_a;
                    } else if *corner == edge.1 {
                        *corner = new_b;
                    }
                }
            }
        }
    }
    duplicated
}

/// Give every disconnected fan component its own copy of the shared vertex.
/// Returns the number of duplicated vertices. Stops when the budget runs out
/// (the current vertex keeps its remaining corners).
pub(super) fn split_pinched_vertices(
    positions: &mut Vec<f64>,
    triangles: &mut [[usize; 3]],
    budget: &mut Budget,
) -> usize {
    if !budget.charge(triangles.len() as u64 * 3) {
        return 0;
    }
    // Corners per vertex: (triangle, slot, next, prev) link edge endpoints.
    let vertex_count = positions.len() / 3;
    let mut corners: Vec<Vec<(usize, usize, usize, usize)>> = vec![Vec::new(); vertex_count];
    for (ti, t) in triangles.iter().enumerate() {
        for slot in 0..3 {
            corners[t[slot]].push((ti, slot, t[(slot + 1) % 3], t[(slot + 2) % 3]));
        }
    }
    let mut duplicated = 0usize;
    for (v, list) in corners.iter().enumerate() {
        if list.len() < 2 {
            continue;
        }
        // Union corners whose link edges share a node.
        let mut parent: Vec<usize> = (0..list.len()).collect();
        fn find(parent: &mut [usize], x: usize) -> usize {
            let mut r = x;
            while parent[r] != r {
                r = parent[r];
            }
            let mut c = x;
            while parent[c] != r {
                let n = parent[c];
                parent[c] = r;
                c = n;
            }
            r
        }
        let mut node_owner: HashMap<usize, usize> = HashMap::new();
        for (ci, &(_, _, next, prev)) in list.iter().enumerate() {
            for node in [next, prev] {
                if let Some(&other) = node_owner.get(&node) {
                    let (ra, rb) = (find(&mut parent, other), find(&mut parent, ci));
                    if ra != rb {
                        parent[ra] = rb;
                    }
                } else {
                    node_owner.insert(node, ci);
                }
            }
        }
        // Components beyond the first get a private vertex copy.
        let mut seen_roots: HashMap<usize, usize> = HashMap::new();
        for (ci, &(ti, slot, _, _)) in list.iter().enumerate() {
            let root = find(&mut parent, ci);
            if seen_roots.is_empty() {
                seen_roots.insert(root, v);
            }
            let target = match seen_roots.get(&root) {
                Some(&t) => t,
                None => {
                    if !budget.take_split(1) {
                        return duplicated;
                    }
                    let copy = duplicate_vertex(positions, v);
                    duplicated += 1;
                    seen_roots.insert(root, copy);
                    copy
                }
            };
            if target != v {
                triangles[ti][slot] = target;
            }
        }
    }
    duplicated
}
