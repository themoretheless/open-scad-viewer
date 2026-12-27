use super::{combine::pairwise, *};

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
/// A plane of the mesh with material on both sides, if the mesh is not convex.
fn splitting_plane(mesh: &Mesh) -> Result<Option<([f64; 3], f64)>> {
    let vertices = mesh.positions.as_chunks::<3>().0;
    let tree = VertexTree::build(vertices);
    for t in mesh.indices.as_chunks::<3>().0 {
        let [a, b, c] = [mesh.point(t[0])?, mesh.point(t[1])?, mesh.point(t[2])?];
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let l = n[0].hypot(n[1]).hypot(n[2]);
        if l < 1e-16 {
            continue;
        }
        let n = n.map(|x| x / l);
        let d = n[0] * a[0] + n[1] * a[1] + n[2] * a[2];
        if tree.any_above(vertices, n, d, 1e-8) {
            return Ok(Some((n, d)));
        }
    }
    Ok(None)
}
/// Convex parts of one operand; every step looks at one piece and cuts it at most once.
struct Parts {
    pending: Vec<(Mesh, usize)>,
    done: Vec<Mesh>,
}
impl Parts {
    fn new(mesh: &Mesh) -> Self {
        Self {
            pending: vec![(mesh.clone(), 0)],
            done: vec![],
        }
    }
    async fn step(&mut self) -> Result<bool> {
        let Some((mesh, depth)) = self.pending.pop() else {
            return Ok(false);
        };
        if mesh.indices.is_empty() {
            return Ok(true);
        }
        if depth > 32 || self.done.len() >= 64 {
            return Err(input("Minkowski convex decomposition budget exceeded"));
        }
        let Some((n, d)) = splitting_plane(&mesh)? else {
            self.done.push(mesh);
            return Ok(true);
        };
        let cutter = solid::halfspace(&mesh, n, d)?;
        let inner = pairwise(&mesh, &cutter, Operation::Intersection).await?;
        let outer = pairwise(&mesh, &cutter, Operation::Difference).await?;
        if inner.indices.is_empty() || outer.indices.is_empty() {
            return Err(input("Minkowski decomposition reached numerical tolerance"));
        }
        self.pending.push((outer, depth + 1));
        self.pending.push((inner, depth + 1));
        Ok(true)
    }
}
/// Minkowski sum in steps: the convex parts of both operands, then the union of their sums.
pub(super) struct Minkowski {
    operands: [Parts; 2],
    next: usize,
    result: Mesh,
}
impl Minkowski {
    pub(super) fn new(a: &Mesh, b: &Mesh) -> Self {
        Self {
            operands: [Parts::new(a), Parts::new(b)],
            next: 0,
            result: solid::empty(),
        }
    }
    fn pairs(&self) -> usize {
        self.operands[0].done.len() * self.operands[1].done.len()
    }
    /// One bounded piece of work; `false` when nothing is left.
    pub(super) async fn step(&mut self) -> Result<bool> {
        for operand in &mut self.operands {
            if operand.step().await? {
                return Ok(true);
            }
        }
        if self.pairs() > 256 {
            return Err(input("Minkowski pair budget exceeded"));
        }
        if self.next == self.pairs() {
            return Ok(false);
        }
        let [left, right] = &self.operands;
        let (i, j) = (self.next / right.done.len(), self.next % right.done.len());
        let sum = solid::minkowski_in_steps(&left.done[i], &right.done[j]).await?;
        polygon_core::pause::pause().await;
        self.result = pairwise(&self.result, &sum, Operation::Union).await?;
        self.next += 1;
        Ok(true)
    }
    /// Pairs joined so far and in all; the number of pairs is known after the decomposition.
    pub(super) fn progress(&self) -> (u64, u64) {
        (self.next as u64, self.pairs().max(1) as u64)
    }
    pub(super) fn finish(self) -> Mesh {
        self.result
    }
}
pub(super) fn minkowski(a: &Mesh, b: &Mesh) -> Result<Mesh> {
    let mut sum = Minkowski::new(a, b);
    while polygon_core::pause::complete(sum.step())? {}
    Ok(sum.finish())
}
