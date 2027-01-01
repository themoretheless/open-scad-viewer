//! Inside or outside for every node, with the smallest skin between them.
//!
//! The label u runs from -1 inside to +1 outside and minimises the integral of
//! |grad u| + c u. The problem is convex, so the result does not depend on a starting
//! guess. It is solved by the primal dual method of Chambolle and Pock, first on
//! coarse grids, where far apart pieces find each other in few steps, and then only
//! near the skin on the finer ones.
use super::{
    grid::Grid,
    observe::{Observed, SIDE_BAND},
};
use crate::Result;

/// Pull of an observed node. Any value well above the largest slope of the skin term,
/// which is six, binds the node.
const BOUND: f32 = 8.;
/// Pull of a node that enough cameras see through, per vote.
const EMPTY_PER_VOTE: f32 = 0.5;
const DUAL_STEP: f32 = 0.5;
const PRIMAL_STEP: f32 = 1. / (12. * DUAL_STEP);
/// A coarser grid than this blurs the two sides of the observed band into each other
/// and lets the skin sink into a body through a gap.
const COARSEST: usize = 48;
const COARSE_ROUNDS: usize = 200;
const FINE_ROUNDS: usize = 7;
const ROUND: usize = 30;
/// Distance from the skin, in nodes, that one round may work on.
const REACH: usize = 3;
/// Mean change per iteration at which a level counts as settled.
const SETTLED: f64 = 1e-5;

pub(super) struct Partition {
    /// Negative inside.
    pub labels: Vec<f32>,
    /// Share of the body that is missing only because cameras saw through it.
    pub carved_share: f64,
}

struct Level {
    size: [usize; 3],
    pull: Vec<f32>,
    below: Option<Vec<bool>>,
}

pub(super) fn partition(
    grid: &Grid,
    observed: &Observed,
    votes: &[u8],
    minimum: usize,
    below: Option<&[bool]>,
    progress: &mut impl FnMut(&str, usize, usize) -> bool,
) -> Result<Partition> {
    let minimum = minimum.max(1) as u8;
    let levels = |heed: bool| {
        let pull = (0..grid.nodes())
            .map(|i| {
                if below.is_some_and(|b| b[i]) {
                    0.
                } else if observed.bound(i, SIDE_BAND) {
                    -BOUND * observed.distance[i].clamp(-1., 1.)
                } else if heed && votes[i] >= minimum {
                    -EMPTY_PER_VOTE * votes[i] as f32
                } else {
                    0.
                }
            })
            .collect();
        let mut levels = vec![Level {
            size: grid.size,
            pull,
            below: below.map(<[bool]>::to_vec),
        }];
        while let Some(last) = levels.last() {
            if last.size.iter().all(|&n| n <= COARSEST) {
                break;
            }
            let next = last.coarser();
            levels.push(next);
        }
        levels
    };
    // The same question without the cameras' votes, on the coarsest grid only. It costs
    // little there and shows how much of the body the votes alone took away.
    let blind = if votes.iter().any(|&v| v >= minimum) {
        levels(false).pop()
    } else {
        None
    };
    let blind = match blind {
        Some(level) => {
            let start = vec![1.; level.pull.len()];
            Some(level.inside(&level.solve(start, true, COARSE_ROUNDS, progress)?))
        }
        None => None,
    };
    let mut carved_share = 0.;
    let levels = levels(true);
    let count = levels.len();
    let mut label: Option<(Vec<f32>, [usize; 3])> = None;
    for (li, level) in levels.iter().enumerate().rev() {
        super::cancelled(progress, "close-partition", count - 1 - li, count)?;
        let start = match &label {
            Some((coarse, size)) => refine(coarse, *size, level.size),
            None => vec![1.; level.pull.len()],
        };
        let rounds = if label.is_none() {
            COARSE_ROUNDS
        } else {
            FINE_ROUNDS
        };
        let solved = level.solve(start, label.is_none(), rounds, progress)?;
        if label.is_none()
            && let Some(blind) = blind
        {
            carved_share = (1. - level.inside(&solved) / blind.max(1.)).max(0.);
        }
        label = Some((solved, level.size));
    }
    label
        .map(|(labels, _)| Partition {
            labels,
            carved_share,
        })
        .ok_or_else(|| crate::error("Closing grid is empty"))
}

