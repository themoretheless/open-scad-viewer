//! Smooth increasing functions through given places, and natural splines.

/// Polynomials of degree five through the nodes, with the second derivative
/// zero at each. The slopes are small enough that the function only increases.
pub(super) struct Ease {
    x: Vec<f64>,
    y: Vec<f64>,
    slopes: Vec<f64>,
}

impl Ease {
    /// `turn` is what x and y grow by over one turn when the nodes go around.
    pub(super) fn new(x: &[f64], y: &[f64], turn: Option<[f64; 2]>) -> Self {
        let (mut x, mut y) = (x.to_vec(), y.to_vec());
        if let Some([dx, dy]) = turn {
            let n = x.len();
            let copy = |v: &[f64], by: f64| -> Vec<f64> {
                (-1..=2)
                    .flat_map(|k| v.iter().map(move |a| a + f64::from(k) * by))
                    .collect()
            };
            (x, y) = (copy(&x, dx), copy(&y, dy));
            debug_assert_eq!(x.len(), 4 * n);
        }
        let steps: Vec<f64> = (x.windows(2).zip(y.windows(2)))
            .map(|(x, y)| (y[1] - y[0]) / (x[1] - x[0]))
            .collect();
        let slopes = (0..x.len())
            .map(
                |i| match (i.checked_sub(1).map(|i| steps[i]), steps.get(i)) {
                    (Some(a), Some(&b)) => (2. * a * b / (a + b)).min(1.25 * a.min(b)),
                    (Some(a), None) => a,
                    (None, Some(&b)) => b,
                    (None, None) => 1.,
                },
            )
            .collect();
        Self { x, y, slopes }
    }

    pub(super) fn at(&self, x: f64) -> f64 {
        let i = (self.x.partition_point(|a| *a <= x).max(1) - 1).min(self.x.len() - 2);
        let h = self.x[i + 1] - self.x[i];
        let t = (x - self.x[i]) / h;
        let (a, b) = (self.y[i], self.y[i + 1]);
        let (p, q) = (self.slopes[i] * h, self.slopes[i + 1] * h);
        let c = [
            a,
            a + p / 5.,
            a + 2. * p / 5.,
            b - 2. * q / 5.,
            b - q / 5.,
            b,
        ];
        let s = 1. - t;
        let binomial = [1., 5., 10., 10., 5., 1.];
        (0..6)
            .map(|k| c[k] * binomial[k] * t.powi(k as i32) * s.powi(5 - k as i32))
            .sum()
    }

    /// Where the function has a value.
    pub(super) fn inverse(&self, y: f64) -> f64 {
        let i = (self.y.partition_point(|a| *a <= y).max(1) - 1).min(self.y.len() - 2);
        let (mut a, mut b) = (self.x[i], self.x[i + 1]);
        for _ in 0..60 {
            let x = a.midpoint(b);
            if self.at(x) < y {
                a = x;
            } else {
                b = x;
            }
        }
        a.midpoint(b)
    }
}

/// Goes from 0 to 1 with both derivatives zero at the ends.
pub(super) fn step(t: f64) -> f64 {
    let t = t.clamp(0., 1.);
    t * t * t * (10. + t * (6. * t - 15.))
}

/// Cubic splines that are one at one node and zero at all others, given by
/// their slopes.
pub(super) struct Cardinals {
    nodes: Vec<f64>,
    slopes: Vec<Vec<f64>>,
    /// Whether the second derivative jumps at the inner nodes.
    pub(super) bent: bool,
}

/// Slopes at a node longer than this many times the shorter step beside it
/// make a cubic run past the values between which it goes.
const CALM: f64 = 3.;

