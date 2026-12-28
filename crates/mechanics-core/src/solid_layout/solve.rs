//! Displacements on a grid of bricks: conjugate gradients, guided by the same
//! body on ever coarser grids.
use super::{Grid, V};
use crate::{Error, Result};
use nalgebra::{Cholesky, DMatrix, DVector, Dyn, Matrix6, SMatrix};

type Brick = SMatrix<f64, 24, 24>;
type Local = SMatrix<f64, 24, 1>;

/// Corners of the coarsest grid that is solved directly.
const COARSEST: usize = 200;
/// Eased steps before and after each visit to the coarser grid.
const EASES: usize = 2;

/// Stiffness of a full brick, two integration points along every axis.
fn brick(step: V, d: &Matrix6<f64>) -> Brick {
    let mut out = Brick::zeros();
    let g = 0.5 / 3f64.sqrt();
    let volume = step[0] * step[1] * step[2];
    for point in 0..8 {
        let at: V = std::array::from_fn(|k| 0.5 + if point >> k & 1 == 1 { g } else { -g });
        let mut b = SMatrix::<f64, 6, 24>::zeros();
        for node in 0..8 {
            let high = |k: usize| node >> k & 1 == 1;
            let value = |k: usize| if high(k) { at[k] } else { 1. - at[k] };
            let slope = |k: usize| if high(k) { 1. / step[k] } else { -1. / step[k] };
            let s: V = [
                slope(0) * value(1) * value(2),
                value(0) * slope(1) * value(2),
                value(0) * value(1) * slope(2),
            ];
            let c = 3 * node;
            for k in 0..3 {
                b[(k, c + k)] = s[k];
            }
            b[(3, c)] = s[1];
            b[(3, c + 1)] = s[0];
            b[(4, c + 1)] = s[2];
            b[(4, c + 2)] = s[1];
            b[(5, c)] = s[2];
            b[(5, c + 2)] = s[0];
        }
        out += b.transpose() * d * b * (volume / 8.);
    }
    out
}

struct Level {
    brick: Brick,
    /// Corners of every brick of the body.
    bricks: Vec<[usize; 8]>,
    fixed: Vec<bool>,
    stiff: Vec<f64>,
    /// Damped inverse of the diagonal; zero where nothing moves.
    ease: Vec<f64>,
    damping: f64,
    /// Coarser corners and weights of every corner; empty on the coarsest grid.
    up: Vec<Vec<(usize, f64)>>,
    /// The coarser brick that holds each brick, and its share of that volume.
    parent: Vec<usize>,
    part: f64,
}

pub(super) struct System {
    levels: Vec<Level>,
    coarsest: Option<Cholesky<f64, Dyn>>,
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(a, b)| a * b).sum()
}

impl Level {
    fn new(grid: &Grid, body: &[usize], fixed: Vec<bool>, d: &Matrix6<f64>) -> Self {
        let brick = brick(grid.step, d);
        // No eased step grows when the damping stays under the largest value of a single brick.
        let scale = brick.map_diagonal(|x| 1. / x.sqrt());
        let even = Brick::from_fn(|i, j| brick[(i, j)] * scale[i] * scale[j]);
        Self {
            bricks: body.iter().map(|&i| grid.around(grid.place(i))).collect(),
            stiff: vec![0.; body.len()],
            ease: vec![0.; 3 * fixed.len()],
            damping: 1.4 / even.symmetric_eigenvalues().max(),
            up: Vec::new(),
            parent: Vec::new(),
            part: 1.,
            brick,
            fixed,
        }
    }
    fn load(&mut self) {
        self.ease.fill(0.);
        for (nodes, s) in self.bricks.iter().zip(&self.stiff) {
            for (i, node) in nodes.iter().enumerate() {
                for k in 0..3 {
                    self.ease[3 * node + k] += s * self.brick[(3 * i + k, 3 * i + k)];
                }
            }
        }
        for (i, value) in self.ease.iter_mut().enumerate() {
            *value = if self.fixed[i / 3] || *value <= 0. {
                0.
            } else {
                self.damping / *value
            };
        }
    }
    fn local(&self, e: usize, u: &[f64]) -> Local {
        let nodes = &self.bricks[e];
        Local::from_fn(|i, _| u[3 * nodes[i / 3] + i % 3])
    }
    fn mul(&self, x: &[f64], y: &mut [f64]) {
        y.fill(0.);
        for (e, nodes) in self.bricks.iter().enumerate() {
            let part = self.brick * self.local(e, x) * self.stiff[e];
            for (i, value) in part.iter().enumerate() {
                y[3 * nodes[i / 3] + i % 3] += value;
            }
        }
        for (y, ease) in y.iter_mut().zip(&self.ease) {
            if *ease == 0. {
                *y = 0.;
            }
        }
    }
    fn eased(&self, r: &[f64], z: &mut [f64], work: &mut [f64]) {
        for _ in 0..EASES {
            self.mul(z, work);
            for i in 0..z.len() {
                z[i] += self.ease[i] * (r[i] - work[i]);
            }
        }
    }
}

