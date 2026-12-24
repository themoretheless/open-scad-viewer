//! Solves that stay fast on slender bodies.
//!
//! Plain conjugate gradients need thousands of steps on a thin plate or a long
//! rod. There a narrow profile often makes an exact factor of the stiffness
//! cheap, and later solves nearly free. Where the profile is too wide, the
//! factor of the linear elements on the same mesh, an eighth of the size,
//! guides the gradients through the shapes of the whole body.

use super::{BlockCsr, STEPS_PER_NODE, solve_guided};
use crate::Result;
use std::cell::OnceCell;
use std::collections::VecDeque;

/// Size of a factor that is still worth it.
#[derive(Clone, Copy)]
struct Bound {
    stored: usize,
    multiplications: f64,
}
/// 256 MB and a second or two in a browser.
const EXACT: Bound = Bound { stored: 32_000_000, multiplications: 4e9 };
/// The guide replaces minutes of plain gradients, so it may cost more.
const GUIDE: Bound = Bound { stored: 48_000_000, multiplications: 3e10 };

/// Lower triangle of the Cholesky factor, each row from its first entry on.
struct Factor {
    /// Unknowns of the matrix in the order of the rows.
    unknowns: Vec<usize>,
    first: Vec<usize>,
    start: Vec<usize>,
    values: Vec<f64>,
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    let (a4, a_rest) = a.as_chunks::<4>();
    let (b4, b_rest) = b.as_chunks::<4>();
    let mut lanes = [0.; 4];
    for (x, y) in a4.iter().zip(b4) {
        for (lane, (x, y)) in lanes.iter_mut().zip(x.iter().zip(y)) {
            *lane += x * y;
        }
    }
    lanes.iter().sum::<f64>() + a_rest.iter().zip(b_rest).map(|(x, y)| x * y).sum::<f64>()
}

/// Free nodes in reverse Cuthill-McKee order.
fn narrow_order(k: &BlockCsr, fixed: &[bool]) -> Vec<usize> {
    let degree = |node: usize| k.row(node).0.len();
    let sweep = |start: usize, seen: &mut [bool]| {
        let mut order = vec![start];
        let mut queue = VecDeque::from([start]);
        seen[start] = true;
        while let Some(node) = queue.pop_front() {
            let mut near: Vec<usize> = k.row(node).0.iter().copied().filter(|&c| !seen[c]).collect();
            near.sort_unstable_by_key(|&c| (degree(c), c));
            for c in near {
                seen[c] = true;
                order.push(c);
                queue.push_back(c);
            }
        }
        order
    };
    let mut seen = fixed.to_vec();
    let mut order = Vec::new();
    for node in 0..fixed.len() {
        if seen[node] {
            continue;
        }
        // The far end of a first sweep makes narrow layers.
        let far = sweep(node, &mut seen.clone()).last().copied().unwrap_or(node);
        order.extend(sweep(far, &mut seen));
    }
    order.reverse();
    order
}

impl Factor {
    /// `None` when the factor would be too large or the matrix is not positive.
    fn new(k: &BlockCsr, fixed: &[bool], bound: Bound) -> Option<Self> {
        let order = narrow_order(k, fixed);
        let mut place = vec![usize::MAX; fixed.len()];
        for (row, &node) in order.iter().enumerate() {
            place[node] = row;
        }
        let (mut first, mut start, mut stored, mut work) = (Vec::new(), Vec::new(), 0usize, 0f64);
        for (row, &node) in order.iter().enumerate() {
            let left = k.row(node).0.iter().map(|&c| place[c]).min().unwrap_or(row).min(row);
            for axis in 0..3 {
                let width = 3 * (row - left) + axis + 1;
                first.push(3 * left);
                start.push(stored);
                stored += width;
                work += (width * width) as f64 / 2.;
            }
        }
        if stored > bound.stored || work > bound.multiplications {
            return None;
        }
        let mut values = vec![0.; stored];
        for (row, &node) in order.iter().enumerate() {
            let (cols, blocks) = k.row(node);
            for (&c, block) in cols.iter().zip(blocks) {
                if place[c] > row {
                    continue;
                }
                for (axis, line) in block.iter().enumerate() {
                    let i = 3 * row + axis;
                    for (other, value) in line.iter().enumerate() {
                        let j = 3 * place[c] + other;
                        if j <= i {
                            values[start[i] + j - first[i]] = *value;
                        }
                    }
                }
            }
        }
        for i in 0..first.len() {
            let (done, rest) = values.split_at_mut(start[i]);
            let own = &mut rest[..i - first[i] + 1];
            for j in first[i]..i {
                let from = first[i].max(first[j]);
                let above = &done[start[j] + from - first[j]..=start[j] + j - first[j]];
                let (pivot, above) = above.split_last()?;
                own[j - first[i]] = (own[j - first[i]] - dot(&own[from - first[i]..j - first[i]], above)) / pivot;
            }
            let (pivot, left) = own.split_last_mut()?;
            let square = *pivot - dot(left, left);
            if square.is_nan() || square <= *pivot * 1e-14 {
                return None;
            }
            *pivot = square.sqrt();
        }
        let unknowns = order.iter().flat_map(|&node| [3 * node, 3 * node + 1, 3 * node + 2]).collect();
        Some(Self { unknowns, first, start, values })
    }

