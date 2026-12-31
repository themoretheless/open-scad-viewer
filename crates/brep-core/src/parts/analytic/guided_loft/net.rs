//! Cubic splines through samples of a smooth function. Between hard nodes the
//! second derivative is continuous; at hard nodes the slope is taken from the
//! function itself, so faces that meet there go on from each other.
use super::V3;

/// Samples beside a hard node that give the slope there.
const BESIDE: usize = 5;
/// Their distance, as a part of the cell.
const REACH: f64 = 0.125;

/// One direction of a face.
pub(super) struct Axis {
    pub(super) nodes: Vec<f64>,
    /// Interior nodes at which the function has a jump in its second derivative.
    hard: Vec<bool>,
}

impl Axis {
    /// Both ends are hard. `nodes` are increasing.
    pub(super) fn new(nodes: Vec<f64>, mut hard: Vec<bool>) -> Self {
        hard[0] = true;
        if let Some(last) = hard.last_mut() {
            *last = true;
        }
        Self { nodes, hard }
    }

    pub(super) fn cells(&self) -> usize {
        self.nodes.len() - 1
    }

    fn beside(&self, node: usize, ahead: bool) -> impl Iterator<Item = f64> + '_ {
        let other = if ahead { node + 1 } else { node - 1 };
        let width = self.nodes[other] - self.nodes[node];
        (1..=BESIDE).map(move |i| self.nodes[node] + width * REACH * i as f64)
    }

    /// Hard nodes with the sides that they have.
    fn sides(&self) -> impl Iterator<Item = (usize, bool)> + '_ {
        let last = self.cells();
        (0..=last)
            .filter(|&i| self.hard[i])
            .flat_map(move |i| [(i, false), (i, true)])
            .filter(move |&(i, ahead)| if ahead { i < last } else { i > 0 })
    }

    /// Where the function is needed: at the nodes, then beside the hard ones.
    pub(super) fn places(&self) -> Vec<f64> {
        let mut places = self.nodes.clone();
        for (node, ahead) in self.sides() {
            places.extend(self.beside(node, ahead));
        }
        places
    }

    /// Bezier controls of all cells, four for each.
    pub(super) fn controls(&self, values: &[V3]) -> Vec<V3> {
        // One-sided difference of the fifth order.
        const SLOPE: [f64; 6] = [-137. / 60., 5., -5., 10. / 3., -5. / 4., 1. / 5.];
        let n = self.nodes.len();
        let mut slopes = vec![[0.; 3]; n];
        let mut from = n;
        let mut seen = vec![0.; n];
        for (node, ahead) in self.sides() {
            let other = if ahead { node + 1 } else { node - 1 };
            let step = (self.nodes[other] - self.nodes[node]) * REACH;
            for k in 0..3 {
                let mut slope = SLOPE[0] * values[node][k];
                for i in 0..BESIDE {
                    slope += SLOPE[i + 1] * values[from + i][k];
                }
                slopes[node][k] += slope / step;
            }
            seen[node] += 1.;
            from += BESIDE;
        }
        for i in 0..n {
            if self.hard[i] {
                slopes[i] = slopes[i].map(|s| s / seen[i]);
            }
        }
        let h: Vec<f64> = self.nodes.windows(2).map(|x| x[1] - x[0]).collect();
        let mut start = 0;
        for end in 1..n {
            if self.hard[end] {
                self.solve(start, end, &h, values, &mut slopes);
                start = end;
            }
        }
        let mut controls = Vec::with_capacity(4 * (n - 1));
        for i in 0..n - 1 {
            let part =
                |k: usize, sign: f64, at: usize| values[at][k] + sign * h[i] / 3. * slopes[at][k];
            controls.extend([
                values[i],
                std::array::from_fn(|k| part(k, 1., i)),
                std::array::from_fn(|k| part(k, -1., i + 1)),
                values[i + 1],
            ]);
        }
        controls
    }

    /// Slopes at the soft nodes between two hard ones.
    fn solve(&self, start: usize, end: usize, h: &[f64], y: &[V3], slopes: &mut [V3]) {
        let mut upper = vec![0.; end - start];
        for i in start + 1..end {
            let (a, b) = (1. / h[i - 1], 1. / h[i]);
            let pivot = 2. * (a + b) - a * upper[i - 1 - start];
            upper[i - start] = b / pivot;
            for k in 0..3 {
                let mut rhs =
                    3. * ((y[i][k] - y[i - 1][k]) * a * a + (y[i + 1][k] - y[i][k]) * b * b);
                if i + 1 == end {
                    rhs -= b * slopes[end][k];
                }
                slopes[i][k] = (rhs - a * slopes[i - 1][k]) / pivot;
            }
        }
        for i in (start + 1..end.saturating_sub(1)).rev() {
            for k in 0..3 {
                slopes[i][k] -= upper[i - start] * slopes[i + 1][k];
            }
        }
    }

    /// Knots over [0, 1].
    pub(super) fn knots(&self) -> Vec<f64> {
        let (low, high) = (self.nodes[0], self.nodes[self.cells()]);
        let mut knots = vec![0.; 4];
        for i in 1..self.cells() {
            let x = (self.nodes[i] - low) / (high - low);
            knots.extend(std::iter::repeat_n(x, if self.hard[i] { 2 } else { 1 }));
        }
        knots.extend([1.; 4]);
        knots
    }

    /// The controls of the spline as parts of the Bezier controls of a cell.
    pub(super) fn parts(&self, knots: &[f64]) -> Vec<(usize, [f64; 4])> {
        let ends: Vec<f64> = {
            let mut ends = knots.to_vec();
            ends.dedup();
            ends
        };
        (0..knots.len() - 4)
            .map(|j| {
                let polar = [knots[j + 1], knots[j + 2], knots[j + 3]];
                // Any cell under the basis function will do: the middle one errs least.
                let middle = polar[1].clamp(knots[j], knots[j + 4]);
                let mut cell = ends.partition_point(|e| *e <= middle).max(1) - 1;
                cell = cell.min(ends.len() - 2);
                if ends[cell] >= knots[j + 4] {
                    cell -= 1;
                }
                let (a, b) = (ends[cell], ends[cell + 1]);
                let t = polar.map(|x| (x - a) / (b - a));
                let mut weights = [1., 0., 0., 0.];
                for t in t {
                    let mut next = [0.; 4];
                    for (i, w) in weights.iter().enumerate().take(3) {
                        next[i] += w * (1. - t);
                        next[i + 1] += w * t;
                    }
                    weights = next;
                }
                (cell, weights)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splines_meet_a_smooth_function() {
        let f = |x: f64| -> V3 { [x.sin(), (2. * x).cos(), x * x * x] };
        let nodes: Vec<f64> = (0..=20).map(|i| 0.1 * f64::from(i) + 0.3).collect();
        let mut hard = vec![false; 21];
        hard[7] = true;
        let axis = Axis::new(nodes.clone(), hard);
        let values: Vec<V3> = axis.places().into_iter().map(f).collect();
        let controls = axis.controls(&values);
        let knots = axis.knots();
        let spline: Vec<Vec<f64>> = (axis.parts(&knots).into_iter())
            .map(|(cell, w)| {
                (0..3)
                    .map(|k| (0..4).map(|i| w[i] * controls[4 * cell + i][k]).sum())
                    .collect()
            })
            .collect();
        let curve = nurbs_core::curve::Curve {
            degree: 3,
            weights: vec![1.; spline.len()],
            control_points: spline,
            knots,
            periodic: false,
        };
        curve.validate().unwrap();
        for i in 0..=400 {
            let t = f64::from(i) / 400.;
            let p = curve.evaluate(t).unwrap().point;
            let q = f(0.3 + 2. * t);
            for k in 0..3 {
                assert!((p[k] - q[k]).abs() < 5e-6, "{i} {k} {}", p[k] - q[k]);
            }
        }
    }
}
