//! Fewer triangles for a closed surface that has to stay closed.
//!
//! Edges are merged in the order of the quadric error. A merge happens only where it
//! keeps the surface a two-manifold: the two ends share exactly the corners opposite to
//! the edge, and both of those keep three neighbours. No triangle may turn over or
//! become a splinter. What merging alone cannot promise, that far parts do not cross
//! each other, is checked at the end; merging on a little may remove a crossing. If not,
//! merging starts again and leaves the places of the crossings as they were.
use super::super::{Surface, cancelled};
use super::crossing;
use crate::{Result, math::*};
use std::{
    cmp::{Ordering, Reverse},
    collections::{BinaryHeap, HashMap},
};

/// Limits of `max_triangles`. The check for crossings looks at pairs of triangles.
pub const REDUCED_TRIANGLES: std::ops::RangeInclusive<usize> = 100..=50_000;
/// Shares of the limit to look for a valid surface at.
const STEPS: [f64; 3] = [1., 0.85, 0.7];
/// Fresh starts that leave the places of earlier crossings alone.
const ATTEMPTS: usize = 5;
/// Rounds over all edges: merges open places that were closed before.
const ROUNDS: usize = 8;
/// Smallest shape of a new triangle: 1 for equal sides, 0 for a line.
const MIN_SHAPE: f64 = 0.06;
/// Smallest cosine between the old and the new normal of a triangle.
const MIN_TURN: f64 = 0.3;
/// Largest change of the volume, relative to it. Solid parts stay within a percent; thin
/// walls lose more of their volume at the same distance from the original.
const MAX_VOLUME_CHANGE: f64 = 0.1;

/// Merge edges of a closed, outward oriented surface until at most `max_triangles` are
/// left. The result is checked: closed, two-manifold, oriented outward and free of
/// crossings. An error says that no such surface was found.
pub fn reduce_closed(
    surface: &Surface,
    max_triangles: usize,
    mut progress: impl FnMut(&str, usize, usize) -> bool,
) -> Result<Surface> {
    if !REDUCED_TRIANGLES.contains(&max_triangles) {
        return Err(crate::error(format!(
            "A reduced body needs a limit of {} to {} triangles",
            REDUCED_TRIANGLES.start(),
            REDUCED_TRIANGLES.end()
        )));
    }
    if surface.triangles.len() > super::super::limits::MAX_SURFACE_TRIANGLES {
        return Err(crate::error("Body to reduce exceeds the triangle budget"));
    }
    let volume = check_closed(surface)?;
    let bounds = point_bounds(&surface.positions)?;
    let size = (0..3).map(|k| bounds.max[k] - bounds.min[k]);
    let size = size.fold(0., f64::max);
    let unit = surface.positions.iter();
    let unit: Vec<V3> = unit
        .map(|&p| scale(sub(p, bounds.min), 1. / size))
        .collect();
    let mut kept = vec![false; surface.positions.len()];
    for _ in 0..ATTEMPTS {
        let mut work = Work::new(surface, &unit, &kept);
        let mut crossed = false;
        for (step, share) in STEPS.into_iter().enumerate() {
            cancelled(&mut progress, "reduce", step, STEPS.len())?;
            work.run((max_triangles as f64 * share) as usize, &mut progress)?;
            if work.left > max_triangles {
                return Err(crate::error(format!(
                    "The closed body does not fit into {max_triangles} triangles"
                )));
            }
            let mut result = work.result();
            let wrong = crossing::crossings(&result.positions, &result.triangles);
            if !wrong.is_empty() {
                keep_places(&unit, &result, &wrong, &mut kept);
                crossed = true;
                continue;
            }
            for p in &mut result.positions {
                *p = add(scale(*p, size), bounds.min);
            }
            let after = check_closed(&result)?;
            if (after / volume - 1.).abs() <= MAX_VOLUME_CHANGE {
                return Ok(result);
            }
        }
        if !crossed {
            break;
        }
    }
    Err(crate::error(format!(
        "No valid body with at most {max_triangles} triangles was found"
    )))
}

