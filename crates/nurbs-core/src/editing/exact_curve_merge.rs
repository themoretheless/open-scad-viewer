//! Structural C0 concatenation retaining both original absolute parameter laws.
use crate::{Result, curve::Curve};
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    Periodic,
    DegreeMismatch,
    DimensionMismatch,
    NonClamped,
    NonAdjacentDomain,
    SeamMismatch,
    ControlLimit,
    InvalidOutput,
}
#[derive(Clone, Debug)]
pub struct Report {
    /// No approximate or partly merged curve is emitted on refusal.
    pub curve: Option<Curve>,
    pub refusal: Option<Refusal>,
}
/// Merge same-degree clamped nonperiodic curves with exactly adjacent domains
/// and identical shared Cartesian control AND stored weight. No normalization,
/// fitting, snapping, gauge conversion or geometric matching is performed.
/// The output retains the seam at degree multiplicity; optional exact knot
/// simplification is separate. No G1/G2, simplicity or wire-topology claim.
/// Bounded structural copies use the unchanged256-control limit, with no
/// numeric geometry arithmetic or additional predicate/work budget.
pub fn merge(left: &Curve, right: &Curve) -> Result<Report> {
    left.validate()?;
    right.validate()?;
    if let Some(reason) = incompatibility(left, right, true) {
        return Ok(Report {
            curve: None,
            refusal: Some(reason),
        });
    }
    let mut curve = left.clone();
    append(&mut curve, right);
    if curve.validate().is_err() {
        return Ok(Report {
            curve: None,
            refusal: Some(Refusal::InvalidOutput),
        });
    }
    Ok(Report {
        curve: Some(curve),
        refusal: None,
    })
}
fn incompatibility(left: &Curve, right: &Curve, require_equal_weights: bool) -> Option<Refusal> {
    if left.periodic || right.periodic {
        return Some(Refusal::Periodic);
    }
    let p = left.degree;
    if p != right.degree {
        return Some(Refusal::DegreeMismatch);
    }
    if left.control_points[0].len() != right.control_points[0].len() {
        return Some(Refusal::DimensionMismatch);
    }
    let na = left.control_points.len();
    let nb = right.control_points.len();
    if !clamped(left) || !clamped(right) {
        return Some(Refusal::NonClamped);
    }
    if left.domain()[1] != right.domain()[0] {
        return Some(Refusal::NonAdjacentDomain);
    }
    if na + nb - 1 > 256 {
        return Some(Refusal::ControlLimit);
    }
    if left.control_points[na - 1] != right.control_points[0]
        || (require_equal_weights && left.weights[na - 1] != right.weights[0])
    {
        return Some(Refusal::SeamMismatch);
    }
    None
}
fn clamped(curve: &Curve) -> bool {
    let [start, end] = curve.domain();
    curve.knots[..=curve.degree].iter().all(|&u| u == start)
        && curve.knots[curve.control_points.len()..]
            .iter()
            .all(|&u| u == end)
}

