//! Proof that a closed band of cubic patches does not meet itself.
//!
//! Patches that touch are looked at together: seen from one direction, no
//! derivative in the block turns too far from the mean, so no two places of
//! the block look the same. All other pairs are kept apart by a plane, or
//! belong to a larger block of that kind, or are divided further.
use super::{V3, cross, dot, minus, refused_with};
use crate::parts::analytic::LoftPlane;
use nurbs_core::Result;

pub(super) type Patch = [[V3; 4]; 4];

/// Largest block that is tried as one, along each side.
const BLOCK: usize = 8;
const DEPTH: usize = 4;

/// Patches by column around the band, then by row along it.
pub(super) struct Band {
    pub(super) columns: Vec<Vec<Patch>>,
}

fn mean(patch: &Patch) -> V3 {
    std::array::from_fn(|k| patch.iter().flatten().map(|p| p[k]).sum::<f64>() / 16.)
}

fn bounds(patch: &Patch) -> [V3; 2] {
    let mut out = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
    for p in patch.iter().flatten() {
        for k in 0..3 {
            out[0][k] = out[0][k].min(p[k]);
            out[1][k] = out[1][k].max(p[k]);
        }
    }
    out
}

fn separate(a: &[V3; 2], b: &[V3; 2]) -> bool {
    (0..3).any(|k| a[1][k] < b[0][k] || b[1][k] < a[0][k])
}

/// Whether a plane across the line between the middles keeps two patches apart.
fn apart(a: &Patch, b: &Patch) -> bool {
    let along = minus(mean(b), mean(a));
    let most = (a.iter().flatten()).fold(f64::NEG_INFINITY, |m, p| m.max(dot(along, *p)));
    b.iter().flatten().all(|p| dot(along, *p) > most)
}

fn halves(patch: &Patch) -> [Patch; 4] {
    let cut = |c: [V3; 4]| -> [[V3; 4]; 2] {
        let mid = |a: V3, b: V3| -> V3 { std::array::from_fn(|k| a[k].midpoint(b[k])) };
        let (p, q, r) = (mid(c[0], c[1]), mid(c[1], c[2]), mid(c[2], c[3]));
        let (s, t) = (mid(p, q), mid(q, r));
        let m = mid(s, t);
        [[c[0], p, s, m], [m, t, r, c[3]]]
    };
    let rows = patch.map(cut);
    let mut out = [[[[0.; 3]; 4]; 4]; 4];
    for side in 0..2 {
        for j in 0..4 {
            let column = cut(std::array::from_fn(|i| rows[i][side][j]));
            for (half, column) in column.iter().enumerate() {
                for i in 0..4 {
                    out[2 * half + side][i][j] = column[i];
                }
            }
        }
    }
    out
}

fn divided_apart(a: &Patch, b: &Patch, depth: usize) -> bool {
    if separate(&bounds(a), &bounds(b)) || apart(a, b) {
        return true;
    }
    if depth == 0 {
        return false;
    }
    let (a, b) = (halves(a), halves(b));
    (a.iter()).all(|a| b.iter().all(|b| divided_apart(a, b, depth - 1)))
}

impl Band {
    /// Whether a block of patches shows every place of its own when seen from
    /// one side.
    fn is_open(&self, column: usize, columns: usize, row: usize, rows: usize) -> bool {
        let n = self.columns.len();
        let patches: Vec<Vec<&Patch>> = (0..columns)
            .map(|c| {
                let own = &self.columns[(column + c) % n];
                own[row..row + rows].iter().collect()
            })
            .collect();
        let slopes = |patch: &Patch| -> [Vec<V3>; 2] {
            let mut out = [Vec::with_capacity(12), Vec::with_capacity(12)];
            for i in 0..4 {
                for j in 0..3 {
                    out[0].push(minus(patch[j + 1][i], patch[j][i]));
                    out[1].push(minus(patch[i][j + 1], patch[i][j]));
                }
            }
            out
        };
        let slopes: Vec<Vec<[Vec<V3>; 2]>> = (patches.iter())
            .map(|own| own.iter().map(|p| slopes(p)).collect())
            .collect();
        let size = |slopes: &[V3]| slopes.iter().map(|d| dot(*d, *d).sqrt()).sum::<f64>();
        // Every column and row may have a speed of its own.
        let wide: Vec<f64> = (slopes.iter())
            .map(|own| own.iter().map(|s| size(&s[0])).sum::<f64>())
            .collect();
        let high: Vec<f64> = (0..rows)
            .map(|r| slopes.iter().map(|own| size(&own[r][1])).sum::<f64>())
            .collect();
        if wide.iter().chain(&high).any(|w| *w <= 0.) {
            return false;
        }
        let mut sums = [[0.; 3]; 2];
        for (c, own) in slopes.iter().enumerate() {
            for (r, own) in own.iter().enumerate() {
                for (sum, (own, speed)) in sums.iter_mut().zip(own.iter().zip([wide[c], high[r]])) {
                    for d in own {
                        for k in 0..3 {
                            sum[k] += d[k] / speed;
                        }
                    }
                }
            }
        }
        // Coordinates in which the mean derivatives are the unit vectors.
        let number = (12 * columns * rows) as f64;
        let [a, b] = sums.map(|s| s.map(|c| c / number));
        let (aa, ab, bb) = (dot(a, a), dot(a, b), dot(b, b));
        let determinant = aa * bb - ab * ab;
        if determinant <= 1e-6 * aa * bb {
            return false;
        }
        let x: V3 = std::array::from_fn(|k| (bb * a[k] - ab * b[k]) / determinant);
        let y: V3 = std::array::from_fn(|k| (aa * b[k] - ab * a[k]) / determinant);
        // They may be seen along any way that is not in the plane of the two
        // means. The best one hides the turn at a corner between two faces.
        let across = cross(a, b);
        let mut turned = [0.; 2];
        let mut depth = 0.;
        for (c, own) in slopes.iter().enumerate() {
            for (r, own) in own.iter().enumerate() {
                for (side, (own, speed)) in own.iter().zip([wide[c], high[r]]).enumerate() {
                    for d in own {
                        let deep = dot(across, *d) / speed;
                        depth += deep * deep;
                        for (k, axis) in [x, y].iter().enumerate() {
                            let unit = f64::from(u8::from(k == side));
                            turned[k] += deep * (dot(*axis, *d) / speed - unit);
                        }
                    }
                }
            }
        }
        let [x, y]: [V3; 2] = std::array::from_fn(|k| {
            let by = if depth > 0. { turned[k] / depth } else { 0. };
            std::array::from_fn(|i| [x, y][k][i] - by * across[i])
        });
        slopes.iter().enumerate().all(|(c, own)| {
            own.iter().enumerate().all(|(r, own)| {
                let far = |own: &[V3], speed: f64, unit: [f64; 2]| {
                    own.iter().fold(0_f64, |m, d| {
                        let p = [dot(x, *d) / speed - unit[0], dot(y, *d) / speed - unit[1]];
                        m.max(p[0] * p[0] + p[1] * p[1])
                    })
                };
                far(&own[0], wide[c], [1., 0.]) + far(&own[1], high[r], [0., 1.]) < 0.98
            })
        })
    }

