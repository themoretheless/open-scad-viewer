//! Cut the grid cells along the zero level of the field into a closed mesh.
//! Each cut grid edge gets one vertex that the four cells around it share. Every cell
//! passes it in exactly one ring, so the triangles around any vertex form one disc.
use super::{
    cubes::{self, EDGES},
    grid::Grid,
    observe::{COVERAGE, Observed},
};
use crate::{Result, dense::limits, math::*};

/// Vertices stay this far from grid nodes, as a share of the grid step. Triangles of a
/// cell then have corners apart from each other and never collapse.
const NODE_GAP: f64 = 0.02;
const NONE: u32 = u32::MAX;

/// Closed mesh in grid coordinates.
#[derive(Default)]
pub(super) struct Shell {
    pub positions: Vec<V3>,
    /// None where no observed surface is in reach.
    pub colors: Vec<Option<[f32; 3]>>,
    pub observed: Vec<bool>,
    pub triangles: Vec<[u32; 3]>,
}

struct Cutter<'a> {
    grid: &'a Grid,
    field: &'a [f32],
    observed: &'a Observed,
    shell: Shell,
}

pub(super) fn extract(
    grid: &Grid,
    field: &[f32],
    observed: &Observed,
    progress: &mut impl FnMut(&str, usize, usize) -> bool,
) -> Result<Shell> {
    let table = cubes::table();
    let strides = grid.strides();
    let slab = strides[2];
    let corner: [usize; 8] =
        std::array::from_fn(|k| (0..3).map(|a| (k >> a & 1) * strides[a]).sum::<usize>());
    // Vertices on the grid edges that start in the lower and in the upper slab.
    let mut slabs = [vec![[NONE; 3]; slab], vec![[NONE; 3]; slab]];
    let mut cutter = Cutter {
        grid,
        field,
        observed,
        shell: Shell::default(),
    };
    for z in 0..grid.size[2] - 1 {
        if z % 4 == 0 {
            super::cancelled(progress, "close-surface", z, grid.size[2] - 1)?;
        }
        for y in 0..grid.size[1] - 1 {
            for x in 0..grid.size[0] - 1 {
                let flat = x + y * strides[1];
                let start = flat + z * slab;
                let pattern = (0..8).fold(0, |p, k| {
                    p | usize::from(field[start + corner[k]] < 0.) << k
                });
                for ring in &table[pattern] {
                    let mut ids = [NONE; 12];
                    for (id, &e) in ids.iter_mut().zip(&ring.edges) {
                        let [a, b] = EDGES[e];
                        let axis = (b - a).trailing_zeros() as usize;
                        let at = flat + (a & 1) + (a >> 1 & 1) * strides[1];
                        let entry = &mut slabs[a >> 2][at][axis];
                        if *entry == NONE {
                            *entry = cutter.cut(start + corner[a], axis)?;
                        }
                        *id = *entry;
                    }
                    cutter.fill(ring, &ids[..ring.edges.len()])?;
                }
            }
        }
        slabs.swap(0, 1);
        slabs[1].fill([NONE; 3]);
    }
    Ok(cutter.shell)
}

impl Cutter<'_> {
    fn push(&mut self, p: V3, color: Option<[f32; 3]>, observed: bool) -> Result<u32> {
        let id = self.shell.positions.len();
        if id >= limits::MAX_SURFACE_VERTICES {
            return Err(crate::error(
                "Closed surface vertex budget exceeded; use fewer grid cells",
            ));
        }
        self.shell.positions.push(p);
        self.shell.colors.push(color);
        self.shell.observed.push(observed);
        Ok(id as u32)
    }

    fn cut(&mut self, a: usize, axis: usize) -> Result<u32> {
        let strides = self.grid.strides();
        let b = a + strides[axis];
        let (fa, fb) = (self.field[a] as f64, self.field[b] as f64);
        let t = (fa / (fa - fb)).clamp(NODE_GAP, 1. - NODE_GAP);
        let mut p = [
            (a % strides[1]) as f64,
            (a / strides[1] % self.grid.size[1]) as f64,
            (a / strides[2]) as f64,
        ];
        p[axis] += t;
        let t = t as f32;
        let weights = [
            self.observed.coverage[a] * (1. - t),
            self.observed.coverage[b] * t,
        ];
        let coverage = weights[0] + weights[1];
        let color = (coverage > 0.).then(|| {
            std::array::from_fn(|k| {
                (weights[0] * self.observed.colors[a][k] as f32
                    + weights[1] * self.observed.colors[b][k] as f32)
                    / coverage
            })
        });
        self.push(p, color, coverage >= COVERAGE)
    }

    fn fill(&mut self, ring: &cubes::Ring, ids: &[u32]) -> Result<()> {
        if ring.triangles.is_empty() {
            let n = ids.len() as f64;
            let mut middle = [0.; 3];
            let (mut color, mut colored) = ([0f32; 3], 0f32);
            for &i in ids {
                let i = i as usize;
                middle = add(middle, scale(self.shell.positions[i], 1. / n));
                if let Some(c) = self.shell.colors[i] {
                    color = std::array::from_fn(|k| color[k] + c[k]);
                    colored += 1.;
                }
            }
            let observed = ids.iter().all(|&i| self.shell.observed[i as usize]);
            let color = (colored > 0.).then(|| color.map(|v| v / colored));
            let center = self.push(middle, color, observed)?;
            for k in 0..ids.len() {
                self.triangle([ids[k], ids[(k + 1) % ids.len()], center])?;
            }
        } else {
            for t in &ring.triangles {
                self.triangle(t.map(|k| ids[k]))?;
            }
        }
        Ok(())
    }

    fn triangle(&mut self, t: [u32; 3]) -> Result<()> {
        if self.shell.triangles.len() >= limits::MAX_SURFACE_TRIANGLES {
            return Err(crate::error(
                "Closed surface triangle budget exceeded; use fewer grid cells",
            ));
        }
        self.shell.triangles.push(t);
        Ok(())
    }
}
