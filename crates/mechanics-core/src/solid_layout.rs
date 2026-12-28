//! Where a part needs its material: the stiffest layout of a given share of it
//! under several loads, inside the body and with its contact faces kept.
//!
//! Method: density per brick of a grid, stiffness `density^p` with `p` growing
//! from 1 to 3 so that in-between densities stop paying off, a cone filter that
//! rules out members thinner than about three bricks, and the optimality
//! criteria update of compliance. Every load case counts relative to the
//! compliance of the full body, so a weak force shapes the part as much as a
//! strong one.
//!
//! The answer is a layout, not a proof of strength: analyse the resulting body
//! with [`crate::solid_strength`].

use crate::solid_fem::Material;
use crate::solid_mesh::Surface;
use crate::{Error, Result};
use std::collections::HashMap;

pub const MAX_CELLS: usize = 60_000;
pub const MAX_CASES: usize = 16;
/// Bit of a triangle mark for a face that does not move; bit `1 + i` carries load `i`.
pub const FIXED: u32 = 1;

mod solve;
use solve::System;

const STEPS: usize = 36;
/// Unbalanced force allowed while the layout still moves; a finer one changes nothing in the answer.
const LOOSE: f64 = 3e-2;
const LEAST: f64 = 1e-3;
const MOVE: f64 = 0.2;
/// Radius of the filter in bricks.
const REACH: f64 = 1.6;

type V = [f64; 3];

fn invalid(s: &str) -> Error {
    Error::new("SOLID_LAYOUT_INVALID_INPUT", s)
}

#[derive(Clone, Debug)]
pub struct Task<'a> {
    pub surface: &'a Surface,
    /// Bits of [`FIXED`] and of the loads for every triangle.
    pub marks: &'a [u32],
    pub forces_n: Vec<V>,
    pub material: Material,
    /// Share of the volume to keep.
    pub share: f64,
    /// Bricks in the volume of the body.
    pub cells: usize,
}

/// The kept part is where [`Layout::excess`] is positive.
#[derive(Clone, Debug)]
pub struct Layout {
    origin: V,
    step: V,
    dims: [usize; 3],
    /// Smoothed density at the corners of the bricks.
    corners: Vec<f64>,
    threshold: f64,
    /// Share of the volume that is kept, by the bricks.
    pub share: f64,
    /// How many times farther the loads move than on the full body, worst case, by the bricks.
    pub softer: f64,
}

struct Grid {
    origin: V,
    step: V,
    dims: [usize; 3],
}

impl Grid {
    fn cell(&self, c: [usize; 3]) -> usize {
        c[0] + self.dims[0] * (c[1] + self.dims[1] * c[2])
    }
    fn place(&self, i: usize) -> [usize; 3] {
        let [x, y, _] = self.dims;
        [i % x, i / x % y, i / (x * y)]
    }
    fn count(&self) -> usize {
        self.dims.iter().product()
    }
    fn corner(&self, c: [usize; 3]) -> usize {
        c[0] + (self.dims[0] + 1) * (c[1] + (self.dims[1] + 1) * c[2])
    }
    fn corners(&self) -> usize {
        self.dims.iter().map(|n| n + 1).product()
    }
    /// The eight corners of a brick.
    fn around(&self, c: [usize; 3]) -> [usize; 8] {
        std::array::from_fn(|k| self.corner([c[0] + (k & 1), c[1] + (k >> 1 & 1), c[2] + (k >> 2)]))
    }
    fn center(&self, i: usize) -> V {
        let c = self.place(i);
        std::array::from_fn(|k| self.origin[k] + (c[k] as f64 + 0.5) * self.step[k])
    }
    fn beside(&self, i: usize, reach: usize, mut visit: impl FnMut(usize, [isize; 3])) {
        let c = self.place(i);
        let span = |k: usize| c[k].saturating_sub(reach)..=(c[k] + reach).min(self.dims[k] - 1);
        for z in span(2) {
            for y in span(1) {
                for x in span(0) {
                    let away = [
                        x as isize - c[0] as isize,
                        y as isize - c[1] as isize,
                        z as isize - c[2] as isize,
                    ];
                    visit(self.cell([x, y, z]), away);
                }
            }
        }
    }
}

