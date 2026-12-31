//! A height over a rectangle that bends as little as possible and keeps given
//! heights and slopes along lines. It is a cubic spline on a grid that is
//! refined where the lines are not met yet, so any number of sides will do.
use super::*;

/// Basis functions that are not zero at one place.
const LOCAL: usize = 4;
/// Repeated solutions that bring the lines to their heights without the
/// weights that would spoil the arithmetic.
const ROUNDS: usize = 10;
/// Stiffness of a condition against that of the plate in one cell. Much more would
/// bend the plate for conditions that its cells cannot meet.
const STIFF: f64 = 1e6;
/// Gauss points and weights on [-1, 1]; exact for the products of cubics.
const GAUSS: [[f64; 2]; 4] = [
    [-0.861_136_311_594_052_6, 0.347_854_845_137_453_85],
    [-0.339_981_043_584_856_3, 0.652_145_154_862_546_1],
    [0.339_981_043_584_856_3, 0.652_145_154_862_546_1],
    [0.861_136_311_594_052_6, 0.347_854_845_137_453_85],
];

/// What the plate has to keep at one place.
#[derive(Clone, Copy, Debug)]
pub(super) struct Hold {
    pub(super) at: Uv,
    pub(super) height: f64,
    /// A direction and the slope along it.
    pub(super) slope: Option<(Uv, f64)>,
}

pub(super) struct Plate {
    /// Cubic, with full knots at the ends.
    pub(super) knots: [Vec<f64>; 2],
    pub(super) heights: Vec<f64>,
}

/// Places of the basis functions at x: the first one, the values and their two derivatives.
fn basis(knots: &[f64], x: f64) -> (usize, [[f64; LOCAL]; 3]) {
    let last = knots.len() - LOCAL - 1;
    let span = (knots.partition_point(|k| *k <= x).max(1) - 1).clamp(LOCAL - 1, last);
    // Values of all degrees up to three.
    let mut rows = [[0.; LOCAL]; LOCAL];
    rows[0][0] = 1.;
    for d in 1..LOCAL {
        for r in 0..=d {
            let i = span + r - d;
            let part = |i: usize, value: f64, up: bool| {
                let width = knots[i + d] - knots[i];
                if width <= 0. {
                    return 0.;
                }
                value * if up { x - knots[i] } else { knots[i + d] - x } / width
            };
            let left = if r > 0 {
                part(i, rows[d - 1][r - 1], true)
            } else {
                0.
            };
            let right = if r < d {
                part(i + 1, rows[d - 1][r], false)
            } else {
                0.
            };
            rows[d][r] = left + right;
        }
    }
    let derived = |lower: &[f64; LOCAL], d: usize| -> [f64; LOCAL] {
        std::array::from_fn(|r| {
            if r > d {
                return 0.;
            }
            let i = span + r - d;
            let part = |i: usize, value: f64| {
                let width = knots[i + d] - knots[i];
                if width > 0. {
                    d as f64 * value / width
                } else {
                    0.
                }
            };
            let left = if r > 0 { part(i, lower[r - 1]) } else { 0. };
            let right = if r < d { part(i + 1, lower[r]) } else { 0. };
            left - right
        })
    };
    let first = derived(&rows[2], 3);
    let second = derived(&derived(&rows[1], 2), 3);
    (span - (LOCAL - 1), [rows[3], first, second])
}

/// Integrals of the products of all pairs of basis functions and of their derivatives.
fn products(knots: &[f64]) -> Vec<[[f64; LOCAL]; 3]> {
    let n = knots.len() - LOCAL;
    let mut out = vec![[[0.; LOCAL]; 3]; n];
    for w in knots.windows(2).filter(|w| w[1] > w[0]) {
        let half = 0.5 * (w[1] - w[0]);
        for [x, weight] in GAUSS {
            let (first, rows) = basis(knots, w[0].midpoint(w[1]) + half * x);
            for (d, row) in rows.iter().enumerate() {
                for a in 0..LOCAL {
                    for b in a..LOCAL {
                        out[first + a][d][b - a] += weight * half * row[a] * row[b];
                    }
                }
            }
        }
    }
    out
}

/// The products of a basis function with the one `next` places after it.
fn product(own: &[[f64; LOCAL]; 3], next: usize) -> [f64; 3] {
    own.map(|row| row[next])
}

/// The lower half of a symmetric matrix with values next to its diagonal only.
struct Band {
    n: usize,
    /// Values left of the diagonal in every row.
    width: usize,
    values: Vec<f64>,
}