impl Level {
    /// Number of nodes inside a body.
    fn inside(&self, labels: &[f32]) -> f64 {
        labels
            .iter()
            .enumerate()
            .filter(|&(i, &u)| u < 0. && self.below.as_ref().is_none_or(|b| !b[i]))
            .count() as f64
    }

    fn coarser(&self) -> Self {
        let size = self.size.map(|n| n / 2 + 1);
        let strides = [1, self.size[0], self.size[0] * self.size[1]];
        let total = size[0] * size[1] * size[2];
        let mut pull = Vec::with_capacity(total);
        let mut below = self.below.as_ref().map(|_| Vec::with_capacity(total));
        for z in 0..size[2] {
            for y in 0..size[1] {
                for x in 0..size[0] {
                    let (mut sum, mut weight) = (0., 0.);
                    for corner in 0..27usize {
                        let offset = [corner % 3, corner / 3 % 3, corner / 9];
                        let (mut w, mut i, mut ok) = (1., 0, true);
                        for (k, &c) in [x, y, z].iter().enumerate() {
                            let at = 2 * c + offset[k];
                            ok &= at >= 1 && at <= self.size[k];
                            i += at.saturating_sub(1) * strides[k];
                            w *= if offset[k] == 1 { 0.5 } else { 0.25 };
                        }
                        if ok {
                            sum += w * self.pull[i];
                            weight += w;
                        }
                    }
                    // A cell holds eight times the volume and four times the skin.
                    pull.push((2. * sum / weight).clamp(-BOUND, BOUND));
                    if let (Some(out), Some(fine)) = (&mut below, &self.below) {
                        let at = |c: usize, k: usize| (2 * c).min(self.size[k] - 1) * strides[k];
                        out.push(fine[at(x, 0) + at(y, 1) + at(z, 2)]);
                    }
                }
            }
        }
        Self { size, pull, below }
    }

    fn solve(
        &self,
        mut u: Vec<f32>,
        everywhere: bool,
        rounds: usize,
        progress: &mut impl FnMut(&str, usize, usize) -> bool,
    ) -> Result<Vec<f32>> {
        for (u, &c) in u.iter_mut().zip(&self.pull) {
            // Detail that the coarse grid could not hold starts at its known side.
            if c.abs() >= BOUND * 0.5 {
                *u = -c.signum();
            }
        }
        let mut lead = u.clone();
        let mut dual = vec![[0f32; 3]; u.len()];
        for round in 0..rounds {
            let active = self.active(&u, everywhere);
            if active.is_empty() {
                break;
            }
            let edges = self.with_lower_neighbours(&active);
            let mut change = 0.;
            for step in 0..ROUND {
                if step % 5 == 0 {
                    super::cancelled(progress, "close-skin", round * ROUND + step, rounds * ROUND)?;
                }
                self.raise_dual(&mut dual, &lead, &edges);
                change = self.lower_primal(&mut u, &mut lead, &dual, &active);
            }
            // The leading guess of nodes that leave the active set must not go stale.
            for &i in &active {
                lead[i as usize] = u[i as usize];
            }
            if change < SETTLED {
                break;
            }
        }
        Ok(u)
    }

