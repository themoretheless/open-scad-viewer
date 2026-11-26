//! Exact rational edge identity under a common affine parameterization.
use crate::{Curve, Error, Result};
use num_rational::BigRational;
use num_traits::ToPrimitive;
use nurbs_core::curve_partition_agreement::{
    verify_exact_bspline_restriction, verify_source_closure,
};

fn rim_unproved(message: &str) -> Error {
    Error::new("BREP_SS_FACE_MEMBERSHIP_UNPROVEN", message)
}

pub(crate) fn map_clock(parameter: f64, source: [f64; 2], target: [f64; 2], reversed: bool) -> Option<f64> {
    let [source_lo, source_hi] = source.map(BigRational::from_float);
    let [target_lo, target_hi] = target.map(BigRational::from_float);
    let source_lo = source_lo?;
    let target_lo = target_lo?;
    let normalized = (BigRational::from_float(parameter)? - &source_lo) / (source_hi? - source_lo);
    let span = target_hi? - &target_lo;
    let mapped = if reversed {
        &target_lo + &span - normalized * &span
    } else {
        target_lo + normalized * span
    };
    let value = mapped.to_f64()?;
    (BigRational::from_float(value)? == mapped).then_some(value)
}

// Keep exactly the poles and knots read by the nonempty native spans.
pub(crate) fn open_active_basis(curve: &Curve) -> Curve {
    let degree = curve.degree;
    let active = (degree..curve.control_points.len())
        .filter(|&i| curve.knots[i] < curve.knots[i + 1]);
    let first = active.clone().next().expect("validated active curve domain") - degree;
    let last = active.last().expect("validated active curve domain");
    Curve {
        degree,
        knots: curve.knots[first..last + degree + 2].to_vec(),
        control_points: curve.control_points[first..=last].to_vec(),
        weights: curve.weights[first..=last].to_vec(),
        periodic: false,
    }
}

pub(crate) fn reclock_curve(source: &Curve, target_domain: [f64; 2], reversed: bool) -> Option<Curve> {
    let domain = source.domain();
    let mut normalized = source.clone();
    for knot in &mut normalized.knots {
        *knot = map_clock(*knot, domain, target_domain, reversed)?;
    }
    if reversed {
        normalized.knots.reverse();
        normalized.control_points.reverse();
        normalized.weights.reverse();
    }
    Some(normalized)
}

pub(crate) fn same_curve(source: &Curve, target: &Curve, reversed: bool, remaining: &mut u64) -> Result<bool> {
    if !reversed && source == target {
        return Ok(true);
    }
    let Some(mut normalized) = reclock_curve(source, target.domain(), reversed) else {
        return Ok(false);
    };
    if &normalized == target {
        return Ok(true);
    }
    // Compare ordinary B-spline basis functions over one complete native
    // period. Check exact closure first because periodic evaluation identifies
    // the two ends, whereas the interval proof uses their separate limits.
    let open_target;
    let target = if normalized.periodic || target.periodic {
        if !verify_source_closure(&normalized)? || !verify_source_closure(target)? {
            return Ok(false);
        }
        normalized = open_active_basis(&normalized);
        open_target = open_active_basis(target);
        &open_target
    } else {
        target
    };
    // On an active span i the de Boor recurrence reads knots i-p+1
    // through i+p. The first and last entries of a validated knot vector
    // therefore cannot affect any native span (or its one-sided limits).
    if normalized.degree > 0
        && normalized.degree == target.degree
        && normalized.control_points == target.control_points
        && normalized.weights == target.weights
        && normalized.knots[1..normalized.knots.len() - 1] == target.knots[1..target.knots.len() - 1]
    {
        return Ok(true);
    }
    if *remaining == 0 {
        return Err(rim_unproved("Exact rim curve proof work exhausted"));
    }
    let Some(proof) = verify_exact_bspline_restriction(
        target,
        &normalized,
        *remaining,
    )?
    else {
        return Ok(false);
    };
    *remaining -= proof.work_used;
    match proof.outcome {
        cad_predicates::BezierIdentity::Equal => Ok(true),
        cad_predicates::BezierIdentity::Different => Ok(false),
        cad_predicates::BezierIdentity::Indeterminate(_) => {
            Err(rim_unproved("Exact rim curve identity remains unresolved"))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exterior_knots_do_not_consume_rim_identity_budget() {
        let original = Curve {
            degree: 2,
            knots: vec![-1., 0., 0., 1., 1., 2.],
            control_points: vec![vec![1., 0., 0.], vec![1., 1., 0.], vec![0., 1., 0.]],
            weights: vec![1., 0.75, 1.],
            periodic: false,
        };
        let mut clamped = original.clone();
        clamped.knots[0] = 0.;
        clamped.knots[5] = 1.;
        let mut budget = 0;
        assert!(same_curve(&original, &clamped, false, &mut budget).unwrap());
        clamped.control_points[1][2] = 0.5;
        assert!(same_curve(&original, &clamped, false, &mut budget).is_err());
    }
}
