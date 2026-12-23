use gcode_core::PlannedPath;

use crate::travel::{dist, dist_sq, path_end, path_start};
use crate::{Budget, Result};

/// A path the ordering may move and turn around, with whatever travels along.
pub trait Bead {
    fn path(&self) -> &PlannedPath;
    fn reverse(&mut self);
}

impl Bead for PlannedPath {
    fn path(&self) -> &PlannedPath {
        self
    }
    fn reverse(&mut self) {
        self.points.reverse();
    }
}

/// A path with one extrusion width per segment; no widths means the nominal one.
pub struct WideBead {
    pub path: PlannedPath,
    pub widths: Vec<f64>,
}

impl Bead for WideBead {
    fn path(&self) -> &PlannedPath {
        &self.path
    }
    fn reverse(&mut self) {
        self.path.points.reverse();
        self.widths.reverse();
    }
}

pub fn order_layer<B: Bead>(
    paths: &mut Vec<B>,
    max_2opt_swaps: usize,
    budget: &mut Budget,
) -> Result<(usize, usize)> {
    if paths.len() < 2 {
        return Ok((0, 0));
    }
    let flips = nearest_neighbor(paths, budget)?;
    let swaps = two_opt(paths, max_2opt_swaps, budget)?;
    Ok((flips, swaps))
}

fn nearest_neighbor<B: Bead>(paths: &mut Vec<B>, budget: &mut Budget) -> Result<usize> {
    let mut remaining = std::mem::take(paths);
    let mut ordered = Vec::with_capacity(remaining.len());
    let mut flips = 0usize;
    let mut current = remaining
        .first()
        .and_then(|bead| bead.path().points.first().copied())
        .unwrap_or([0.0, 0.0]);
    while !remaining.is_empty() {
        budget.add(remaining.len())?;
        let mut best = 0usize;
        let mut best_flip = false;
        let mut best_d_sq = f64::INFINITY;
        for (i, bead) in remaining.iter().enumerate() {
            let path = bead.path();
            let Some(start) = path_start(path) else {
                continue;
            };
            let Some(end) = path_end(path) else {
                continue;
            };
            let d_start_sq = dist_sq(current, start);
            if d_start_sq < best_d_sq {
                best_d_sq = d_start_sq;
                best = i;
                best_flip = false;
            }
            if !path.closed {
                let d_end_sq = dist_sq(current, end);
                if d_end_sq < best_d_sq {
                    best_d_sq = d_end_sq;
                    best = i;
                    best_flip = true;
                }
            }
        }
        let mut chosen = remaining.swap_remove(best);
        if best_flip {
            chosen.reverse();
            flips += 1;
        }
        current = path_end(chosen.path()).unwrap_or(current);
        ordered.push(chosen);
    }
    *paths = ordered;
    Ok(flips)
}

#[inline]
fn opt_dist(a: Option<[f64; 2]>, b: Option<[f64; 2]>) -> f64 {
    match (a, b) {
        (Some(p), Some(q)) => dist(p, q),
        _ => 0.0,
    }
}

fn two_opt<B: Bead>(paths: &mut [B], max_swaps: usize, budget: &mut Budget) -> Result<usize> {
    let n = paths.len();
    if n < 4 || max_swaps == 0 {
        return Ok(0);
    }
    let mut swaps = 0usize;
    let mut improved = true;
    while improved && swaps < max_swaps {
        improved = false;
        for i in 0..n.saturating_sub(1) {
            for k in i + 1..n {
                budget.add(1)?;
                let mut before = 0.0;
                let mut after = 0.0;
                if i > 0 {
                    let prev_end = path_end(paths[i - 1].path());
                    before += opt_dist(prev_end, path_start(paths[i].path()));
                    after += opt_dist(prev_end, path_end(paths[k].path()));
                }
                if k + 1 < n {
                    let next_start = path_start(paths[k + 1].path());
                    before += opt_dist(path_end(paths[k].path()), next_start);
                    after += opt_dist(path_start(paths[i].path()), next_start);
                }
                if after + 1e-12 < before {
                    reverse_segment(paths, i, k);
                    swaps += 1;
                    improved = true;
                    if swaps >= max_swaps {
                        return Ok(swaps);
                    }
                }
            }
        }
    }
    Ok(swaps)
}

fn reverse_segment<B: Bead>(paths: &mut [B], i: usize, k: usize) {
    paths[i..=k].reverse();
    for bead in &mut paths[i..=k] {
        if !bead.path().closed {
            bead.reverse();
        }
    }
}