/// Mark the original vertices in the boxes around the named triangles.
fn keep_places(original: &[V3], result: &Surface, triangles: &[u32], kept: &mut [bool]) {
    for &t in triangles {
        let p = result.triangles[t as usize].map(|i| result.positions[i as usize]);
        let low: V3 = std::array::from_fn(|k| p[0][k].min(p[1][k]).min(p[2][k]));
        let high: V3 = std::array::from_fn(|k| p[0][k].max(p[1][k]).max(p[2][k]));
        for (place, kept) in original.iter().zip(&mut *kept) {
            *kept |= (0..3).all(|k| (low[k]..=high[k]).contains(&place[k]));
        }
    }
}

/// Volume of a surface that is closed, two-manifold and oriented outward; an error
/// names what is wrong otherwise. Crossings are not looked for.
pub fn check_closed(surface: &Surface) -> Result<f64> {
    let n = surface.positions.len();
    let wrong = |what: &str| Err(crate::error(format!("Not a closed body: {what}")));
    if surface.triangles.len() < 4 || surface.colors.len() != n {
        return wrong("no triangles or colours missing");
    }
    if surface.positions.iter().flatten().any(|v| !v.is_finite())
        || surface.triangles.iter().flatten().any(|&i| i as usize >= n)
    {
        return wrong("a wrong coordinate or index");
    }
    let mut next = HashMap::with_capacity(surface.triangles.len() * 3);
    let mut degree = vec![0u32; n];
    let mut first = vec![u32::MAX; n];
    let mut volume = 0.;
    for t in &surface.triangles {
        for k in 0..3 {
            let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
            if a == b || next.insert((a, b), c).is_some() {
                return wrong("an edge with more than two triangles or two directions");
            }
            degree[a as usize] += 1;
            first[a as usize] = b;
        }
        let p = t.map(|i| sub(surface.positions[i as usize], surface.positions[0]));
        if norm(cross(sub(p[1], p[0]), sub(p[2], p[0]))) <= 0. {
            return wrong("a triangle without area");
        }
        volume += dot(p[0], cross(p[1], p[2])) / 6.;
    }
    if next.keys().any(|&(a, b)| !next.contains_key(&(b, a))) {
        return wrong("an open edge");
    }
    for v in 0..n {
        let (mut at, mut count) = (first[v], 0);
        if at == u32::MAX {
            return wrong("an unused vertex");
        }
        while count <= degree[v] {
            at = next[&(v as u32, at)];
            count += 1;
            if at == first[v] {
                break;
            }
        }
        if count != degree[v] {
            return wrong("parts that touch in one vertex");
        }
    }
    if volume > 0. {
        Ok(volume)
    } else {
        wrong("it is turned inside out")
    }
}

/// Symmetric matrix, vector and constant of a sum of squared plane distances.
#[derive(Clone, Copy, Default)]
struct Quadric([f64; 10]);
impl Quadric {
    fn plane(n: V3, d: f64, weight: f64) -> Self {
        let [a, b, c] = n;
        let all = [
            a * a,
            a * b,
            a * c,
            b * b,
            b * c,
            c * c,
            a * d,
            b * d,
            c * d,
            d * d,
        ];
        Self(all.map(|v| v * weight))
    }
    fn plus(&self, other: &Self) -> Self {
        Self(std::array::from_fn(|i| self.0[i] + other.0[i]))
    }
    fn at(&self, p: V3) -> f64 {
        let q = &self.0;
        let [x, y, z] = p;
        let square = q[0] * x * x + q[3] * y * y + q[5] * z * z;
        let mixed = q[1] * x * y + q[2] * x * z + q[4] * y * z;
        (square + 2. * (mixed + q[6] * x + q[7] * y + q[8] * z) + q[9]).max(0.)
    }
    /// Place with the smallest error, where the planes fix one.
    fn best(&self) -> Option<V3> {
        let q = &self.0;
        let rows = [[q[0], q[1], q[2]], [q[1], q[3], q[4]], [q[2], q[4], q[5]]];
        let trace = q[0] + q[3] + q[5];
        let det = dot(rows[0], cross(rows[1], rows[2]));
        if det.is_nan() || det <= 1e-4 * trace.powi(3) {
            return None;
        }
        let b = [-q[6], -q[7], -q[8]];
        let columns = [
            cross(rows[1], rows[2]),
            cross(rows[2], rows[0]),
            cross(rows[0], rows[1]),
        ];
        Some(std::array::from_fn(|k| {
            (0..3).map(|i| columns[i][k] * b[i]).sum::<f64>() / det
        }))
    }
}

