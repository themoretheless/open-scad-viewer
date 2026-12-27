//! Triangles of the kept part of a cut face. The border is already decided, so the
//! triangles always use exactly its edges; positions only choose between triangulations.
use super::Broken;
use crate::solid::boolean::operation::Vertices;
use planar_geometry::triangulation::{orientation, triangulate_mesh_profile};

type P2 = [f64; 2];

fn area(points: &[P2], ring: &[usize]) -> f64 {
    let origin = points[ring[0]];
    (0..ring.len())
        .map(|i| {
            let (a, b) = (points[ring[i]], points[ring[(i + 1) % ring.len()]]);
            (a[0] - origin[0]) * (b[1] - origin[1]) - (a[1] - origin[1]) * (b[0] - origin[0])
        })
        .sum::<f64>()
        / 2.
}
fn contains(points: &[P2], ring: &[usize], p: P2) -> bool {
    let mut inside = false;
    for i in 0..ring.len() {
        let (a, b) = (points[ring[i]], points[ring[(i + 1) % ring.len()]]);
        if (a[1] > p[1]) != (b[1] > p[1])
            && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            inside = !inside;
        }
    }
    inside
}
/// Strictly inside or on the border of a counterclockwise triangle.
fn covers(t: [P2; 3], p: P2) -> bool {
    (0..3).all(|k| orientation(t[k], t[(k + 1) % 3], p) >= 0)
}

/// Joins a hole to the ring around it by a pair of coincident edges.
fn bridge(points: &[P2], ring: &mut Vec<usize>, hole: &[usize]) {
    let start = (0..hole.len())
        .max_by(|&i, &j| points[hole[i]][0].total_cmp(&points[hole[j]][0]))
        .unwrap_or(0);
    let from = points[hole[start]];
    let distance = |i: usize| {
        let p = points[ring[i]];
        (p[0] - from[0]).hypot(p[1] - from[1])
    };
    let mut order: Vec<usize> = (0..ring.len()).collect();
    order.sort_by(|&i, &j| distance(i).total_cmp(&distance(j)));
    let blocked = |i: usize| {
        let to = points[ring[i]];
        let crosses = |ring: &[usize]| {
            (0..ring.len()).any(|k| {
                let (a, b) = (points[ring[k]], points[ring[(k + 1) % ring.len()]]);
                a != to
                    && b != to
                    && a != from
                    && b != from
                    && orientation(from, to, a) * orientation(from, to, b) <= 0
                    && orientation(a, b, from) * orientation(a, b, to) <= 0
            })
        };
        crosses(ring) || crosses(hole)
    };
    // The bridge must leave the ring into its inside.
    let opens = |i: usize| {
        let (before, at, after) = (
            points[ring[(i + ring.len() - 1) % ring.len()]],
            points[ring[i]],
            points[ring[(i + 1) % ring.len()]],
        );
        let (left, right) = (
            orientation(at, after, from) > 0,
            orientation(before, at, from) > 0,
        );
        if orientation(before, at, after) >= 0 {
            left && right
        } else {
            left || right
        }
    };
    let at = order
        .iter()
        .copied()
        .find(|&i| opens(i) && !blocked(i))
        .unwrap_or(order[0]);
    let mut joined = Vec::with_capacity(ring.len() + hole.len() + 2);
    joined.extend_from_slice(&ring[..=at]);
    joined.extend((0..=hole.len()).map(|k| hole[(start + k) % hole.len()]));
    joined.extend_from_slice(&ring[at..]);
    *ring = joined;
}

/// Cuts ears off a ring; always returns `ring.len() - 2` triangles.
fn clip(points: &[P2], mut ring: Vec<usize>, out: &mut Vec<[usize; 3]>) {
    let corner = |ring: &[usize], i: usize| {
        let n = ring.len();
        [ring[(i + n - 1) % n], ring[i], ring[(i + 1) % n]]
    };
    while ring.len() > 3 {
        let n = ring.len();
        let mut best: Option<(f64, usize)> = None;
        for i in 0..n {
            let ids = corner(&ring, i);
            let t = ids.map(|v| points[v]);
            if orientation(t[0], t[1], t[2]) <= 0 || ids[0] == ids[2] {
                continue;
            }
            // The most regular ear: its height over its longest side.
            let longest = (0..3)
                .map(|k| {
                    (t[k][0] - t[(k + 1) % 3][0]).powi(2) + (t[k][1] - t[(k + 1) % 3][1]).powi(2)
                })
                .fold(0., f64::max);
            let quality = area(points, &ids) / longest;
            if best.is_some_and(|(q, _)| q >= quality) {
                continue;
            }
            let free = ring.iter().all(|&v| {
                let p = points[v];
                ids.contains(&v) || p == t[0] || p == t[1] || p == t[2] || !covers(t, p)
            });
            if free {
                best = Some((quality, i));
            }
        }
        // Rounding can leave a sliver without a proper ear; its straightest corner changes the least.
        let at = best.map_or_else(
            || {
                (0..n)
                    .filter(|&i| corner(&ring, i)[0] != corner(&ring, i)[2])
                    .min_by(|&i, &j| {
                        let flat = |i: usize| area(points, &corner(&ring, i)).abs();
                        flat(i).total_cmp(&flat(j))
                    })
                    .unwrap_or(0)
            },
            |(_, i)| i,
        );
        out.push(corner(&ring, at));
        ring.remove(at);
    }
    if let [a, b, c] = ring[..] {
        out.push([a, b, c]);
    }
}

