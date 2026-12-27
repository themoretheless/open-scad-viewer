//! Exact indexed edge uses for mesh inspection and boundary construction.
//! This is not position welding or tolerance-based display edge extraction.

pub struct EdgeUses {
    uses: Vec<u64>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct EdgeCounts {
    pub boundary: usize,
    pub non_manifold: usize,
    pub orientation: usize,
}

#[cfg(test)]
fn key([a, b]: [usize; 2]) -> [usize; 2] {
    [a.min(b), a.max(b)]
}

// Validated indices fit the high 31-bit and low 32-bit endpoint fields.
// The final bit retains direction without changing canonical group order.
const _: () = assert!(3 * crate::MAX_SCENE_TRIANGLES as u64 <= 1_u64 << 31);
fn pack([a, b]: [usize; 2]) -> u64 {
    ((a.min(b) as u64) << 33) | ((a.max(b) as u64) << 1) | u64::from(a > b)
}

fn unpack(edge: u64) -> [usize; 2] {
    let low = (edge >> 33) as usize;
    let high = ((edge >> 1) & u32::MAX as u64) as usize;
    if edge & 1 == 0 {
        [low, high]
    } else {
        [high, low]
    }
}

/// Sorts the uses. They are first distributed by their lower end, which takes linear time
/// and leaves only the few uses of every vertex to compare.
fn sorted(mut uses: Vec<u64>) -> Vec<u64> {
    let lower = |edge: u64| (edge >> 33) as usize;
    let ends = uses.iter().map(|&edge| lower(edge) + 1).max().unwrap_or(0);
    // The table of a sparse numbering would be longer than the list itself.
    if ends > 4 * uses.len() + 1024 {
        uses.sort_unstable();
        return uses;
    }
    // While the uses are placed, `starts[v + 1]` is the next free place of vertex `v`.
    let mut starts = vec![0; ends + 2];
    for &edge in &uses {
        starts[lower(edge) + 2] += 1;
    }
    for i in 1..starts.len() {
        starts[i] += starts[i - 1];
    }
    let mut placed = vec![0; uses.len()];
    for &edge in &uses {
        let place = &mut starts[lower(edge) + 1];
        placed[*place] = edge;
        *place += 1;
    }
    for run in starts[..=ends].windows(2) {
        placed[run[0]..run[1]].sort_unstable();
    }
    placed
}

impl EdgeUses {
    /// Triangle triples with endpoints below 2^31. Panics on malformed input.
    pub fn new(indices: &[usize]) -> Self {
        assert!(
            indices.len().is_multiple_of(3),
            "Triangle indices must be triples"
        );
        assert!(
            indices.iter().all(|&i| (i as u64) < (1_u64 << 31)),
            "Edge endpoints exceed 31 bits"
        );
        let mut uses = Vec::with_capacity(indices.len());
        for &[a, b, c] in indices.as_chunks::<3>().0 {
            uses.extend([pack([a, b]), pack([b, c]), pack([c, a])]);
        }
        Self { uses: sorted(uses) }
    }

    fn groups(&self) -> impl Iterator<Item = &[u64]> {
        self.uses.chunk_by(|a, b| a >> 1 == b >> 1)
    }

    pub fn counts(&self) -> EdgeCounts {
        let mut counts = EdgeCounts::default();
        for uses in self.groups() {
            match uses.len() {
                1 => counts.boundary += 1,
                2 if uses[0] & 1 == uses[1] & 1 => counts.orientation += 1,
                3.. => counts.non_manifold += 1,
                _ => {}
            }
        }
        counts
    }

    /// Total number of distinct undirected edges.
    pub fn edge_count(&self) -> usize {
        self.groups().count()
    }

    pub fn defects(&self) -> (Vec<[usize; 2]>, Vec<[usize; 2]>) {
        let mut non_manifold = Vec::new();
        let mut orientation = Vec::new();
        for uses in self.groups() {
            let [a, b] = unpack(uses[0]);
            let edge = [a.min(b), a.max(b)];
            if uses.len() > 2 {
                non_manifold.push(edge);
            } else if uses.len() == 2 && uses[0] & 1 == uses[1] & 1 {
                orientation.push(edge);
            }
        }
        (non_manifold, orientation)
    }

