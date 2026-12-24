//! Loss of stability: how many times the load may grow before the body folds.
//!
//! `K` is the stiffness and `G` the softening by the compression in the solved
//! state, both on the free nodes. The body folds at the smallest positive
//! `factor` with `K v = factor G v`. Lanczos steps with `K⁻¹ G` in the inner
//! product of `K` find `1 / factor` as the largest eigenvalue, because pulled
//! places only add negative ones.
//!
//! Loads keep their direction, and the shape before folding is the ideal one: a
//! crooked or loosely clamped part folds earlier.

use super::{Filling, Quadratic, shape_gradients, strain, volume_gradients};
use crate::Result;
use crate::solid_fem::{BlockCsr, Solver};
use nalgebra::{DMatrix, Matrix3, Matrix6, SMatrix};

const STEPS: usize = 30;
/// Error bound of `1 / factor` at which the search stops.
const ACCURACY: f64 = 0.01;
/// Each solve only has to be better than [`ACCURACY`].
const SOLVE_TOLERANCE: f64 = 1e-6;
/// The material decides when it fails at a load this many times smaller.
const FAR: f64 = 3.;
/// Steps that show every coarse shape before a far factor is believed.
const FAR_STEPS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Buckling {
    /// The load may grow this many times; `None` when the material fails long before.
    pub factor: Option<f64>,
    /// The search reached its accuracy. Otherwise the true factor may be lower.
    pub settled: bool,
}

/// Softening of the body by the stresses of the displacements `u`.
fn softening(q: &Quadratic, filling: &Filling, u: &[f64], d: &Matrix6<f64>) -> Result<BlockCsr> {
    let mut matrix = BlockCsr::new(q.nodes.len(), &q.elements);
    for (e, t) in q.elements.iter().enumerate() {
        let (g, volume) = volume_gradients(&q.nodes, t)?;
        let ue = SMatrix::<f64, 30, 1>::from_fn(|i, _| u[3 * t[i / 3] + i % 3]);
        let mut element = SMatrix::<f64, 10, 10>::zeros();
        for (l, share, stiffness) in filling.points(e) {
            let s = d * (strain(&g, l) * ue) * stiffness;
            let stress = Matrix3::new(s[0], s[3], s[5], s[3], s[1], s[4], s[5], s[4], s[2]);
            let slope = shape_gradients(&g, l);
            element -= slope.transpose() * stress * slope * (volume * share);
        }
        for (a, &row) in t.iter().enumerate() {
            for (c, &col) in t.iter().enumerate() {
                let value = element[(a, c)];
                matrix.add(row, col, |i, j| if i == j { value } else { 0. });
            }
        }
    }
    Ok(matrix)
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

fn subtract(target: &mut [f64], share: f64, from: &[f64]) {
    for (x, y) in target.iter_mut().zip(from) {
        *x -= share * y;
    }
}

pub(super) fn buckling(
    q: &Quadratic,
    filling: &Filling,
    k: &Solver,
    fixed: &[bool],
    u: &[f64],
    d: &Matrix6<f64>,
    max_use: f64,
) -> Result<Buckling> {
    let g = softening(q, filling, u, d)?;
    let free = |v: &mut [f64]| {
        for (node, _) in fixed.iter().enumerate().filter(|(_, held)| **held) {
            v[3 * node..3 * node + 3].fill(0.);
        }
    };
    // Any push that favours no direction: a symmetric one would miss half of the shapes.
    let mut seed = 0x9e37_79b9_u32;
    let mut push: Vec<f64> = (0..u.len())
        .map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            f64::from(seed) / f64::from(u32::MAX) - 0.5
        })
        .collect();
    free(&mut push);
    let mut shape = k.solve(&push, SOLVE_TOLERANCE)?;
    // Pairs of a shape and `K` times it.
    let mut basis: Vec<(Vec<f64>, Vec<f64>)> = Vec::new();
    let (mut diagonal, mut beside) = (Vec::new(), Vec::new());
    let mut length = dot(&shape, &push).sqrt();
    let far = max_use / FAR;
    let found = |best: f64, settled| Buckling { factor: (best > far).then_some(1. / best), settled };
    let mut best = 0.;
    while basis.len() < STEPS {
        for x in shape.iter_mut().chain(push.iter_mut()) {
            *x /= length;
        }
        basis.push((shape, push));
        let (last, _) = &basis[basis.len() - 1];
        let mut next = vec![0.; u.len()];
        g.mul(last, &mut next);
        free(&mut next);
        diagonal.push(dot(last, &next));
        let mut moved = k.solve(&next, SOLVE_TOLERANCE)?;
        // Twice, since one pass leaves rounding errors that grow.
        for _ in 0..2 {
            for (v, kv) in &basis {
                let share = dot(&moved, kv);
                subtract(&mut moved, share, v);
                subtract(&mut next, share, kv);
            }
        }
        length = dot(&moved, &next).max(0.).sqrt();
        let size = diagonal.len();
        let small = DMatrix::from_fn(size, size, |i, j| match i.abs_diff(j) {
            0 => diagonal[i],
            1 => beside[i.min(j)],
            _ => 0.,
        });
        let eigen = small.symmetric_eigen();
        let top = eigen.eigenvalues.imax();
        best = eigen.eigenvalues[top];
        let error = length * eigen.eigenvectors[(size - 1, top)].abs();
        let spent = length <= 1e-9 * eigen.eigenvalues.amax();
        let close = size > 2 && best > far && error < ACCURACY * best;
        if spent || close || (size >= FAR_STEPS && best + error < far) {
            return Ok(found(best, true));
        }
        beside.push(length);
        (shape, push) = (moved, next);
    }
    Ok(found(best, false))
}