impl Cardinals {
    /// Natural splines through values, one list for every node. Where those
    /// would swing beyond the values, the slopes are cut down instead.
    /// `ahead` also asks that the way never turns back at a node.
    pub(super) fn new(nodes: &[f64], values: &[Vec<[f64; 3]>], ahead: bool) -> Self {
        let natural = Self {
            nodes: nodes.to_vec(),
            slopes: natural(nodes),
            bent: false,
        };
        let n = nodes.len();
        let mixed = |weights: &dyn Fn(usize) -> f64| -> Vec<[f64; 3]> {
            (0..values[0].len())
                .map(|i| {
                    std::array::from_fn(|k| (0..n).map(|s| weights(s) * values[s][i][k]).sum())
                })
                .collect()
        };
        let product = |a: &[[f64; 3]], b: &[[f64; 3]]| -> f64 {
            let pairs = a.iter().flatten().zip(b.iter().flatten());
            pairs.map(|(a, b)| a * b).sum()
        };
        let size = |a: &[[f64; 3]]| product(a, a).sqrt();
        let steps: Vec<Vec<[f64; 3]>> = (0..n - 1)
            .map(|i| {
                let h = nodes[i + 1] - nodes[i];
                mixed(&|s| (f64::from(u8::from(s == i + 1)) - f64::from(u8::from(s == i))) / h)
            })
            .collect();
        let whole: f64 = steps.iter().map(|s| size(s)).fold(0., f64::max);
        let calm = (0..n).all(|i| {
            let slope = mixed(&|s| natural.slopes[s][i]);
            let beside = [i.checked_sub(1), (i + 1 < n).then_some(i)];
            beside.into_iter().flatten().all(|at| {
                let ends = i == 0 || i + 1 == n;
                size(&slope) <= CALM * size(&steps[at]) + 1e-9 * whole
                    && (!(ahead || ends) || product(&slope, &steps[at]) >= -1e-9 * whole * whole)
            })
        });
        if calm {
            return natural;
        }
        let mut slopes = vec![vec![0.; n]; n];
        for i in 0..n {
            let step = |s: usize, at: usize| {
                let own = f64::from(u8::from(s == at + 1)) - f64::from(u8::from(s == at));
                own / (nodes[at + 1] - nodes[at])
            };
            let own: Vec<f64> = if i == 0 {
                (0..n).map(|s| step(s, 0)).collect()
            } else if i + 1 == n {
                (0..n).map(|s| step(s, n - 2)).collect()
            } else {
                let (a, b) = (nodes[i] - nodes[i - 1], nodes[i + 1] - nodes[i]);
                let own: Vec<f64> = (0..n)
                    .map(|s| (b * step(s, i - 1) + a * step(s, i)) / (a + b))
                    .collect();
                let most = CALM * size(&steps[i - 1]).min(size(&steps[i]));
                let cut = (most / size(&mixed(&|s| own[s])).max(f64::MIN_POSITIVE)).min(1.);
                own.into_iter().map(|w| cut * w).collect()
            };
            for (s, w) in own.into_iter().enumerate() {
                slopes[s][i] = w;
            }
        }
        Self {
            nodes: nodes.to_vec(),
            slopes,
            bent: true,
        }
    }

    pub(super) fn at(&self, x: f64) -> Vec<f64> {
        let n = self.nodes.len();
        let i = (self.nodes.partition_point(|a| *a <= x).max(1) - 1).min(n - 2);
        let h = self.nodes[i + 1] - self.nodes[i];
        let t = (x - self.nodes[i]) / h;
        let s = 1. - t;
        let value = [s * s * (1. + 2. * t), t * t * (1. + 2. * s)];
        let slope = [h * t * s * s, -h * t * t * s];
        (0..n)
            .map(|k| {
                let own = if k == i {
                    value[0]
                } else if k == i + 1 {
                    value[1]
                } else {
                    0.
                };
                own + slope[0] * self.slopes[k][i] + slope[1] * self.slopes[k][i + 1]
            })
            .collect()
    }
}

/// Slopes of the natural splines, by spline and node.
fn natural(nodes: &[f64]) -> Vec<Vec<f64>> {
    let n = nodes.len();
    let h: Vec<f64> = nodes.windows(2).map(|x| x[1] - x[0]).collect();
    (0..n)
        .map(|k| {
            let y = |i: usize| f64::from(u8::from(i == k));
            let mut upper = vec![0.; n];
            let mut bend = vec![0.; n];
            for i in 1..n - 1 {
                let rhs = 6. * ((y(i + 1) - y(i)) / h[i] - (y(i) - y(i - 1)) / h[i - 1]);
                let pivot = 2. * (h[i - 1] + h[i]) - h[i - 1] * upper[i - 1];
                upper[i] = h[i] / pivot;
                bend[i] = (rhs - h[i - 1] * bend[i - 1]) / pivot;
            }
            for i in (1..n - 1).rev() {
                bend[i] -= upper[i] * bend[i + 1];
            }
            (0..n)
                .map(|i| {
                    if i + 1 < n {
                        (y(i + 1) - y(i)) / h[i] - h[i] * (2. * bend[i] + bend[i + 1]) / 6.
                    } else {
                        (y(i) - y(i - 1)) / h[i - 1] + h[i - 1] * (2. * bend[i] + bend[i - 1]) / 6.
                    }
                })
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_even_part_stays_even() {
        let nodes = [0., 0.62, 0.84, 1.];
        let radius = [30., 30., 10., 10.];
        let values: Vec<Vec<[f64; 3]>> = radius.iter().map(|r| vec![[*r, 0., 0.]]).collect();
        let spline = Cardinals::new(&nodes, &values, false);
        assert!(spline.bent);
        for i in 0..=100 {
            let own = spline.at(f64::from(i) / 100.);
            let r: f64 = own.iter().zip(radius).map(|(w, r)| w * r).sum();
            assert!((10. - 1e-9..=30. + 1e-9).contains(&r), "{i} {r}");
        }
        // Values that change evenly keep the smooth spline.
        let values: Vec<Vec<[f64; 3]>> = nodes.iter().map(|x| vec![[x * x, 0., 0.]]).collect();
        assert!(!Cardinals::new(&nodes, &values, true).bent);
    }
}
