use super::*;

/// Merge clamped curves with a regular G1 seam into one curve with a C1 seam.
/// The left clock is retained. A positive affine map places the right curve
/// at the seam and matches its first derivative without changing its shape.
pub fn merge_with_exact_c1_clock(
    left: &Curve,
    right: &Curve,
    max_work: u64,
) -> Result<GaugeMergeReport> {
    merge_with_matching_clock(left, right, max_work, ClockMatch::AffineC1)
}

/// Merge clamped curves whose regular seam can reach C2 by a positive
/// affine change of the right parameter. The left clock stays fixed.
/// Geometric G2 with a nonzero tangential acceleration correction requires
/// a nonlinear change and is refused by this operation.
pub fn merge_with_exact_c2_clock(
    left: &Curve,
    right: &Curve,
    max_work: u64,
) -> Result<GaugeMergeReport> {
    merge_with_matching_clock(left, right, max_work, ClockMatch::AffineC2)
}

/// Match a regular G2 seam to C2 with an exact fractional-linear change
/// of the right clock. The map must be increasing and pole-free over the
/// whole right domain, with exactly storable knots and weights.
pub fn merge_with_exact_projective_c2_clock(
    left: &Curve,
    right: &Curve,
    max_work: u64,
) -> Result<GaugeMergeReport> {
    merge_with_matching_clock(left, right, max_work, ClockMatch::ProjectiveC2)
}

#[derive(Clone, Copy)]
enum ClockMatch {
    AffineC1,
    AffineC2,
    ProjectiveC2,
}

fn merge_with_matching_clock(
    left: &Curve,
    right: &Curve,
    max_work: u64,
    matching: ClockMatch,
) -> Result<GaugeMergeReport> {
    use num_traits::Zero;

    use super::super::{
        exact_projective::{
            affine_curve::scale_curve_clock, mobius_spline::match_curve_seam_clock,
        },
        rational_edit::Work,
    };

    let seam = compare_exact_curve_geometric_seam(left, right, max_work)?;
    let refused = |reason, work_used| GaugeMergeReport {
        curve: None,
        work_used,
        refusal: Some(reason),
    };
    if let Some(reason) = seam.refusal {
        return Ok(refused(reason, seam.work_used));
    }
    let acceleration = seam.acceleration_scale;
    let compatible = match matching {
        ClockMatch::AffineC1 => true,
        ClockMatch::AffineC2 => acceleration.as_ref().is_some_and(Zero::is_zero),
        ClockMatch::ProjectiveC2 => acceleration.is_some(),
    };
    if !compatible {
        return Ok(refused(
            GaugeMergeRefusal::Join(Refusal::SeamMismatch),
            seam.work_used,
        ));
    }
    let Some(scale) = seam.speed_scale else {
        return Ok(refused(
            GaugeMergeRefusal::Join(Refusal::SeamMismatch),
            seam.work_used,
        ));
    };
    let mut work = Work {
        used: seam.work_used,
        limit: max_work,
    };
    let start = left.domain()[1];
    let transformed = match acceleration
        .filter(|a| matches!(matching, ClockMatch::ProjectiveC2) && !a.is_zero())
    {
        Some(acceleration) => {
            match_curve_seam_clock(right, start, &scale, &acceleration, &mut work)
                .map_err(GaugeMergeRefusal::Clock)
        }
        None => scale_curve_clock(right, start, scale, &mut work).map_err(GaugeMergeRefusal::Exact),
    };
    let aligned = match transformed {
        Ok(curve) => curve,
        Err(reason) => return Ok(refused(reason, work.used)),
    };
    finish_clock_merge(left, aligned, work)
}

fn finish_clock_merge(
    left: &Curve,
    right: Curve,
    work: super::super::rational_edit::Work,
) -> Result<GaugeMergeReport> {
    if work.used == work.limit {
        return Ok(GaugeMergeReport {
            curve: None,
            work_used: work.used,
            refusal: Some(GaugeMergeRefusal::Exact(
                super::super::rational_factor::Refusal::ResourceLimit,
            )),
        });
    }
    let mut merged = merge_with_exact_degree_elevation(left, &right, work.limit - work.used)?;
    merged.work_used += work.used;
    Ok(merged)
}

