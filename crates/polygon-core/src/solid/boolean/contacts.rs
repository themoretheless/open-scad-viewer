//! Solids that only touch. Where a result is pinched along an edge or at a corner, its surface
//! passes there several times. Every pass gets vertices of its own, so that each edge joins two
//! faces and each vertex has one ring of faces, as in the solids themselves.
use super::*;

/// The surface with its touching passes taken apart, or nothing when it is not closed.
pub(super) fn separate(mut mesh: Mesh, mut tags: Vec<u32>) -> Option<(Mesh, Vec<u32>)> {
    // A face with several edges to split takes a round for each of them.
    for _ in 0..8 {
        let pairs = pairs(&mesh)?;
        number(&mut mesh, &pairs);
        if !split(&mut mesh, &mut tags, pairs) {
            return Some((mesh, tags));
        }
    }
    None
}

/// Two faces that continue each other over an edge: the half-edge of one and that of the other.
/// Half-edge `3 * t + k` leaves corner `k` of triangle `t`.
type Pair = [usize; 2];

fn next(half: usize) -> usize {
    if half % 3 == 2 { half - 2 } else { half + 1 }
}

/// The faces around every edge, two by two. Where more than two meet, those on both sides of
/// the same piece of material belong together.
fn pairs(mesh: &Mesh) -> Option<Vec<Pair>> {
    let mut halves: Vec<(usize, usize, bool, usize)> = (0..mesh.indices.len())
        .map(|half| {
            let (from, to) = (mesh.indices[half], mesh.indices[next(half)]);
            (from.min(to), from.max(to), from > to, half)
        })
        .collect();
    halves.sort_unstable();
    let mut pairs = Vec::with_capacity(halves.len() / 2);
    for edge in halves.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
        if let [(.., false, half), (.., true, back)] = edge {
            pairs.push([*half, *back]);
            continue;
        }
        // Around the edge from its lower to its upper vertex, material follows a face that
        // runs down the edge and ends at a face that runs up.
        let (from, to) = (mesh.point(edge[0].0).ok()?, mesh.point(edge[0].1).ok()?);
        let axis = sub(to, from);
        let arms: Vec<Point> = edge
            .iter()
            .map(|&(.., half)| {
                mesh.point(mesh.indices[next(next(half))])
                    .map(|p| sub(p, from))
            })
            .collect::<Result<_>>()
            .ok()?;
        let side = cross(axis, arms[0]);
        let front = cross(side, axis);
        let turn = |arm: &Point| (dot(*arm, side) * norm(axis)).atan2(dot(*arm, front));
        let mut around: Vec<(f64, bool, usize)> = edge
            .iter()
            .zip(&arms)
            .map(|(&(_, _, down, half), arm)| (turn(arm), down, half))
            .collect();
        around.sort_by(|a, b| a.0.total_cmp(&b.0));
        if around.len() % 2 == 1 {
            return None;
        }
        let first = usize::from(!around[0].1);
        for i in (first..around.len() + first).step_by(2) {
            let (start, end) = (around[i], around[(i + 1) % around.len()]);
            if !start.1 || end.1 {
                return None;
            }
            pairs.push([end.2, start.2]);
        }
    }
    Some(pairs)
}

/// Gives every ring of faces around a vertex a vertex of its own; the first one keeps the old.
fn number(mesh: &mut Mesh, pairs: &[Pair]) {
    fn root(parent: &mut [usize], mut i: usize) -> usize {
        while parent[i] != i {
            parent[i] = parent[parent[i]];
            i = parent[i];
        }
        i
    }
    // Corners of the faces that continue each other around a vertex.
    let mut parent: Vec<usize> = (0..mesh.indices.len()).collect();
    for &[half, back] in pairs {
        for (a, b) in [(half, next(back)), (next(half), back)] {
            let (a, b) = (root(&mut parent, a), root(&mut parent, b));
            parent[a.max(b)] = a.min(b);
        }
    }
    let mut ring_of = vec![usize::MAX; mesh.positions.len() / 3];
    let mut named = vec![usize::MAX; mesh.indices.len()];
    for corner in 0..mesh.indices.len() {
        let ring = root(&mut parent, corner);
        if named[ring] == usize::MAX {
            let old = mesh.indices[corner];
            named[ring] = if ring_of[old] == usize::MAX {
                ring_of[old] = ring;
                old
            } else {
                let at = 3 * old;
                mesh.positions.extend_from_within(at..at + 3);
                mesh.positions.len() / 3 - 1
            };
        }
        mesh.indices[corner] = named[ring];
    }
}