/// The middles of parts of a triangle no longer than `apart`, with their shares of its area.
fn spread(triangle: [V; 3], apart: f64) -> Vec<(V, f64)> {
    let mut out = Vec::new();
    let mut open = vec![(triangle, 1.)];
    while let Some((p, part)) = open.pop() {
        let length = |k: usize| {
            (0..3)
                .map(|i| (p[k][i] - p[(k + 1) % 3][i]).powi(2))
                .sum::<f64>()
        };
        let k = (0..3)
            .max_by(|&a, &b| length(a).total_cmp(&length(b)))
            .unwrap_or(0);
        if part < 1e-6 || length(k) <= apart * apart {
            out.push((
                std::array::from_fn(|i| (p[0][i] + p[1][i] + p[2][i]) / 3.),
                part,
            ));
            continue;
        }
        let (a, b, c) = (p[k], p[(k + 1) % 3], p[(k + 2) % 3]);
        let half = std::array::from_fn(|i| (a[i] + b[i]) / 2.);
        open.push(([a, half, c], part / 2.));
        open.push(([half, b, c], part / 2.));
    }
    out
}

struct Contacts {
    fixed: Vec<bool>,
    forces: Vec<Vec<f64>>,
    /// Bricks beside the marked faces, by the bits of the marks.
    marked: Vec<u32>,
}

fn contacts(task: &Task, grid: &Grid, inside: &[bool]) -> Result<Contacts> {
    let mut out = Contacts {
        fixed: vec![false; grid.corners()],
        forces: vec![vec![0.; 3 * grid.corners()]; task.forces_n.len()],
        marked: vec![0; grid.count()],
    };
    let mut areas = vec![0.; task.forces_n.len()];
    let least = grid.step.iter().copied().fold(f64::MAX, f64::min);
    for (t, &mark) in task.surface.triangles.iter().zip(task.marks) {
        if mark == 0 {
            continue;
        }
        let p = t.map(|v| task.surface.vertices_mm[v]);
        let (u, v): (V, V) = (
            std::array::from_fn(|k| p[1][k] - p[0][k]),
            std::array::from_fn(|k| p[2][k] - p[0][k]),
        );
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let size = n.iter().map(|x| x * x).sum::<f64>().sqrt();
        if size <= 0. {
            continue;
        }
        let n = n.map(|x| x / size);
        // Half a brick along the normal.
        let half = 0.5 * (0..3).map(|k| n[k].abs() * grid.step[k]).sum::<f64>();
        for (point, share) in spread(p, 0.7 * least) {
            let area = size / 2. * share;
            let below: [usize; 3] = std::array::from_fn(|k| {
                let at = (point[k] - half * n[k] - grid.origin[k]) / grid.step[k];
                (at.floor().max(0.) as usize).min(grid.dims[k] - 1)
            });
            let mut near = (usize::MAX, usize::MAX);
            grid.beside(grid.cell(below), 1, |i, away| {
                let far = away.iter().map(|a| a.unsigned_abs()).sum();
                if inside[i] && far < near.0 {
                    near = (far, i);
                }
            });
            let i = near.1;
            if i == usize::MAX {
                continue;
            }
            out.marked[i] |= mark;
            let c = grid.place(i);
            let at: V = std::array::from_fn(|k| {
                ((point[k] - grid.origin[k]) / grid.step[k] - c[k] as f64).clamp(0., 1.)
            });
            for (corner, &node) in grid.around(c).iter().enumerate() {
                let high = |k: usize| corner >> k & 1 == 1;
                if mark & FIXED != 0 {
                    let off: f64 = (0..3)
                        .map(|k| {
                            let x = grid.origin[k]
                                + (c[k] + usize::from(high(k))) as f64 * grid.step[k];
                            (x - point[k]) * n[k]
                        })
                        .sum();
                    out.fixed[node] |= off.abs() <= half;
                }
                let part: f64 = (0..3)
                    .map(|k| if high(k) { at[k] } else { 1. - at[k] })
                    .product();
                for (case, force) in task.forces_n.iter().enumerate() {
                    if mark >> (case + 1) & 1 == 1 {
                        for k in 0..3 {
                            out.forces[case][3 * node + k] += part * area * force[k];
                        }
                    }
                }
            }
            for (case, total) in areas.iter_mut().enumerate() {
                if mark >> (case + 1) & 1 == 1 {
                    *total += area;
                }
            }
        }
    }
    if !out.fixed.contains(&true) || areas.contains(&0.) {
        return Err(invalid(
            "Every load and the support need a face of the body",
        ));
    }
    for (force, area) in out.forces.iter_mut().zip(areas) {
        force.iter_mut().for_each(|f| *f /= area);
    }
    Ok(out)
}

