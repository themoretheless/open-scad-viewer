use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactCurveSeamJetReport {
    /// Left-minus-right Cartesian residuals for position and two derivatives.
    pub residuals: Option<[Vec<num_rational::BigRational>; 3]>,
    /// Highest consecutive equal order, or none if positions differ or proof was refused.
    pub continuity_order: Option<usize>,
    pub work_used: u64,
    pub refusal: Option<GaugeMergeRefusal>,
}

/// Compare one-sided Cartesian jets at a shared absolute parameter.
/// Rational weights and knot spacing are included in the quotient derivatives.
pub fn compare_exact_curve_seam_jets(
    left: &Curve,
    right: &Curve,
    max_work: u64,
) -> Result<ExactCurveSeamJetReport> {
    compare_curve_jets(left, right, max_work, true)
}

pub(super) fn compare_curve_jets(
    left: &Curve,
    right: &Curve,
    max_work: u64,
    adjacent_domains: bool,
) -> Result<ExactCurveSeamJetReport> {
    use super::super::rational_edit::Work;
    use num_traits::Zero;

    left.validate()?;
    right.validate()?;
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Exact seam jet work must be in 1..=1000000",
    )?;
    let refused = |reason, work_used| ExactCurveSeamJetReport {
        residuals: None,
        continuity_order: None,
        work_used,
        refusal: Some(reason),
    };
    if let Some(reason) = seam_geometry_incompatibility(left, right) {
        return Ok(refused(GaugeMergeRefusal::Join(reason), 0));
    }
    if adjacent_domains && left.domain()[1] != right.domain()[0] {
        return Ok(refused(
            GaugeMergeRefusal::Join(Refusal::NonAdjacentDomain),
            0,
        ));
    }
    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    let mut compare = || {
        let a = exact_endpoint_jets(left, true, &mut work)?;
        let b = exact_endpoint_jets(right, false, &mut work)?;
        let mut differences = [Vec::new(), Vec::new(), Vec::new()];
        for ((a, b), residual) in a.into_iter().zip(b).zip(&mut differences) {
            for (a, b) in a.into_iter().zip(b) {
                residual.push(work.op(&a, &b, |a, b| a - b)?);
            }
        }
        Ok::<_, super::super::rational_factor::Refusal>(differences)
    };
    let residuals = match compare() {
        Ok(residuals) => residuals,
        Err(reason) => return Ok(refused(GaugeMergeRefusal::Exact(reason), work.used)),
    };
    let continuity_order = residuals
        .iter()
        .take_while(|row| row.iter().all(Zero::is_zero))
        .count()
        .checked_sub(1);
    Ok(ExactCurveSeamJetReport {
        residuals: Some(residuals),
        continuity_order,
        work_used: work.used,
        refusal: None,
    })
}

pub(super) fn seam_geometry_incompatibility(left: &Curve, right: &Curve) -> Option<Refusal> {
    [
        (left.periodic || right.periodic, Refusal::Periodic),
        (
            left.control_points[0].len() != right.control_points[0].len(),
            Refusal::DimensionMismatch,
        ),
        (!clamped(left) || !clamped(right), Refusal::NonClamped),
    ]
    .into_iter()
    .find_map(|(incompatible, reason)| incompatible.then_some(reason))
}

