//! Distance field whose zero level is the final surface.
//! Observed nodes keep their measured distance. The others take a distance from the
//! softened labels, bent like a thin plate so that the filled part leaves the observed
//! part without a step. Small gaps then follow the curvature around them, while wide
//! ones stay close to the smallest skin.
use super::{
    BasePlane,
    grid::Grid,
    observe::{Observed, VALUE_BAND},
};
use crate::{Result, math::*};

/// Passes of the 1-2-1 filter; they amount to a Gauss curve of `SOFTNESS` steps.
const PASSES: usize = 4;
const SOFTNESS: f32 = 1.414;
/// Nodes on each side of the surface that are solved for.
const REACH: usize = 3;
/// Length in steps over which the plate forgets the shape of its edge.
const PLATE: f32 = 4.;
const PULL: f32 = 1. / (PLATE * PLATE * PLATE * PLATE);
const MAX_ITERATIONS: usize = 240;
const TOLERANCE: f64 = 1e-4;

pub(super) fn smooth(
    grid: &Grid,
    observed: &Observed,
    mut labels: Vec<f32>,
    base: Option<&BasePlane>,
    progress: &mut impl FnMut(&str, usize, usize) -> bool,
) -> Result<Vec<f32>> {
    super::cancelled(progress, "close-smooth", 0, 1)?;
    if let Some(plane) = base {
        mirror(grid, &mut labels, plane);
    }
    let mut field = soften(grid, labels);
    for (i, f) in field.iter_mut().enumerate() {
        if observed.bound(i, VALUE_BAND) {
            *f = observed.distance[i];
        }
    }
    let free = near_surface(grid, observed, &field);
    if !free.is_empty() {
        bend(grid, &mut field, &free, progress)?;
    }
    if let Some(plane) = base {
        let (normal, offset) = grid.local_plane(plane);
        let strides = grid.strides();
        for z in 0..grid.size[2] {
            for y in 0..grid.size[1] {
                let row = y * strides[1] + z * strides[2];
                for x in 0..grid.size[0] {
                    let height = dot(normal, [x as f64, y as f64, z as f64]) - offset;
                    let f = &mut field[row + x];
                    *f = f.max(-height as f32);
                }
            }
        }
    }
    Ok(field)
}

/// Continue the labels through the base as in a mirror, so that walls meet the base
/// squarely and not along a rounded edge.
fn mirror(grid: &Grid, labels: &mut [f32], plane: &BasePlane) {
    const DEPTH: f64 = 8.;
    // At this height no corner of the cell that is read lies under the base.
    const CLEAR: f64 = 1.8;
    let (normal, offset) = grid.local_plane(plane);
    let mut under = Vec::new();
    let strides = grid.strides();
    for z in 0..grid.size[2] {
        for y in 0..grid.size[1] {
            for x in 0..grid.size[0] {
                let p = [x as f64, y as f64, z as f64];
                let height = dot(normal, p) - offset;
                if height >= 0. || height < -DEPTH {
                    continue;
                }
                let image = add(p, scale(normal, (-height).max(CLEAR) - height));
                if let Some(v) = grid.interpolate(labels, image) {
                    under.push((x + y * strides[1] + z * strides[2], v as f32));
                }
            }
        }
    }
    for (i, v) in under {
        labels[i] = v;
    }
}

/// Turn a step between the two labels into a distance from the step.
fn soften(grid: &Grid, mut labels: Vec<f32>) -> Vec<f32> {
    let n = labels.len();
    for (axis, stride) in grid.strides().into_iter().enumerate() {
        let size = grid.size[axis];
        let block = stride * size;
        let mut before = vec![0f32; stride];
        for start in (0..n).step_by(block) {
            for _ in 0..PASSES {
                before.copy_from_slice(&labels[start..start + stride]);
                for k in 1..size - 1 {
                    let row = start + k * stride;
                    for (j, before) in before.iter_mut().enumerate() {
                        let i = row + j;
                        let here = labels[i];
                        labels[i] = 0.25 * *before + 0.5 * here + 0.25 * labels[i + stride];
                        *before = here;
                    }
                }
            }
        }
    }
    // Inverse of the error curve to within a tenth of a step up to three steps.
    let slope = SOFTNESS * std::f32::consts::FRAC_PI_2.sqrt();
    for v in &mut labels {
        *v = *v * slope / (1. - 0.45 * *v * *v);
    }
    labels
}