fn check(task: &Task) -> Result<()> {
    task.surface.validate()?;
    if task.marks.len() != task.surface.triangles.len() {
        return Err(invalid("Every triangle needs a mark"));
    }
    if !(1..=MAX_CASES).contains(&task.forces_n.len()) {
        return Err(invalid("Give 1 to 16 loads"));
    }
    if task
        .forces_n
        .iter()
        .any(|f| f.iter().any(|x| !x.is_finite()) || *f == [0.; 3])
    {
        return Err(invalid("Every load must be a finite force other than zero"));
    }
    if !(0.05..=0.95).contains(&task.share) {
        return Err(invalid("The share to keep must be from 0.05 to 0.95"));
    }
    if !(200..=MAX_CELLS).contains(&task.cells) {
        return Err(invalid("Use 200 to 60000 bricks"));
    }
    Ok(())
}

fn grid_of(task: &Task) -> Result<Grid> {
    let mut low = [f64::MAX; 3];
    let mut high = [f64::MIN; 3];
    for t in &task.surface.triangles {
        for p in t.map(|v| task.surface.vertices_mm[v]) {
            for k in 0..3 {
                low[k] = low[k].min(p[k]);
                high[k] = high[k].max(p[k]);
            }
        }
    }
    let size = (task.surface.volume() / task.cells as f64).cbrt();
    let dims: [usize; 3] =
        std::array::from_fn(|k| ((high[k] - low[k]) / size).round().max(1.) as usize);
    if dims.iter().product::<usize>() > 8 * MAX_CELLS {
        return Err(invalid(
            "The body fills too little of its box; use fewer bricks",
        ));
    }
    let step = std::array::from_fn(|k| (high[k] - low[k]) / dims[k] as f64);
    Ok(Grid {
        origin: low,
        step,
        dims,
    })
}

/// Weights of the cone filter: the bricks around each one.
fn cone(grid: &Grid, body: &[usize], order: &[usize]) -> Vec<Vec<(usize, f64)>> {
    body.iter()
        .map(|&i| {
            let mut row = Vec::new();
            grid.beside(i, REACH.floor() as usize, |j, away| {
                let far = away.iter().map(|a| (a * a) as f64).sum::<f64>().sqrt();
                if order[j] != usize::MAX && far < REACH {
                    row.push((order[j], REACH - far));
                }
            });
            let total: f64 = row.iter().map(|(_, w)| w).sum();
            row.iter_mut().for_each(|(_, w)| *w /= total);
            row
        })
        .collect()
}

