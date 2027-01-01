//! How the surface cuts one grid cell, for each of the 256 corner patterns.
//! The table is derived and not typed in. On a face with two inside corners across
//! from each other the inside corners stay apart; both cells at the face decide
//! alike, so the pieces always join. Diagonals that would lie in a face are avoided,
//! because the neighbour could use the same one and an edge would then have four
//! triangles.

/// Corner k of a cell has the offsets (k & 1, k >> 1 & 1, k >> 2 & 1).
pub(super) const EDGES: [[usize; 2]; 12] = [
    [0, 1],
    [2, 3],
    [4, 5],
    [6, 7],
    [0, 2],
    [1, 3],
    [4, 6],
    [5, 7],
    [0, 4],
    [1, 5],
    [2, 6],
    [3, 7],
];
/// Corners of each face, counterclockwise seen from outside the cell.
const FACES: [[usize; 4]; 6] = [
    [0, 2, 3, 1],
    [4, 5, 7, 6],
    [0, 1, 5, 4],
    [2, 6, 7, 3],
    [0, 4, 6, 2],
    [1, 3, 7, 5],
];

/// One closed ring of cut edges, seen counterclockwise from outside the body.
pub(super) struct Ring {
    pub edges: Vec<usize>,
    /// Triangles as positions in `edges`. Empty if the ring needs a middle point.
    pub triangles: Vec<[usize; 3]>,
}

pub(super) fn table() -> Vec<Vec<Ring>> {
    (0..256).map(rings).collect()
}

fn edge_between(a: usize, b: usize) -> usize {
    EDGES
        .iter()
        .position(|e| *e == [a.min(b), a.max(b)])
        .unwrap_or(0)
}

fn share_face(a: usize, b: usize) -> bool {
    FACES.iter().any(|f| {
        [a, b]
            .iter()
            .all(|&e| EDGES[e].iter().all(|c| f.contains(c)))
    })
}

/// Bit k of `pattern` is set if corner k is inside.
fn rings(pattern: usize) -> Vec<Ring> {
    let inside = |c: usize| pattern >> c & 1 == 1;
    let mut next = [None; 12];
    for face in FACES {
        for k in 0..4 {
            // A run of inside corners starts at k: its two ends join.
            if !inside(face[k]) || inside(face[(k + 3) % 4]) {
                continue;
            }
            let enter = edge_between(face[(k + 3) % 4], face[k]);
            let mut last = k;
            while inside(face[(last + 1) % 4]) {
                last += 1;
            }
            let leave = edge_between(face[last % 4], face[(last + 1) % 4]);
            next[enter] = Some(leave);
        }
    }
    let mut rings = Vec::new();
    for start in 0..12 {
        let mut edges = Vec::new();
        let mut at = start;
        while let Some(to) = next[at].take() {
            edges.push(at);
            at = to;
        }
        if !edges.is_empty() {
            let triangles = fan(&edges);
            rings.push(Ring { edges, triangles });
        }
    }
    rings
}

fn fan(edges: &[usize]) -> Vec<[usize; 3]> {
    let n = edges.len();
    for apex in 0..n {
        if (2..n - 1).all(|k| !share_face(edges[apex], edges[(apex + k) % n])) {
            return (1..n - 1)
                .map(|k| [apex, (apex + k) % n, (apex + k + 1) % n])
                .collect();
        }
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::*;

    fn corner(k: usize) -> V3 {
        std::array::from_fn(|a| (k >> a & 1) as f64)
    }

    #[test]
    fn every_pattern_uses_each_cut_edge_once() {
        for (pattern, rings) in table().iter().enumerate() {
            let mut used = [0; 12];
            for ring in rings {
                assert!(ring.edges.len() >= 3, "pattern {pattern}");
                for &e in &ring.edges {
                    used[e] += 1;
                }
                for t in &ring.triangles {
                    for k in 0..3 {
                        let (a, b) = (t[k], t[(k + 1) % 3]);
                        let n = ring.edges.len();
                        let side = (a + 1) % n == b || (b + 1) % n == a;
                        assert!(side || !share_face(ring.edges[a], ring.edges[b]));
                    }
                }
            }
            for (e, [a, b]) in EDGES.into_iter().enumerate() {
                let cut = (pattern >> a & 1) != (pattern >> b & 1);
                assert_eq!(used[e], usize::from(cut), "pattern {pattern} edge {e}");
            }
        }
    }

    #[test]
    fn a_single_inside_corner_is_seen_from_outside() {
        for c in 0..8 {
            let rings = rings(1 << c);
            assert_eq!(rings.len(), 1);
            let p = rings[0].triangles[0].map(|k| {
                let [a, b] = EDGES[rings[0].edges[k]];
                scale(add(corner(a), corner(b)), 0.5)
            });
            let normal = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            assert!(dot(normal, sub(p[0], corner(c))) > 0., "corner {c}");
        }
    }
}
