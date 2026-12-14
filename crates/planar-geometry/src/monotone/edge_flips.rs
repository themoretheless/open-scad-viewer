use super::*;

pub(super) struct Adjacency(FxHashMap<(u32, u32), usize>);

impl Adjacency {
    pub(super) fn new(triangles: &[[u32; 3]]) -> Self {
        let mut map = FxHashMap::default();
        for (t, tri) in triangles.iter().enumerate() {
            for k in 0..3 {
                map.insert((tri[k], tri[(k + 1) % 3]), t);
            }
        }
        Self(map)
    }
    fn set(&mut self, t: usize, tri: [u32; 3]) {
        for k in 0..3 {
            self.0.insert((tri[k], tri[(k + 1) % 3]), t);
        }
    }
    fn unset(&mut self, tri: [u32; 3]) {
        for k in 0..3 {
            self.0.remove(&(tri[k], tri[(k + 1) % 3]));
        }
    }
}

/// Replaces (a, b, c) and (b, a, d) by (c, a, d) and (c, d, b).
#[allow(clippy::too_many_arguments)]
fn flip(
    triangles: &mut [[u32; 3]],
    adjacency: &mut Adjacency,
    t1: usize,
    t2: usize,
    a: u32,
    b: u32,
    c: u32,
    d: u32,
) {
    adjacency.unset(triangles[t1]);
    adjacency.unset(triangles[t2]);
    triangles[t1] = [c, a, d];
    triangles[t2] = [c, d, b];
    adjacency.set(t1, triangles[t1]);
    adjacency.set(t2, triangles[t2]);
}

fn rotate_to(tri: [u32; 3], a: u32) -> [u32; 3] {
    match tri.iter().position(|&x| x == a) {
        Some(0) | None => tri,
        Some(1) => [tri[1], tri[2], tri[0]],
        _ => [tri[2], tri[0], tri[1]],
    }
}

/// Removes zero-area triangles produced by collinear chains: the middle
/// vertex lies on the opposite edge, which is flipped.
pub(super) fn repair_degenerate(
    poly: &Poly,
    triangles: &mut [[u32; 3]],
    adjacency: &mut Adjacency,
    work: &mut Work,
) -> Result<()> {
    let mut pending: Vec<usize> = (0..triangles.len())
        .filter(|&t| {
            let [a, b, c] = triangles[t];
            poly.orient(a, b, c) == 0
        })
        .collect();
    while let Some(t) = pending.pop() {
        work.charge(8)?;
        let [a, b, c] = triangles[t];
        if poly.orient(a, b, c) != 0 {
            continue;
        }
        // The vertex strictly between the other two along their line.
        let between = |m: u32, x: u32, y: u32| {
            let (pm, px, py) = (poly.p(m), poly.p(x), poly.p(y));
            (pm[0] - px[0]) * (pm[0] - py[0]) + (pm[1] - px[1]) * (pm[1] - py[1]) < 0.
        };
        let (m, x, y) = if between(a, b, c) {
            (a, b, c)
        } else if between(b, c, a) {
            (b, c, a)
        } else {
            (c, a, b)
        };
        // Triangle is (x, y, m) cyclically; flip edge (x, y).
        let Some(&t2) = adjacency.0.get(&(y, x)) else {
            return Err(error(
                "Profile triangulation produced a degenerate triangle",
            ));
        };
        let z = rotate_to(triangles[t2], y)[2];
        // flip of (x, y, m) and (y, x, z) gives (m, x, z) and (m, z, y).
        flip(triangles, adjacency, t, t2, x, y, m, z);
        for tt in [t, t2] {
            let [p, q, r] = triangles[tt];
            if poly.orient(p, q, r) == 0 {
                pending.push(tt);
            }
        }
    }
    Ok(())
}

/// Lawson flips toward the constrained Delaunay triangulation. Quality only:
/// stops silently when the work budget is spent.
pub(super) fn delaunay_flips(
    points: &[P],
    boundary_len: usize,
    triangles: &mut [[u32; 3]],
    adjacency: &mut Adjacency,
    work: &mut Work,
) {
    let mut stack: Vec<(u32, u32)> = adjacency
        .0
        .keys()
        .filter(|&&(a, b)| a < b && adjacency.0.contains_key(&(b, a)))
        .copied()
        .collect();
    stack.sort_unstable();
    let budget = 64 * triangles.len() + 1024;
    let mut flips = 0;
    while let Some((a, b)) = stack.pop() {
        if flips > budget || work.charge(4).is_err() {
            return;
        }
        let (Some(&t1), Some(&t2)) = (adjacency.0.get(&(a, b)), adjacency.0.get(&(b, a))) else {
            continue;
        };
        let c = rotate_to(triangles[t1], a)[2];
        let d = rotate_to(triangles[t2], b)[2];
        // During B-rep refinement, a fresh chord between two registered
        // boundary samples could also be emitted by the neighbouring face.
        if c == d || (c.max(d) as usize) < boundary_len {
            continue;
        }
        let [pa, pb, pc, pd] = [a, b, c, d].map(|i| points[i as usize]);
        if !certainly_incircle(pa, pb, pc, pd) {
            continue;
        }
        // The flipped triangles must both be strictly positive.
        if orient_exact(pc, pa, pd) <= 0 || orient_exact(pc, pd, pb) <= 0 {
            continue;
        }
        flip(triangles, adjacency, t1, t2, a, b, c, d);
        flips += 1;
        for (x, y) in [(a, d), (d, b), (b, c), (c, a)] {
            stack.push((x.min(y), x.max(y)));
        }
    }
}