/// The grid with bricks twice as long along every axis that has enough of them.
fn coarser(grid: &Grid) -> (Grid, [bool; 3]) {
    let halved = grid.dims.map(|n| n >= 4);
    let by = |k: usize| if halved[k] { 2 } else { 1 };
    let dims = std::array::from_fn(|k| grid.dims[k].div_ceil(by(k)));
    let step = std::array::from_fn(|k| grid.step[k] * by(k) as f64);
    (
        Grid {
            origin: grid.origin,
            step,
            dims,
        },
        halved,
    )
}

impl System {
    pub(super) fn new(grid: &Grid, body: &[usize], fixed: &[bool], d: &Matrix6<f64>) -> Self {
        let mut levels = vec![Level::new(grid, body, fixed.to_vec(), d)];
        let mut grid = Grid { ..*grid };
        let mut body = body.to_vec();
        while grid.corners() > COARSEST && grid.dims.iter().any(|n| *n >= 4) {
            let (next, halved) = coarser(&grid);
            let by = |k: usize| if halved[k] { 2 } else { 1 };
            let above = |i: usize| next.cell(std::array::from_fn(|k| grid.place(i)[k] / by(k)));
            let mut bricks: Vec<usize> = body.iter().map(|&i| above(i)).collect();
            bricks.sort_unstable();
            bricks.dedup();
            let last = levels.last_mut().expect("the finest grid is there");
            last.parent = body
                .iter()
                .map(|&i| bricks.partition_point(|&b| b < above(i)))
                .collect();
            last.part = 1. / (0..3).map(by).product::<usize>() as f64;
            let mut held = vec![false; next.corners()];
            let [x, y, _] = grid.dims.map(|n| n + 1);
            last.up = (0..grid.corners())
                .map(|i| {
                    let c = [i % x, i / x % y, i / (x * y)];
                    let mut row = Vec::with_capacity(8);
                    for corner in 0..8usize {
                        let mut at = [0; 3];
                        let mut weight = 1.;
                        for k in 0..3 {
                            let high = corner >> k & 1;
                            at[k] = c[k] / by(k) + high;
                            weight *= match (halved[k] && c[k] % 2 == 1, high) {
                                (true, _) => 0.5,
                                (false, 0) => 1.,
                                (false, _) => 0.,
                            };
                        }
                        if weight > 0. {
                            row.push((next.corner(at), weight));
                        }
                    }
                    if last.fixed[i] {
                        row.iter().for_each(|(j, _)| held[*j] = true);
                    }
                    row
                })
                .collect();
            levels.push(Level::new(&next, &bricks, held, d));
            (grid, body) = (next, bricks);
        }
        Self {
            levels,
            coarsest: None,
        }
    }