/// Directed border pieces after coincident points and overlapping edges are resolved.
/// The displaced solids may leave a strip of zero width between two of them; it is given out
/// as flat triangles, which keep the border exactly as the neighbouring faces see it.
fn resolve(
    points: &[P2],
    rings: Vec<Vec<usize>>,
    eps: f64,
    out: &mut Vec<[usize; 3]>,
) -> Vec<(usize, usize)> {
    let distance = |a: P2, b: P2| (a[0] - b[0]).hypot(a[1] - b[1]);
    let mut places = Vertices::new(eps);
    let mut distinct = Vec::new();
    let same: Vec<usize> = (0..points.len())
        .map(|i| {
            let place = places.insert([points[i][0], points[i][1], 0.]);
            if place == distinct.len() {
                distinct.push(i);
            }
            distinct[place]
        })
        .collect();
    let sorted = [0, 1].map(|k| {
        let mut order = distinct.clone();
        order.sort_by(|&i, &j| points[i][k].total_cmp(&points[j][k]));
        order
    });
    // Points beside an edge: the fewer of those over its width and those over its height.
    let beside = |p: P2, q: P2| {
        let along = |k: usize| {
            let (low, high) = (p[k].min(q[k]) - eps, p[k].max(q[k]) + eps);
            let first = sorted[k].partition_point(|&i| points[i][k] < low);
            &sorted[k][first..first + sorted[k][first..].partition_point(|&i| points[i][k] <= high)]
        };
        let (wide, high) = (along(0), along(1));
        if wide.len() < high.len() { wide } else { high }
    };
    let mut edges = std::collections::BTreeMap::<(usize, usize), i32>::new();
    for ring in rings {
        for k in 0..ring.len() {
            let (a, b) = (same[ring[k]], same[ring[(k + 1) % ring.len()]]);
            if a == b {
                continue;
            }
            let (p, q) = (points[a], points[b]);
            let length = distance(p, q);
            let u = [(q[0] - p[0]) / length, (q[1] - p[1]) / length];
            let mut on: Vec<(f64, usize)> = beside(p, q)
                .iter()
                .filter(|&&v| v != a && v != b)
                .filter_map(|&v| {
                    let d = [points[v][0] - p[0], points[v][1] - p[1]];
                    let along = d[0] * u[0] + d[1] * u[1];
                    (along > 0. && along < length && (d[0] * u[1] - d[1] * u[0]).abs() <= eps)
                        .then_some((along, v))
                })
                .collect();
            on.sort_by(|x, y| x.0.total_cmp(&y.0).then(x.1.cmp(&y.1)));
            let mut to = b;
            for (_, v) in on.into_iter().rev() {
                out.push([a, to, v]);
                *edges.entry((v, to)).or_default() += 1;
                to = v;
            }
            *edges.entry((a, to)).or_default() += 1;
        }
    }
    let mut left = Vec::new();
    for (&(a, b), &count) in &edges {
        let net = count - edges.get(&(b, a)).copied().unwrap_or(0);
        left.extend((0..net).map(|_| (a, b)));
    }
    left
}

/// Follows the border so that rings touching in a point stay separate.
fn trace(points: &[P2], mut edges: Vec<(usize, usize)>) -> Result<Vec<Vec<usize>>, Broken> {
    let mut rings = Vec::new();
    edges.sort_unstable();
    let mut used = vec![false; edges.len()];
    for start in 0..edges.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let (first, mut at) = edges[start];
        let mut from = first;
        let mut ring = vec![first];
        while at != first {
            ring.push(at);
            let back = [
                points[from][0] - points[at][0],
                points[from][1] - points[at][1],
            ];
            let range = edges.partition_point(|e| e.0 < at)..edges.partition_point(|e| e.0 <= at);
            // The first way out clockwise from the way back bounds the face on the left.
            let next = range.filter(|&i| !used[i]).min_by(|&i, &j| {
                let turn = |i: usize| {
                    let to = points[edges[i].1];
                    let d = [to[0] - points[at][0], to[1] - points[at][1]];
                    let angle =
                        (back[0] * d[1] - back[1] * d[0]).atan2(back[0] * d[0] + back[1] * d[1]);
                    if angle >= 0. {
                        std::f64::consts::TAU - angle
                    } else {
                        -angle
                    }
                };
                turn(i).total_cmp(&turn(j))
            });
            let next = next.ok_or(Broken("the border of a cut face is open"))?;
            used[next] = true;
            from = at;
            at = edges[next].1;
        }
        rings.push(ring);
    }
    Ok(rings)
}