impl Band {
    fn new(n: usize, width: usize) -> Self {
        Self {
            n,
            width,
            values: vec![0.; n * (width + 1)],
        }
    }

    fn add(&mut self, i: usize, j: usize, value: f64) {
        let (i, j) = (i.max(j), i.min(j));
        self.values[i * (self.width + 1) + self.width + j - i] += value;
    }

    fn row(&self, i: usize) -> &[f64] {
        &self.values[i * (self.width + 1)..(i + 1) * (self.width + 1)]
    }

    /// The factor of Cholesky in place.
    fn factor(&mut self, guard: &mut BudgetGuard) -> Result<()> {
        let w = self.width;
        for i in 0..self.n {
            guard.tick()?;
            let (before, own) = self.values.split_at_mut(i * (w + 1));
            let own = &mut own[..=w];
            for j in i.saturating_sub(w)..=i {
                let from = i.saturating_sub(w);
                // Columns `from..j` of both rows.
                let a = w + from - i;
                let count = j - from;
                let sum = if j == i {
                    own[a..a + count].iter().map(|x| x * x).sum::<f64>()
                } else {
                    let other = &before[j * (w + 1)..(j + 1) * (w + 1)];
                    // Row j holds columns j-w..=j; `from` is not left of them.
                    let b = w + from - j;
                    (own[a..a + count].iter())
                        .zip(&other[b..b + count])
                        .map(|(x, y)| x * y)
                        .sum::<f64>()
                };
                let value = own[w + j - i] - sum;
                own[w + j - i] = if j == i {
                    if !(value.is_finite() && value > 0.) {
                        return Err(unsupported("The outline does not hold a surface in place"));
                    }
                    value.sqrt()
                } else {
                    value / before[j * (w + 1) + w]
                };
            }
        }
        Ok(())
    }

    fn solve(&self, mut x: Vec<f64>) -> Vec<f64> {
        let w = self.width;
        for i in 0..self.n {
            let from = i.saturating_sub(w);
            let row = &self.row(i)[w + from - i..];
            let (known, rest) = x.split_at_mut(i);
            let sum: f64 = known[from..].iter().zip(row).map(|(x, a)| x * a).sum();
            rest[0] = (rest[0] - sum) / row[i - from];
        }
        for i in (0..self.n).rev() {
            let from = i.saturating_sub(w);
            let row = &self.row(i)[w + from - i..];
            x[i] /= row[i - from];
            let value = x[i];
            for (x, a) in x[from..i].iter_mut().zip(row) {
                *x -= value * a;
            }
        }
        x
    }
}

/// One condition: its places, factors, target and stiffness.
struct Row {
    first: Uv2,
    parts: [[f64; LOCAL]; LOCAL],
    target: f64,
    stiff: f64,
}
type Uv2 = [usize; 2];

impl Plate {
    fn sizes(knots: &[Vec<f64>; 2]) -> [usize; 2] {
        [knots[0].len() - LOCAL, knots[1].len() - LOCAL]
    }

    /// Height and slopes at a place.
    pub(super) fn at(&self, uv: Uv) -> [f64; 3] {
        let [_, across] = Self::sizes(&self.knots);
        let (i, u) = basis(&self.knots[0], uv[0]);
        let (j, v) = basis(&self.knots[1], uv[1]);
        let mut out = [0.; 3];
        for a in 0..LOCAL {
            for b in 0..LOCAL {
                let h = self.heights[(i + a) * across + j + b];
                out[0] += h * u[0][a] * v[0][b];
                out[1] += h * u[1][a] * v[0][b];
                out[2] += h * u[0][a] * v[1][b];
            }
        }
        out
    }

