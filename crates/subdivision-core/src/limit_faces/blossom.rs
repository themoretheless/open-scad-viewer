//! Bicubic pieces on a uniform grid joined into one spline with as few knots as possible.
use super::*;

/// One direction of a face: where its pieces end, in cells of the grid, and its knots.
pub(super) struct Axis {
    ends: Vec<usize>,
    n: usize,
    pub knots: Vec<f64>,
}

impl Axis {
    /// The surface is one piece as far from an irregular corner as the piece is large, so the
    /// pieces halve towards the ends with a replaced corner. Without `graded` every cell is a
    /// piece of its own. A replaced corner joins the rest with a common tangent only, so the
    /// knot beside it is double.
    pub fn new(n: usize, replaced: [bool; 2], graded: bool) -> Self {
        let mut ends = vec![0, n];
        if !graded {
            ends = (0..=n).collect();
        } else if replaced != [false; 2] {
            let mut size = n / 2;
            while size > 0 {
                ends.extend(replaced[0].then_some(size));
                ends.extend(replaced[1].then_some(n - size));
                size /= 2;
            }
            ends.sort_unstable();
            ends.dedup();
        }
        let mut knots = vec![0.; 4];
        for &k in &ends[1..ends.len() - 1] {
            let twice = replaced[0] && k == 1 || replaced[1] && k == n - 1;
            knots.extend(std::iter::repeat_n(
                k as f64 / n as f64,
                1 + usize::from(twice),
            ));
        }
        knots.extend([1.; 4]);
        Self { ends, n, knots }
    }

    /// For every control: a piece inside its support, and the places of its three knots there.
    fn places(&self) -> Vec<(usize, [f64; 3])> {
        (0..self.knots.len() - 4)
            .map(|i| {
                let own = [1, 2, 3].map(|k| self.knots[i + k] * self.n as f64);
                let start = if own[1] > own[0] { own[0] } else { own[1] };
                let last = self.ends.len() - 2;
                let piece = (0..last)
                    .find(|&k| self.ends[k + 1] as f64 > start)
                    .unwrap_or(last);
                let [a, b] = [self.ends[piece], self.ends[piece + 1]].map(|x| x as f64);
                (piece, own.map(|t| (t - a) / (b - a)))
            })
            .collect()
    }
}

/// The controls of the face, or nothing if the cells of a piece are not one polynomial.
pub(super) fn controls(cells: &[Bezier], n: usize, axes: &[Axis; 2]) -> Option<Vec<Vec<Point>>> {
    let size = cells
        .iter()
        .flatten()
        .flatten()
        .flatten()
        .fold(0_f64, |m, x| m.max(x.abs()));
    let mut columns = Vec::new();
    for j in 0..n {
        for w in axes[0].ends.windows(2) {
            let row: Vec<Bezier> = (w[0]..w[1]).map(|i| turned(cells[i + j * n])).collect();
            columns.push(turned(joined(row, 1e-10 * size)?));
        }
    }
    let across = axes[0].ends.len() - 1;
    let mut pieces = Vec::new();
    for w in axes[1].ends.windows(2) {
        for i in 0..across {
            let row = (w[0]..w[1]).map(|j| columns[i + j * across]).collect();
            pieces.push(joined(row, 1e-10 * size)?);
        }
    }
    let (u, v) = (axes[0].places(), axes[1].places());
    let control = |(i, a): (usize, [f64; 3]), (j, b): (usize, [f64; 3])| {
        polar(pieces[i + j * across].map(|row| polar(row, b)), a)
    };
    Some(
        u.iter()
            .map(|&a| v.iter().map(|&b| control(a, b)).collect())
            .collect(),
    )
}

fn turned(p: Bezier) -> Bezier {
    std::array::from_fn(|i| std::array::from_fn(|j| p[j][i]))
}

/// Neighbours along the second direction, a power of two of them, as one piece.
fn joined(mut row: Vec<Bezier>, tolerance: f64) -> Option<Bezier> {
    while row.len() > 1 {
        row = row
            .chunks(2)
            .map(|pair| {
                let mut whole = pair[0];
                for (k, out) in whole.iter_mut().enumerate() {
                    let (a, b) = (pair[0][k], pair[1][k]);
                    let mix = |p: Point, q: Point, t: f64| -> Point {
                        std::array::from_fn(|x| p[x] + t * (q[x] - p[x]))
                    };
                    *out = [a[0], mix(a[0], a[1], 2.), mix(b[3], b[2], 2.), b[3]];
                    // Halving the whole gives both parts back.
                    let middle = mix(out[1], out[2], 0.5);
                    let near =
                        |p: Point, q: Point| (0..3).all(|x| (p[x] - q[x]).abs() <= tolerance);
                    if !near(a[2], mix(a[1], middle, 0.5))
                        || !near(b[1], mix(middle, b[2], 0.5))
                        || !near(a[3], mix(a[2], b[1], 0.5))
                        || !near(a[3], b[0])
                    {
                        return None;
                    }
                }
                Some(whole)
            })
            .collect::<Option<_>>()?;
    }
    row.pop()
}

/// The polar form of a cubic at three parameters.
fn polar(mut p: [Point; 4], at: [f64; 3]) -> Point {
    for (r, t) in at.into_iter().enumerate() {
        for i in 0..3 - r {
            p[i] = std::array::from_fn(|k| (1. - t) * p[i][k] + t * p[i + 1][k]);
        }
    }
    p[0]
}