/// A possible merge; stale when one of its ends has changed since.
#[derive(PartialEq)]
struct Merge {
    cost: f64,
    ends: [u32; 2],
    stamps: [u32; 2],
}
impl Eq for Merge {}
impl Ord for Merge {
    fn cmp(&self, other: &Self) -> Ordering {
        let cost = self.cost.total_cmp(&other.cost);
        cost.then_with(|| (self.ends, self.stamps).cmp(&(other.ends, other.stamps)))
    }
}
impl PartialOrd for Merge {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

struct Work {
    /// Vertices that stay as they are.
    kept: Vec<bool>,
    place: Vec<V3>,
    color: Vec<[f32; 3]>,
    weight: Vec<f32>,
    /// Removed triangles have equal corners.
    faces: Vec<[u32; 3]>,
    around: Vec<Vec<u32>>,
    error: Vec<Quadric>,
    stamp: Vec<u32>,
    left: usize,
}

impl Work {
    fn new(surface: &Surface, place: &[V3], kept: &[bool]) -> Self {
        let n = place.len();
        let mut around = vec![Vec::new(); n];
        let mut error = vec![Quadric::default(); n];
        for (f, t) in surface.triangles.iter().enumerate() {
            let p = t.map(|i| place[i as usize]);
            let normal = cross(sub(p[1], p[0]), sub(p[2], p[0]));
            let area = norm(normal);
            let direction = scale(normal, 1. / area);
            let plane = Quadric::plane(direction, -dot(direction, p[0]), area);
            for &i in t {
                around[i as usize].push(f as u32);
                error[i as usize] = error[i as usize].plus(&plane);
            }
        }
        Self {
            kept: kept.to_vec(),
            place: place.to_vec(),
            color: surface.colors.iter().map(|c| c.map(f32::from)).collect(),
            weight: vec![1.; n],
            faces: surface.triangles.clone(),
            around,
            error,
            stamp: vec![0; n],
            left: surface.triangles.len(),
        }
    }

    fn run(
        &mut self,
        target: usize,
        progress: &mut impl FnMut(&str, usize, usize) -> bool,
    ) -> Result<()> {
        let start = self.left;
        let mut ring = Vec::new();
        for _ in 0..ROUNDS {
            let before = self.left;
            let mut queue = BinaryHeap::with_capacity(self.left * 3 / 2);
            for t in &self.faces {
                for (a, b) in [(t[0], t[1]), (t[1], t[2]), (t[2], t[0])] {
                    if a < b {
                        queue.push(self.merge(a, b));
                    }
                }
            }
            let mut step = 0;
            while self.left > target
                && let Some(Reverse(merge)) = queue.pop()
            {
                step += 1;
                if step % 4096 == 0 {
                    cancelled(progress, "reduce-merge", start - self.left, start - target)?;
                }
                let [a, b] = merge.ends;
                let now = [self.stamp[a as usize], self.stamp[b as usize]];
                if now != merge.stamps || !self.apply(a, b) {
                    continue;
                }
                self.neighbours(a, &mut ring);
                queue.extend(ring.iter().map(|&c| self.merge(a.min(c), a.max(c))));
            }
            if self.left <= target || self.left == before {
                break;
            }
        }
        Ok(())
    }

    fn merge(&self, a: u32, b: u32) -> Reverse<Merge> {
        Reverse(Merge {
            cost: self.target(a as usize, b as usize).1,
            ends: [a, b],
            stamps: [self.stamp[a as usize], self.stamp[b as usize]],
        })
    }

