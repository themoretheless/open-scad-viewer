//! The surface prepared for charts: corners joined by position, triangles
//! without area set aside, neighbours, and normals without the noise.
use super::work::Work;
use crate::{
    Result,
    area_samples::{area_normal, direction},
    dense::Surface,
    math::*,
};

pub(super) const NONE: u32 = u32::MAX;
/// A triangle lower than this share of its longest side is a line: no atlas
/// has enough texels to show it.
const FLAT: f64 = 1e-6;
const CALM_PASSES: usize = 4;
/// Neighbours turned farther away than this cosine lie across a real edge.
const SAME_SIDE: f64 = 0.5;

pub(super) struct Mesh<'a> {
    pub surface: &'a Surface,
    /// Corners numbered by place, so separate corners per triangle and shared
    /// ones give the same neighbours.
    pub joined: Vec<[u32; 3]>,
    /// Triangles without a visible area.
    pub empty: Vec<bool>,
    /// Triangle across each edge (0-1, 1-2, 2-0).
    pub neighbours: Vec<[u32; 3]>,
    /// Unit normals averaged over neighbours. Noise tilts single triangles by
    /// tens of degrees; choosing photos by such normals would tear the surface
    /// into thousands of charts.
    calm: Vec<[f32; 3]>,
}

impl<'a> Mesh<'a> {
    pub fn new(surface: &'a Surface, work: &mut Work) -> Result<Self> {
        let joined = join(surface, work)?;
        let n = joined.len();
        let corners = |t: usize| surface.triangles[t].map(|i| surface.positions[i as usize]);
        let empty: Vec<bool> = (0..n)
            .map(|t| {
                let [a, b, c] = corners(t);
                let longest = [sub(b, a), sub(c, b), sub(a, c)]
                    .iter()
                    .fold(0., |m, &e| dot(e, e).max(m));
                let area = norm(area_normal([a, b, c]));
                area.is_nan() || area <= FLAT * longest
            })
            .collect();
        let neighbours = adjacency(&joined, &empty, work)?;
        let mut mesh = Self {
            surface,
            joined,
            empty,
            neighbours,
            calm: Vec::new(),
        };
        mesh.calm_normals(work)?;
        Ok(mesh)
    }
    pub fn len(&self) -> usize {
        self.joined.len()
    }
    pub fn corners(&self, t: usize) -> [V3; 3] {
        self.surface.triangles[t].map(|i| self.surface.positions[i as usize])
    }
    /// Normal scaled by twice the area.
    pub fn normal(&self, t: usize) -> V3 {
        area_normal(self.corners(t))
    }
    pub fn calm(&self, t: usize) -> V3 {
        self.calm[t].map(f64::from)
    }
    /// A triangle that is only a point or a doubled edge has no neighbours.
    pub fn collapsed(&self, t: usize) -> bool {
        let [a, b, c] = self.joined[t];
        a == b || b == c || c == a
    }

    fn calm_normals(&mut self, work: &mut Work) -> Result<()> {
        let own: Vec<[f32; 3]> = (0..self.len())
            .map(|t| {
                let n = if self.empty[t] {
                    [0.; 3]
                } else {
                    direction(self.normal(t))
                };
                n.map(|v| v as f32)
            })
            .collect();
        let mut calm = own.clone();
        for _ in 0..CALM_PASSES {
            let mut next = calm.clone();
            for t in 0..own.len() {
                work.spend(4)?;
                let mine = own[t].map(f64::from);
                let mut sum = calm[t].map(f64::from);
                for &n in &self.neighbours[t] {
                    if n == NONE {
                        continue;
                    }
                    let other = calm[n as usize].map(f64::from);
                    if dot(other, mine) > SAME_SIDE {
                        sum = add(sum, other);
                    }
                }
                next[t] = direction(sum).map(|v| v as f32);
            }
            calm = next;
        }
        self.calm = calm;
        Ok(())
    }
}

/// Number the corners by place instead of by vertex.
fn join(surface: &Surface, work: &mut Work) -> Result<Vec<[u32; 3]>> {
    let n = surface.positions.len();
    let mut used = vec![false; n];
    for &i in surface.triangles.iter().flatten() {
        used[i as usize] = true;
    }
    let mut order: Vec<u32> = (0..n as u32).filter(|&i| used[i as usize]).collect();
    work.spend(order.len() as u64 * 16)?;
    // Adding zero turns -0 into +0.
    let place = |i: u32| surface.positions[i as usize].map(|v| v + 0.);
    order.sort_unstable_by(|&i, &j| {
        let (p, q) = (place(i), place(j));
        (0..3)
            .fold(std::cmp::Ordering::Equal, |o, k| {
                o.then(p[k].total_cmp(&q[k]))
            })
            .then(i.cmp(&j))
    });
    let mut id = vec![NONE; n];
    for group in order.chunk_by(|&i, &j| place(i) == place(j)) {
        for &i in group {
            id[i as usize] = group[0];
        }
    }
    Ok(surface
        .triangles
        .iter()
        .map(|t| t.map(|i| id[i as usize]))
        .collect())
}

/// Surfaces fused from overlapping patches have edges with more than two
/// triangles; those are linked in a ring, so all of them still count as
/// connected. Where two or more triangles with area meet, those without area are
/// left out of the ring and only point at it: they must not cut the surface.
fn adjacency(joined: &[[u32; 3]], empty: &[bool], work: &mut Work) -> Result<Vec<[u32; 3]>> {
    let mut edges = Vec::with_capacity(joined.len() * 3);
    for (t, triangle) in joined.iter().enumerate() {
        let [a, b, c] = *triangle;
        if a == b || b == c || c == a {
            continue;
        }
        for k in 0..3 {
            let (a, b) = (triangle[k], triangle[(k + 1) % 3]);
            edges.push((
                (a.min(b) as u64) << 32 | a.max(b) as u64,
                empty[t],
                t as u32,
                k as u8,
            ));
        }
    }
    work.spend(edges.len() as u64 * 8)?;
    edges.sort_unstable();
    let mut result = vec![[NONE; 3]; joined.len()];
    for group in edges.chunk_by(|a, b| a.0 == b.0) {
        if group.len() < 2 {
            continue;
        }
        let solid = group.iter().filter(|e| !e.1).count();
        let ring = if solid < 2 { group.len() } else { solid };
        for (i, &(_, _, t, k)) in group.iter().enumerate() {
            result[t as usize][k as usize] = group[(i + 1) % ring].2;
        }
    }
    Ok(result)
}

/// Triangles reachable from `start` over edges, in a fixed order.
pub(super) fn flood(
    start: usize,
    neighbours: &[[u32; 3]],
    seen: &mut [bool],
    belongs: impl Fn(usize) -> bool,
) -> Vec<u32> {
    let mut region = vec![start as u32];
    seen[start] = true;
    let mut next = 0;
    while next < region.len() {
        for &n in &neighbours[region[next] as usize] {
            if n != NONE && !seen[n as usize] && belongs(n as usize) {
                seen[n as usize] = true;
                region.push(n);
            }
        }
        next += 1;
    }
    region
}
