//! Signed distance next to the observed surface.
//! Each small piece of surface speaks for its own tangent plane, and a node takes the
//! weighted mean of the planes around it. Overlapping patches then average out
//! instead of adding up, and noise shrinks with the number of pieces in reach.
use super::{Surface, grid::Grid};
use crate::{Result, math::*};

/// Reach of one sample in grid steps.
const REACH: f64 = 3.;
/// Triangles are cut until no side is longer. Many layers over each other need fewer
/// pieces each, so the limit grows with the amount of surface, up to half the reach.
const PIECE: f64 = 0.75;
const LONGEST_PIECE: f64 = REACH / 2.;
/// Number of samples that the piece length aims at, and the one that is refused.
const WANTED_SAMPLES: f64 = 3e6;
const MAX_SAMPLES: usize = 12_000_000;
/// Distance up to which the observed surface decides the side of a node. This is also
/// how deep a body is at least taken to be behind a surface seen from one side only.
pub(super) const SIDE_BAND: f32 = 1.75;
/// Distance up to which the measured distance itself is kept. It is shorter, because a
/// skin that closes a thin piece from behind may run just past the deeper nodes.
pub(super) const VALUE_BAND: f32 = 1.;
/// Share of a full plane that must be present around a node or a vertex. The edge of
/// a flat patch has one half, so this ends about a third of a step past the edge.
pub(super) const COVERAGE: f32 = 0.35;

pub(super) struct Observed {
    /// Distance in steps, positive outside. Meaningful where `bound` says so.
    pub distance: Vec<f32>,
    /// Surface in reach as a share of a full plane through the node.
    pub coverage: Vec<f32>,
    pub colors: Vec<[u8; 3]>,
}
impl Observed {
    /// Whether a node within `band` steps of the observed surface is bound to it.
    pub fn bound(&self, i: usize, band: f32) -> bool {
        let d = self.distance[i];
        if d.abs() > band || self.coverage[i] <= 0. {
            return false;
        }
        // A plane at a distance covers less of the reach; compare like with like.
        let reach = 1. - d * d / (REACH * REACH) as f32;
        self.coverage[i] >= COVERAGE * reach.powi(5)
    }
}

/// Sums per node: weight, weighted distance, weighted colour. They are always touched
/// together, so they lie together.
struct Splat(Vec<[f32; 5]>);

pub(super) fn observe(
    surface: &Surface,
    kept: &[u32],
    grid: &Grid,
    progress: &mut impl FnMut(&str, usize, usize) -> bool,
) -> Result<Observed> {
    let mut splat = Splat(vec![[0.; 5]; grid.nodes()]);
    let longest_squared = piece_squared(surface, kept, grid)?;
    let mut samples = 0usize;
    let mut stack: Vec<[(V3, V3); 3]> = Vec::with_capacity(64);
    for (ti, &t) in kept.iter().enumerate() {
        if ti % 1024 == 0 {
            super::cancelled(progress, "close-observe", ti, kept.len())?;
        }
        let corners = surface.triangles[t as usize].map(|i| {
            (
                grid.local(surface.positions[i as usize]),
                surface.colors[i as usize].map(f64::from),
            )
        });
        let area = cross(
            sub(corners[1].0, corners[0].0),
            sub(corners[2].0, corners[0].0),
        );
        let double = norm(area);
        if double <= 1e-12 {
            continue;
        }
        let normal = scale(area, 1. / double);
        stack.push(corners);
        // Halving the longest side ends after a bounded number of steps, because the
        // triangle lies inside the grid.
        while let Some(piece) = stack.pop() {
            let sides: [f64; 3] = std::array::from_fn(|k| {
                let d = sub(piece[(k + 1) % 3].0, piece[k].0);
                dot(d, d)
            });
            let longest = (0..3).fold(0, |a, b| if sides[b] > sides[a] { b } else { a });
            if sides[longest] > longest_squared {
                let (a, b, c) = (
                    piece[longest],
                    piece[(longest + 1) % 3],
                    piece[(longest + 2) % 3],
                );
                let middle = (scale(add(a.0, b.0), 0.5), scale(add(a.1, b.1), 0.5));
                stack.push([a, middle, c]);
                stack.push([middle, b, c]);
                continue;
            }
            samples += 1;
            if samples > MAX_SAMPLES {
                return Err(over_budget());
            }
            if samples % 65_536 == 0 {
                super::cancelled(progress, "close-observe", ti, kept.len())?;
            }
            let third = 1. / 3.;
            let center = scale(add(add(piece[0].0, piece[1].0), piece[2].0), third);
            let color = scale(add(add(piece[0].1, piece[1].1), piece[2].1), third);
            let part = norm(cross(
                sub(piece[1].0, piece[0].0),
                sub(piece[2].0, piece[0].0),
            )) * 0.5;
            splat.add(grid, center, normal, color, part);
        }
    }
    Ok(splat.finish())
}

