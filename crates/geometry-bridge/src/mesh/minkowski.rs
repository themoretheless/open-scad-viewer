use super::*;

/// Vertex AABB hierarchy for the convex-decomposition plane scan. The exact
/// linear scan it replaces costs O(vertices) per triangle; a support query
/// against this tree is O(log n) on separated geometry and never prunes a node
/// that could contain a violating vertex (the AABB support is an upper bound
/// on every vertex dot inside it, minus a rounding guard), so the chosen split
/// plane — and therefore the decomposition — is unchanged.
struct VertexTree {
    nodes: Vec<VertexNode>,
    order: Vec<u32>,
}
struct VertexNode {
    lo: [f64; 3],
    hi: [f64; 3],
    children: Option<(u32, u32)>,
    start: u32,
    end: u32,
}
impl VertexTree {
    const LEAF: usize = 8;
    fn build(vertices: &[[f64; 3]]) -> VertexTree {
        let mut order: Vec<u32> = (0..vertices.len() as u32).collect();
        let mut nodes = Vec::new();
        if !order.is_empty() {
            let len = order.len();
            Self::build_node(vertices, &mut order, 0, len, &mut nodes);
        }
        VertexTree { nodes, order }
    }
    fn build_node(
        vertices: &[[f64; 3]],
        order: &mut [u32],
        start: usize,
        end: usize,
        nodes: &mut Vec<VertexNode>,
    ) -> u32 {
        let ids = &mut order[start..end];
        let mut lo = [f64::INFINITY; 3];
        let mut hi = [f64::NEG_INFINITY; 3];
        for &i in ids.iter() {
            let p = &vertices[i as usize];
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let at = nodes.len() as u32;
        nodes.push(VertexNode {
            lo,
            hi,
            children: None,
            start: start as u32,
            end: end as u32,
        });
        if ids.len() > Self::LEAF {
            let axis = (0..3)
                .max_by(|&a, &b| (hi[a] - lo[a]).total_cmp(&(hi[b] - lo[b])))
                .expect("0..3 is non-empty");
            let mid = ids.len() / 2;
            ids.select_nth_unstable_by(mid, |&a, &b| {
                vertices[a as usize][axis].total_cmp(&vertices[b as usize][axis])
            });
            let l = Self::build_node(vertices, order, start, start + mid, nodes);
            let r = Self::build_node(vertices, order, start + mid, end, nodes);
            nodes[at as usize].children = Some((l, r));
        }
        at
    }
    /// True iff some vertex has `dot(n, p) - d > eps`. Leaves are tested
    /// exactly; internal nodes are pruned only when the AABB support — an
    /// upper bound on every contained dot, minus a rounding guard — stays
    /// within the threshold, so the answer matches the linear scan.
    fn any_above(&self, vertices: &[[f64; 3]], n: [f64; 3], d: f64, eps: f64) -> bool {
        if self.nodes.is_empty() {
            return false;
        }
        let mut stack = vec![0u32];
        while let Some(i) = stack.pop() {
            let node = &self.nodes[i as usize];
            let support: f64 = (0..3)
                .map(|k| {
                    if n[k] >= 0. {
                        n[k] * node.hi[k]
                    } else {
                        n[k] * node.lo[k]
                    }
                })
                .sum();
            let guard = 1e-12 * (support.abs() + d.abs() + 1.);
            if support - d <= eps - guard {
                continue;
            }
            match node.children {
                Some((l, r)) => stack.extend([l, r]),
                None => {
                    if self.order[node.start as usize..node.end as usize]
                        .iter()
                        .any(|&i| {
                            let p = &vertices[i as usize];
                            n[0] * p[0] + n[1] * p[1] + n[2] * p[2] - d > eps
                        })
                    {
                        return true;
                    }
                }
            }
        }
        false
    }
}
fn convex_parts(mesh: &Mesh, depth: usize, parts: &mut Vec<Mesh>) -> Result<()> {
    if mesh.indices.is_empty() { return Ok(()); }
    if depth > 32 || parts.len() >= 64 { return Err(input("Minkowski convex decomposition budget exceeded")); }
    let mut split = None;
    let vertices = mesh.positions.as_chunks::<3>().0;
    let tree = VertexTree::build(vertices);
    for t in mesh.indices.as_chunks::<3>().0 {
        let [a, b, c] = [mesh.point(t[0])?, mesh.point(t[1])?, mesh.point(t[2])?];
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let l = n[0].hypot(n[1]).hypot(n[2]);
        if l < 1e-16 { continue; }
        let n = n.map(|x| x / l);
        let d = n[0] * a[0] + n[1] * a[1] + n[2] * a[2];
        if tree.any_above(vertices, n, d, 1e-8) { split = Some((n, d)); break; }
    }
    if let Some((n, d)) = split {
        let cutter = solid::halfspace(mesh, n, d)?;
        let a = boolean(mesh, &cutter, "intersection")?;
        let b = boolean(mesh, &cutter, "difference")?;
        if a.indices.is_empty() || b.indices.is_empty() {
            return Err(input("Minkowski decomposition reached numerical tolerance"));
        }
        convex_parts(&a, depth + 1, parts)?;
        convex_parts(&b, depth + 1, parts)?
    } else {
        parts.push(mesh.clone())
    }
    Ok(())
}
pub(super) fn minkowski(a: &Mesh, b: &Mesh) -> Result<Mesh> {
    let mut left = vec![];
    let mut right = vec![];
    convex_parts(a, 0, &mut left)?;
    convex_parts(b, 0, &mut right)?;
    if left.len() * right.len() > 256 {
        return Err(input("Minkowski pair budget exceeded"));
    }
    let mut result = solid::empty();
    for a in &left {
        for b in &right {
            let sum = solid::minkowski(a, b)?;
            result = boolean(&result, &sum, "union")?;
        }
    }
    Ok(result)
}