    pub(super) fn check(&self) -> Result<()> {
        let n = self.columns.len();
        let rows = self.columns[0].len();
        let place = |c: usize, r: usize| {
            let p = mean(&self.columns[c % n][r]);
            format!("near [{:.3}, {:.3}, {:.3}]", p[0], p[1], p[2])
        };
        for c in 0..n {
            for r in 0..rows {
                if !self.is_open(c, 2, r, 2.min(rows - r)) {
                    return Err(refused_with(format!(
                        "The wall of the loft would fold {}",
                        place(c, r)
                    )));
                }
            }
        }
        let boxes: Vec<[V3; 2]> = self.columns.iter().flatten().map(bounds).collect();
        // Along the longest way through the body only a few boxes overlap.
        let whole = boxes
            .iter()
            .fold([[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]], |w, b| {
                [0, 1].map(|e| {
                    std::array::from_fn(|k| {
                        if e == 0 {
                            w[0][k].min(b[0][k])
                        } else {
                            w[1][k].max(b[1][k])
                        }
                    })
                })
            });
        let size = minus(whole[1], whole[0]);
        let long = (1..3).fold(0, |m, k| if size[k] > size[m] { k } else { m });
        let mut order: Vec<usize> = (0..boxes.len()).collect();
        order.sort_by(|a, b| boxes[*a][0][long].total_cmp(&boxes[*b][0][long]));
        for (at, &one) in order.iter().enumerate() {
            for &other in &order[at + 1..] {
                if boxes[other][0][long] > boxes[one][1][long] {
                    break;
                }
                let (i, j) = (one.min(other), one.max(other));
                if separate(&boxes[i], &boxes[j]) {
                    continue;
                }
                let ((c, r), (d, s)) = ((i / rows, i % rows), (j / rows, j % rows));
                let (forward, back) = (d - c, n + c - d);
                let far = r.abs_diff(s);
                if forward.min(back) <= 1 && far <= 1 {
                    continue;
                }
                let (a, b) = (&self.columns[c][r], &self.columns[d][s]);
                if apart(a, b) {
                    continue;
                }
                let (from, across) = if forward <= back {
                    (c, forward)
                } else {
                    (d, back)
                };
                if across < BLOCK
                    && far < BLOCK
                    && across + 1 < n
                    && self.is_open(from, across + 1, r.min(s), far + 1)
                {
                    continue;
                }
                if !divided_apart(a, b, DEPTH) {
                    return Err(refused_with(format!(
                        "The walls of the loft would run into each other {}",
                        place(c, r)
                    )));
                }
            }
        }
        Ok(())
    }

    /// Whether the band leaves the flat end of its first or last row and never
    /// comes back to it: it may pass the plane beside the end. `outward` points
    /// away from the band there.
    pub(super) fn clear_of_end(&self, last: bool, plane: &LoftPlane, outward: V3) -> bool {
        let rows = self.columns[0].len();
        let end = if last { rows - 1 } else { 0 };
        let flat = |p: &V3| {
            let d = minus(*p, plane.origin);
            [dot(d, plane.x), dot(d, plane.y)]
        };
        let around = |points: &mut dyn Iterator<Item = &V3>| {
            let mut out = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
            for p in points {
                let p = flat(p);
                for k in 0..2 {
                    out[0][k] = out[0][k].min(p[k]);
                    out[1][k] = out[1][k].max(p[k]);
                }
            }
            out
        };
        let rim = if last { 3 } else { 0 };
        let cap = around(&mut (self.columns.iter()).flat_map(|c| c[end].iter().map(|l| &l[rim])));
        self.columns.iter().all(|own| {
            own.iter().enumerate().all(|(r, patch)| {
                let inside = patch.iter().all(|line| {
                    line.iter().enumerate().all(|(j, p)| {
                        (r == end && j == rim) || dot(minus(*p, plane.origin), outward) < 0.
                    })
                });
                // Wholly beyond the plane it cannot touch the end either.
                let beyond =
                    || (patch.iter().flatten()).all(|p| dot(minus(*p, plane.origin), outward) > 0.);
                inside || r != end && beyond() || {
                    let own = around(&mut patch.iter().flatten());
                    r != end && (0..2).any(|k| own[1][k] < cap[0][k] || cap[1][k] < own[0][k])
                }
            })
        })
    }
}
