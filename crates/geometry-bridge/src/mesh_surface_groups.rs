//! Connected selection patches. No handle registry, caching or buffer publication.
use crate::mesh_render::js_hypot3;
use crate::{Result, input};
use mesh_topology::weld::PointIndex;

/// Rows of edges up to this length are searched in place, longer ones are sorted first.
const SHORT_ROW: usize = 16;

/// Use of an edge by a triangle, kept in the row of the edge's smaller vertex.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Use {
    larger: u32,
    /// Twice the triangle, plus one when the triangle runs from the larger vertex to the smaller.
    triangle: u32,
}

fn find(parents: &mut [u32], mut i: u32) -> u32 {
    while parents[i as usize] != i {
        let parent = parents[i as usize];
        parents[i as usize] = parents[parent as usize];
        i = parents[i as usize];
    }
    i
}

/// For every vertex the first one at the same coordinates; zeros of both signs are equal.
fn first_at_point(stride: usize, vertices: &[f32], used: impl Fn(usize) -> bool) -> Vec<u32> {
    let at = |i: usize| {
        let i = i * stride;
        [vertices[i], vertices[i + 1], vertices[i + 2]].map(f64::from)
    };
    let count = vertices.len() / stride;
    let mut known = PointIndex::new(count);
    (0..count)
        .map(|i| {
            if used(i) {
                known.find_or_insert(at(i), i, at) as u32
            } else {
                u32::MAX
            }
        })
        .collect()
}

/// Connected smooth patches, matching the legacy host `inferSurfaceIds`
/// semantics: exact-coordinate welds, sharp/boundary/degenerate/non-manifold
/// barriers, and first-seen compact ids. Time and memory are linear.
pub fn surface_group_ids(
    stride: usize,
    vertices: &[f32],
    indices: &[u32],
    angle_degrees: f64,
) -> Result<Vec<u32>> {
    let count = indices.len() / 3;
    if !indices.len().is_multiple_of(3)
        || !(3..=64).contains(&stride)
        || !vertices.len().is_multiple_of(stride)
        || count > polygon_core::MAX_MESH_TRIANGLES
        || !angle_degrees.is_finite()
        || !(0. ..=60.).contains(&angle_degrees)
    {
        return Err(input("Invalid surface grouping input/budget"));
    }
    let vertex_count = vertices.len() / stride;
    if vertex_count > u32::MAX as usize / 2 {
        return Err(input("Invalid surface grouping input/budget"));
    }
    for point in vertices.chunks_exact(stride) {
        if !point[..3].iter().all(|v| v.is_finite()) {
            return Err(input("Nonfinite mesh position"));
        }
    }
    if indices.iter().any(|&i| i as usize >= vertex_count) {
        return Err(input("Invalid triangle index"));
    }
    let first = if vertex_count > indices.len() {
        let mut used = vec![false; vertex_count];
        for &i in indices {
            used[i as usize] = true;
        }
        first_at_point(stride, vertices, |i| used[i])
    } else {
        first_at_point(stride, vertices, |_| true)
    };

    let mut normals = Vec::with_capacity(count);
    let mut rows = vec![0_u32; vertex_count + 1];
    for t in indices.as_chunks::<3>().0 {
        let p = t.map(|i| {
            let i = i as usize * stride;
            [vertices[i], vertices[i + 1], vertices[i + 2]].map(f64::from)
        });
        let a: [f64; 3] = std::array::from_fn(|k| p[1][k] - p[0][k]);
        let b: [f64; 3] = std::array::from_fn(|k| p[2][k] - p[0][k]);
        let n = [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ];
        let length = js_hypot3(n);
        normals.push(if length == 0. {
            [0.; 3]
        } else {
            n.map(|x| x / length)
        });
        let v = t.map(|i| first[i as usize]);
        for i in 0..3 {
            rows[v[i].min(v[(i + 1) % 3]) as usize + 1] += 1;
        }
    }
    for i in 0..vertex_count {
        rows[i + 1] += rows[i];
    }
    let mut uses = vec![
        Use {
            larger: 0,
            triangle: 0
        };
        indices.len()
    ];
    let mut next = rows.clone();
    for (t, corners) in indices.as_chunks::<3>().0.iter().enumerate() {
        let v = corners.map(|i| first[i as usize]);
        for i in 0..3 {
            let (from, to) = (v[i], v[(i + 1) % 3]);
            let place = &mut next[from.min(to) as usize];
            uses[*place as usize] = Use {
                larger: from.max(to),
                triangle: 2 * t as u32 + u32::from(from > to),
            };
            *place += 1;
        }
    }

    let threshold = (angle_degrees * std::f64::consts::PI / 180.).cos() - 1e-12;
    let mut parents: Vec<u32> = (0..count as u32).collect();
    // Two triangles are joined through an edge that only they use, one in each direction.
    // Every union keeps the smaller triangle as the root, so the order of edges is irrelevant.
    let mut join = |a: Use, b: Use| {
        if a.triangle & 1 == b.triangle & 1 {
            return;
        }
        let (a, b) = (a.triangle / 2, b.triangle / 2);
        let (m, n) = (normals[a as usize], normals[b as usize]);
        if m[0] * n[0] + m[1] * n[1] + m[2] * n[2] >= threshold {
            let x = find(&mut parents, a);
            let y = find(&mut parents, b);
            parents[x.max(y) as usize] = x.min(y);
        }
    };
    for row in rows.windows(2) {
        let row = &mut uses[row[0] as usize..row[1] as usize];
        if row.len() > SHORT_ROW {
            row.sort_unstable();
            for edge in row.chunk_by(|a, b| a.larger == b.larger) {
                if let [a, b] = edge {
                    join(*a, *b);
                }
            }
            continue;
        }
        for (i, &a) in row.iter().enumerate() {
            if row[..i].iter().any(|u| u.larger == a.larger) {
                continue;
            }
            let mut others = row[i + 1..].iter().filter(|u| u.larger == a.larger);
            if let (Some(&b), None) = (others.next(), others.next()) {
                join(a, b);
            }
        }
    }

    // The root is the first triangle of its patch, so patches are numbered as they appear.
    let mut patches = 0;
    let mut result = vec![0; count];
    for i in 0..count as u32 {
        let root = find(&mut parents, i);
        result[i as usize] = if root == i {
            patches += 1;
            patches - 1
        } else {
            result[root as usize]
        };
    }
    Ok(result)
}