/// Merge curves whose two seam tangents vanish. Match the second derivatives
/// by a positive affine right clock; if both second derivatives also vanish,
/// translate the right clock with unit scale.
pub fn merge_with_exact_stationary_c2_clock(
    left: &Curve,
    right: &Curve,
    max_work: u64,
) -> Result<GaugeMergeReport> {
    use super::super::{exact_projective::affine_curve::scale_curve_clock, rational_edit::Work};

    left.validate()?;
    right.validate()?;
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Exact stationary seam work must be in 1..=1000000",
    )?;
    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    let mut transform = || {
        if let Some(reason) = seam_geometry_incompatibility(left, right) {
            return Err(GaugeMergeRefusal::Join(reason));
        }
        let scale = stationary_seam_scale(left, right, &mut work)?;
        scale_curve_clock(right, left.domain()[1], scale, &mut work)
            .map_err(GaugeMergeRefusal::Exact)
    };
    match transform() {
        Ok(aligned) => finish_clock_merge(left, aligned, work),
        Err(reason) => Ok(GaugeMergeReport {
            curve: None,
            work_used: work.used,
            refusal: Some(reason),
        }),
    }
}

fn stationary_seam_scale(
    left: &Curve,
    right: &Curve,
    work: &mut super::super::rational_edit::Work,
) -> std::result::Result<num_rational::BigRational, GaugeMergeRefusal> {
    use super::super::rational_factor::Refusal as ExactRefusal;
    use num_rational::BigRational as Q;
    use num_traits::{One, Signed, Zero};

    let [a, da, dda] = exact_endpoint_jets(left, true, work).map_err(GaugeMergeRefusal::Exact)?;
    let [b, db, ddb] = exact_endpoint_jets(right, false, work).map_err(GaugeMergeRefusal::Exact)?;
    let mismatch = GaugeMergeRefusal::Join(Refusal::SeamMismatch);
    if a != b || da.iter().chain(&db).any(|value| !value.is_zero()) {
        return Err(mismatch);
    }
    let Some(axis) = dda.iter().position(|value| !value.is_zero()) else {
        return if ddb.iter().all(Zero::is_zero) {
            Ok(Q::one())
        } else {
            Err(mismatch)
        };
    };
    let solve = || {
        let ratio = work.op(&ddb[axis], &dda[axis], |a, b| a / b)?;
        if !ratio.is_positive() {
            return Ok(None);
        }
        for (a, b) in dda.iter().zip(ddb) {
            if work.op(a, &ratio, |a, ratio| a * ratio)? != b {
                return Ok(None);
            }
        }
        let numerator = work.int(ratio.numer(), ratio.numer(), |n, _| n.sqrt())?;
        let denominator = work.int(ratio.denom(), ratio.denom(), |d, _| d.sqrt())?;
        let scale = Q::new(numerator, denominator);
        if work.op(&scale, &scale, |a, b| a * b)? != ratio {
            return Err(ExactRefusal::NotRepresentable);
        }
        Ok(Some(scale))
    };
    solve().map_err(GaugeMergeRefusal::Exact)?.ok_or(mismatch)
}

#[derive(Clone, Debug)]
pub struct C2ClockChainReport {
    pub curve: Option<Curve>,
    pub joins_verified: usize,
    pub work_used: u64,
    /// Zero-based index of the right source at the first failed join.
    pub refusal: Option<(usize, GaugeMergeRefusal)>,
}

/// Concatenate an ordered chain with regular C2 seams, preserving each
/// source's shape. Each right clock is matched against the accumulated
/// curve. All joins share one budget; a failed join emits no partial curve.
pub fn merge_chain_with_exact_projective_c2_clock(
    sources: &[&Curve],
    max_work: u64,
) -> Result<C2ClockChainReport> {
    merge_projective_c2_chain(sources, max_work, &mut Vec::new())
}