    /// Where the ends of an edge meet, and what it costs. A small share of the squared
    /// length keeps flat parts evenly divided.
    fn target(&self, a: usize, b: usize) -> (V3, f64) {
        let (p, q) = (self.place[a], self.place[b]);
        let sum = self.error[a].plus(&self.error[b]);
        let length = norm(sub(p, q));
        let middle = scale(add(p, q), 0.5);
        let spread = 1e-4 * length.powi(4);
        let free = sum.best().filter(|&r| norm(sub(r, middle)) <= length);
        let found = free.unwrap_or_else(|| {
            let ends = [middle, p, q].into_iter();
            ends.min_by(|&r, &s| sum.at(r).total_cmp(&sum.at(s)))
                .unwrap_or(middle)
        });
        (found, sum.at(found) + spread)
    }

    fn neighbours(&self, v: u32, out: &mut Vec<u32>) {
        out.clear();
        for &f in &self.around[v as usize] {
            out.extend(self.faces[f as usize].iter().filter(|&&i| i != v));
        }
        out.sort_unstable();
        out.dedup();
    }

    /// Move `b` into `a`, if the surface stays a two-manifold without turned triangles.
    fn apply(&mut self, a: u32, b: u32) -> bool {
        if self.kept[a as usize] || self.kept[b as usize] {
            return false;
        }
        let (mut near, mut far) = (Vec::new(), Vec::new());
        self.neighbours(a, &mut near);
        self.neighbours(b, &mut far);
        near.retain(|i| far.binary_search(i).is_ok());
        let [c, d] = near[..] else {
            return false;
        };
        // On a closed two-manifold a vertex has as many neighbours as triangles.
        if [c, d].iter().any(|&i| self.around[i as usize].len() <= 3) {
            return false;
        }
        let (ai, bi) = (a as usize, b as usize);
        let (place, _) = self.target(ai, bi);
        for &f in self.around[ai].iter().chain(&self.around[bi]) {
            let t = self.faces[f as usize];
            if t.contains(&a) && t.contains(&b) {
                continue;
            }
            let old = t.map(|i| self.place[i as usize]);
            let new: [V3; 3] = std::array::from_fn(|k| {
                let moved = t[k] == a || t[k] == b;
                if moved { place } else { old[k] }
            });
            let ((n, before), (m, after)) = (shape(old), shape(new));
            if after.is_nan()
                || after < MIN_SHAPE.min(before)
                || dot(n, m) < MIN_TURN * norm(n) * norm(m)
            {
                return false;
            }
        }
        let moved = std::mem::take(&mut self.around[bi]);
        for f in moved {
            let t = &mut self.faces[f as usize];
            if t.contains(&a) {
                *t = [0; 3];
                for i in [a, c, d] {
                    self.around[i as usize].retain(|&g| g != f);
                }
                self.left -= 1;
            } else {
                *t = t.map(|i| if i == b { a } else { i });
                self.around[ai].push(f);
            }
        }
        let (u, v) = (self.weight[ai], self.weight[bi]);
        self.color[ai] =
            std::array::from_fn(|k| (self.color[ai][k] * u + self.color[bi][k] * v) / (u + v));
        self.weight[ai] = u + v;
        self.place[ai] = place;
        self.error[ai] = self.error[ai].plus(&self.error[bi]);
        self.stamp[ai] += 1;
        self.stamp[bi] += 1;
        true
    }

    fn result(&self) -> Surface {
        let mut result = Surface::default();
        let mut at = vec![u32::MAX; self.place.len()];
        for t in self.faces.iter().filter(|t| t[0] != t[1]) {
            result.triangles.push(t.map(|i| {
                let i = i as usize;
                if at[i] == u32::MAX {
                    at[i] = result.positions.len() as u32;
                    result.positions.push(self.place[i]);
                    let color = self.color[i].map(|v| v.round().clamp(0., 255.) as u8);
                    result.colors.push(color);
                }
                at[i]
            }));
        }
        result
    }
}

/// Normal of a triangle, twice its area long, and its shape from 0 to 1.
fn shape(p: [V3; 3]) -> (V3, f64) {
    let sides = [sub(p[1], p[0]), sub(p[2], p[1]), sub(p[0], p[2])];
    let normal = cross(sides[0], sub(p[2], p[0]));
    let squares: f64 = sides.iter().map(|&s| dot(s, s)).sum();
    (normal, 2. * 3f64.sqrt() * norm(normal) / squares)
}