/// Finds the layout.
pub fn layout(task: &Task) -> Result<Layout> {
    check(task)?;
    let grid = grid_of(task)?;
    let inside = task.surface.inside_grid(grid.origin, grid.step, grid.dims);
    let body: Vec<usize> = (0..inside.len()).filter(|&i| inside[i]).collect();
    let brick_volume: f64 = grid.step.iter().product();
    if (body.len() as f64 * brick_volume / task.surface.volume() - 1.).abs() > 0.1 {
        return Err(Error::new(
            "SOLID_LAYOUT_TOO_THIN",
            "The body is thinner than the bricks; use more of them",
        ));
    }
    let mut order = vec![usize::MAX; inside.len()];
    body.iter().enumerate().for_each(|(e, &i)| order[i] = e);
    let contacts = contacts(task, &grid, &inside)?;
    // The faces themselves and one brick around them stay.
    let mut kept = vec![false; body.len()];
    for &i in body.iter().filter(|&&i| contacts.marked[i] != 0) {
        grid.beside(i, 1, |j, away| {
            if order[j] != usize::MAX && away.iter().filter(|a| **a != 0).count() < 2 {
                kept[order[j]] = true;
            }
        });
    }
    let target = task.share * body.len() as f64;
    let held = kept.iter().filter(|k| **k).count() as f64;
    if held >= 0.9 * target {
        return Err(Error::new(
            "SOLID_LAYOUT_TOO_LITTLE",
            "The fixed and loaded faces alone take the share of material to keep",
        ));
    }

    let d = task.material.stiffness()?;
    let mut system = System::new(&grid, &body, &contacts.fixed, &d);
    let filter = cone(&grid, &body, &order);
    let smooth = |x: &[f64]| -> Vec<f64> {
        let mean = |(row, kept): (&Vec<(usize, f64)>, &bool)| {
            if *kept {
                1.
            } else {
                row.iter().map(|(j, w)| w * x[*j]).sum()
            }
        };
        filter.iter().zip(&kept).map(mean).collect()
    };
    let mut forces = contacts.forces;
    for f in &mut forces {
        for (held, f) in contacts.fixed.iter().zip(f.as_chunks_mut::<3>().0) {
            if *held {
                f.fill(0.);
            }
        }
    }
    let start = (target - held) / (body.len() as f64 - held);
    let mut x: Vec<f64> = kept.iter().map(|k| if *k { 1. } else { start }).collect();
    let mut moved = vec![vec![0.; 3 * grid.corners()]; forces.len()];
    let work = |u: &[f64], f: &[f64]| u.iter().zip(f).map(|(u, f)| u * f).sum::<f64>();
    let mut full = Vec::new();
    system.load(&vec![1.; body.len()])?;
    for (u, f) in moved.iter_mut().zip(&forces) {
        system.solve(f, u, 1e-3)?;
        full.push(work(u, f).max(f64::MIN_POSITIVE));
    }
    for step in 0..STEPS {
        let power = (1. + step as f64 * 0.1).min(3.);
        let dense = smooth(&x);
        let stiff: Vec<f64> = dense
            .iter()
            .map(|d| LEAST + (1. - LEAST) * d.powf(power))
            .collect();
        system.load(&stiff)?;
        let mut gain = vec![0.; body.len()];
        for ((u, f), full) in moved.iter_mut().zip(&forces).zip(&full) {
            system.solve(f, u, LOOSE)?;
            for (e, gain) in gain.iter_mut().enumerate() {
                *gain +=
                    power * (1. - LEAST) * dense[e].powf(power - 1.) * system.energy(e, u) / full;
            }
        }
        // The same filter carries the gains back to the densities they come from.
        let mut back = vec![0.; body.len()];
        for ((row, gain), kept) in filter.iter().zip(&gain).zip(&kept) {
            if !kept {
                row.iter().for_each(|(j, w)| back[*j] += w * gain);
            }
        }
        let most = back
            .iter()
            .copied()
            .fold(0., f64::max)
            .max(f64::MIN_POSITIVE);
        let next = |price: f64| -> Vec<f64> {
            x.iter()
                .zip(&back)
                .zip(&kept)
                .map(|((x, gain), kept)| {
                    if *kept {
                        return 1.;
                    }
                    let wish = x * (gain / most / price).sqrt();
                    wish.clamp((x - MOVE).max(LEAST), (x + MOVE).min(1.))
                })
                .collect()
        };
        let (mut low, mut high) = (1e-12f64, 1e6f64);
        for _ in 0..60 {
            let price = (low * high).sqrt();
            if smooth(&next(price)).iter().sum::<f64>() > target {
                low = price;
            } else {
                high = price;
            }
        }
        x = next((low * high).sqrt());
    }
    let mut out = finish(&grid, &body, &order, &smooth(&x), &contacts.marked, target)?;
    let left: Vec<f64> = body
        .iter()
        .map(|&i| {
            if out.excess(grid.center(i)) >= 0. {
                1.
            } else {
                LEAST.powi(2)
            }
        })
        .collect();
    system.load(&left)?;
    for ((u, f), full) in moved.iter_mut().zip(&forces).zip(&full) {
        system.solve(f, u, 1e-3)?;
        out.softer = out.softer.max(work(u, f) / full);
    }
    Ok(out)
}