    /// The plate on a given grid.
    pub(super) fn solve(
        knots: [Vec<f64>; 2],
        holds: &[Hold],
        guard: &mut BudgetGuard,
    ) -> Result<Self> {
        let [along, across] = Self::sizes(&knots);
        let place = |i: usize, j: usize| i * across + j;
        let mut band = Band::new(along * across, 3 * across + 3);
        let [p, q] = [products(&knots[0]), products(&knots[1])];
        for (i, row) in p.iter().enumerate() {
            guard.tick()?;
            for a in 0..LOCAL.min(along - i) {
                let u = product(row, a);
                for (j, column) in q.iter().enumerate() {
                    for b in 0..LOCAL {
                        // Pairs of columns to both sides; in one row each pair once.
                        for (from, to) in [(j, j + b), (j + b, j)] {
                            if j + b >= across || (from > to && a == 0) || (b == 0 && from != j) {
                                continue;
                            }
                            let v = product(column, b);
                            let bend = u[2] * v[0] + 2. * u[1] * v[1] + u[0] * v[2];
                            band.add(place(i, from), place(i + a, to), bend);
                            if b == 0 {
                                break;
                            }
                        }
                    }
                }
            }
        }
        let mut rows = Vec::with_capacity(2 * holds.len());
        for hold in holds {
            let (i, u) = basis(&knots[0], hold.at[0]);
            let (j, v) = basis(&knots[1], hold.at[1]);
            let cell = (knots[0][i + LOCAL] - knots[0][i + LOCAL - 1])
                * (knots[1][j + LOCAL] - knots[1][j + LOCAL - 1]);
            let parts = |w: [f64; 3]| {
                std::array::from_fn(|a| {
                    std::array::from_fn(|b| {
                        w[0] * u[0][a] * v[0][b]
                            + w[1] * u[1][a] * v[0][b]
                            + w[2] * u[0][a] * v[1][b]
                    })
                })
            };
            rows.push(Row {
                first: [i, j],
                parts: parts([1., 0., 0.]),
                target: hold.height,
                stiff: STIFF / cell,
            });
            if let Some((way, slope)) = hold.slope {
                rows.push(Row {
                    first: [i, j],
                    parts: parts([0., way[0], way[1]]),
                    target: slope,
                    stiff: STIFF,
                });
            }
        }
        let each = |row: &Row, f: &mut dyn FnMut(usize, f64)| {
            for (a, line) in row.parts.iter().enumerate() {
                for (b, part) in line.iter().enumerate() {
                    f(place(row.first[0] + a, row.first[1] + b), *part);
                }
            }
        };
        for row in &rows {
            guard.tick()?;
            let mut list = [(0, 0.); LOCAL * LOCAL];
            let mut n = 0;
            each(row, &mut |i, x| {
                list[n] = (i, x);
                n += 1;
            });
            for (k, (i, x)) in list.iter().enumerate() {
                for (j, y) in &list[..=k] {
                    band.add(*i, *j, row.stiff * x * y);
                }
            }
        }
        band.factor(guard)?;
        // What a condition still lacks is asked for again on top of it.
        let mut asked: Vec<f64> = rows.iter().map(|r| r.target).collect();
        let mut heights = vec![0.; along * across];
        for _ in 0..ROUNDS {
            guard.tick()?;
            let mut force = vec![0.; along * across];
            for (row, asked) in rows.iter().zip(&asked) {
                each(row, &mut |i, x| force[i] += row.stiff * x * asked);
            }
            heights = band.solve(force);
            for (row, asked) in rows.iter().zip(&mut asked) {
                let mut value = 0.;
                each(row, &mut |i, x| value += x * heights[i]);
                *asked += row.target - value;
            }
        }
        Ok(Self { knots, heights })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basis_functions_and_their_derivatives() {
        let knots = [0., 0., 0., 0., 0.2, 0.5, 0.6, 1., 1., 1., 1.];
        for x in [0., 0.1, 0.2, 0.33, 0.55, 0.9, 1.] {
            let (first, rows) = basis(&knots, x);
            assert!(first + LOCAL <= knots.len() - LOCAL);
            assert!((rows[0].iter().sum::<f64>() - 1.).abs() < 1e-14);
            for row in &rows[1..] {
                assert!(row.iter().sum::<f64>().abs() < 1e-11);
            }
            // The middle of its inner knots makes a straight line.
            let line: f64 = (0..LOCAL)
                .map(|a| rows[0][a] * knots[first + a + 1..first + a + 4].iter().sum::<f64>() / 3.)
                .sum();
            assert!((line - x).abs() < 1e-14);
        }
        let h = 1e-6;
        let (first, rows) = basis(&knots, 0.33);
        let [low, high] = [0.33 - h, 0.33 + h].map(|x| basis(&knots, x));
        assert_eq!([low.0, high.0], [first; 2]);
        for d in 0..2 {
            for a in 0..LOCAL {
                let rise = (high.1[d][a] - low.1[d][a]) / (2. * h);
                assert!((rise - rows[d + 1][a]).abs() < 1e-6, "{rise}");
            }
        }
    }
}