    fn row(&self, i: usize) -> (&[f64], f64) {
        let width = i - self.first[i];
        (&self.values[self.start[i]..self.start[i] + width], self.values[self.start[i] + width])
    }

    fn solve(&self, force: &[f64]) -> Vec<f64> {
        let mut x: Vec<f64> = self.unknowns.iter().map(|&i| force[i]).collect();
        for i in 0..x.len() {
            let (row, pivot) = self.row(i);
            x[i] = (x[i] - dot(row, &x[self.first[i]..i])) / pivot;
        }
        for i in (0..x.len()).rev() {
            let (row, pivot) = self.row(i);
            x[i] /= pivot;
            let share = x[i];
            for (value, entry) in x[self.first[i]..i].iter_mut().zip(row) {
                *value -= share * entry;
            }
        }
        let mut full = vec![0.; force.len()];
        for (&unknown, value) in self.unknowns.iter().zip(x) {
            full[unknown] = value;
        }
        full
    }
}

/// The linear elements of a quadratic mesh: the corners come first, and each
/// later node lies between the two corners of `middles`.
struct Linear<'a> {
    middles: &'a [[usize; 2]],
    corners: usize,
    factor: Factor,
}

impl<'a> Linear<'a> {
    fn new(k: &BlockCsr, fixed: &[bool], middles: &'a [[usize; 2]]) -> Option<Self> {
        let corners = fixed.len() - middles.len();
        let ends = |node: usize| match node.checked_sub(corners) {
            Some(middle) => (middles[middle], 0.5),
            // Both halves of a corner are itself.
            None => ([node; 2], 0.5),
        };
        let free = |node: &usize| !fixed[*node];
        let mut links: Vec<[usize; 2]> = Vec::new();
        for row in (0..fixed.len()).filter(free) {
            for &col in k.row(row).0.iter().filter(|c| free(c)) {
                for a in ends(row).0 {
                    links.extend(ends(col).0.map(|b| [a, b]));
                }
            }
            if row % 64 == 0 {
                links.sort_unstable();
                links.dedup();
            }
        }
        links.sort_unstable();
        links.dedup();
        let mut linear = BlockCsr::new(corners, &links);
        for row in (0..fixed.len()).filter(free) {
            let (cols, blocks) = k.row(row);
            for (&col, block) in cols.iter().zip(blocks).filter(|(c, _)| free(c)) {
                let ((from, share), (to, other)) = (ends(row), ends(col));
                for a in from {
                    for b in to {
                        linear.add(a, b, |i, j| share * other * block[i][j]);
                    }
                }
            }
        }
        let factor = Factor::new(&linear, &fixed[..corners], GUIDE)?;
        Some(Self { middles, corners, factor })
    }

    fn guide(&self, force: &[f64], moved: &mut [f64]) {
        let (head, tail) = force.split_at(3 * self.corners);
        let mut coarse = head.to_vec();
        for (ends, f) in self.middles.iter().zip(tail.as_chunks::<3>().0) {
            for (axis, f) in f.iter().enumerate() {
                for end in ends {
                    coarse[3 * end + axis] += f / 2.;
                }
            }
        }
        let coarse = self.factor.solve(&coarse);
        for (value, share) in moved.iter_mut().zip(&coarse) {
            *value += share;
        }
        for (ends, m) in self.middles.iter().zip(moved[3 * self.corners..].as_chunks_mut::<3>().0) {
            for (axis, m) in m.iter_mut().enumerate() {
                *m += (coarse[3 * ends[0] + axis] + coarse[3 * ends[1] + axis]) / 2.;
            }
        }
    }
}

/// Steps after which plain gradients count as stuck. Compact bodies need fewer.
const PATIENCE: usize = 1200;

