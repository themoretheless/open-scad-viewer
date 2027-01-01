//! Closest point on a triangle mesh, with the side of the mesh it lies on.
//!
//! Everything here lives in a frame in which the reference has size one, so
//! the fixed tolerances below hold for a mesh in any unit.
use super::{Placed, Watch};
use crate::{
    Result,
    area_samples::{area_normal, direction},
    math::*,
};

const NONE: u32 = u32::MAX;
const LEAF: usize = 4;
/// Faces closer together than this touch, or than this share of a smaller mesh.
/// It covers the rounding of files with single-precision coordinates.
const TOUCH: f64 = 1e-7;

struct Node {
    low: V3,
    high: V3,
    /// First triangle slot of a leaf, or the right child; the left child
    /// directly follows its parent.
    link: u32,
    /// Triangles in a leaf, zero for an inner node.
    count: u32,
}

pub(super) struct Hit {
    pub distance: f64,
    /// Positive on the side the triangles face.
    pub signed: f64,
    /// Unit direction in which the distance grows fastest.
    pub gradient: V3,
}

/// Bounding-box tree over the triangles that have an area.
pub(super) struct MeshIndex {
    corners: Vec<[V3; 3]>,
    normals: Vec<V3>,
    nodes: Vec<Node>,
    touch: f64,
}

impl MeshIndex {
    pub fn new(mesh: &Placed, watch: &mut Watch) -> Result<Self> {
        let all = mesh.len();
        watch.stage("metrology-index", all)?;
        // Cells of a median split never depend on input order of equal keys,
        // because the triangle number breaks ties.
        let mut order: Vec<u32> = (0..all as u32)
            .filter(|&t| norm(area_normal(mesh.corners(t as usize))) > 0.)
            .collect();
        if order.is_empty() {
            return Err(crate::error("The mesh has no triangle with an area"));
        }
        let middle: Vec<V3> = (0..all)
            .map(|t| {
                let [a, b, c] = mesh.corners(t);
                scale(add(add(a, b), c), 1. / 3.)
            })
            .collect();
        let mut nodes = Vec::with_capacity(order.len());
        let mut stack = vec![(0, order.len(), NONE)];
        while let Some((from, to, parent)) = stack.pop() {
            watch.done = nodes.len().min(all);
            watch.spend((to - from) as u64)?;
            let index = nodes.len() as u32;
            if parent != NONE {
                let node: &mut Node = &mut nodes[parent as usize];
                node.link = index;
            }
            let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
            let (mut first, mut last) = (low, high);
            for &t in &order[from..to] {
                for p in mesh.corners(t as usize) {
                    for k in 0..3 {
                        low[k] = low[k].min(p[k]);
                        high[k] = high[k].max(p[k]);
                    }
                }
                for k in 0..3 {
                    first[k] = first[k].min(middle[t as usize][k]);
                    last[k] = last[k].max(middle[t as usize][k]);
                }
            }
            let count = to - from;
            let leaf = count <= LEAF;
            nodes.push(Node {
                low,
                high,
                link: from as u32,
                count: if leaf { count as u32 } else { 0 },
            });
            if leaf {
                continue;
            }
            let spread = sub(last, first);
            let axis = (0..3).fold(0, |a, k| if spread[k] > spread[a] { k } else { a });
            let half = count / 2;
            order[from..to].select_nth_unstable_by(half, |&a, &b| {
                middle[a as usize][axis]
                    .total_cmp(&middle[b as usize][axis])
                    .then(a.cmp(&b))
            });
            stack.push((from + half, to, index));
            stack.push((from, from + half, NONE));
        }
        let corners: Vec<[V3; 3]> = order.iter().map(|&t| mesh.corners(t as usize)).collect();
        Ok(Self {
            normals: corners.iter().map(|&c| direction(area_normal(c))).collect(),
            corners,
            touch: TOUCH * norm(sub(nodes[0].high, nodes[0].low)).min(1.),
            nodes,
        })
    }