    /// Nodes near a change of side. The border stays outside for good.
    fn active(&self, u: &[f32], everywhere: bool) -> Vec<u32> {
        let strides = [1, self.size[0], self.size[0] * self.size[1]];
        let mut mark = vec![everywhere; u.len()];
        if !everywhere {
            let mut front = Vec::new();
            for z in 1..self.size[2] - 1 {
                for y in 1..self.size[1] - 1 {
                    let row = y * strides[1] + z * strides[2];
                    for i in row + 1..row + self.size[0] - 1 {
                        let side = u[i] < 0.;
                        if strides
                            .iter()
                            .any(|&s| (u[i - s] < 0.) != side || (u[i + s] < 0.) != side)
                        {
                            mark[i] = true;
                            front.push(i);
                        }
                    }
                }
            }
            let bounds = strides[2]..u.len() - strides[2];
            for _ in 0..REACH {
                let mut next = Vec::new();
                for &i in &front {
                    for s in strides {
                        for j in [i - s, i + s] {
                            if !mark[j] && bounds.contains(&j) {
                                mark[j] = true;
                                next.push(j);
                            }
                        }
                    }
                }
                front = next;
            }
        }
        let mut active = Vec::new();
        for z in 1..self.size[2] - 1 {
            for y in 1..self.size[1] - 1 {
                let row = y * strides[1] + z * strides[2];
                for i in row + 1..row + self.size[0] - 1 {
                    if mark[i] && self.below.as_ref().is_none_or(|b| !b[i]) {
                        active.push(i as u32);
                    }
                }
            }
        }
        active
    }

    /// Every node whose forward differences touch an active node.
    fn with_lower_neighbours(&self, active: &[u32]) -> Vec<u32> {
        let strides = [1, self.size[0], self.size[0] * self.size[1]];
        let mut mark = vec![false; self.pull.len()];
        for &i in active {
            mark[i as usize] = true;
            for s in strides {
                mark[i as usize - s] = true;
            }
        }
        // A node on an upper border has no forward differences, but active nodes never
        // lie there and lower neighbours only move away from it.
        (0..mark.len() as u32)
            .filter(|&i| mark[i as usize])
            .collect()
    }

    fn raise_dual(&self, dual: &mut [[f32; 3]], lead: &[f32], edges: &[u32]) {
        let strides = [1, self.size[0], self.size[0] * self.size[1]];
        for &i in edges {
            let i = i as usize;
            let here = lead[i];
            let mut p = dual[i];
            for k in 0..3 {
                let j = i + strides[k];
                // Skin that leaves through the base costs nothing.
                let open = self.below.as_ref().is_some_and(|b| b[i] || b[j]);
                p[k] = if open {
                    0.
                } else {
                    p[k] + DUAL_STEP * (lead[j] - here)
                };
            }
            let length = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
            if length > 1. {
                p = p.map(|v| v / length);
            }
            dual[i] = p;
        }
    }

    fn lower_primal(
        &self,
        u: &mut [f32],
        lead: &mut [f32],
        dual: &[[f32; 3]],
        active: &[u32],
    ) -> f64 {
        let (row, slab) = (self.size[0], self.size[0] * self.size[1]);
        let mut change = 0f64;
        for &i in active {
            let i = i as usize;
            let p = dual[i];
            let divergence =
                p[0] - dual[i - 1][0] + p[1] - dual[i - row][1] + p[2] - dual[i - slab][2];
            let old = u[i];
            let new = (old + PRIMAL_STEP * (divergence - self.pull[i])).clamp(-1., 1.);
            u[i] = new;
            lead[i] = 2. * new - old;
            change += (new - old).abs() as f64;
        }
        change / active.len().max(1) as f64
    }
}

/// Linear interpolation onto the next finer grid.
fn refine(coarse: &[f32], from: [usize; 3], to: [usize; 3]) -> Vec<f32> {
    let mut fine = Vec::with_capacity(to[0] * to[1] * to[2]);
    let at = |x: usize, y: usize, z: usize| coarse[x + from[0] * (y + from[1] * z)];
    for z in 0..to[2] {
        for y in 0..to[1] {
            for x in 0..to[0] {
                let (a, b, c) = (x / 2, y / 2, z / 2);
                let (d, e, f) = (a + x % 2, b + y % 2, c + z % 2);
                let sum = at(a, b, c)
                    + at(d, b, c)
                    + at(a, e, c)
                    + at(d, e, c)
                    + at(a, b, f)
                    + at(d, b, f)
                    + at(a, e, f)
                    + at(d, e, f);
                fine.push(sum * 0.125);
            }
        }
    }
    fine
}
