//! Triangles of one surface that run through each other.
use crate::math::*;

/// Distances below this share of the unit size count as contact.
const TOUCH: f64 = 1e-9;

/// Triangles that cross or touch another one away from their common corners, in
/// ascending order. Coordinates are expected to be of size one.
pub(super) fn crossings(positions: &[V3], triangles: &[[u32; 3]]) -> Vec<u32> {
    let corners = |t: u32| triangles[t as usize].map(|i| positions[i as usize]);
    let boxes: Vec<[V3; 2]> = (0..triangles.len() as u32)
        .map(|t| {
            let p = corners(t);
            let side = |pick: fn(f64, f64) -> f64, by: f64| {
                std::array::from_fn(|k| pick(pick(p[0][k], p[1][k]), p[2][k]) + by)
            };
            [side(f64::min, -TOUCH), side(f64::max, TOUCH)]
        })
        .collect();
    let mut order: Vec<u32> = (0..triangles.len() as u32).collect();
    order.sort_by(|&a, &b| {
        let low = |t: u32| boxes[t as usize][0][0];
        low(a).total_cmp(&low(b)).then(a.cmp(&b))
    });
    let mut open: Vec<u32> = Vec::new();
    let mut found = Vec::new();
    for &t in &order {
        let own = boxes[t as usize];
        open.retain(|&o| boxes[o as usize][1][0] >= own[0][0]);
        for &o in &open {
            let other = boxes[o as usize];
            let apart = (1..3).any(|k| own[0][k] > other[1][k] || other[0][k] > own[1][k]);
            if !apart && cross_each_other(triangles, [t, o], [corners(t), corners(o)]) {
                found.extend([t, o]);
            }
        }
        open.push(t);
    }
    found.sort_unstable();
    found.dedup();
    found
}

fn cross_each_other(triangles: &[[u32; 3]], ids: [u32; 2], [p, q]: [[V3; 3]; 2]) -> bool {
    let [s, t] = ids.map(|i| triangles[i as usize]);
    let common = s.iter().filter(|i| t.contains(i)).count();
    match common {
        0 => {
            (0..3).any(|k| pierces([p[k], p[(k + 1) % 3]], q))
                || (0..3).any(|k| pierces([q[k], q[(k + 1) % 3]], p))
                || flat_overlap(p, q)
        }
        // Past the common corner, one opposite side has to run through the other triangle.
        1 => {
            let opposite = |own: [u32; 3], other: [u32; 3], p: [V3; 3]| {
                let k = (0..3).find(|&k| other.contains(&own[k])).unwrap_or(0);
                [p[(k + 1) % 3], p[(k + 2) % 3]]
            };
            pierces(opposite(s, t, p), q) || pierces(opposite(t, s, q), p)
        }
        // Folded flat onto each other.
        _ => {
            let (n, m) = (normal(p), normal(q));
            dot(n, m) < -0.9999 * norm(n) * norm(m)
        }
    }
}

fn normal(p: [V3; 3]) -> V3 {
    cross(sub(p[1], p[0]), sub(p[2], p[0]))
}

/// A segment with its ends on different sides of the plane, through the triangle.
fn pierces([a, b]: [V3; 2], q: [V3; 3]) -> bool {
    let n = normal(q);
    let (u, v) = (dot(n, sub(a, q[0])), dot(n, sub(b, q[0])));
    if u * v > 0. || u == v {
        return false;
    }
    let p = add(a, scale(sub(b, a), u / (u - v)));
    (0..3).all(|k| {
        let (from, to) = (q[k], q[(k + 1) % 3]);
        dot(cross(sub(to, from), sub(p, from)), n) >= 0.
    })
}

/// Two triangles in one plane that cover a common area.
fn flat_overlap(p: [V3; 3], q: [V3; 3]) -> bool {
    let n = normal(p);
    let length = norm(n);
    if q.iter()
        .any(|&r| dot(n, sub(r, p[0])).abs() > TOUCH * length)
    {
        return false;
    }
    // Apart when a side of one has the whole other triangle behind it.
    let split = |p: [V3; 3], q: [V3; 3]| {
        let n = normal(p);
        (0..3).any(|k| {
            let out = cross(sub(p[(k + 1) % 3], p[k]), n);
            q.iter().all(|&r| dot(out, sub(r, p[k])) >= 0.)
        })
    };
    !split(p, q) && !split(q, p)
}