/// Repeated solves with one stiffness and one set of fixed nodes.
pub(crate) struct Solver<'a> {
    k: &'a BlockCsr,
    fixed: &'a [bool],
    middles: &'a [[usize; 2]],
    exact: Option<Factor>,
    /// Built when plain gradients are stuck; `None` inside when it is too large.
    linear: OnceCell<Option<Linear<'a>>>,
}

impl<'a> Solver<'a> {
    /// `middles` names the two corners beside each node that follows the corners.
    pub(crate) fn new(k: &'a BlockCsr, fixed: &'a [bool], middles: &'a [[usize; 2]]) -> Self {
        Self { k, fixed, middles, exact: Factor::new(k, fixed, EXACT), linear: OnceCell::new() }
    }
    /// Displacements under `force`; `tolerance` bounds the unbalanced share of it.
    pub(crate) fn solve(&self, force: &[f64], tolerance: f64) -> Result<Vec<f64>> {
        if let Some(factor) = &self.exact {
            return Ok(factor.solve(force));
        }
        let all = STEPS_PER_NODE * self.fixed.len() + 100;
        let plain = |steps| solve_guided(self.k, self.fixed, force, tolerance, steps, |_, _| {});
        if self.linear.get().is_none() {
            match plain(PATIENCE) {
                Err(error) if error.code == "SOLID_FEM_NOT_CONVERGED" => {}
                done => return Ok(done?.0),
            }
        }
        let solved = match self.linear.get_or_init(|| Linear::new(self.k, self.fixed, self.middles)) {
            Some(linear) => solve_guided(self.k, self.fixed, force, tolerance, all, |r, z| linear.guide(r, z)),
            None => plain(all),
        };
        Ok(solved?.0)
    }
}

#[cfg(test)]
mod tests {
    use super::super::solve_to;
    use super::*;

    #[test]
    fn the_factor_solves_a_chain_with_two_parts() {
        // Springs between neighbours of two separate chains, one end of each held.
        let links: Vec<[usize; 2]> = (0..9).map(|i| [i, i + 1]).chain((10..15).map(|i| [i, i + 1])).collect();
        let mut k = BlockCsr::new(16, &links);
        for &[a, b] in &links {
            for (row, col, sign) in [(a, a, 1.), (b, b, 1.), (a, b, -1.), (b, a, -1.)] {
                k.add(row, col, |i, j| sign * if i == j { 2. + i as f64 } else { 0.5 });
            }
        }
        let mut fixed = vec![false; 16];
        fixed[0] = true;
        fixed[15] = true;
        let force: Vec<f64> = (0..48).map(|i| f64::from(i % 7) - 2.).collect();
        let direct = Factor::new(&k, &fixed, EXACT).unwrap().solve(&force);
        let gradients = solve_to(&k, &fixed, &force, 1e-12).unwrap().0;
        for (a, b) in direct.iter().zip(&gradients) {
            assert!((a - b).abs() < 1e-8 * (1. + b.abs()), "{a} {b}");
        }
        assert!(Factor::new(&k, &fixed, Bound { stored: 10, ..EXACT }).is_none());
        // Without a held node the chain floats and there is no factor.
        assert!(Factor::new(&k, &[false; 16], EXACT).is_none());
    }

    #[test]
    fn the_linear_guide_keeps_the_answer_and_saves_steps() {
        // A rod of quadratic segments: corners 0 to 40, then their middles.
        let middles: Vec<[usize; 2]> = (0..40).map(|i| [i, i + 1]).collect();
        let parts: Vec<[usize; 3]> = (0..40).map(|i| [i, i + 1, 41 + i]).collect();
        let bar = [[7., 1., -8.], [1., 7., -8.], [-8., -8., 16.]];
        let mut k = BlockCsr::new(81, &parts);
        for part in &parts {
            for (a, &row) in part.iter().enumerate() {
                for (b, &col) in part.iter().enumerate() {
                    k.add(row, col, |i, j| if i == j { bar[a][b] } else { 0. });
                }
            }
        }
        let mut fixed = vec![false; 81];
        fixed[0] = true;
        let mut force = vec![0.; 243];
        force[120..123].fill(1.);
        let (plain, slow) = solve_to(&k, &fixed, &force, 1e-10).unwrap();
        let linear = Linear::new(&k, &fixed, &middles).unwrap();
        let (guided, fast) = solve_guided(&k, &fixed, &force, 1e-10, 1000, |r, z| linear.guide(r, z)).unwrap();
        for (a, b) in plain.iter().zip(&guided) {
            assert!((a - b).abs() < 1e-7 * (1. + b.abs()), "{a} {b}");
        }
        assert!(3 * fast < slow, "{fast} {slow}");
    }
}
