//! Brightness of each photo relative to the others, from surface points that
//! several photos show.
use super::{
    mesh::Mesh,
    view::{Sight, View},
    work::Work,
};
use crate::{Result, area_samples::spread, math::*};

const POINTS: usize = 6000;
/// Photos remembered per point, the best ones.
const KEPT: usize = 12;
/// Values near the ends of the range are clipped and carry no ratio.
const USABLE: std::ops::RangeInclusive<f32> = 6.0..=249.0;
const ROUNDS: usize = 12;
/// Largest correction either way.
const MAX_LOG_GAIN: f64 = 1.3862943611198906;

struct Point {
    position: V3,
    normal: V3,
    seen: Vec<(f32, u16, [f32; 3])>,
}

pub(super) struct Levels {
    points: Vec<Point>,
}

impl Levels {
    pub fn new(mesh: &Mesh) -> Self {
        let points = spread(mesh.len(), |t| mesh.corners(t), POINTS);
        Self {
            points: points
                .into_iter()
                .map(|(position, t)| Point {
                    position,
                    normal: mesh.normal(t as usize),
                    seen: Vec::new(),
                })
                .collect(),
        }
    }

    pub fn add_view(
        &mut self,
        index: usize,
        view: &View,
        depth: &[f32],
        min_cosine: f64,
        work: &mut Work,
    ) -> Result<()> {
        for point in &mut self.points {
            work.spend(16)?;
            let p = view.camera.camera_point(point.position);
            let n = view.turn(point.normal);
            let facing = -dot(n, p) / (norm(n) * norm(p));
            if facing.is_nan() || facing < min_cosine {
                continue;
            }
            let Some(uv) = view.pixel(p) else {
                continue;
            };
            if view.sight(depth, p, n) != Sight::Clear {
                continue;
            }
            let score = (facing / (p[2] * p[2])) as f32;
            let slot = point.seen.partition_point(|s| s.0 >= score);
            if slot < KEPT {
                point
                    .seen
                    .insert(slot, (score, index as u16, view.color(uv)));
                point.seen.truncate(KEPT);
            }
        }
        Ok(())
    }

    /// Factor per photo and channel. Photos share one average brightness;
    /// a photo that overlaps no other keeps its own.
    pub fn gains(&self, views: usize, work: &mut Work) -> Result<Vec<[f32; 3]>> {
        let mut result = vec![[1f32; 3]; views];
        for channel in 0..3 {
            let rows: Vec<Vec<(usize, f64)>> = self
                .points
                .iter()
                .map(|p| {
                    p.seen
                        .iter()
                        .filter(|s| USABLE.contains(&s.2[channel]))
                        .map(|s| (s.1 as usize, (s.2[channel] as f64).ln()))
                        .collect()
                })
                .filter(|row: &Vec<_>| row.len() > 1)
                .collect();
            let logs = solve_logs(&rows, views, work)?;
            for (gain, log) in result.iter_mut().zip(logs) {
                gain[channel] = log.clamp(-MAX_LOG_GAIN, MAX_LOG_GAIN).exp() as f32;
            }
        }
        Ok(result)
    }
}

/// Reweighted least squares: every point has one unknown true value, which is
/// eliminated, so only the photo factors remain. Highlights and small
/// misalignments get a low weight from the absolute-value loss.
fn solve_logs(rows: &[Vec<(usize, f64)>], n: usize, work: &mut Work) -> Result<Vec<f64>> {
    let mut gain = vec![0f64; n];
    if rows.is_empty() {
        return Ok(gain);
    }
    for round in 0..ROUNDS {
        let mut a = vec![0f64; n * n];
        let mut b = vec![0f64; n];
        for row in rows {
            work.spend((row.len() * row.len()) as u64)?;
            let level = |w: &[f64]| {
                let total: f64 = w.iter().sum();
                let sum: f64 = row.iter().zip(w).map(|(r, w)| w * (r.1 + gain[r.0])).sum();
                (sum / total, total)
            };
            let flat = vec![1.; row.len()];
            let (mean, _) = level(&flat);
            let weights: Vec<f64> = if round == 0 {
                flat
            } else {
                row.iter()
                    .map(|r| 1. / (r.1 + gain[r.0] - mean).abs().max(0.02))
                    .collect()
            };
            let total: f64 = weights.iter().sum();
            let raw: f64 = row.iter().zip(&weights).map(|(r, w)| w * r.1).sum::<f64>() / total;
            for (&(i, value), &w) in row.iter().zip(&weights) {
                a[i * n + i] += w;
                b[i] -= w * (value - raw);
                for (&(j, _), &u) in row.iter().zip(&weights) {
                    a[i * n + j] -= w * u / total;
                }
            }
        }
        // The common factor is free; a tiny pull towards one fixes it.
        let trace: f64 = (0..n).map(|i| a[i * n + i]).sum();
        for i in 0..n {
            a[i * n + i] += 1e-6 * trace.max(1e-9);
        }
        work.spend((n * n * n / 3) as u64 + 1)?;
        let next = cholesky_solve(&mut a, b, n)
            .ok_or_else(|| crate::error("Brightness levels of the photos could not be solved"))?;
        let change = next
            .iter()
            .zip(&gain)
            .map(|(a, b)| (a - b).abs())
            .fold(0., f64::max);
        gain = next;
        if change < 1e-6 {
            break;
        }
    }
    Ok(gain)
}

fn cholesky_solve(a: &mut [f64], mut b: Vec<f64>, n: usize) -> Option<Vec<f64>> {
    for j in 0..n {
        for i in j..n {
            let sum: f64 = (0..j).map(|k| a[i * n + k] * a[j * n + k]).sum();
            let value = a[i * n + j] - sum;
            if i == j {
                if value.is_nan() || value <= 0. {
                    return None;
                }
                a[j * n + j] = value.sqrt();
            } else {
                a[i * n + j] = value / a[j * n + j];
            }
        }
    }
    for i in 0..n {
        let sum: f64 = (0..i).map(|k| a[i * n + k] * b[k]).sum();
        b[i] = (b[i] - sum) / a[i * n + i];
    }
    for i in (0..n).rev() {
        let sum: f64 = (i + 1..n).map(|k| a[k * n + i] * b[k]).sum();
        b[i] = (b[i] - sum) / a[i * n + i];
    }
    Some(b)
}