#[cfg(test)]
mod surface_group_tests {
    use super::surface_group_ids;

    fn stride6(points: &[[f32; 3]]) -> Vec<f32> {
        points
            .iter()
            .flat_map(|p| [p[0], p[1], p[2], 0., 0., 1.])
            .collect()
    }

    #[test]
    fn groups_connected_smooth_strip() {
        let vertices = stride6(&[[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]]);
        let ids = surface_group_ids(6, &vertices, &[0, 1, 2, 0, 2, 3], 30.).unwrap();
        assert_eq!(ids, vec![0, 0]);
    }

    #[test]
    fn exact_welds_preserve_winding_and_signed_zero() {
        let vertices = stride6(&[
            [0., 0., 0.],
            [1., 0., 0.],
            [0., 1., 0.],
            [-0., 1., 0.],
            [1., -0., 0.],
            [1., 1., 0.],
        ]);
        assert_eq!(
            surface_group_ids(6, &vertices, &[0, 1, 2, 3, 4, 5], 30.).unwrap(),
            [0, 0]
        );
        assert_eq!(
            surface_group_ids(6, &vertices, &[0, 1, 2, 4, 3, 5], 30.).unwrap(),
            [0, 1]
        );
    }

    #[test]
    fn degenerate_triangles_are_barriers_and_empty_mesh_is_supported() {
        let vertices = stride6(&[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]);
        assert_eq!(
            surface_group_ids(6, &vertices, &[0, 1, 2, 1, 0, 0], 30.).unwrap(),
            [0, 1]
        );
        assert!(surface_group_ids(6, &[], &[], 30.).unwrap().is_empty());
    }

    #[test]
    fn validates_unused_positions_and_sparse_indices() {
        let mut vertices = stride6(&[[0., 0., 0.], [1., 0., 0.], [0., 1., 0.], [9., 9., 9.]]);
        assert_eq!(
            surface_group_ids(6, &vertices, &[0, 1, 2], 30.).unwrap(),
            [0]
        );
        assert!(surface_group_ids(6, &vertices, &[0, 1, 4], 30.).is_err());
        vertices[18] = f32::INFINITY;
        assert!(surface_group_ids(6, &vertices, &[0, 1, 2], 30.).is_err());
        assert!(surface_group_ids(6, &vertices, &[], 30.).is_err());
    }

    #[test]
    fn refuses_invalid_layout_angles_and_triangle_budget() {
        for stride in [0, 2, 65] {
            assert!(surface_group_ids(stride, &[], &[], 30.).is_err());
        }
        assert!(surface_group_ids(6, &[0.; 5], &[], 30.).is_err());
        assert!(surface_group_ids(6, &[], &[0], 30.).is_err());
        for angle in [-1., 61., f64::NAN, f64::INFINITY] {
            assert!(surface_group_ids(6, &[], &[], angle).is_err());
        }
        let limit = 3 * polygon_core::MAX_MESH_TRIANGLES;
        assert!(surface_group_ids(6, &[0.; 18], &vec![0; limit + 3], 30.).is_err());
        assert_eq!(
            surface_group_ids(6, &[0.; 18], &vec![0; limit], 30.)
                .unwrap()
                .len(),
            limit / 3
        );
    }