pub(super) fn exact_endpoint_jets(
    curve: &Curve,
    end: bool,
    work: &mut super::super::rational_edit::Work,
) -> std::result::Result<[Vec<num_rational::BigRational>; 3], super::super::rational_factor::Refusal> {
    use num_rational::BigRational as Q;
    use num_traits::{Signed, Zero};

    let p = curve.degree;
    let dimension = curve.control_points[0].len();
    let [lo, hi] = curve.domain();
    let endpoint = work.lift(if end { hi } else { lo })?;
    let span = |offset: usize, work: &mut super::super::rational_edit::Work| {
        let index = p + 1 + offset;
        let index = if end {
            curve.knots.len() - 1 - index
        } else {
            index
        };
        let knot = work.lift(curve.knots[index])?;
        let width = work.op(&knot, &endpoint, |a, b| (a - b).abs())?;
        if width.is_zero() {
            return Err(super::super::rational_factor::Refusal::InvalidOutput);
        }
        Ok(width)
    };
    let mut poles = Vec::new();
    for offset in 0..=p.min(2) {
        let index = if end {
            curve.control_points.len() - 1 - offset
        } else {
            offset
        };
        let weight = work.lift(curve.weights[index])?;
        let mut pole = Vec::new();
        for &coordinate in &curve.control_points[index] {
            let coordinate = work.lift(coordinate)?;
            pole.push(work.op(&coordinate, &weight, |a, b| a * b)?);
        }
        pole.push(weight);
        poles.push(pole);
    }
    let width = span(0, work)?;
    let scale = Q::from_integer(p.into()) / &width;
    let mut first = Vec::new();
    let mut second = vec![Q::zero(); dimension + 1];
    for axis in 0..=dimension {
        first.push(work.op(&poles[1][axis], &poles[0][axis], |a, b| (a - b) * &scale)?);
    }
    if p >= 2 {
        let next_scale = Q::from_integer(p.into()) / span(1, work)?;
        let second_scale = Q::from_integer((p - 1).into()) / &width;
        for axis in 0..=dimension {
            let next = work.op(&poles[2][axis], &poles[1][axis], |a, b| {
                (a - b) * &next_scale
            })?;
            second[axis] = work.op(&next, &first[axis], |a, b| (a - b) * &second_scale)?;
        }
    }
    if end {
        first.iter_mut().for_each(|value| *value = -value.clone());
    }
    let mut jets = [Vec::new(), Vec::new(), Vec::new()];
    let weight = &poles[0][dimension];
    for axis in 0..dimension {
        let position = work.op(&poles[0][axis], weight, |a, b| a / b)?;
        let correction = work.op(&position, &first[dimension], |a, b| a * b)?;
        let numerator = work.op(&first[axis], &correction, |a, b| a - b)?;
        let tangent = work.op(&numerator, weight, |a, b| a / b)?;
        let linear = work.op(&tangent, &first[dimension], |a, b| {
            a * b * Q::from_integer(2.into())
        })?;
        let quadratic = work.op(&position, &second[dimension], |a, b| a * b)?;
        let numerator = work.op(&second[axis], &linear, |a, b| a - b)?;
        let numerator = work.op(&numerator, &quadratic, |a, b| a - b)?;
        let acceleration = work.op(&numerator, weight, |a, b| a / b)?;
        jets[0].push(position);
        jets[1].push(tangent);
        jets[2].push(acceleration);
    }
    Ok(jets)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExactCurveGeometricSeamReport {
    /// Highest verified geometric continuity order, up to G2.
    pub continuity_order: Option<usize>,
    /// Positive ratio of the right tangent to the left tangent for G1 or G2.
    pub speed_scale: Option<num_rational::BigRational>,
    /// Tangential correction for G2, in the left tangent basis.
    pub acceleration_scale: Option<num_rational::BigRational>,
    pub work_used: u64,
    pub refusal: Option<GaugeMergeRefusal>,
}

/// Prove geometric continuity between the end of the first clamped curve
/// and the start of the second, allowing unrelated parameter intervals.
/// Stationary endpoints can establish G0 but require higher-order analysis
/// to establish a tangent direction.
pub fn compare_exact_curve_geometric_seam(
    left: &Curve,
    right: &Curve,
    max_work: u64,
) -> Result<ExactCurveGeometricSeamReport> {
    use super::super::rational_edit::Work;
    use num_traits::{Signed, Zero};

    left.validate()?;
    right.validate()?;
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Exact geometric seam work must be in 1..=1000000",
    )?;
    let mut report = ExactCurveGeometricSeamReport {
        continuity_order: None,
        speed_scale: None,
        acceleration_scale: None,
        work_used: 0,
        refusal: None,
    };
    if let Some(reason) = seam_geometry_incompatibility(left, right) {
        report.refusal = Some(GaugeMergeRefusal::Join(reason));
        return Ok(report);
    }
    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    let mut compare = || {
        let [a, da, dda] = exact_endpoint_jets(left, true, &mut work)?;
        let [b, db, ddb] = exact_endpoint_jets(right, false, &mut work)?;
        if a != b {
            return Ok(());
        }
        report.continuity_order = Some(0);
        let Some(axis) = da.iter().position(|value| !value.is_zero()) else {
            return Ok(());
        };
        let scale = work.op(&db[axis], &da[axis], |a, b| a / b)?;
        if !scale.is_positive() {
            return Ok(());
        }
        for (a, b) in da.iter().zip(db) {
            if work.op(a, &scale, |a, scale| a * scale)? != b {
                return Ok(());
            }
        }
        let squared = work.op(&scale, &scale, |a, b| a * b)?;
        report.continuity_order = Some(1);
        report.speed_scale = Some(scale);
        let mut difference = Vec::new();
        for (a, b) in dda.iter().zip(ddb) {
            let corrected = work.op(a, &squared, |a, square| a * square)?;
            difference.push(work.op(&b, &corrected, |a, b| a - b)?);
        }
        let acceleration = work.op(&difference[axis], &da[axis], |a, b| a / b)?;
        for (a, b) in da.iter().zip(difference) {
            if work.op(a, &acceleration, |a, acceleration| a * acceleration)? != b {
                return Ok(());
            }
        }
        report.continuity_order = Some(2);
        report.acceleration_scale = Some(acceleration);
        Ok::<_, super::super::rational_factor::Refusal>(())
    };
    if let Err(reason) = compare() {
        report.refusal = Some(GaugeMergeRefusal::Exact(reason));
    }
    report.work_used = work.used;
    Ok(report)
}
