//! A bent wall between two pieces that lie closely one above the other: both bend much
//! more than they are apart, so that no plane passes between them.
use super::*;
use crate::boolean::trimmed_boolean::contacts::nearest;

/// Terms of a height over a plane: 1, a, b, a², ab, b².
const TERMS: usize = 6;

fn terms([a, b]: Uv) -> [f64; TERMS] {
    [1., a, b, a * a, a * b, b * b]
}

/// Places on a plane and heights over it, all in units of the size of the pieces.
struct Frame {
    origin: V3,
    axes: [V3; 3],
    size: f64,
}

impl Frame {
    fn put(&self, p: V3) -> V3 {
        let d = sub(p, self.origin);
        self.axes.map(|x| dot(d, x) / self.size)
    }
}

/// The wall that passes nearest to the given places.
fn fitted(places: &[V3]) -> Option<[f64; TERMS]> {
    let mut rows = [[0.; TERMS + 1]; TERMS];
    for (i, row) in rows.iter_mut().enumerate() {
        // A narrow piece does not tell the bend across it.
        row[i] = 1e-9;
    }
    for p in places {
        let t = terms([p[0], p[1]]);
        for i in 0..TERMS {
            for j in 0..TERMS {
                rows[i][j] += t[i] * t[j];
            }
            rows[i][TERMS] += t[i] * p[2];
        }
    }
    for k in 0..TERMS {
        let best = (k..TERMS).max_by(|i, j| rows[*i][k].abs().total_cmp(&rows[*j][k].abs()))?;
        rows.swap(k, best);
        if rows[k][k].abs() < 1e-14 {
            return None;
        }
        for i in 0..TERMS {
            if i != k {
                let by = rows[i][k] / rows[k][k];
                for j in k..=TERMS {
                    rows[i][j] -= by * rows[k][j];
                }
            }
        }
    }
    Some(std::array::from_fn(|k| rows[k][TERMS] / rows[k][k]))
}

fn binomials(n: usize) -> Vec<f64> {
    let mut row = vec![1.];
    for k in 0..n {
        row.push(row[k] * (n - k) as f64 / (k + 1) as f64);
    }
    row
}

/// Bounds of the height of a piece over the wall. The product of two sums over the poles is
/// again such a sum of twice the degree, with positive factors that add up to one.
fn heights(patch: &Patch, frame: &Frame, wall: &[f64; TERMS]) -> Uv {
    let [rows, columns] = patch.poles();
    let poles: Vec<V3> = patch.hull.iter().map(|p| frame.put(*p)).collect();
    let [us, vs] = [rows, columns].map(|n| binomials(n - 1));
    let wide = 2 * columns - 1;
    let mut sums = vec![[0.; 2]; (2 * rows - 1) * wide];
    let factor = |i: usize| us[i / columns] * vs[i % columns];
    let weight = |i: usize| factor(i) * patch.net[i / columns][i % columns][3];
    for (i, p) in poles.iter().enumerate() {
        for (j, q) in poles.iter().enumerate().skip(i) {
            let half = |a: f64, b: f64| 0.5 * (a + b);
            let middle = wall[0]
                + wall[1] * half(p[0], q[0])
                + wall[2] * half(p[1], q[1])
                + wall[3] * p[0] * q[0]
                + wall[4] * half(p[0] * q[1], p[1] * q[0])
                + wall[5] * p[1] * q[1];
            let share = weight(i) * weight(j) * if i == j { 1. } else { 2. };
            let at = (i / columns + j / columns) * wide + i % columns + j % columns;
            sums[at][0] += share;
            sums[at][1] += share * (half(p[2], q[2]) - middle);
        }
    }
    (sums.iter()).fold([f64::INFINITY, f64::NEG_INFINITY], |r, [w, h]| {
        [r[0].min(h / w), r[1].max(h / w)]
    })
}

/// What a bent wall near two pieces tells of them.
pub(super) struct Wall {
    /// It passes between them.
    pub(super) between: bool,
    /// Both lie in a layer along it of this thickness.
    pub(super) layer: f64,
}

pub(super) fn wall(p: &Patch, q: &Patch) -> Option<Wall> {
    let (n, m) = (p.normal?, q.normal?);
    let turned = if dot(n.axis, m.axis) < 0. { -1. } else { 1. };
    let up = unit(add(n.axis, scale(m.axis, turned)))?;
    let least = (0..3).min_by(|a, b| up[*a].abs().total_cmp(&up[*b].abs()));
    let side = std::array::from_fn(|k| if Some(k) == least { 1. } else { 0. });
    let x = unit(cross(up, side))?;
    let frame = Frame {
        origin: common_middle(&p.hull, &q.hull),
        axes: [x, cross(up, x), up],
        size: p.size().max(q.size()),
    };
    let places: Vec<V3> = [p, q]
        .into_iter()
        .flat_map(|x| (0..9).map(|i| x.inner([(i / 3) as f64 / 2., (i % 3) as f64 / 2.])))
        .map(|at| frame.put(at))
        .collect();
    let wall = fitted(&places)?;
    let ([a, b], [c, d]) = (heights(p, &frame, &wall), heights(q, &frame, &wall));
    // Rounding of the poles themselves, far from the origin.
    let far = frame.origin.iter().fold(frame.size, |m, x| m.max(x.abs()));
    let margin = 1e-13 * (1. + far / frame.size);
    Some(Wall {
        between: b + margin < c || d + margin < a,
        layer: (b.max(d) - a.min(c) + margin) * frame.size,
    })
}

/// The side of a piece that leads away from an edge at its border, with its length.
fn away(patch: &Patch, common: &[&Curve]) -> Result<Option<(bool, f64)>> {
    let [u, v] = patch.sides();
    for curve in common {
        let far = |at: Uv| nearest(curve, patch.inner(at)).map(|x| x.1);
        let along = [far([0., 0.5])?, far([1., 0.5])?];
        let across = [far([0.5, 0.])?, far([0.5, 1.])?];
        for (first, ends, length) in [(true, along, u), (false, across, v)] {
            let [near, far] = [ends[0].min(ends[1]), ends[0].max(ends[1])];
            if near <= 1e-3 * length && far >= 0.3 * length {
                return Ok(Some((first, length)));
            }
        }
    }
    Ok(None)
}

/// What to do with two pieces in a thin layer that begin at one edge.
pub(super) enum Skirt {
    /// Narrow enough: no section of their own rises out of the layer.
    Known,
    Halves(Vec<(Patch, Patch)>),
}

/// Such pieces have to get narrow, however long they are.
pub(super) fn skirt(p: &Patch, q: &Patch, common: &[&Curve]) -> Result<Option<Skirt>> {
    let (Some((a, u)), Some((b, v))) = (away(p, common)?, away(q, common)?) else {
        return Ok(None);
    };
    Ok(Some(if u.max(v) <= 2e-3 * p.root.min(q.root) {
        Skirt::Known
    } else if u >= v {
        Skirt::Halves(p.halved(a).map(|p| (p, q.clone())).to_vec())
    } else {
        Skirt::Halves(q.halved(b).map(|q| (p.clone(), q)).to_vec())
    }))
}