    /// The same rules written with maps: an edge joins two triangles when nothing else uses it.
    fn by_definition(stride: usize, vertices: &[f32], indices: &[u32], angle: f64) -> Vec<u32> {
        use std::collections::{BTreeMap, HashMap};
        let point = |i: u32| {
            let i = i as usize * stride;
            [vertices[i], vertices[i + 1], vertices[i + 2]]
        };
        let key = |i: u32| point(i).map(|v| if v == 0. { 0 } else { v.to_bits() });
        let normal = |t: &[u32; 3]| {
            let p = t.map(|i| point(i).map(f64::from));
            let a: [f64; 3] = std::array::from_fn(|k| p[1][k] - p[0][k]);
            let b: [f64; 3] = std::array::from_fn(|k| p[2][k] - p[0][k]);
            let n = [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ];
            let length = crate::mesh_render::js_hypot3(n);
            n.map(|x| if length == 0. { 0. } else { x / length })
        };
        let triangles = indices.as_chunks::<3>().0;
        let mut edges = BTreeMap::<_, Vec<(usize, bool)>>::new();
        for (t, v) in triangles.iter().enumerate() {
            for i in 0..3 {
                let (a, b) = (key(v[i]), key(v[(i + 1) % 3]));
                edges
                    .entry((a.min(b), a.max(b)))
                    .or_default()
                    .push((t, a > b));
            }
        }
        let mut patch: Vec<usize> = (0..triangles.len()).collect();
        for uses in edges.values() {
            let [(a, reversed), (b, other)] = uses[..] else {
                continue;
            };
            let (m, n) = (normal(&triangles[a]), normal(&triangles[b]));
            let dot = m[0] * n[0] + m[1] * n[1] + m[2] * n[2];
            if reversed != other && dot >= angle.to_radians().cos() - 1e-12 {
                let (keep, drop) = (patch[a].min(patch[b]), patch[a].max(patch[b]));
                patch
                    .iter_mut()
                    .filter(|p| **p == drop)
                    .for_each(|p| *p = keep);
            }
        }
        let mut ids = HashMap::new();
        patch
            .iter()
            .map(|p| {
                let next = ids.len() as u32;
                *ids.entry(*p).or_insert(next)
            })
            .collect()
    }

    #[test]
    fn groups_match_the_definition_on_random_and_fan_meshes() {
        let mut state = 0x2545_f491_u32;
        let mut random = |below: u32| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            state % below
        };
        for round in 0..200 {
            let side = 2 + random(4);
            let vertices: Vec<f32> = (0..3 * (4 + random(40)))
                .map(|i| {
                    let v = random(side) as f32;
                    // Every third point lies a little off the grid, and zeros have both signs.
                    if i % 9 == 0 {
                        v + 0.1
                    } else if round % 2 == 0 {
                        -v
                    } else {
                        v
                    }
                })
                .collect();
            let count = vertices.len() as u32 / 3;
            let indices: Vec<u32> = (0..3 * random(60)).map(|_| random(count)).collect();
            for angle in [0., 30., 60.] {
                assert_eq!(
                    surface_group_ids(3, &vertices, &indices, angle).unwrap(),
                    by_definition(3, &vertices, &indices, angle),
                    "round {round}"
                );
            }
        }
        // A fan puts all edges of its centre into one long row; one blade in five stands up.
        let blades = 60_u32;
        let mut vertices = vec![0., 0., 0.];
        for i in 0..blades {
            let turn = f64::from(i) * std::f64::consts::TAU / f64::from(blades);
            let height = if i % 5 == 0 { 1. } else { 0. };
            vertices.extend([turn.cos() as f32, turn.sin() as f32, height]);
        }
        let mut indices: Vec<u32> = (0..blades)
            .flat_map(|i| [0, i + 1, (i + 1) % blades + 1])
            .collect();
        // The third blade is there twice, so its edges have too many uses.
        indices.extend([0, 3, 4]);
        let ids = surface_group_ids(3, &vertices, &indices, 20.).unwrap();
        assert_eq!(ids, by_definition(3, &vertices, &indices, 20.));
        assert!(ids.iter().max() > Some(&10));
    }

    #[test]
    fn stride_three_and_stride_six_have_identical_groups() {
        let points = [[0., 0., 0.], [1., 0., 0.], [1., 1., 0.], [0., 1., 0.]];
        let indices = [0, 1, 2, 0, 2, 3];
        assert_eq!(
            surface_group_ids(3, points.as_flattened(), &indices, 30.).unwrap(),
            surface_group_ids(6, &stride6(&points), &indices, 30.).unwrap(),
        );
    }

    #[test]
    fn keeps_disconnected_and_non_manifold_triangles_separate() {
        let vertices = stride6(&[
            [0., 0., 0.],
            [1., 0., 0.],
            [0., 1., 0.],
            [0., -1., 0.],
            [1., 1., 0.],
        ]);
        let ids = surface_group_ids(6, &vertices, &[0, 1, 2, 1, 0, 3, 0, 1, 4], 30.).unwrap();
        assert_eq!(ids, vec![0, 1, 2]);
    }
}