    /// Takes the stiffness of every brick, relative to the solid.
    pub(super) fn load(&mut self, stiff: &[f64]) -> Result<()> {
        self.levels[0].stiff.copy_from_slice(stiff);
        self.levels[0].load();
        for i in 1..self.levels.len() {
            let (fine, coarse) = self.levels.split_at_mut(i);
            let (fine, coarse) = (&fine[i - 1], &mut coarse[0]);
            coarse.stiff.fill(0.);
            for (parent, s) in fine.parent.iter().zip(&fine.stiff) {
                coarse.stiff[*parent] += s * fine.part;
            }
            coarse.load();
        }
        let last = &self.levels[self.levels.len() - 1];
        let mut k = DMatrix::zeros(last.ease.len(), last.ease.len());
        for (nodes, s) in last.bricks.iter().zip(&last.stiff) {
            for i in 0..24 {
                for j in 0..24 {
                    k[(3 * nodes[i / 3] + i % 3, 3 * nodes[j / 3] + j % 3)] +=
                        s * last.brick[(i, j)];
                }
            }
        }
        for (i, ease) in last.ease.iter().enumerate() {
            if *ease == 0. {
                k.row_mut(i).fill(0.);
                k.column_mut(i).fill(0.);
                k[(i, i)] = 1.;
            }
        }
        self.coarsest = Some(Cholesky::new(k).ok_or_else(not_held)?);
        Ok(())
    }

    /// An estimate of the displacements for a force.
    fn guess(&self, at: usize, r: &[f64]) -> Vec<f64> {
        let level = &self.levels[at];
        if at + 1 == self.levels.len() {
            let mut r = DVector::from_column_slice(r);
            for (r, ease) in r.iter_mut().zip(&level.ease) {
                if *ease == 0. {
                    *r = 0.;
                }
            }
            return match &self.coarsest {
                Some(solver) => solver.solve(&r).as_slice().to_vec(),
                None => r.as_slice().to_vec(),
            };
        }
        let mut z = vec![0.; r.len()];
        let mut work = vec![0.; r.len()];
        level.eased(r, &mut z, &mut work);
        level.mul(&z, &mut work);
        let mut down = vec![0.; self.levels[at + 1].ease.len()];
        for (i, row) in level.up.iter().enumerate() {
            for (j, w) in row {
                for k in 0..3 {
                    if level.ease[3 * i + k] != 0. {
                        down[3 * j + k] += w * (r[3 * i + k] - work[3 * i + k]);
                    }
                }
            }
        }
        let moved = self.guess(at + 1, &down);
        for (i, row) in level.up.iter().enumerate() {
            for (j, w) in row {
                for k in 0..3 {
                    if level.ease[3 * i + k] != 0. {
                        z[3 * i + k] += w * moved[3 * j + k];
                    }
                }
            }
        }
        level.eased(r, &mut z, &mut work);
        z
    }

    /// Improves `u` until the unbalanced force is `tolerance` of the applied one.
    pub(super) fn solve(&self, force: &[f64], u: &mut [f64], tolerance: f64) -> Result<()> {
        let finest = &self.levels[0];
        let mut ku = vec![0.; force.len()];
        finest.mul(u, &mut ku);
        let mut r: Vec<f64> = (0..force.len())
            .map(|i| {
                if finest.ease[i] == 0. {
                    0.
                } else {
                    force[i] - ku[i]
                }
            })
            .collect();
        let goal = tolerance * tolerance * dot(force, force);
        let mut z = self.guess(0, &r);
        let mut p = z.clone();
        let mut rz = dot(&r, &z);
        for _ in 0..2_000 {
            if dot(&r, &r) <= goal {
                return Ok(());
            }
            finest.mul(&p, &mut ku);
            let along = dot(&p, &ku);
            if !(along.is_finite() && along > 0.) {
                break;
            }
            let a = rz / along;
            for i in 0..u.len() {
                u[i] += a * p[i];
                r[i] -= a * ku[i];
            }
            z = self.guess(0, &r);
            let next = dot(&r, &z);
            let b = next / rz;
            rz = next;
            for (p, z) in p.iter_mut().zip(&z) {
                *p = z + b * *p;
            }
        }
        Err(not_held())
    }

    /// Twice the energy that a full brick would hold at these displacements.
    pub(super) fn energy(&self, e: usize, u: &[f64]) -> f64 {
        let own = self.levels[0].local(e, u);
        own.dot(&(self.levels[0].brick * own))
    }
}

fn not_held() -> Error {
    Error::new(
        "SOLID_LAYOUT_NOT_SOLVED",
        "The fixed faces do not hold the part, or it falls apart",
    )
}