fn finish(
    grid: &Grid,
    body: &[usize],
    order: &[usize],
    dense: &[f64],
    marked: &[u32],
    target: f64,
) -> Result<Layout> {
    let mut dense = dense.to_vec();
    let mut corners = corner_values(grid, body, &dense);
    let middle = |corners: &[f64], i: usize| {
        grid.around(grid.place(i))
            .iter()
            .map(|&c| corners[c])
            .sum::<f64>()
            / 8.
    };
    let mut threshold = 0.5;
    // Loose pieces go, and what they held goes to the rest.
    for round in 0..4 {
        let values: Vec<f64> = body.iter().map(|&i| middle(&corners, i)).collect();
        let mut sorted = values.clone();
        sorted.sort_by(|a, b| b.total_cmp(a));
        threshold = sorted[(target as usize).min(sorted.len() - 1)].clamp(0.05, 0.95);
        let solid = |e: usize| values[e] >= threshold || marked[body[e]] != 0;
        let mut found = vec![false; body.len()];
        let mut open: Vec<usize> = (0..body.len())
            .filter(|&e| marked[body[e]] & FIXED != 0)
            .collect();
        open.iter().for_each(|&e| found[e] = true);
        while let Some(e) = open.pop() {
            grid.beside(body[e], 1, |j, away| {
                let next = order[j];
                if away.iter().filter(|a| **a != 0).count() == 1
                    && next != usize::MAX
                    && !found[next]
                    && solid(next)
                {
                    found[next] = true;
                    open.push(next);
                }
            });
        }
        if (0..body.len()).any(|e| marked[body[e]] != 0 && !found[e]) {
            return Err(Error::new(
                "SOLID_LAYOUT_TOO_LITTLE",
                "So little material does not join the loaded faces with the fixed ones",
            ));
        }
        let loose: Vec<usize> = (0..body.len()).filter(|&e| solid(e) && !found[e]).collect();
        if loose.is_empty() || round == 3 {
            break;
        }
        loose.iter().for_each(|&e| dense[e] = 0.);
        corners = corner_values(grid, body, &dense);
    }
    let share = body
        .iter()
        .filter(|&&i| middle(&corners, i) >= threshold)
        .count() as f64
        / body.len() as f64;
    let Grid { origin, step, dims } = *grid;
    Ok(Layout {
        origin,
        step,
        dims,
        corners,
        threshold,
        share,
        softer: 0.,
    })
}

/// Mean density around every corner; bricks outside the body take that of their neighbours,
/// so that the cuts run straight out through the surface.
fn corner_values(grid: &Grid, body: &[usize], dense: &[f64]) -> Vec<f64> {
    let mut all = vec![f64::NAN; grid.count()];
    body.iter().zip(dense).for_each(|(&i, d)| all[i] = *d);
    let mut empty: Vec<usize> = (0..all.len()).filter(|&i| all[i].is_nan()).collect();
    while !empty.is_empty() {
        let near: Vec<(usize, f64)> = empty
            .iter()
            .filter_map(|&i| {
                let (mut sum, mut count) = (0., 0.);
                grid.beside(i, 1, |j, _| {
                    if !all[j].is_nan() {
                        sum += all[j];
                        count += 1.;
                    }
                });
                (count > 0.).then_some((i, sum / count))
            })
            .collect();
        near.iter().for_each(|(i, value)| all[*i] = *value);
        empty.retain(|&i| all[i].is_nan());
    }
    let mut sums = vec![(0., 0.); grid.corners()];
    for (i, value) in all.iter().enumerate() {
        for c in grid.around(grid.place(i)) {
            sums[c].0 += value;
            sums[c].1 += 1.;
        }
    }
    sums.iter().map(|(sum, count)| sum / count).collect()
}