fn over_budget() -> crate::Error {
    crate::error("Closing sample budget exceeded; the surface covers itself too many times")
}

/// Square of the longest side a sample may stand for.
fn piece_squared(surface: &Surface, kept: &[u32], grid: &Grid) -> Result<f64> {
    let area: f64 = kept
        .iter()
        .map(|&t| {
            let p = surface.triangles[t as usize].map(|i| surface.positions[i as usize]);
            norm(cross(sub(p[1], p[0]), sub(p[2], p[0]))) * 0.5
        })
        .sum::<f64>()
        / (grid.step * grid.step);
    // Halving leaves pieces of about a fifth to two fifths of the squared side.
    let wanted = 4. * area / WANTED_SAMPLES;
    let squared = wanted.clamp(PIECE * PIECE, LONGEST_PIECE * LONGEST_PIECE);
    // No triangle with such sides is larger than an equilateral one, which covers less
    // than 0.44 of the square. Refuse what cannot fit before spending the time.
    if area > 0.44 * squared * MAX_SAMPLES as f64 {
        return Err(over_budget());
    }
    Ok(squared)
}

impl Splat {
    fn add(&mut self, grid: &Grid, p: V3, normal: V3, color: V3, area: f64) {
        let low: [usize; 3] = std::array::from_fn(|k| (p[k] - REACH).ceil().max(0.) as usize);
        let high: [usize; 3] = std::array::from_fn(|k| {
            ((p[k] + REACH).floor().max(0.) as usize).min(grid.size[k] - 1)
        });
        let strides = grid.strides();
        let inverse = (1. / (REACH * REACH)) as f32;
        let normal = normal.map(|v| v as f32);
        let color = color.map(|v| v as f32);
        let area = area as f32;
        let first = (low[0] as f64 - p[0]) as f32;
        for z in low[2]..=high[2] {
            let dz = (z as f64 - p[2]) as f32;
            for y in low[1]..=high[1] {
                let dy = (y as f64 - p[1]) as f32;
                let rest = 1. - (dz * dz + dy * dy) * inverse;
                if rest <= 0. {
                    continue;
                }
                let plane = dy * normal[1] + dz * normal[2];
                let row = y * strides[1] + z * strides[2];
                for (k, sum) in self.0[row + low[0]..=row + high[0]].iter_mut().enumerate() {
                    let dx = first + k as f32;
                    let t = (rest - dx * dx * inverse).max(0.);
                    let w = t * t * t * t * area;
                    let values = [1., dx * normal[0] + plane, color[0], color[1], color[2]];
                    for (sum, value) in sum.iter_mut().zip(values) {
                        *sum += w * value;
                    }
                }
            }
        }
    }
    fn finish(self) -> Observed {
        // Weight that a full plane through a node collects.
        let full = (std::f64::consts::PI * REACH * REACH / 5.) as f32;
        let mean = |sum: &[f32; 5], k: usize| if sum[0] > 0. { sum[k] / sum[0] } else { 0. };
        Observed {
            distance: self.0.iter().map(|sum| mean(sum, 1)).collect(),
            coverage: self.0.iter().map(|sum| sum[0] / full).collect(),
            colors: self
                .0
                .iter()
                .map(|sum| [2, 3, 4].map(|k| mean(sum, k).round().clamp(0., 255.) as u8))
                .collect(),
        }
    }
}