/// Rings above this size go to the sweep, which does not search for the best triangles.
const SMALL: usize = 48;

fn sweep(points: &[P2], outer: &[usize], holes: &[Vec<usize>]) -> Option<Vec<[usize; 3]>> {
    let ring = |r: &[usize]| r.iter().map(|&v| points[v]).collect::<Vec<_>>();
    let count = outer.len() + holes.iter().map(Vec::len).sum::<usize>();
    let holes_at: Vec<_> = holes.iter().map(|h| ring(h)).collect();
    let mesh = triangulate_mesh_profile(&ring(outer), &holes_at).ok()?;
    let key = |p: P2| p.map(|x| (x + 0.).to_bits());
    let ids: rustc_hash::FxHashMap<_, _> = outer
        .iter()
        .chain(holes.iter().flatten())
        .map(|&v| (key(points[v]), v))
        .collect();
    let mut triangles = Vec::with_capacity(count);
    for t in mesh.indices.as_chunks::<3>().0 {
        let corner = |k: usize| ids.get(&key(mesh.positions[t[k] as usize])).copied();
        let mut ids = [corner(0)?, corner(1)?, corner(2)?];
        if area(points, &ids) < 0. {
            ids.swap(1, 2);
        }
        triangles.push(ids);
    }
    (triangles.len() == count + 2 * holes.len() - 2).then_some(triangles)
}

/// Triangulates rings that keep the face on their left.
pub(super) fn fill(
    points: &[P2],
    rings: Vec<Vec<usize>>,
    eps: f64,
) -> Result<Vec<[usize; 3]>, Broken> {
    let mut triangles = Vec::new();
    let edges = resolve(points, rings, eps, &mut triangles);
    let rings = trace(points, edges)?;
    if rings.iter().any(|r| r.len() < 3) {
        return Err(Broken("a cut face has a border of two edges"));
    }
    let total: f64 = rings.iter().map(|r| area(points, r)).sum();
    let flat = triangles.len();
    let (outer, mut holes): (Vec<_>, Vec<_>) =
        rings.into_iter().partition(|r| area(points, r) > 0.);
    let right = |r: &[usize]| {
        r.iter()
            .map(|&v| points[v][0])
            .fold(f64::NEG_INFINITY, f64::max)
    };
    holes.sort_by(|a, b| right(b).total_cmp(&right(a)));
    let mut faces: Vec<(Vec<usize>, Vec<Vec<usize>>)> =
        outer.into_iter().map(|r| (r, vec![])).collect();
    let mut loose = Vec::new();
    for hole in holes {
        // A hole may touch the ring in some of its corners, so the middle of its first edge decides.
        let (a, b) = (points[hole[0]], points[hole[1]]);
        let host = faces
            .iter_mut()
            .filter(|(r, _)| contains(points, r, [(a[0] + b[0]) / 2., (a[1] + b[1]) / 2.]))
            .min_by(|(a, _), (b, _)| area(points, a).total_cmp(&area(points, b)));
        match host {
            Some((_, holes)) => holes.push(hole),
            // A ring of rounding size that turned over: it has no face around it.
            None => loose.push(hole),
        }
    }
    faces.extend(loose.into_iter().map(|r| (r, vec![])));
    for (mut ring, holes) in faces {
        if ring.len() + holes.iter().map(Vec::len).sum::<usize>() > SMALL
            && let Some(mut found) = sweep(points, &ring, &holes)
        {
            triangles.append(&mut found);
            continue;
        }
        for hole in &holes {
            bridge(points, &mut ring, hole);
        }
        clip(points, ring, &mut triangles);
    }
    let covered: f64 = triangles[flat..]
        .iter()
        .map(|t| area(points, t).abs())
        .sum();
    // Overlapping triangles would cover more than the ring encloses.
    if covered - total > 1e-9 * total.abs() + 1e-12 {
        return Err(Broken("a cut face has no clean triangulation"));
    }
    Ok(triangles)
}
