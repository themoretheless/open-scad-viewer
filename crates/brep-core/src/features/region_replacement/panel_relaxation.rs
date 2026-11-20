//! Interior shape adjustment for polynomial, unit-domain Bezier corner panels.
//! The objective ranks proposals. It does not certify a curvature bound.
use nurbs_core::{
    Result,
    surface::{Axis, Surface, SurfaceEvaluator},
    surface_edit::elevate,
};

fn curvature(panel: &mut SurfaceEvaluator<'_>, u: f64, v: f64) -> Result<f64> {
    Ok(panel
        .evaluate(u, v)?
        .curvatures()
        .map_or(f64::INFINITY, |(k, h)| h.abs() + (h * h - k).max(0.).sqrt()))
}

fn samples(panel: &Surface, limit: f64) -> Result<(f64, Vec<(f64, f64)>)> {
    let mut evaluator = SurfaceEvaluator::new(panel)?;
    let mut active = Vec::new();
    let mut peak = 0.0_f64;
    for i in 0..=64 {
        for j in 0..64 {
            let (u, v) = (i as f64 / 64., j as f64 / 64.);
            let k = curvature(&mut evaluator, u, v)?;
            peak = peak.max(k);
            if k > limit {
                active.push((u, v));
            }
        }
    }
    Ok((peak, active))
}

pub(super) fn improve(panel: &Surface, runout: f64) -> Result<Option<Surface>> {
    let target = 8.5;
    let (original_peak, mut active) = samples(panel, target)?;
    if original_peak <= 10. || !original_peak.is_finite() {
        return Ok(None);
    }
    let angular = elevate(panel, Axis::U, 11)?;
    let mut seed = elevate(&angular, Axis::V, 11)?;
    // Elevation is a convex combination. Preserve exactly constant coordinates
    // at the collapsed end, including a flat terminal two-jet if present.
    for depth in 1..=3 {
        for k in 0..3 {
            let reference = panel.control_points[0][panel.degree_v][k];
            if panel.control_points.iter().all(|row| {
                row.iter()
                    .rev()
                    .take(depth)
                    .all(|point| point[k] == reference)
            }) {
                for row in &mut seed.control_points {
                    row[12 - depth][k] = reference;
                }
            }
        }
    }
    let mut candidate = seed.clone();
    let mut best = None;
    let mut best_peak = original_peak;
    // The three outermost rows on every side determine the boundary two-jet.
    // Only the 6 x 6 strictly interior poles participate in this solve.
    let free: Vec<_> = (3..9)
        .flat_map(|i| (3..9).flat_map(move |j| (0..3).map(move |k| (i, j, k))))
        .collect();
    let delta = runout * 1e-5;
    let size = free.len();
    let regularization = 0.0025;
    let mut damping = 0.1;
    for _ in 0..80 {
        let mut normal = vec![vec![0.; size]; size];
        let mut rhs = vec![0.; size];
        for (k, &(i, j, c)) in free.iter().enumerate() {
            normal[k][k] = damping + regularization;
            rhs[k] =
                regularization * (seed.control_points[i][j][c] - candidate.control_points[i][j][c]);
        }
        for &(u, v) in &active {
            let peak = curvature(&mut SurfaceEvaluator::new(&candidate)?, u, v)?;
            let excess = peak - target;
            if excess <= 0. {
                continue;
            }
            let mut gradient = Vec::with_capacity(size);
            for &(i, j, c) in &free {
                let prior = candidate.control_points[i][j][c];
                candidate.control_points[i][j][c] = prior + delta;
                let value = curvature(&mut SurfaceEvaluator::new(&candidate)?, u, v)?;
                candidate.control_points[i][j][c] = prior;
                gradient.push(2. * excess * (value - peak) / delta);
            }
            for i in 0..size {
                rhs[i] -= gradient[i] * excess * excess;
                for j in 0..=i {
                    normal[i][j] += gradient[i] * gradient[j];
                }
            }
        }
        // Cholesky factorization of the damped normal equations.
        for i in 0..size {
            for j in 0..=i {
                let v = normal[i][j] - (0..j).map(|k| normal[i][k] * normal[j][k]).sum::<f64>();
                normal[i][j] = if i == j { v.sqrt() } else { v / normal[j][j] };
            }
            rhs[i] = (rhs[i] - (0..i).map(|j| normal[i][j] * rhs[j]).sum::<f64>()) / normal[i][i];
        }
        for i in (0..size).rev() {
            rhs[i] =
                (rhs[i] - (i + 1..size).map(|j| normal[j][i] * rhs[j]).sum::<f64>()) / normal[i][i];
        }
        if rhs.iter().any(|v| !v.is_finite()) {
            break;
        }
        let mut trial = candidate.clone();
        for (&(i, j, k), dx) in free.iter().zip(rhs) {
            let x = seed.control_points[i][j][k];
            trial.control_points[i][j][k] =
                (candidate.control_points[i][j][k] + dx).clamp(x - 3. * runout, x + 3. * runout);
        }
        let (peak, violations) = samples(&trial, target)?;
        if peak < best_peak {
            best_peak = peak;
            best = Some(trial.clone());
        }
        if peak <= 9.7 {
            break;
        }
        let objective = |panel: &Surface, stations: &[(f64, f64)]| -> Result<f64> {
            let mut eval = SurfaceEvaluator::new(panel)?;
            let mut cost = 0.;
            for &(u, v) in stations {
                cost += (curvature(&mut eval, u, v)? - target).max(0.).powi(4);
            }
            for &(i, j, k) in &free {
                cost += regularization
                    * (panel.control_points[i][j][k] - seed.control_points[i][j][k]).powi(2);
            }
            Ok(cost)
        };
        if objective(&trial, &violations)? < objective(&candidate, &active)? {
            candidate = trial;
            active = violations;
            damping = (damping * 0.4).max(1e-6);
        } else {
            damping *= 4.;
        }
    }
    Ok(best)
}