/// Passes that share both ends of an edge get a middle point each. Tells whether one was left
/// for another round or added.
fn split(mesh: &mut Mesh, tags: &mut Vec<u32>, pairs: Vec<Pair>) -> bool {
    let mut known: Vec<(usize, usize, Pair)> = pairs
        .into_iter()
        .map(|pair| {
            let (from, to) = (mesh.indices[pair[0]], mesh.indices[next(pair[0])]);
            (from.min(to), from.max(to), pair)
        })
        .collect();
    known.sort_unstable();
    let mut done = vec![false; tags.len()];
    let mut any = false;
    for passes in known
        .chunk_by(|a, b| (a.0, a.1) == (b.0, b.1))
        .filter(|passes| passes.len() > 1)
    {
        any = true;
        if passes
            .iter()
            .flat_map(|pass| pass.2)
            .any(|half| done[half / 3])
        {
            continue;
        }
        for &(from, to, pair) in passes {
            let middle = mesh.positions.len() / 3;
            for k in 0..3 {
                mesh.positions
                    .push((mesh.positions[3 * from + k] + mesh.positions[3 * to + k]) / 2.);
            }
            for half in pair {
                done[half / 3] = true;
                let (end, across) = (mesh.indices[next(half)], mesh.indices[next(next(half))]);
                mesh.indices[next(half)] = middle;
                mesh.indices.extend([middle, end, across]);
                tags.push(tags[half / 3]);
            }
        }
    }
    any
}

#[cfg(test)]
mod tests {
    use super::super::tests::cubes;
    use super::*;

    fn apart(cells: &[[i32; 3]]) -> Mesh {
        let mesh = cubes(cells);
        assert!(validate_solid(&mesh).is_err());
        let tags = (0..mesh.indices.len() as u32 / 3).collect();
        let (apart, tags) = separate(mesh, tags).unwrap();
        validate_solid(&apart).unwrap();
        assert_eq!(apart.indices.len() / 3, tags.len());
        assert!((apart.inspect().unwrap().signed_volume_mm3 - cells.len() as f64).abs() < 1e-12);
        let mut budget = Budget {
            stage: "",
            work: 0,
            fragments: 0,
            options: Options::default(),
            arranged: false,
        };
        validation::touching_geometry(&apart, 1e-9, &mut budget).unwrap();
        validation::orientation(&apart, 1e-9, &mut budget).unwrap();
        assert!(validation::geometry(&apart, 1e-9, &mut budget).is_err());
        apart
    }

    #[test]
    fn cubes_that_touch_along_an_edge_or_at_a_corner_become_two() {
        assert_eq!(apart(&[[0; 3], [1, 1, 0]]).positions.len(), 3 * 16);
        assert_eq!(apart(&[[0; 3], [1, 1, 1]]).positions.len(), 3 * 16);
        // Four cubes around one corner, every two of them with a common edge.
        assert_eq!(
            apart(&[[0; 3], [1, 1, 0], [1, 0, 1], [0, 1, 1]])
                .positions
                .len(),
            3 * 32
        );
    }

    #[test]
    fn a_step_pattern_stays_one_surface_with_two_edges_in_one_place() {
        let mesh = apart(&[
            [0; 3],
            [1, 0, 0],
            [0, 1, 0],
            [1, 1, 0],
            [0, 0, 1],
            [1, 1, 1],
        ]);
        // The upper cubes stand on the lower four and touch each other: only the upper end of
        // their common edge is there twice.
        assert_eq!(mesh.positions.len(), 3 * (9 + 9 + 7 + 1));
    }

    #[test]
    fn a_pinched_edge_between_two_common_ends_gets_middle_points() {
        // Two notches that meet along an edge in the middle of a block.
        let mut cells = vec![];
        for z in 0..3 {
            cells.extend([[0, 0, z], [1, 1, z]]);
            if z != 1 {
                cells.extend([[1, 0, z], [0, 1, z]]);
            }
        }
        let welded = cubes(&cells);
        let mesh = apart(&cells);
        assert_eq!(mesh.positions.len(), welded.positions.len() + 3 * 2);
        assert_eq!(mesh.indices.len(), welded.indices.len() + 3 * 4);
    }

    #[test]
    fn random_cubes_become_a_solid_unless_nothing_touches() {
        let mut state = 7_u32;
        for _ in 0..200 {
            let mut cells = vec![];
            for i in 0..27 {
                state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                if state >> 30 == 0 || (state >> 28) % 3 == 0 {
                    cells.push([i % 3, i / 3 % 3, i / 9]);
                }
            }
            if !cells.is_empty() && validate_solid(&cubes(&cells)).is_err() {
                apart(&cells);
            }
        }
    }

    #[test]
    fn an_open_surface_is_given_back_as_nothing() {
        let mut mesh = cubes(&[[0; 3], [1, 1, 0]]);
        mesh.indices.truncate(mesh.indices.len() - 3);
        assert!(separate(mesh, vec![0; 23]).is_none());
    }
}