impl Layout {
    /// Density above the threshold, continued straight on outside the box of the body.
    pub fn excess(&self, p: V) -> f64 {
        let grid = Grid {
            origin: self.origin,
            step: self.step,
            dims: self.dims,
        };
        let mut c = [0; 3];
        let mut at = [0.; 3];
        for k in 0..3 {
            let x = ((p[k] - self.origin[k]) / self.step[k]).clamp(0., self.dims[k] as f64);
            c[k] = (x as usize).min(self.dims[k] - 1);
            at[k] = x - c[k] as f64;
        }
        let part = |corner: usize| -> f64 {
            (0..3)
                .map(|k| {
                    if corner >> k & 1 == 1 {
                        at[k]
                    } else {
                        1. - at[k]
                    }
                })
                .product()
        };
        let mean: f64 = grid
            .around(c)
            .iter()
            .enumerate()
            .map(|(i, &corner)| part(i) * self.corners[corner])
            .sum();
        mean - self.threshold
    }
    /// The closed surface around what goes, reaching out of the box of the body.
    pub fn removed(&self) -> Surface {
        /// Bricks around the box; the outermost corners close the surface.
        const PAD: usize = 2;
        let size = self.dims.map(|n| n + 2 * PAD + 1);
        let place = |i: usize| -> [usize; 3] {
            [i % size[0], i / size[0] % size[1], i / (size[0] * size[1])]
        };
        let at = |i: usize| -> V {
            let c = place(i);
            std::array::from_fn(|k| self.origin[k] + (c[k] as f64 - PAD as f64) * self.step[k])
        };
        let values: Vec<f64> = (0..size.iter().product())
            .map(|i| {
                let c = place(i);
                if (0..3).any(|k| c[k] == 0 || c[k] + 1 == size[k]) {
                    return 1.;
                }
                let value = self.excess(at(i));
                // A corner on the surface itself would give parts without area.
                if value.abs() < 1e-4 { 1e-4 } else { value }
            })
            .collect();
        let mut out = Surface::default();
        let mut cut = HashMap::new();
        let mut point = |a: usize, b: usize, out: &mut Surface| -> usize {
            let key = (a.min(b), a.max(b));
            *cut.entry(key).or_insert_with(|| {
                let (p, q) = (at(key.0), at(key.1));
                let t = values[key.0] / (values[key.0] - values[key.1]);
                out.vertices_mm
                    .push(std::array::from_fn(|k| p[k] + t * (q[k] - p[k])));
                out.vertices_mm.len() - 1
            })
        };
        // Six tetrahedra around the diagonal of every brick, the same in all of them.
        const PATHS: [[usize; 2]; 6] = [[1, 3], [3, 2], [2, 6], [6, 4], [4, 5], [5, 1]];
        for i in 0..values.len() {
            let c = place(i);
            if (0..3).any(|k| c[k] + 1 == size[k]) {
                continue;
            }
            let corner = |k: usize| i + (k & 1) + size[0] * ((k >> 1 & 1) + size[1] * (k >> 2));
            for [a, b] in PATHS {
                let four = [corner(0), corner(a), corner(b), corner(7)];
                let (gone, kept): (Vec<usize>, Vec<usize>) =
                    four.iter().partition(|&&v| values[v] < 0.);
                let mut ring: Vec<usize> = match (&gone[..], &kept[..]) {
                    ([g], [x, y, z]) | ([x, y, z], [g]) => {
                        [*x, *y, *z].map(|v| point(*g, v, &mut out)).to_vec()
                    }
                    ([g, h], [x, y]) => [(*g, *x), (*g, *y), (*h, *y), (*h, *x)]
                        .map(|(v, w)| point(v, w, &mut out))
                        .to_vec(),
                    _ => continue,
                };
                // Outward is from what goes to what stays.
                let mean = |of: &[usize]| -> V {
                    std::array::from_fn(|k| {
                        of.iter().map(|&v| at(v)[k]).sum::<f64>() / of.len() as f64
                    })
                };
                let (from, to) = (mean(&gone), mean(&kept));
                let [p, q, r] = [ring[0], ring[1], ring[2]].map(|v| out.vertices_mm[v]);
                let along = crate::solid_mesh::tet_volume(
                    p,
                    q,
                    r,
                    std::array::from_fn(|k| p[k] + to[k] - from[k]),
                );
                if along < 0. {
                    ring.reverse();
                }
                for k in 2..ring.len() {
                    out.triangles.push([ring[0], ring[k - 1], ring[k]]);
                }
            }
        }
        out
    }
}

#[cfg(test)]
#[path = "tests/solid_layout.rs"]
mod tests;
