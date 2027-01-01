//! Regular grid in its own frame: node (0,0,0) is the origin and the step is one.
//! Working in steps keeps every later stage free of scene units, and measuring from
//! a nearby origin keeps the digits of a scene that lies far from zero.
use super::{BasePlane, Surface};
use crate::{Result, math::*};

/// Cells left around the object so that a closed surface never touches the border.
pub(super) const MARGIN: usize = 5;
const MAX_NODES: usize = (super::MAX_CELLS + 1).pow(3);

#[derive(Clone, Debug)]
pub(super) struct Grid {
    pub origin: V3,
    pub step: f64,
    /// Nodes along each axis.
    pub size: [usize; 3],
}
impl Grid {
    pub fn around(
        surface: &Surface,
        kept: &[u32],
        base: Option<&BasePlane>,
        cells: usize,
    ) -> Result<Self> {
        if kept.is_empty() {
            return Err(crate::error(
                "No surface is left to close after the support and bounds are removed",
            ));
        }
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        let mut include = |p: V3| {
            for k in 0..3 {
                low[k] = low[k].min(p[k]);
                high[k] = high[k].max(p[k]);
            }
        };
        for &t in kept {
            for v in surface.triangles[t as usize] {
                let p = surface.positions[v as usize];
                include(p);
                // The body will reach down to its base, so the grid has to as well.
                if let Some(plane) = base {
                    include(sub(p, scale(plane.normal, plane.height(p))));
                }
            }
        }
        let extent = (0..3).map(|k| high[k] - low[k]).fold(0., f64::max);
        let magnitude = low.iter().chain(&high).map(|v| v.abs()).fold(0., f64::max);
        let step = extent / (cells - 2 * MARGIN) as f64;
        // Below this the coordinates themselves no longer resolve a grid step.
        if !step.is_finite() || step <= magnitude * 1e-12 || step < 1e-150 {
            return Err(crate::error("Surface is too small to lay a closing grid"));
        }
        let size: [usize; 3] = std::array::from_fn(|k| {
            (((high[k] - low[k]) / step - 1e-6).ceil().max(0.) as usize) + 2 * MARGIN + 1
        });
        if size[0] * size[1] * size[2] > MAX_NODES {
            return Err(crate::error("Closing grid node budget exceeded"));
        }
        // Centre the object, so that both sides get the same margin.
        let origin =
            std::array::from_fn(|k| (low[k] + high[k]) * 0.5 - (size[k] - 1) as f64 * 0.5 * step);
        Ok(Self { origin, step, size })
    }
    pub fn nodes(&self) -> usize {
        self.size[0] * self.size[1] * self.size[2]
    }
    pub fn strides(&self) -> [usize; 3] {
        [1, self.size[0], self.size[0] * self.size[1]]
    }
    pub fn local(&self, p: V3) -> V3 {
        scale(sub(p, self.origin), 1. / self.step)
    }
    pub fn world(&self, p: V3) -> V3 {
        add(self.origin, scale(p, self.step))
    }
    /// Plane as normal and offset in grid steps.
    pub fn local_plane(&self, plane: &BasePlane) -> (V3, f64) {
        (plane.normal, -plane.height(self.origin) / self.step)
    }
    /// Nodes under the base plane.
    pub fn below(&self, plane: &BasePlane) -> Vec<bool> {
        let (normal, offset) = self.local_plane(plane);
        let mut below = Vec::with_capacity(self.nodes());
        for z in 0..self.size[2] {
            for y in 0..self.size[1] {
                let row = normal[1] * y as f64 + normal[2] * z as f64 - offset;
                below.extend((0..self.size[0]).map(|x| normal[0] * x as f64 + row < 0.));
            }
        }
        below
    }
    /// Value between the nodes; none outside the grid.
    pub fn interpolate(&self, field: &[f32], p: V3) -> Option<f64> {
        let mut cell = [0; 3];
        let mut part = [0.; 3];
        for k in 0..3 {
            if !(p[k] >= 0. && p[k] <= (self.size[k] - 1) as f64) {
                return None;
            }
            cell[k] = (p[k] as usize).min(self.size[k] - 2);
            part[k] = p[k] - cell[k] as f64;
        }
        let strides = self.strides();
        let start = cell[0] + cell[1] * strides[1] + cell[2] * strides[2];
        let mut value = 0.;
        for corner in 0..8usize {
            let (mut weight, mut i) = (1., start);
            for k in 0..3 {
                if corner >> k & 1 == 1 {
                    weight *= part[k];
                    i += strides[k];
                } else {
                    weight *= 1. - part[k];
                }
            }
            value += weight * field[i] as f64;
        }
        Some(value)
    }
}
