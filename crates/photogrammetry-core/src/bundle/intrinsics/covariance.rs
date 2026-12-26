//! How well the observations determine the refined intrinsics and poses.
use super::*;

/// Standard deviations of a refined state. Parameters kept fixed have none.
#[derive(Clone, Debug)]
pub struct IntrinsicBundleUncertainty {
    /// Residual standard deviation of one pixel coordinate the estimate rests on.
    pub pixel_sigma: f64,
    /// In the parameter order of the masks, for every intrinsics block.
    pub intrinsics: Vec<[Option<f64>; INTRINSIC_PARAMETERS]>,
    /// Covariance of the same parameters, zero for the fixed ones.
    pub covariance: Vec<[[f64; INTRINSIC_PARAMETERS]; INTRINSIC_PARAMETERS]>,
    /// Orientation in radians about the camera axes, then the translation, both
    /// relative to the fixed poses.
    pub poses: Vec<Option<[f64; 6]>>,
}

/// Uncertainty of a state at its optimum: the inverse of the normal matrix with
/// the points eliminated, scaled by the residual variance. A combination of
/// parameters that the observations leave free is an error, not a large number.
pub fn intrinsic_uncertainty(
    state: &IntrinsicBundleState,
    setup: &IntrinsicBundleSetup,
    observations: &[Observation],
    options: &IntrinsicBundleOptions,
) -> Result<IntrinsicBundleUncertainty> {
    let undetermined = || crate::error("The observations do not determine all free parameters");
    let layout = validate(state, setup, observations, options)?;
    let n = layout.dimension;
    let points = if setup.fixed_points {
        0
    } else {
        3 * layout.tracks.len()
    };
    let gauge = usize::from(setup.scale_gauge.is_some());
    let freedom = (2 * observations.len() + gauge)
        .checked_sub(n + points)
        .filter(|&f| f > 0)
        .ok_or_else(undetermined)?;
    let (cost, _) =
        cost(state, setup, observations, options.huber_delta).ok_or_else(undetermined)?;
    let variance = cost / freedom as f64;
    let linear = linearize(state, setup, observations, &layout, options.huber_delta)
        .ok_or_else(undetermined)?;
    let (mut hessian, _, _) = reduce(&linear, 0.).ok_or_else(undetermined)?;
    // The baseline that carries the scale is known; without it the scale is free.
    if let Some([anchor, other]) = setup.scale_gauge
        && let Some(column) = layout.pose_columns[other]
    {
        let pose = &state.poses[other];
        let baseline = sub(pose.center(), state.poses[anchor].center());
        // The centre moves by -Rᵀ dt.
        let slope = mv(pose.rotation, scale(baseline, -1. / norm(baseline)));
        let weight = (0..3)
            .map(|i| hessian[(column + 3 + i) * n + column + 3 + i])
            .fold(0., f64::max);
        for i in 0..3 {
            for j in 0..3 {
                hessian[(column + 3 + i) * n + column + 3 + j] += weight * slope[i] * slope[j];
            }
        }
    }
    // Sizes before the points take their part, so that a parameter the points
    // can absorb leaves a small pivot.
    let sizes: Vec<f64> = (0..n).map(|i| linear.hessian[i * n + i].sqrt()).collect();
    if sizes.iter().any(|s| s.is_nan() || *s <= 0.) {
        return Err(undetermined());
    }
    for i in 0..n {
        for j in 0..n {
            hessian[i * n + j] /= sizes[i] * sizes[j];
        }
    }
    cholesky_factor(&mut hessian, n).ok_or_else(undetermined)?;
    if (0..n).any(|i| hessian[i * n + i] < 1e-4) {
        return Err(undetermined());
    }
    let mut deviations = Vec::with_capacity(n);
    let mut covariance =
        vec![[[0.; INTRINSIC_PARAMETERS]; INTRINSIC_PARAMETERS]; layout.intrinsic_columns.len()];
    for i in 0..n {
        let mut unit = vec![0.; n];
        unit[i] = 1.;
        cholesky_substitute(&hessian, &mut unit).ok_or_else(undetermined)?;
        deviations.push((variance * unit[i]).sqrt() / sizes[i]);
        for (matrix, columns) in covariance.iter_mut().zip(&layout.intrinsic_columns) {
            for a in (0..INTRINSIC_PARAMETERS).filter(|&a| columns[a] == Some(i)) {
                for (b, column) in columns.iter().enumerate() {
                    if let Some(j) = *column {
                        matrix[a][b] = variance * unit[j] / (sizes[i] * sizes[j]);
                    }
                }
            }
        }
    }
    Ok(IntrinsicBundleUncertainty {
        pixel_sigma: variance.sqrt(),
        intrinsics: layout
            .intrinsic_columns
            .iter()
            .map(|columns| columns.map(|column| column.map(|c| deviations[c])))
            .collect(),
        covariance,
        poses: layout
            .pose_columns
            .iter()
            .map(|column| column.map(|c| std::array::from_fn(|i| deviations[c + i])))
            .collect(),
    })
}