// Only called with compatible validated storage. Mutates one private net;
// the chain never allocates another full candidate at each intermediate join.
fn append(curve: &mut Curve, right: &Curve) {
    let p = curve.degree;
    let seam = curve.domain()[1];
    curve.knots.truncate(curve.knots.len() - p - 1);
    curve.knots.extend(std::iter::repeat_n(seam, p));
    curve.knots.extend_from_slice(&right.knots[p + 1..]);
    curve
        .control_points
        .extend(right.control_points.iter().skip(1).cloned());
    curve.weights.extend_from_slice(&right.weights[1..]);
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChainRefusal {
    /// Index of the right source curve at the rejected join (starting at1).
    pub right_source: usize,
    pub reason: Refusal,
}
#[derive(Clone, Debug)]
pub struct ChainReport {
    pub curve: Option<Curve>,
    pub joins_verified: usize,
    pub refusal: Option<ChainRefusal>,
}
/// Atomically assemble an ordered chain with the same exact structural rules.
/// Source count<=256, aggregate source controls<=512 (the maximum input data
/// of the existing two-curve API), output controls<=256. All source curves are
/// validated first. A failed late join emits no partial profile; inputs remain
/// borrowed and unchanged. A single valid source is returned unchanged, and
/// does not assert closure, topology or compatibility with any other source.
pub fn merge_chain(sources: &[Curve]) -> Result<ChainReport> {
    crate::check(
        !sources.is_empty() && sources.len() <= 256,
        "Curve chain needs1..=256 sources",
    )?;
    let total = sources
        .iter()
        .try_fold(0usize, |n, c| n.checked_add(c.control_points.len()));
    crate::check(
        total.is_some_and(|n| n <= 512),
        "Curve chain source controls must not exceed512",
    )?;
    for source in sources {
        source.validate()?;
    }
    let mut curve = sources[0].clone();
    let mut verified = 0;
    for (index, right) in sources.iter().enumerate().skip(1) {
        let failed = |reason| ChainReport {
            curve: None,
            joins_verified: verified,
            refusal: Some(ChainRefusal {
                right_source: index,
                reason,
            }),
        };
        if let Some(reason) = incompatibility(&curve, right, true) {
            return Ok(failed(reason));
        }
        append(&mut curve, right);
        if curve.validate().is_err() {
            return Ok(failed(Refusal::InvalidOutput));
        }
        verified += 1;
    }
    Ok(ChainReport {
        curve: Some(curve),
        joins_verified: verified,
        refusal: None,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GaugeMergeRefusal {
    Join(Refusal),
    Exact(super::rational_factor::Refusal),
    Clock(super::exact_projective::Refusal),
}

#[derive(Clone, Debug)]
pub struct GaugeMergeReport {
    pub curve: Option<Curve>,
    pub work_used: u64,
    pub refusal: Option<GaugeMergeRefusal>,
}

/// Concatenate two clamped curves with the same degree and an identical
/// Cartesian seam pole. A uniform rational scale aligns the right weights
/// to the left seam; the complete net is stored with one exact common gauge.
/// Both curves retain their absolute parameter laws.
pub fn merge_with_weight_scaling(
    left: &Curve,
    right: &Curve,
    max_work: u64,
) -> Result<GaugeMergeReport> {
    merge_chain_with_weight_scaling(&[left, right], max_work)
}

/// Concatenate an ordered chain with one rational weight scale per source.
/// The complete chain is stored once, using a single common exact gauge.
pub fn merge_chain_with_weight_scaling(
    sources: &[&Curve],
    max_work: u64,
) -> Result<GaugeMergeReport> {
    use super::rational_edit::{Work, store};
    use num_rational::BigRational as Q;

    crate::check(
        !sources.is_empty() && sources.len() <= 256,
        "Curve chain needs 1..=256 sources",
    )?;
    for source in sources {
        source.validate()?;
    }
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Exact gauge merge work must be in 1..=1000000",
    )?;
    let refused = |reason, work_used| GaugeMergeReport {
        curve: None,
        work_used,
        refusal: Some(reason),
    };
    if sources.len() == 1 {
        return Ok(GaugeMergeReport {
            curve: Some(sources[0].clone()),
            work_used: 0,
            refusal: None,
        });
    }
    let merged_controls = 1 + sources
        .iter()
        .map(|source| source.control_points.len() - 1)
        .sum::<usize>();
    if merged_controls > 256 {
        return Ok(refused(GaugeMergeRefusal::Join(Refusal::ControlLimit), 0));
    }
    for pair in sources.windows(2) {
        if let Some(reason) = incompatibility(pair[0], pair[1], false) {
            return Ok(refused(GaugeMergeRefusal::Join(reason), 0));
        }
    }
    let mut work = Work {
        used: 0,
        limit: max_work,
    };
    let mut build = || {
        let mut curve = sources[0].clone();
        let mut weights = curve
            .weights
            .iter()
            .map(|&weight| work.lift(weight))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        for right in &sources[1..] {
            let seam = work.lift(right.weights[0])?;
            let scale = work.op(weights.last().expect("validated weights"), &seam, |a, b| {
                a / b
            })?;
            for &weight in &right.weights[1..] {
                let weight = work.lift(weight)?;
                weights.push(work.op(&weight, &scale, |a, b| a * b)?);
            }
            append(&mut curve, right);
        }
        let dimension = curve.control_points[0].len();
        let mut homogeneous = vec![Vec::<Q>::new(); dimension + 1];
        for (pole, weight) in curve.control_points.iter().zip(weights) {
            for (channel, &coordinate) in homogeneous.iter_mut().zip(pole) {
                let coordinate = work.lift(coordinate)?;
                channel.push(work.op(&coordinate, &weight, |a, b| a * b)?);
            }
            homogeneous[dimension].push(weight);
        }
        (curve.control_points, curve.weights) = store(&homogeneous, &mut work)?;
        Ok(curve)
    };
    let curve = match build() {
        Ok(curve) => curve,
        Err(reason) => return Ok(refused(GaugeMergeRefusal::Exact(reason), work.used)),
    };
    if curve.validate().is_err() {
        return Ok(refused(
            GaugeMergeRefusal::Join(Refusal::InvalidOutput),
            work.used,
        ));
    }
    Ok(GaugeMergeReport {
        curve: Some(curve),
        work_used: work.used,
        refusal: None,
    })
}

/// Join two clamped NURBS curves, elevating the lower degree exactly and
/// reconciling the weights in a common gauge. Both operations share one
/// work budget. Each source parameter interval is retained.
pub fn merge_with_exact_degree_elevation(
    left: &Curve,
    right: &Curve,
    max_work: u64,
) -> Result<GaugeMergeReport> {
    if left.degree == right.degree {
        return merge_with_weight_scaling(left, right, max_work);
    }
    left.validate()?;
    right.validate()?;
    crate::check(
        (1..=cad_predicates::MAX_WORK).contains(&max_work),
        "Exact degree merge work must be in 1..=1000000",
    )?;
    let refused = |reason, work_used| GaugeMergeReport {
        curve: None,
        work_used,
        refusal: Some(reason),
    };
    for (incompatible, reason) in [
        (left.periodic || right.periodic, Refusal::Periodic),
        (
            left.control_points[0].len() != right.control_points[0].len(),
            Refusal::DimensionMismatch,
        ),
        (!clamped(left) || !clamped(right), Refusal::NonClamped),
        (
            left.domain()[1] != right.domain()[0],
            Refusal::NonAdjacentDomain,
        ),
        (
            left.control_points.last() != right.control_points.first(),
            Refusal::SeamMismatch,
        ),
    ] {
        if incompatible {
            return Ok(refused(GaugeMergeRefusal::Join(reason), 0));
        }
    }
    let elevate_left = left.degree < right.degree;
    let (lower, degree) = if elevate_left {
        (left, right.degree)
    } else {
        (right, left.degree)
    };
    let elevation = super::exact_knot_insertion::elevate_exact(lower, degree, max_work)?;
    let Some(elevated) = elevation.curve else {
        return Ok(refused(
            GaugeMergeRefusal::Exact(
                elevation
                    .refusal
                    .unwrap_or(super::rational_factor::Refusal::InvalidOutput),
            ),
            elevation.work_used,
        ));
    };
    if elevation.work_used == max_work {
        return Ok(refused(
            GaugeMergeRefusal::Exact(super::rational_factor::Refusal::ResourceLimit),
            max_work,
        ));
    }
    let (left, right) = if elevate_left {
        (&elevated, right)
    } else {
        (left, &elevated)
    };
    let mut report = merge_with_weight_scaling(left, right, max_work - elevation.work_used)?;
    report.work_used += elevation.work_used;
    Ok(report)
}

#[derive(Clone, Debug)]
pub struct CompactSeamMergeReport {
    pub curve: Option<Curve>,
    /// Remaining copies of the shared parameter after proven removals.
    pub seam_multiplicity: Option<usize>,
    pub work_used: u64,
    pub join_refusal: Option<GaugeMergeRefusal>,
    /// First failed removal, if the seam did not disappear completely.
    pub removal_refusal: Option<super::exact_knot_removal::Refusal>,
}

/// Join adjacent rational curves, then remove redundant copies of the seam.
/// Each accepted removal proves full parameter identity. If a removal is
/// refused, the curve retains all completed, verified edits.
pub fn merge_and_simplify_exact_seam(
    left: &Curve,
    right: &Curve,
    max_work: u64,
) -> Result<CompactSeamMergeReport> {
    let joined = merge_with_exact_degree_elevation(left, right, max_work)?;
    let mut work_used = joined.work_used;
    let Some(mut curve) = joined.curve else {
        return Ok(CompactSeamMergeReport {
            curve: None,
            seam_multiplicity: None,
            work_used,
            join_refusal: joined.refusal,
            removal_refusal: None,
        });
    };
    let seam = compact_seam(&mut curve, left.domain()[1], &mut work_used, max_work)?;
    Ok(CompactSeamMergeReport {
        curve: Some(curve),
        seam_multiplicity: Some(seam.remaining_multiplicity),
        work_used,
        join_refusal: None,
        removal_refusal: seam.refusal,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct SeamCompaction {
    pub parameter: f64,
    pub removed: usize,
    pub remaining_multiplicity: usize,
    pub refusal: Option<super::exact_knot_removal::Refusal>,
}

fn compact_seam(
    curve: &mut Curve,
    parameter: f64,
    work_used: &mut u64,
    max_work: u64,
) -> Result<SeamCompaction> {
    use super::exact_knot_removal::{Refusal as RemovalRefusal, remove};

    let mut seam = SeamCompaction {
        parameter,
        removed: 0,
        remaining_multiplicity: curve
            .knots
            .iter()
            .filter(|&&knot| knot == parameter)
            .count(),
        refusal: None,
    };
    while seam.remaining_multiplicity > 0 {
        if *work_used == max_work {
            seam.refusal = Some(RemovalRefusal::ResourceLimit);
            break;
        }
        let report = remove(curve, parameter, max_work - *work_used)?;
        *work_used += report.work_used;
        if !report.removed {
            seam.refusal = report.refusal;
            break;
        }
        *curve = report.curve;
        seam.remaining_multiplicity -= 1;
        seam.removed += 1;
    }
    Ok(seam)
}

mod seam_jets;
pub use seam_jets::*;
use seam_jets::{compare_curve_jets, exact_endpoint_jets, seam_geometry_incompatibility};

mod seam_clocks;
pub use seam_clocks::*;

mod periodic_storage;
pub use periodic_storage::*;
pub(super) use periodic_storage::{clamp_curve_net, refine_periodic_seam_net, repeat_clamped_cycle};

/// Join an ordered mixed-degree chain on its original parameter intervals,
/// then remove provably redundant knots and degrees from the complete profile.
/// Only a completed result is emitted. Every intermediate representation must
/// fit the storage limits and the same shared proof budget.
pub fn compress_mixed_degree_chain(sources: &[Curve], max_work: u64) -> Result<GaugeMergeReport> {
    crate::check((2..=256).contains(&sources.len()), "Expected 2..=256 curve segments")?;
    crate::check((1..=cad_predicates::MAX_WORK).contains(&max_work), "Invalid chain compression work limit")?;
    for source in sources { source.validate()?; }
    let exhausted = |work_used| GaugeMergeReport {
        curve: None, work_used, refusal: Some(GaugeMergeRefusal::Exact(super::rational_factor::Refusal::ResourceLimit)),
    };
    let mut current = sources[0].clone();
    let mut used = 0;
    for next in &sources[1..] {
        if used == max_work { return Ok(exhausted(used)); }
        let mut join = merge_with_exact_degree_elevation(&current, next, max_work - used)?;
        used += join.work_used;
        let Some(curve) = join.curve.take() else { join.work_used = used; return Ok(join); };
        current = curve;
    }
    if used == max_work { return Ok(exhausted(used)); }
    let compressed = super::exact_knot_removal::compress_curve(&current, max_work - used)?;
    used += compressed.work_used;
    if !compressed.completed { return Ok(exhausted(used)); }
    Ok(GaugeMergeReport { curve: Some(compressed.curve), work_used: used, refusal: None })
}

/// Keep the first segment's orientation and the supplied segment order.
/// Orient each subsequent open segment by its unique matching endpoint,
/// reflecting its absolute knot interval exactly when necessary. Refuses
/// ambiguous joins and reflected knots that cannot be stored in binary64.
pub fn orient_and_compress_chain(sources: &[Curve], max_work: u64) -> Result<GaugeMergeReport> {
    use super::{rational_edit::Work, rational_factor::Refusal as Exact};
    crate::check((2..=256).contains(&sources.len()), "Expected 2..=256 curve segments")?;
    crate::check((1..=cad_predicates::MAX_WORK).contains(&max_work), "Invalid orientation work limit")?;
    for curve in sources { curve.validate()?; }
    let mut work = Work { used: 0, limit: max_work };
    let mut oriented = vec![sources[0].clone()];
    for next in &sources[1..] {
        let end = oriented.last().unwrap().control_points.last();
        let forward = next.control_points.first() == end;
        let backward = next.control_points.last() == end;
        crate::check(!(forward && backward), "Both endpoints match; segment orientation is ambiguous")?;
        if !forward && !backward {
            return Ok(GaugeMergeReport { curve: None, work_used: work.used, refusal: Some(GaugeMergeRefusal::Join(Refusal::SeamMismatch)) });
        }
        let mut curve = next.clone();
        if backward {
            if let Err(reason) = reflect_segment(&mut curve, &mut work) {
                return Ok(GaugeMergeReport { curve: None, work_used: work.used, refusal: Some(GaugeMergeRefusal::Exact(reason)) });
            }
        }
        oriented.push(curve);
    }
    if work.used == max_work {
        return Ok(GaugeMergeReport {curve: None, work_used: work.used, refusal: Some(GaugeMergeRefusal::Exact(Exact::ResourceLimit))});
    }
    let mut report = compress_mixed_degree_chain(&oriented, max_work-work.used)?;
    report.work_used += work.used;
    Ok(report)
}

fn reflect_segment(curve: &mut Curve, work: &mut super::rational_edit::Work)
    -> std::result::Result<(), super::rational_factor::Refusal> {
                let [a,b] = curve.domain();
                let left = work.lift(a)?;
                let right = work.lift(b)?;
                let sum = work.op(&left,&right,|x,y| x+y)?;
                for knot in &mut curve.knots {
                    let old = work.lift(*knot)?;
                    let new = work.op(&sum,&old,|x,y| x-y)?;
                    *knot = work.float(&new)?;
                }
    curve.knots.reverse();
    curve.weights.reverse();
    curve.control_points.reverse();
    Ok(())
}

/// Recover a chain from unordered records with contiguous absolute domains.
/// Infer the first orientation from the next segment's endpoints. Ambiguous
/// initial joins, including a two-piece loop sharing both ends, need an anchor.
pub fn assemble_parameter_partition(sources: &[Curve], max_work: u64) -> Result<GaugeMergeReport> {
    crate::check((2..=256).contains(&sources.len()), "Expected 2..=256 partition segments")?;
    crate::check((1..=cad_predicates::MAX_WORK).contains(&max_work), "Invalid partition work limit")?;
    for source in sources { source.validate()?; }
    let mut ordered = sources.to_vec();
    ordered.sort_by(|a,b| a.domain()[0].total_cmp(&b.domain()[0]));
    if ordered.windows(2).any(|p| p[0].domain()[1] != p[1].domain()[0]) {
        return Ok(GaugeMergeReport {curve: None, work_used: 0, refusal: Some(GaugeMergeRefusal::Join(Refusal::NonAdjacentDomain))});
    }
    let peer = &ordered[1].control_points;
    let matches = |point| peer.first() == point || peer.last() == point;
    let first = &ordered[0].control_points;
    let forward = matches(first.last());
    let backward = matches(first.first());
    crate::check(!(forward && backward), "Ambiguous partition orientation")?;
    let mut work = super::rational_edit::Work { used: 0, limit: max_work };
    if backward {
        if let Err(reason) = reflect_segment(&mut ordered[0], &mut work) {
            return Ok(GaugeMergeReport { curve: None, work_used: work.used, refusal: Some(GaugeMergeRefusal::Exact(reason)) });
        }
    }
    if work.used == max_work {
        return Ok(GaugeMergeReport { curve: None, work_used: work.used, refusal: Some(GaugeMergeRefusal::Exact(super::rational_factor::Refusal::ResourceLimit)) });
    }
    let mut result = orient_and_compress_chain(&ordered, max_work-work.used)?;
    result.work_used += work.used;
    Ok(result)
}

mod endpoint_chain;
pub use endpoint_chain::{assemble_closed_endpoint_chain, assemble_open_endpoint_chain, assemble_simple_planar_loop, assemble_wound_planar_loop, assemble_simple_spatial_loop, assemble_oblique_simple_loop, assemble_pairwise_simple_spatial_loop};