/// Nodes around the zero level that no observation binds.
fn near_surface(grid: &Grid, observed: &Observed, field: &[f32]) -> Vec<u32> {
    let strides = grid.strides();
    // The plate looks two nodes further than the nodes it is solved for.
    let inner = |i: usize| {
        let c = [
            i % strides[1],
            i / strides[1] % grid.size[1],
            i / strides[2],
        ];
        (0..3).all(|k| c[k] >= 2 && c[k] + 2 < grid.size[k])
    };
    let mut mark = vec![false; field.len()];
    let mut front = Vec::new();
    for i in strides[2]..field.len() - strides[2] {
        let side = field[i] < 0.;
        if strides
            .iter()
            .any(|&s| (field[i - s] < 0.) != side || (field[i + s] < 0.) != side)
            && inner(i)
        {
            mark[i] = true;
            front.push(i);
        }
    }
    for _ in 1..REACH {
        let mut next = Vec::new();
        for &i in &front {
            for s in strides {
                for j in [i - s, i + s] {
                    if !mark[j] && inner(j) {
                        mark[j] = true;
                        next.push(j);
                    }
                }
            }
        }
        front = next;
    }
    (0..field.len() as u32)
        .filter(|&i| mark[i as usize] && !observed.bound(i as usize, VALUE_BAND))
        .collect()
}

/// Minimise |laplacian f|^2 + PULL (f - start)^2 over the free nodes by conjugate
/// gradients; every other node keeps its value.
fn bend(
    grid: &Grid,
    field: &mut [f32],
    free: &[u32],
    progress: &mut impl FnMut(&str, usize, usize) -> bool,
) -> Result<()> {
    let strides = grid.strides();
    let wide = {
        let mut mark = vec![false; field.len()];
        for &i in free {
            mark[i as usize] = true;
            for s in strides {
                mark[i as usize - s] = true;
                mark[i as usize + s] = true;
            }
        }
        (0..mark.len() as u32)
            .filter(|&i| mark[i as usize])
            .collect::<Vec<_>>()
    };
    let laplacian = |v: &[f32], i: usize| {
        6. * v[i]
            - (v[i - 1]
                + v[i + 1]
                + v[i - strides[1]]
                + v[i + strides[1]]
                + v[i - strides[2]]
                + v[i + strides[2]])
    };
    let mut curved = vec![0f32; field.len()];
    for &i in &wide {
        curved[i as usize] = laplacian(field, i as usize);
    }
    let mut rest: Vec<f32> = free
        .iter()
        .map(|&i| -laplacian(&curved, i as usize))
        .collect();
    let mut direction = vec![0f32; field.len()];
    for (&i, &r) in free.iter().zip(&rest) {
        direction[i as usize] = r;
    }
    let squares = |v: &[f32]| v.iter().map(|&v| v as f64 * v as f64).sum::<f64>();
    let first = squares(&rest);
    let mut size = first;
    for iteration in 0..MAX_ITERATIONS {
        if size <= first * TOLERANCE * TOLERANCE || size <= 1e-20 {
            break;
        }
        if iteration % 8 == 0 {
            super::cancelled(progress, "close-smooth", iteration, MAX_ITERATIONS)?;
        }
        for &i in &wide {
            curved[i as usize] = laplacian(&direction, i as usize);
        }
        let image = |i: usize| laplacian(&curved, i) + PULL * direction[i];
        let energy: f64 = free
            .iter()
            .map(|&i| direction[i as usize] as f64 * image(i as usize) as f64)
            .sum();
        if energy.is_nan() || energy <= 0. {
            break;
        }
        let step = (size / energy) as f32;
        for (&i, r) in free.iter().zip(&mut rest) {
            let i = i as usize;
            field[i] += step * direction[i];
            *r -= step * image(i);
        }
        let next = squares(&rest);
        let keep = (next / size) as f32;
        for (&i, &r) in free.iter().zip(&rest) {
            let d = &mut direction[i as usize];
            *d = r + keep * *d;
        }
        size = next;
    }
    Ok(())
}