    /// Directed boundary edges in the same canonical order as the former map.
    pub fn boundary(&self) -> impl Iterator<Item = [usize; 2]> + '_ {
        self.groups()
            .filter(|uses| uses.len() == 1)
            .map(|uses| unpack(uses[0]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn check(indices: &[usize]) {
        let mut reference = BTreeMap::<_, Vec<_>>::new();
        for tri in indices.as_chunks::<3>().0 {
            for i in 0..3 {
                let edge = [tri[i], tri[(i + 1) % 3]];
                reference.entry(key(edge)).or_default().push(edge);
            }
        }
        let actual = EdgeUses::new(indices);
        assert_eq!(
            actual.counts(),
            EdgeCounts {
                boundary: reference.values().filter(|uses| uses.len() == 1).count(),
                non_manifold: reference.values().filter(|uses| uses.len() > 2).count(),
                orientation: reference
                    .values()
                    .filter(|uses| uses.len() == 2 && uses[0][0] == uses[1][0])
                    .count(),
            }
        );
        assert_eq!(
            actual.boundary().collect::<Vec<_>>(),
            reference
                .values()
                .filter(|uses| uses.len() == 1)
                .map(|uses| uses[0])
                .collect::<Vec<_>>()
        );
        let canonical_uses = |uses: &[[usize; 2]]| {
            let mut uses = uses.to_vec();
            uses.sort_unstable();
            uses
        };
        assert_eq!(
            actual
                .groups()
                .map(|uses| canonical_uses(&uses.iter().copied().map(unpack).collect::<Vec<_>>()))
                .collect::<Vec<_>>(),
            reference
                .values()
                .map(|uses| canonical_uses(uses))
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn matches_map_for_boundaries_orientation_degeneracy_and_nonmanifold_edges() {
        for indices in [
            vec![],
            vec![0, 1, 2],
            vec![0, 1, 2, 0, 2, 3],
            vec![0, 1, 2, 0, 3, 2],
            vec![0, 1, 2, 1, 0, 3, 0, 1, 4],
            vec![0, 0, 1, 1, 1, 1],
            vec![0, 1, 2, 2, 1, 0],
        ] {
            check(&indices);
            check(&indices.into_iter().rev().collect::<Vec<_>>());
        }
    }

    #[test]
    fn packed_endpoints_cover_the_full_admitted_index_range() {
        let max = 3 * crate::MAX_SCENE_TRIANGLES - 1;
        for edge in [[0, 0], [0, max], [max, 0], [max - 1, max], [max, max]] {
            assert_eq!(unpack(pack(edge)), edge);
        }
        check(&[0, max - 1, max, max, max - 1, 0, max, max, 0]);
    }

    #[test]
    fn matches_map_for_dense_meshes_and_adversarial_orderings() {
        let mut indices = Vec::new();
        for y in 0..128 {
            for x in 0..128 {
                let a = y * 129 + x;
                indices.extend([a, a + 1, a + 130, a, a + 130, a + 129]);
            }
        }
        check(&indices);
        indices.reverse();
        check(&indices);
        check(&[0, 1, 2].repeat(crate::MAX_MESH_TRIANGLES));
    }

    #[test]
    fn uses_are_in_the_order_of_a_plain_sort() {
        let mut seed = 0x2545_f491_4f6c_dd1d_u64;
        for (vertices, count) in [(1, 3), (2, 9), (50, 3000), (4000, 3000), (1 << 31, 600)] {
            let uses: Vec<_> = (0..count)
                .map(|_| {
                    let mut end = || {
                        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                        ((seed >> 33) % vertices) as usize
                    };
                    pack([end(), end()])
                })
                .collect();
            let mut expected = uses.clone();
            expected.sort_unstable();
            assert_eq!(sorted(uses), expected);
        }
        assert!(sorted(Vec::new()).is_empty());
    }

    #[test]
    fn matches_map_for_deterministic_random_triangle_soups() {
        let mut seed = 0x64b478cd_u64;
        for vertices in [1, 2, 3, 17, 127, 1024] {
            for triangles in [1, 7, 64, 513, 4096] {
                let indices: Vec<_> = (0..triangles * 3)
                    .map(|_| {
                        seed = seed
                            .wrapping_mul(6364136223846793005)
                            .wrapping_add(1442695040888963407);
                        (seed >> 32) as usize % vertices
                    })
                    .collect();
                check(&indices);
            }
        }
    }
}