fn merge_projective_c2_chain(
    sources: &[&Curve],
    max_work: u64,
    seams: &mut Vec<f64>,
) -> Result<C2ClockChainReport> {
    crate::check(
        (1..=256).contains(&sources.len()),
        "C2 curve chain needs 1..=256 sources",
    )?;
    let controls = sources
        .iter()
        .try_fold(0usize, |n, curve| n.checked_add(curve.control_points.len()));
    crate::check(
        controls.is_some_and(|total| total <= 512),
        "C2 curve chain source controls must not exceed 512",
    )?;
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "C2 curve chain work must be in 1..=1000000",
    )?;
    for source in sources {
        source.validate()?;
    }
    let mut curve = sources[0].clone();
    let mut work_used = 0;
    for (index, right) in sources.iter().enumerate().skip(1) {
        let joined = if work_used == max_work {
            GaugeMergeReport {
                curve: None,
                work_used: 0,
                refusal: Some(GaugeMergeRefusal::Exact(
                    super::super::rational_factor::Refusal::ResourceLimit,
                )),
            }
        } else {
            merge_with_exact_projective_c2_clock(&curve, right, max_work - work_used)?
        };
        work_used += joined.work_used;
        let Some(merged) = joined.curve else {
            return Ok(C2ClockChainReport {
                curve: None,
                joins_verified: index - 1,
                work_used,
                refusal: Some((
                    index,
                    joined
                        .refusal
                        .unwrap_or(GaugeMergeRefusal::Join(Refusal::InvalidOutput)),
                )),
            });
        };
        seams.push(curve.domain()[1]);
        curve = merged;
    }
    Ok(C2ClockChainReport {
        curve: Some(curve),
        joins_verified: sources.len() - 1,
        work_used,
        refusal: None,
    })
}

#[derive(Clone, Debug)]
pub struct CompactC2ClockChainReport {
    pub chain: C2ClockChainReport,
    /// One entry per successful structural seam, in input order.
    pub seams: Vec<SeamCompaction>,
}

/// Build a regular C2 chain and compact only its join knots. Each accepted
/// removal preserves the complete curve in its final parameter domain.
/// Failed removals retain the last verified representation and record the
/// reason per seam; a failed join yields no curve or compaction results.
pub fn merge_and_compact_exact_projective_c2_chain(
    sources: &[&Curve],
    max_work: u64,
) -> Result<CompactC2ClockChainReport> {
    let mut parameters = Vec::new();
    let mut chain = merge_projective_c2_chain(sources, max_work, &mut parameters)?;
    let mut seams = Vec::new();
    if let Some(curve) = chain.curve.as_mut() {
        for parameter in parameters {
            seams.push(compact_seam(
                curve,
                parameter,
                &mut chain.work_used,
                max_work,
            )?);
        }
    }
    Ok(CompactC2ClockChainReport { chain, seams })
}

#[derive(Clone, Debug)]
pub struct ClosedC2ClockChainReport {
    pub chain: C2ClockChainReport,
    /// End-minus-start residuals in the joined curve's absolute parameter.
    /// Absent if an internal join failed.
    pub closure: Option<ExactCurveSeamJetReport>,
}

/// Assemble a curve chain and require an exact C2 wrap at the final seam.
/// The closure test matches position and both derivatives at the two ends
/// in the final parameter clock. The result is a closed clamped curve.
pub fn merge_closed_exact_projective_c2_chain(
    sources: &[&Curve],
    max_work: u64,
) -> Result<ClosedC2ClockChainReport> {
    let mut chain = merge_chain_with_exact_projective_c2_clock(sources, max_work)?;
    let Some(curve) = chain.curve.as_ref() else {
        return Ok(ClosedC2ClockChainReport {
            chain,
            closure: None,
        });
    };
    let remaining = max_work - chain.work_used;
    let closure = if remaining == 0 {
        ExactCurveSeamJetReport {
            residuals: None,
            continuity_order: None,
            work_used: 0,
            refusal: Some(GaugeMergeRefusal::Exact(
                super::super::rational_factor::Refusal::ResourceLimit,
            )),
        }
    } else {
        compare_curve_jets(curve, curve, remaining, false)?
    };
    chain.work_used += closure.work_used;
    if closure.continuity_order != Some(2) {
        chain.curve = None;
    }
    Ok(ClosedC2ClockChainReport {
        chain,
        closure: Some(closure),
    })
}