    /// Normal that tells the side for a closest point `at` on the face `slot`.
    ///
    /// On an edge or corner one face alone can point the wrong way, so all
    /// faces that touch the point count, each by the angle it fills there. The
    /// faces are found by place, not by shared vertices: separate corners, a
    /// vertex in the middle of a neighbour's edge and repeated triangles all
    /// give the side of the same shape.
    fn side_normal(&self, slot: usize, at: V3, watch: &mut Watch) -> Result<V3> {
        let whole = std::f64::consts::TAU;
        if angle(&self.corners[slot], at, self.touch) == whole {
            return Ok(self.normals[slot]);
        }
        let mut faces: Vec<([V3; 3], V3)> = Vec::new();
        let mut stack = vec![0u32];
        let mut visits = 0;
        while let Some(index) = stack.pop() {
            visits += 1;
            let node = &self.nodes[index as usize];
            if (0..3).any(|k| at[k] < node.low[k] - self.touch || at[k] > node.high[k] + self.touch)
            {
                continue;
            }
            if node.count == 0 {
                stack.extend([node.link, index + 1]);
                continue;
            }
            let from = node.link as usize;
            for t in from..from + node.count as usize {
                let c = self.corners[t];
                let q = spatial::closest_point_on_triangle_3d(at, c[0], c[1], c[2]);
                if norm(sub(q, at)) <= self.touch {
                    // The same triangle listed twice must not count twice.
                    let first =
                        (0..3).fold(0, |a, k| if order(&c[k], &c[a]).is_lt() { k } else { a });
                    let key = std::array::from_fn(|k| c[(first + k) % 3]);
                    faces.push((key, scale(self.normals[t], angle(&c, at, self.touch))));
                }
            }
        }
        watch.spend(visits)?;
        faces.sort_by(|a, b| {
            (0..3).fold(std::cmp::Ordering::Equal, |o, k| {
                o.then(order(&a.0[k], &b.0[k]))
            })
        });
        faces.dedup_by(|a, b| a.0 == b.0);
        let sum = faces.iter().fold([0.; 3], |s, f| add(s, f.1));
        // Faces that cancel out, such as both sides of a sheet, tell nothing.
        Ok(if norm(sum) > 1e-9 {
            sum
        } else {
            self.normals[slot]
        })
    }

    pub fn closest(&self, p: V3, watch: &mut Watch) -> Result<Hit> {
        let (mut best, mut slot, mut at) = (f64::INFINITY, 0, p);
        // The median split keeps the depth below 32 for any allowed mesh.
        let mut stack = [(0u32, 0f64); 64];
        let mut top = 1;
        stack[0] = (0, self.reach(0, p));
        let mut visits = 0;
        while top > 0 {
            // A point with many equally close faces, such as the centre of a
            // ball, visits the whole tree; that must stay visible and bounded.
            visits += 1;
            if visits == 4096 {
                watch.spend(visits)?;
                visits = 0;
            }
            top -= 1;
            let (index, reach) = stack[top];
            if reach >= best {
                continue;
            }
            let node = &self.nodes[index as usize];
            if node.count > 0 {
                let from = node.link as usize;
                let leaf = &self.corners[from..from + node.count as usize];
                for (t, &[a, b, c]) in (from..).zip(leaf) {
                    let q = spatial::closest_point_on_triangle_3d(p, a, b, c);
                    let d = sub(p, q);
                    let d = dot(d, d);
                    if d < best {
                        (best, slot, at) = (d, t, q);
                    }
                }
                continue;
            }
            let (left, right) = (index + 1, node.link);
            let (l, r) = (self.reach(left, p), self.reach(right, p));
            let (near, far) = if l <= r {
                ((left, l), (right, r))
            } else {
                ((right, r), (left, l))
            };
            stack[top] = far;
            stack[top + 1] = near;
            top += 2;
        }
        watch.spend(visits)?;
        let distance = best.sqrt();
        let away = sub(p, at);
        let normal = self.normals[slot];
        let side = if dot(away, self.side_normal(slot, at, watch)?) < 0. {
            -1.
        } else {
            1.
        };
        // Very close to the face the difference is mostly rounding.
        let size = p.iter().fold(0f64, |m, v| m.max(v.abs()));
        let gradient = if distance > 1e-9 * size && dot(away, normal).abs() < 0.999_999 * distance {
            scale(away, side / distance)
        } else {
            normal
        };
        Ok(Hit {
            distance,
            signed: side * distance,
            gradient,
        })
    }
    fn reach(&self, node: u32, p: V3) -> f64 {
        let n = &self.nodes[node as usize];
        (0..3)
            .map(|k| (n.low[k] - p[k]).max(p[k] - n.high[k]).max(0.).powi(2))
            .sum()
    }
}

fn order(a: &V3, b: &V3) -> std::cmp::Ordering {
    (0..3).fold(std::cmp::Ordering::Equal, |o, k| {
        o.then(a[k].total_cmp(&b[k]))
    })
}

/// Angle a face fills around one of its points: all of it inside, half on an
/// edge, the corner angle at a corner.
fn angle(c: &[V3; 3], at: V3, touch: f64) -> f64 {
    use std::f64::consts::{PI, TAU};
    for k in 0..3 {
        if norm(sub(c[k], at)) <= touch {
            let a = direction(sub(c[(k + 1) % 3], c[k]));
            let b = direction(sub(c[(k + 2) % 3], c[k]));
            return dot(a, b).clamp(-1., 1.).acos();
        }
    }
    let on_edge = (0..3).any(|k| {
        let along = sub(c[(k + 1) % 3], c[k]);
        norm(cross(direction(along), sub(at, c[k]))) <= touch
    });
    if on_edge { PI } else { TAU }
}
